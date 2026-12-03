//! Testo semplice, Markdown e CSV.

use std::path::Path;

use anyhow::Result;

fn read_lossy(path: &Path) -> Result<String> {
    let bytes = std::fs::read(path)?;
    Ok(match String::from_utf8(bytes) {
        Ok(s) => s,
        // File di Windows in codifica ANSI: Latin-1 come ripiego ragionevole.
        Err(e) => e.into_bytes().iter().map(|&b| b as char).collect(),
    })
}

pub fn extract_text(path: &Path) -> Result<(String, i64, Vec<String>)> {
    let s = read_lossy(path)?.replace("\r\n", "\n");
    Ok((s, 1, vec![]))
}

pub fn extract_csv(path: &Path) -> Result<(String, i64, Vec<String>)> {
    Ok((super::xlsx::rows_to_markdown(&csv_rows(path)?), 1, vec![]))
}

/// Righe di un CSV (separatore ; , o tab, scelto dalla prima riga).
pub fn csv_rows(path: &Path) -> Result<Vec<Vec<String>>> {
    let s = read_lossy(path)?;
    let first = s.lines().next().unwrap_or_default();
    let sep = [';', ',', '\t']
        .into_iter()
        .max_by_key(|c| first.matches(*c).count())
        .unwrap_or(',');
    let rows: Vec<Vec<String>> = s
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.split(sep).map(|c| c.trim().trim_matches('"').to_string()).collect())
        .collect();
    Ok(rows)
}
