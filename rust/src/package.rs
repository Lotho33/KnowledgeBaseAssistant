//! Esportazione e importazione di una knowledge base in un unico file `.kba`.
//!
//! Il file è uno zip con:
//! - `manifest.json`: formato, versione, nome, data, numero di documenti;
//! - `kb.sqlite`: copia consistente della knowledge base (testi compilati,
//!   schede, sezioni, istruzioni), senza chat e senza le risposte in memoria
//!   non approvate;
//! - `impostazioni.json`: le impostazioni dell'app (fornitore, modello,
//!   limite di contesto, Gemini attivo o no), senza chiavi API;
//! - `Documenti originali/…`: i file di partenza.
//!
//! L'archivio delle tabelle (`archivio.sqlite`) non viene incluso: si
//! ricostruisce dagli originali. All'importazione nasce una nuova knowledge
//! base: i documenti già compilati restano tali, quelli aggiunti in seguito
//! vengono compilati sul computer che li riceve.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::store::{Store, ORIGINALS_DIR, SCHEMA_VERSION};

pub const EXTENSION: &str = "kba";
const FORMAT: &str = "kba-knowledge-base";
const VERSION: i64 = 1;
const SETTINGS_FILE: &str = "impostazioni.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub formato: String,
    pub versione: i64,
    pub nome: String,
    pub esportato: String,
    pub schema: i64,
    pub documenti: i64,
}

/// Esporta la knowledge base della cartella `ws_dir` nel file `dest`.
pub fn export(ws_dir: &Path, name: &str, dest: &Path) -> Result<Manifest> {
    export_with(ws_dir, name, dest, true)
}

/// Come [`export`]; con `include_settings = false` il pacchetto contiene solo
/// la knowledge base, senza le preferenze dell'app di chi esporta. Le chiavi
/// API non vengono mai esportate (restano nel portachiavi).
pub fn export_with(ws_dir: &Path, name: &str, dest: &Path, include_settings: bool) -> Result<Manifest> {
    let store = Store::open(ws_dir)?;
    let snapshot = dest.with_extension("kba.db.part");
    let _ = std::fs::remove_file(&snapshot);
    let res = export_with_snapshot(store, &snapshot, ws_dir, name, dest, include_settings);
    let _ = std::fs::remove_file(&snapshot);
    res
}

fn export_with_snapshot(
    store: Store,
    snapshot: &Path,
    ws_dir: &Path,
    name: &str,
    dest: &Path,
    include_settings: bool,
) -> Result<Manifest> {
    // Copia consistente anche con l'app aperta (comprende il WAL).
    store
        .conn
        .execute("VACUUM INTO ?1", [snapshot.to_string_lossy().as_ref()])
        .context("copia della knowledge base non riuscita")?;
    drop(store);
    let documents = {
        let c = Connection::open(snapshot)?;
        c.execute_batch(
            "DELETE FROM message;
             DELETE FROM chat;
             DELETE FROM answer_cache WHERE approved = 0;
             UPDATE document SET compile_status = 'pending' WHERE compile_status = 'running';",
        )?;
        let n: i64 = c.query_row("SELECT COUNT(*) FROM document", [], |r| r.get(0))?;
        c.execute_batch("VACUUM;")?;
        n
    };
    let manifest = Manifest {
        formato: FORMAT.into(),
        versione: VERSION,
        nome: name.to_string(),
        esportato: chrono::Local::now().format("%Y-%m-%d %H:%M").to_string(),
        schema: SCHEMA_VERSION,
        documenti: documents,
    };

    // Scrive prima in un file temporaneo accanto alla destinazione.
    let partial = dest.with_extension("kba.part");
    let result = (|| -> Result<()> {
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&partial)?);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .large_file(true);
        zip.start_file("manifest.json", opts)?;
        zip.write_all(serde_json::to_string_pretty(&manifest)?.as_bytes())?;
        // Impostazioni dell'app, senza chiavi (che restano nel portachiavi).
        if let Some(settings) = include_settings.then(crate::workspace::load_settings).and_then(Result::ok) {
            zip.start_file(SETTINGS_FILE, opts)?;
            zip.write_all(serde_json::to_string_pretty(&settings)?.as_bytes())?;
        }
        zip.start_file("kb.sqlite", opts)?;
        std::io::copy(&mut std::fs::File::open(snapshot)?, &mut zip)?;
        let originals = ws_dir.join(ORIGINALS_DIR);
        let mut files = Vec::new();
        walk(&originals, &mut files);
        files.sort();
        for f in files {
            let rel = f.strip_prefix(ws_dir)?.to_string_lossy().replace('\\', "/");
            zip.start_file(rel, opts)?;
            std::io::copy(&mut std::fs::File::open(&f)?, &mut zip)?;
        }
        zip.finish()?;
        Ok(())
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_file(&partial);
        return Err(e);
    }
    std::fs::rename(&partial, dest)?;
    Ok(manifest)
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with(".~lock") || name.starts_with("~$") {
            continue;
        }
        if p.is_dir() {
            walk(&p, out);
        } else {
            out.push(p);
        }
    }
}

/// Legge il manifest di un file `.kba` (per mostrarlo prima di importare).
pub fn read_manifest(file: &Path) -> Result<Manifest> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(file)?).context("il file non è un pacchetto .kba valido")?;
    let mut s = String::new();
    zip.by_name("manifest.json")
        .context("il file non è un pacchetto .kba valido (manca manifest.json)")?
        .read_to_string(&mut s)?;
    let m: Manifest = serde_json::from_str(&s).context("manifest.json non valido")?;
    if m.formato != FORMAT {
        bail!("il file non è una knowledge base esportata da questa applicazione");
    }
    if m.versione > VERSION || m.schema > SCHEMA_VERSION {
        bail!("la knowledge base è stata esportata da una versione più recente dell'applicazione: aggiorna l'app");
    }
    Ok(m)
}

