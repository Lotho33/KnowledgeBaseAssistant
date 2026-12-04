//! Archivio di un workspace: un file SQLite + la cartella degli originali.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension};

pub const SCHEMA_VERSION: i64 = 4;

/// Cartella (visibile all'utente) con i documenti di partenza.
pub const ORIGINALS_DIR: &str = "Documenti originali";

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS document (
    id              INTEGER PRIMARY KEY,
    title           TEXT NOT NULL,
    filename        TEXT NOT NULL,
    kind            TEXT NOT NULL,
    sha256          TEXT NOT NULL,
    original_path   TEXT NOT NULL,
    markdown        TEXT NOT NULL,
    page_count      INTEGER NOT NULL DEFAULT 0,
    token_estimate  INTEGER NOT NULL DEFAULT 0,
    pinned          INTEGER NOT NULL DEFAULT 1,
    conversion      TEXT NOT NULL DEFAULT 'local',
    warnings        TEXT NOT NULL DEFAULT '',
    pipeline_version INTEGER NOT NULL,
    created_at      TEXT NOT NULL,
    updated_at      TEXT NOT NULL
);
CREATE UNIQUE INDEX IF NOT EXISTS document_sha ON document(sha256);

CREATE TABLE IF NOT EXISTS section (
    id          INTEGER PRIMARY KEY,
    document_id INTEGER NOT NULL REFERENCES document(id) ON DELETE CASCADE,
    ordinal     INTEGER NOT NULL,
    path        TEXT NOT NULL,
    page        INTEGER,
    text        TEXT NOT NULL,
    keywords    TEXT NOT NULL DEFAULT ''
);
CREATE INDEX IF NOT EXISTS section_doc ON section(document_id);

