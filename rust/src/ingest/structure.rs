//! Normalizzazione del testo estratto e ricostruzione della struttura.

use std::collections::HashMap;

use crate::store::NewSection;

const MAX_SECTION_CHARS: usize = 2500;

/// Converte il testo grezzo delle pagine (una stringa per pagina) in Markdown
/// canonico con marcatori di pagina. Restituisce anche gli avvisi di qualità.
pub fn pages_to_markdown(pages: &[String]) -> (String, Vec<String>) {
    let mut warnings = Vec::new();
    let repeated = repeated_lines(pages);
    let mut out = String::new();

    for (i, raw) in pages.iter().enumerate() {
        let n = i + 1;
        out.push_str(&format!("<!-- p:{n} -->\n"));

        let lines: Vec<String> = raw
            .lines()
            .map(normalize_spaces)
            .filter(|l| !repeated.contains_key(&fingerprint(l)))
            .collect();

        let text_chars: usize = lines.iter().map(|l| l.chars().count()).sum();
        if text_chars < 40 {
            warnings.push(format!(
                "pag. {n}: quasi nessun testo (probabile immagine o scansione)"
            ));
        }
        let words: Vec<&str> = lines.iter().flat_map(|l| l.split_whitespace()).collect();
        let fused = words.iter().filter(|w| w.chars().filter(|c| c.is_alphabetic()).count() > 22).count();
        if words.len() > 20 && fused * 50 > words.len() {
            warnings.push(format!("pag. {n}: possibili parole unite (estrazione imperfetta)"));
        }

        let is_toc = looks_like_toc(&lines);
        out.push_str(&reflow(&lines, is_toc));
        out.push('\n');
    }
    (out.trim_end().to_string() + "\n", warnings)
}

