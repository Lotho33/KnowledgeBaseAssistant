pub mod gemini;
pub mod openai;

#[derive(Debug, Clone)]
pub struct Turn {
    /// "user", "model" oppure "tool" (risultati degli strumenti).
    pub role: String,
    pub text: String,
    /// Immagini allegate (solo per i messaggi dell'utente).
    pub images: Vec<InlineImage>,
    /// Strumenti chiamati dal modello in questo turno.
    pub calls: Vec<ToolCall>,
    /// Risultati degli strumenti (turno "tool").
    pub results: Vec<ToolResult>,
}

impl Turn {
    pub fn user(text: impl Into<String>) -> Self {
        Self { role: "user".into(), text: text.into(), images: Vec::new(), calls: Vec::new(), results: Vec::new() }
    }

    pub fn model(text: impl Into<String>) -> Self {
        Self { role: "model".into(), ..Self::user(text) }
    }
}

/// Strumento che il modello può chiamare (parametri in JSON Schema).
#[derive(Debug, Clone)]
pub struct Tool {
    pub name: String,
    pub description: String,
    pub parameters: serde_json::Value,
}

#[derive(Debug, Clone)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub args: serde_json::Value,
    /// Firma del ragionamento (Gemini 3): va rimandata insieme alla chiamata.
    pub signature: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ToolResult {
    pub id: String,
    pub name: String,
    pub content: String,
}

/// Esito di una chiamata in streaming.
#[derive(Debug, Default)]
pub struct StreamOut {
    pub usage: Usage,
    /// Testo prodotto (già passato a `on_delta`).
    pub text: String,
    pub calls: Vec<ToolCall>,
}

/// Immagine da inviare al modello (es. una pagina di PDF renderizzata).
#[derive(Debug, Clone)]
pub struct InlineImage {
    pub mime: String,
    pub data: Vec<u8>,
}

impl InlineImage {
    pub fn base64(&self) -> String {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.encode(&self.data)
    }
}

#[derive(Debug, Clone, Default)]
pub struct Usage {
    pub prompt_tokens: i64,
    pub cached_tokens: i64,
    pub output_tokens: i64,
}

#[derive(Debug, Clone)]
pub struct ModelInfo {
    pub id: String,
    pub display_name: String,
    pub input_token_limit: i64,
    /// Accetta immagini in ingresso.
    pub vision: bool,
    /// Supporta la chiamata di strumenti.
    pub tools: bool,
}

use anyhow::Result;

use gemini::{Gemini, ProviderError};
use openai::OpenAiCompat;

/// Prefisso degli id dei modelli serviti da OpenRouter.
pub const OPENROUTER_PREFIX: &str = "openrouter:";

/// Client configurati (ognuno è facoltativo).
#[derive(Default)]
pub struct Clients {
    pub gemini: Option<Gemini>,
    pub openrouter: Option<OpenAiCompat>,
}

/// Nome leggibile di un modello: "gemini-3.5-flash-lite", "OpenRouter · google/gemma…".
pub fn display_name(model: &str) -> String {
    match model.strip_prefix(OPENROUTER_PREFIX) {
        Some(m) => format!("OpenRouter · {m}"),
        None => model.trim_start_matches("models/").to_string(),
    }
}

/// Nome comprensibile per chi non è del mestiere:
/// "openrouter:nvidia/nemotron-3-ultra-550b-a55b:free" → "Nemotron 3 Ultra 550B · gratuito",
/// "models/gemini-3.8-flash" → "Gemini 3.8 Flash".
pub fn friendly_name(model: &str) -> String {
    let (base, free) = match model.strip_prefix(OPENROUTER_PREFIX) {
        Some(m) => (m.rsplit('/').next().unwrap_or(m), m.ends_with(":free")),
        None => (model.trim_start_matches("models/"), false),
    };
    let base = base.trim_end_matches(":free");
    let words: Vec<String> = base
        .split(['-', '_'])
        .filter(|w| !w.is_empty())
        // Parametri attivi («a55b») e varianti tecniche non dicono nulla all'utente.
        .filter(|w| {
            let l = w.to_lowercase();
            !(l.starts_with('a') && l.len() > 2 && l.ends_with('b') && l[1..l.len() - 1].chars().all(|c| c.is_ascii_digit()))
                && !matches!(l.as_str(), "it" | "instruct" | "preview" | "latest" | "exp")
        })
        .map(|w| {
            let l = w.to_lowercase();
            if l.ends_with('b') && l[..l.len() - 1].chars().all(|c| c.is_ascii_digit() || c == '.') && l.len() > 1 {
                l.to_uppercase()
            } else {
                let mut c = w.chars();
                c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
            }
        })
        .collect();
    let name = words.join(" ");
    if free {
        format!("{name} · gratuito")
    } else {
        name
    }
}

