//! Provider LLM (Gemini principale, OpenRouter di riserva), chiavi API e impostazioni.

use anyhow::{anyhow, Result};

use crate::llm::gemini::{self, Gemini};
use crate::llm::openai::{self, OpenAiCompat};
use crate::llm::{Clients, ModelInfo, OPENROUTER_PREFIX};
use crate::workspace;

const PROVIDER: &str = "gemini";
const OPENROUTER: &str = "openrouter";
/// Contesto minimo dei modelli di riserva: i documenti fissati vanno nel prompt.
const MIN_FALLBACK_CONTEXT: i64 = 128_000;

/// Richieste gratuite OpenRouter della giornata (UTC).
pub struct OpenRouterStatus {
    pub used: i64,
    pub limit: i64,
    pub remaining: i64,
}

pub struct ModelOption {
    pub id: String,
    pub display_name: String,
    pub input_token_limit: i64,
}

pub struct AppSettings {
    pub has_api_key: bool,
    pub has_openrouter_key: bool,
    /// "gemini" | "openrouter" | "openrouter_only"
    pub compile_provider: String,
    /// false = Gemini disattivato, si usa solo OpenRouter.
    pub gemini_enabled: bool,
    /// None = scelta automatica.
    pub model: Option<String>,
    pub context_budget: i64,
}

pub(crate) fn client() -> Result<Gemini> {
    let key = crate::secrets::get(PROVIDER)?
        .ok_or_else(|| anyhow!("chiave API Gemini non configurata: aprila nelle Impostazioni"))?;
    Gemini::new(&key)
}

/// Elenchi modelli, tenuti in memoria per 10 minuti (uno per provider).
fn cached(provider: &str, load: impl FnOnce() -> Result<Vec<ModelInfo>>) -> Result<Vec<ModelInfo>> {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    static CACHE: Mutex<Vec<(String, Instant, Vec<ModelInfo>)>> = Mutex::new(Vec::new());
    {
        let c = CACHE.lock().unwrap();
        if let Some((_, t, m)) = c.iter().find(|(p, _, _)| p == provider) {
            if t.elapsed() < Duration::from_secs(600) {
                return Ok(m.clone());
            }
        }
    }
    let m = load()?;
    let mut c = CACHE.lock().unwrap();
    c.retain(|(p, _, _)| p != provider);
    c.push((provider.to_string(), Instant::now(), m.clone()));
    Ok(m)
}

fn openrouter_client() -> Result<Option<OpenAiCompat>> {
    crate::secrets::get(OPENROUTER)?.map(|k| OpenAiCompat::openrouter(&k)).transpose()
}

/// Tutti i provider configurati. Errore se non ce n'è nessuno.
#[flutter_rust_bridge::frb(ignore)]
pub fn clients() -> Result<Clients> {
    let disabled = workspace::load_settings()?.gemini_disabled;
    let gemini = if disabled {
        None
    } else {
        crate::secrets::get(PROVIDER)?.map(|k| Gemini::new(&k)).transpose()?
    };
    let openrouter = openrouter_client()?;
    if gemini.is_none() && openrouter.is_none() {
        return Err(anyhow!(if disabled {
            "Gemini è disattivato e OpenRouter non è configurato: riattiva Gemini o aggiungi la chiave OpenRouter nelle Impostazioni"
        } else {
            "nessuna chiave API configurata: aprila nelle Impostazioni"
        }));
    }
    Ok(Clients { gemini, openrouter })
}

/// Modelli Gemini da provare in ordine: quello scelto dall'utente (se c'è),
/// poi i candidati automatici.
pub(crate) fn model_candidates(g: &Gemini) -> Result<Vec<String>> {
    let mut out: Vec<String> = workspace::load_settings()?
        .model
        .into_iter()
        .filter(|m| !m.starts_with(OPENROUTER_PREFIX))
        .collect();
    for m in gemini::candidates(&cached(PROVIDER, || g.list_models())?) {
        if !out.contains(&m) {
            out.push(m);
        }
    }
    if out.is_empty() {
        return Err(anyhow!("nessun modello Gemini adatto disponibile per questa chiave"));
    }
    Ok(out)
}

