//! Cartella dati dell'app, workspace e impostazioni globali.
//!
//! Struttura su disco:
//! ```text
//! <data_dir>/settings.json
//! <data_dir>/workspaces/<id>/workspace.json   (nome visualizzato)
//! <data_dir>/workspaces/<id>/kb.sqlite
//! <data_dir>/workspaces/<id>/originals/
//! ```

use std::path::{Path, PathBuf};
use std::sync::RwLock;

use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};

use crate::store::Store;

static DATA_DIR: RwLock<Option<PathBuf>> = RwLock::new(None);

pub fn set_data_dir(dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dir.join("workspaces"))
        .with_context(|| format!("impossibile creare la cartella dati {}", dir.display()))?;
    *DATA_DIR.write().unwrap() = Some(dir.to_path_buf());
    Ok(())
}

pub fn data_dir() -> Result<PathBuf> {
    DATA_DIR
        .read()
        .unwrap()
        .clone()
        .ok_or_else(|| anyhow!("app non inizializzata"))
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Settings {
    /// Modello scelto (es. "models/gemini-…"); None = scelta automatica.
    pub model: Option<String>,
    /// Token massimi da mettere nel contesto prima di passare alla ricerca.
    pub context_budget: Option<i64>,
    /// Fornitore per la compilazione della knowledge base: "gemini" (Gemini,
    /// poi OpenRouter), "openrouter" (OpenRouter, poi Gemini) o
    /// "openrouter_only". None = "openrouter".
    pub compile_provider: Option<String>,
    /// Gemini disattivato dall'utente: si usa solo OpenRouter.
    #[serde(default)]
    pub gemini_disabled: bool,
}

pub const DEFAULT_CONTEXT_BUDGET: i64 = 250_000;

pub fn load_settings() -> Result<Settings> {
    let p = data_dir()?.join("settings.json");
    match std::fs::read_to_string(&p) {
        Ok(s) => Ok(serde_json::from_str(&s).unwrap_or_default()),
        Err(_) => Ok(Settings::default()),
    }
}

pub fn save_settings(s: &Settings) -> Result<()> {
    let p = data_dir()?.join("settings.json");
    std::fs::write(p, serde_json::to_string_pretty(s)?)?;
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceMeta {
    pub name: String,
}

fn workspaces_root() -> Result<PathBuf> {
    Ok(data_dir()?.join("workspaces"))
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

pub fn workspace_dir(id: &str) -> Result<PathBuf> {
    if !valid_id(id) {
        bail!("identificativo di workspace non valido: {id}");
    }
    let d = workspaces_root()?.join(id);
    if !d.is_dir() {
        bail!("workspace inesistente: {id}");
    }
    Ok(d)
}

pub fn open_store(id: &str) -> Result<Store> {
    Store::open(&workspace_dir(id)?)
}

pub fn list() -> Result<Vec<(String, WorkspaceMeta)>> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(workspaces_root()?)? {
        let e = e?;
        let id = e.file_name().to_string_lossy().to_string();
        if !e.path().is_dir() || !valid_id(&id) {
            continue;
        }
        let meta = std::fs::read_to_string(e.path().join("workspace.json"))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or(WorkspaceMeta { name: id.clone() });
        out.push((id, meta));
    }
    out.sort_by(|a, b| a.1.name.to_lowercase().cmp(&b.1.name.to_lowercase()));
    Ok(out)
}

fn slug(name: &str) -> String {
    let s: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let s = s.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-");
    if s.is_empty() { "workspace".into() } else { s.chars().take(40).collect() }
}

pub fn create(name: &str) -> Result<String> {
    let (id, dir) = reserve(name)?;
    Store::open(&dir)?;
    Ok(id)
}

/// Crea la cartella (vuota) di un nuovo workspace con il suo nome.
pub fn reserve(name: &str) -> Result<(String, PathBuf)> {
    let name = name.trim();
    if name.is_empty() {
        bail!("il nome del workspace è vuoto");
    }
    let root = workspaces_root()?;
    let base = slug(name);
    let mut id = base.clone();
    let mut n = 2;
    while root.join(&id).exists() {
        id = format!("{base}-{n}");
        n += 1;
    }
    let dir = root.join(&id);
    std::fs::create_dir_all(&dir)?;
    write_meta(&dir, name)?;
    Ok((id, dir))
}

/// Nome visualizzato di un workspace.
pub fn name_of(id: &str) -> Result<String> {
    Ok(list()?.into_iter().find(|(i, _)| i == id).map(|(_, m)| m.name).unwrap_or_else(|| id.to_string()))
}

pub fn rename(id: &str, name: &str) -> Result<()> {
    write_meta(&workspace_dir(id)?, name.trim())
}

fn write_meta(dir: &Path, name: &str) -> Result<()> {
    std::fs::write(
        dir.join("workspace.json"),
        serde_json::to_string_pretty(&WorkspaceMeta { name: name.to_string() })?,
    )?;
    Ok(())
}

pub fn delete(id: &str) -> Result<()> {
    std::fs::remove_dir_all(workspace_dir(id)?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs() {
        assert_eq!(slug("Logistica & Spedizioni"), "logistica-spedizioni");
        assert_eq!(slug("   "), "workspace");
    }
}
