//! Pipeline di ingestione: file originale → Markdown canonico + sezioni.
//!
//! Il Markdown canonico contiene i marcatori di pagina `<!-- p:N -->` e i titoli
//! (`#`, `##`, …) ricavati dalla struttura del documento. Le sezioni sono la
//! base della ricerca (FTS) e delle citazioni.

pub mod docx;
pub mod pdf;
pub mod structure;
pub mod text;
pub mod xlsx;

use std::path::Path;

use anyhow::{bail, Result};

use crate::store::NewSection;

/// Da incrementare quando cambia l'output della pipeline: i documenti con una
/// versione inferiore potranno essere riconvertiti.
pub const PIPELINE_VERSION: i64 = 1;

pub struct Extracted {
    pub kind: String,
    pub markdown: String,
    pub page_count: i64,
    pub warnings: Vec<String>,
}

pub const SUPPORTED_EXTENSIONS: &[&str] =
    &["pdf", "docx", "xlsx", "xlsm", "xls", "ods", "csv", "txt", "md", "markdown"];

pub fn kind_of(path: &Path) -> Option<String> {
    let ext = path.extension()?.to_str()?.to_lowercase();
    SUPPORTED_EXTENSIONS.contains(&ext.as_str()).then_some(ext)
}

pub fn extract(path: &Path) -> Result<Extracted> {
    let Some(kind) = kind_of(path) else {
        bail!(
            "formato non supportato: {} (supportati: {})",
            path.display(),
            SUPPORTED_EXTENSIONS.join(", ")
        );
    };
    let (markdown, page_count, warnings) = match kind.as_str() {
        "pdf" => pdf::extract(path)?,
        "docx" => docx::extract(path)?,
        "xlsx" | "xlsm" | "xls" | "ods" => xlsx::extract(path)?,
        "csv" => text::extract_csv(path)?,
        _ => text::extract_text(path)?,
    };
    Ok(Extracted { kind, markdown, page_count, warnings })
}

/// Stima grezza dei token (≈ 4 caratteri per token per testo italiano/inglese).
/// Serve solo per decidere quanto contesto usare; il conteggio esatto lo fa il provider.
pub fn estimate_tokens(s: &str) -> i64 {
    (s.chars().count() as f64 / 3.6).ceil() as i64
}

pub fn sections_of(title: &str, markdown: &str) -> Vec<NewSection> {
    structure::split_sections(title, markdown)
}
