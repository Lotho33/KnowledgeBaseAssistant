//! Memoria delle risposte: le domande già poste (o quasi uguali) ricevono la
//! risposta salvata senza chiamare il modello, risparmiando quota.
//!
//! Il confronto è volutamente prudente: parole significative ridotte alla
//! radice (stemming leggero per l'italiano), similarità di Jaccard alta e
//! numeri identici. Le risposte valgono solo per la «revisione» della
//! knowledge base con cui sono state generate (documenti, documenti fissati,
//! istruzioni): se cambia qualcosa non vengono più riusate.

use std::collections::BTreeSet;

use anyhow::Result;
use rusqlite::{params, OptionalExtension};
use sha2::{Digest, Sha256};

use crate::store::{now, Store, STOPWORDS};

/// Similarità minima per riusare una risposta.
const MIN_SIMILARITY: f64 = 0.75;

pub const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS answer_cache (
    id           INTEGER PRIMARY KEY,
    question     TEXT NOT NULL,
    norm         TEXT NOT NULL,
    terms        TEXT NOT NULL,
    answer       TEXT NOT NULL,
    meta         TEXT NOT NULL,
    kb_revision  TEXT NOT NULL,
    approved     INTEGER NOT NULL DEFAULT 0,
    hits         INTEGER NOT NULL DEFAULT 0,
    created_at   TEXT NOT NULL,
    last_used_at TEXT
);
CREATE INDEX IF NOT EXISTS answer_cache_rev ON answer_cache(kb_revision);
"#;

#[derive(Debug, Clone)]
pub struct CachedAnswer {
    pub id: i64,
    pub question: String,
    pub answer: String,
    pub approved: bool,
    pub created_at: String,
}

fn strip_accents(c: char) -> char {
    match c {
        'à' | 'á' | 'â' | 'ä' => 'a',
        'è' | 'é' | 'ê' | 'ë' => 'e',
        'ì' | 'í' | 'î' | 'ï' => 'i',
        'ò' | 'ó' | 'ô' | 'ö' => 'o',
        'ù' | 'ú' | 'û' | 'ü' => 'u',
        c => c,
    }
}

