# KnowledgeBaseAssistant (KBA)

Assistente desktop (Windows e Linux) che trasforma documenti aziendali — manuali, regolamenti, procedure, tariffari — in una knowledge base consultabile da un LLM, con risposte citate e verificabili.

- UI: Flutter desktop
- Core: Rust (`flutter_rust_bridge`): ingestione documenti, indice SQLite, motore di risposta
- LLM: provider cloud con chiave dell'utente (Google Gemini predefinito)

Stato: **progettazione**. Vedi [docs/PROGETTO.md](docs/PROGETTO.md).
