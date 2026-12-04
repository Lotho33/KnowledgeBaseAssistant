//! Import, elenco e conversione dei documenti.

use std::path::Path;

use anyhow::{bail, Context, Result};
use sha2::{Digest, Sha256};

use crate::ingest::{self, estimate_tokens};
use crate::store::{DocRow, NewDocument};
use crate::workspace;

pub struct DocumentInfo {
    pub id: i64,
    pub title: String,
    pub filename: String,
    pub kind: String,
    pub page_count: i64,
    pub token_estimate: i64,
    pub pinned: bool,
    /// "local" (estrazione locale) oppure "ai" (convertito dal modello).
    pub conversion: String,
    pub warnings: Vec<String>,
    pub created_at: String,
    /// "pending" | "running" | "done" | "review" | "error" | "manual"
    pub compile_status: String,
    pub compile_done: i64,
    pub compile_total: i64,
    /// Note della compilazione (blocchi da verificare, errori).
    pub compile_note: String,
    /// Scheda del documento (di cosa tratta, quando consultarlo, collegamenti).
    pub summary: String,
}

pub struct SyncReport {
    pub added: Vec<String>,
    pub updated: Vec<String>,
    pub removed: Vec<String>,
    pub errors: Vec<String>,
}

impl From<DocRow> for DocumentInfo {
    fn from(d: DocRow) -> Self {
        Self {
            id: d.id,
            title: d.title,
            filename: d.filename,
            kind: d.kind,
            page_count: d.page_count,
            token_estimate: d.token_estimate,
            pinned: d.pinned,
            conversion: d.conversion,
            warnings: d.warnings.lines().filter(|l| !l.is_empty()).map(str::to_string).collect(),
            created_at: d.created_at,
            compile_status: d.compile_status,
            compile_done: d.compile_done,
            compile_total: d.compile_total,
            compile_note: d.compile_note,
            summary: d.summary,
        }
    }
}

#[flutter_rust_bridge::frb(sync)]
pub fn supported_extensions() -> Vec<String> {
    ingest::SUPPORTED_EXTENSIONS.iter().map(|s| s.to_string()).collect()
}

fn title_from_filename(name: &str) -> String {
    let stem = Path::new(name).file_stem().and_then(|s| s.to_str()).unwrap_or(name);
    stem.replace(['_'], " ").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Importa un file: lo copia nella cartella «Documenti originali», ne estrae
/// il testo e lo mette in coda per la compilazione.
pub fn import_document(workspace: String, path: String) -> Result<DocumentInfo> {
    let src = Path::new(&path);
    let filename = src
        .file_name()
        .and_then(|s| s.to_str())
        .context("nome file non valido")?
        .to_string();
    let bytes = std::fs::read(src).with_context(|| format!("impossibile leggere {path}"))?;
    let sha = format!("{:x}", Sha256::digest(&bytes));
    let mut store = workspace::open_store(&workspace)?;
    if store.find_by_sha(&sha)?.is_some() {
        bail!("«{filename}» è già presente in questa knowledge base");
    }
    let dir = store.originals_dir();
    let name = crate::store::unique_name(&dir, &filename);
    std::fs::write(dir.join(&name), &bytes)?;
    match ingest_file(&mut store, &name, &sha) {
        Ok(id) => get(&store, id),
        Err(e) => {
            let _ = std::fs::remove_file(dir.join(&name));
            Err(e)
        }
    }
}

/// Estrae e indicizza un file già presente nella cartella degli originali
/// (`rel` relativo a quella cartella).
fn ingest_file(store: &mut crate::store::Store, rel: &str, sha: &str) -> Result<i64> {
    let full = store.originals_dir().join(rel);
    let extracted = ingest::extract(&full)?;
    let filename = Path::new(rel).file_name().and_then(|s| s.to_str()).unwrap_or(rel).to_string();
    let title = title_from_filename(&filename);
    let sections = ingest::sections_of(&title, &extracted.markdown);
    let id = store.insert_document(
        &NewDocument {
            title: &title,
            filename: &filename,
            kind: &extracted.kind,
            sha256: sha,
            original_path: &format!("{}/{rel}", crate::store::ORIGINALS_DIR),
            markdown: &extracted.markdown,
            page_count: extracted.page_count,
            token_estimate: estimate_tokens(&extracted.markdown),
            conversion: "local",
            warnings: &extracted.warnings.join("\n"),
        },
        &sections,
    )?;
    // I fogli di calcolo (salvo i piccolissimi) vanno nell'archivio
    // consultabile: tabelle interrogate solo quando servono. L'utente può
    // comunque spostarli nella conoscenza di base.
    if is_spreadsheet(&extracted.kind) && estimate_tokens(&extracted.markdown) > LARGE_TABLE_TOKENS {
        store.set_pinned(id, false)?;
    }
    if let Err(e) = crate::archive::ensure(store) {
        eprintln!("archivio non aggiornato: {e:#}");
    }
    crate::compile::kick();
    Ok(id)
}

/// Cartella dei documenti di partenza, da aprire con il file manager.
pub fn originals_folder(workspace: String) -> Result<String> {
    Ok(workspace::open_store(&workspace)?.originals_dir().to_string_lossy().to_string())
}

/// File da ignorare nella cartella: nascosti, temporanei di Office/LibreOffice.
fn ignored(name: &str) -> bool {
    name.starts_with('.') || name.starts_with("~$") || name.starts_with(".~lock") || name.ends_with('#')
}

fn walk(dir: &Path, base: &Path, out: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if ignored(&name) {
            continue;
        }
        if p.is_dir() {
            walk(&p, base, out);
        } else if let Some(ext) = p.extension().and_then(|x| x.to_str()) {
            if ingest::SUPPORTED_EXTENSIONS.contains(&ext.to_lowercase().as_str()) {
                if let Ok(rel) = p.strip_prefix(base) {
                    out.push(rel.to_string_lossy().replace('\\', "/"));
                }
            }
        }
    }
}

