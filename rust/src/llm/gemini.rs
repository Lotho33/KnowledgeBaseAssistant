//! Client per l'API Gemini (Google AI Studio), via REST.
//!
//! Il prefisso del prompt (istruzioni + documenti) resta identico fra le domande,
//! così il caching implicito di Gemini riduce costi e latenza.

use std::io::{BufRead, BufReader};
use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use base64::Engine;
use serde_json::{json, Value};

use super::{ModelInfo, StreamOut, Tool, ToolCall, Turn};

const BASE: &str = "https://generativelanguage.googleapis.com/v1beta";

pub struct Gemini {
    key: String,
    http: reqwest::blocking::Client,
}

impl Gemini {
    pub fn new(key: &str) -> Result<Self> {
        let http = reqwest::blocking::Client::builder()
            .connect_timeout(Duration::from_secs(20))
            .timeout(Duration::from_secs(600))
            .user_agent("KnowledgeBaseAssistant")
            .build()?;
        Ok(Self { key: key.to_string(), http })
    }

    pub fn list_models(&self) -> Result<Vec<ModelInfo>> {
        let mut out = Vec::new();
        let mut page_token: Option<String> = None;
        loop {
            let mut req = self
                .http
                .get(format!("{BASE}/models"))
                .header("x-goog-api-key", &self.key)
                .query(&[("pageSize", "1000")]);
            if let Some(t) = &page_token {
                req = req.query(&[("pageToken", t.as_str())]);
            }
            let v = check(req.send()?)?;
            for m in v["models"].as_array().into_iter().flatten() {
                let methods: Vec<&str> = m["supportedGenerationMethods"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|x| x.as_str())
                    .collect();
                if !methods.contains(&"generateContent") {
                    continue;
                }
                out.push(ModelInfo {
                    id: m["name"].as_str().unwrap_or_default().to_string(),
                    display_name: m["displayName"].as_str().unwrap_or_default().to_string(),
                    input_token_limit: m["inputTokenLimit"].as_i64().unwrap_or(0),
                    vision: true,
                    tools: true,
                });
            }
            match v["nextPageToken"].as_str() {
                Some(t) if !t.is_empty() => page_token = Some(t.to_string()),
                _ => break,
            }
        }
        Ok(out)
    }

    /// Genera una risposta in streaming; `on_delta` riceve i pezzi di testo.
    pub fn stream(
        &self,
        model: &str,
        system: &str,
        turns: &[Turn],
        tools: &[Tool],
        allow_calls: bool,
        mut on_delta: impl FnMut(&str) -> Result<()>,
    ) -> Result<StreamOut> {
        let mut body = json!({
            "systemInstruction": { "parts": [{ "text": system }] },
            "contents": turns.iter().map(turn_json).collect::<Vec<_>>(),
            "generationConfig": { "temperature": 0.2 },
        });
        if !tools.is_empty() {
            body["tools"] = json!([{ "functionDeclarations": tools.iter().map(|t| json!({
                "name": t.name, "description": t.description, "parameters": t.parameters,
            })).collect::<Vec<_>>() }]);
            body["toolConfig"] = json!({ "functionCallingConfig": {
                "mode": if allow_calls { "AUTO" } else { "NONE" }
            }});
        }
        let resp = self
            .http
            .post(format!("{BASE}/{}:streamGenerateContent", model_path(model)))
            .query(&[("alt", "sse")])
            .header("x-goog-api-key", &self.key)
            .json(&body)
            .send()?;
        if !resp.status().is_success() {
            check(resp)?;
            unreachable!();
        }
        let mut out = StreamOut::default();
        let mut finish: Option<String> = None;
        for line in BufReader::new(resp).lines() {
            let line = line?;
            let Some(data) = line.strip_prefix("data:") else { continue };
            let v: Value = serde_json::from_str(data.trim())?;
            if let Some(reason) = v["promptFeedback"]["blockReason"].as_str() {
                bail!("la richiesta è stata bloccata dal provider ({reason})");
            }
            if let Some(c) = v["candidates"].get(0) {
                for p in c["content"]["parts"].as_array().into_iter().flatten() {
                    if p["thought"].as_bool() == Some(true) {
                        continue;
                    }
                    if let Some(f) = p.get("functionCall") {
                        out.calls.push(ToolCall {
                            id: f["id"].as_str().unwrap_or_default().to_string(),
                            name: f["name"].as_str().unwrap_or_default().to_string(),
                            args: f["args"].clone(),
                            signature: p["thoughtSignature"].as_str().map(str::to_string),
                        });
                    } else if let Some(t) = p["text"].as_str() {
                        out.text.push_str(t);
                        on_delta(t)?;
                    }
                }
                if let Some(r) = c["finishReason"].as_str() {
                    finish = Some(r.to_string());
                }
            }
            if let Some(u) = v.get("usageMetadata") {
                out.usage.prompt_tokens = u["promptTokenCount"].as_i64().unwrap_or(0);
                out.usage.cached_tokens = u["cachedContentTokenCount"].as_i64().unwrap_or(0);
                out.usage.output_tokens = u["candidatesTokenCount"].as_i64().unwrap_or(0);
            }
        }
        match finish.as_deref() {
            Some("SAFETY") | Some("PROHIBITED_CONTENT") | Some("BLOCKLIST") => {
                bail!("risposta interrotta dai filtri del provider ({})", finish.unwrap())
            }
            Some("MAX_TOKENS") => on_delta("\n\n_(risposta troncata: limite di lunghezza raggiunto)_")?,
            _ if out.text.is_empty() && out.calls.is_empty() => bail!("il modello non ha prodotto alcuna risposta"),
            _ => {}
        }
        Ok(out)
    }