impl Clients {
    fn stream(
        &self,
        model: &str,
        system: &str,
        turns: &[Turn],
        tools: &[Tool],
        allow_calls: bool,
        on_delta: impl FnMut(&str) -> Result<()>,
    ) -> Result<StreamOut> {
        if let Some(m) = model.strip_prefix(OPENROUTER_PREFIX) {
            let c = self.openrouter.as_ref().ok_or_else(|| anyhow::anyhow!("OpenRouter non configurato"))?;
            c.stream(m, system, turns, tools, allow_calls, on_delta)
        } else {
            let c = self.gemini.as_ref().ok_or_else(|| anyhow::anyhow!("Gemini non configurato"))?;
            c.stream(model, system, turns, tools, allow_calls, on_delta)
        }
    }
}

/// Modelli da saltare fino a un certo istante (quota giornaliera esaurita,
/// modello sovraccarico o ritirato), per non sprecare tentativi a ogni domanda.
static SKIP: std::sync::Mutex<Vec<(String, std::time::Instant)>> = std::sync::Mutex::new(Vec::new());

fn skip_for(model: &str, secs: u64) {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(secs);
    let mut s = SKIP.lock().unwrap();
    s.retain(|(m, _)| m != model);
    s.push((model.to_string(), until));
}

/// Candidati non temporaneamente esclusi (se lo sono tutti, li riprova tutti).
fn usable(models: &[String]) -> Vec<String> {
    let now = std::time::Instant::now();
    let mut s = SKIP.lock().unwrap();
    s.retain(|(_, until)| *until > now);
    let ok: Vec<String> = models.iter().filter(|m| !s.iter().any(|(x, _)| x == *m)).cloned().collect();
    if ok.is_empty() { models.to_vec() } else { ok }
}

/// Genera una risposta provando i modelli in ordine: sul limite al minuto
/// aspetta e riprova; su quota giornaliera o modello non disponibile passa al
/// candidato successivo. `on_status` riceve messaggi per l'utente.
/// Restituisce il modello che ha risposto e i consumi.
pub fn generate_with_fallback(
    g: &Clients,
    models: &[String],
    system: &str,
    turns: &[Turn],
    on_status: impl FnMut(&str),
    on_delta: impl FnMut(&str) -> Result<()>,
) -> Result<(String, Usage)> {
    generate_with_tools(g, models, system, turns, &[], |_| String::new(), on_status, on_delta)
}

fn is_network(e: &anyhow::Error) -> bool {
    e.chain().any(|c| {
        c.downcast_ref::<reqwest::Error>().is_some_and(|r| r.is_connect() || r.is_timeout() || r.is_request() || r.is_body())
            || c.downcast_ref::<std::io::Error>().is_some()
    })
}

/// Giri massimi di consultazione degli strumenti prima di chiedere la risposta.
const MAX_TOOL_ROUNDS: usize = 6;

