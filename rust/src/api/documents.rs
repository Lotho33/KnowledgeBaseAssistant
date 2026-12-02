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

/// Importa un file: copia l'originale, lo converte e lo indicizza.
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
    let extracted = ingest::extract(src)?;

    let rel = format!("originals/{}.{}", &sha[..16], extracted.kind);
    std::fs::write(store.dir.join(&rel), &bytes)?;

    let title = title_from_filename(&filename);
    let sections = ingest::sections_of(&title, &extracted.markdown);
    let id = store.insert_document(
        &NewDocument {
            title: &title,
            filename: &filename,
            kind: &extracted.kind,
            sha256: &sha,
            original_path: &rel,
            markdown: &extracted.markdown,
            page_count: extracted.page_count,
            token_estimate: estimate_tokens(&extracted.markdown),
            conversion: "local",
            warnings: &extracted.warnings.join("\n"),
        },
        &sections,
    )?;
    // I fogli di calcolo grandi non stanno sempre nel contesto: vengono
    // consultati tramite ricerca (l'utente può comunque fissarli).
    if is_spreadsheet(&extracted.kind) && estimate_tokens(&extracted.markdown) > LARGE_TABLE_TOKENS {
        store.set_pinned(id, false)?;
    }
    get(&store, id)
}

const LARGE_TABLE_TOKENS: i64 = 20_000;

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
    workspace::open_store(&workspace)?.delete_document(id)
}

/// Salva una correzione manuale del Markdown di un documento.
pub fn update_document_markdown(workspace: String, id: i64, markdown: String) -> Result<DocumentInfo> {
    let mut store = workspace::open_store(&workspace)?;
    let doc = get(&store, id)?;
    let sections = ingest::sections_of(&doc.title, &markdown);
    store.replace_markdown(id, &markdown, estimate_tokens(&markdown), "manual", "", &sections)?;
    get(&store, id)
}

const AI_CONVERSION_PROMPT: &str = "\
Converti questo documento PDF in Markdown fedele e completo, pensato per essere letto da un \
altro modello linguistico che dovrà rispondere a domande sul contenuto.

Regole:
- Prima del contenuto di ogni pagina scrivi il marcatore <!-- p:N --> (N = numero di pagina, da 1).
- Mantieni TUTTO il testo, senza riassumere. Correggi solo parole unite o spezzate dall'estrazione.
- Usa i titoli Markdown (##, ###) per i titoli del documento, conservando la numerazione dei paragrafi (es. \"19.1.2\").
- Elenchi come elenchi Markdown; tabelle come tabelle Markdown, ripetendo nelle righe i valori delle celle unite.
- Per ogni immagine, schema, foto o screenshot significativo scrivi una descrizione dettagliata in \
un blocco che inizia con \"> **Immagine:**\": cosa mostra, testi leggibili, campi, valori, e perché \
è rilevante (es. se un documento d'esempio è valido o no e perché).
- Ignora intestazioni e piè di pagina ripetuti.
- Rispondi solo con il Markdown, senza commenti.";

/// Riconverte un PDF facendolo leggere al modello (utile per documenti con
/// immagini, scansioni o estrazione locale difettosa).
pub fn convert_document_with_ai(workspace: String, id: i64) -> Result<DocumentInfo> {
    let mut store = workspace::open_store(&workspace)?;
    let doc = get(&store, id)?;
    if doc.kind != "pdf" {
        bail!("la conversione AI è disponibile solo per i PDF");
    }
    let (rel, _) = store.document_original(id)?;
    let pdf = std::fs::read(store.dir.join(rel))?;
    let gemini = super::settings::client()?;
    let mut result = None;
    for model in super::settings::model_candidates(&gemini)? {
        match gemini.pdf_to_markdown(&model, &pdf, AI_CONVERSION_PROMPT) {
            Ok(md) => {
                result = Some(Ok(md));
                break;
            }
            Err(e) => {
                let retry_other = matches!(
                    e.downcast_ref::<crate::llm::gemini::ProviderError>(),
                    Some(crate::llm::gemini::ProviderError::DailyQuota { .. })
                        | Some(crate::llm::gemini::ProviderError::Unavailable { .. })
                );
                result = Some(Err(e));
                if !retry_other {
                    break;
                }
            }
        }
    }
    let md = result.expect("almeno un modello")?;
    let sections = ingest::sections_of(&doc.title, &md);
    store.replace_markdown(id, &md, estimate_tokens(&md), "ai", "", &sections)?;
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
