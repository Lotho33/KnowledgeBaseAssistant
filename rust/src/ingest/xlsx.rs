//! Fogli di calcolo → tabelle Markdown, un foglio per sezione.
//!
//! Le celle unite vengono riempite con il valore della cella in alto a sinistra,
//! così ogni riga della tabella è autosufficiente (fondamentale per un LLM).

use std::path::Path;

use anyhow::Result;
use calamine::{open_workbook_auto, Data, Reader};

/// Un foglio letto: nome e griglia (righe e colonne vuote tolte, celle unite riempite).
pub struct Sheet {
    pub name: String,
    pub rows: Vec<Vec<String>>,
}

/// Legge tutti i fogli. Le celle unite vengono riempite con il valore della
/// cella in alto a sinistra.
pub fn read_sheets(path: &Path) -> Result<(Vec<Sheet>, Vec<String>)> {
    let mut wb = open_workbook_auto(path)?;
    let mut warnings = Vec::new();
    let merged = merged_regions(path);
    let mut sheets = Vec::new();
    let names = wb.sheet_names().to_vec();
    for name in names.iter() {
        let range = match wb.worksheet_range(name) {
            Ok(r) => r,
            Err(e) => {
                warnings.push(format!("foglio \"{name}\" non leggibile: {e}"));
                sheets.push(Sheet { name: name.clone(), rows: vec![] });
                continue;
            }
        };
        let (h, w) = range.get_size();
        let (r0, c0) = range.start().unwrap_or((0, 0));
        let mut grid: Vec<Vec<String>> = (0..h)
            .map(|r| (0..w).map(|c| cell_text(range.get((r, c)))).collect())
            .collect();
        for (sheet, (sr, sc), (er, ec)) in merged.iter() {
            if sheet != name {
                continue;
            }
            let (Some(top), Some(left)) = (sr.checked_sub(r0), sc.checked_sub(c0)) else { continue };
            let (top, left) = (top as usize, left as usize);
            let Some(v) = grid.get(top).and_then(|r| r.get(left)).cloned() else { continue };
            for r in top..=((er - r0) as usize).min(h.saturating_sub(1)) {
                for c in left..=((ec - c0) as usize).min(w.saturating_sub(1)) {
                    if grid[r][c].is_empty() {
                        grid[r][c] = v.clone();
                    }
                }
            }
        }
        sheets.push(Sheet { name: name.clone(), rows: trim_grid(grid) });
    }
    Ok((sheets, warnings))
}

pub fn extract(path: &Path) -> Result<(String, i64, Vec<String>)> {
    let (sheets, warnings) = read_sheets(path)?;
    let mut md = String::new();
    for (i, sh) in sheets.iter().enumerate() {
        md.push_str(&format!("<!-- p:{} -->\n## Foglio: {}\n\n", i + 1, sh.name));
        if sh.rows.is_empty() {
            md.push_str("_(foglio vuoto)_\n\n");
        } else {
            md.push_str(&rows_to_markdown(&sh.rows));
            md.push('\n');
        }
    }
    Ok((md, sheets.len() as i64, warnings))
}

/// Celle unite di tutti i fogli: (foglio, (riga, col) inizio, (riga, col) fine).
fn merged_regions(path: &Path) -> Vec<(String, (u32, u32), (u32, u32))> {
    let Ok(mut xl) = calamine::open_workbook::<calamine::Xlsx<_>, _>(path) else {
        return vec![];
    };
    let names = xl.sheet_names().to_vec();
    let mut out = Vec::new();
    for name in names {
        for dim in xl.merge_cells_by_sheet_name(&name).unwrap_or_default() {
            out.push((name.clone(), dim.start, dim.end));
        }
    }
    out
}

fn cell_text(d: Option<&Data>) -> String {
    match d {
        None | Some(Data::Empty) => String::new(),
        Some(Data::Float(f)) => {
            if f.fract() == 0.0 && f.abs() < 1e15 {
                format!("{}", *f as i64)
            } else {
                // Arrotonda gli artefatti binari (20.050000000000004 → 20.05).
                let s = format!("{:.6}", f);
                s.trim_end_matches('0').trim_end_matches('.').to_string()
            }
        }
        Some(d) => d.to_string().replace('\n', " ").trim().to_string(),
    }
}

fn trim_grid(grid: Vec<Vec<String>>) -> Vec<Vec<String>> {
    let rows: Vec<Vec<String>> = grid
        .into_iter()
        .filter(|r| r.iter().any(|c| !c.is_empty()))
        .collect();
    let w = rows.iter().map(|r| r.len()).max().unwrap_or(0);
    let keep: Vec<usize> = (0..w)
        .filter(|&c| rows.iter().any(|r| r.get(c).is_some_and(|v| !v.is_empty())))
        .collect();
    rows.into_iter()
        .map(|r| keep.iter().map(|&c| r.get(c).cloned().unwrap_or_default()).collect())
        .collect()
}

pub fn rows_to_markdown(rows: &[Vec<String>]) -> String {
    let Some(w) = rows.iter().map(|r| r.len()).max().filter(|w| *w > 0) else {
        return String::new();
    };
    let esc = |s: &str| s.replace('|', "\\|");
    let mut out = String::new();
    for (i, r) in rows.iter().enumerate() {
        let cells: Vec<String> = (0..w).map(|c| esc(r.get(c).map(String::as_str).unwrap_or(""))).collect();
        out.push_str(&format!("| {} |\n", cells.join(" | ")));
        if i == 0 {
            out.push_str(&format!("|{}\n", "---|".repeat(w)));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floats_are_clean() {
        assert_eq!(cell_text(Some(&Data::Float(20.050000000000004))), "20.05");
        assert_eq!(cell_text(Some(&Data::Float(65.0))), "65");
    }

    #[test]
    fn markdown_table() {
        let md = rows_to_markdown(&[vec!["a".into(), "b".into()], vec!["1".into(), "x|y".into()]]);
        assert_eq!(md, "| a | b |\n|---|---|\n| 1 | x\\|y |\n");
    }
}