/// Impronta dei file già letti (dimensione, data di modifica → sha), per non
/// rileggere tutti i file a ogni controllo.
fn file_sha(path: &Path) -> Result<String> {
    use std::collections::HashMap;
    use std::sync::Mutex;
    static CACHE: Mutex<Option<HashMap<std::path::PathBuf, (u64, std::time::SystemTime, String)>>> =
        Mutex::new(None);
    let meta = std::fs::metadata(path)?;
    let key = (meta.len(), meta.modified()?);
    if let Some((l, m, sha)) = CACHE.lock().unwrap().get_or_insert_with(HashMap::new).get(path) {
        if (*l, *m) == key {
            return Ok(sha.clone());
        }
    }
    let sha = format!("{:x}", Sha256::digest(std::fs::read(path)?));
    CACHE
        .lock()
        .unwrap()
        .get_or_insert_with(HashMap::new)
        .insert(path.to_path_buf(), (key.0, key.1, sha.clone()));
    Ok(sha)
}

/// Allinea la knowledge base alla cartella «Documenti originali»: aggiunge i
/// file nuovi, ricompila quelli modificati, toglie quelli eliminati.
pub fn sync_originals(workspace: String) -> Result<SyncReport> {
    let mut store = workspace::open_store(&workspace)?;
    let base = store.originals_dir();
    let prefix = format!("{}/", crate::store::ORIGINALS_DIR);
    let mut files = Vec::new();
    walk(&base, &base, &mut files);
    let known = store.document_files()?;
    let mut report = SyncReport { added: vec![], updated: vec![], removed: vec![], errors: vec![] };

    for rel in &files {
        let full = base.join(rel);
        let sha = match file_sha(&full) {
            Ok(s) => s,
            Err(e) => {
                report.errors.push(format!("{rel}: {e}"));
                continue;
            }
        };
        let path = format!("{prefix}{rel}");
        if let Some((id, _, old_sha)) = known.iter().find(|(_, p, _)| *p == path) {
            if *old_sha != sha {
                // File modificato: nuovo testo e nuova compilazione.
                match ingest::extract(&full) {
                    Ok(x) => {
                        let title = title_from_filename(rel);
                        let sections = ingest::sections_of(&title, &x.markdown);
                        store.replace_source(*id, &sha, &x.markdown, x.page_count, &x.warnings.join("\n"), &sections)?;
                        report.updated.push(rel.clone());
                    }
                    Err(e) => report.errors.push(format!("{rel}: {e:#}")),
                }
            }
            continue;
        }
        if let Some((id, old_path, _)) = known.iter().find(|(_, _, s)| *s == sha) {
            // Stesso contenuto con un altro nome o in un'altra sottocartella.
            if !files.iter().any(|f| format!("{prefix}{f}") == *old_path) {
                store.set_original_path(*id, &path)?;
            }
            continue;
        }
        match ingest_file(&mut store, rel, &sha) {
            Ok(_) => report.added.push(rel.clone()),
            Err(e) => report.errors.push(format!("{rel}: {e:#}")),
        }
    }
    // Documenti il cui file non c'è più.
    for (id, path, _) in store.document_files()? {
        if !store.dir.join(&path).exists() {
            store.forget_document(id)?;
            report.removed.push(path.trim_start_matches(&prefix).to_string());
        }
    }
    if !(report.added.is_empty() && report.updated.is_empty() && report.removed.is_empty()) {
        if let Err(e) = crate::archive::ensure(&store) {
            report.errors.push(format!("archivio: {e:#}"));
        }
    }
    Ok(report)
}

const LARGE_TABLE_TOKENS: i64 = 3_000;

fn is_spreadsheet(kind: &str) -> bool {
    matches!(kind, "xlsx" | "xlsm" | "xls" | "ods" | "csv")
}

