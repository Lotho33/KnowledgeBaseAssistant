//! Collegamenti tra paragrafi e documenti.
//!
//! - **Ancore**: i paragrafi numerati del Markdown compilato, nei titoli
//!   («### 3.1 Titolo») o in grassetto a inizio riga («**4.2.1** Testo»).
//! - **Rimandi**: «v. 4.2.1», «vedi 4.3», «par. 8.0», «cap. 12», «punti 4.2 e
//!   6.3», «art. 12», «§ 4.1». Diventano collegamenti solo se il numero esiste
//!   davvero come ancora (così «art. 2043 del Codice Civile» resta testo);
//!   i rimandi a leggi e normative esterne vengono ignorati.
//! - **Tra documenti**: il nome breve di un altro documento davanti al numero
//!   («MDL, par. 8.0») e i «Collegamenti» delle schede.
//!
//! Servono all'anteprima (link cliccabili, «Citato da», «Vedi anche») e alla
//! ricerca: con un estratto arrivano anche i paragrafi che richiama.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use anyhow::Result;
use regex::Regex;

use crate::store::Store;

static PAGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<!-- p:(\d+) -->").unwrap());
static HEAD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?m)^#{1,6}[ \t]+(\d+(?:\.\d+)*)\.?[ \t]+([^\n]*)$").unwrap());
static BOLD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?m)^\*\*(\d+(?:\.\d+)+)\.?\*\*[ \t]*([^\n]*)$").unwrap());
static REF: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(?:\b(?:v\.|vedi|cfr\.?|cap\.|capitol[oi]|par\.|paragraf[oi]|punt[oi]|art\.|artt\.|articol[oi])|§)[ \t]*(\d+(?:\.\d+)*)",
    )
    .unwrap()
});
static MORE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[ \t]*(?:,|e|ed|-|/)[ \t]*(\d+(?:\.\d+)*)").unwrap());
static LAW: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^[^\n]{0,30}?(?:c\.\s?c\.|\bcodice\b|\bcmr\b|d\.\s?lgs|\blegge\b|\bd\.?p\.?r\b|\bnormativa\b|\bdirettiva\b)")
        .unwrap()
});
static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(\d+\.\d+(?:\.\d+)*)\b").unwrap());
static DOC_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bD(\d+)\b").unwrap());

/// Paragrafo numerato.
#[derive(Debug, Clone)]
pub struct Anchor {
    pub number: String,
    pub title: String,
    /// Inizio e fine (esclusa) nel Markdown; un capitolo include i sottoparagrafi.
    pub start: usize,
    pub end: usize,
    pub page: Option<i64>,
}

/// Rimando trovato nel testo di `from_doc` (posizioni nel suo Markdown).
#[derive(Debug, Clone)]
pub struct Ref {
    pub from_doc: i64,
    pub start: usize,
    pub end: usize,
    pub to_doc: i64,
    pub to_number: String,
}

struct Doc {
    title: String,
    markdown: String,
    anchors: Vec<Anchor>,
    aliases: Vec<String>,
}

pub struct Graph {
    docs: BTreeMap<i64, Doc>,
    pub refs: Vec<Ref>,
    /// Documenti collegati (da → a), dai rimandi e dalle schede.
    pub related: BTreeSet<(i64, i64)>,
}

fn page_at(md: &str, pos: usize) -> Option<i64> {
    PAGE.captures_iter(&md[..pos.min(md.len())]).last().and_then(|c| c[1].parse().ok())
}

pub fn anchors(md: &str) -> Vec<Anchor> {
    let mut found: Vec<(usize, String, String)> = Vec::new();
    for re in [&*HEAD, &*BOLD] {
        for c in re.captures_iter(md) {
            let title: String = c[2].trim().trim_matches('*').trim().chars().take(70).collect();
            found.push((c.get(0).unwrap().start(), c[1].to_string(), title));
        }
    }
    found.sort_by_key(|f| f.0);
    let mut seen = BTreeSet::new();
    found.retain(|f| seen.insert(f.1.clone()));
    let mut out: Vec<Anchor> = Vec::new();
    for (i, (start, number, title)) in found.iter().enumerate() {
        let prefix = match number.strip_suffix(".0") {
            Some(chapter) => format!("{chapter}."),
            None => format!("{number}."),
        };
        let end = found[i + 1..]
            .iter()
            .find(|f| !f.1.starts_with(&prefix))
            .map(|f| f.0)
            .unwrap_or(md.len());
        out.push(Anchor {
            number: number.clone(),
            title: title.clone(),
            start: *start,
            end,
            page: page_at(md, *start),
        });
    }
    out
}

