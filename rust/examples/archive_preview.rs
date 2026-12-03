//! Costruisce l'archivio di un workspace e ne mostra le tabelle.
//!
//! cargo run --example archive_preview -- <data_dir> <workspace> [ricerca]

use kba_core::{archive, workspace};

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    workspace::set_data_dir(std::path::Path::new(&a[0]))?;
    let store = workspace::open_store(&a[1])?;
    let t = std::time::Instant::now();
    archive::ensure(&store)?;
    eprintln!("archivio pronto in {:.1}s", t.elapsed().as_secs_f64());
    let tables = archive::tables(&store.dir)?;
    println!("{}", archive::describe_tables(&tables));
    if let Some(q) = a.get(2) {
        println!("--- ricerca «{q}»\n{}", archive::search(&store.dir, q, None, 8)?);
    }
    if let Some(sql) = a.get(3) {
        println!("--- query\n{}", archive::query(&store.dir, sql)?);
    }
    Ok(())
}