    /// Converte un PDF in Markdown facendolo leggere al modello (testo + immagini).
    pub fn pdf_to_markdown(&self, model: &str, pdf: &[u8], prompt: &str) -> Result<String> {
        const INLINE_LIMIT: usize = 19 * 1024 * 1024;
        if pdf.len() > INLINE_LIMIT {
            bail!("PDF troppo grande per la conversione AI (max ~19 MB)");
        }
        let body = json!({
            "contents": [{
                "role": "user",
                "parts": [
                    { "inline_data": {
                        "mime_type": "application/pdf",
                        "data": base64::engine::general_purpose::STANDARD.encode(pdf),
                    }},
                    { "text": prompt },
                ],
            }],
            "generationConfig": { "temperature": 0.0 },
        });
        let v = check(
            self.http
                .post(format!("{BASE}/{}:generateContent", model_path(model)))
                .header("x-goog-api-key", &self.key)
                .json(&body)
                .send()?,
        )?;
        let text: String = v["candidates"][0]["content"]["parts"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|p| p["thought"].as_bool() != Some(true))
            .filter_map(|p| p["text"].as_str())
            .collect();
        if text.trim().is_empty() {
            bail!("il modello non ha restituito testo");
        }
        Ok(strip_code_fence(&text))
    }
}

/// Un turno nel formato di Gemini (testo, immagini, chiamate e risultati).
fn turn_json(t: &Turn) -> Value {
    if t.role == "tool" {
        let parts: Vec<Value> = t
            .results
            .iter()
            .map(|r| {
                let mut f = json!({ "name": r.name, "response": { "risultato": r.content } });
                if !r.id.is_empty() {
                    f["id"] = json!(r.id);
                }
                json!({ "functionResponse": f })
            })
            .collect();
        return json!({ "role": "user", "parts": parts });
    }
    let mut parts: Vec<Value> = t
        .images
        .iter()
        .map(|i| json!({ "inline_data": { "mime_type": i.mime, "data": i.base64() } }))
        .collect();
    if !t.text.is_empty() || t.calls.is_empty() {
        parts.push(json!({ "text": t.text }));
    }
    for c in &t.calls {
        let mut f = json!({ "name": c.name, "args": c.args });
        if !c.id.is_empty() {
            f["id"] = json!(c.id);
        }
        let mut part = json!({ "functionCall": f });
        if let Some(sig) = &c.signature {
            part["thoughtSignature"] = json!(sig);
        }
        parts.push(part);
    }
    json!({ "role": t.role, "parts": parts })
}

fn model_path(model: &str) -> String {
    if model.starts_with("models/") { model.to_string() } else { format!("models/{model}") }
}

fn strip_code_fence(s: &str) -> String {
    let t = s.trim();
    if let Some(rest) = t.strip_prefix("```") {
        let rest = rest.split_once('\n').map(|x| x.1).unwrap_or("");
        return rest.trim_end().trim_end_matches("```").trim_end().to_string() + "\n";
    }
    t.to_string() + "\n"
}

/// Errore del provider, classificato per decidere se aspettare, cambiare
/// modello o arrendersi.
#[derive(Debug)]
pub enum ProviderError {
    /// Limite al minuto (token o richieste): basta aspettare `retry_secs`.
    RateLimited { retry_secs: u64 },
    /// Quota giornaliera del modello esaurita: conviene cambiare modello.
    DailyQuota { detail: String },
    /// Modello sovraccarico, ritirato o non disponibile per questa chiave.
    Unavailable { detail: String },
    /// Chiave mancante, non valida o rifiutata.
    BadKey { detail: String },
    Other { detail: String },
}

impl std::fmt::Display for ProviderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::RateLimited { retry_secs } => write!(
                f,
                "limite di utilizzo al minuto raggiunto: riprova tra circa {retry_secs} secondi"
            ),
            Self::DailyQuota { .. } => write!(
                f,
                "quota giornaliera gratuita esaurita per questo modello: riprova domani, \
                 scegli un altro modello nelle Impostazioni o attiva il piano a pagamento"
            ),
            Self::Unavailable { detail } => write!(f, "modello non disponibile al momento ({detail})"),
            Self::BadKey { detail } => write!(f, "chiave API non valida o rifiutata ({detail})"),
            Self::Other { detail } => write!(f, "errore del provider: {detail}"),
        }
    }
}

impl std::error::Error for ProviderError {}

/// "13s" / "13.5s" → 14.
fn parse_delay(s: &str) -> Option<u64> {
    s.trim().trim_end_matches('s').parse::<f64>().ok().map(|f| f.ceil() as u64)
}