/// Come `generate_with_fallback`, ma il modello può chiamare gli strumenti
/// `tools`: `run_tool` li esegue e il risultato torna al modello, finché non
/// risponde (al più `MAX_TOOL_ROUNDS` giri).
#[allow(clippy::too_many_arguments)]
pub fn generate_with_tools(
    g: &Clients,
    models: &[String],
    system: &str,
    turns: &[Turn],
    tools: &[Tool],
    mut run_tool: impl FnMut(&ToolCall) -> String,
    mut on_status: impl FnMut(&str),
    mut on_delta: impl FnMut(&str) -> Result<()>,
) -> Result<(String, Usage)> {
    const MAX_WAIT_SECS: u64 = 90;
    let mut last_err: Option<anyhow::Error> = None;
    let models = usable(models);
    for (i, model) in models.iter().enumerate() {
        let name = display_name(model);
        if i > 0 {
            on_status(&format!("Provo con il modello {name}…"));
        }
        let mut attempts = 0;
        let mut convo: Vec<Turn> = turns.to_vec();
        let mut total = Usage::default();
        // Testo già mostrato all'utente: da lì in poi non si può più passare
        // a un altro modello (ripartirebbe da capo), ma si può riprovare.
        let mut shown = false;
        let mut round = 0;
        loop {
            let allow_calls = !tools.is_empty() && round < MAX_TOOL_ROUNDS;
            let mut produced = false;
            let res = g.stream(model, system, &convo, tools, allow_calls, |d| {
                produced = true;
                on_delta(d)
            });
            shown |= produced;
            match res {
                Ok(out) => {
                    total.prompt_tokens += out.usage.prompt_tokens;
                    total.cached_tokens += out.usage.cached_tokens;
                    total.output_tokens += out.usage.output_tokens;
                    if out.calls.is_empty() {
                        if out.text.trim().is_empty() {
                            // Risposta vuota (succede ad alcuni modelli dopo molte
                            // consultazioni): si prova il modello successivo.
                            last_err = Some(anyhow::anyhow!("il modello non ha prodotto alcuna risposta"));
                            break;
                        }
                        return Ok((model.clone(), total));
                    }
                    round += 1;
                    let results = out
                        .calls
                        .iter()
                        .map(|c| ToolResult { id: c.id.clone(), name: c.name.clone(), content: run_tool(c) })
                        .collect();
                    convo.push(Turn { calls: out.calls, ..Turn::model(out.text) });
                    convo.push(Turn { role: "tool".into(), results, ..Turn::user("") });
                    attempts = 0;
                }
                // Interrotta a metà testo: niente nuovo tentativo.
                Err(e) if produced => return Err(e),
                Err(e) => match e.downcast_ref::<ProviderError>() {
                    Some(ProviderError::RateLimited { retry_secs }) if attempts < 3 && *retry_secs <= MAX_WAIT_SECS => {
                        attempts += 1;
                        let wait = retry_secs + 2;
                        for left in (1..=wait).rev() {
                            if left % 5 == 0 || left == wait || left <= 3 {
                                on_status(&format!(
                                    "Limite di utilizzo al minuto raggiunto: riprovo tra {left} s…"
                                ));
                            }
                            std::thread::sleep(std::time::Duration::from_secs(1));
                        }
                    }
                    Some(ProviderError::DailyQuota { .. }) => {
                        skip_for(model, 6 * 3600);
                        last_err = Some(e);
                        break;
                    }
                    Some(ProviderError::Unavailable { .. }) => {
                        skip_for(model, 10 * 60);
                        last_err = Some(e);
                        break;
                    }
                    Some(ProviderError::RateLimited { .. }) => {
                        last_err = Some(e);
                        break;
                    }
                    // Errore di rete (connessione interrotta, timeout): riprova
                    // una volta, poi passa al modello successivo.
                    None if is_network(&e) && attempts < 1 => {
                        attempts += 1;
                        on_status("Connessione interrotta: riprovo…");
                        std::thread::sleep(std::time::Duration::from_secs(3));
                    }
                    None if is_network(&e) => {
                        last_err = Some(e);
                        break;
                    }
                    _ => return Err(e),
                },
            }
        }
        if shown {
            return Err(last_err.unwrap_or_else(|| anyhow::anyhow!("risposta interrotta")));
        }
    }
    Err(last_err.unwrap_or_else(|| anyhow::anyhow!("nessun modello disponibile")))
}

#[cfg(test)]
mod name_tests {
    use super::*;

    #[test]
    fn friendly_names() {
        assert_eq!(friendly_name("openrouter:nvidia/nemotron-3-ultra-550b-a55b:free"), "Nemotron 3 Ultra 550B · gratuito");
        assert_eq!(friendly_name("openrouter:google/gemma-4-31b-it:free"), "Gemma 4 31B · gratuito");
        assert_eq!(friendly_name("openrouter:deepseek/deepseek-v4"), "Deepseek V4");
        assert_eq!(friendly_name("models/gemini-3.8-flash"), "Gemini 3.8 Flash");
        assert_eq!(friendly_name("models/gemini-3.5-flash-lite-preview"), "Gemini 3.5 Flash Lite");
    }
}
