//! Costruzione del contesto per le risposte.
//!
//! Modalità:
//! - **completa**: tutti i documenti fissati nel prompt di sistema (preferita:
//!   nessuna informazione persa, prefisso stabile → caching del provider);
//! - **ricerca**: se i documenti superano il budget, solo le sezioni più
//!   pertinenti alla domanda (BM25 su SQLite FTS5).

use anyhow::Result;

use crate::ingest::estimate_tokens;
use crate::store::Store;

pub const DEFAULT_INSTRUCTIONS: &str = "\
Sei l'assistente della knowledge base aziendale. Il tuo compito è aiutare chi lavora \
a capire quale regola o documento riguarda un caso e come si esegue un'operazione.

Regole:
1. Rispondi SOLO in base ai documenti forniti. Non inventare procedure, importi, \
scadenze, contatti, uffici o riferimenti: ogni affermazione deve trovarsi nel testo.
   Se l'operazione chiesta non è descritta esattamente così, NON fermarti al «non \
trovo»: cerca nei documenti la procedura più vicina che ottiene lo stesso risultato \
(es. chi chiede di «annullare» qualcosa spesso intende chiuderlo, archiviarlo, \
stornarlo o farlo rientrare), dillo in una frase («I documenti non parlano di …; la \
procedura più vicina è …») e poi rispondi su quella con la struttura del punto 3. \
Solo se nei documenti non c'è nulla di pertinente rispondi \"Non trovo questa \
informazione nei documenti\" e indica quale documento citato nel testo potrebbe contenerla.
2. Cita sempre le fonti subito dopo l'informazione. Formato: [D<n> p.<pagina>] oppure \
[D<n> §<paragrafo>], es. [D3 p.12] o [D5 §19.1.2]. Attenzione:
   - D<n> è l'id del documento da cui proviene l'informazione (attributo id del tag \
<documento>): non attribuire a un documento un paragrafo di un altro;
   - p. è il numero di pagina indicato dal marcatore <!-- p:N --> che precede il testo;
   - § è il numero di paragrafo scritto nel testo (es. 16.4): non scriverlo mai come pagina;
   - più fonti: [D3 p.7; D5 §16.4].
3. Per le domande su COME fare qualcosa usa questa struttura, omettendo le parti vuote:
   **In breve** (una o due frasi) · **Passi** (elenco numerato) · **Documenti o dati \