pub fn classify(status: u16, body: &str) -> ProviderError {
    let v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let detail = v["error"]["message"].as_str().unwrap_or(body).trim().to_string();
    let first_line = detail.lines().next().unwrap_or("").to_string();
    match status {
        400 if detail.contains("API key") => ProviderError::BadKey { detail: first_line },
        401 | 403 => ProviderError::BadKey { detail: first_line },
        404 => ProviderError::Unavailable { detail: first_line },
        429 => {
            let daily = detail.contains("per day") || detail.contains("PerDay") || body.contains("PerDay");
            if daily {
                return ProviderError::DailyQuota { detail };
            }
            let retry = v["error"]["details"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|d| d["retryDelay"].as_str())
                .find_map(parse_delay)
                .unwrap_or(30);
            ProviderError::RateLimited { retry_secs: retry.clamp(1, 3600) }
        }
        500..=599 => ProviderError::Unavailable { detail: first_line },
        _ => ProviderError::Other { detail: format!("{status}: {first_line}") },
    }
}

fn check(resp: reqwest::blocking::Response) -> Result<Value> {
    let status = resp.status();
    let text = resp.text().unwrap_or_default();
    if status.is_success() {
        return serde_json::from_str(&text).map_err(|e| anyhow!("risposta non valida dal provider: {e}"));
    }
    Err(classify(status.as_u16(), &text).into())
}

/// Modelli da provare in ordine: i "flash" più recenti e poi i "flash-lite"
/// (quote gratuite separate e più ampie) come riserva.
pub fn candidates(models: &[ModelInfo]) -> Vec<String> {
    let version = |id: &str| -> f64 {
        id.trim_start_matches("models/gemini-")
            .split('-')
            .next()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0.0)
    };
    let excluded = [
        "image", "tts", "live", "audio", "embedding", "vision", "exp", "learnlm", "robotics",
        "computer", "native", "omni", "transcribe", "customtools",
    ];
    let usable: Vec<&ModelInfo> = models
        .iter()
        .filter(|m| m.id.starts_with("models/gemini-") && m.id.contains("flash"))
        .filter(|m| !excluded.iter().any(|x| m.id.contains(x)))
        .filter(|m| m.input_token_limit == 0 || m.input_token_limit >= 128_000)
        .collect();
    let ranked = |lite: bool| -> Vec<String> {
        let mut v: Vec<&&ModelInfo> = usable.iter().filter(|m| m.id.contains("lite") == lite).collect();
        v.sort_by(|a, b| {
            let ka = (!a.id.contains("preview"), !a.id.contains("latest"), version(&a.id));
            let kb = (!b.id.contains("preview"), !b.id.contains("latest"), version(&b.id));
            kb.partial_cmp(&ka).unwrap_or(std::cmp::Ordering::Equal)
        });
        v.into_iter().take(3).map(|m| m.id.clone()).collect()
    };
    let mut out = ranked(false);
    out.extend(ranked(true));
    out
}

/// Modello predefinito: il primo dei candidati.
pub fn pick_default(models: &[ModelInfo]) -> Option<String> {
    candidates(models).into_iter().next()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(id: &str) -> ModelInfo {
        ModelInfo { id: id.into(), display_name: id.into(), input_token_limit: 1_000_000 , vision: true, tools: true }
    }

    #[test]
    fn default_model_prefers_stable_recent_flash() {
        let ms = [
            m("models/gemini-2.0-flash"),
            m("models/gemini-2.5-flash"),
            m("models/gemini-2.5-flash-lite"),
            m("models/gemini-3.0-flash-preview"),
            m("models/gemini-2.5-pro"),
        ];
        assert_eq!(pick_default(&ms).as_deref(), Some("models/gemini-2.5-flash"));
        let c = candidates(&ms);
        assert_eq!(c.last().map(String::as_str), Some("models/gemini-2.5-flash-lite"), "{c:?}");
        assert_eq!(pick_default(&[m("models/gemini-3.0-flash-preview")]).as_deref(), Some("models/gemini-3.0-flash-preview"));
    }

    #[test]
    fn classify_errors() {
        let per_minute = r#"{"error":{"code":429,"message":"You exceeded your current quota","status":"RESOURCE_EXHAUSTED","details":[{"@type":"type.googleapis.com/google.rpc.RetryInfo","retryDelay":"12.4s"}]}}"#;
        assert!(matches!(classify(429, per_minute), ProviderError::RateLimited { retry_secs: 13 }));
        let daily = r#"{"error":{"code":429,"message":"Quota exceeded ... Generate content requests per day limit exceeded on Free Tier.","status":"RESOURCE_EXHAUSTED"}}"#;
        assert!(matches!(classify(429, daily), ProviderError::DailyQuota { .. }));
        assert!(matches!(classify(503, "{}"), ProviderError::Unavailable { .. }));
        assert!(matches!(classify(400, r#"{"error":{"message":"API key not valid"}}"#), ProviderError::BadKey { .. }));
    }

    #[test]
    fn fences() {
        assert_eq!(strip_code_fence("```markdown\n# A\n```"), "# A\n");
    }
}
