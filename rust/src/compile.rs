//! Compilazione della knowledge base.
//!
//! I documenti di partenza (PDF, fogli di calcolo, …) restano intatti nella
//! cartella «Documenti originali». In background ogni documento viene
//! «compilato» in un Markdown pulito, che è ciò che il modello legge:
//!
//! - PDF: le pagine vengono inviate al modello come immagini insieme al testo
//!   estratto localmente; il modello le riscrive con struttura, tabelle e
//!   descrizioni delle immagini. Ogni blocco viene **verificato** contro il
//!   testo estratto (numeri e parole): se mancano contenuti si riprova, e in
//!   ultima istanza si conserva il testo originale segnalando il blocco.
//! - fogli di calcolo: le tabelle restano esatte; il modello scrive una guida
//!   che spiega fogli, colonne e come leggerli.
//! - per ogni documento: una scheda (di cosa tratta, quando consultarlo,
//!   collegamenti con gli altri documenti) usata nella mappa della conoscenza.
//!
//! La compilazione riprende da dove si era fermata (i blocchi completati
//! sono salvati) e si mette in pausa da sola quando le quote finiscono.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};

use crate::ingest::{self, estimate_tokens};
use crate::llm::gemini::ProviderError;
use crate::llm::{self, Clients, InlineImage, Turn};
use crate::store::Store;
use crate::workspace;

/// Blocchi compilati in parallelo (le richieste al modello sono la parte lenta).
const PARALLEL_BLOCKS: usize = 3;
/// Pagine inviate insieme in una richiesta.
pub const PAGES_PER_BLOCK: i64 = 3;
/// Larghezza delle immagini delle pagine (pixel).
const RENDER_WIDTH: i32 = 1400;
/// Attesa quando tutti i modelli hanno esaurito le quote.
const QUOTA_PAUSE: Duration = Duration::from_secs(20 * 60);

// ---- stato condiviso con l'interfaccia -----------------------------------

#[derive(Debug, Clone, Default)]
pub struct State {
    /// Messo in pausa dall'utente.
    pub paused: bool,
    /// Documento in lavorazione: (workspace, id, titolo).
    pub current: Option<(String, i64, String)>,
    pub done: i64,
    pub total: i64,
    /// Messaggio per l'utente (cosa sta facendo o perché è fermo).
    pub message: String,
    /// In attesa (quote esaurite, rete assente…) fino a quest'ora locale.
    pub waiting_until: Option<String>,
}

static STATE: Mutex<State> = Mutex::new(State {
    paused: false,
    current: None,
    done: 0,
    total: 0,
    message: String::new(),
    waiting_until: None,
});
static STARTED: AtomicBool = AtomicBool::new(false);
static KICK: AtomicBool = AtomicBool::new(false);

pub fn state() -> State {
    STATE.lock().unwrap().clone()
}

fn update(f: impl FnOnce(&mut State)) {
    f(&mut STATE.lock().unwrap());
}

pub fn set_paused(paused: bool) {
    update(|s| s.paused = paused);
    kick();
}

/// Sveglia il lavoratore (nuovo documento, ripresa, nuova chiave…).
pub fn kick() {
    KICK.store(true, Ordering::SeqCst);
    update(|s| s.waiting_until = None);
}

