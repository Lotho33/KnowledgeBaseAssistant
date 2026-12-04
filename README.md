# KnowledgeBaseAssistant (KBA)

Assistente desktop (Windows e Linux) che trasforma documenti aziendali — manuali, regolamenti, procedure, tariffari — in una knowledge base consultabile da un LLM, con **risposte citate e verificabili**.

- Carichi PDF, Word, Excel/CSV, testo e Markdown: l'app li converte in un Markdown strutturato (titoli, paragrafi numerati, tabelle, marcatori di pagina).
- I documenti «sempre nel contesto» vengono letti integralmente dal modello a ogni domanda; gli altri (es. tariffari enormi) vengono consultati tramite ricerca.
- Le risposte citano le fonti (`[D3 p.12]`, `[D3 §19.1.2]`): un clic apre il documento alla pagina giusta.
- I PDF pieni di immagini o scansioni si possono riconvertire con l'AI, che legge anche immagini e screenshot.
- Provider: Google Gemini con la chiave dell'utente (piano gratuito disponibile).

Progetto e motivazioni: [docs/PROGETTO.md](docs/PROGETTO.md).

## Architettura

| Parte | Tecnologia |
|---|---|
| Interfaccia | Flutter desktop (`lib/`) |
| Core | Rust (`rust/`), collegato con `flutter_rust_bridge` |
| Estrazione | PDFium (PDF), calamine (fogli di calcolo), parser OOXML (Word) |
| Archivio | SQLite per knowledge base, ricerca full-text FTS5 |
| LLM | API REST di Gemini, streaming |

Dati dell'utente: una cartella per knowledge base con `kb.sqlite` e gli originali.

## Sviluppo

L'ambiente di sviluppo è il devcontainer (`.devcontainer/`): Flutter, Rust, `flutter_rust_bridge_codegen` e PDFium sono già dentro. Apri la cartella in VS Code e scegli **Reopen in Container**.

```bash
flutter run -d linux                      # avvia l'app
cd rust && cargo test                     # test del core
flutter test && flutter analyze           # test e analisi Dart
flutter_rust_bridge_codegen generate      # dopo aver cambiato le API in rust/src/api/
flutter build linux --release             # pacchetto in build/linux/x64/release/bundle
```

Nel container `KBA_DATA_DIR` punta a `.kba-dev/`, così l'app di sviluppo non tocca i dati di un'installazione normale.

### Istanza di test con documenti reali

I documenti reali di un cliente **non vanno mai nel repository**: si tengono in `esempi/` (ignorata da git) e si caricano solo nell'istanza di test:

```bash
cd rust
cargo run --example seed_workspace -- "$KBA_DATA_DIR" "$KBA_SAMPLES_DIR" "Nome knowledge base"
cargo run --example ingest_preview -- "$KBA_SAMPLES_DIR" ../.kba-dev/preview   # Markdown prodotto
cargo test --test real_corpus -- --ignored --nocapture                     # prova end-to-end
```

### Build Windows

La CI di GitHub (`.github/workflows/build.yml`) compila Linux e Windows e pubblica i pacchetti come artifact.

### Installazione

- **Windows**: `KnowledgeBaseAssistant-Setup-<versione>.exe` dalle [release](https://github.com/Lotho33/KnowledgeBaseAssistant/releases/latest).
- **Linux (consigliato)**: `KnowledgeBaseAssistant-<versione>.flatpak`; doppio clic oppure `flatpak install --user KnowledgeBaseAssistant-<versione>.flatpak`. Il Flatpak si costruisce in locale con `scripts/build_flatpak.sh <versione> <file>` (serve `org.freedesktop.Sdk//25.08`).
- **Linux senza Flatpak**: estrai il `.tar.gz` e lancia `bundle/install.sh`.

In tutti e tre i casi l'app si aggiorna da sola quando esce una versione nuova. In locale su Windows: `bash scripts/fetch_pdfium.sh windows` e poi `flutter build windows --release`.
