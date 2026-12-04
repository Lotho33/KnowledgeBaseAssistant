//! Esportazione dello storico delle conversazioni, per farle rivedere a
//! qualcuno che conosce i documenti (l'utente dell'app spesso non può
//! giudicare da solo se una risposta è corretta).
//!
//! Il file è uno zip con:
//! - `conversazioni.md`: leggibile, una sezione per conversazione;
//! - `conversazioni.json`: gli stessi dati in forma strutturata (modello,
//!   modalità di contesto, giudizi 👍/👎, data), per controlli automatici.

use std::io::Write;
use std::path::Path;

use anyhow::Result;
use serde::Serialize;

use crate::store::Store;

const FORMAT: &str = "kba-conversazioni";
/// Impostazione della knowledge base: data dell'ultima esportazione.
pub const LAST_EXPORT_KEY: &str = "chats_exported_until";

#[derive(Serialize)]
pub struct HistoryDocument {
    pub id: i64,
    pub titolo: String,
    pub file: String,
}

#[derive(Serialize)]
pub struct HistoryMessage {
    pub ruolo: String,
    pub testo: String,
    /// Modello, modalità di contesto, token, tempi (riga sotto la risposta).
    pub dettagli: String,
    pub data: String,
    /// 1 = 👍, -1 = 👎, 0 = nessun giudizio.
    pub giudizio: i64,
}

#[derive(Serialize)]
pub struct HistoryChat {
    pub id: i64,
    pub titolo: String,
    pub creata: String,
    pub messaggi: Vec<HistoryMessage>,
}

#[derive(Serialize)]
pub struct History {
    pub formato: String,
    pub versione_app: String,
    pub knowledge_base: String,
    pub esportato: String,
    /// Solo i messaggi successivi a questa data (None = tutti).
    pub dal: Option<String>,
    pub documenti: Vec<HistoryDocument>,
    pub conversazioni: Vec<HistoryChat>,
}

/// Raccoglie le conversazioni con almeno una domanda, dalla più vecchia;
/// con `since` solo i messaggi successivi a quella data.
pub fn collect(store: &Store, kb_name: &str, since: Option<&str>) -> Result<History> {
    let documenti = store
        .list_documents()?
        .into_iter()
        .map(|d| HistoryDocument { id: d.id, titolo: d.title, file: d.filename })
        .collect();
    let mut conversazioni = Vec::new();
    let mut chats = store.list_chats()?;
    chats.reverse();
    for (id, titolo, creata) in chats {
        let messaggi: Vec<HistoryMessage> = store
            .messages(id)?
            .into_iter()
            .filter(|m| since.is_none_or(|t| m.created_at.as_str() > t))
            .map(|m| HistoryMessage {
                ruolo: if m.role == "user" { "domanda".into() } else { "risposta".into() },
                testo: m.content,
                dettagli: m.meta,
                data: m.created_at,
                giudizio: m.feedback,
            })
            .collect();
        if messaggi.iter().any(|m| m.ruolo == "domanda") {
            conversazioni.push(HistoryChat { id, titolo, creata, messaggi });
        }
    }
    Ok(History {
        formato: FORMAT.into(),
        versione_app: env!("CARGO_PKG_VERSION").into(),
        knowledge_base: kb_name.into(),
        esportato: chrono::Local::now().format("%Y-%m-%d %H:%M").to_string(),
        dal: since.map(str::to_string),
        documenti,
        conversazioni,
    })
}

/// Versione leggibile (Markdown).
pub fn to_markdown(h: &History) -> String {
    let mut md = format!(
        "# Conversazioni — {}\n\nEsportate il {}{} · app {} · {} conversazioni, {} domande.\n\n## Documenti\n\n",
        h.knowledge_base,
        h.esportato,
        h.dal.as_deref().map(|d| format!(" (solo dopo il {d})")).unwrap_or_default(),
        h.versione_app,
        h.conversazioni.len(),
        h.conversazioni.iter().flat_map(|c| &c.messaggi).filter(|m| m.ruolo == "domanda").count()
    );
    for d in &h.documenti {
        md.push_str(&format!("- D{} — {} ({})\n", d.id, d.titolo, d.file));
    }
    for c in &h.conversazioni {
        md.push_str(&format!("\n---\n\n## {} ({})\n", c.titolo, c.creata));
        for m in &c.messaggi {
            if m.ruolo == "domanda" {
                md.push_str(&format!("\n### ❓ {}\n\n_{}_\n", m.testo.trim(), m.data));
            } else {
                let giudizio = match m.giudizio {
                    1 => " · 👍",
                    -1 => " · 👎",
                    _ => "",
                };
                md.push_str(&format!("\n{}\n\n_{}{}_\n", m.testo.trim(), m.dettagli, giudizio));
            }
        }
    }
    md
}

