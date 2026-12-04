//! Client per API compatibili con OpenAI (chat completions), usato per
//! OpenRouter: modelli gratuiti di riserva quando Gemini esaurisce le quote.

use std::io::{BufRead, BufReader};
use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};

use super::gemini::ProviderError;
use super::{ModelInfo, StreamOut, Tool, ToolCall, Turn};

pub const OPENROUTER_BASE: &str = "https://openrouter.ai/api/v1";

pub struct OpenAiCompat {
    base: String,
    key: String,
    http: reqwest::blocking::Client,
    /// Sforzo di ragionamento richiesto ai modelli che ragionano
    /// ("low", "medium", "high"); None = quello predefinito del modello.
    pub reasoning_effort: Option<String>,
}

/// Richieste gratuite usate/rimaste oggi (UTC) su OpenRouter.
#[derive(Debug, Clone, Default)]
pub struct FreeQuota {
    pub used: i64,
    pub limit: i64,
    pub remaining: i64,
}

impl OpenAiCompat {
    pub fn openrouter(key: &str) -> Result<Self> {
        Self::new(OPENROUTER_BASE, key)
    }

    pub fn new(base: &str, key: &str) -> Result<Self> {
        let http = reqwest::blocking::Client::builder()
            .connect_timeout(Duration::from_secs(20))
            .timeout(Duration::from_secs(600))
            .user_agent("KnowledgeBaseAssistant")
            .build()?;
        Ok(Self {
            base: base.trim_end_matches('/').to_string(),
            key: key.trim().to_string(),
            http,
            reasoning_effort: None,
        })
    }

    fn post(&self, path: &str) -> reqwest::blocking::RequestBuilder {
        self.http
            .post(format!("{}{path}", self.base))
            .bearer_auth(&self.key)
            // Intestazioni facoltative con cui OpenRouter identifica l'app.
            .header("X-Title", "KnowledgeBaseAssistant")
            .header("HTTP-Referer", "https://github.com/Lotho33/KnowledgeBaseAssistant")
    }

    /// Verifica la chiave e legge le richieste gratuite rimaste oggi.
    pub fn free_quota(&self) -> Result<FreeQuota> {
        let resp = self.http.get(format!("{}/key", self.base)).bearer_auth(&self.key).send()?;
        let v = check(resp)?;
        let q = &v["data"]["free_model_daily_requests"];
        Ok(FreeQuota {
            used: q["used"].as_i64().unwrap_or(0),
            limit: q["limit"].as_i64().unwrap_or(0),
            remaining: q["remaining"].as_i64().unwrap_or(0),
        })
    }

