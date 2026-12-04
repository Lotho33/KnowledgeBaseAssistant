//! Calcola le parole chiave delle sezioni (indice di ricerca) di tutte le
//! knowledge base della cartella dati, come fa l'app in background:
//!
//!     cargo run --example section_keywords -- <cartella_dati>

fn main() -> anyhow::Result<()> {
    let data = std::env::args().nth(1).expect("argomento: <cartella_dati>");
    kba_core::workspace::set_data_dir(std::path::Path::new(&data))?;
    let n = kba_core::compile::refresh_all_keywords()?;
    println!("documenti aggiornati: {n}");
    Ok(())
}
