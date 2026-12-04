//! Conversazioni e risposte in streaming.

use anyhow::Result;

use crate::answer;
use crate::frb_generated::StreamSink;
use crate::llm::Turn;
use crate::{memory, workspace};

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
    /// Risposta presa dalla memoria, senza chiamare il modello.
    pub from_memory: bool,
    /// 1 = 👍, -1 = 👎, 0 = nessun giudizio.
    pub feedback: i64,
}

pub struct MemoryStats {
    /// Risposte salvate valide per la knowledge base attuale.
    pub answers: i64,
    pub approved: i64,
    /// Domande a cui si è risposto dalla memoria (richieste risparmiate).
    pub reuses: i64,
}

const MEMORY_META_PREFIX: &str = "Dalla memoria";

/// Evento della risposta in streaming.
pub struct AnswerEvent {
    /// "status" | "delta" | "done" | "error"
    pub kind: String,
    /// Testo dello stato, pezzo di risposta, meta finale o messaggio d'errore.
    pub text: String,
    /// Id del messaggio salvato (solo per "done").
    pub message_id: i64,
    /// Risposta presa dalla memoria (solo per "done").
    pub from_memory: bool,
}

impl AnswerEvent {
    fn new(kind: &str, text: impl Into<String>) -> Self {
        Self { kind: kind.into(), text: text.into(), message_id: 0, from_memory: false }
    }
}

pub struct ContextEstimate {
    pub pinned_tokens: i64,
    /// Budget effettivo: con OpenRouter al massimo ~35k (modalità ricerca).
    pub budget: i64,
    pub full_context: bool,
    /// Le risposte partono da OpenRouter (budget ridotto automaticamente).
    pub openrouter: bool,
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
        .map(|m| ChatMessage {
            from_memory: m.meta.starts_with(MEMORY_META_PREFIX),
            id: m.id,
            role: m.role,
            content: m.content,
            meta: m.meta,
            created_at: m.created_at,
            feedback: m.feedback,
        })
        .collect())
}

pub fn context_estimate(workspace: String) -> Result<ContextEstimate> {
    let store = workspace::open_store(&workspace)?;
    let pinned_tokens = answer::pinned_tokens(&store)?;
    let configured = workspace::load_settings()?
        .context_budget
        .unwrap_or(workspace::DEFAULT_CONTEXT_BUDGET);
    let openrouter = super::settings::answers_start_on_openrouter();
    let budget = if openrouter {
        answer::budget_for(crate::llm::OPENROUTER_PREFIX, configured)
    } else {
        configured
    };
    Ok(ContextEstimate { pinned_tokens, budget, full_context: pinned_tokens <= budget, openrouter })
}

/// Pone una domanda nella conversazione; gli eventi arrivano su `sink`.
/// Se la domanda apre la conversazione e la memoria ha già una risposta
/// adatta, la usa senza chiamare il modello.
pub fn ask(workspace: String, chat_id: i64, question: String, sink: StreamSink<AnswerEvent>) -> Result<()> {
    if let Err(e) = ask_inner(&workspace, chat_id, &question, false, &sink) {
        let _ = sink.add(AnswerEvent::new("error", format!("{e:#}")));
    }
    Ok(())
}

/// Rigenera una risposta chiedendola di nuovo al modello (ignora la memoria
/// e aggiorna la risposta salvata). Elimina la risposta indicata e i messaggi
/// successivi della conversazione.
pub fn regenerate(workspace: String, chat_id: i64, message_id: i64, sink: StreamSink<AnswerEvent>) -> Result<()> {
    let run = || -> Result<()> {
        let store = workspace::open_store(&workspace)?;
        let msgs = store.messages(chat_id)?;
        let idx = msgs
            .iter()
            .position(|m| m.id == message_id && m.role == "assistant")
            .ok_or_else(|| anyhow::anyhow!("risposta non trovata"))?;
        let user = msgs[..idx]
            .iter()
            .rev()
            .find(|m| m.role == "user")
            .ok_or_else(|| anyhow::anyhow!("domanda non trovata"))?;
        let question = user.content.clone();
        store.delete_messages_from(chat_id, user.id)?;
        drop(store);
        ask_inner(&workspace, chat_id, &question, true, &sink)
    };
    if let Err(e) = run() {
        let _ = sink.add(AnswerEvent::new("error", format!("{e:#}")));
    }
    Ok(())
}

/// Giudizio su una risposta: 1 = 👍 (approvata in memoria), -1 = 👎 (tolta
/// dalla memoria), 0 = nessuno.
pub fn set_feedback(workspace: String, message_id: i64, value: i64) -> Result<()> {
    let store = workspace::open_store(&workspace)?;
    store.set_message_feedback(message_id, value.clamp(-1, 1))?;
    if let Some(cache_id) = store.cached_answer_id_of_message(message_id)? {
        match value {
            1 => store.set_cached_answer_approved(cache_id, true)?,
            -1 => store.delete_cached_answer(cache_id)?,
            _ => store.set_cached_answer_approved(cache_id, false)?,
        }
    }
    Ok(())
}