fn get(store: &crate::store::Store, id: i64) -> Result<DocumentInfo> {
    store
        .list_documents()?
        .into_iter()
        .find(|d| d.id == id)
        .map(Into::into)
        .context("documento non trovato")
}

pub fn list_documents(workspace: String) -> Result<Vec<DocumentInfo>> {
    Ok(workspace::open_store(&workspace)?
        .list_documents()?
        .into_iter()
        .map(Into::into)
        .collect())
}

pub fn document_markdown(workspace: String, id: i64) -> Result<String> {
    workspace::open_store(&workspace)?.document_markdown(id)
}

/// Markdown per l'anteprima, con i rimandi cliccabili («v. 4.2.1» →
/// `kba://doc/<id>?p=<pagina>&s=<paragrafo>`) e le righe «Citato da».
pub fn document_markdown_linked(workspace: String, id: i64) -> Result<String> {
    let store = workspace::open_store(&workspace)?;
    let graph = crate::links::Graph::build(&store)?;
    match graph.linkify(id) {
        Some(md) => Ok(md),
        None => store.document_markdown(id),
    }
}

pub struct RelatedDocument {
    pub id: i64,
    pub title: String,
    /// Questo documento rimanda all'altro (o lo nomina).
    pub outgoing: bool,
    /// L'altro documento rimanda a questo.
    pub incoming: bool,
}

/// Documenti collegati («Vedi anche» / «Citato da»).
pub fn related_documents(workspace: String, id: i64) -> Result<Vec<RelatedDocument>> {
    let store = workspace::open_store(&workspace)?;
    let graph = crate::links::Graph::build(&store)?;
    let docs = store.list_documents()?;
    Ok(graph
        .related_to(id)
        .into_iter()
        .filter_map(|(other, outgoing, incoming)| {
            let d = docs.iter().find(|d| d.id == other)?;
            Some(RelatedDocument { id: other, title: d.title.clone(), outgoing, incoming })
        })
        .collect())
}

/// Pagina in cui inizia il paragrafo `number` (es. "4.2.1") di un documento.
pub fn section_page(workspace: String, id: i64, number: String) -> Result<Option<i64>> {
    let store = workspace::open_store(&workspace)?;
    let graph = crate::links::Graph::build(&store)?;
    Ok(graph.anchor(id, number.trim()).and_then(|a| a.page))
}

/// Figure (schermate, schemi, foto) di una pagina di un PDF, in JPEG larghi
/// al più 1000 pixel: si mostrano sotto le risposte che citano la pagina.
/// Vuoto per i documenti che non sono PDF o per le pagine senza figure.
pub fn page_figures(workspace: String, id: i64, page: i64) -> Result<Vec<Vec<u8>>> {
    let store = workspace::open_store(&workspace)?;
    let Some(doc) = store.list_documents()?.into_iter().find(|d| d.id == id) else {
        return Ok(vec![]);
    };
    if doc.kind != "pdf" || page < 1 || page > doc.page_count {
        return Ok(vec![]);
    }
    let path = store.dir.join(&doc.original_path);
    crate::ingest::pdf::page_figures(&path, page as usize, 1000, 3)
}

/// Percorso assoluto dell'originale, per aprirlo con il visualizzatore di sistema.
pub fn document_original_path(workspace: String, id: i64) -> Result<String> {
    let store = workspace::open_store(&workspace)?;
    let (rel, _) = store.document_original(id)?;
    Ok(store.dir.join(rel).to_string_lossy().to_string())
}

pub fn set_document_pinned(workspace: String, id: i64, pinned: bool) -> Result<()> {
    workspace::open_store(&workspace)?.set_pinned(id, pinned)
}

pub fn rename_document(workspace: String, id: i64, title: String) -> Result<()> {
    workspace::open_store(&workspace)?.rename_document(id, title.trim())
}

pub fn delete_document(workspace: String, id: i64) -> Result<()> {
    let store = workspace::open_store(&workspace)?;
    store.delete_document(id)?;
    crate::archive::ensure(&store)
}

/// Salva una correzione manuale del Markdown di un documento.
pub fn update_document_markdown(workspace: String, id: i64, markdown: String) -> Result<DocumentInfo> {
    let mut store = workspace::open_store(&workspace)?;
    let doc = get(&store, id)?;
    let sections = ingest::sections_of(&doc.title, &markdown);
    store.replace_markdown(id, &markdown, estimate_tokens(&markdown), "manual", "", &sections)?;
    // Le correzioni a mano non vengono sovrascritte dalla compilazione.
    store.set_compile_state(id, "manual", 0, 0, "")?;
    get(&store, id)
}

pub fn knowledge_map(workspace: String) -> Result<String> {
    crate::answer::knowledge_map(&workspace::open_store(&workspace)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles() {
        assert_eq!(title_from_filename("Manuale_resi_v1.pdf"), "Manuale resi v1");
    }
}
