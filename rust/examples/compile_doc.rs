//! Compila un documento di un workspace e stampa il risultato.
//!
//! cargo run --example compile_doc -- <data_dir> <workspace> <id_documento>

use kba_core::{compile, workspace};

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [data_dir, ws, id] = &a[..] else {
        anyhow::bail!("uso: compile_doc <data_dir> <workspace> <id_documento>");
    };
    workspace::set_data_dir(std::path::Path::new(data_dir))?;
    let id: i64 = id.parse()?;
    let store = workspace::open_store(ws)?;
    store.reset_compilation(id)?;
    drop(store);

    let t = std::time::Instant::now();
    let watcher = std::thread::spawn(|| {
        let mut last = String::new();
        loop {
            let s = compile::state();
            if s.message != last {
                eprintln!("  {}", s.message);
                last = s.message;
            }
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
    });
    let res = compile::compile_document(ws, id);
    let _ = watcher;
    res?;
    let store = workspace::open_store(ws)?;
    let d = store.list_documents()?.into_iter().find(|d| d.id == id).unwrap();
    eprintln!(
        "\nstato: {} · {:.0}s · {} token · note: {}",
        d.compile_status,
        t.elapsed().as_secs_f64(),
        d.token_estimate,
        if d.compile_note.is_empty() { "nessuna" } else { &d.compile_note }
    );
    for (first, last, _, verified, note, model) in store.compiled_blocks(id)? {
        eprintln!("  blocco p.{first}–{last}: {} · {model} {note}", if verified { "verificato" } else { "NON verificato" });
    }
    println!("# SCHEDA\n\n{}\n\n# COMPILATO\n\n{}", d.summary, store.document_markdown(id)?);
    Ok(())
}
