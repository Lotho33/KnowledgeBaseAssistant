//! Estrazione PDF tramite PDFium (stessa libreria di Chrome).

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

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

/// PDFium non è sicuro fra thread: un uso alla volta (compilazione in
/// background e anteprime chieste dall'interfaccia possono sovrapporsi).
fn lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// Testo per pagina (una stringa per pagina).
pub fn page_texts(path: &Path) -> Result<Vec<String>> {
    let _guard = lock();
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
    let _guard = lock();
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

/// Rettangolo di un'immagine in frazioni della pagina (origine in alto a sinistra).
#[derive(Clone, Copy)]
struct Rect(f32, f32, f32, f32);

impl Rect {
    fn area(&self) -> f32 {
        (self.2 - self.0) * (self.3 - self.1)
    }
    /// Posizione arrotondata al 2%: la stessa immagine nella stessa posizione
    /// su pagine diverse dà la stessa chiave.
    fn key(&self) -> [i32; 4] {
        [self.0, self.1, self.2, self.3].map(|v| (v * 50.0).round() as i32)
    }
}

/// Immagini abbastanza grandi da essere figure: esclusi loghi e icone
/// (piccoli) e scansioni o sfondi (quasi tutta la pagina).
fn image_rects(page: &PdfPage) -> Vec<Rect> {
    let (pw, ph) = (page.width().value, page.height().value);
    if pw <= 0.0 || ph <= 0.0 {
        return vec![];
    }
    let mut rects = Vec::new();
    for obj in page.objects().iter() {
        if obj.object_type() != PdfPageObjectType::Image {
            continue;
        }
        let Ok(q) = obj.bounds() else { continue };
        let r = Rect(
            (q.left().value / pw).clamp(0.0, 1.0),
            (1.0 - q.top().value / ph).clamp(0.0, 1.0),
            (q.right().value / pw).clamp(0.0, 1.0),
            (1.0 - q.bottom().value / ph).clamp(0.0, 1.0),
        );
        let (w, h) = (r.2 - r.0, r.3 - r.1);
        if w < 0.2 || h < 0.06 || r.area() < 0.03 || r.area() > 0.85 {
            continue;
        }
        rects.push(r);
    }
    rects
}

/// Posizioni delle immagini decorative di un documento (filigrane, cornici,
/// intestazioni): quelle che si ripetono uguali in almeno 3 pagine e in
/// almeno un terzo del documento. Calcolate una volta per file.
fn decorations(doc: &PdfDocument, path: &Path) -> Vec<[i32; 4]> {
    static CACHE: Mutex<Vec<(PathBuf, Vec<[i32; 4]>)>> = Mutex::new(Vec::new());
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, d)) = cache.iter().find(|(p, _)| p == path) {
        return d.clone();
    }
    let pages = doc.pages().len() as usize;
    let mut counts: std::collections::HashMap<[i32; 4], usize> = std::collections::HashMap::new();
    for page in doc.pages().iter() {
        let mut keys: Vec<[i32; 4]> = image_rects(&page).iter().map(Rect::key).collect();
        keys.sort();
        keys.dedup();
        for k in keys {
            *counts.entry(k).or_default() += 1;
        }
    }
    let d: Vec<[i32; 4]> = counts
        .into_iter()
        .filter(|(_, n)| *n >= 3 && *n * 3 >= pages)
        .map(|(k, _)| k)
        .collect();
    if cache.len() > 32 {
        cache.remove(0);
    }
    cache.push((path.to_path_buf(), d.clone()));
    d
}