/// Scrive lo zip in `dest`; restituisce (conversazioni, domande). Con
/// `only_new` solo i messaggi successivi all'esportazione precedente. Dopo
/// un'esportazione riuscita la data viene salvata nella knowledge base.
pub fn export(store: &Store, kb_name: &str, dest: &Path, only_new: bool) -> Result<(i64, i64)> {
    let since = if only_new { store.get_setting(LAST_EXPORT_KEY)? } else { None };
    let started = crate::store::now();
    let h = collect(store, kb_name, since.as_deref())?;
    let questions = h.conversazioni.iter().flat_map(|c| &c.messaggi).filter(|m| m.ruolo == "domanda").count();
    if questions == 0 {
        // Niente da esportare: nessun file e la data resta quella di prima.
        return Ok((0, 0));
    }
    let partial = dest.with_extension("zip.part");
    let result = (|| -> Result<()> {
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&partial)?);
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        zip.start_file("conversazioni.md", opts)?;
        zip.write_all(to_markdown(&h).as_bytes())?;
        zip.start_file("conversazioni.json", opts)?;
        zip.write_all(serde_json::to_string_pretty(&h)?.as_bytes())?;
        zip.finish()?;
        Ok(())
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_file(&partial);
        return Err(e);
    }
    std::fs::rename(&partial, dest)?;
    store.set_setting(LAST_EXPORT_KEY, &started)?;
    Ok((h.conversazioni.len() as i64, questions as i64))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn exports_questions_answers_and_feedback() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(dir.path()).unwrap();
        s.create_chat("vuota").unwrap();
        let chat = s.create_chat("Resi").unwrap();
        s.add_message(chat, "user", "Entro quando registro un reso?", "").unwrap();
        let a = s.add_message(chat, "assistant", "Entro 7 giorni [D1 p.2].", "OpenRouter · modello · 30s").unwrap();
        s.set_message_feedback(a, -1).unwrap();

        let file = dir.path().join("conv.zip");
        let (chats, questions) = export(&s, "Magazzino", &file, true).unwrap();
        assert_eq!((chats, questions), (1, 1), "la conversazione vuota non si esporta");

        let mut zip = zip::ZipArchive::new(std::fs::File::open(&file).unwrap()).unwrap();
        let mut md = String::new();
        zip.by_name("conversazioni.md").unwrap().read_to_string(&mut md).unwrap();
        assert!(md.contains("### ❓ Entro quando registro un reso?"), "{md}");
        assert!(md.contains("Entro 7 giorni [D1 p.2]."));
        assert!(md.contains("OpenRouter · modello · 30s · 👎"));
        let mut js = String::new();
        zip.by_name("conversazioni.json").unwrap().read_to_string(&mut js).unwrap();
        let v: serde_json::Value = serde_json::from_str(&js).unwrap();
        assert_eq!(v["formato"], FORMAT);
        assert_eq!(v["conversazioni"][0]["messaggi"][1]["giudizio"], -1);
    }

    #[test]
    fn only_new_exports_messages_after_previous_export() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(dir.path()).unwrap();
        let chat = s.create_chat("Resi").unwrap();
        s.add_message(chat, "user", "Domanda vecchia", "").unwrap();
        s.add_message(chat, "assistant", "Risposta vecchia", "m").unwrap();
        let file = dir.path().join("a.zip");
        assert_eq!(export(&s, "K", &file, true).unwrap(), (1, 1));
        // La data salvata è precedente ai messaggi seguenti.
        s.set_setting(LAST_EXPORT_KEY, "2000-01-01 00:00:00").unwrap();
        s.conn
            .execute("UPDATE message SET created_at = '1999-12-31 00:00:00'", [])
            .unwrap();
        let altra = s.create_chat("Giacenze").unwrap();
        s.add_message(altra, "user", "Domanda nuova", "").unwrap();
        let h = collect(&s, "K", Some("2000-01-01 00:00:00")).unwrap();
        assert_eq!(h.conversazioni.len(), 1);
        assert_eq!(h.conversazioni[0].messaggi[0].testo, "Domanda nuova");
        // Solo nuove: niente di vecchio; tutte: entrambe.
        assert_eq!(export(&s, "K", &file, true).unwrap(), (1, 1));
        std::fs::remove_file(&file).unwrap();
        assert_eq!(export(&s, "K", &file, true).unwrap(), (0, 0), "nulla di nuovo");
        assert!(!file.exists(), "nessun file se non c'è nulla di nuovo");
        assert_eq!(export(&s, "K", &file, false).unwrap(), (2, 2));
    }
}
