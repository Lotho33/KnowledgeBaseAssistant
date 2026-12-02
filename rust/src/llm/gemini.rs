//! Client per l'API Gemini (Google AI Studio), via REST.
//!
//! Il prefisso del prompt (istruzioni + documenti) resta identico fra le domande,
//! così il caching implicito di Gemini riduce costi e latenza.

use std::io::{BufRead, BufReader};
use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use base64::Engine;
use serde_json::{json, Value};

use super::{ModelInfo, Turn, Usage};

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
        mut on_delta: impl FnMut(&str) -> Result<()>,
    ) -> Result<Usage> {
        let body = json!({
            "systemInstruction": { "parts": [{ "text": system }] },
            "contents": turns.iter().map(|t| json!({
                "role": t.role,
                "parts": [{ "text": t.text }],
            })).collect::<Vec<_>>(),
            "generationConfig": { "temperature": 0.2 },
        });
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
        let mut usage = Usage::default();
        let mut finish: Option<String> = None;
        let mut produced = false;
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
                    if let Some(t) = p["text"].as_str() {
                        produced = true;
                        on_delta(t)?;
                    }
                }
                if let Some(r) = c["finishReason"].as_str() {
                    finish = Some(r.to_string());
                }
            }
            if let Some(u) = v.get("usageMetadata") {
                usage.prompt_tokens = u["promptTokenCount"].as_i64().unwrap_or(0);
                usage.cached_tokens = u["cachedContentTokenCount"].as_i64().unwrap_or(0);
                usage.output_tokens = u["candidatesTokenCount"].as_i64().unwrap_or(0);
            }
        }
        match finish.as_deref() {
            Some("SAFETY") | Some("PROHIBITED_CONTENT") | Some("BLOCKLIST") => {
                bail!("risposta interrotta dai filtri del provider ({})", finish.unwrap())
            }
            Some("MAX_TOKENS") => on_delta("\n\n_(risposta troncata: limite di lunghezza raggiunto)_")?,
            _ if !produced => bail!("il modello non ha prodotto alcuna risposta"),
            _ => {}
        }
        Ok(usage)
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

/// Converte gli errori HTTP in messaggi comprensibili per l'utente.
fn check(resp: reqwest::blocking::Response) -> Result<Value> {
    let status = resp.status();
    let text = resp.text().unwrap_or_default();
    if status.is_success() {
        return serde_json::from_str(&text).map_err(|e| anyhow!("risposta non valida dal provider: {e}"));
    }
    let detail = serde_json::from_str::<Value>(&text)
        .ok()
        .and_then(|v| v["error"]["message"].as_str().map(str::to_string))
        .unwrap_or(text);
    let msg = match status.as_u16() {
        400 if detail.contains("API key") => "chiave API non valida".to_string(),
        401 | 403 => format!("chiave API rifiutata ({detail})"),
        404 => format!("modello non disponibile ({detail})"),
        429 => "quota del provider esaurita (troppe richieste o token): riprova tra poco \
                oppure riduci i documenti nel contesto"
            .to_string(),
        500..=599 => format!("errore temporaneo del provider ({status}): riprova"),
        _ => format!("errore del provider ({status}): {detail}"),
    };
    Err(anyhow!(msg))
}

/// Sceglie un modello predefinito: la famiglia "flash" stabile più recente.
pub fn pick_default(models: &[ModelInfo]) -> Option<String> {
    let version = |id: &str| -> f64 {
        id.trim_start_matches("models/gemini-")
            .split('-')
            .next()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0.0)
    };
    let excluded = ["lite", "image", "tts", "live", "audio", "embedding", "vision", "exp", "learnlm", "robotics", "computer", "native"];
    models
        .iter()
        .filter(|m| m.id.starts_with("models/gemini-") && m.id.contains("flash"))
        .filter(|m| !excluded.iter().any(|x| m.id.contains(x)))
        .max_by(|a, b| {
            let ka = (!a.id.contains("preview"), version(&a.id), !a.id.contains("latest"));
            let kb = (!b.id.contains("preview"), version(&b.id), !b.id.contains("latest"));
            ka.partial_cmp(&kb).unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|m| m.id.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(id: &str) -> ModelInfo {
        ModelInfo { id: id.into(), display_name: id.into(), input_token_limit: 1_000_000 }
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
        assert_eq!(pick_default(&[m("models/gemini-3.0-flash-preview")]).as_deref(), Some("models/gemini-3.0-flash-preview"));
    }

    #[test]
    fn fences() {
        assert_eq!(strip_code_fence("```markdown\n# A\n```"), "# A\n");
    }
}
