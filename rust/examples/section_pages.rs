//! Pagina dei paragrafi citati. Uso: section_pages <data_dir> <workspace> <doc> <num>...
fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    kba_core::workspace::set_data_dir(std::path::Path::new(&a[1]))?;
    let doc: i64 = a[3].parse()?;
    for n in &a[4..] {
        let p = kba_core::api::documents::section_page(a[2].clone(), doc, n.clone())?;
        let figs = match p {
            Some(p) => kba_core::api::documents::page_figures(a[2].clone(), doc, p)?.len(),
            None => 0,
        };
        println!("D{doc} §{n} → pagina {p:?}, {figs} figure");
    }
    Ok(())
}