/// Nomi brevi di un documento usati nei rimandi (sigle maiuscole del titolo).
fn aliases(title: &str) -> Vec<String> {
    const SKIP: &[&str] = &["NUOVA", "NUOVO", "GUIDA", "FILE", "AGG", "DEL", "DELLA", "PER", "CON", "PDF", "VERSIONE"];
    title
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| {
            let n = w.chars().count();
            (2..=10).contains(&n)
                && w.chars().all(|c| c.is_uppercase())
                && !SKIP.contains(w)
        })
        .map(str::to_string)
        .collect()
}

fn resolve<'a>(anchors: &'a [Anchor], number: &str) -> Option<&'a Anchor> {
    anchors
        .iter()
        .find(|a| a.number == number)
        .or_else(|| (!number.contains('.')).then(|| anchors.iter().find(|a| a.number == format!("{number}.0"))).flatten())
}

impl Graph {
    pub fn build(store: &Store) -> Result<Self> {
        let rows = store.list_documents()?;
        let mut docs = BTreeMap::new();
        let mut related = BTreeSet::new();
        for d in &rows {
            if matches!(d.kind.as_str(), "xlsx" | "xlsm" | "xls" | "ods" | "csv") {
                continue;
            }
            let markdown = store.document_markdown(d.id)?;
            docs.insert(
                d.id,
                Doc { title: d.title.clone(), anchors: anchors(&markdown), aliases: aliases(&d.title), markdown },
            );
        }
        // Collegamenti dichiarati nelle schede.
        for d in &rows {
            // La voce «Collegamenti» può continuare sulle righe seguenti (elenco).
            let Some(i) = d.summary.find("Collegamenti") else { continue };
            for c in DOC_ID.captures_iter(&d.summary[i..]) {
                let to: i64 = c[1].parse().unwrap_or(0);
                if to != d.id && rows.iter().any(|r| r.id == to) {
                    related.insert((d.id, to));
                }
            }
        }
        // Documenti nominati con la loro sigla (almeno due volte): argomento comune.
        for (&id, d) in &docs {
            for (&other, od) in &docs {
                if other == id {
                    continue;
                }
                for alias in &od.aliases {
                    let re = Regex::new(&format!(r"\b{}\b", regex::escape(alias))).unwrap();
                    if re.find_iter(&d.markdown).take(2).count() >= 2 {
                        related.insert((id, other));
                    }
                }
            }
        }
        let mut g = Graph { docs, refs: vec![], related };
        let ids: Vec<i64> = g.docs.keys().copied().collect();
        for id in ids {
            let md = g.docs[&id].markdown.clone();
            let refs = g.detect(id, &md);
            for r in &refs {
                if r.to_doc != id {
                    g.related.insert((id, r.to_doc));
                }
            }
            g.refs.extend(refs);
        }
        Ok(g)
    }

    /// Rimandi risolti nel testo `text` del documento `doc`.
    pub fn detect(&self, doc: i64, text: &str) -> Vec<Ref> {
        let mut out: Vec<Ref> = Vec::new();
        let taken = |out: &Vec<Ref>, s: usize, e: usize| out.iter().any(|r| s < r.end && r.start < e);
        // Rimandi ad altri documenti: «MDL, par. 8.0», «(MDL 4.2)».
        for (&other, od) in &self.docs {
            if other == doc {
                continue;
            }
            for alias in &od.aliases {
                let re = Regex::new(&format!(r"\b{}\b", regex::escape(alias))).unwrap();
                for m in re.find_iter(text) {
                    let tail_end = text[m.end()..]
                        .char_indices()
                        .take(40)
                        .find(|(_, c)| *c == '\n')
                        .map(|(i, _)| m.end() + i)
                        .unwrap_or_else(|| {
                            let mut e = (m.end() + 60).min(text.len());
                            while !text.is_char_boundary(e) {
                                e -= 1;
                            }
                            e
                        });
                    let tail = &text[m.end()..tail_end];
                    let found = REF
                        .captures(tail)
                        .map(|c| c.get(1).unwrap())
                        .or_else(|| NUMBER.captures(tail).map(|c| c.get(1).unwrap()));
                    if let Some(n) = found {
                        if tail[..n.start()].chars().count() > 20 {
                            continue;
                        }
                        if let Some(a) = resolve(&od.anchors, n.as_str()) {
                            let (s, e) = (m.start(), m.end() + n.end());
                            if !taken(&out, s, e) {
                                out.push(Ref { from_doc: doc, start: s, end: e, to_doc: other, to_number: a.number.clone() });
                            }
                        }
                    }
                }
            }
        }
        // Rimandi interni.
        let Some(own) = self.docs.get(&doc) else { return out };
        for c in REF.captures_iter(text) {
            let whole = c.get(0).unwrap();
            let mut spans = vec![(whole.start(), whole.end(), c[1].to_string())];
            let mut pos = whole.end();
            while let Some(m) = MORE.captures(&text[pos..]) {
                let n = m.get(1).unwrap();
                spans.push((pos + n.start(), pos + n.end(), n.as_str().to_string()));
                pos += m.get(0).unwrap().end();
            }
            if LAW.is_match(&text[pos..]) {
                continue;
            }
            for (s, e, number) in spans {
                if taken(&out, s, e) {
                    continue;
                }
                if let Some(a) = resolve(&own.anchors, &number) {
                    out.push(Ref { from_doc: doc, start: s, end: e, to_doc: doc, to_number: a.number.clone() });
                }
            }
        }
        out.sort_by_key(|r| r.start);
        out
    }