/// Catena completa per la chat: prima i modelli gratuiti di OpenRouter, poi
/// Gemini come riserva. Un modello scelto esplicitamente va per primo (con
/// un modello Gemini scelto, Gemini passa davanti). Con `need_tools` solo i
/// modelli che sanno chiamare gli strumenti (servono per consultare l'archivio).
#[flutter_rust_bridge::frb(ignore)]
pub fn chat_candidates(c: &Clients, need_tools: bool) -> Result<Vec<String>> {
    let chosen = workspace::load_settings()?.model;
    let mut gemini_models = Vec::new();
    if let Some(g) = &c.gemini {
        // Niente modelli «lite» (meno affidabili sui casi con più documenti ed
        // eccezioni), salvo se scelti esplicitamente.
        match model_candidates(g) {
            Ok(m) => gemini_models
                .extend(m.into_iter().filter(|m| !m.contains("lite") || chosen.as_deref() == Some(m.as_str()))),
            Err(e) if c.openrouter.is_none() => return Err(e),
            Err(_) => {}
        }
    }
    let mut openrouter_models = Vec::new();
    if let Some(o) = &c.openrouter {
        let models = cached(OPENROUTER, || o.list_models())?;
        let usable: Vec<_> = models.iter().filter(|m| !need_tools || m.tools).cloned().collect();
        openrouter_models.extend(
            openai::free_candidates(&usable, MIN_FALLBACK_CONTEXT)
                .into_iter()
                .map(|m| format!("{OPENROUTER_PREFIX}{m}")),
        );
    }
    let out = order_candidates(openrouter_models, gemini_models, chosen.as_deref());
    if out.is_empty() {
        return Err(anyhow!("nessun modello disponibile"));
    }
    Ok(out)
}

/// OpenRouter prima, Gemini di riserva; il modello scelto (se disponibile)
/// in testa, e con lui il suo fornitore.
fn order_candidates(openrouter: Vec<String>, gemini: Vec<String>, chosen: Option<&str>) -> Vec<String> {
    let gemini_first = chosen.is_some_and(|m| !m.starts_with(OPENROUTER_PREFIX) && gemini.iter().any(|g| g == m));
    let mut out = if gemini_first { [gemini, openrouter].concat() } else { [openrouter, gemini].concat() };
    if let Some(m) = chosen {
        if m.starts_with(OPENROUTER_PREFIX) && out.iter().any(|o| o == m) {
            out.retain(|o| o != m);
            out.insert(0, m.to_string());
        }
    }
    out
}

/// Modello che si può scegliere per le risposte, con un nome comprensibile.
pub struct ModelChoice {
    pub id: String,
    /// Es. "Nemotron 3 Ultra 550B · gratuito".
    pub label: String,
    /// Es. "OpenRouter" o "Google Gemini".
    pub provider: String,
}

/// Modelli selezionabili per le risposte, nell'ordine in cui la scelta
/// automatica li proverebbe (il primo è quello consigliato).
pub fn answer_model_options() -> Result<Vec<ModelChoice>> {
    let c = clients()?;
    let mut ids = chat_candidates(&c, false)?;
    // Ordine «consigliato», indipendente dalla scelta: OpenRouter, poi Gemini.
    ids.sort_by_key(|m| !m.starts_with(OPENROUTER_PREFIX));
    let mut seen = std::collections::HashSet::new();
    Ok(ids
        .into_iter()
        .filter(|m| seen.insert(m.clone()))
        .map(|id| ModelChoice {
            label: crate::llm::friendly_name(&id),
            provider: if id.starts_with(OPENROUTER_PREFIX) { "OpenRouter".into() } else { "Google Gemini".into() },
            id,
        })
        .collect())
}

/// Le risposte partiranno da OpenRouter? (Gemini spento o senza chiave,
/// oppure modello OpenRouter scelto esplicitamente.) Senza chiamate di rete:
/// serve all'indicatore del contesto.
#[flutter_rust_bridge::frb(ignore)]
pub fn answers_start_on_openrouter() -> bool {
    let Ok(s) = workspace::load_settings() else { return false };
    let openrouter = crate::secrets::get(OPENROUTER).ok().flatten().is_some();
    match &s.model {
        // Modello Gemini scelto esplicitamente: si parte da Gemini.
        Some(m) if !m.starts_with(crate::llm::OPENROUTER_PREFIX) => {
            let gemini = !s.gemini_disabled && crate::secrets::get(PROVIDER).ok().flatten().is_some();
            !gemini && openrouter
        }
        _ => openrouter,
    }
}

pub fn get_settings() -> Result<AppSettings> {
    let s = workspace::load_settings()?;
    Ok(AppSettings {
        has_api_key: crate::secrets::get(PROVIDER)?.is_some(),
        has_openrouter_key: crate::secrets::get(OPENROUTER)?.is_some(),
        compile_provider: s.compile_provider.clone().unwrap_or_else(|| "openrouter".into()),
        gemini_enabled: !s.gemini_disabled,
        model: s.model,
        context_budget: s.context_budget.unwrap_or(workspace::DEFAULT_CONTEXT_BUDGET),
    })
}