/// Dorme fino a `d`, interrompendosi se qualcuno chiama `kick`.
fn nap(d: Duration) {
    let end = Instant::now() + d;
    while Instant::now() < end {
        if KICK.swap(false, Ordering::SeqCst) {
            return;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// Avvia (una sola volta) il thread che compila i documenti in coda.
pub fn start_worker() {
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::Builder::new()
        .name("kba-compile".into())
        .spawn(worker_loop)
        .expect("thread di compilazione");
}

fn worker_loop() {
    let mut failures: BTreeMap<(String, i64), u32> = BTreeMap::new();
    loop {
        if state().paused {
            update(|s| {
                s.current = None;
                s.message = "Compilazione in pausa".into();
            });
            nap(Duration::from_secs(3));
            continue;
        }
        let Some((ws, id)) = next_job() else {
            // Nessun documento da compilare: si aggiornano le schede vecchie e
            // le parole chiave delle sezioni.
            match refresh_next_summary().and_then(|done| if done { Ok(true) } else { refresh_next_keywords() }) {
                Ok(true) => continue,
                Ok(false) => {}
                Err(e) => {
                    let why = match e.downcast_ref::<ProviderError>() {
                        Some(ProviderError::DailyQuota { .. }) => "Quota giornaliera esaurita".to_string(),
                        _ => format!("Aggiornamento delle schede o delle parole chiave non riuscito: {e:#}"),
                    };
                    wait(Duration::from_secs(300), &why);
                    continue;
                }
            }
            update(|s| {
                s.current = None;
                s.message = String::new();
            });
            nap(Duration::from_secs(10));
            continue;
        };
        match compile_document(&ws, id) {
            Ok(()) => {
                failures.remove(&(ws, id));
            }
            Err(e) => {
                let pause = match e.downcast_ref::<ProviderError>() {
                    Some(ProviderError::DailyQuota { .. })
                    | Some(ProviderError::Unavailable { .. })
                    | Some(ProviderError::RateLimited { .. }) => Some((
                        QUOTA_PAUSE,
                        "Quote dei modelli esaurite o modelli sovraccarichi".to_string(),
                    )),
                    Some(ProviderError::BadKey { .. }) => {
                        Some((QUOTA_PAUSE, format!("Chiave API rifiutata: {e}")))
                    }
                    _ if e.to_string().contains("nessuna chiave API") => Some((
                        Duration::from_secs(60),
                        "Serve una chiave API per compilare i documenti".to_string(),
                    )),
                    _ => None,
                };
                if let Some((d, why)) = pause {
                    wait(d, &why);
                    continue;
                }
                // Errore di rete o del documento: qualche tentativo, poi errore.
                let n = failures.entry((ws.clone(), id)).or_default();
                *n += 1;
                if *n >= 3 {
                    if let Ok(store) = workspace::open_store(&ws) {
                        let _ = store.set_compile_state(id, "error", 0, 0, &format!("{e:#}"));
                    }
                    failures.remove(&(ws, id));
                } else {
                    wait(Duration::from_secs(60), &format!("Errore temporaneo: {e:#}"));
                }
            }
        }
    }
}

fn wait(d: Duration, why: &str) {
    let until = chrono::Local::now() + chrono::Duration::from_std(d).unwrap_or_default();
    let at = until.format("%H:%M").to_string();
    update(|s| {
        s.current = None;
        s.message = format!("{why}: riprendo alle {at}");
        s.waiting_until = Some(at);
    });
    nap(d);
    update(|s| s.waiting_until = None);
}

fn next_job() -> Option<(String, i64)> {
    for (ws, _) in workspace::list().ok()? {
        if let Ok(store) = workspace::open_store(&ws) {
            if let Ok(Some(id)) = store.next_to_compile() {
                return Some((ws, id));
            }
        }
    }
    None
}

fn progress(store: &Store, id: i64, done: i64, total: i64, message: &str) -> Result<()> {
    store.set_compile_state(id, "running", done, total, "")?;
    update(|s| {
        s.done = done;
        s.total = total;
        s.message = message.to_string();
    });
    Ok(())
}

// ---- compilazione di un documento -----------------------------------------

pub fn compile_document(ws: &str, id: i64) -> Result<()> {
    let mut store = workspace::open_store(ws)?;
    let doc = store
        .list_documents()?
        .into_iter()
        .find(|d| d.id == id)
        .ok_or_else(|| anyhow!("documento {id} non trovato"))?;
    update(|s| {
        s.current = Some((ws.to_string(), id, doc.title.clone()));
        s.done = doc.compile_done;
        s.total = doc.compile_total;
        s.message = format!("Compilo «{}»…", doc.title);
    });
    let clients = crate::api::settings::clients()?;

    let (markdown, notes) = match doc.kind.as_str() {
        "pdf" => compile_pdf(&store, &clients, &doc)?,
        k if is_spreadsheet(k) => compile_spreadsheet(&store, &clients, &doc)?,
        _ => (store.source_markdown(id)?, Vec::new()),
    };

    progress(&store, id, doc.page_count, doc.page_count, &format!("Scrivo la scheda di «{}»…", doc.title))?;
    let summary = summarize(&store, &clients, &doc, &markdown)?;

    let sections = ingest::sections_of(&doc.title, &markdown);
    let warnings = notes.join("\n");
    store.replace_markdown(id, &markdown, estimate_tokens(&markdown), "compiled", &warnings, &sections)?;
    store.set_summary(id, &summary)?;
    store.set_setting(&summary_key(id), SUMMARY_VERSION)?;
    let status = if notes.is_empty() { "done" } else { "review" };
    store.set_compile_state(id, status, doc.page_count, doc.page_count, &warnings)?;
    update(|s| s.message = format!("«{}» compilato", doc.title));
    Ok(())
}

fn is_spreadsheet(kind: &str) -> bool {
    matches!(kind, "xlsx" | "xlsm" | "xls" | "ods" | "csv")
}

/// Genera testo con la catena di modelli della compilazione.
fn generate(clients: &Clients, models: &[String], system: &str, turn: Turn) -> Result<(String, String)> {
    let mut out = String::new();
    let (model, _) = llm::generate_with_fallback(
        clients,
        models,
        system,
        &[turn],
        |status| update(|s| s.message = status.to_string()),
        |d| {
            out.push_str(d);
            Ok(())
        },
    )?;
    Ok((strip_fence(&out), llm::display_name(&model)))
}

fn strip_fence(s: &str) -> String {
    let t = s.trim();
    if let Some(rest) = t.strip_prefix("```") {
        let rest = rest.split_once('\n').map(|x| x.1).unwrap_or("");
        return rest.trim_end().trim_end_matches("```").trim().to_string();
    }
    t.to_string()
}

// ---- PDF --------------------------------------------------------------------

const PDF_SYSTEM: &str = "\
Sei il compilatore di una knowledge base aziendale. Ricevi le immagini di alcune \
pagine di un documento e il testo che un programma ha estratto da quelle stesse pagine. \
Riscrivi le pagine in Markdown pulito, strutturato e FEDELE.

Regole:
1. Fedeltà assoluta: riporta TUTTO il contenuto, parola per parola. Non riassumere, non \
parafrasare, non correggere il contenuto, non aggiungere nulla che non sia nella pagina. \
Numeri, importi, date, orari, codici e numeri di paragrafo esattamente come scritti.
2. Usa il testo estratto per l'ortografia esatta e le immagini per capire struttura, \
tabelle e figure. Se il testo estratto manca (pagina scansionata), trascrivi dall'immagine.
3. Inizia OGNI pagina con il marcatore <!-- p:N --> su una riga a sé (N = numero della \
pagina indicato nella richiesta), anche se la pagina contiene solo un'immagine.
4. Titoli: un titolo numerato prende il livello dalla profondità del numero: «4.0 \
MAGAZZINO» → «## 4.0 MAGAZZINO»; «4.2 Inventario annuale» → «### 4.2 Inventario \
annuale»; «4.2.1 Titolo» → «#### 4.2.1 Titolo». Titoli non numerati: «##». Un \
paragrafo numerato di testo continuo (es. «4.1 Il materiale deve…») NON è un titolo: \
scrivilo come paragrafo che inizia con il numero in grassetto («**4.1** Il materiale deve…»).
5. Ometti intestazioni e piè di pagina ripetuti, numeri di pagina e loghi.
6. Tabelle: tabelle Markdown complete, con tutte le righe e colonne; se una cella è unita \
su più righe ripeti il valore in ogni riga.
7. Elenchi puntati e numerati come elenchi Markdown.
8. Immagini, foto, schemi, screenshot, esempi di moduli o etichette: descrivili in un \
blocco «> **Immagine:** …» dicendo cosa mostrano e trascrivendo testi, campi e valori \
leggibili. Se è un esempio corretto o errato, dillo.
9. Indici e sommari: elenco semplice, senza numeri di pagina.
10. Rispondi solo con il Markdown, senza commenti né blocchi di codice.";

/// Testo estratto per pagina, dal Markdown con i marcatori `<!-- p:N -->`.
pub fn split_pages(md: &str) -> BTreeMap<i64, String> {
    let mut pages: BTreeMap<i64, String> = BTreeMap::new();
    let mut current = 1;
    for line in md.lines() {
        if let Some(n) = line
            .trim()
            .strip_prefix("<!-- p:")
            .and_then(|r| r.strip_suffix("-->"))
            .and_then(|n| n.trim().parse::<i64>().ok())
        {
            current = n;
            pages.entry(n).or_default();
            continue;
        }
        let p = pages.entry(current).or_default();
        p.push_str(line);
        p.push('\n');
    }
    pages
}

fn compile_pdf(store: &Store, clients: &Clients, doc: &crate::store::DocRow) -> Result<(String, Vec<String>)> {
    let id = doc.id;
    let path = store.dir.join(&doc.original_path);
    let source = store.source_markdown(id)?;
    let pages = split_pages(&source);
    let total = doc.page_count.max(1);
    let toc: String = source
        .lines()
        .filter(|l| l.starts_with("## ") || l.starts_with("### "))
        .take(120)
        .collect::<Vec<_>>()
        .join("\n");
    let models = crate::api::settings::compile_candidates(clients, true)?;
    let done_blocks: BTreeSet<i64> = store.compiled_blocks(id)?.into_iter().map(|b| b.0).collect();

    // Blocchi ancora da compilare.
    let mut pending: Vec<(i64, i64)> = Vec::new();
    let mut first = 1;
    while first <= total {
        let last = (first + PAGES_PER_BLOCK - 1).min(total);
        if !done_blocks.contains(&first) {
            pending.push((first, last));
        }
        first = last + 1;
    }
    // PARALLEL_BLOCKS blocchi alla volta: le pagine si convertono in immagini
    // qui (pdfium non va usato da più thread), solo le richieste al modello
    // partono in parallelo; i salvataggi restano su questo thread.
    for group in pending.chunks(PARALLEL_BLOCKS) {
        let (a, b) = (group[0].0, group[group.len() - 1].1);
        progress(store, id, a - 1, total, &format!("«{}»: pagine {a}–{b} di {total}", doc.title))?;
        let mut inputs = Vec::new();
        for &(first, last) in group {
            let numbers: Vec<usize> = (first..=last).map(|n| n as usize).collect();
            let images: Vec<InlineImage> = ingest::pdf::render_pages_jpeg(&path, &numbers, RENDER_WIDTH)?
                .into_iter()
                .map(|data| InlineImage { mime: "image/jpeg".into(), data })
                .collect();
            inputs.push((first, last, images));
        }
        let results: Vec<(i64, i64, Result<Block>)> = std::thread::scope(|scope| {
            let handles: Vec<_> = inputs
                .into_iter()
                .map(|(first, last, images)| {
                    let (models, pages, toc, title) = (&models, &pages, &toc, &doc.title);
                    scope.spawn(move || {
                        (first, last, compile_pdf_block(clients, models, images, title, toc, pages, first, last))
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().expect("thread di compilazione")).collect()
        });
        let mut first_err = None;
        for (first, last, res) in results {
            match res {
                Ok(block) => {
                    store.save_compiled_block(id, first, last, &block.markdown, block.verified, &block.note, &block.model)?
                }
                Err(e) => {
                    first_err.get_or_insert(e);
                }
            }
        }
        if let Some(e) = first_err {
            return Err(e);
        }
    }

    let mut md = String::new();
    let mut notes = Vec::new();
    for (first, last, text, verified, note, _) in store.compiled_blocks(id)? {
        md.push_str(text.trim());
        md.push_str("\n\n");
        if !verified {
            notes.push(format!("pag. {first}–{last}: {note}"));
        }
    }
    Ok((md, notes))
}

struct Block {
    markdown: String,
    verified: bool,
    note: String,
    model: String,
}

#[allow(clippy::too_many_arguments)]
fn compile_pdf_block(
    clients: &Clients,
    models: &[String],
    images: Vec<InlineImage>,
    title: &str,
    toc: &str,
    pages: &BTreeMap<i64, String>,
    first: i64,
    last: i64,
) -> Result<Block> {
    let local: String = (first..=last)
        .map(|n| format!("<!-- p:{n} -->\n{}", pages.get(&n).map(String::as_str).unwrap_or("").trim()))
        .collect::<Vec<_>>()
        .join("\n\n");
    let mut request = format!(
        "Documento: «{title}».\n\nIndice del documento (estratto automatico, per orientarti \
         sui livelli dei titoli):\n{toc}\n\nPagine da compilare: dalla {first} alla {last}. \
         Le immagini allegate sono, in ordine, le pagine {first}–{last}.\n\n\
         Testo estratto automaticamente da queste pagine:\n\n{local}\n"
    );

    let mut attempt = 0;
    loop {
        let turn = Turn { images: images.clone(), ..Turn::user(request.clone()) };
        let (out, model) = generate(clients, models, PDF_SYSTEM, turn)?;
        let out = ensure_markers(&out, first);
        let check = verify(&local, &out);
        if check.ok() {
            return Ok(Block { markdown: out, verified: true, note: String::new(), model });
        }
        attempt += 1;
        if attempt >= 2 {
            // Meglio il testo originale completo (più le descrizioni delle
            // immagini) di una riscrittura con dei buchi.
            let mut md = local.clone();
            let images: Vec<&str> = out.lines().filter(|l| l.starts_with('>')).collect();
            if !images.is_empty() {
                md.push_str("\n\n");
                md.push_str(&images.join("\n"));
            }
            return Ok(Block {
                markdown: md,
                verified: false,
                note: format!("mantenuto il testo originale, la riscrittura ometteva: {}", check.describe()),
                model,
            });
        }
        request.push_str(&format!(
            "\n\nATTENZIONE: in un tentativo precedente mancavano questi contenuti presenti \
             nelle pagine: {}. Riscrivi le pagine riportando tutto il testo, senza omettere nulla.",
            check.describe()
        ));
    }
}

/// Se il modello ha dimenticato il marcatore della prima pagina, lo aggiunge.
fn ensure_markers(md: &str, first: i64) -> String {
    if md.trim_start().starts_with("<!-- p:") {
        md.to_string()
    } else {
        format!("<!-- p:{first} -->\n{md}")
    }
}

// ---- verifica «senza buchi» ---------------------------------------------------

#[derive(Debug, Default)]
pub struct Check {
    pub missing_numbers: Vec<String>,
    pub missing_words: Vec<String>,
    pub words_total: usize,
    pub numbers_total: usize,
}

impl Check {
    pub fn ok(&self) -> bool {
        let word_ratio = if self.words_total == 0 {
            1.0
        } else {
            1.0 - self.missing_words.len() as f64 / self.words_total as f64
        };
        // Tolleranza minima per i numeri (sillabazione, refusi dell'estrazione).
        let numbers_ok = self.missing_numbers.len() <= self.numbers_total / 50;
        numbers_ok && word_ratio >= 0.93
    }

    pub fn describe(&self) -> String {
        let mut parts = Vec::new();
        if !self.missing_numbers.is_empty() {
            parts.push(format!(
                "numeri {}",
                self.missing_numbers.iter().take(15).cloned().collect::<Vec<_>>().join(", ")
            ));
        }
        if !self.missing_words.is_empty() {
            parts.push(format!(
                "parole {}",
                self.missing_words.iter().take(15).cloned().collect::<Vec<_>>().join(", ")
            ));
        }
        parts.join("; ")
    }
}

fn norm_char(c: char) -> char {
    match c {
        'à' | 'á' | 'â' | 'À' | 'Á' => 'a',
        'è' | 'é' | 'ê' | 'È' | 'É' => 'e',
        'ì' | 'í' | 'î' | 'Ì' | 'Í' => 'i',
        'ò' | 'ó' | 'ô' | 'Ò' | 'Ó' => 'o',
        'ù' | 'ú' | 'û' | 'Ù' | 'Ú' => 'u',
        c => c.to_ascii_lowercase(),
    }
}

/// Parole (≥ 4 lettere) e numeri (solo cifre, ≥ 2 cifre) di un testo.
fn tokens(text: &str) -> (BTreeSet<String>, BTreeSet<String>) {
    // Ricongiunge le parole sillabate a fine riga («proce-\ndura»).
    let text = text.replace("-\n", "").replace("<!--", " ").replace("-->", " ");
    let mut words = BTreeSet::new();
    let mut numbers = BTreeSet::new();
    let chars: Vec<char> = text.chars().map(norm_char).collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_digit() {
            // Numero con separatori interni: 1.000,50 · 16:00 · 23.4.1
            let mut digits = String::new();
            while i < chars.len()
                && (chars[i].is_ascii_digit()
                    || (matches!(chars[i], '.' | ',' | ':' | '/')
                        && i + 1 < chars.len()
                        && chars[i + 1].is_ascii_digit()))
            {
                if chars[i].is_ascii_digit() {
                    digits.push(chars[i]);
                }
                i += 1;
            }
            if digits.len() >= 2 {
                numbers.insert(digits);
            }
        } else if chars[i].is_alphabetic() {
            let mut w = String::new();
            while i < chars.len() && chars[i].is_alphabetic() {
                w.push(chars[i]);
                i += 1;
            }
            if w.chars().count() >= 4 {
                words.insert(w);
            }
        } else {
            i += 1;
        }
    }
    (words, numbers)
}

/// Contenuti del testo estratto che mancano nella versione compilata.
/// Toglie i numeri di pagina dalle righe di un indice («10.3 Modifica ...... 26»):
/// la riscrittura li omette giustamente e non vanno contati come dati persi.
fn strip_toc_page_numbers(text: &str) -> String {
    static TOC: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = TOC.get_or_init(|| regex::Regex::new(r"(?:[.…]\s?){3,}\s*\d{1,4}\s*$").unwrap());
    text.lines().map(|l| re.replace(l.trim_end(), "").into_owned()).collect::<Vec<_>>().join("\n")
}

pub fn verify(local: &str, compiled: &str) -> Check {
    let local = strip_toc_page_numbers(local);
    let (lw, ln) = tokens(&local);
    // Pagine quasi senza testo (immagini, scansioni): niente da confrontare.
    if lw.len() < 12 {
        return Check::default();
    }
    let (cw, cn) = tokens(compiled);
    // I numeri possono comparire «spezzati» nella versione compilata
    // (es. «1.000» in una cella e «,50» in un'altra): si cerca anche come
    // sottostringa della sequenza di cifre compilata.
    let all_digits: String = cn.iter().cloned().collect::<Vec<_>>().join(" ");
    let mut c = Check { words_total: lw.len(), numbers_total: ln.len(), ..Default::default() };
    for n in &ln {
        if !cn.contains(n) && !all_digits.contains(n.as_str()) {
            c.missing_numbers.push(n.clone());
        }
    }
    for w in &lw {
        if !cw.contains(w) {
            c.missing_words.push(w.clone());
        }
    }
    c
}

// ---- fogli di calcolo --------------------------------------------------------

const SHEET_SYSTEM: &str = "\
Sei il compilatore di una knowledge base aziendale. Ricevi la struttura di un file di \
fogli di calcolo (per ogni foglio: dimensioni, intestazioni e le prime righe). Scrivi una \
guida in Markdown che permetta a un assistente di consultare correttamente le tabelle.

Struttura:
# Guida al file
Una o due frasi: cosa contiene il file nel complesso e a cosa serve.
Poi, per ogni foglio:
## Foglio «nome»
- **Contenuto:** cosa elenca il foglio (es. tariffe, località, codici…).
- **Come si legge:** cosa rappresentano righe e colonne, unità di misura, valuta, \
fasce (es. peso, zona), eventuali legende o note.
- **Domande a cui risponde:** 2–3 esempi concreti.
- **Collegamenti:** se si usa insieme ad altri fogli (es. il codice zona di un foglio \
serve per cercare la tariffa in un altro).

Regole: descrivi solo ciò che vedi; non inventare valori; se il significato di una \
colonna non è chiaro dillo. Rispondi solo con il Markdown.";

fn compile_spreadsheet(store: &Store, clients: &Clients, doc: &crate::store::DocRow) -> Result<(String, Vec<String>)> {
    let source = store.source_markdown(doc.id)?;
    if store.compiled_blocks(doc.id)?.is_empty() {
        progress(store, doc.id, 0, doc.page_count, &format!("«{}»: guida ai fogli…", doc.title))?;
        let overview = sheet_overview(&source, 60_000);
        let models = crate::api::settings::compile_candidates(clients, false)?;
        let request = format!("File: «{}» ({}).\n\n{overview}", doc.title, doc.filename);
        let (guide, model) = generate(clients, &models, SHEET_SYSTEM, Turn::user(request))?;
        store.save_compiled_block(doc.id, 0, 0, &guide, true, "", &model)?;
    }
    let guide = store.compiled_blocks(doc.id)?.remove(0).2;
    // La guida va prima delle tabelle, che restano identiche all'originale.
    Ok((format!("{}\n\n{}", guide.trim(), source.trim()), Vec::new()))
}

/// Per ogni foglio: titolo e prime righe della tabella, entro `max_chars`.
pub fn sheet_overview(md: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut rows_in_sheet = 0;
    let mut total_rows: BTreeMap<String, usize> = BTreeMap::new();
    let mut sheet = String::new();
    for line in md.lines() {
        if let Some(name) = line.strip_prefix("## ") {
            sheet = name.to_string();
            rows_in_sheet = 0;
            out.push_str(&format!("\n{line}\n"));
            continue;
        }
        if line.starts_with('|') {
            *total_rows.entry(sheet.clone()).or_default() += 1;
            rows_in_sheet += 1;
            if rows_in_sheet <= 14 && out.len() < max_chars {
                out.push_str(line.chars().take(600).collect::<String>().as_str());
                out.push('\n');
            }
        } else if !line.trim().is_empty() && !line.starts_with("<!--") && out.len() < max_chars {
            out.push_str(line);
            out.push('\n');
        }
    }
    out.push_str("\nRighe per foglio: ");
    out.push_str(
        &total_rows.iter().map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>().join("; "),
    );
    out
}

// ---- scheda del documento ----------------------------------------------------

const SUMMARY_SYSTEM: &str = "\
Sei il bibliotecario di una knowledge base aziendale. Leggi il documento e scrivi la sua \
scheda in italiano, in Markdown, esattamente con queste cinque righe:
**Di cosa tratta:** una o due frasi.
**Quando consultarlo:** i casi pratici in cui serve (es. «per sapere come aprire una pratica di …»).
**Si applica a:** le situazioni concrete in cui questo documento va SEMPRE verificato anche se \
la domanda non lo nomina, come elenco di parole chiave separate da virgola, con sinonimi e \
forme diverse delle parole che userebbe chi lavora (es. per una polizza: danno, danni, \
danneggiata, rotta, furto, rubata, smarrimento, ammanco, sinistro, risarcimento, denuncia). \
Al massimo 30 parole chiave, le più specifiche del documento.
**Argomenti principali:** elenco separato da punto e virgola, con i numeri di paragrafo se ci sono.
**Collegamenti:** quali altri documenti dell'elenco fornito sono citati o strettamente \
collegati e perché, nel formato D<n> (titolo): motivo; scrivi «nessuno» se non ce ne sono.
Non inventare: usa solo ciò che c'è nel documento.";

/// Versione del formato della scheda: le schede più vecchie vengono riscritte
/// in background (senza ricompilare il documento).
pub const SUMMARY_VERSION: &str = "2";

fn summary_key(id: i64) -> String {
    format!("summary_version:{id}")
}

/// Riscrive la scheda del primo documento compilato con una scheda di
/// formato precedente. `Ok(false)` se non c'è nulla da aggiornare.
fn refresh_next_summary() -> Result<bool> {
    for (ws, _) in workspace::list()? {
        let store = workspace::open_store(&ws)?;
        let Some(doc) = store.list_documents()?.into_iter().find(|d| {
            matches!(d.compile_status.as_str(), "done" | "review")
                && store.get_setting(&summary_key(d.id)).ok().flatten().as_deref() != Some(SUMMARY_VERSION)
        }) else {
            continue;
        };
        update(|s| {
            s.current = Some((ws.clone(), doc.id, doc.title.clone()));
            s.message = format!("Aggiorno la scheda di «{}»…", doc.title);
        });
        let clients = crate::api::settings::clients()?;
        let markdown = store.document_markdown(doc.id)?;
        let summary = summarize(&store, &clients, &doc, &markdown)?;
        store.set_summary(doc.id, &summary)?;
        store.set_setting(&summary_key(doc.id), SUMMARY_VERSION)?;
        update(|s| {
            s.current = None;
            s.message = format!("Scheda di «{}» aggiornata", doc.title);
        });
        return Ok(true);
    }
    Ok(false)
}

fn summarize(store: &Store, clients: &Clients, doc: &crate::store::DocRow, markdown: &str) -> Result<String> {
    let others: String = store
        .list_documents()?
        .into_iter()
        .filter(|d| d.id != doc.id)
        .map(|d| format!("- D{} — {} ({})", d.id, d.title, d.filename))
        .collect::<Vec<_>>()
        .join("\n");
    // ~120k token al massimo: per i documenti enormi basta l'inizio e la struttura.
    let body: String = markdown.chars().take(430_000).collect();
    let request = format!(
        "Altri documenti della knowledge base:\n{others}\n\nDocumento D{}: «{}» ({}):\n\n{body}",
        doc.id, doc.title, doc.filename
    );
    let models = crate::api::settings::compile_candidates(clients, false)?;
    let (s, _) = generate(clients, &models, SUMMARY_SYSTEM, Turn::user(request))?;
    Ok(s)
}

// ---- parole chiave delle sezioni (Contextual Retrieval) --------------------

const KEYWORDS_SYSTEM: &str = "\
Prepari l'indice di ricerca di una knowledge base aziendale. Chi cerca scrive domande \
brevi, colloquiali o gergali, con parole diverse da quelle del documento. Per ogni sezione \
numerata scrivi UNA riga nel formato «N: domanda; domanda; domanda; parole chiave»:
- 2 o 3 domande tipiche a cui la sezione risponde, scritte come le farebbe un operatore \
che descrive il suo caso concreto (es. per «darne immediato avviso alla Società» in una \
polizza: «la merce è arrivata danneggiata, entro quando devo fare la denuncia \
all'assicurazione?»; «ho un sinistro, chi devo avvisare?»);
- poi 6-10 parole chiave: sinonimi e termini d'uso comune (es. danno, danneggiata, rotta, \
denuncia, sinistro, avvisare assicurazione).
Non ripetere il titolo della sezione. Scrivi solo le righe, nient'altro.";

/// Versione delle parole chiave: quelle più vecchie (o mancanti) vengono
/// ricalcolate in background.
pub const KEYWORDS_VERSION: &str = "2";

/// Sezioni per richiesta e caratteri di testo per sezione.
const KEYWORDS_BATCH: usize = 30;
const KEYWORDS_SNIPPET: usize = 900;

/// Calcola subito le parole chiave mancanti di tutte le knowledge base
/// (senza il thread di compilazione); restituisce i documenti aggiornati.
pub fn refresh_all_keywords() -> Result<usize> {
    let mut n = 0;
    while refresh_next_keywords()? {
        n += 1;
        eprintln!("{}", state().message);
    }
    Ok(n)
}

/// Calcola le parole chiave del primo documento che non le ha.
/// `Ok(false)` se non c'è nulla da fare.
fn refresh_next_keywords() -> Result<bool> {
    for (ws, _) in workspace::list()? {
        let mut store = workspace::open_store(&ws)?;
        let Some(doc) = store.list_documents()?.into_iter().find(|d| {
            matches!(d.compile_status.as_str(), "done" | "review" | "manual")
                && store.get_setting(&crate::store::keywords_key(d.id)).ok().flatten().as_deref()
                    != Some(KEYWORDS_VERSION)
        }) else {
            continue;
        };
        update(|s| {
            s.current = Some((ws.clone(), doc.id, doc.title.clone()));
            s.message = format!("Preparo le parole chiave di «{}»…", doc.title);
        });
        let clients = crate::api::settings::clients()?;
        let sections = store.section_rows(doc.id)?;
        let batches: Vec<_> = sections.chunks(KEYWORDS_BATCH).collect();
        let mut all = Vec::new();
        for (i, batch) in batches.iter().enumerate() {
            update(|s| {
                s.message = format!("Parole chiave di «{}» ({} di {})…", doc.title, i + 1, batches.len())
            });
            let request = keywords_request(&doc.title, &doc.summary, batch);
            let models = crate::api::settings::compile_candidates(&clients, false)?;
            let (reply, _) = generate(&clients, &models, KEYWORDS_SYSTEM, Turn::user(request))?;
            all.extend(parse_keywords(&reply, batch));
        }
        store.set_section_keywords(&all)?;
        store.set_setting(&crate::store::keywords_key(doc.id), KEYWORDS_VERSION)?;
        update(|s| {
            s.current = None;
            s.message = format!("Parole chiave di «{}» pronte", doc.title);
        });
        return Ok(true);
    }
    Ok(false)
}

fn keywords_request(title: &str, summary: &str, batch: &[(i64, String, String)]) -> String {
    let mut out = format!("Documento: «{title}»\n{summary}\n\nSezioni:\n");
    for (n, (_, path, text)) in batch.iter().enumerate() {
        let snippet: String = text.chars().take(KEYWORDS_SNIPPET).collect();
        out.push_str(&format!("\n[{}] {}\n{}\n", n + 1, path, snippet.trim()));
    }
    out
}

/// Righe «N: parole» → (id sezione, parole). Ignora le righe non valide.
fn parse_keywords(reply: &str, batch: &[(i64, String, String)]) -> Vec<(i64, String)> {
    let re = regex::Regex::new(r"^\W*\[?(\d{1,3})\]?\s*[:.)\-–]\s*(.+)$").unwrap();
    reply
        .lines()
        .filter_map(|l| {
            let c = re.captures(l.trim())?;
            let n: usize = c[1].parse().ok()?;
            let (id, _, _) = batch.get(n.checked_sub(1)?)?;
            let words: String = c[2].replace('*', "").chars().take(700).collect();
            Some((*id, words.trim().to_string()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_pages_by_marker() {
        let p = split_pages("intro\n<!-- p:2 -->\nB\n<!-- p:3 -->\nC\n");
        assert_eq!(p[&1].trim(), "intro");
        assert_eq!(p[&2].trim(), "B");
        assert_eq!(p[&3].trim(), "C");
    }

    #[test]
    fn verification_detects_missing_content() {
        let local = "Il modulo va consegnato in segreteria entro le ore 16:00 del venerdì, con una \
                     tolleranza di 5 giorni lavorativi e una penale di 12,50 euro per ogni giorno \
                     di ritardo secondo il listino interno dell'ufficio acquisti.";
        let good = "**4.1** Il modulo va consegnato in segreteria entro le ore 16:00 del venerdì, \
                    con una tolleranza di 5 giorni lavorativi e una penale di 12,50 euro per ogni \
                    giorno di ritardo secondo il listino interno dell'ufficio acquisti.";
        assert!(verify(local, good).ok());

        let summary = "Il modulo va consegnato in segreteria il venerdì, con tolleranza e penale per \
                       ogni giorno di ritardo secondo il listino dell'ufficio.";
        let c = verify(local, summary);
        assert!(!c.ok());
        assert!(c.missing_numbers.contains(&"1600".to_string()));
        assert!(c.missing_numbers.contains(&"1250".to_string()));
    }

    #[test]
    fn image_pages_are_not_checked() {
        assert!(verify("Logo", "> **Immagine:** logo aziendale").ok());
    }

    #[test]
    fn sillabation_is_tolerated() {
        let local = "La proce-\ndura di apertura della pratica richiede la compilazione completa \
                     del modulo elettronico predisposto dalla direzione centrale per tutte le sedi.";
        let comp = "La procedura di apertura della pratica richiede la compilazione completa del \
                    modulo elettronico predisposto dalla direzione centrale per tutte le sedi.";
        assert!(verify(local, comp).ok());
    }

    #[test]
    fn overview_keeps_headers_and_counts_rows() {
        let md = "<!-- p:1 -->\n## Foglio: Tariffe\n\n| Zona | 100 kg |\n| --- | --- |\n| A | 10 |\n| B | 12 |\n";
        let o = sheet_overview(md, 10_000);
        assert!(o.contains("## Foglio: Tariffe"));
        assert!(o.contains("| A | 10 |"));
        assert!(o.contains("Foglio: Tariffe: 4"));
    }

    #[test]
    fn index_page_numbers_are_not_missing_data() {
        let local = "Indice\n- 10.3. Modifica Automezzo.................... 26\n- 11. Hub ............ 27\n\
                     - 11.1 Lista Centri Smistamento.......... 28\n- 12. Account Email … … … 29\n\
                     Il manuale descrive tutte le funzioni del gestionale per gli affiliati.";
        let compiled = "## Indice\n- 10.3 Modifica Automezzo\n- 11 Hub\n- 11.1 Lista Centri Smistamento\n\
                        - 12 Account Email\n\nIl manuale descrive tutte le funzioni del gestionale per gli affiliati.";
        let c = verify(local, compiled);
        assert!(c.missing_numbers.is_empty(), "{:?}", c.missing_numbers);
        // Un numero vero che manca resta segnalato.
        let c = verify(&format!("{local}\nLa tolleranza è di 45 minuti."), compiled);
        assert_eq!(c.missing_numbers, vec!["45".to_string()]);
    }

    #[test]
    fn parses_keyword_lines() {
        let batch = vec![(10, "A".to_string(), "t".to_string()), (11, "B".to_string(), "t".to_string())];
        let reply = "Ecco:\n1: avvisare assicurazione, denuncia danno\n**2.** sinistro, entro quando\n7: fuori\nriga senza numero";
        assert_eq!(
            parse_keywords(reply, &batch),
            vec![(10, "avvisare assicurazione, denuncia danno".to_string()), (11, "sinistro, entro quando".to_string())]
        );
    }
}