    pub fn anchor(&self, doc: i64, number: &str) -> Option<&Anchor> {
        resolve(&self.docs.get(&doc)?.anchors, number)
    }

    /// Paragrafo (con i sottoparagrafi) al più `max_chars` caratteri.
    pub fn section_text(&self, doc: i64, number: &str, max_chars: usize) -> Option<(String, Option<i64>)> {
        let d = self.docs.get(&doc)?;
        let a = resolve(&d.anchors, number)?;
        let text = &d.markdown[a.start..a.end];
        let mut t: String = text.chars().take(max_chars).collect();
        if t.len() < text.len() {
            t.push_str("\n…");
        }
        Some((t, a.page))
    }

    /// Paragrafo che contiene la posizione `pos` (il più interno).
    fn enclosing(&self, doc: i64, pos: usize) -> Option<&Anchor> {
        self.docs.get(&doc)?.anchors.iter().filter(|a| a.start <= pos && pos < a.end).last()
    }

    pub fn title(&self, doc: i64) -> Option<&str> {
        self.docs.get(&doc).map(|d| d.title.as_str())
    }

    /// Markdown per l'anteprima: rimandi come link `kba://doc/<id>?p=<pagina>&s=<n>`
    /// e, sotto ogni paragrafo citato, la riga «Citato da».
    pub fn linkify(&self, doc: i64) -> Option<String> {
        let d = self.docs.get(&doc)?;
        let md = &d.markdown;
        // (posizione, fine da sostituire, testo)
        let mut edits: Vec<(usize, usize, String)> = Vec::new();
        for r in self.refs.iter().filter(|r| r.from_doc == doc) {
            let page = self.anchor(r.to_doc, &r.to_number).and_then(|a| a.page);
            edits.push((r.start, r.end, format!("[{}]({})", &md[r.start..r.end], href(r.to_doc, page, &r.to_number))));
        }
        for a in &d.anchors {
            let mut labels: Vec<String> = Vec::new();
            for r in self.refs.iter().filter(|r| r.to_doc == doc && r.to_number == a.number) {
                let from = self.enclosing(r.from_doc, r.start);
                if r.from_doc == doc && from.is_some_and(|f| f.number == a.number) {
                    continue; // rimando interno allo stesso paragrafo
                }
                let fmd = &self.docs[&r.from_doc].markdown;
                let page = from.and_then(|f| f.page).or_else(|| page_at(fmd, r.start));
                let prefix = if r.from_doc == doc { String::new() } else { format!("D{} ", r.from_doc) };
                let (label, link) = match from {
                    Some(f) => (format!("{prefix}§{}", f.number), href(r.from_doc, page, &f.number)),
                    None => (format!("{prefix}p.{}", page.unwrap_or(1)), href(r.from_doc, page, "")),
                };
                let item = format!("[{label}]({link})");
                if !labels.contains(&item) {
                    labels.push(item);
                }
            }
            if labels.is_empty() {
                continue;
            }
            let line_end = md[a.start..].find('\n').map(|i| a.start + i).unwrap_or(md.len());
            labels.truncate(10);
            edits.push((line_end, line_end, format!("\n\n> ↩ Citato da: {}\n", labels.join(" · "))));
        }
        edits.sort_by_key(|e| (e.0, e.1));
        let mut out = String::with_capacity(md.len() + edits.len() * 40);
        let mut pos = 0;
        for (s, e, text) in edits {
            if s < pos {
                continue;
            }
            out.push_str(&md[pos..s]);
            out.push_str(&text);
            pos = e;
        }
        out.push_str(&md[pos..]);
        Some(out)
    }

    /// Documenti collegati a `doc` in un verso o nell'altro.
    pub fn related_to(&self, doc: i64) -> Vec<(i64, bool, bool)> {
        let mut out: BTreeMap<i64, (bool, bool)> = BTreeMap::new();
        for &(a, b) in &self.related {
            if a == doc {
                out.entry(b).or_default().0 = true;
            }
            if b == doc {
                out.entry(a).or_default().1 = true;
            }
        }
        out.into_iter().map(|(id, (o, i))| (id, o, i)).collect()
    }
}