    pub fn list_models(&self) -> Result<Vec<ModelInfo>> {
        let v = check(self.http.get(format!("{}/models", self.base)).send()?)?;
        Ok(v["data"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|m| ModelInfo {
                id: m["id"].as_str().unwrap_or_default().to_string(),
                display_name: m["name"].as_str().unwrap_or_default().to_string(),
                input_token_limit: m["context_length"].as_i64().unwrap_or(0),
                vision: m["architecture"]["input_modalities"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|x| x.as_str() == Some("image"))),
                tools: m["supported_parameters"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|x| x.as_str() == Some("tools"))),
            })
            .collect())
    }

    pub fn stream(
        &self,
        model: &str,
        system: &str,
        turns: &[Turn],
        tools: &[Tool],
        allow_calls: bool,
        mut on_delta: impl FnMut(&str) -> Result<()>,
    ) -> Result<StreamOut> {
        let mut messages = vec![json!({ "role": "system", "content": system })];
        for t in turns {
            if t.role == "tool" {
                for r in &t.results {
                    messages.push(json!({ "role": "tool", "tool_call_id": r.id, "content": r.content }));
                }
                continue;
            }
            let role = if t.role == "model" { "assistant" } else { "user" };
            if !t.calls.is_empty() {
                messages.push(json!({
                    "role": "assistant",
                    "content": if t.text.is_empty() { Value::Null } else { json!(t.text) },
                    "tool_calls": t.calls.iter().map(|c| json!({
                        "id": c.id,
                        "type": "function",
                        "function": { "name": c.name, "arguments": c.args.to_string() },
                    })).collect::<Vec<_>>(),
                }));
            } else if t.images.is_empty() {
                messages.push(json!({ "role": role, "content": t.text }));
            } else {
                let mut content: Vec<Value> = t
                    .images
                    .iter()
                    .map(|i| json!({
                        "type": "image_url",
                        "image_url": { "url": format!("data:{};base64,{}", i.mime, i.base64()) }
                    }))
                    .collect();
                content.push(json!({ "type": "text", "text": t.text }));
                messages.push(json!({ "role": role, "content": content }));
            }
        }
        let mut body = json!({
            "model": model,
            "messages": messages,
            "stream": true,
            "temperature": 0.2,
            "usage": { "include": true },
        });
        if let Some(effort) = &self.reasoning_effort {
            body["reasoning"] = json!({ "effort": effort, "exclude": true });
        }
        if !tools.is_empty() {
            body["tools"] = json!(tools.iter().map(|t| json!({
                "type": "function",
                "function": { "name": t.name, "description": t.description, "parameters": t.parameters },
            })).collect::<Vec<_>>());
            body["tool_choice"] = json!(if allow_calls { "auto" } else { "none" });
        }
        let resp = self.post("/chat/completions").json(&body).send()?;
        if !resp.status().is_success() {
            check(resp)?;
            unreachable!();
        }
        let mut out = StreamOut::default();
        // Chiamate in costruzione: arrivano a pezzi, indicizzate.
        let mut calls: Vec<(String, String, String)> = Vec::new();
        for line in BufReader::new(resp).lines() {
            let line = line?;
            let Some(data) = line.strip_prefix("data:").map(str::trim) else { continue };
            if data == "[DONE]" {
                break;
            }
            let v: Value = match serde_json::from_str(data) {
                Ok(v) => v,
                Err(_) => continue,
            };
            if let Some(err) = v.get("error") {
                let code = err["code"].as_u64().unwrap_or(500) as u16;
                return Err(classify(code, &json!({ "error": err }).to_string()).into());
            }
            let delta = &v["choices"][0]["delta"];
            if let Some(t) = delta["content"].as_str() {
                if !t.is_empty() {
                    out.text.push_str(t);
                    on_delta(t)?;
                }
            }
            for tc in delta["tool_calls"].as_array().into_iter().flatten() {
                let i = tc["index"].as_u64().unwrap_or(calls.len() as u64) as usize;
                while calls.len() <= i {
                    calls.push(Default::default());
                }
                let c = &mut calls[i];
                if let Some(id) = tc["id"].as_str() {
                    c.0 = id.to_string();
                }
                if let Some(n) = tc["function"]["name"].as_str() {
                    c.1.push_str(n);
                }
                if let Some(a) = tc["function"]["arguments"].as_str() {
                    c.2.push_str(a);
                }
            }
            if let Some(u) = v.get("usage").filter(|u| u.is_object()) {
                out.usage.prompt_tokens = u["prompt_tokens"].as_i64().unwrap_or(0);
                out.usage.cached_tokens = u["prompt_tokens_details"]["cached_tokens"].as_i64().unwrap_or(0);
                out.usage.output_tokens = u["completion_tokens"].as_i64().unwrap_or(0);
            }
        }
        for (k, (id, name, args)) in calls.into_iter().enumerate() {
            if name.is_empty() {
                continue;
            }
            out.calls.push(ToolCall {
                id: if id.is_empty() { format!("call_{k}") } else { id },
                name,
                args: serde_json::from_str(&args).unwrap_or(json!({})),
                signature: None,
            });
        }
        if out.text.is_empty() && out.calls.is_empty() {
            bail!("il modello non ha prodotto alcuna risposta");
        }
        Ok(out)
    }
}

