//! Prova sul corpus reale del caso pilota. I documenti NON sono nel
//! repository: il test è ignorato di default e va lanciato in locale con
//!
//!     KBA_SAMPLES_DIR=../esempi cargo test --test real_corpus -- --ignored --nocapture

use kba_core::api::{app, documents};

#[test]
#[ignore = "richiede KBA_SAMPLES_DIR con documenti reali"]
fn import_real_corpus() {
    let samples = std::env::var("KBA_SAMPLES_DIR").expect("KBA_SAMPLES_DIR");
    let data = tempfile::tempdir().unwrap();
    app::init_app(data.path().to_string_lossy().to_string()).unwrap();
    let ws = app::list_workspaces().unwrap()[0].id.clone();

    let mut files: Vec<_> = std::fs::read_dir(&samples)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| kba_core::ingest::kind_of(p).is_some() && p.extension().unwrap() != "md")
        .collect();
    files.sort();
    for f in &files {
        let d = documents::import_document(ws.clone(), f.to_string_lossy().to_string())
            .unwrap_or_else(|e| panic!("{}: {e:#}", f.display()));
        println!(
            "D{} {:<70} {:>4} pag. ~{:>6} tok pinned={} avvisi={}",
            d.id, d.title, d.page_count, d.token_estimate, d.pinned, d.warnings.len()
        );
    }
    // Doppio import rifiutato.
    assert!(documents::import_document(ws.clone(), files[0].to_string_lossy().to_string()).is_err());

    let store = kba_core::workspace::open_store(&ws).unwrap();
    // Domande di prova: una per riga in $KBA_SAMPLES_DIR/questions.txt (privato).
    let questions: Vec<String> = std::fs::read_to_string(format!("{samples}/questions.txt"))
        .map(|s| s.lines().filter(|l| !l.trim().is_empty()).map(str::to_string).collect())
        .unwrap_or_else(|_| vec!["Di cosa parlano i documenti?".to_string()]);
    for q in &questions {
        let p = kba_core::answer::prepare(&store, None, q, 250_000).unwrap();
        let extracts = p.system.split("# Estratti da documenti consultabili").nth(1).unwrap_or("");
        println!(
            "\nDOMANDA: {q}\n  modalità {} · contesto ~{} token · estratti da doc. non fissati: {} caratteri",
            p.mode,
            p.context_tokens,
            extracts.len()
        );
        for line in extracts.lines().filter(|l| l.starts_with("<documento")).map(|l| l.split(" > ").nth(1).unwrap_or(l).split("\" file").next().unwrap_or("")).collect::<std::collections::BTreeSet<_>>() {
            println!("  {line}");
        }
    }
}
