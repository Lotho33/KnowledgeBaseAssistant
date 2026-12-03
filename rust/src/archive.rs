//! Archivio consultabile: i fogli di calcolo diventano tabelle SQLite vere,
//! che il modello interroga solo quando servono (strumenti `cerca_archivio`
//! e `interroga_archivio`) invece di leggerle a ogni domanda.
//!
//! File: `<workspace>/archivio.sqlite`, separato dalla knowledge base e
//! aperto in sola lettura quando lo interroga il modello.
//!
//! Ogni foglio diventa una tabella `D<id>_<foglio>`; le intestazioni su più
//! righe (es. servizio / formato / quantità) vengono unite in nomi di
//! colonna completi («TARIFFA BASE · Piccolo · 1-5»).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use rusqlite::{params, Connection, OpenFlags};

use crate::store::Store;

pub const FILE: &str = "archivio.sqlite";

const META: &str = r#"
CREATE TABLE IF NOT EXISTS _documenti (
    documento INTEGER PRIMARY KEY,
    sha       TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS _tabelle (
    nome      TEXT PRIMARY KEY,
    documento INTEGER NOT NULL,
    foglio    TEXT NOT NULL,
    pagina    INTEGER NOT NULL,
    colonne   TEXT NOT NULL,
    righe     INTEGER NOT NULL
);
CREATE VIRTUAL TABLE IF NOT EXISTS _righe USING fts5(
    tabella UNINDEXED, riga UNINDEXED, testo,
    tokenize='unicode61 remove_diacritics 2'
);
"#;

/// Una tabella dell'archivio.
#[derive(Debug, Clone)]
pub struct TableInfo {
    pub name: String,
    pub document: i64,
    pub sheet: String,
    pub page: i64,
    /// (nome SQL, nome originale)
    pub columns: Vec<(String, String)>,
    pub rows: i64,
}

pub fn path(store: &Store) -> PathBuf {
    store.dir.join(FILE)
}

fn open_rw(store: &Store) -> Result<Connection> {
    let c = Connection::open(path(store))?;
    c.busy_timeout(std::time::Duration::from_secs(10))?;
    c.execute_batch(META)?;
    Ok(c)
}

/// Connessione in sola lettura, per le query scritte dal modello.
pub fn open_ro(dir: &Path) -> Result<Connection> {
    let c = Connection::open_with_flags(
        dir.join(FILE),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    c.pragma_update(None, "query_only", true)?;
    Ok(c)
}

fn is_tabular(kind: &str) -> bool {
    matches!(kind, "xlsx" | "xlsm" | "xls" | "ods" | "csv")
}

/// Costruisce (o aggiorna) le tabelle di tutti i fogli di calcolo del
/// workspace; toglie quelle dei documenti eliminati. Veloce se nulla è cambiato.
pub fn ensure(store: &Store) -> Result<()> {
    let docs: Vec<(i64, String, String, String)> = store
        .conn
        .prepare("SELECT id, kind, original_path, sha256 FROM document")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<Result<_, _>>()?;
    let tabular: Vec<_> = docs.iter().filter(|d| is_tabular(&d.1)).collect();
    if tabular.is_empty() && !path(store).exists() {
        return Ok(());
    }
    let mut c = open_rw(store)?;
    let built: Vec<(i64, String)> = c
        .prepare("SELECT documento, sha FROM _documenti")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    for (id, _) in &built {
        if !tabular.iter().any(|d| d.0 == *id) {
            drop_document(&mut c, *id)?;
        }
    }
    for (id, kind, rel, sha) in tabular {
        if built.iter().any(|(b, s)| b == id && s == sha) {
            continue;
        }
        let file = store.dir.join(rel);
        let sheets = if kind == "csv" {
            vec![crate::ingest::xlsx::Sheet {
                name: "CSV".into(),
                rows: crate::ingest::text::csv_rows(&file)?,
            }]
        } else {
            crate::ingest::xlsx::read_sheets(&file)?.0
        };
        build_document(&mut c, *id, sha, &sheets)?;
    }
    Ok(())
}

fn drop_document(c: &mut Connection, id: i64) -> Result<()> {
    let tx = c.transaction()?;
    let names: Vec<String> = tx
        .prepare("SELECT nome FROM _tabelle WHERE documento = ?1")?
        .query_map([id], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    for n in &names {
        tx.execute_batch(&format!("DROP TABLE IF EXISTS \"{n}\";"))?;
        tx.execute("DELETE FROM _righe WHERE tabella = ?1", [n])?;
    }
    tx.execute("DELETE FROM _tabelle WHERE documento = ?1", [id])?;
    tx.execute("DELETE FROM _documenti WHERE documento = ?1", [id])?;
    tx.commit()?;
    Ok(())
}

fn insert_table(
    tx: &rusqlite::Transaction,
    name: &str,
    id: i64,
    sheet_name: &str,
    page: i64,
    headers: &[String],
    data: &[Vec<String>],
) -> Result<()> {
    let mut cols_used = BTreeSet::new();
    let columns: Vec<(String, String)> = headers
        .iter()
        .enumerate()
        .map(|(j, h)| {
            let base = if h.is_empty() { format!("colonna_{}", j + 1) } else { sql_ident(h) };
            (unique(&mut cols_used, &base), if h.is_empty() { format!("colonna {}", j + 1) } else { h.clone() })
        })
        .collect();
    let defs = std::iter::once("\"riga\" INTEGER PRIMARY KEY".to_string())
        .chain(columns.iter().map(|(n, _)| format!("\"{n}\"")))
        .collect::<Vec<_>>()
        .join(", ");
    tx.execute_batch(&format!("CREATE TABLE \"{name}\" ({defs});"))?;
    let placeholders = (0..=columns.len()).map(|k| format!("?{}", k + 1)).collect::<Vec<_>>().join(", ");
    let mut ins = tx.prepare(&format!("INSERT INTO \"{name}\" VALUES ({placeholders})"))?;
    let mut fts = tx.prepare("INSERT INTO _righe(tabella, riga, testo) VALUES (?1, ?2, ?3)")?;
    for (k, row) in data.iter().enumerate() {
        let n = (k + 1) as i64;
        let mut values: Vec<rusqlite::types::Value> = vec![n.into()];
        for j in 0..columns.len() {
            values.push(typed(row.get(j).map(String::as_str).unwrap_or("")));
        }
        ins.execute(rusqlite::params_from_iter(values))?;
        fts.execute(params![name, n, format!("{sheet_name} {}", row.join(" "))])?;
    }
    tx.execute(
        "INSERT INTO _tabelle(nome, documento, foglio, pagina, colonne, righe) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![name, id, sheet_name, page, serde_json::to_string(&columns)?, data.len() as i64],
    )?;
    Ok(())
}

fn build_document(c: &mut Connection, id: i64, sha: &str, sheets: &[crate::ingest::xlsx::Sheet]) -> Result<()> {
    drop_document(c, id)?;
    let tx = c.transaction()?;
    let mut used = BTreeSet::new();
    for (i, sh) in sheets.iter().enumerate() {
        for block in segment(&sh.rows) {
            let sheet_name = match &block.label {
                Some(l) => format!("{} — {l}", sh.name),
                None => sh.name.clone(),
            };
            let base = match &block.label {
                Some(l) => format!("D{id}_{}_{}", sql_ident(&sh.name), sql_ident(l)),
                None => format!("D{id}_{}", sql_ident(&sh.name)),
            };
            let name = unique(&mut used, &base);
            insert_table(&tx, &name, id, &sheet_name, (i + 1) as i64, &block.headers, &block.rows)?;
        }
    }
    tx.execute("INSERT OR REPLACE INTO _documenti(documento, sha) VALUES (?1, ?2)", params![id, sha])?;
    tx.commit()?;
    Ok(())
}

/// Numeri come numeri (così i confronti e le somme in SQL funzionano).
fn typed(s: &str) -> rusqlite::types::Value {
    let t = s.trim();
    if t.is_empty() {
        return rusqlite::types::Value::Null;
    }
    if let Ok(i) = t.parse::<i64>() {
        return i.into();
    }
    if let Ok(f) = t.parse::<f64>() {
        return f.into();
    }
    t.to_string().into()
}

fn unique(used: &mut BTreeSet<String>, base: &str) -> String {
    let mut n = base.to_string();
    let mut k = 2;
    while !used.insert(n.to_lowercase()) {
        n = format!("{base}_{k}");
        k += 1;
    }
    n
}

/// Identificatore SQL leggibile: lettere, cifre e `_`.
pub fn sql_ident(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        let c = match c {
            'à' | 'á' | 'À' => 'a',
            'è' | 'é' | 'È' | 'É' => 'e',
            'ì' | 'í' => 'i',
            'ò' | 'ó' => 'o',
            'ù' | 'ú' => 'u',
            c => c,
        };
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    let out = out.trim_matches('_').chars().take(60).collect::<String>();
    if out.is_empty() { "x".into() } else { out }
}

fn is_number(s: &str) -> bool {
    let t = s.trim().trim_end_matches('%').replace(',', ".");
    !t.is_empty() && t.parse::<f64>().is_ok()
}

fn numeric_ratio(r: &[String]) -> f64 {
    let filled: Vec<&String> = r.iter().filter(|c| !c.trim().is_empty()).collect();
    if filled.is_empty() {
        return 0.0;
    }
    filled.iter().filter(|c| is_number(c)).count() as f64 / filled.len() as f64
}

/// Riga-titolo: un'unica cella (spesso unita su tutta la larghezza).
fn is_title(r: &[String]) -> bool {
    let filled: Vec<&str> = r.iter().map(|c| c.trim()).filter(|c| !c.is_empty()).collect();
    !filled.is_empty() && !is_number(filled[0]) && filled.iter().all(|c| *c == filled[0]) && r.len() >= 3
}

/// Riga d'intestazione dentro un foglio numerico: niente numeri, almeno 3 celle.
fn is_header_like(r: &[String]) -> bool {
    r.iter().filter(|c| !c.trim().is_empty()).count() >= 3 && numeric_ratio(r) == 0.0 && !is_title(r)
}

/// Valori consecutivi uguali (celle unite) ridotti a uno.
fn collapse(r: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for c in r {
        let c = c.trim();
        if !c.is_empty() && out.last().map(String::as_str) != Some(c) {
            out.push(c.to_string());
        }
    }
    out
}

/// Intestazioni su più righe → un nome per colonna: i valori diversi
/// dall'alto in basso uniti con « · ».
fn merge_headers(header_rows: &[Vec<String>], width: usize) -> Vec<String> {
    (0..width)
        .map(|c| {
            let mut parts: Vec<String> = Vec::new();
            for r in header_rows {
                let v = r.get(c).map(|s| s.trim()).unwrap_or("");
                if !v.is_empty() && !parts.iter().any(|p| p == v) {
                    parts.push(v.to_string());
                }
            }
            parts.join(" · ")
        })
        .collect()
}

/// Un blocco omogeneo di un foglio: diventa una tabella.
#[derive(Debug, Clone)]
pub struct SheetBlock {
    /// Etichetta che distingue il blocco (es. «SERVIZIO RAPIDO»,
    /// «Spese accessorie»); None se il foglio ha un solo blocco.
    pub label: Option<String>,
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

/// Divide un foglio in blocchi. Nei fogli numerici (tariffe) un nuovo gruppo
/// di intestazioni diverso dal precedente apre un nuovo blocco, mentre le
/// intestazioni ripetute (cambio pagina) vengono saltate; una riga-titolo
/// («Spese accessorie») apre un blocco voce/valore. Nei fogli di solo testo
/// la prima riga è l'intestazione.
pub fn segment(rows: &[Vec<String>]) -> Vec<SheetBlock> {
    let width = rows.iter().map(|r| r.len()).max().unwrap_or(0);
    let numeric_rows = rows.iter().filter(|r| numeric_ratio(r) >= 0.3).count();
    if rows.is_empty() {
        return vec![];
    }
    if numeric_rows * 5 < rows.len() {
        // Foglio testuale (elenchi, condizioni): intestazione = prima riga.
        return vec![SheetBlock {
            label: None,
            headers: merge_headers(&rows[..1], width),
            rows: rows[1..].to_vec(),
        }];
    }

    #[derive(Default)]
    struct Raw {
        titles: Vec<String>,
        header_rows: Vec<Vec<String>>,
        rows: Vec<Vec<String>>,
    }
    let filled = |r: &[String]| r.iter().filter(|c| !c.trim().is_empty()).count();
    let mut blocks: Vec<Raw> = Vec::new();
    // Righe di testo consecutive (titoli e intestazioni) in attesa dei dati.
    let mut group: Vec<Vec<String>> = Vec::new();
    for r in rows {
        let title = is_title(r);
        let header = is_header_like(r);
        if title || header {
            if group.is_empty() {
                if let Some(cur) = blocks.last_mut() {
                    let dense = cur.header_rows.iter().map(|h| filled(h)).max().unwrap_or(0);
                    if header && cur.header_rows.contains(r) {
                        continue; // intestazione ripetuta (cambio pagina)
                    }
                    if header && !cur.header_rows.is_empty() && (filled(r) as f64) < 0.6 * dense as f64 {
                        cur.rows.push(r.clone()); // riga di testo rada dentro la tabella
                        continue;
                    }
                }
            }
            group.push(r.clone());
            continue;
        }
        if group.is_empty() {
            if blocks.is_empty() {
                blocks.push(Raw::default());
            }
            blocks.last_mut().unwrap().rows.push(r.clone());
            continue;
        }
        // Fine di un gruppo di intestazioni: inizia una nuova tabella.
        let dense = group.iter().filter(|g| !is_title(g)).map(|g| filled(g)).max().unwrap_or(0);
        let mut b = Raw::default();
        for g in group.drain(..) {
            if is_title(&g) {
                b.titles.push(g.iter().find(|c| !c.trim().is_empty()).unwrap().trim().to_string());
            } else if (filled(&g) as f64) >= 0.6 * dense as f64 {
                b.header_rows.push(g);
            } else {
                b.rows.push(g);
            }
        }
        b.rows.push(r.clone());
        blocks.push(b);
    }
    if !group.is_empty() {
        // Righe di testo finali (note): restano nell'ultima tabella.
        match blocks.last_mut() {
            Some(b) => b.rows.extend(group),
            None => blocks.push(Raw { rows: group, ..Default::default() }),
        }
    }
    blocks.retain(|b| !b.rows.is_empty());

    let n = blocks.len();
    blocks
        .into_iter()
        .map(|b| {
            let label = if n <= 1 {
                None
            } else if !b.titles.is_empty() {
                Some(b.titles.join(" — "))
            } else if let Some(h) = b.header_rows.first() {
                most_frequent(h)
            } else {
                Some("note".into())
            };
            if b.header_rows.is_empty() {
                // Blocco voce/valore: celle unite ridotte, colonne generiche.
                let rows: Vec<Vec<String>> = b.rows.iter().map(|r| collapse(r)).collect();
                let w = rows.iter().map(|r| r.len()).max().unwrap_or(0);
                let names = ["voce", "valore", "dettaglio"];
                let headers = (0..w)
                    .map(|k| names.get(k).map(|s| s.to_string()).unwrap_or(format!("colonna {}", k + 1)))
                    .collect();
                SheetBlock { label, headers, rows }
            } else {
                unfold(SheetBlock { label, headers: merge_headers(&b.header_rows, width), rows: b.rows })
            }
        })
        .collect()
}

/// Elenchi affiancati (stesse colonne ripetute: «Provincia | A | B | Provincia
/// | A | B») → uno sotto l'altro, così ogni riga è un record.
fn unfold(b: SheetBlock) -> SheetBlock {
    let w = b.headers.len();
    let Some(p) = (1..=w / 2).find(|p| w.is_multiple_of(*p) && (0..w).all(|c| b.headers[c] == b.headers[c % p])) else {
        return b;
    };
    if b.headers[..p].iter().any(|h| h.is_empty()) {
        return b;
    }
    let mut rows = Vec::new();
    for chunk in 0..w / p {
        for r in &b.rows {
            let part: Vec<String> = (0..p).map(|k| r.get(chunk * p + k).cloned().unwrap_or_default()).collect();
            let filled: Vec<&String> = part.iter().filter(|c| !c.trim().is_empty()).collect();
            // Righe vuote e lettere-indice («A», «B») tolte.
            if filled.is_empty() || (filled.len() == 1 && filled[0].trim().chars().count() <= 2) {
                continue;
            }
            rows.push(part);
        }
    }
    SheetBlock { label: b.label, headers: b.headers[..p].to_vec(), rows }
}

fn most_frequent(r: &[String]) -> Option<String> {
    let mut counts: std::collections::BTreeMap<&str, usize> = Default::default();
    for c in r.iter().map(|c| c.trim()).filter(|c| !c.is_empty()) {
        *counts.entry(c).or_default() += 1;
    }
    counts.into_iter().max_by_key(|(_, n)| *n).map(|(v, _)| v.to_string())
}

pub fn tables(dir: &Path) -> Result<Vec<TableInfo>> {
    if !dir.join(FILE).exists() {
        return Ok(vec![]);
    }
    let c = open_ro(dir)?;
    let mut st = c.prepare("SELECT nome, documento, foglio, pagina, colonne, righe FROM _tabelle ORDER BY documento, pagina")?;
    let rows = st.query_map([], |r| {
        let cols: String = r.get(4)?;
        Ok(TableInfo {
            name: r.get(0)?,
            document: r.get(1)?,
            sheet: r.get(2)?,
            page: r.get(3)?,
            columns: serde_json::from_str(&cols).unwrap_or_default(),
            rows: r.get(5)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Descrizione delle tabelle per il prompt: le tabelle con le stesse colonne
/// (es. un listino per ogni deposito) sono raggruppate per non ripetere le colonne.
pub fn describe_tables(tables: &[TableInfo]) -> String {
    let mut groups: Vec<(&Vec<(String, String)>, Vec<&TableInfo>)> = Vec::new();
    for t in tables {
        match groups.iter_mut().find(|(c, _)| **c == t.columns) {
            Some((_, v)) => v.push(t),
            None => groups.push((&t.columns, vec![t])),
        }
    }
    let mut out = String::new();
    for (cols, ts) in groups {
        for t in &ts {
            out.push_str(&format!("- `{}` — D{} p.{} «{}», {} righe\n", t.name, t.document, t.page, t.sheet, t.rows));
        }
        out.push_str(&format!(
            "  colonne{}: `riga`, {}\n",
            if ts.len() > 1 { " (uguali per le tabelle sopra)" } else { "" },
            cols.iter()
                .map(|(n, o)| if sql_ident(o) == *n { format!("`{n}`") } else { format!("`{n}` ({o})") })
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    out
}

/// Strumenti per consultare l'archivio.
pub fn tools() -> Vec<crate::llm::Tool> {
    use serde_json::json;
    vec![
        crate::llm::Tool {
            name: "cerca_archivio".into(),
            description: "Cerca a parole chiave nelle righe delle tabelle dell'archivio (es. una provincia, \
                una località, un codice, una voce di costo). Restituisce le righe trovate con tabella, numero \
                di riga e tutte le colonne. Usalo SOLO per valori che stanno nelle tabelle elencate \
                (tariffe, tempi, codici, elenchi): regole e procedure sono già nel contesto, non qui."
                .into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "testo": { "type": "string", "description": "Parole da cercare" },
                    "documento": { "type": "integer", "description": "Facoltativo: solo questo documento (numero n di D<n>)" }
                },
                "required": ["testo"]
            }),
        },
        crate::llm::Tool {
            name: "interroga_archivio".into(),
            description: "Esegue una query SQL SELECT (SQLite, sola lettura) sulle tabelle dell'archivio, \
                per leggere valori esatti, filtrare o confrontare. Usa i nomi di tabella e colonna esatti \
                elencati nel prompt, tra virgolette doppie se serve. Massimo 100 righe."
                .into(),
            parameters: json!({
                "type": "object",
                "properties": { "sql": { "type": "string", "description": "Una sola istruzione SELECT" } },
                "required": ["sql"]
            }),
        },
    ]
}

/// Esegue uno strumento chiamato dal modello; gli errori tornano come testo,
/// così il modello può correggersi.
pub fn run_tool(dir: &Path, name: &str, args: &serde_json::Value) -> String {
    let res = match name {
        "cerca_archivio" => search(
            dir,
            args["testo"].as_str().unwrap_or_default(),
            args["documento"].as_i64(),
            15,
        ),
        "interroga_archivio" => query(dir, args["sql"].as_str().unwrap_or_default()),
        _ => Err(anyhow::anyhow!("strumento sconosciuto: {name}")),
    };
    res.unwrap_or_else(|e| format!("Errore: {e:#}"))
}

// ---- strumenti per il modello -------------------------------------------------

/// Ricerca a parole chiave nelle righe di tutte le tabelle.
pub fn search(dir: &Path, query: &str, document: Option<i64>, limit: usize) -> Result<String> {
    let c = open_ro(dir)?;
    let tables = tables(dir)?;
    let words: Vec<String> = query
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| format!("\"{}\"", w.replace('"', "")))
        .collect();
    if words.is_empty() {
        bail!("ricerca vuota");
    }
    // Prima tutte le parole (AND), poi almeno una (OR) se non trova nulla.
    let mut out = String::new();
    for op in [" AND ", " OR "] {
        let q = words.join(op);
        let mut st = c.prepare(
            "SELECT tabella, riga FROM _righe WHERE _righe MATCH ?1 ORDER BY bm25(_righe) LIMIT 200",
        )?;
        let hits: Vec<(String, i64)> = st
            .query_map([&q], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        let mut n = 0;
        for (table, row) in hits {
            let Some(t) = tables.iter().find(|t| t.name == table) else { continue };
            if document.is_some_and(|d| d != t.document) {
                continue;
            }
            out.push_str(&format_row(&c, t, row)?);
            n += 1;
            if n >= limit {
                break;
            }
        }
        if n > 0 {
            break;
        }
    }
    if out.is_empty() {
        out = format!("Nessuna riga trovata per «{query}».");
    }
    Ok(out)
}

fn format_row(c: &Connection, t: &TableInfo, row: i64) -> Result<String> {
    let cols = t.columns.iter().map(|(n, _)| format!("\"{n}\"")).collect::<Vec<_>>().join(", ");
    let values: Vec<Option<String>> = c.query_row(
        &format!("SELECT {cols} FROM \"{}\" WHERE riga = ?1", t.name),
        [row],
        |r| (0..t.columns.len()).map(|k| r.get::<_, rusqlite::types::Value>(k).map(value_text)).collect(),
    )?;
    let cells: Vec<String> = t
        .columns
        .iter()
        .zip(values)
        .filter_map(|((_, orig), v)| v.map(|v| format!("{orig}: {v}")))
        .collect();
    Ok(format!("[D{} p.{} «{}» riga {}] {}\n", t.document, t.page, t.sheet, row, cells.join("; ")))
}

fn value_text(v: rusqlite::types::Value) -> Option<String> {
    use rusqlite::types::Value::*;
    match v {
        Null => None,
        Integer(i) => Some(i.to_string()),
        Real(f) => Some({
            let s = format!("{f:.6}");
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        }),
        Text(s) => Some(s),
        Blob(_) => Some("<dati>".into()),
    }
}

/// Esegue una SELECT scritta dal modello (sola lettura, risultato limitato).
pub fn query(dir: &Path, sql: &str) -> Result<String> {
    let sql = sql.trim().trim_end_matches(';').trim();
    let lower = sql.to_lowercase();
    if !(lower.starts_with("select") || lower.starts_with("with")) || sql.contains(';') {
        bail!("è consentita una sola istruzione SELECT");
    }
    let c = open_ro(dir)?;
    let mut st = c.prepare(&format!("SELECT * FROM ({sql}) LIMIT 101")).context("query non valida")?;
    let names: Vec<String> = st.column_names().map(|s| s.to_string()).collect();
    let mut rows = st.query([])?;
    let mut out = format!("{}\n", names.join(" | "));
    let mut n = 0;
    while let Some(r) = rows.next()? {
        n += 1;
        if n > 100 {
            out.push_str("… (risultato troncato a 100 righe: restringi la query)\n");
            break;
        }
        let cells: Vec<String> = (0..names.len())
            .map(|k| r.get::<_, rusqlite::types::Value>(k).ok().and_then(value_text).unwrap_or_default())
            .collect();
        out.push_str(&cells.join(" | "));
        out.push('\n');
        if out.len() > 20_000 {
            out.push_str("… (risultato troncato)\n");
            break;
        }
    }
    if n == 0 {
        out.push_str("(nessuna riga)\n");
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn multi_row_headers_are_merged() {
        let rows = vec![
            r(&["ZONA", "SIGLA", "BASE", "BASE"]),
            r(&["ZONA", "SIGLA", "Piccolo", "Piccolo"]),
            r(&["ZONA", "SIGLA", "1-5", "6+"]),
            r(&["NORD", "N1", "12.4", "11.9"]),
            r(&["NORD", "N2", "13.7", "13.1"]),
        ];
        let b = segment(&rows);
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].headers, vec!["ZONA", "SIGLA", "BASE · Piccolo · 1-5", "BASE · Piccolo · 6+"]);
        assert_eq!(b[0].rows.len(), 2);
    }

    #[test]
    fn text_only_sheet_has_one_header_row() {
        let rows = vec![r(&["Zona", "Livello"]), r(&["Alfa", "uno"]), r(&["Beta", "due"])];
        let b = segment(&rows);
        assert_eq!(b[0].headers, vec!["Zona", "Livello"]);
        assert_eq!(b[0].rows.len(), 2);
    }

    #[test]
    fn blocks_repeated_headers_and_summaries() {
        let h1 = r(&["ZONA", "SIGLA", "BASE", "BASE"]);
        let h2 = r(&["ZONA", "SIGLA", "Piccolo", "Grande"]);
        let n1 = r(&["ZONA", "SIGLA", "RAPIDO", "RAPIDO"]);
        let rows = vec![
            h1.clone(), h2.clone(),
            r(&["NORD", "N1", "10", "20"]),
            h1.clone(), h2.clone(), // ripetuta per cambio pagina
            r(&["SUD", "S1", "11", "21"]),
            r(&["Spese accessorie", "Spese accessorie", "Spese accessorie", "Spese accessorie"]),
            r(&["Diritto fisso", "Diritto fisso", "3.2", "a collo"]),
            n1.clone(), h2.clone(),
            r(&["NORD", "N1", "14", "24"]),
        ];
        let b = segment(&rows);
        assert_eq!(b.len(), 3, "{b:?}");
        assert_eq!(b[0].label.as_deref(), Some("BASE"));
        assert_eq!(b[0].rows.len(), 2);
        assert_eq!(b[0].headers[2], "BASE · Piccolo");
        assert_eq!(b[1].label.as_deref(), Some("Spese accessorie"));
        assert_eq!(b[1].rows[0], r(&["Diritto fisso", "3.2", "a collo"]));
        assert_eq!(b[2].label.as_deref(), Some("RAPIDO"));
        assert_eq!(b[2].headers[3], "RAPIDO · Grande");
        assert_eq!(b[2].rows, vec![r(&["NORD", "N1", "14", "24"])]);
    }

    #[test]
    fn titled_blocks_and_sparse_rows() {
        let e = String::new;
        let rows = vec![
            vec![e(), e(), "DEPOSITO A".into(), "DEPOSITO A".into(), "DEPOSITO A".into()],
            vec![e(), e(), "Piccolo".into(), "Medio".into(), "Grande".into()],
            r(&["001 - 002", "Z1", "10.5", "20", "30"]),
            vec![e(), e(), "DEPOSITO B".into(), "DEPOSITO B".into(), "DEPOSITO B".into()],
            vec![e(), e(), "Piccolo".into(), "Medio".into(), "Grande".into()],
            r(&["003", "Z2", "11", "21", "31"]),
        ];
        let b = segment(&rows);
        assert_eq!(b.len(), 2, "{b:?}");
        assert_eq!(b[0].label.as_deref(), Some("DEPOSITO A"));
        assert_eq!(b[1].headers[4], "Grande");
        assert_eq!(b[1].rows.len(), 1);

        // Tabella affiancata con righe-lettera rade: una sola tabella.
        let rows = vec![
            r(&["TEMPI", "TEMPI", "TEMPI", "TEMPI", "TEMPI", "TEMPI"]),
            r(&["Citta", "Veloce", "Normale", "Citta", "Veloce", "Normale"]),
            r(&["A", "", "", "M", "", ""]),
            r(&["Ancona", "24", "48", "Modena", "24", "48"]),
            r(&["B", "", "", "N", "", ""]),
            r(&["Bergamo", "24", "72", "Napoli", "48", "72"]),
        ];
        let b = segment(&rows);
        assert_eq!(b.len(), 1, "{b:?}");
        assert_eq!(b[0].headers, vec!["Citta", "Veloce", "Normale"]);
        assert_eq!(b[0].rows, vec![r(&["Ancona", "24", "48"]), r(&["Bergamo", "24", "72"]), r(&["Modena", "24", "48"]), r(&["Napoli", "48", "72"])]);
    }

    #[test]
    fn build_search_and_query() {
        let dir = tempfile::tempdir().unwrap();
        let mut c = Connection::open(dir.path().join(FILE)).unwrap();
        c.execute_batch(META).unwrap();
        let sheet = crate::ingest::xlsx::Sheet {
            name: "Listino Nord".into(),
            rows: vec![
                r(&["Zona", "Sigla", "Tariffa · Piccolo", "Tariffa · Grande"]),
                r(&["Nord", "N1", "12.4", "60"]),
                r(&["Sud", "S1", "47.3", "70.5"]),
            ],
        };
        build_document(&mut c, 3, "sha", &[sheet]).unwrap();
        drop(c);

        let t = tables(dir.path()).unwrap();
        assert_eq!(t[0].name, "D3_Listino_Nord");
        assert_eq!(t[0].rows, 2);

        let s = search(dir.path(), "Sud S1", None, 5).unwrap();
        assert!(s.contains("[D3 p.1 «Listino Nord» riga 2]"), "{s}");
        assert!(s.contains("Tariffa · Grande: 70.5"), "{s}");

        let q = query(dir.path(), "SELECT Sigla, Tariffa_Piccolo FROM D3_Listino_Nord WHERE Tariffa_Piccolo > 42").unwrap();
        assert!(q.contains("S1 | 47.3"), "{q}");
        assert!(query(dir.path(), "DELETE FROM D3_Listino_Nord").is_err());
        assert!(query(dir.path(), "SELECT 1; DROP TABLE D3_Listino_Nord").is_err());
    }
}
