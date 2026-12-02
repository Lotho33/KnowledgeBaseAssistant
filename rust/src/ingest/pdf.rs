//! Estrazione PDF tramite PDFium (stessa libreria di Chrome).

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use anyhow::{anyhow, Context, Result};
use pdfium_render::prelude::*;

/// Cartelle in cui cercare la libreria PDFium, in ordine:
/// `PDFIUM_DYNAMIC_LIB_PATH`, cartella dell'eseguibile, `lib/` accanto all'eseguibile.
fn candidate_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(p) = std::env::var("PDFIUM_DYNAMIC_LIB_PATH") {
        dirs.push(PathBuf::from(p));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(d) = exe.parent() {
            dirs.push(d.to_path_buf());
            dirs.push(d.join("lib"));
        }
    }
    dirs
}

fn pdfium() -> Result<&'static Pdfium> {
    static PDFIUM: OnceLock<std::result::Result<Pdfium, String>> = OnceLock::new();
    PDFIUM
        .get_or_init(|| {
            for dir in candidate_dirs() {
                let lib = Pdfium::pdfium_platform_library_name_at_path(&dir);
                if let Ok(b) = Pdfium::bind_to_library(&lib) {
                    return Ok(Pdfium::new(b));
                }
            }
            Pdfium::bind_to_system_library()
                .map(Pdfium::new)
                .map_err(|e| format!("libreria PDFium non trovata ({e})"))
        })
        .as_ref()
        .map_err(|e| anyhow!(e.clone()))
}

/// Testo per pagina (una stringa per pagina).
pub fn page_texts(path: &Path) -> Result<Vec<String>> {
    let pdfium = pdfium()?;
    let doc = pdfium
        .load_pdf_from_file(path, None)
        .with_context(|| format!("impossibile aprire il PDF {}", path.display()))?;
    let mut pages = Vec::new();
    for page in doc.pages().iter() {
        let text = page.text().map(|t| t.all()).unwrap_or_default();
        pages.push(text);
    }
    Ok(pages)
}

pub fn extract(path: &Path) -> Result<(String, i64, Vec<String>)> {
    let pages = page_texts(path)?;
    let (md, warnings) = super::structure::pages_to_markdown(&pages);
    Ok((md, pages.len() as i64, warnings))
}

/// Pagine (numerate da 1) renderizzate come JPEG, larghe `width` pixel:
/// servono al modello per «vedere» tabelle, immagini e scansioni.
pub fn render_pages_jpeg(path: &Path, pages: &[usize], width: i32) -> Result<Vec<Vec<u8>>> {
    let pdfium = pdfium()?;
    let doc = pdfium
        .load_pdf_from_file(path, None)
        .with_context(|| format!("impossibile aprire il PDF {}", path.display()))?;
    let config = PdfRenderConfig::new()
        .set_target_width(width)
        .set_maximum_height(width * 2)
        .render_form_data(true);
    let mut out = Vec::new();
    for &n in pages {
        let page = doc
            .pages()
            .get((n - 1) as i32)
            .map_err(|e| anyhow!("pagina {n} non disponibile: {e}"))?;
        let img = page
            .render_with_config(&config)
            .and_then(|b| b.as_image())
            .map_err(|e| anyhow!("impossibile disegnare la pagina {n}: {e}"))?;
        let mut buf = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(img.to_rgb8())
            .write_to(&mut buf, image::ImageFormat::Jpeg)
            .context("codifica JPEG")?;
        out.push(buf.into_inner());
    }
    Ok(out)
}