/// Verifica la chiave elencando i modelli, poi la salva. Restituisce i modelli.
pub fn set_api_key(key: String) -> Result<Vec<ModelOption>> {
    let models = list_models_with(&Gemini::new(key.trim())?)?;
    crate::secrets::set(PROVIDER, &key)?;
    crate::compile::kick();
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

/// Modelli per la compilazione, secondo il fornitore scelto. `vision`: la
/// richiesta contiene immagini (pagine dei PDF).
pub(crate) fn compile_candidates(c: &Clients, vision: bool) -> Result<Vec<String>> {
    let pref = workspace::load_settings()?.compile_provider.unwrap_or_else(|| "openrouter".into());
    let gemini: Vec<String> = match &c.gemini {
        Some(g) if pref != "openrouter_only" => model_candidates(g).unwrap_or_default(),
        _ => Vec::new(),
    };
    let openrouter: Vec<String> = match &c.openrouter {
        Some(o) => {
            let models = cached(OPENROUTER, || o.list_models())?;
            let ids = if vision {
                openai::free_vision_candidates(&models)
            } else {
                openai::free_candidates(&models, MIN_FALLBACK_CONTEXT)
            };
            ids.into_iter().map(|m| format!("{OPENROUTER_PREFIX}{m}")).collect()
        }
        None => Vec::new(),
    };
    let out: Vec<String> = if pref == "gemini" {
        gemini.into_iter().chain(openrouter).collect()
    } else {
        openrouter.into_iter().chain(gemini).collect()
    };
    if out.is_empty() {
        return Err(anyhow!(if pref == "openrouter_only" {
            "nessun modello OpenRouter adatto: configura la chiave OpenRouter o scegli Gemini"
        } else {
            "nessun modello disponibile per la compilazione"
        }));
    }
    Ok(out)
}

/// Attiva o disattiva Gemini (risposte e compilazione); da disattivato si usa
/// solo OpenRouter.
pub fn set_gemini_enabled(enabled: bool) -> Result<()> {
    let mut s = workspace::load_settings()?;
    s.gemini_disabled = !enabled;
    workspace::save_settings(&s)?;
    crate::compile::kick();
    Ok(())
}

pub fn set_compile_provider(provider: String) -> Result<()> {
    let mut s = workspace::load_settings()?;
    s.compile_provider = Some(provider);
    workspace::save_settings(&s)?;
    crate::compile::kick();
    Ok(())
}

/// Modello che verrà usato per primo (quello scelto, o quello automatico).
pub fn effective_model() -> Result<String> {
    Ok(crate::llm::friendly_name(&chat_candidates(&clients()?, false)?[0]))
}

/// Catena completa dei modelli che verranno provati, in ordine.
pub fn fallback_chain() -> Result<Vec<String>> {
    Ok(chat_candidates(&clients()?, false)?
        .iter()
        .map(|m| {
            let provider = if m.starts_with(OPENROUTER_PREFIX) { "OpenRouter" } else { "Gemini" };
            format!("{} ({provider})", crate::llm::friendly_name(m))
        })
        .collect())
}

/// Verifica la chiave OpenRouter, la salva e restituisce le richieste gratuite di oggi.
pub fn set_openrouter_key(key: String) -> Result<OpenRouterStatus> {
    let q = OpenAiCompat::openrouter(key.trim())?.free_quota()?;
    crate::secrets::set(OPENROUTER, &key)?;
    crate::compile::kick();
    Ok(OpenRouterStatus { used: q.used, limit: q.limit, remaining: q.remaining })
}

pub fn delete_openrouter_key() -> Result<()> {
    crate::secrets::delete(OPENROUTER)
}

/// Richieste gratuite OpenRouter usate/rimaste oggi (None se non configurato).
pub fn openrouter_status() -> Result<Option<OpenRouterStatus>> {
    let Some(c) = openrouter_client()? else { return Ok(None) };
    let q = c.free_quota()?;
    Ok(Some(OpenRouterStatus { used: q.used, limit: q.limit, remaining: q.remaining }))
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

#[cfg(test)]
mod order_tests {
    use super::*;

    fn v(x: &[&str]) -> Vec<String> {
        x.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn openrouter_first_gemini_as_fallback() {
        let or = v(&["openrouter:a:free", "openrouter:b:free"]);
        let g = v(&["models/gemini-flash"]);
        assert_eq!(order_candidates(or.clone(), g.clone(), None), v(&["openrouter:a:free", "openrouter:b:free", "models/gemini-flash"]));
        // Gemini scelto: Gemini davanti, OpenRouter di riserva.
        assert_eq!(
            order_candidates(or.clone(), g.clone(), Some("models/gemini-flash")),
            v(&["models/gemini-flash", "openrouter:a:free", "openrouter:b:free"])
        );
        // Modello OpenRouter scelto: in testa.
        assert_eq!(order_candidates(or.clone(), g.clone(), Some("openrouter:b:free"))[0], "openrouter:b:free");
        // Scelta non più disponibile: ordine normale.
        assert_eq!(order_candidates(or, g, Some("models/sparito"))[0], "openrouter:a:free");
    }
}
