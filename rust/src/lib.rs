//! Core di KnowledgeBaseAssistant.
//!
//! - `api`: funzioni esposte a Flutter tramite flutter_rust_bridge
//! - `ingest`: conversione dei documenti in Markdown canonico
//! - `store`: archivio SQLite di un workspace
//! - `llm`: client dei provider (Gemini)
//! - `answer`: costruzione del contesto e delle istruzioni per le risposte

pub mod answer;
pub mod archive;
pub mod compile;
pub mod history;
pub mod api;
mod frb_generated;
pub mod ingest;
pub mod links;
pub mod llm;
pub mod memory;
pub mod package;
pub mod secrets;
pub mod store;
pub mod update;
pub mod workspace;
