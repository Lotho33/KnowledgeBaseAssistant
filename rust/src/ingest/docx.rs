//! Documenti Word (.docx): paragrafi, titoli, elenchi e tabelle.

use std::io::Read;
use std::path::Path;

use anyhow::{Context, Result};
use quick_xml::events::Event;
use quick_xml::Reader;

pub fn extract(path: &Path) -> Result<(String, i64, Vec<String>)> {
    let file = std::fs::File::open(path)?;
    let mut zip = zip::ZipArchive::new(file).context("file .docx non valido")?;
    let mut xml = String::new();
    zip.by_name("word/document.xml")
        .context("word/document.xml mancante")?
        .read_to_string(&mut xml)?;
    Ok((document_xml_to_markdown(&xml)?, 1, vec![]))
}

pub fn document_xml_to_markdown(xml: &str) -> Result<String> {
    let mut reader = Reader::from_str(xml);
    let mut out = String::from("<!-- p:1 -->\n");
    let mut para = String::new();
    let mut style = String::new();
    let mut is_list = false;
    let mut in_text = false;
    // Tabelle: righe di celle; profondità per ignorare tabelle annidate.
    let mut table: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut cell = String::new();
    let mut table_depth = 0usize;

    loop {
        match reader.read_event()? {
            Event::Start(e) | Event::Empty(e) => match e.local_name().into_inner() {
                "tbl" => table_depth += 1,
                "tr" => row.clear(),
                "tc" => cell.clear(),
                "p" => {
                    para.clear();
                    style.clear();
                    is_list = false;
                }
                "pStyle" => {
                    for a in e.attributes().flatten() {
                        if a.key.local_name().into_inner() == "val" {
                            style = a.value.to_lowercase();
                        }
                    }
                }
                "numPr" => is_list = true,
                "t" => in_text = true,
                "tab" => para.push(' '),
                "br" => para.push(' '),
                _ => {}
            },
            Event::Text(t) if in_text => {
                para.push_str(AsRef::<str>::as_ref(&t));
            }
            Event::GeneralRef(r) if in_text => {
                para.push_str(&resolve_entity(AsRef::<str>::as_ref(&r)));
            }
            Event::End(e) => match e.local_name().into_inner() {
                "t" => in_text = false,
                "p" => {
                    let text = para.trim().to_string();
                    if table_depth > 0 {
                        if !text.is_empty() {
                            if !cell.is_empty() {
                                cell.push(' ');
                            }
                            cell.push_str(&text);
                        }
                    } else if !text.is_empty() {
                        let level = heading_from_style(&style);
                        if let Some(l) = level {
                            out.push_str(&format!("{} {}\n\n", "#".repeat(l + 1), text));
                        } else if is_list || style.contains("list") || style.contains("elenco") {
                            out.push_str(&format!("- {text}\n"));
                        } else {
                            out.push_str(&format!("{text}\n\n"));
                        }
                    }
                }
                "tc" => row.push(std::mem::take(&mut cell)),
                "tr" => table.push(std::mem::take(&mut row)),
                "tbl" => {
                    table_depth = table_depth.saturating_sub(1);
                    if table_depth == 0 {
                        out.push('\n');
                        out.push_str(&super::xlsx::rows_to_markdown(&table));
                        out.push('\n');
                        table.clear();
                    }
                }
                _ => {}
            },
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(out)
}

fn resolve_entity(name: &str) -> String {
    match name {
        "amp" => "&".into(),
        "lt" => "<".into(),
        "gt" => ">".into(),
        "quot" => "\"".into(),
        "apos" => "'".into(),
        n => n
            .strip_prefix("#x")
            .and_then(|h| u32::from_str_radix(h, 16).ok())
            .or_else(|| n.strip_prefix('#').and_then(|d| d.parse().ok()))
            .and_then(char::from_u32)
            .map(String::from)
            .unwrap_or_default(),
    }
}

/// "Heading1"/"Titolo1"/"Title" → livello.
fn heading_from_style(style: &str) -> Option<usize> {
    if style == "title" || style == "titolo" {
        return Some(1);
    }
    for prefix in ["heading", "titolo", "intestazione"] {
        if let Some(n) = style.strip_prefix(prefix) {
            return n.trim().parse::<usize>().ok().map(|n| n.clamp(1, 4));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paragraphs_headings_lists_tables() {
        let xml = r#"<w:document xmlns:w="w"><w:body>
<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Procedura</w:t></w:r></w:p>
<w:p><w:r><w:t>Testo </w:t></w:r><w:r><w:t>normale &amp; chiaro.</w:t></w:r></w:p>
<w:p><w:pPr><w:numPr/></w:pPr><w:r><w:t>Punto uno</w:t></w:r></w:p>
<w:tbl><w:tr><w:tc><w:p><w:r><w:t>A</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>B</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
</w:body></w:document>"#;
        let md = document_xml_to_markdown(xml).unwrap();
        assert!(md.contains("## Procedura"), "{md}");
        assert!(md.contains("Testo normale & chiaro."), "{md}");
        assert!(md.contains("- Punto uno"), "{md}");
        assert!(md.contains("| A | B |"), "{md}");
    }
}
