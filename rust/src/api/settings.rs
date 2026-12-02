//! Provider LLM (Gemini), chiave API e impostazioni.

use anyhow::{anyhow, Result};

use crate::llm::gemini::{self, Gemini};
use crate::workspace;

const PROVIDER: &str = "gemini";

pub struct ModelOption {
    pub id: String,
    pub display_name: String,
    pub input_token_limit: i64,
}

pub struct AppSettings {
    pub has_api_key: bool,
    /// None = scelta automatica.
    pub model: Option<String>,
    pub context_budget: i64,
}

pub(crate) fn client() -> Result<Gemini> {
    let key = crate::secrets::get(PROVIDER)?
        .ok_or_else(|| anyhow!("chiave API Gemini non configurata: aprila nelle Impostazioni"))?;
    Gemini::new(&key)
}

pub(crate) fn current_model(g: &Gemini) -> Result<String> {
    if let Some(m) = workspace::load_settings()?.model {
        return Ok(m);
    }
    gemini::pick_default(&g.list_models()?)
        .ok_or_else(|| anyhow!("nessun modello Gemini adatto disponibile per questa chiave"))
}

pub fn get_settings() -> Result<AppSettings> {
    let s = workspace::load_settings()?;
    Ok(AppSettings {
        has_api_key: crate::secrets::get(PROVIDER)?.is_some(),
        model: s.model,
        context_budget: s.context_budget.unwrap_or(workspace::DEFAULT_CONTEXT_BUDGET),
    })
}

/// Verifica la chiave elencando i modelli, poi la salva. Restituisce i modelli.
pub fn set_api_key(key: String) -> Result<Vec<ModelOption>> {
    let models = list_models_with(&Gemini::new(key.trim())?)?;
    crate::secrets::set(PROVIDER, &key)?;
    Ok(models)
}

pub fn delete_api_key() -> Result<()> {
    crate::secrets::delete(PROVIDER)
}

fn list_models_with(g: &Gemini) -> Result<Vec<ModelOption>> {
    let mut models: Vec<ModelOption> = g
        .list_models()?
        .into_iter()
        .filter(|m| m.id.starts_with("models/gemini"))
        .map(|m| ModelOption { id: m.id, display_name: m.display_name, input_token_limit: m.input_token_limit })
        .collect();
    models.sort_by(|a, b| b.id.cmp(&a.id));
    Ok(models)
}

pub fn list_models() -> Result<Vec<ModelOption>> {
    list_models_with(&client()?)
}

/// Modello che verrà usato (quello scelto, o quello automatico).
pub fn effective_model() -> Result<String> {
    current_model(&client()?)
}

pub fn set_model(model: Option<String>) -> Result<()> {
    let mut s = workspace::load_settings()?;
    s.model = model.filter(|m| !m.is_empty());
    workspace::save_settings(&s)
}

pub fn set_context_budget(tokens: i64) -> Result<()> {
    let mut s = workspace::load_settings()?;
    s.context_budget = Some(tokens.clamp(8_000, 2_000_000));
    workspace::save_settings(&s)
}

pub fn get_workspace_instructions(workspace: String) -> Result<String> {
    Ok(workspace::open_store(&workspace)?.get_setting("instructions")?.unwrap_or_default())
}

pub fn set_workspace_instructions(workspace: String, instructions: String) -> Result<()> {
    workspace::open_store(&workspace)?.set_setting("instructions", &instructions)
}

#[flutter_rust_bridge::frb(sync)]
pub fn default_instructions() -> String {
    crate::answer::DEFAULT_INSTRUCTIONS.to_string()
}