/// Figure di una pagina (schermate, schemi, foto), ritagliate dalla pagina
/// disegnata e codificate in JPEG, dalla più grande. Le immagini piccole
/// (loghi, icone) e quelle che coprono quasi tutta la pagina (scansioni,
/// sfondi) vengono escluse. Al massimo `max` figure larghe al più `width` pixel.
pub fn page_figures(path: &Path, page_number: usize, width: u32, max: usize) -> Result<Vec<Vec<u8>>> {
    let _guard = lock();
    let pdfium = pdfium()?;
    let doc = pdfium
        .load_pdf_from_file(path, None)
        .with_context(|| format!("impossibile aprire il PDF {}", path.display()))?;
    let page = doc
        .pages()
        .get((page_number.max(1) - 1) as i32)
        .map_err(|e| anyhow!("pagina {page_number} non disponibile: {e}"))?;
    let decorations = decorations(&doc, path);
    let mut rects: Vec<Rect> = image_rects(&page)
        .into_iter()
        .filter(|r| !decorations.contains(&r.key()))
        .collect();
    rects.sort_by(|a, b| b.area().partial_cmp(&a.area()).unwrap_or(std::cmp::Ordering::Equal));
    rects.truncate(max);
    if rects.is_empty() {
        return Ok(vec![]);
    }
    let render_width = 1600;
    let config = PdfRenderConfig::new().set_target_width(render_width).render_form_data(true);
    let full = page
        .render_with_config(&config)
        .and_then(|b| b.as_image())
        .map_err(|e| anyhow!("impossibile disegnare la pagina {page_number}: {e}"))?;
    let (iw, ih) = (full.width() as f32, full.height() as f32);
    let mut out = Vec::new();
    for Rect(x0, y0, x1, y1) in rects {
        let (cx, cy) = ((x0 * iw) as u32, (y0 * ih) as u32);
        let (cw, ch) = (((x1 - x0) * iw) as u32, ((y1 - y0) * ih) as u32);
        if cw < 8 || ch < 8 {
            continue;
        }
        let mut img = full.crop_imm(cx, cy, cw, ch);
        if img.width() > width {
            img = img.resize(width, u32::MAX, image::imageops::FilterType::Triangle);
        }
        let mut buf = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(img.to_rgb8())
            .write_to(&mut buf, image::ImageFormat::Jpeg)
            .context("codifica JPEG")?;
        out.push(buf.into_inner());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(w: u32, h: u32, rgb: [u8; 3]) -> image::DynamicImage {
        image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(w, h, image::Rgb(rgb)))
    }

    #[test]
    fn finds_figures_and_skips_logos() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("manuale.pdf");
        {
            let _guard = lock();
            let pdfium = pdfium().unwrap();
            let mut doc = pdfium.create_new_pdf().unwrap();
            let mut page = doc.pages_mut().create_page_at_end(PdfPagePaperSize::a4()).unwrap();
            // Schermata grande (rossa) a metà pagina e logo piccolo (blu) in alto.
            page.objects_mut()
                .create_image_object(
                    PdfPoints::new(60.0),
                    PdfPoints::new(300.0),
                    &solid(400, 250, [220, 20, 20]),
                    Some(PdfPoints::new(400.0)),
                    Some(PdfPoints::new(250.0)),
                )
                .unwrap();
            page.objects_mut()
                .create_image_object(
                    PdfPoints::new(20.0),
                    PdfPoints::new(800.0),
                    &solid(40, 20, [20, 20, 220]),
                    Some(PdfPoints::new(40.0)),
                    Some(PdfPoints::new(20.0)),
                )
                .unwrap();
            // Altre due pagine con la stessa filigrana grande (verde), che
            // ripetendosi ovunque va riconosciuta come decorazione.
            for _ in 0..2 {
                let mut p = doc.pages_mut().create_page_at_end(PdfPagePaperSize::a4()).unwrap();
                p.objects_mut()
                    .create_image_object(
                        PdfPoints::new(150.0),
                        PdfPoints::new(50.0),
                        &solid(300, 200, [20, 200, 20]),
                        Some(PdfPoints::new(300.0)),
                        Some(PdfPoints::new(200.0)),
                    )
                    .unwrap();
            }
            let mut first = doc.pages().get(0).unwrap();
            first
                .objects_mut()
                .create_image_object(
                    PdfPoints::new(150.0),
                    PdfPoints::new(50.0),
                    &solid(300, 200, [20, 200, 20]),
                    Some(PdfPoints::new(300.0)),
                    Some(PdfPoints::new(200.0)),
                )
                .unwrap();
            doc.save_to_file(&file).unwrap();
        }
        assert!(page_figures(&file, 2, 800, 4).unwrap().is_empty(), "filigrana esclusa");
        let figs = page_figures(&file, 1, 800, 4).unwrap();
        assert_eq!(figs.len(), 1, "solo la schermata, non il logo");
        let img = image::load_from_memory(&figs[0]).unwrap().to_rgb8();
        // Il ritaglio è la schermata: proporzioni 400×250 e colore rosso.
        let ratio = img.width() as f32 / img.height() as f32;
        assert!((ratio - 1.6).abs() < 0.1, "proporzioni {ratio}");
        let p = img.get_pixel(img.width() / 2, img.height() / 2);
        assert!(p[0] > 180 && p[2] < 80, "colore {p:?}");
    }
}