/// Domanda normalizzata: minuscole, senza accenti né punteggiatura.
pub fn normalize(q: &str) -> String {
    q.to_lowercase()
        .chars()
        .map(strip_accents)
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Radice di una parola italiana (stemming leggero sui suffissi più comuni).
pub fn stem(w: &str) -> String {
    const SUFFIXES: &[&str] = &[
        "azione", "azioni", "amente", "mente", "ando", "endo", "iscono", "iamo", "isce", "isco",
        "isci", "ono", "ano",
        "ire", "ere", "are", "ato", "ata", "ati", "ate", "uto", "uta", "ito", "ita", "o", "a", "i", "e",
    ];
    for s in SUFFIXES {
        if let Some(root) = w.strip_suffix(s) {
            if root.chars().count() >= 3 {
                return root.to_string();
            }
        }
    }
    w.to_string()
}

/// Parole significative (radici) e numeri di una domanda.
pub fn terms(q: &str) -> (BTreeSet<String>, BTreeSet<String>) {
    let norm = normalize(q);
    let mut words = BTreeSet::new();
    let mut numbers = BTreeSet::new();
    for w in norm.split(' ') {
        if w.chars().all(|c| c.is_ascii_digit()) {
            numbers.insert(w.to_string());
        } else if w.chars().count() >= 3 && !STOPWORDS.contains(&w) && !EXTRA_STOPWORDS.contains(&w) {
            words.insert(stem(w));
        }
    }
    (words, numbers)
}

/// Parole di contorno tipiche delle domande, ignorate nel confronto.
const EXTRA_STOPWORDS: &[&str] = &[
    "si", "mi", "ci", "vi", "il", "lo", "la", "un", "una", "dei", "come", "cosa", "qual",
    "potresti", "puoi", "dimmi", "spiegami", "vorrei", "sapere", "bisogna", "serve", "servono",
    "procedura", "modo", "per", "favore", "grazie", "ciao", "esattamente",
];

fn jaccard(a: &BTreeSet<String>, b: &BTreeSet<String>) -> f64 {
    if a.is_empty() && b.is_empty() {
        return 1.0;
    }
    let inter = a.intersection(b).count() as f64;
    let union = a.union(b).count() as f64;
    inter / union
}

/// Similarità fra due domande (0..1); 0 se i numeri non coincidono.
pub fn similarity(q1: &str, q2: &str) -> f64 {
    if normalize(q1) == normalize(q2) {
        return 1.0;
    }
    let (w1, n1) = terms(q1);
    let (w2, n2) = terms(q2);
    if n1 != n2 || w1.len() < 2 || w2.len() < 2 {
        return 0.0;
    }
    jaccard(&w1, &w2)
}

fn encode_terms(q: &str) -> String {
    let (w, n) = terms(q);
    w.into_iter().chain(n.into_iter().map(|x| format!("#{x}"))).collect::<Vec<_>>().join(" ")
}

impl Store {
    /// Impronta dello stato della knowledge base che influenza le risposte.
    pub fn kb_revision(&self) -> Result<String> {
        let mut h = Sha256::new();
        let mut st = self
            .conn
            .prepare("SELECT id, updated_at, pinned, title FROM document ORDER BY id")?;
        let rows = st.query_map([], |r| {
            Ok(format!(
                "{}|{}|{}|{}",
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?
            ))
        })?;
        for r in rows {
            h.update(r?.as_bytes());
            h.update(b"\n");
        }
        h.update(self.get_setting("instructions")?.unwrap_or_default().as_bytes());
        h.update(crate::answer::DEFAULT_INSTRUCTIONS.as_bytes());
        Ok(format!("{:x}", h.finalize())[..16].to_string())
    }

    /// Risposta salvata più simile alla domanda, se abbastanza simile.
    pub fn find_cached_answer(&self, question: &str) -> Result<Option<CachedAnswer>> {
        let rev = self.kb_revision()?;
        let mut st = self.conn.prepare(
            "SELECT id, question, answer, approved, created_at FROM answer_cache
             WHERE kb_revision = ?1",
        )?;
        let rows = st.query_map([&rev], |r| {
            Ok(CachedAnswer {
                id: r.get(0)?,
                question: r.get(1)?,
                answer: r.get(2)?,
                approved: r.get::<_, i64>(3)? != 0,
                created_at: r.get(4)?,
            })
        })?;
        let mut best: Option<(f64, CachedAnswer)> = None;
        for c in rows {
            let c = c?;
            let s = similarity(question, &c.question);
            // A parità di somiglianza vince la risposta approvata.
            let score = s + if c.approved { 0.001 } else { 0.0 };
            if s >= MIN_SIMILARITY && best.as_ref().is_none_or(|(b, _)| score > *b) {
                best = Some((score, c));
            }
        }
        Ok(best.map(|(_, c)| c))
    }

    /// Salva (o sostituisce, per la stessa domanda) una risposta.
    pub fn save_cached_answer(&self, question: &str, answer: &str, meta: &str) -> Result<i64> {
        let rev = self.kb_revision()?;
        let norm = normalize(question);
        self.conn.execute(
            "DELETE FROM answer_cache WHERE norm = ?1 AND kb_revision = ?2",
            params![norm, rev],
        )?;
        self.conn.execute(
            "INSERT INTO answer_cache(question, norm, terms, answer, meta, kb_revision, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![question, norm, encode_terms(question), answer, meta, rev, now()],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn touch_cached_answer(&self, id: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE answer_cache SET hits = hits + 1, last_used_at = ?2 WHERE id = ?1",
            params![id, now()],
        )?;
        Ok(())
    }

    pub fn set_cached_answer_approved(&self, id: i64, approved: bool) -> Result<()> {
        self.conn.execute(
            "UPDATE answer_cache SET approved = ?2 WHERE id = ?1",
            params![id, approved as i64],
        )?;
        Ok(())
    }

    pub fn delete_cached_answer(&self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM answer_cache WHERE id = ?1", [id])?;
        Ok(())
    }

    /// (risposte valide per la knowledge base attuale, di cui approvate, riusi totali)
    pub fn answer_memory_stats(&self) -> Result<(i64, i64, i64)> {
        let rev = self.kb_revision()?;
        Ok(self.conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(approved), 0), COALESCE(SUM(hits), 0)
             FROM answer_cache WHERE kb_revision = ?1",
            [&rev],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?)
    }

    pub fn clear_answer_memory(&self) -> Result<()> {
        self.conn.execute("DELETE FROM answer_cache", [])?;
        Ok(())
    }

    pub fn cached_answer_id_of_message(&self, message_id: i64) -> Result<Option<i64>> {
        Ok(self
            .conn
            .query_row("SELECT cache_id FROM message WHERE id = ?1", [message_id], |r| r.get(0))
            .optional()?
            .flatten())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stems_italian_variants() {
        assert_eq!(stem("inserisce"), stem("inserire"));
        assert_eq!(stem("sospende"), stem("sospendere"));
        assert_eq!(stem("inserisco"), stem("inserire"));
        assert_eq!(stem("inseriscono"), stem("inserisce"));
        assert_eq!(stem("rimborso"), stem("rimborsano"));
        assert_eq!(stem("spedizione"), stem("spedizioni"));
        assert_ne!(stem("fattura"), stem("fattorino"));
    }

    #[test]
    fn similar_questions_match() {
        assert_eq!(similarity("Come si registra un reso?", "come si registra un reso"), 1.0);
        assert!(similarity("come si registra un reso?", "Come registrare i resi") >= MIN_SIMILARITY);
        assert!(similarity("come si sospende un ordine?", "come sospendere gli ordini?") >= MIN_SIMILARITY);
    }

    #[test]
    fn different_questions_do_not_match() {
        assert!(similarity("come si sospende un ordine?", "come si annulla un ordine?") < MIN_SIMILARITY);
        assert!(similarity("costo di 2 colli verso Torino", "costo di 3 colli verso Torino") < MIN_SIMILARITY);
        assert!(similarity("come stampo una fattura?", "come stampo un fattorino?") < MIN_SIMILARITY);
        assert!(similarity("reso", "reso merce danneggiata") < MIN_SIMILARITY);
    }

    #[test]
    fn cache_roundtrip_and_revision() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Store::open(dir.path()).unwrap();
        let id = s.save_cached_answer("Come si registra un reso?", "Risposta", "meta").unwrap();
        let hit = s.find_cached_answer("come registrare un reso").unwrap().unwrap();
        assert_eq!(hit.id, id);
        assert!(s.find_cached_answer("come si annulla un reso?").unwrap().is_none());

        // Cambiano i documenti: la risposta non vale più.
        s.insert_document(
            &crate::store::NewDocument {
                title: "Nuovo",
                filename: "n.txt",
                kind: "txt",
                sha256: "z",
                original_path: "originals/n.txt",
                markdown: "testo",
                page_count: 1,
                token_estimate: 1,
                conversion: "local",
                warnings: "",
            },
            &[],
        )
        .unwrap();
        assert!(s.find_cached_answer("come si registra un reso").unwrap().is_none());
        assert_eq!(s.answer_memory_stats().unwrap().0, 0);
    }

    #[test]
    fn migrates_old_message_table_and_feedback() {
        let dir = tempfile::tempdir().unwrap();
        {
            let s = Store::open(dir.path()).unwrap();
            // Simula un database della prima versione, senza le nuove colonne.
            s.conn
                .execute_batch(
                    "ALTER TABLE message DROP COLUMN cache_id;
                     ALTER TABLE message DROP COLUMN feedback;
                     PRAGMA user_version = 1;",
                )
                .unwrap();
            let chat = s.create_chat("c").unwrap();
            s.add_message_old_style(chat);
        }
        let s = Store::open(dir.path()).unwrap();
        let chat = s.list_chats().unwrap()[0].0;
        assert_eq!(s.messages(chat).unwrap()[0].feedback, 0);

        let cache = s.save_cached_answer("come si apre un reclamo?", "R", "m").unwrap();
        let msg = s.add_message_with_cache(chat, "assistant", "R", "m", Some(cache)).unwrap();
        assert_eq!(s.cached_answer_id_of_message(msg).unwrap(), Some(cache));
        s.delete_cached_answer(cache).unwrap();
        assert!(s.find_cached_answer("come si apre un reclamo").unwrap().is_none());
    }
}

#[cfg(test)]
impl Store {
    fn add_message_old_style(&self, chat_id: i64) {
        self.conn
            .execute(
                "INSERT INTO message(chat_id, role, content, meta, created_at) VALUES (?1, 'user', 'x', '', 'now')",
                [chat_id],
            )
            .unwrap();
    }
}
