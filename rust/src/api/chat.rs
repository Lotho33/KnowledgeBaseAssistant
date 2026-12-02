//! Conversazioni e risposte in streaming.

use anyhow::Result;

use crate::answer;
use crate::frb_generated::StreamSink;
use crate::llm::Turn;
use crate::workspace;

const NEW_CHAT_TITLE: &str = "Nuova conversazione";
const HISTORY_MESSAGES: usize = 10;

pub struct ChatInfo {
    pub id: i64,
    pub title: String,
    pub created_at: String,
}

pub struct ChatMessage {
    pub id: i64,
    /// "user" oppure "assistant".
    pub role: String,
    pub content: String,
    /// Informazioni sulla risposta (modalità, token), in chiaro.
    pub meta: String,
    pub created_at: String,
}

/// Evento della risposta in streaming.
pub struct AnswerEvent {
    /// "status" | "delta" | "done" | "error"
    pub kind: String,
    /// Testo dello stato, pezzo di risposta, meta finale o messaggio d'errore.
    pub text: String,
    /// Id del messaggio salvato (solo per "done").
    pub message_id: i64,
}

impl AnswerEvent {
    fn new(kind: &str, text: impl Into<String>) -> Self {
        Self { kind: kind.into(), text: text.into(), message_id: 0 }
    }
}

pub struct ContextEstimate {
    pub pinned_tokens: i64,
    pub budget: i64,
    pub full_context: bool,
}

pub fn list_chats(workspace: String) -> Result<Vec<ChatInfo>> {
    Ok(workspace::open_store(&workspace)?
        .list_chats()?
        .into_iter()
        .map(|(id, title, created_at)| ChatInfo { id, title, created_at })
        .collect())
}

pub fn create_chat(workspace: String) -> Result<i64> {
    workspace::open_store(&workspace)?.create_chat(NEW_CHAT_TITLE)
}

pub fn delete_chat(workspace: String, chat_id: i64) -> Result<()> {
    workspace::open_store(&workspace)?.delete_chat(chat_id)
}

pub fn chat_messages(workspace: String, chat_id: i64) -> Result<Vec<ChatMessage>> {
    Ok(workspace::open_store(&workspace)?
        .messages(chat_id)?
        .into_iter()
        .map(|m| ChatMessage { id: m.id, role: m.role, content: m.content, meta: m.meta, created_at: m.created_at })
        .collect())
}

pub fn context_estimate(workspace: String) -> Result<ContextEstimate> {
    let store = workspace::open_store(&workspace)?;
    let pinned_tokens = answer::pinned_tokens(&store)?;
    let budget = workspace::load_settings()?
        .context_budget
        .unwrap_or(workspace::DEFAULT_CONTEXT_BUDGET);
    Ok(ContextEstimate { pinned_tokens, budget, full_context: pinned_tokens <= budget })
}

/// Pone una domanda nella conversazione; gli eventi arrivano su `sink`.
pub fn ask(workspace: String, chat_id: i64, question: String, sink: StreamSink<AnswerEvent>) -> Result<()> {
    if let Err(e) = ask_inner(&workspace, chat_id, &question, &sink) {
        let _ = sink.add(AnswerEvent::new("error", format!("{e:#}")));
    }
    Ok(())
}

fn ask_inner(ws: &str, chat_id: i64, question: &str, sink: &StreamSink<AnswerEvent>) -> Result<()> {
    let store = workspace::open_store(ws)?;
    let history: Vec<Turn> = {
        let msgs = store.messages(chat_id)?;
        let start = msgs.len().saturating_sub(HISTORY_MESSAGES);
        msgs[start..]
            .iter()
            .filter(|m| !m.content.is_empty())
            .map(|m| Turn {
                role: if m.role == "user" { "user".into() } else { "model".into() },
                text: m.content.clone(),
            })
            .collect()
    };
    store.add_message(chat_id, "user", question, "")?;
    if history.is_empty() {
        let title: String = question.chars().take(60).collect();
        store.rename_chat(chat_id, title.trim())?;
    }

    let _ = sink.add(AnswerEvent::new("status", "Preparo il contesto…"));
    let settings = workspace::load_settings()?;
    let budget = settings.context_budget.unwrap_or(workspace::DEFAULT_CONTEXT_BUDGET);
    let instructions = store.get_setting("instructions")?;
    let prepared = answer::prepare(&store, instructions.as_deref(), question, budget)?;

    let gemini = super::settings::client()?;
    let models = super::settings::model_candidates(&gemini)?;
    let _ = sink.add(AnswerEvent::new(
        "status",
        format!(
            "Interrogo {} (contesto {}: ~{} token)…",
            models[0].trim_start_matches("models/"),
            prepared.mode,
            prepared.context_tokens
        ),
    ));

    let mut turns = history;
    turns.push(Turn { role: "user".into(), text: question.to_string() });
    let mut answer_text = String::new();
    let (model, usage) = crate::llm::generate_with_fallback(
        &gemini,
        &models,
        &prepared.system,
        &turns,
        |status| {
            let _ = sink.add(AnswerEvent::new("status", status));
        },
        |delta| {
            answer_text.push_str(delta);
            sink.add(AnswerEvent::new("delta", delta))
                .map_err(|_| anyhow::anyhow!("risposta annullata"))
        },
    )?;

    let meta = format!(
        "{} · contesto {} · {} token in ingresso ({} in cache) · {} in uscita",
        model.trim_start_matches("models/"),
        prepared.mode,
        usage.prompt_tokens,
        usage.cached_tokens,
        usage.output_tokens
    );
    let message_id = store.add_message(chat_id, "assistant", &answer_text, &meta)?;
    let _ = sink.add(AnswerEvent { kind: "done".into(), text: meta, message_id });
    Ok(())
}