fn href(doc: i64, page: Option<i64>, number: &str) -> String {
    let mut q = Vec::new();
    if let Some(p) = page {
        q.push(format!("p={p}"));
    }
    if !number.is_empty() {
        q.push(format!("s={number}"));
    }
    if q.is_empty() { format!("kba://doc/{doc}") } else { format!("kba://doc/{doc}?{}", q.join("&")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANUALE: &str = "<!-- p:1 -->\n# Manuale\n\n## 1.0 GENERALITÀ\n\n**1.1** Il presente manuale descrive il magazzino (v. 2.1).\n\n\
**1.2** Per i resi vedi 3.0 e i punti 2.1 e 2.2.\n\n<!-- p:2 -->\n## 2.0 ACCETTAZIONE\n\n**2.1** La merce si controlla all'arrivo.\n\n\
**2.2** Le anomalie si annotano sul documento di trasporto, come da art. 2043 del Codice Civile.\n\n\
<!-- p:3 -->\n## 3.0 RESI\n\n**3.1** Il reso si registra entro due giorni (v. 9.9, che non esiste).\n\n**3.2** Vedi anche cap. 1.\n";

    fn graph(docs: &[(i64, &str, &str)]) -> Graph {
        let mut g = Graph { docs: BTreeMap::new(), refs: vec![], related: BTreeSet::new() };
        for (id, title, md) in docs {
            g.docs.insert(*id, Doc { title: title.to_string(), markdown: md.to_string(), anchors: anchors(md), aliases: aliases(title) });
        }
        for (id, _, md) in docs {
            let r = g.detect(*id, md);
            g.refs.extend(r);
        }
        g
    }

    #[test]
    fn anchors_with_pages_and_chapter_extent() {
        let a = anchors(MANUALE);
        let n: Vec<&str> = a.iter().map(|a| a.number.as_str()).collect();
        assert_eq!(n, vec!["1.0", "1.1", "1.2", "2.0", "2.1", "2.2", "3.0", "3.1", "3.2"]);
        let ch2 = &a[3];
        assert_eq!(ch2.page, Some(2));
        assert!(MANUALE[ch2.start..ch2.end].contains("2.2"));
        assert!(!MANUALE[ch2.start..ch2.end].contains("3.0 RESI"));
        let p21 = &a[4];
        assert!(!MANUALE[p21.start..p21.end].contains("2.2"));
    }

    #[test]
    fn internal_references() {
        let g = graph(&[(1, "Manuale di magazzino", MANUALE)]);
        let to: Vec<&str> = g.refs.iter().map(|r| r.to_number.as_str()).collect();
        // v. 2.1 · vedi 3.0 · punti 2.1 e 2.2 · cap. 1 → 1.0; niente 9.9 né art. 2043.
        assert_eq!(to, vec!["2.1", "3.0", "2.1", "2.2", "1.0"]);
        let r = &g.refs[3];
        assert_eq!(&MANUALE[r.start..r.end], "2.2");
    }

    #[test]
    fn law_references_are_ignored() {
        let md = "**1.1** Testo.\n\n**1.2** Si applica l'art. 1.1 del Codice Civile.\n";
        let g = graph(&[(1, "Prova", md)]);
        assert!(g.refs.is_empty());
    }

    #[test]
    fn cross_document_reference() {
        let other = "## 4.0 SPEDIZIONI\n\n**4.2** Le spedizioni urgenti partono entro le 12.\n";
        let md = "**1.1** Per le urgenze si segue il MDL, par. 4.2.\n";
        let g = graph(&[(1, "Procedura interna", md), (2, "MDL - Manuale di lavoro", other)]);
        assert_eq!(g.refs.len(), 1);
        assert_eq!((g.refs[0].to_doc, g.refs[0].to_number.as_str()), (2, "4.2"));
    }

    #[test]
    fn linkify_adds_links_and_cited_by() {
        let g = graph(&[(1, "Manuale di magazzino", MANUALE)]);
        let out = g.linkify(1).unwrap();
        assert!(out.contains("[v. 2.1](kba://doc/1?p=2&s=2.1)"), "{out}");
        assert!(out.contains("**2.1** La merce si controlla all'arrivo.\n\n> ↩ Citato da: [§1.1](kba://doc/1?p=1&s=1.1) · [§1.2](kba://doc/1?p=1&s=1.2)"), "{out}");
        // Il resto del testo resta invariato.
        assert!(out.contains("(v. 9.9, che non esiste)"));
    }

    #[test]
    fn section_text_for_retrieval() {
        let g = graph(&[(1, "Manuale di magazzino", MANUALE)]);
        let (t, page) = g.section_text(1, "3.0", 1000).unwrap();
        assert_eq!(page, Some(3));
        assert!(t.contains("3.1") && t.contains("3.2"));
        let found = g.detect(1, "Testo estratto: vedi 2.2 per le anomalie.");
        assert_eq!(found[0].to_number, "2.2");
    }
}
