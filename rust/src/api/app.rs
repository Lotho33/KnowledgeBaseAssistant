//! Avvio dell'app e gestione dei workspace.

use std::path::PathBuf;

use anyhow::Result;

use crate::workspace;

pub struct WorkspaceInfo {
    pub id: String,
    pub name: String,
    pub document_count: i64,
}

#[flutter_rust_bridge::frb(init)]
pub fn init_bridge() {
    flutter_rust_bridge::setup_default_user_utils();
}

/// Inizializza la cartella dati. Crea un workspace predefinito al primo avvio.
pub fn init_app(data_dir: String) -> Result<()> {
    workspace::set_data_dir(&PathBuf::from(data_dir))?;
    if workspace::list()?.is_empty() {
        workspace::create("La mia knowledge base")?;
    }
    crate::compile::start_worker();
    Ok(())
}

pub fn list_workspaces() -> Result<Vec<WorkspaceInfo>> {
    workspace::list()?
        .into_iter()
        .map(|(id, meta)| {
            let document_count = workspace::open_store(&id)?.list_documents()?.len() as i64;
            Ok(WorkspaceInfo { id, name: meta.name, document_count })
        })
        .collect()
}

pub fn create_workspace(name: String) -> Result<String> {
    workspace::create(&name)
}

pub fn rename_workspace(id: String, name: String) -> Result<()> {
    workspace::rename(&id, &name)
}

pub fn delete_workspace(id: String) -> Result<()> {
    workspace::delete(&id)
}
