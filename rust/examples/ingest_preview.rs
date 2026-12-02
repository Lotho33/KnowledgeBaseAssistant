//! Anteprima dell'ingestione su una cartella di documenti (solo uso locale).
//!
//!     cargo run --example ingest_preview -- <cartella_documenti> <cartella_output>
//!
//! Per ogni file scrive il Markdown prodotto e stampa pagine, token stimati,
//! sezioni e avvisi di qualità.

use std::path::PathBuf;

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let src = PathBuf::from(args.next().expect("cartella documenti"));
    let out = PathBuf::from(args.next().expect("cartella output"));
    std::fs::create_dir_all(&out)?;
    let mut entries: Vec<_> = std::fs::read_dir(&src)?.flatten().map(|e| e.path()).collect();
    entries.sort();
    let mut total = 0;
    for p in entries {
        if kba_core::ingest::kind_of(&p).is_none() {
            continue;
        }
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        match kba_core::ingest::extract(&p) {
            Ok(x) => {
                let tokens = kba_core::ingest::estimate_tokens(&x.markdown);
                total += tokens;
                let sections = kba_core::ingest::sections_of(&name, &x.markdown);
                let headings = x.markdown.lines().filter(|l| l.starts_with('#')).count();
                println!(
                    "{name}\n  pagine {} · token ~{tokens} · titoli {headings} · sezioni {}",
                    x.page_count,
                    sections.len()
                );
                for w in &x.warnings {
                    println!("  ! {w}");
                }
                std::fs::write(out.join(format!("{name}.md")), &x.markdown)?;
            }
            Err(e) => println!("{name}\n  ERRORE: {e:#}"),
        }
    }
    println!("\nTOTALE token stimati: {total}");
    Ok(())
}