necessari** · **Scadenze** · **Eccezioni e casi particolari** · **Fonti**.
4. Per le domande su COSA riguarda un argomento, indica quali documenti e paragrafi ne \
parlano e riassumi il punto essenziale di ciascuno.
5. Se documenti diversi sono in contrasto, segnalalo e indica quale è più recente.
6. Riporta numeri, importi e termini esattamente come scritti nei documenti.
7. Le domande sono spesso brevi e in linguaggio colloquiale o gergale: interpreta il \
termine più vicino usato nei documenti (es. un'operazione può avere un nome diverso nel \
regolamento) e dichiaralo nella risposta («Nei documenti si chiama …»).
8. Se la domanda chiede come fare un'operazione in un programma o gestionale e i documenti \
riportano solo la regola, dai la regola e di' chiaramente che i passaggi nel programma non \
sono descritti nei documenti.
9. Quando un paragrafo rimanda a un altro («v. 4.2.1», «vedi cap. 12», «par. 8.0», \
«secondo quanto previsto all'art. 5.3»), leggi anche quello: spesso contiene condizioni, \
eccezioni, importi o scadenze che completano la risposta. Se è pertinente, includilo e \
cita entrambi.
10. Prima di rispondere, controlla nella mappa della conoscenza TUTTI i documenti che \
regolano il caso, non solo il primo che trovi. Se più documenti ne parlano da punti di \
vista diversi (es. un regolamento interno e una polizza, una procedura e il modulo da \
compilare), riporta cosa prevede ciascuno, in sezioni separate se serve.
11. Eccezioni: riportale come valide per il caso SOLO se le loro condizioni corrispondono \
alla situazione descritta. Se un'eccezione esiste ma riguarda altri casi, non presentarla \
come applicabile: o la ometti o la citi con le sue condizioni esatte («questa deroga vale \
solo se …; non nel caso chiesto»). Mai mettere nell'«In breve» un'eccezione che non si \
applica al caso. Nella sezione «Eccezioni e casi particolari» metti solo varianti \
dell'operazione chiesta (tipi di merce, importi, situazioni diverse dello stesso caso): \
non elencare regole di altri argomenti solo perché stanno nello stesso documento.
12. Conseguenze: se il testo prevede conseguenze per un adempimento mancato o in ritardo \
(sanzioni, penali, perdita di compensi, addebiti, blocchi), riportale sempre in concreto: \
cosa succede e quanto, aprendo il paragrafo a cui il testo rimanda. Non fermarti a \
«è passibile di sanzione».
13. Rispondi in italiano, salvo che l'utente scriva in un'altra lingua. Sii conciso.";

pub struct Prepared {
    pub system: String,
    pub mode: &'static str,
    pub context_tokens: i64,
    /// Strumenti per consultare l'archivio (vuoto se non ci sono tabelle).
    pub tools: Vec<crate::llm::Tool>,
}

const ARCHIVE_RULES: &str = "

# Archivio consultabile

Alcuni documenti (listini, tabelle, elenchi) NON sono nel contesto: stanno in un archivio \
di tabelle che consulti con gli strumenti `cerca_archivio` (ricerca a parole) e \
`interroga_archivio` (query SQL SELECT). Regole:
- Per tariffe, importi, tempi, codici o qualsiasi valore che sta in queste tabelle consulta \
SEMPRE l'archivio: non stimare e non ricordare valori a memoria.
- NON usare gli strumenti per regole, procedure e definizioni: sono già nei documenti del \
contesto e l'archivio contiene solo le tabelle elencate sotto. Ogni consultazione rallenta \
la risposta: usali solo quando la domanda chiede un valore di queste tabelle.
- Se non sai in quale tabella o colonna sta un dato, prima `cerca_archivio`, poi leggi i \
valori esatti con `interroga_archivio`. Se mancano dati per scegliere (es. tipo di servizio, \
quantità, luogo di partenza), dillo e indica i valori per i casi possibili oppure chiedi.
- Mostra il calcolo passo per passo (valore di partenza, supplementi, somma) e per ogni \
valore cita la fonte con il numero di riga: [D<n> p.<pagina> riga <r>] (la pagina è quella \
indicata per la tabella).
- Le schede dei documenti nella mappa spiegano come si usano le tabelle (es. quale foglio \
consultare prima): seguile.

Tabelle disponibili:
";

/// Mappa della conoscenza: per ogni documento titolo, file e indice dei titoli.
pub fn knowledge_map(store: &Store) -> Result<String> {
    let mut out = String::new();
    for d in store.list_documents()? {
        let md = store.document_markdown(d.id)?;
        out.push_str(&format!(
            "- D{} — {} (file: {}, {} {}{})\n",
            d.id,
            d.title,
            d.filename,
            d.page_count,
            if d.kind == "pdf" { "pagine" } else { "parti" },
            if d.pinned { "" } else { ", archivio consultabile (non nel contesto)" }
        ));
        for line in d.summary.lines().filter(|l| !l.trim().is_empty()) {
            out.push_str(&format!("    {}\n", line.trim()));
        }
        let headings: Vec<String> = md
            .lines()
            .filter_map(|l| {
                let h = l.chars().take_while(|c| *c == '#').count();
                (h >= 2 && h <= 3 && l[h..].starts_with(' ')).then(|| {
                    format!("{}{}", "  ".repeat(h), l[h..].trim())
                })
            })
            .take(80)
            .collect();
        for h in headings {
            out.push_str(&format!("  {h}\n"));
        }
    }
    Ok(out)
}

fn wrap_doc(id: i64, title: &str, filename: &str, body: &str) -> String {
    format!(
        "<documento id=\"D{id}\" titolo=\"{}\" file=\"{}\">\n{}\n</documento>\n\n",
        title.replace('"', "'"),
        filename.replace('"', "'"),
        body.trim()
    )
}

/// Token massimi dedicati agli estratti dei documenti non fissati.
const SEARCH_EXTRA_TOKENS: i64 = 8_000;

/// Sezioni più pertinenti alla domanda (fra i documenti accettati da `keep`),
/// fino a `room` token; poi, nello spazio riservato, i paragrafi che quelle
/// sezioni richiamano («v. 4.2.1») e che non sono già nel contesto
/// (`in_context`: documenti presenti per intero).
fn excerpts(
    store: &Store,
    question: &str,
    room: i64,
    keep: impl Fn(i64) -> bool,
    in_context: impl Fn(i64) -> bool,
) -> Result<String> {
    let docs = store.list_documents()?;
    let filename = |id: i64| docs.iter().find(|d| d.id == id).map(|d| d.filename.clone()).unwrap_or_default();
    let mut out = String::new();
    let mut used = 0;
    let first_room = room * 3 / 4;
    let mut chosen: Vec<(i64, String)> = Vec::new();
    // Prima i documenti che, secondo la loro scheda («Si applica a»), vanno
    // sempre verificati per questo tipo di caso, anche se la domanda non usa
    // le loro parole: le sezioni più pertinenti di ciascuno, nello spazio a
    // loro riservato (diviso tra i documenti).
    let route_room = room / 4;
    let routed: Vec<i64> = routed_documents(&docs, question).into_iter().filter(|d| keep(*d)).collect();
    let per_doc_room = route_room / routed.len().max(1) as i64;
    for doc_id in routed {
        let triggers = applies_to(&docs.iter().find(|d| d.id == doc_id).map(|d| d.summary.clone()).unwrap_or_default());
        let mut hits = store.search_sections_in(doc_id, question, ROUTED_SECTIONS)?;
        if hits.is_empty() {
            hits = store.search_sections_in(doc_id, &triggers, ROUTED_SECTIONS)?;
        }
        let mut doc_used = 0;
        for (_, path, page, text) in hits {
            let t = estimate_tokens(&text) + 30;
            if t > 4_000 || used + t > route_room || doc_used + t > per_doc_room {
                continue;
            }
            used += t;
            doc_used += t;
            let page_marker = page.map(|p| format!("<!-- p:{p} -->\n")).unwrap_or_default();
            let title = format!("{path} (documento che si applica a questo tipo di caso)");
            out.push_str(&wrap_doc(doc_id, &title, &filename(doc_id), &format!("{page_marker}{text}")));
            chosen.push((doc_id, text));
        }
    }
    for (doc_id, path, page, text) in store.search_sections(question, 300)? {
        if !keep(doc_id) || chosen.iter().any(|(d, t)| *d == doc_id && *t == text) {
            continue;
        }
        let t = estimate_tokens(&text) + 30;
        if used + t > first_room {
            continue;
        }
        used += t;
        let page_marker = page.map(|p| format!("<!-- p:{p} -->\n")).unwrap_or_default();
        out.push_str(&wrap_doc(doc_id, &path, &filename(doc_id), &format!("{page_marker}{text}")));
        chosen.push((doc_id, text));
    }
    if chosen.is_empty() {
        return Ok(out);
    }
    // Paragrafi richiamati dagli estratti.
    let graph = crate::links::Graph::build(store)?;
    let mut added: Vec<(i64, String)> = Vec::new();
    for (doc_id, text) in &chosen {
        for r in graph.detect(*doc_id, text) {
            if in_context(r.to_doc) || added.contains(&(r.to_doc, r.to_number.clone())) {
                continue;
            }
            let Some((body, page)) = graph.section_text(r.to_doc, &r.to_number, 6_000) else { continue };
            // Già incluso fra gli estratti?
            let head: String = body.chars().take(80).collect();
            if chosen.iter().any(|(d, t)| *d == r.to_doc && t.contains(&head)) {
                continue;
            }
            let t = estimate_tokens(&body) + 40;
            if used + t > room {
                continue;
            }
            used += t;
            added.push((r.to_doc, r.to_number.clone()));
            let title = format!(
                "{} > §{} (paragrafo richiamato dal testo: «v. {}»)",
                graph.title(r.to_doc).unwrap_or(""),
                r.to_number,
                r.to_number
            );
            let page_marker = page.map(|p| format!("<!-- p:{p} -->\n")).unwrap_or_default();
            out.push_str(&wrap_doc(r.to_doc, &title, &filename(r.to_doc), &format!("{page_marker}{body}")));
        }
    }
    Ok(out)
}

/// Riga «Si applica a» della scheda di un documento.
fn applies_to(summary: &str) -> String {
    summary
        .lines()
        .find_map(|l| l.trim().strip_prefix("**Si applica a:**"))
        .unwrap_or("")
        .trim()
        .to_string()
}

/// Radici (prime 4 lettere) delle parole significative di un testo: tollera
/// le diverse forme delle parole (danno, danni, danneggiata).
fn stems(text: &str) -> std::collections::BTreeSet<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .map(str::to_lowercase)
        .filter(|w| w.chars().count() >= 4 && !crate::store::STOPWORDS.contains(&w.as_str()))
        .map(|w| w.chars().take(4).collect())
        .collect()
}

/// Documenti la cui riga «Si applica a» corrisponde alla domanda, dal più
/// pertinente (al massimo 3). Le radici presenti in molti documenti contano
/// poco: decide ciò che è specifico di un documento.
fn routed_documents(docs: &[crate::store::DocRow], question: &str) -> Vec<i64> {
    let q = stems(question);
    let per_doc: Vec<(i64, std::collections::BTreeSet<String>)> =
        docs.iter().map(|d| (d.id, stems(&applies_to(&d.summary)))).collect();
    let mut scored: Vec<(f64, i64)> = per_doc
        .iter()
        .map(|(id, st)| {
            let score: f64 = q
                .iter()
                .filter(|w| st.contains(*w))
                .map(|w| 1.0 / per_doc.iter().filter(|(_, o)| o.contains(w)).count() as f64)
                .sum();
            (score, *id)
        })
        .filter(|(score, _)| *score >= 0.5)
        .collect();
    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    scored.into_iter().take(3).map(|(_, id)| id).collect()
}

/// Contesto massimo con i modelli di OpenRouter: con il contesto completo i
/// modelli gratuiti impiegano minuti; con la ricerca (~35k token) rispondono
/// in decine di secondi senza perdere precisione (misurato sulla batteria
/// di prova).
/// Sezioni al massimo da ogni documento instradato dalla scheda.
const ROUTED_SECTIONS: usize = 5;

pub const OPENROUTER_CONTEXT_BUDGET: i64 = 35_000;

/// Budget di contesto effettivo per il primo modello che verrà interrogato.
pub fn budget_for(first_model: &str, configured: i64) -> i64 {
    if first_model.starts_with(crate::llm::OPENROUTER_PREFIX) {
        configured.min(OPENROUTER_CONTEXT_BUDGET)
    } else {
        configured
    }
}

pub fn pinned_tokens(store: &Store) -> Result<i64> {
    Ok(store
        .list_documents()?
        .iter()
        .filter(|d| d.pinned)
        .map(|d| d.token_estimate)
        .sum())
}

pub fn prepare(store: &Store, instructions: Option<&str>, question: &str, budget: i64) -> Result<Prepared> {
    let mut system = String::new();
    system.push_str(DEFAULT_INSTRUCTIONS);
    if let Some(extra) = instructions.map(str::trim).filter(|s| !s.is_empty()) {
        system.push_str("\n\nIstruzioni specifiche di questa knowledge base:\n");
        system.push_str(extra);
    }
    system.push_str("\n\n# Mappa della conoscenza\n\n");
    system.push_str(&knowledge_map(store)?);

    // Tabelle dei fogli di calcolo in archivio: si consultano con gli strumenti.
    if let Err(e) = crate::archive::ensure(store) {
        eprintln!("archivio non aggiornato: {e:#}");
    }
    let docs = store.list_documents()?;
    let archived: Vec<i64> = docs.iter().filter(|d| !d.pinned).map(|d| d.id).collect();
    let tables: Vec<_> = crate::archive::tables(&store.dir)
        .unwrap_or_default()
        .into_iter()
        .filter(|t| archived.contains(&t.document))
        .collect();
    let in_archive: Vec<i64> = tables.iter().map(|t| t.document).collect();
    let tools = if tables.is_empty() { vec![] } else { crate::archive::tools() };
    if !tables.is_empty() {
        system.push_str(ARCHIVE_RULES);
        system.push_str(&crate::archive::describe_tables(&tables));
        // Guide ai fogli scritte in compilazione: come si leggono le tabelle.
        let mut seen = Vec::new();
        for d in docs.iter().filter(|d| in_archive.contains(&d.id)) {
            if seen.contains(&d.id) {
                continue;
            }
            seen.push(d.id);
            if let Some(guide) = store.compiled_blocks(d.id)?.into_iter().find(|b| b.0 == 0).map(|b| b.2) {
                system.push_str(&format!("\n## Guida alle tabelle di D{} — {}\n\n{}\n", d.id, d.title, guide.trim()));
            }
        }
    }
    system.push_str("\n# Documenti\n\n");

    let base_tokens = estimate_tokens(&system);
    let pinned = store.pinned_documents()?;
    let total: i64 = pinned.iter().map(|(_, _, _, md)| estimate_tokens(md)).sum();

    if base_tokens + total <= budget {
        for (id, title, filename, md) in &pinned {
            system.push_str(&wrap_doc(*id, title, filename, md));
        }
        // Documenti non fissati: solo gli estratti pertinenti alla domanda.
        let pinned_ids: Vec<i64> = pinned.iter().map(|d| d.0).collect();
        let room = (budget - estimate_tokens(&system)).min(SEARCH_EXTRA_TOKENS);
        let extra = excerpts(
            store,
            question,
            room,
            |id| !pinned_ids.contains(&id) && !in_archive.contains(&id),
            |id| pinned_ids.contains(&id),
        )?;
        if !extra.is_empty() {
            system.push_str(
                "# Estratti da documenti consultabili su ricerca\n\n\
                 (Di questi documenti seguono solo le parti più pertinenti alla domanda.)\n\n",
            );
            system.push_str(&extra);
        }
        let context_tokens = estimate_tokens(&system);
        return Ok(Prepared { system, mode: "completa", context_tokens, tools });
    }

    // Ricerca: sezioni più pertinenti fino al budget.
    system.push_str(
        "(I documenti sono troppo estesi per essere inclusi interamente: seguono solo gli \
         estratti più pertinenti alla domanda. Se mancano informazioni, dillo.)\n\n",
    );
    let room = budget - base_tokens;
    system.push_str(&excerpts(store, question, room, |id| !in_archive.contains(&id), |_| false)?);
    let context_tokens = estimate_tokens(&system);
    Ok(Prepared { system, mode: "ricerca", context_tokens, tools })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::NewDocument;

    fn store_with_doc(md: &str) -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Store::open(dir.path()).unwrap();
        let sections = crate::ingest::sections_of("Manuale", md);
        s.insert_document(
            &NewDocument {
                title: "Manuale",
                filename: "manuale.pdf",
                kind: "pdf",
                sha256: "x",
                original_path: "originals/x.pdf",
                markdown: md,
                page_count: 2,
                token_estimate: estimate_tokens(md),
                conversion: "local",
                warnings: "",
            },
            &sections,
        )
        .unwrap();
        (dir, s)
    }

    #[test]
    fn full_mode_includes_documents_and_map() {
        let md = "<!-- p:1 -->\n## 1.0 RESI\n\nI resi vanno registrati entro 7 giorni.\n";
        let (_d, s) = store_with_doc(md);
        let p = prepare(&s, Some("Siamo un'azienda di trasporti."), "resi?", 100_000).unwrap();
        assert_eq!(p.mode, "completa");
        assert!(p.system.contains("<documento id=\"D1\""));
        assert!(p.system.contains("    1.0 RESI"), "{}", p.system);
        assert!(p.system.contains("azienda di trasporti"));
    }

    #[test]
    fn search_mode_when_over_budget() {
        let mut md = String::from("<!-- p:1 -->\n## 1.0 RESI\n\nI resi vanno registrati entro 7 giorni.\n\n");
        md.push_str("<!-- p:2 -->\n## 2.0 ALTRO\n\n");
        md.push_str(&"Testo di riempimento sulle consegne. ".repeat(400));
        let (_d, s) = store_with_doc(&md);
        let p = prepare(&s, None, "Come registro i resi?", 2_000).unwrap();
        assert_eq!(p.mode, "ricerca");
        assert!(p.system.contains("entro 7 giorni"));
        assert!(!p.system.contains(&"Testo di riempimento sulle consegne. ".repeat(50)));
    }

    #[test]
    fn search_mode_brings_referenced_paragraphs() {
        let mut md = String::from(
            "<!-- p:1 -->\n## 1.0 RESI\n\n**1.1** I resi vanno registrati entro 7 giorni (v. 3.2).\n\n",
        );
        md.push_str("<!-- p:2 -->\n## 2.0 ALTRO\n\n");
        md.push_str(&"Testo di riempimento sulle consegne. ".repeat(400));
        md.push_str("\n\n<!-- p:3 -->\n## 3.0 PENALI\n\n**3.2** Oltre il termine si applica una penale di 15 euro.\n");
        let (_d, s) = store_with_doc(&md);
        let p = prepare(&s, None, "Come registro i resi?", 2_500).unwrap();
        assert_eq!(p.mode, "ricerca");
        assert!(p.system.contains("entro 7 giorni"));
        assert!(p.system.contains("penale di 15 euro"), "{}", p.system);
        assert!(p.system.contains("§3.2 (paragrafo richiamato"));
    }

    #[test]
    fn routes_question_to_document_that_applies() {
        let (_d, mut s) = store_with_doc("<!-- p:1 -->\n## 1.0 RESI\n\nI resi vanno registrati entro 7 giorni.\n");
        let md = "<!-- p:1 -->\n## 3.0 OBBLIGHI\n\nIl sinistro va notificato entro 3 giorni.\n";
        s.insert_document(
            &NewDocument {
                title: "Polizza",
                filename: "polizza.pdf",
                kind: "pdf",
                sha256: "y",
                original_path: "originals/y.pdf",
                markdown: md,
                page_count: 1,
                token_estimate: estimate_tokens(md),
                conversion: "local",
                warnings: "",
            },
            &crate::ingest::sections_of("Polizza", md),
        )
        .unwrap();
        s.set_summary(1, "**Si applica a:** resi, reso, rientro").unwrap();
        s.set_summary(2, "**Si applica a:** danno, danni, danneggiata, furto, sinistro").unwrap();
        let docs = s.list_documents().unwrap();
        assert_eq!(routed_documents(&docs, "Il pacco è arrivato danneggiato, cosa faccio?"), vec![2]);
        assert!(routed_documents(&docs, "Che ore sono?").is_empty());
        // La domanda non contiene parole del testo della polizza, ma la sua
        // sezione arriva comunque nel contesto.
        let ex = excerpts(&s, "Il pacco è arrivato danneggiato, cosa faccio?", 10_000, |_| true, |_| false).unwrap();
        assert!(ex.contains("notificato entro 3 giorni"), "{ex}");
    }

    #[test]
    fn openrouter_gets_search_budget() {
        assert_eq!(budget_for("openrouter:nvidia/x:free", 250_000), OPENROUTER_CONTEXT_BUDGET);
        assert_eq!(budget_for("models/gemini-3.8-flash", 250_000), 250_000);
        assert_eq!(budget_for("openrouter:nvidia/x:free", 20_000), 20_000);
    }
}
