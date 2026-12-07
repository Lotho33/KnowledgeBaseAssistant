//! Esporta una knowledge base in un file `.kba` senza aprire l'app:
//!
//!     cargo run --example export_kba -- <cartella_dati> <workspace> <nome> <file.kba> [--senza-impostazioni]
//!
//! Il nome è quello proposto a chi importa il file. Le chiavi API non sono
//! mai incluse; con `--senza-impostazioni` nemmeno le preferenze dell'app.

use kba_core::{package, workspace};

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [data, ws, name, dest] = &a[..4] else { panic!("argomenti: <cartella_dati> <workspace> <nome> <file.kba>") };
    workspace::set_data_dir(std::path::Path::new(data))?;
    let settings = !a.iter().any(|x| x == "--senza-impostazioni");
    let m = package::export_with(&workspace::workspace_dir(ws)?, name, std::path::Path::new(dest), settings)?;
    println!("«{}»: {} documenti, esportata il {}", m.nome, m.documenti, m.esportato);
    Ok(())
}
