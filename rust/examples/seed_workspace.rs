//! Prepara l'istanza di test: importa una cartella di documenti in una
//! knowledge base dentro la cartella dati indicata (es. `.kba-dev`).
//!
//!     cargo run --example seed_workspace -- <cartella_dati> <cartella_documenti> [nome]

use kba_core::api::{app, documents};

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let data = args.next().expect("cartella dati");
    let docs = args.next().expect("cartella documenti");
    let name = args.next().unwrap_or_else(|| "Caso pilota".into());

    app::init_app(data)?;
    let ws = match app::list_workspaces()?.into_iter().find(|w| w.name == name) {
        Some(w) => w.id,
        None => app::create_workspace(name.clone())?,
    };
    let mut files: Vec<_> = std::fs::read_dir(&docs)?.flatten().map(|e| e.path()).collect();
    files.sort();
    for f in files {
        // I file .md della cartella sono note di lavoro, non documenti.
        if kba_core::ingest::kind_of(&f).is_none() || f.extension().is_some_and(|e| e == "md") {
            continue;
        }
        match documents::import_document(ws.clone(), f.to_string_lossy().to_string()) {
            Ok(d) => println!("+ D{} {}", d.id, d.title),
            Err(e) => println!("- {}: {e:#}", f.display()),
        }
    }
    println!("knowledge base «{name}» pronta ({ws})");
    Ok(())
}
