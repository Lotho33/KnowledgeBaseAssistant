//! Figure trovate nelle pagine di un PDF.
//! Uso: figures_preview <file.pdf> [cartella-uscita]
use std::path::Path;

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let path = Path::new(&a[1]);
    let n = kba_core::ingest::pdf::page_texts(path)?.len();
    let mut total = 0;
    let mut pages = Vec::new();
    for p in 1..=n {
        let figs = kba_core::ingest::pdf::page_figures(path, p, 900, 4)?;
        if !figs.is_empty() {
            pages.push(format!("{p}:{}", figs.len()));
            total += figs.len();
            if let Some(out) = a.get(2) {
                for (i, f) in figs.iter().enumerate() {
                    std::fs::write(Path::new(out).join(format!("p{p}-{i}.jpg")), f)?;
                }
            }
        }
    }
    println!("{n} pagine, {total} figure in {} pagine: {}", pages.len(), pages.join(" "));
    Ok(())
}
