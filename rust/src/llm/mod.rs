pub mod gemini;
pub mod openai;

#[derive(Debug, Clone)]
pub struct Turn {
    /// "user" oppure "model".
    pub role: String,
    pub text: String,
    /// Immagini allegate (solo per i messaggi dell'utente).
    pub images: Vec<InlineImage>,
}

impl Turn {
    pub fn user(text: impl Into<String>) -> Self {
        Self { role: "user".into(), text: text.into(), images: Vec::new() }
    }

    pub fn model(text: impl Into<String>) -> Self {
        Self { role: "model".into(), text: text.into(), images: Vec::new() }
    }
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

impl Clients {
    fn stream(
        &self,
        model: &str,
        system: &str,
        turns: &[Turn],
        on_delta: impl FnMut(&str) -> Result<()>,
    ) -> Result<Usage> {
        if let Some(m) = model.strip_prefix(OPENROUTER_PREFIX) {
            let c = self.openrouter.as_ref().ok_or_else(|| anyhow::anyhow!("OpenRouter non configurato"))?;
            c.stream(m, system, turns, on_delta)
        } else {
            let c = self.gemini.as_ref().ok_or_else(|| anyhow::anyhow!("Gemini non configurato"))?;
            c.stream(model, system, turns, on_delta)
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
        loop {
            let mut produced = false;
            let res = g.stream(model, system, turns, |d| {
                produced = true;
                on_delta(d)
            });
            match res {
                Ok(u) => return Ok((model.clone(), u)),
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
                    _ => return Err(e),
                },
            }
        }
    }
    Err(last_err.unwrap_or_else(|| anyhow::anyhow!("nessun modello disponibile")))
}