pub fn answer_memory_stats(workspace: String) -> Result<MemoryStats> {
    let (answers, approved, reuses) = workspace::open_store(&workspace)?.answer_memory_stats()?;
    Ok(MemoryStats { answers, approved, reuses })
}

pub fn clear_answer_memory(workspace: String) -> Result<()> {
    workspace::open_store(&workspace)?.clear_answer_memory()
}

fn ask_inner(ws: &str, chat_id: i64, question: &str, force_fresh: bool, sink: &StreamSink<AnswerEvent>) -> Result<()> {
    let store = workspace::open_store(ws)?;
    let history: Vec<Turn> = {
        let msgs = store.messages(chat_id)?;
        let start = msgs.len().saturating_sub(HISTORY_MESSAGES);
        msgs[start..]
            .iter()
            .filter(|m| !m.content.is_empty())
            .map(|m| if m.role == "user" { Turn::user(m.content.clone()) } else { Turn::model(m.content.clone()) })
            .collect()
    };
    store.add_message(chat_id, "user", question, "")?;
    // Solo le domande che aprono una conversazione sono autonome: quelle
    // successive dipendono dal contesto e non si salvano né si riusano.
    let first_question = history.is_empty();
    if first_question {
        let title: String = question.chars().take(60).collect();
        store.rename_chat(chat_id, title.trim())?;
    }

    if first_question && !force_fresh {
        if let Some(hit) = store.find_cached_answer(question)? {
            store.touch_cached_answer(hit.id)?;
            let similar = if memory::normalize(&hit.question) == memory::normalize(question) {
                String::new()
            } else {
                format!(" (domanda simile: «{}»)", hit.question)
            };
            let meta = format!(
                "{MEMORY_META_PREFIX}{similar} · risposta del {}{} · nessuna richiesta al modello",
                hit.created_at,
                if hit.approved { " · approvata" } else { "" }
            );
            let _ = sink.add(AnswerEvent::new("delta", hit.answer.clone()));
            let message_id =
                store.add_message_with_cache(chat_id, "assistant", &hit.answer, &meta, Some(hit.id))?;
            let _ = sink.add(AnswerEvent { kind: "done".into(), text: meta, message_id, from_memory: true });
            return Ok(());
        }
    }

    let _ = sink.add(AnswerEvent::new("status", "Preparo il contesto…"));
    let settings = workspace::load_settings()?;
    let configured = settings.context_budget.unwrap_or(workspace::DEFAULT_CONTEXT_BUDGET);
    let instructions = store.get_setting("instructions")?;
    let clients = super::settings::clients()?;
    // Gli strumenti dell'archivio servono se ci sono tabelle: si chiede la
    // lista dei modelli adatti prima di preparare il contesto, il cui budget
    // dipende dal primo modello (OpenRouter → ricerca).
    let need_tools = store.list_documents()?.iter().any(|d| !d.pinned);
    let models = super::settings::chat_candidates(&clients, need_tools)?;
    let budget = models.first().map(|m| answer::budget_for(m, configured)).unwrap_or(configured);
    let prepared = answer::prepare(&store, instructions.as_deref(), question, budget)?;
    let _ = sink.add(AnswerEvent::new(
        "status",
        format!(
            "Interrogo {} (contesto {}: ~{} token)…",
            crate::llm::display_name(&models[0]),
            prepared.mode,
            prepared.context_tokens
        ),
    ));

    let mut turns = history;
    turns.push(Turn::user(question));
    let mut answer_text = String::new();
    let mut lookups = 0;
    let (model, usage) = crate::llm::generate_with_tools(
        &clients,
        &models,
        &prepared.system,
        &turns,
        &prepared.tools,
        |call| {
            lookups += 1;
            let what = call.args["testo"].as_str().map(|t| format!("cerco «{t}»")).unwrap_or_else(|| "leggo le tabelle".into());
            let _ = sink.add(AnswerEvent::new("status", format!("Consulto l'archivio: {what}…")));
            crate::archive::run_tool(&store.dir, &call.name, &call.args)
        },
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
        "{} · contesto {}{} · {} token in ingresso ({} in cache) · {} in uscita",
        crate::llm::display_name(&model),
        prepared.mode,
        match lookups {
            0 => String::new(),
            1 => " · 1 consultazione dell'archivio".into(),
            n => format!(" · {n} consultazioni dell'archivio"),
        },
        usage.prompt_tokens,
        usage.cached_tokens,
        usage.output_tokens
    );
    let cache_id = if first_question {
        Some(store.save_cached_answer(question, &answer_text, &meta)?)
    } else {
        None
    };
    let message_id = store.add_message_with_cache(chat_id, "assistant", &answer_text, &meta, cache_id)?;
    let _ = sink.add(AnswerEvent { kind: "done".into(), text: meta, message_id, from_memory: false });
    Ok(())
}
