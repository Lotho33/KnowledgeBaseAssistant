//! Stato e controllo della compilazione della knowledge base.

use anyhow::Result;

use crate::{compile, workspace};

pub struct CompileStatus {
    /// Sta compilando un documento in questo momento.
    pub active: bool,
    /// Messa in pausa dall'utente.
    pub paused: bool,
    /// In attesa (quote esaurite, errore temporaneo): ora di ripresa "HH:MM".
    pub waiting_until: Option<String>,
    pub workspace: String,
    pub document_id: i64,
    pub title: String,
    pub done: i64,
    pub total: i64,
    pub message: String,
}

pub fn compile_status() -> CompileStatus {
    let s = compile::state();
    let (workspace, document_id, title) = s.current.clone().unwrap_or_default();
    CompileStatus {
        active: s.current.is_some(),
        paused: s.paused,
        waiting_until: s.waiting_until,
        workspace,
        document_id,
        title,
        done: s.done,
        total: s.total,
        message: s.message,
    }
}

pub fn set_compilation_paused(paused: bool) {
    compile::set_paused(paused);
}

/// Riprende subito (salta l'attesa dopo quote esaurite o errori).
pub fn retry_compilation_now() {
    compile::kick();
}

/// Rimette in coda la compilazione di un documento (da capo).
pub fn recompile_document(workspace: String, id: i64) -> Result<()> {
    workspace::open_store(&workspace)?.reset_compilation(id)?;
    compile::kick();
    Ok(())
}

/// Rimette in coda tutti i documenti della knowledge base.
pub fn recompile_all(workspace: String) -> Result<()> {
    let store = workspace::open_store(&workspace)?;
    for d in store.list_documents()? {
        if d.compile_status != "manual" {
            store.reset_compilation(d.id)?;
        }
    }
    compile::kick();
    Ok(())
}