pub fn classify(status: u16, body: &str) -> ProviderError {
    let v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let msg = v["error"]["message"].as_str().unwrap_or(body).trim().to_string();
    let raw = v["error"]["metadata"]["raw"].as_str().unwrap_or("").to_string();
    let first = msg.lines().next().unwrap_or("").chars().take(200).collect::<String>();
    match status {
        401 | 403 => ProviderError::BadKey { detail: first },
        402 => ProviderError::Other {
            detail: "credito OpenRouter insufficiente o saldo negativo".into(),
        },
        429 => {
            let all = format!("{msg} {raw}").to_lowercase();
            if all.contains("per-day") || all.contains("per day") || all.contains("free-models-per-day") {
                ProviderError::DailyQuota { detail: first }
            } else {
                ProviderError::RateLimited { retry_secs: 20 }
            }
        }
        404 | 408 | 500..=599 => ProviderError::Unavailable { detail: first },
        _ => ProviderError::Other { detail: format!("{status}: {first}") },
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

/// Modelli gratuiti adatti come riserva, in ordine di preferenza: contesto
/// ampio (i documenti vanno nel prompt), modelli generalisti e grandi prima.
pub fn free_candidates(models: &[ModelInfo], min_context: i64) -> Vec<String> {
    let excluded = ["toolcall", "1.7b", "nano", "omni", "-vl", "vision", "coder", "guard", "embed"];
    let preferred = ["nvidia/nemotron-3-ultra", "nvidia/nemotron-3.5-super", "google/gemma", "deepseek", "qwen", "mistral", "meta-llama"];
    let mut v: Vec<&ModelInfo> = models
        .iter()
        .filter(|m| m.id.ends_with(":free"))
        .filter(|m| m.input_token_limit >= min_context)
        .filter(|m| !excluded.iter().any(|x| m.id.contains(x)))
        .collect();
    let rank = |m: &ModelInfo| -> (usize, bool, i64) {
        let pref = preferred.iter().position(|p| m.id.starts_with(p)).unwrap_or(preferred.len());
        (pref, m.id.contains("preview"), -m.input_token_limit)
    };
    v.sort_by_key(|m| rank(m));
    v.into_iter().take(3).map(|m| m.id.clone()).collect()
}

/// Modelli gratuiti che accettano immagini, per la compilazione dei PDF
/// (le pagine vengono inviate come immagini). In ordine di preferenza.
pub fn free_vision_candidates(models: &[ModelInfo]) -> Vec<String> {
    let excluded = ["toolcall", "1.7b", "guard", "embed", "decider", "rerank"];
    let preferred = ["google/gemma", "nvidia/nemotron-3.5-super-vl", "qwen", "mistral", "meta-llama"];
    let mut v: Vec<&ModelInfo> = models
        .iter()
        .filter(|m| m.id.ends_with(":free") && m.vision && m.input_token_limit >= 32_000)
        .filter(|m| !excluded.iter().any(|x| m.id.contains(x)))
        .collect();
    v.sort_by_key(|m| {
        let pref = preferred.iter().position(|p| m.id.starts_with(p)).unwrap_or(preferred.len());
        (pref, m.id.contains("preview"), -m.input_token_limit)
    });
    v.into_iter().take(3).map(|m| m.id.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(id: &str, ctx: i64) -> ModelInfo {
        ModelInfo { id: id.into(), display_name: id.into(), input_token_limit: ctx, vision: false, tools: true }
    }

    #[test]
    fn picks_large_general_free_models() {
        let ms = [
            m("liquid/lfm-3-1.7b:free", 262_144),
            m("scaledown/toolcall:free", 1_000_000),
            m("nvidia/nemotron-3-ultra-550b-a55b:free", 1_000_000),
            m("google/gemma-4-31b-it:free", 262_144),
            m("google/gemma-4-31b-it", 262_144),
            m("tiny/model:free", 32_000),
        ];
        assert_eq!(
            free_candidates(&ms, 128_000),
            vec!["nvidia/nemotron-3-ultra-550b-a55b:free", "google/gemma-4-31b-it:free"]
        );
    }

    #[test]
    fn classifies_daily_limit() {
        let body = r#"{"error":{"code":429,"message":"Rate limit exceeded: free-models-per-day. Add 10 credits to unlock 1000 free model requests per day"}}"#;
        assert!(matches!(classify(429, body), ProviderError::DailyQuota { .. }));
        assert!(matches!(classify(429, r#"{"error":{"message":"Rate limit exceeded: limit_rpm"}}"#), ProviderError::RateLimited { .. }));
    }
}
