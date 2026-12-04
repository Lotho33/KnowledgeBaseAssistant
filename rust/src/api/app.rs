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

pub struct PackageInfo {
    pub name: String,
    pub exported: String,
    pub documents: i64,
    /// Il pacchetto contiene le impostazioni dell'app di chi l'ha esportato.
    pub has_settings: bool,
}

impl From<crate::package::Manifest> for PackageInfo {
    fn from(m: crate::package::Manifest) -> Self {
        Self { name: m.nome, exported: m.esportato, documents: m.documenti, has_settings: false }
    }
}

/// Nome suggerito per il file esportato (es. «Logistica 2026-12-03.kba»).
#[flutter_rust_bridge::frb(sync)]
pub fn export_file_name(id: String) -> String {
    let name = workspace::name_of(&id).unwrap_or(id);
    let safe: String = name.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' { c } else { '_' }).collect();
    format!("{} {}.{}", safe.trim(), chrono::Local::now().format("%Y-%m-%d"), crate::package::EXTENSION)
}

/// Esporta una knowledge base (originali, versione compilata, schede,
/// istruzioni; senza chat) in un file `.kba`.
pub fn export_workspace(id: String, path: String) -> Result<PackageInfo> {
    let dir = workspace::workspace_dir(&id)?;
    let name = workspace::name_of(&id)?;
    let mut dest = PathBuf::from(path);
    if dest.extension().is_none() {
        dest.set_extension(crate::package::EXTENSION);
    }
    Ok(crate::package::export(&dir, &name, &dest)?.into())
}

/// Nome suggerito per lo storico delle conversazioni esportato.
#[flutter_rust_bridge::frb(sync)]
pub fn chats_export_file_name(id: String) -> String {
    let name = workspace::name_of(&id).unwrap_or(id);
    let safe: String = name.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' { c } else { '_' }).collect();
    format!("Conversazioni {} {}.zip", safe.trim(), chrono::Local::now().format("%Y-%m-%d"))
}

pub struct ChatsExport {
    pub chats: i64,
    pub questions: i64,
}

/// Data dell'ultima esportazione delle conversazioni (None = mai).
pub fn last_chats_export(id: String) -> Result<Option<String>> {
    workspace::open_store(&id)?.get_setting(crate::history::LAST_EXPORT_KEY)
}

/// Esporta tutte le conversazioni (domande, risposte, modello usato,
/// giudizi) in uno zip con una versione leggibile e una strutturata.
pub fn export_chats(id: String, path: String, only_new: bool) -> Result<ChatsExport> {
    let store = workspace::open_store(&id)?;
    let name = workspace::name_of(&id)?;
    let mut dest = PathBuf::from(path);
    if dest.extension().is_none() {
        dest.set_extension("zip");
    }
    let (chats, questions) = crate::history::export(&store, &name, &dest, only_new)?;
    Ok(ChatsExport { chats, questions })
}

/// Legge le informazioni di un file `.kba` senza importarlo.
pub fn inspect_package(path: String) -> Result<PackageInfo> {
    let file = std::path::Path::new(&path);
    let mut info: PackageInfo = crate::package::read_manifest(file)?.into();
    info.has_settings = crate::package::read_settings(file).ok().flatten().is_some();
    Ok(info)
}

/// Importa un file `.kba` come nuova knowledge base; restituisce il suo id.
/// Con `apply_settings` applica anche le impostazioni dell'app contenute nel
/// pacchetto (fornitore, modello, limite di contesto; mai le chiavi).
pub fn import_workspace(path: String, name: String, apply_settings: bool) -> Result<String> {
    let file = PathBuf::from(path);
    let manifest = crate::package::read_manifest(&file)?;
    if apply_settings {
        if let Some(s) = crate::package::read_settings(&file)? {
            workspace::save_settings(&s)?;
        }
    }
    let name = if name.trim().is_empty() { manifest.nome } else { name };
    let (id, dir) = workspace::reserve(&name)?;
    match crate::package::import(&file, &dir) {
        Ok(_) => {
            crate::compile::kick();
            Ok(id)
        }
        Err(e) => {
            let _ = std::fs::remove_dir_all(&dir);
            Err(e)
        }
    }
}
