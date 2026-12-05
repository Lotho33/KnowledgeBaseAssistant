//! Mostra quali sezioni entrano nel contesto per una domanda (modalità
//! ricerca, budget OpenRouter):
//!
//!     cargo run --example context_preview -- <cartella_dati> <workspace> "<domanda>" [budget]

use kba_core::{answer, workspace};

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [data, ws, question] = &a[..3] else { panic!("argomenti mancanti") };
    let budget = a.get(3).and_then(|b| b.parse().ok()).unwrap_or(answer::OPENROUTER_CONTEXT_BUDGET);
    workspace::set_data_dir(std::path::Path::new(data))?;
    let store = workspace::open_store(ws)?;
    let p = answer::prepare(&store, None, question, budget)?;
    println!("modalità {} · ~{} token", p.mode, p.context_tokens);
    for l in p.system.lines().filter(|l| l.starts_with("<documento ")) {
        println!("{l}");
    }
    Ok(())
}
