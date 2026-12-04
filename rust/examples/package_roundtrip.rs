//! Esporta un workspace e lo reimporta in un'altra cartella dati, poi
//! confronta documenti e stato della compilazione (solo numeri).
//!
//! cargo run --example package_roundtrip -- <data_dir> <workspace> <file.kba> <altra_data_dir>

use kba_core::{api::app, workspace};

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    workspace::set_data_dir(std::path::Path::new(&a[0]))?;
    let before = workspace::open_store(&a[1])?.list_documents()?;
    let t = std::time::Instant::now();
    let info = app::export_workspace(a[1].clone(), a[2].clone())?;
    let size = std::fs::metadata(&a[2])?.len();
    println!("esportati {} documenti in {:.1}s, {:.1} MB", info.documents, t.elapsed().as_secs_f64(), size as f64 / 1e6);

    std::fs::create_dir_all(std::path::Path::new(&a[3]).join("workspaces"))?;
    workspace::set_data_dir(std::path::Path::new(&a[3]))?;
    let t = std::time::Instant::now();
    let id = app::import_workspace(a[2].clone(), String::new(), false)?;
    let store = workspace::open_store(&id)?;
    let after = store.list_documents()?;
    println!("importata come «{id}» in {:.1}s", t.elapsed().as_secs_f64());
    for (b, n) in before.iter().zip(after.iter()) {
        let same = b.id == n.id && b.compile_status == n.compile_status && b.token_estimate == n.token_estimate && b.pinned == n.pinned
            && store.document_markdown(n.id)?.len() == workspace::open_store(&id)?.document_markdown(n.id)?.len();
        println!("D{}: {} · {} · {} → {}", n.id, n.compile_status, if n.pinned { "base" } else { "archivio" }, n.token_estimate, if same { "uguale" } else { "DIVERSO" });
    }
    println!("tabelle d'archivio: {}", kba_core::archive::tables(&store.dir)?.len());
    println!("chat: {}", store.list_chats()?.len());
    Ok(())
}
