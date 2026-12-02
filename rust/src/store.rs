//! Archivio di un workspace: un file SQLite + la cartella degli originali.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension};

const SCHEMA_VERSION: i64 = 2;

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
    text        TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS section_doc ON section(document_id);

CREATE VIRTUAL TABLE IF NOT EXISTS section_fts USING fts5(
    path, text, content='section', content_rowid='id',
    tokenize='unicode61 remove_diacritics 2'
);
CREATE TRIGGER IF NOT EXISTS section_ai AFTER INSERT ON section BEGIN
    INSERT INTO section_fts(rowid, path, text) VALUES (new.id, new.path, new.text);
END;
CREATE TRIGGER IF NOT EXISTS section_ad AFTER DELETE ON section BEGIN
    INSERT INTO section_fts(section_fts, rowid, path, text) VALUES ('delete', old.id, old.path, old.text);
END;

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

/// Aggiunge le colonne introdotte dopo la prima versione dello schema.
fn migrate(conn: &Connection) -> Result<()> {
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
    Ok(())
}

pub fn now() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

impl Store {
    pub fn open(dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(dir.join("originals"))
            .with_context(|| format!("impossibile creare {}", dir.display()))?;
        let conn = Connection::open(dir.join("kb.sqlite"))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.execute_batch(SCHEMA)?;
        conn.execute_batch(crate::memory::SCHEMA)?;
        migrate(&conn)?;
        conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        Ok(Self { conn, dir: dir.to_path_buf() })
    }

    pub fn originals_dir(&self) -> PathBuf {
        self.dir.join("originals")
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
                page_count, token_estimate, conversion, warnings, pipeline_version, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?12)",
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

    pub fn list_documents(&self) -> Result<Vec<DocRow>> {
        let mut st = self.conn.prepare(
            "SELECT id, title, filename, kind, page_count, token_estimate, pinned, conversion,
                    warnings, created_at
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
            })
        })?;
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

    pub fn delete_document(&self, id: i64) -> Result<()> {
        let (path, _) = self.document_original(id)?;
        self.conn.execute("DELETE FROM document WHERE id = ?1", [id])?;
        let _ = std::fs::remove_file(self.dir.join(path));
        Ok(())
    }

    /// Sezioni più pertinenti per una domanda (ricerca BM25 su FTS5).
    pub fn search_sections(&self, query: &str, limit: usize) -> Result<Vec<(i64, String, Option<i64>, String)>> {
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
             WHERE section_fts MATCH ?1
             ORDER BY bm25(section_fts) LIMIT ?2",
        )?;
        let rows = st.query_map(params![fts_query, limit as i64], |r| {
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
}