/// Impostazioni dell'app contenute nel pacchetto (None nei pacchetti che non
/// le hanno).
pub fn read_settings(file: &Path) -> Result<Option<crate::workspace::Settings>> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(file)?)?;
    let Ok(mut entry) = zip.by_name(SETTINGS_FILE) else { return Ok(None) };
    let mut s = String::new();
    entry.read_to_string(&mut s)?;
    Ok(Some(serde_json::from_str(&s).context("impostazioni.json non valido")?))
}

/// Estrae il pacchetto nella cartella (vuota) `dest` di un nuovo workspace.
pub fn import(file: &Path, dest: &Path) -> Result<Manifest> {
    let manifest = read_manifest(file)?;
    let mut zip = zip::ZipArchive::new(std::fs::File::open(file)?)?;
    let mut has_db = false;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        // Percorsi sicuri, e solo quelli previsti.
        let Some(rel) = entry.enclosed_name() else {
            bail!("percorso non valido nel pacchetto: {}", entry.name().unwrap_or_default());
        };
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        let allowed = rel_str == "kb.sqlite" || rel_str.starts_with(&format!("{ORIGINALS_DIR}/"));
        if !allowed {
            continue;
        }
        has_db |= rel_str == "kb.sqlite";
        let out = dest.join(&rel);
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::io::copy(&mut entry, &mut std::fs::File::create(&out)?)?;
    }
    if !has_db {
        bail!("il pacchetto non contiene la knowledge base (kb.sqlite)");
    }
    // Apertura: applica eventuali migrazioni dello schema.
    let store = Store::open(dest)?;
    if let Err(e) = crate::archive::ensure(&store) {
        eprintln!("archivio non costruito: {e:#}");
    }
    Ok(manifest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::NewDocument;

    #[test]
    fn export_and_import_roundtrip() {
        let src = tempfile::tempdir().unwrap();
        let mut s = Store::open(src.path()).unwrap();
        let originals = src.path().join(ORIGINALS_DIR);
        std::fs::create_dir_all(originals.join("sotto")).unwrap();
        std::fs::write(originals.join("sotto/manuale.txt"), "## 1.0 RESI\n\nI resi si registrano in giornata.").unwrap();
        let md = "## 1.0 RESI\n\nI resi si registrano in giornata.";
        s.insert_document(
            &NewDocument {
                title: "Manuale",
                filename: "manuale.txt",
                kind: "txt",
                sha256: "abc",
                original_path: &format!("{ORIGINALS_DIR}/sotto/manuale.txt"),
                markdown: md,
                page_count: 1,
                token_estimate: 5,
                conversion: "local",
                warnings: "",
            },
            &crate::ingest::sections_of("Manuale", md),
        )
        .unwrap();
        s.set_compile_state(1, "done", 1, 1, "").unwrap();
        s.set_setting("instructions", "Siamo un magazzino.").unwrap();
        assert!(!s.search_sections("registrano", 5).unwrap().is_empty(), "ricerca vuota già prima");
        let data = tempfile::tempdir().unwrap();
        crate::workspace::set_data_dir(data.path()).unwrap();
        crate::workspace::save_settings(&crate::workspace::Settings {
            context_budget: Some(40_000),
            gemini_disabled: true,
            ..Default::default()
        })
        .unwrap();
        let chat = s.create_chat("prova").unwrap();
        s.add_message(chat, "user", "domanda riservata", "").unwrap();
        drop(s);

        let out = tempfile::tempdir().unwrap();
        let file = out.path().join("kb.kba");
        let m = export(src.path(), "Magazzino", &file).unwrap();
        assert_eq!(m.documenti, 1);
        assert_eq!(read_manifest(&file).unwrap().nome, "Magazzino");
        let settings = read_settings(&file).unwrap().expect("impostazioni nel pacchetto");
        assert_eq!(settings.context_budget, Some(40_000));
        assert!(settings.gemini_disabled);
        // Solo la knowledge base: niente impostazioni.
        let only_kb = src.path().join("solo.kba");
        export_with(src.path(), "Magazzino", &only_kb, false).unwrap();
        assert!(read_settings(&only_kb).unwrap().is_none());

        let dest = tempfile::tempdir().unwrap();
        import(&file, dest.path()).unwrap();
        let s = Store::open(dest.path()).unwrap();
        let docs = s.list_documents().unwrap();
        assert_eq!(docs.len(), 1);
        assert_eq!(docs[0].compile_status, "done");
        assert_eq!(s.get_setting("instructions").unwrap().as_deref(), Some("Siamo un magazzino."));
        assert!(s.list_chats().unwrap().is_empty(), "le chat non vanno esportate");
        assert!(dest.path().join(ORIGINALS_DIR).join("sotto/manuale.txt").exists());
        let hits = s.search_sections("registrano", 5).unwrap();
        assert!(!hits.is_empty(), "ricerca vuota dopo l'importazione");
    }

    #[test]
    fn rejects_other_zip_files() {
        let out = tempfile::tempdir().unwrap();
        let file = out.path().join("altro.kba");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&file).unwrap());
        zip.start_file("ciao.txt", zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(b"ciao").unwrap();
        zip.finish().unwrap();
        assert!(read_manifest(&file).is_err());
    }
}