fn normalize_spaces(l: &str) -> String {
    let l = l.replace(['\u{a0}', '\t', '\r', '\u{feff}'], " ");
    l.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Impronta di una riga per riconoscere intestazioni/piè di pagina ripetuti:
/// le cifre vengono ignorate ("Pagina 3 di 9" == "Pagina 4 di 9").
fn fingerprint(l: &str) -> String {
    l.chars()
        .filter(|c| !c.is_ascii_digit() && !c.is_whitespace())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

fn repeated_lines(pages: &[String]) -> HashMap<String, usize> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    if pages.len() < 3 {
        return counts;
    }
    for p in pages {
        let lines: Vec<String> = p
            .lines()
            .map(normalize_spaces)
            .filter(|l| !l.is_empty())
            .collect();
        let edge: Vec<&String> = lines.iter().take(3).chain(lines.iter().rev().take(3)).collect();
        let mut seen = std::collections::HashSet::new();
        for l in edge {
            let f = fingerprint(l);
            if f.is_empty() || f.chars().count() > 120 {
                continue;
            }
            if seen.insert(f.clone()) {
                *counts.entry(f).or_default() += 1;
            }
        }
    }
    let threshold = (pages.len() / 2).max(3);
    counts.retain(|f, c| *c >= threshold || (f.is_empty()));
    counts
}

/// Numero di paragrafo all'inizio della riga, es. "19.1.1" → ["19","1","1"].
pub fn leading_number(l: &str) -> Option<(Vec<&str>, &str)> {
    let (num, rest) = l.split_once(' ')?;
    let num = num.trim_end_matches('.');
    let parts: Vec<&str> = num.split('.').collect();
    if parts.is_empty()
        || parts.len() > 4
        || !parts.iter().all(|p| !p.is_empty() && p.len() <= 2 && p.chars().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    Some((parts, rest.trim()))
}

fn is_upper_title(s: &str) -> bool {
    let letters: Vec<char> = s.chars().filter(|c| c.is_alphabetic()).collect();
    letters.len() >= 3
        && letters.iter().all(|c| !c.is_lowercase())
        && letters.len() * 10 >= s.chars().count() * 6
}

/// Livello di titolo della riga (1 = principale), se la riga è un titolo.
pub fn heading_level(l: &str) -> Option<usize> {
    let len = l.chars().count();
    if !(3..=90).contains(&len) || l.ends_with(',') || l.ends_with(';') {
        return None;
    }
    if let Some((parts, rest)) = leading_number(l) {
        // "19.0 RESI E RIMBORSI" → livello 1; "8.1 MERCI ACCETTATE" → livello 2.
        let significant = parts.iter().rposition(|p| p.trim_start_matches('0') != "").map_or(1, |i| i + 1);
        if is_upper_title(rest) || (rest.chars().count() <= 60 && !rest.ends_with('.') && rest.chars().next().is_some_and(|c| c.is_uppercase()) && parts.len() >= 2 && rest.split_whitespace().count() <= 8) {
            return Some(significant.clamp(1, 4));
        }
        return None;
    }
    if len <= 70 && is_upper_title(l) && !l.ends_with(':') {
        return Some(2);
    }
    None
}

fn looks_like_toc(lines: &[String]) -> bool {
    let non_empty: Vec<&String> = lines.iter().filter(|l| !l.is_empty()).collect();
    if non_empty.len() < 8 {
        return false;
    }
    let numbered = non_empty.iter().filter(|l| leading_number(l).is_some()).count();
    numbered * 10 >= non_empty.len() * 6
}

fn bullet(l: &str) -> Option<&str> {
    for b in ["•", "●", "▪", "◦", "\u{f0b7}", "-", "–", "*"] {
        if let Some(rest) = l.strip_prefix(b) {
            let rest = rest.trim_start();
            if !rest.is_empty() && (b != "-" || l.starts_with("- ")) {
                return Some(rest);
            }
        }
    }
    None
}

fn ends_sentence(l: &str) -> bool {
    l.ends_with(['.', ':', ';', '!', '?']) || l.ends_with(".)")
}

/// Ricompone le righe in paragrafi, titoli ed elenchi.
fn reflow(lines: &[String], is_toc: bool) -> String {
    let mut out = String::new();
    let mut para = String::new();

    let flush = |para: &mut String, out: &mut String| {
        if !para.is_empty() {
            out.push_str(para.trim());
            out.push_str("\n\n");
            para.clear();
        }
    };

    for l in lines {
        if l.is_empty() {
            flush(&mut para, &mut out);
            continue;
        }
        if is_toc {
            flush(&mut para, &mut out);
            out.push_str(&format!("- {l}\n"));
            continue;
        }
        if let Some(level) = heading_level(l) {
            flush(&mut para, &mut out);
            out.push_str(&format!("{} {}\n\n", "#".repeat(level + 1), l));
            continue;
        }
        if let Some(rest) = bullet(l) {
            flush(&mut para, &mut out);
            para.push_str("- ");
            para.push_str(rest);
            continue;
        }
        if leading_number(l).is_some() || is_list_marker(l) {
            // Paragrafo numerato (es. "19.1.1 Alternativamente…", "a) …"): nuovo paragrafo.
            flush(&mut para, &mut out);
            para.push_str(l);
            continue;
        }
        if para.is_empty() {
            para.push_str(l);
        } else if para.ends_with('-') && l.chars().next().is_some_and(|c| c.is_lowercase()) {
            para.pop();
            para.push_str(l);
        } else if ends_sentence(&para) && l.chars().next().is_some_and(|c| c.is_uppercase()) && para.chars().count() < 60 {
            flush(&mut para, &mut out);
            para.push_str(l);
        } else {
            para.push(' ');
            para.push_str(l);
        }
    }
    flush(&mut para, &mut out);
    out
}

fn is_list_marker(l: &str) -> bool {
    let mut it = l.chars();
    matches!((it.next(), it.next(), it.next()), (Some(c), Some(')'), Some(' ')) if c.is_alphanumeric())
}

/// Divide il Markdown canonico in sezioni per la ricerca e le citazioni.
///
/// Le tabelle grandi vengono spezzate in blocchi di righe; ogni blocco ripete
/// l'intestazione della tabella, così resta comprensibile da solo.
pub fn split_sections(title: &str, markdown: &str) -> Vec<NewSection> {
    let mut out = Vec::new();
    let mut stack: Vec<(usize, String)> = Vec::new();
    let mut page: Option<i64> = None;
    let mut start_page: Option<i64> = None;
    let mut buf = String::new();
    // Intestazione della tabella in corso (righe da ripetere nei blocchi).
    let mut table_header: Vec<String> = Vec::new();
    let mut in_table = false;
    let mut header_open = false;

    let path_of = |stack: &Vec<(usize, String)>| {
        std::iter::once(title.to_string())
            .chain(stack.iter().map(|(_, t)| t.clone()))
            .collect::<Vec<_>>()
            .join(" > ")
    };

    let mut flush = |buf: &mut String, stack: &Vec<(usize, String)>, start_page: Option<i64>| {
        let text = buf.trim();
        if text.chars().filter(|c| c.is_alphanumeric()).count() >= 20 {
            out.push(NewSection { path: path_of(stack), page: start_page, text: text.to_string() });
        }
        buf.clear();
    };

    for line in markdown.lines() {
        if let Some(n) = line.strip_prefix("<!-- p:").and_then(|r| r.strip_suffix(" -->")) {
            page = n.parse().ok();
            if buf.trim().is_empty() {
                start_page = page;
            }
            continue;
        }
        let hashes = line.chars().take_while(|c| *c == '#').count();
        if hashes > 0 && line[hashes..].starts_with(' ') {
            flush(&mut buf, &stack, start_page);
            start_page = page;
            in_table = false;
            let level = hashes;
            while stack.last().is_some_and(|(l, _)| *l >= level) {
                stack.pop();
            }
            stack.push((level, line[hashes..].trim().to_string()));
            continue;
        }

        let is_row = line.starts_with('|');
        if is_row && !in_table {
            in_table = true;
            header_open = true;
            table_header.clear();
        } else if !is_row {
            in_table = false;
        }
        if in_table && header_open {
            // Intestazione: prima riga, separatore e fino a 2 righe senza numeri.
            let is_sep = line.trim_start_matches('|').starts_with("---");
            let numeric = line.split('|').any(|c| {
                let c = c.trim();
                !c.is_empty() && c.chars().all(|ch| ch.is_ascii_digit() || ch == '.' || ch == ',')
            });
            if table_header.is_empty() || is_sep || (table_header.len() < 4 && !numeric) {
                table_header.push(line.to_string());
            } else {
                header_open = false;
            }
        }

        let over = buf.len() > MAX_SECTION_CHARS;
        if over && line.trim().is_empty() {
            flush(&mut buf, &stack, start_page);
            start_page = page;
        } else if over && in_table && !header_open {
            flush(&mut buf, &stack, start_page);
            start_page = page;
            for h in &table_header {
                buf.push_str(h);
                buf.push('\n');
            }
        }
        if buf.trim().is_empty() {
            start_page = page;
        }
        buf.push_str(line);
        buf.push('\n');
    }
    flush(&mut buf, &stack, start_page);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings() {
        assert_eq!(heading_level("19.0 RESI E RIMBORSI"), Some(1));
        assert_eq!(heading_level("8.1 MERCI ACCETTATE"), Some(2));
        assert_eq!(heading_level("REGOLE GENERALI"), Some(2));
        assert_eq!(heading_level("19.1.1 In alternativa, il magazzino di destinazione può registrare il reso parziale entro la data"), None);
        assert_eq!(heading_level("Il trasporto avviene entro 24 ore."), None);
    }

    #[test]
    fn removes_repeated_footer_and_reflows() {
        let words = ["alfa", "beta", "gamma", "delta"];
        let pages: Vec<String> = (1..=4)
            .map(|i| {
                let w = words[i - 1];
                format!("Manuale operativo\nIl testo {w} continua\nsulla riga {w} successiva.\n- primo punto {w}\n- secondo punto {w}\nVersione 1 - Pagina {i}")
            })
            .collect();
        let (md, warnings) = pages_to_markdown(&pages);
        assert!(!md.contains("Versione 1"), "{md}");
        assert!(!md.contains("Manuale operativo"), "{md}");
        assert!(md.contains("Il testo beta continua sulla riga beta successiva."), "{md}");
        assert!(md.contains("- primo punto beta"));
        assert!(md.contains("<!-- p:3 -->"));
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    #[test]
    fn large_tables_are_chunked_with_header() {
        let mut md = String::from("<!-- p:1 -->\n## Foglio: Tariffe\n\n| Regione | Prov | Full |\n|---|---|---|\n| | | 1-3 |\n");
        for i in 0..400 {
            md.push_str(&format!("| Regione{i} | P{i} | {i}.50 |\n"));
        }
        let s = split_sections("Listino", &md);
        assert!(s.len() > 3, "{}", s.len());
        for sec in &s {
            assert!(sec.text.starts_with("| Regione | Prov | Full |\n|---|---|---|\n| | | 1-3 |"), "{}", &sec.text[..80]);
            assert_eq!(sec.path, "Listino > Foglio: Tariffe");
        }
        assert!(s.last().unwrap().text.contains("Regione399"));
    }

    #[test]
    fn sections_track_headings_and_pages() {
        let md = "<!-- p:1 -->\n## 1.0 PREMESSA\n\nTesto della premessa abbastanza lungo da contare.\n\n<!-- p:2 -->\n### 1.1 SCOPO\n\nLo scopo del documento è descrivere le regole.\n";
        let s = split_sections("Regolamento", md);
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].path, "Regolamento > 1.0 PREMESSA");
        assert_eq!(s[0].page, Some(1));
        assert_eq!(s[1].path, "Regolamento > 1.0 PREMESSA > 1.1 SCOPO");
        assert_eq!(s[1].page, Some(2));
    }
}
