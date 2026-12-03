//! Riepilogo dei collegamenti di un workspace (solo numeri, niente testo).
//!
//! cargo run --example links_report -- <data_dir> <workspace> [id_documento]

use kba_core::{links::Graph, workspace};

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    workspace::set_data_dir(std::path::Path::new(&a[0]))?;
    let store = workspace::open_store(&a[1])?;
    let t = std::time::Instant::now();
    let g = Graph::build(&store)?;
    eprintln!("grafo in {:.0} ms", t.elapsed().as_secs_f64() * 1000.0);
    for d in store.list_documents()? {
        let out = g.refs.iter().filter(|r| r.from_doc == d.id).count();
        let inc = g.refs.iter().filter(|r| r.to_doc == d.id && r.from_doc != d.id).count();
        let rel: Vec<String> = g.related_to(d.id).iter().map(|(id, o, i)| format!("D{id}{}{}", if *o { "→" } else { "" }, if *i { "←" } else { "" })).collect();
        println!("D{}: rimandi {out}, citato da altri {inc}, collegati [{}]", d.id, rel.join(" "));
    }
    if let Some(id) = a.get(2).and_then(|s| s.parse::<i64>().ok()) {
        let mut targets: Vec<String> = g.refs.iter().filter(|r| r.from_doc == id).map(|r| format!("D{}§{}", r.to_doc, r.to_number)).collect();
        targets.dedup();
        println!("bersagli: {}", targets.join(" "));
        let md = g.linkify(id).unwrap_or_default();
        println!("righe «Citato da»: {}", md.matches("↩ Citato da").count());
    }
    Ok(())
}