CREATE TABLE IF NOT EXISTS chat (
    id         INTEGER PRIMARY KEY,
    title      TEXT NOT NULL,
    created_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS message (
    id         INTEGER PRIMARY KEY,
    chat_id    INTEGER NOT NULL REFERENCES chat(id) ON DELETE CASCADE,
    role       TEXT NOT NULL,
    content    TEXT NOT NULL,
    meta       TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);
-- Compilazione: un blocco di pagine (o un'intera parte) riscritto dall'AI.
CREATE TABLE IF NOT EXISTS compiled_block (
    document_id INTEGER NOT NULL REFERENCES document(id) ON DELETE CASCADE,
    first_page  INTEGER NOT NULL,
    last_page   INTEGER NOT NULL,
    markdown    TEXT NOT NULL,
    verified    INTEGER NOT NULL,
    note        TEXT NOT NULL DEFAULT '',
    model       TEXT NOT NULL DEFAULT '',
    PRIMARY KEY (document_id, first_page)
);
CREATE TABLE IF NOT EXISTS setting (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
"#;

/// Parole troppo comuni per essere utili nella ricerca (italiano).
pub const STOPWORDS: &[&str] = &[
    "che", "chi", "come", "con", "cosa", "dei", "del", "della", "delle", "dello", "degli",
    "dal", "dalla", "dalle", "dai", "nel", "nella", "nelle", "nei", "negli", "sul", "sulla",
    "sulle", "sui", "per", "tra", "fra", "una", "uno", "gli", "le", "non", "sono", "devo",
    "deve", "posso", "può", "quale", "quali", "quando", "quanto", "quanti", "dove", "anche",
    "questo", "questa", "quello", "quella", "essere", "fare", "faccio", "hanno", "alla",
    "alle", "allo", "agli", "all", "ogni", "più", "molto", "the", "and",
];

pub struct Store {
    pub conn: Connection,
    pub dir: PathBuf,
}

#[derive(Debug, Clone)]
pub struct DocRow {
    pub id: i64,
    pub title: String,
    pub filename: String,
    pub kind: String,
    pub page_count: i64,
    pub token_estimate: i64,
    pub pinned: bool,
    pub conversion: String,
    pub warnings: String,
    pub created_at: String,
    /// "pending" | "running" | "done" | "review" | "error" | "manual"
    pub compile_status: String,
    pub compile_done: i64,
    pub compile_total: i64,
    pub compile_note: String,
    pub summary: String,
    pub original_path: String,
}

pub struct NewDocument<'a> {
    pub title: &'a str,
    pub filename: &'a str,
    pub kind: &'a str,
    pub sha256: &'a str,
    pub original_path: &'a str,
    pub markdown: &'a str,
    pub page_count: i64,
    pub token_estimate: i64,
    pub conversion: &'a str,
    pub warnings: &'a str,
}

pub struct NewSection {
    pub path: String,
    pub page: Option<i64>,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct MessageRow {
    pub id: i64,
    pub role: String,
    pub content: String,
    pub meta: String,
    pub created_at: String,
    /// Risposta della memoria collegata (salvata o riusata), se c'è.
    pub cache_id: Option<i64>,
    /// 1 = 👍, -1 = 👎, 0 = nessun giudizio.
    pub feedback: i64,
}

/// Indice di ricerca delle sezioni: titolo, parole chiave (sinonimi e termini
/// d'uso generati in compilazione) e testo.
const FTS_SCHEMA: &str = r#"
CREATE VIRTUAL TABLE section_fts USING fts5(
    path, keywords, text, content='section', content_rowid='id',
    tokenize='unicode61 remove_diacritics 2'
);
CREATE TRIGGER section_ai AFTER INSERT ON section BEGIN
    INSERT INTO section_fts(rowid, path, keywords, text) VALUES (new.id, new.path, new.keywords, new.text);
END;
CREATE TRIGGER section_ad AFTER DELETE ON section BEGIN
    INSERT INTO section_fts(section_fts, rowid, path, keywords, text)
        VALUES ('delete', old.id, old.path, old.keywords, old.text);
END;
CREATE TRIGGER section_au AFTER UPDATE ON section BEGIN
    INSERT INTO section_fts(section_fts, rowid, path, keywords, text)
        VALUES ('delete', old.id, old.path, old.keywords, old.text);
    INSERT INTO section_fts(rowid, path, keywords, text) VALUES (new.id, new.path, new.keywords, new.text);
END;
INSERT INTO section_fts(section_fts) VALUES ('rebuild');
"#;

/// Aggiunge le colonne introdotte dopo la prima versione dello schema.
fn migrate(conn: &Connection) -> Result<()> {
    let scols: Vec<String> = conn
        .prepare("SELECT name FROM pragma_table_info('section')")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    if !scols.iter().any(|c| c == "keywords") {
        conn.execute_batch("ALTER TABLE section ADD COLUMN keywords TEXT NOT NULL DEFAULT '';")?;
    }
    let fts: Option<String> = conn
        .query_row("SELECT sql FROM sqlite_master WHERE name = 'section_fts'", [], |r| r.get(0))
        .optional()?;
    if !fts.is_some_and(|sql| sql.contains("keywords")) {
        conn.execute_batch(
            "DROP TRIGGER IF EXISTS section_ai; DROP TRIGGER IF EXISTS section_ad;
             DROP TRIGGER IF EXISTS section_au; DROP TABLE IF EXISTS section_fts;",
        )?;
        conn.execute_batch(FTS_SCHEMA)?;
    }
    let cols: Vec<String> = conn
        .prepare("SELECT name FROM pragma_table_info('message')")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    if !cols.iter().any(|c| c == "cache_id") {
        conn.execute_batch("ALTER TABLE message ADD COLUMN cache_id INTEGER;")?;
    }
    if !cols.iter().any(|c| c == "feedback") {
        conn.execute_batch("ALTER TABLE message ADD COLUMN feedback INTEGER NOT NULL DEFAULT 0;")?;
    }
    let dcols: Vec<String> = conn
        .prepare("SELECT name FROM pragma_table_info('document')")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    for (name, ddl) in [
        ("source_markdown", "ALTER TABLE document ADD COLUMN source_markdown TEXT NOT NULL DEFAULT '';"),
        ("compile_status", "ALTER TABLE document ADD COLUMN compile_status TEXT NOT NULL DEFAULT 'pending';"),
        ("compile_done", "ALTER TABLE document ADD COLUMN compile_done INTEGER NOT NULL DEFAULT 0;"),
        ("compile_total", "ALTER TABLE document ADD COLUMN compile_total INTEGER NOT NULL DEFAULT 0;"),
        ("compile_note", "ALTER TABLE document ADD COLUMN compile_note TEXT NOT NULL DEFAULT '';"),
        ("summary", "ALTER TABLE document ADD COLUMN summary TEXT NOT NULL DEFAULT '';"),
    ] {
        if !dcols.iter().any(|c| c == name) {
            if let Err(e) = conn.execute_batch(ddl) {
                // Aggiunta nel frattempo da un altro processo.
                if !e.to_string().contains("duplicate column") {
                    return Err(e.into());
                }
            }
        }
    }
    // Documenti precedenti: il testo estratto diventa la sorgente; quelli
    // corretti a mano restano come sono.
    conn.execute_batch(
        "UPDATE document SET source_markdown = markdown WHERE source_markdown = '';
         UPDATE document SET compile_status = 'manual' WHERE conversion = 'manual' AND compile_status = 'pending';",
    )?;
    Ok(())
}

/// Nome libero (non ancora usato) nella cartella `dir`: «nome (2).pdf», …
pub fn unique_name(dir: &Path, filename: &str) -> String {
    if !dir.join(filename).exists() {
        return filename.to_string();
    }
    let p = Path::new(filename);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or(filename);
    let ext = p.extension().and_then(|s| s.to_str()).map(|e| format!(".{e}")).unwrap_or_default();
    (2..)
        .map(|i| format!("{stem} ({i}){ext}"))
        .find(|n| !dir.join(n).exists())
        .unwrap()
}

/// Impostazione che registra la versione delle parole chiave di un documento.
pub fn keywords_key(doc: i64) -> String {
    format!("keywords_version:{doc}")
}

pub fn now() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

impl Store {
    pub fn open(dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(dir.join(ORIGINALS_DIR))
            .with_context(|| format!("impossibile creare {}", dir.display()))?;
        let conn = Connection::open(dir.join("kb.sqlite"))?;
        // La compilazione scrive in background mentre l'interfaccia legge.
        conn.busy_timeout(std::time::Duration::from_secs(10))?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        // Schema e migrazioni una connessione alla volta: il thread di
        // compilazione e l'interfaccia aprono l'archivio insieme all'avvio.
        static MIGRATION: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = MIGRATION.lock().unwrap_or_else(|e| e.into_inner());
        conn.pragma_update(None, "journal_mode", "WAL")?;
        let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        let store = Self { conn, dir: dir.to_path_buf() };
        if version < SCHEMA_VERSION {
            store.conn.execute_batch(SCHEMA)?;
            store.conn.execute_batch(crate::memory::SCHEMA)?;
            migrate(&store.conn)?;
            store.migrate_originals()?;
            store.conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        }
        Ok(store)
    }

    /// Cartella dei documenti di partenza (l'utente può aprirla e modificarla).
    pub fn originals_dir(&self) -> PathBuf {
        self.dir.join(ORIGINALS_DIR)
    }

    /// Prima versione: originali in `originals/<sha>.<ext>`. Li sposta nella
    /// cartella visibile con il loro nome di file.
    fn migrate_originals(&self) -> Result<()> {
        let old: Vec<(i64, String, String)> = self
            .conn
            .prepare("SELECT id, original_path, filename FROM document WHERE original_path LIKE 'originals/%'")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<_, _>>()?;
        for (id, rel, filename) in old {
            let src = self.dir.join(&rel);
            let name = unique_name(&self.originals_dir(), &filename);
            if src.exists() {
                std::fs::rename(&src, self.originals_dir().join(&name))?;
            }
            self.conn.execute(
                "UPDATE document SET original_path = ?2 WHERE id = ?1",
                params![id, format!("{ORIGINALS_DIR}/{name}")],
            )?;
        }
        let legacy = self.dir.join("originals");
        if legacy.is_dir() && std::fs::read_dir(&legacy)?.next().is_none() {
            let _ = std::fs::remove_dir(legacy);
        }
        Ok(())
    }

    // ---- impostazioni --------------------------------------------------

    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT value FROM setting WHERE key = ?1", [key], |r| r.get(0))
            .optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO setting(key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    // ---- documenti -----------------------------------------------------

    pub fn find_by_sha(&self, sha: &str) -> Result<Option<i64>> {
        Ok(self
            .conn
            .query_row("SELECT id FROM document WHERE sha256 = ?1", [sha], |r| r.get(0))
            .optional()?)
    }

    pub fn insert_document(&mut self, d: &NewDocument, sections: &[NewSection]) -> Result<i64> {
        let tx = self.conn.transaction()?;
        let ts = now();
        tx.execute(
            "INSERT INTO document(title, filename, kind, sha256, original_path, markdown,
                page_count, token_estimate, conversion, warnings, pipeline_version, created_at, updated_at,
                source_markdown)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?12, ?6)",
            params![
                d.title,
                d.filename,
                d.kind,
                d.sha256,
                d.original_path,
                d.markdown,
                d.page_count,
                d.token_estimate,
                d.conversion,
                d.warnings,
                crate::ingest::PIPELINE_VERSION,
                ts
            ],
        )?;
        let id = tx.last_insert_rowid();
        insert_sections(&tx, id, sections)?;
        tx.commit()?;
        Ok(id)
    }

    pub fn replace_markdown(
        &mut self,
        id: i64,
        markdown: &str,
        token_estimate: i64,
        conversion: &str,
        warnings: &str,
        sections: &[NewSection],
    ) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "UPDATE document SET markdown = ?2, token_estimate = ?3, conversion = ?4,
                warnings = ?5, updated_at = ?6 WHERE id = ?1",
            params![id, markdown, token_estimate, conversion, warnings, now()],
        )?;
        tx.execute("DELETE FROM section WHERE document_id = ?1", [id])?;
        insert_sections(&tx, id, sections)?;
        tx.commit()?;
        Ok(())
    }

    /// Sezioni di un documento: (id, percorso, testo), in ordine.
    pub fn section_rows(&self, doc: i64) -> Result<Vec<(i64, String, String)>> {
        let mut st = self.conn.prepare("SELECT id, path, text FROM section WHERE document_id = ?1 ORDER BY ordinal")?;
        let rows = st.query_map([doc], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn set_section_keywords(&mut self, keywords: &[(i64, String)]) -> Result<()> {
        let tx = self.conn.transaction()?;
        {
            let mut st = tx.prepare("UPDATE section SET keywords = ?2 WHERE id = ?1")?;
            for (id, k) in keywords {
                st.execute(params![id, k])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn list_documents(&self) -> Result<Vec<DocRow>> {
        let mut st = self.conn.prepare(
            "SELECT id, title, filename, kind, page_count, token_estimate, pinned, conversion,
                    warnings, created_at, compile_status, compile_done, compile_total,
                    compile_note, summary, original_path
             FROM document ORDER BY id",
        )?;
        let rows = st.query_map([], |r| {
            Ok(DocRow {
                id: r.get(0)?,
                title: r.get(1)?,
                filename: r.get(2)?,
                kind: r.get(3)?,
                page_count: r.get(4)?,
                token_estimate: r.get(5)?,
                pinned: r.get::<_, i64>(6)? != 0,
                conversion: r.get(7)?,
                warnings: r.get(8)?,
                created_at: r.get(9)?,
                compile_status: r.get(10)?,
                compile_done: r.get(11)?,
                compile_total: r.get(12)?,
                compile_note: r.get(13)?,
                summary: r.get(14)?,
                original_path: r.get(15)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    // ---- compilazione ----------------------------------------------------

    pub fn source_markdown(&self, id: i64) -> Result<String> {
        Ok(self
            .conn
            .query_row("SELECT source_markdown FROM document WHERE id = ?1", [id], |r| r.get(0))?)
    }

    /// Prossimo documento da compilare (il più vecchio in attesa).
    pub fn next_to_compile(&self) -> Result<Option<i64>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id FROM document WHERE compile_status IN ('pending', 'running')
                 ORDER BY compile_status = 'running' DESC, id LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub fn set_compile_state(&self, id: i64, status: &str, done: i64, total: i64, note: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE document SET compile_status = ?2, compile_done = ?3, compile_total = ?4,
                compile_note = ?5 WHERE id = ?1",
            params![id, status, done, total, note],
        )?;
        Ok(())
    }

    /// Rimette in coda un documento (cancella i blocchi già compilati).
    pub fn reset_compilation(&self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM compiled_block WHERE document_id = ?1", [id])?;
        self.set_compile_state(id, "pending", 0, 0, "")
    }

    pub fn compiled_blocks(&self, id: i64) -> Result<Vec<(i64, i64, String, bool, String, String)>> {
        let mut st = self.conn.prepare(
            "SELECT first_page, last_page, markdown, verified, note, model FROM compiled_block
             WHERE document_id = ?1 ORDER BY first_page",
        )?;
        let rows = st.query_map([id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, i64>(3)? != 0, r.get(4)?, r.get(5)?))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn save_compiled_block(
        &self,
        id: i64,
        first: i64,
        last: i64,
        markdown: &str,
        verified: bool,
        note: &str,
        model: &str,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO compiled_block(document_id, first_page, last_page, markdown, verified, note, model)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![id, first, last, markdown, verified as i64, note, model],
        )?;
        Ok(())
    }

    pub fn set_summary(&self, id: i64, summary: &str) -> Result<()> {
        self.conn.execute("UPDATE document SET summary = ?2 WHERE id = ?1", params![id, summary])?;
        Ok(())
    }

    /// Sostituisce il testo estratto (file cambiato) e rimette in coda la compilazione.
    pub fn replace_source(
        &mut self,
        id: i64,
        sha: &str,
        markdown: &str,
        page_count: i64,
        warnings: &str,
        sections: &[NewSection],
    ) -> Result<()> {
        self.replace_markdown(id, markdown, crate::ingest::estimate_tokens(markdown), "local", warnings, sections)?;
        self.conn.execute(
            "UPDATE document SET source_markdown = ?2, sha256 = ?3, page_count = ?4, summary = '' WHERE id = ?1",
            params![id, markdown, sha, page_count],
        )?;
        self.reset_compilation(id)
    }

    /// (id, percorso relativo, sha) di tutti i documenti.
    pub fn document_files(&self) -> Result<Vec<(i64, String, String)>> {
        let mut st = self.conn.prepare("SELECT id, original_path, sha256 FROM document")?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn document_markdown(&self, id: i64) -> Result<String> {
        Ok(self
            .conn
            .query_row("SELECT markdown FROM document WHERE id = ?1", [id], |r| r.get(0))?)
    }

    pub fn document_original(&self, id: i64) -> Result<(String, String)> {
        Ok(self.conn.query_row(
            "SELECT original_path, kind FROM document WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?)
    }

    pub fn set_pinned(&self, id: i64, pinned: bool) -> Result<()> {
        self.conn
            .execute("UPDATE document SET pinned = ?2 WHERE id = ?1", params![id, pinned as i64])?;
        Ok(())
    }

    pub fn rename_document(&self, id: i64, title: &str) -> Result<()> {
        self.conn
            .execute("UPDATE document SET title = ?2 WHERE id = ?1", params![id, title])?;
        Ok(())
    }

    pub fn set_original_path(&self, id: i64, path: &str) -> Result<()> {
        let filename = Path::new(path).file_name().and_then(|s| s.to_str()).unwrap_or(path);
        self.conn.execute(
            "UPDATE document SET original_path = ?2, filename = ?3 WHERE id = ?1",
            params![id, path, filename],
        )?;
        Ok(())
    }

    /// Toglie un documento dalla knowledge base senza toccare il file.
    pub fn forget_document(&self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM document WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn delete_document(&self, id: i64) -> Result<()> {
        let (path, _) = self.document_original(id)?;
        self.conn.execute("DELETE FROM document WHERE id = ?1", [id])?;
        let _ = std::fs::remove_file(self.dir.join(path));
        Ok(())
    }

    /// Sezioni più pertinenti per una domanda (ricerca BM25 su FTS5).
    pub fn search_sections(&self, query: &str, limit: usize) -> Result<Vec<(i64, String, Option<i64>, String)>> {
        self.search_sections_where(query, limit, None)
    }

    /// Come `search_sections`, ma solo nelle sezioni del documento `doc`.
    pub fn search_sections_in(&self, doc: i64, query: &str, limit: usize) -> Result<Vec<(i64, String, Option<i64>, String)>> {
        self.search_sections_where(query, limit, Some(doc))
    }

    fn search_sections_where(
        &self,
        query: &str,
        limit: usize,
        doc: Option<i64>,
    ) -> Result<Vec<(i64, String, Option<i64>, String)>> {
        let terms: Vec<String> = query
            .split(|c: char| !c.is_alphanumeric())
            .map(str::to_lowercase)
            .filter(|w| w.chars().count() >= 3 && !STOPWORDS.contains(&w.as_str()))
            .map(|w| format!("\"{w}\""))
            .collect();
        if terms.is_empty() {
            return Ok(vec![]);
        }
        let fts_query = terms.join(" OR ");
        let mut st = self.conn.prepare(
            "SELECT s.document_id, s.path, s.page, s.text
             FROM section_fts f JOIN section s ON s.id = f.rowid
             WHERE section_fts MATCH ?1 AND (?3 IS NULL OR s.document_id = ?3)
             ORDER BY bm25(section_fts) LIMIT ?2",
        )?;
        let rows = st.query_map(params![fts_query, limit as i64, doc], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    // ---- chat ----------------------------------------------------------

    pub fn create_chat(&self, title: &str) -> Result<i64> {
        self.conn
            .execute("INSERT INTO chat(title, created_at) VALUES (?1, ?2)", params![title, now()])?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn rename_chat(&self, id: i64, title: &str) -> Result<()> {
        self.conn.execute("UPDATE chat SET title = ?2 WHERE id = ?1", params![id, title])?;
        Ok(())
    }

    pub fn delete_chat(&self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM chat WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn list_chats(&self) -> Result<Vec<(i64, String, String)>> {
        let mut st = self
            .conn
            .prepare("SELECT id, title, created_at FROM chat ORDER BY id DESC")?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn add_message(&self, chat_id: i64, role: &str, content: &str, meta: &str) -> Result<i64> {
        self.add_message_with_cache(chat_id, role, content, meta, None)
    }

    pub fn add_message_with_cache(
        &self,
        chat_id: i64,
        role: &str,
        content: &str,
        meta: &str,
        cache_id: Option<i64>,
    ) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO message(chat_id, role, content, meta, created_at, cache_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![chat_id, role, content, meta, now(), cache_id],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn set_message_feedback(&self, id: i64, feedback: i64) -> Result<()> {
        self.conn
            .execute("UPDATE message SET feedback = ?2 WHERE id = ?1", params![id, feedback])?;
        Ok(())
    }

    pub fn delete_messages_from(&self, chat_id: i64, from_id: i64) -> Result<()> {
        self.conn.execute(
            "DELETE FROM message WHERE chat_id = ?1 AND id >= ?2",
            params![chat_id, from_id],
        )?;
        Ok(())
    }

    pub fn messages(&self, chat_id: i64) -> Result<Vec<MessageRow>> {
        let mut st = self.conn.prepare(
            "SELECT id, role, content, meta, created_at, cache_id, feedback
             FROM message WHERE chat_id = ?1 ORDER BY id",
        )?;
        let rows = st.query_map([chat_id], |r| {
            Ok(MessageRow {
                id: r.get(0)?,
                role: r.get(1)?,
                content: r.get(2)?,
                meta: r.get(3)?,
                created_at: r.get(4)?,
                cache_id: r.get(5)?,
                feedback: r.get(6)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Documenti fissati con il loro Markdown, nell'ordine stabile di inserimento
    /// (ordine stabile = prefisso del prompt stabile = cache del provider efficace).
    pub fn pinned_documents(&self) -> Result<Vec<(i64, String, String, String)>> {
        let mut st = self.conn.prepare(
            "SELECT id, title, filename, markdown FROM document WHERE pinned = 1 ORDER BY id",
        )?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}

fn insert_sections(tx: &rusqlite::Transaction, doc_id: i64, sections: &[NewSection]) -> Result<()> {
    // Sezioni nuove: le parole chiave vanno ricalcolate.
    tx.execute("DELETE FROM setting WHERE key = ?1", [keywords_key(doc_id)])?;
    let mut st = tx.prepare(
        "INSERT INTO section(document_id, ordinal, path, page, text) VALUES (?1, ?2, ?3, ?4, ?5)",
    )?;
    for (i, s) in sections.iter().enumerate() {
        st.execute(params![doc_id, i as i64, s.path, s.page, s.text])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concurrent_open_of_old_database() {
        for _ in 0..10 {
            let dir = tempfile::tempdir().unwrap();
            {
                let s = Store::open(dir.path()).unwrap();
                s.conn
                    .execute_batch(
                        "ALTER TABLE document DROP COLUMN summary; PRAGMA user_version = 2;",
                    )
                    .unwrap();
            }
            let p = dir.path().to_path_buf();
            let threads: Vec<_> = (0..4)
                .map(|_| {
                    let p = p.clone();
                    std::thread::spawn(move || Store::open(&p).map(|_| ()))
                })
                .collect();
            for t in threads {
                t.join().unwrap().unwrap();
            }
            assert!(Store::open(dir.path()).unwrap().list_documents().is_ok());
        }
    }

    #[test]
    fn documents_sections_and_search() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Store::open(dir.path()).unwrap();
        let id = s
            .insert_document(
                &NewDocument {
                    title: "Manuale",
                    filename: "m.pdf",
                    kind: "pdf",
                    sha256: "abc",
                    original_path: "originals/m.pdf",
                    markdown: "# Manuale",
                    page_count: 1,
                    token_estimate: 3,
                    conversion: "local",
                    warnings: "",
                },
                &[
                    NewSection { path: "Manuale > Resi".into(), page: Some(1), text: "I resi si gestiscono entro 7 giorni.".into() },
                    NewSection { path: "Manuale > Consegne".into(), page: Some(2), text: "La consegna avviene al piano strada.".into() },
                ],
            )
            .unwrap();
        assert_eq!(s.find_by_sha("abc").unwrap(), Some(id));
        let hits = s.search_sections("come gestisco i resi?", 5).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].1, "Manuale > Resi");
        s.set_pinned(id, false).unwrap();
        assert!(s.pinned_documents().unwrap().is_empty());
    }

    fn doc_with_sections(s: &mut Store) -> i64 {
        let d = NewDocument {
            title: "Polizza",
            filename: "polizza.pdf",
            kind: "pdf",
            sha256: "x",
            original_path: "polizza.pdf",
            markdown: "",
            page_count: 1,
            token_estimate: 10,
            conversion: "compiled",
            warnings: "",
        };
        let sections = vec![
            NewSection { path: "Obblighi in caso di sinistro".into(), page: Some(1), text: "c) darne immediato avviso alla Società".into() },
            NewSection { path: "Denuncia alle autorità".into(), page: Some(1), text: "In caso di furto presentare denuncia".into() },
        ];
        s.insert_document(&d, &sections).unwrap()
    }

    #[test]
    fn keywords_make_sections_findable() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Store::open(dir.path()).unwrap();
        let doc = doc_with_sections(&mut s);
        let q = "entro quando avvisare l'assicurazione";
        assert!(s.search_sections(q, 5).unwrap().is_empty() || s.search_sections(q, 5).unwrap()[0].1 != "Obblighi in caso di sinistro");
        let rows = s.section_rows(doc).unwrap();
        s.set_setting(&keywords_key(doc), "1").unwrap();
        s.set_section_keywords(&[(rows[0].0, "avvisare assicurazione, denuncia danno, entro quando".into())]).unwrap();
        let hits = s.search_sections(q, 5).unwrap();
        assert_eq!(hits[0].1, "Obblighi in caso di sinistro");
        // Il testo restituito resta quello della sezione, senza parole chiave.
        assert!(!hits[0].3.contains("avvisare assicurazione"));
        // Sezioni riscritte: parole chiave da ricalcolare.
        s.replace_markdown(doc, "", 1, "compiled", "", &[NewSection { path: "X".into(), page: None, text: "y".into() }]).unwrap();
        assert_eq!(s.get_setting(&keywords_key(doc)).unwrap(), None);
    }

    #[test]
    fn migrates_search_index_of_schema_3() {
        let dir = tempfile::tempdir().unwrap();
        {
            let mut s = Store::open(dir.path()).unwrap();
            doc_with_sections(&mut s);
            // Come un archivio della versione 3: indice senza parole chiave.
            s.conn
                .execute_batch(
                    "DROP TRIGGER section_ai; DROP TRIGGER section_ad; DROP TRIGGER section_au;
                     DROP TABLE section_fts;
                     ALTER TABLE section DROP COLUMN keywords;
                     CREATE VIRTUAL TABLE section_fts USING fts5(path, text, content='section', content_rowid='id');
                     INSERT INTO section_fts(section_fts) VALUES ('rebuild');
                     PRAGMA user_version = 3;",
                )
                .unwrap();
        }
        let s = Store::open(dir.path()).unwrap();
        assert_eq!(s.search_sections("avviso Società", 5).unwrap()[0].1, "Obblighi in caso di sinistro");
        let doc = s.list_documents().unwrap()[0].id;
        assert!(s.section_rows(doc).unwrap().len() == 2);
    }
}
