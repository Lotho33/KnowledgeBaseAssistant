# KnowledgeBaseAssistant — Documento di progetto

> Stato: **bozza v0.2** — 2026-12-02
> v0.2: solo provider cloud (Gemini predefinito, chiave dell'utente); domande prevalentemente procedurali ("cosa riguarda cosa", "come si fa").
> Scopo del documento: fissare visione, requisiti, architettura e roadmap prima di scrivere codice.

---

## 1. Visione

Un'applicazione **desktop standalone (Windows + Linux)** in cui un utente non tecnico:

1. crea uno o più **spazi di conoscenza** (es. "Logistica", "Amministrazione");
2. trascina dentro documenti di vario tipo (PDF, Word, Excel, immagini, email, …);
3. l'app li **converte in una rappresentazione ottimizzata per LLM** (testo strutturato + tabelle interrogabili + descrizioni delle immagini);
4. l'utente fa domande in linguaggio naturale e riceve **risposte con citazioni verificabili** (documento, pagina, sezione), cliccabili per aprire la fonte.

Riferimento di mercato: AnythingLLM, Open WebUI, GPT4All LocalDocs, Msty. L'obiettivo non è replicarli ma essere **migliori su un punto preciso: documenti operativi aziendali** (regolamenti, procedure, tariffari), dove le risposte devono essere *esatte* e *verificabili*, non "plausibili".

### 1.1 Caso d'uso pilota: logistica

Il primo utente è un operatore logistico (trasporto pallet in un network di concessionari). Il modello deve fare da assistente "sempre informato" su manuali operativi, regolamento di servizio, procedure del gestionale, condizioni assicurative e tariffari.

Le domande sono **soprattutto procedurali e di orientamento**: *a cosa si riferisce cosa* (quale regola/documento copre un caso) e *come si esegue un'operazione* (passi, documenti necessari, scadenze). Le domande puntuali sulle tariffe sono secondarie. Tipologie attese:

- *"Come gestisco una consegna in cui il destinatario non rende i pallet?"* → più paragrafi del regolamento + esempi di documenti, risposta a passi.
- *"Cosa devo controllare su una spedizione di merce pericolosa?"* → procedura del gestionale + regolamento.
- *"Entro quanti giorni va rimesso un contrassegno?"* → manuale, risposta testuale breve.
- *"Che dati servono per spedire fuori UE?"* → linee guida, elenco puntato.
- *"Quanto costa un pallet di tipo X dall'hub Y alla provincia Z?"* → **lookup su tabella Excel**, non ricerca testuale.
- *"Questo documento di trasporto è compilato correttamente?"* → confronto con esempi **visivi** (immagini nel PDF).

> I documenti reali del committente sono riservati: **non** sono nel repository. Si usano solo in locale, nell'istanza di test (vedi §12.1).

---

## 2. Caratteristiche del corpus pilota

Corpus analizzato: 8 PDF (1–57 pagine) e 1 Excel. In sintesi:

| Tipo di documento | Caratteristiche rilevanti per l'ingestione |
|---|---|
| Regolamento di servizio (57 pag., ~200k caratteri) | **Numerazione gerarchica** dei paragrafi (es. 19.1.1) e indice: chunking per sezione, citazioni per §. Header/footer ripetuti da rimuovere. |
| Condizioni assicurative (10 pag.) | Testo legale, estrazione buona. |
| Guida impaginata (InDesign, 16 pag., 140 immagini) | Infografiche e layout a colonne: parsing layout-aware + descrizione immagini. |
| Manuale stampato con "Print to PDF" | Estrazione difettosa (parole fuse, elenchi separati dal testo): normalizzazione o ripasso via vision. |
| Procedure del gestionale (da Word) | Il senso sta negli **screenshot**. |
| Raccolta di esempi di documenti | **Quasi solo immagini**: senza modello vision è inutilizzabile. |
| Linee guida brevi (da Word) | Elenchi puntati, semplici. |
| Tariffario Excel | **21 fogli**: matrici per hub (256×17, celle unite, intestazioni su 3 righe: tipo pallet × fascia quantità), tabelle di supporto (fasce, tempi di resa, condizioni). Nessuna formula. |

### Conclusioni dall'analisi

1. **Il corpus testuale è piccolo**: ~290k caratteri ≈ **70–90k token**. Sta interamente nel contesto di un LLM cloud moderno (i modelli Gemini hanno contesti molto più ampi). → Per corpora piccoli conviene **mettere tutto nel contesto** (con context caching) invece di fare RAG, che perde informazioni. È anche la scelta giusta per domande procedurali, che spesso richiedono di collegare più sezioni e più documenti. Il RAG serve solo quando il corpus supera il budget di contesto.
2. **Le tabelle non vanno "embeddate"**: una matrice tariffaria spezzata in chunk e cercata per similarità dà risposte sbagliate. Vanno caricate in un **database interrogabile** e l'LLM le consulta via *tool* (query strutturate).
3. **Le immagini contano**: in 3 documenti su 8 l'informazione chiave è visiva. Serve una fase di **descrizione immagini con modello vision** in ingestione, e la possibilità di mostrare l'immagine originale nella risposta.
4. **I documenti hanno versioni e scadenze** (tariffari annuali, regolamenti con data di aggiornamento): il sistema deve gestire **validità temporale e sostituzione** dei documenti.

---

## 3. Fattibilità

**Fattibile, con rischio tecnico medio-basso.** Tutti i componenti esistono come librerie mature; il valore sta nell'integrazione e nella qualità dell'ingestione.

| Aspetto | Valutazione |
|---|---|
| Estrazione PDF/DOCX/XLSX | Matura. Il 90% dei casi è risolto da librerie standard; il restante 10% (layout complessi, scansioni) richiede OCR/vision. |
| Ricerca ibrida (keyword + semantica) | Matura (SQLite FTS5 + vettori). |
| LLM | Solo cloud con chiave API dell'utente (Gemini predefinito, piano gratuito disponibile). Qualità alta in italiano, nessun requisito hardware. Limiti: connessione internet, quote del piano gratuito, uso dei dati (§11). |
| Tabelle interrogabili via tool | Fattibile; richiede cura nel "capire" la struttura dei fogli Excel (celle unite, intestazioni multiriga). È il punto più delicato. |
| Distribuzione Windows/Linux standalone | Fattibile; da impostare presto in CI (installer MSI/MSIX, AppImage/Flatpak). |

Stima indicativa (1 sviluppatore part-time): **MVP usabile dal committente in 6–8 settimane**, versione 1.0 in 3–4 mesi.

---

## 4. Requisiti

### 4.1 Funzionali

- **RF1** Spazi di conoscenza (workspace) multipli, ciascuno con documenti, impostazioni LLM e istruzioni di sistema proprie.
- **RF2** Import di file e cartelle: PDF, DOCX, XLSX/XLS/CSV, PPTX, TXT/MD, HTML, immagini (PNG/JPG), EML/MSG (fase 2).
- **RF3** Ingestione automatica: estrazione → normalizzazione → rappresentazione LLM → indicizzazione. Avanzamento visibile, errori per file.
- **RF4** **Anteprima della conversione**: l'utente vede il Markdown/tabelle prodotti e può correggere o escludere parti (es. un'immagine descritta male).
- **RF5** Chat con risposte **citate** (documento, pagina, §); click → apertura del PDF alla pagina giusta con evidenziazione.
- **RF6** Consultazione tabelle tramite tool strutturati, con la query mostrata all'utente ("ho cercato: hub di origine → provincia, tipo pallet, quantità").
- **RF7** Documenti **"fissati"** (sempre nel contesto) vs documenti **"ricercabili"** (recuperati al bisogno).
- **RF8** Versionamento: sostituire un documento con una versione nuova mantiene lo storico; validità temporale (da/a) con avviso se scaduto.
- **RF9** Provider LLM cloud configurabili con chiave API dell'utente: **Google Gemini (predefinito)**, poi Anthropic, OpenAI e qualsiasi endpoint OpenAI-compatibile. Procedura guidata "incolla la tua chiave" con test di connessione. Modelli locali: fuori ambito (eventualmente fase 4, tramite endpoint OpenAI-compatibile).
- **RF13** Risposte **procedurali** strutturate: passi numerati, documenti/moduli necessari, scadenze, eccezioni, ciascuno con citazione.
- **RF14** **Mappa della conoscenza**: vista navigabile di documenti → sezioni → argomenti, con i collegamenti fra documenti (es. "Contrassegni" → regolamento §16 + manuale contrassegni).
- **RF10** Cronologia chat per workspace, esportazione risposta (copia, PDF).
- **RF11** Feedback 👍/👎 sulle risposte, raccolto in un set di valutazione locale.
- **RF12** Esportazione/importazione di un workspace come file unico (per condividere la knowledge base tra colleghi).

### 4.2 Non funzionali

- **RNF1** Standalone: un installer, nessun server da installare, nessun Docker/Python richiesto all'utente.
- **RNF2** Ingestione e consultazione dei documenti funzionano offline (estrazione, ricerca, viewer); **le risposte richiedono internet**. Errori di rete e di quota mostrati in modo comprensibile.
- **RNF3** Dati in una cartella locale per workspace (portabile, backuppabile).
- **RNF4** Interfaccia in italiano (i18n predisposta per altre lingue).
- **RNF5** Prestazioni: ingestione del corpus d'esempio < 2 min (senza vision) su PC da ufficio; prima risposta in streaming < 3 s con cloud.
- **RNF6** Chiavi API salvate nel portachiavi di sistema (Windows Credential Manager / Secret Service).

---

## 5. Dove possiamo fare meglio di AnythingLLM

| Problema tipico delle app esistenti | Nostra scelta |
|---|---|
| RAG "a chunk fissi" anche quando il corpus sta tutto nel contesto | **Strategia adattiva**: contesto completo + caching se ci sta, RAG ibrido altrimenti (§8). |
| Excel trattati come testo → numeri sbagliati | **Tabelle in SQLite + tool di lookup**; l'LLM non "ricorda" i prezzi, li interroga. |
| Immagini ignorate | Descrizione vision in ingestione + immagine originale mostrata in risposta. |
| Citazioni vaghe ("fonte: file.pdf") | Citazione a livello di pagina e §, apertura diretta del PDF evidenziato. |
| Ingestione a scatola chiusa | Anteprima e correzione della conversione (RF4). |
| Nessuna nozione di versione/validità | Versioni e date di validità; avvisi su documenti scaduti. |
| Configurazione da tecnici | Profili pronti per settore ("Logistica", "Ufficio legale", …) con prompt e impostazioni predefinite. |
| Nessuna misura della qualità | Set di domande di verifica per workspace, rieseguibile a ogni modifica (§12). |

---

## 6. Architettura

```
┌──────────────────────────── App desktop (un solo processo) ─────────────────────────────┐
│                                                                                          │
│  UI Flutter (Dart)                                                                        │
│   ├─ Workspace & documenti   ├─ Anteprima conversione   ├─ Chat + citazioni   ├─ Viewer PDF │
│                     │  flutter_rust_bridge (chiamate async + stream)                      │
│  ───────────────────▼─────────────────────────────────────────────────────────────────── │
│  Core Rust                                                                                │
│   ├─ Ingestion pipeline ── estrattori (PDF, DOCX, XLSX, PPTX, IMG) ─ normalizzatore       │
│   │                     └─ structurer (sezioni/§) ─ table loader ─ image describer        │
│   ├─ Index ── SQLite: documenti, sezioni, chunk, FTS5 (BM25), vettori, tabelle            │
│   ├─ Embedder ── API embedding del provider (fase 2, solo se serve RAG)                   │
│   ├─ Retriever ── ibrido BM25 + vettori → fusione RRF                                     │
│   ├─ Answer engine ── strategia (full-context / RAG) + tool loop (table_lookup, open_doc)  │
│   └─ LLM gateway ── Gemini (default) | Anthropic | OpenAI | OpenAI-compatibile            │
│                                                                                          │
└──────────────────────────────────────────────────────────────────────────────────────────┘
         dati: <cartella dati utente>/workspaces/<nome>/{kb.sqlite, originals/, media/}
```

Principi:

- **Un solo eseguibile**, nessun sidecar: il core Rust è una libreria caricata da Flutter.
- **Tutto in SQLite** per workspace: un file = una knowledge base (backup, condivisione, RF12).
- **Originali conservati** (`originals/`) per citazioni e re-ingestione quando migliora la pipeline.
- **Pipeline idempotente e versionata**: ogni artefatto derivato registra la versione della pipeline che l'ha prodotto; aggiornando l'app si può ri-processare.

---

## 7. Stack tecnologico

### 7.1 Scelta raccomandata: **Flutter (UI) + Rust (core)**

| Componente | Scelta | Motivo |
|---|---|---|
| UI | Flutter desktop | Un codice per Windows/Linux (e in futuro macOS/mobile), UI moderna. |
| Ponte | `flutter_rust_bridge` v2 | Binding generati, async e stream (token in streaming). |
| PDF | `pdfium-render` (PDFium) | Testo con coordinate, rendering pagine (per vision/OCR e viewer). |
| Excel | `calamine` | XLSX/XLS/ODS veloce; celle unite lette da XML con `quick-xml`. |
| DOCX/PPTX | parser OOXML (`quick-xml` + zip) | Struttura (titoli, elenchi, tabelle) preservata. |
| DB | SQLite (`rusqlite`) + FTS5 + `sqlite-vec` | Un file, ricerca keyword e vettoriale insieme. |
| Embedding | API embedding del provider (fase 2) | Non servono nell'MVP (full-context). Niente modelli ONNX da distribuire: installer leggero. |
| OCR / immagini | Modello vision del provider (Gemini) | Pagine scansionate, estrazioni rotte, descrizione di screenshot e foto di DDT. Nessun Tesseract da distribuire. |
| LLM HTTP | `reqwest` + client per provider | Streaming SSE, tool calling, context caching. Gemini via API REST nativa (`generateContent` / `streamGenerateContent`). |
| Viewer PDF in app | `pdfrx` (Flutter, PDFium) | Apertura a pagina + evidenziazione. |
| Packaging | MSIX/Inno Setup (Windows), AppImage + Flatpak (Linux) | Build in CI (GitHub Actions). |

### 7.2 Alternative valutate

- **Flutter + sidecar Python (FastAPI, PyInstaller)**: ecosistema di parsing migliore (Docling, PyMuPDF, Unstructured), sviluppo più rapido della pipeline; ma installer da 300–800 MB, due processi, avvio lento, antivirus su Windows sospettosi degli eseguibili PyInstaller. *Valida come piano B* se il parsing in Rust risultasse troppo costoso da scrivere.
- **Solo Dart**: librerie di parsing PDF/embedding/vettori immature. Scartata.
- **Tauri/Electron + web UI**: valide, ma la cartella e le competenze sono Flutter.

---

## 8. Strategia di risposta (il cuore del sistema)

Il motore sceglie automaticamente fra tre modalità, combinabili:

### A. Full-context ("pinned") — **modalità principale**
Se `token(documenti fissati) + token(domanda + storico) ≤ budget del modello`, tutti i documenti fissati vanno nel prompt di sistema, **con context caching** dove il provider lo supporta (costo e latenza delle domande successive molto ridotti). È la modalità ideale per il caso logistico: ~80k token di regolamenti sempre presenti, nessuna informazione persa dal retrieval.

Il contesto è organizzato così (ordine stabile per massimizzare il caching):
1. istruzioni di sistema del workspace (ruolo, tono, formato delle risposte procedurali, obbligo di citazione);
2. **mappa della conoscenza**: per ogni documento titolo, versione, validità, riassunto e indice delle sezioni con una riga di sintesi ciascuna, più i collegamenti fra documenti. Serve al modello per rispondere a "cosa riguarda cosa" e per scegliere le fonti;
3. testo integrale dei documenti in Markdown con marcatori di pagina e §;
4. elenco delle tabelle disponibili (solo schema; i dati si leggono via tool);
5. storico della chat e domanda.

Attenzione: il piano gratuito ha quote su richieste e token al minuto/giorno. Con ~80k token per domanda va verificato che le quote reggano l'uso previsto; in caso contrario si passa in automatico alla modalità B (meno token per domanda) e lo si segnala all'utente.

**Formato delle risposte procedurali** (RF13): sintesi in una riga → passi numerati → documenti/moduli richiesti → scadenze → eccezioni e casi particolari → fonti. Se i documenti non coprono la domanda, il modello lo dice esplicitamente invece di improvvisare.

### B. RAG ibrido (fase 2)
Per corpora che superano il budget di contesto o per restare nelle quote del piano gratuito:
1. riscrittura della domanda (espansione sinonimi di dominio, es. "contrassegno" ↔ "COD");
2. ricerca **BM25 (FTS5) + vettoriale** in parallelo → fusione **RRF**;
3. reranking opzionale (cross-encoder ONNX);
4. **espansione al contesto della sezione** (si passa il § intero, non il chunk isolato);
5. generazione con obbligo di citazione `[doc:pagina:§]`, verificata a posteriori (citazioni inesistenti → rimosse/segnalate).

### C. Tool strutturati (attivi se il workspace ha tabelle; secondari per il caso pilota)
L'LLM dispone di tool, ad esempio:
- `list_tables()` → elenco tabelle con descrizione e colonne;
- `table_lookup(table, filters)` → righe filtrate (query parametrizzate, niente SQL libero);
- `table_sql(query)` → SQL in sola lettura su un DB isolato (opzione avanzata);
- `get_section(doc, §)` / `get_page_image(doc, page)` → testo integrale o immagine di una pagina.

Per l'Excel tariffe, la pipeline normalizza le matrici in **tabelle lunghe**:
`tariffe(hub_origine, regione, provincia, tipo_pallet, fascia_qta, prezzo, valido_dal, valido_al)`
così che "pallet Full, hub di origine → provincia, 2 pallet" diventi una singola query esatta.

> Regola d'oro: **numeri, prezzi e scadenze vengono dai tool, non dalla memoria del modello.**

---

## 9. Pipeline di ingestione ("compressione per LLM")

```
file ─► rilevamento tipo ─► estrazione ─► normalizzazione ─► strutturazione ─► arricchimento ─► indicizzazione
                             │              │                  │                 │
                             │              ├ unisci parole     ├ titoli/§ → albero ├ immagini → descrizione (vision)
                             │              ├ rimuovi header/   ├ elenchi, tabelle  ├ riassunto documento (1 paragrafo)
                             │              │ footer ripetuti   │ in Markdown       ├ glossario/sinonimi di dominio
                             │              └ fix encoding      └ tabelle → SQLite   └ metadati: versione, validità
                             └ qualità bassa? → OCR / vision della pagina
```

**Formato intermedio canonico** per ogni documento:
- `document.md` — Markdown con titoli, numerazione § preservata, marcatori di pagina `<!-- p:12 -->`, immagini come `![descrizione](media/…)`;
- `tables/*.parquet|sqlite` — tabelle normalizzate con schema e descrizione;
- `meta.json` — titolo, tipo, versione, validità, hash, versione pipeline, conteggio token.

Il Markdown è il formato più "comodo" per un LLM: compatto (~30–50% meno token del testo con layout), conserva la gerarchia, ed è leggibile e correggibile dall'utente.

**Chunking**: per struttura (sezione/§), con dimensione massima ~500–800 token e sovrapposizione minima; ogni chunk porta il "percorso" (es. `Regolamento > 19.0 Pallet a rendere > 19.1.1`) come contesto.

**Controllo qualità automatico** per pagina: rapporto caratteri/area, parole non a dizionario, parole fuse → se sotto soglia, rielaborazione via OCR/vision e segnalazione nell'anteprima.

---

## 10. Modello dati (SQLite, per workspace)

```sql
document(id, title, filename, mime, sha256, version_label, valid_from, valid_to,
         status, pinned BOOL, pipeline_version, token_count, created_at, replaced_by)
page(id, document_id, number, image_path, quality_score)
section(id, document_id, parent_id, ref TEXT /* "19.1.1" */, title, page_start, page_end, md TEXT)
chunk(id, section_id, document_id, ordinal, text, token_count, page_from, page_to)
chunk_fts            -- FTS5 virtual table su chunk.text (tokenizer unicode61, rimozione accenti)
chunk_vec            -- sqlite-vec: embedding(chunk_id, vector float[N])
media(id, document_id, page, path, description, kind /* foto, schema, screenshot */)
kb_table(id, document_id, name, description, sql_name, columns_json, source_range)
chat(id, title, created_at)
message(id, chat_id, role, content, citations_json, tool_calls_json, feedback, created_at)
eval_case(id, question, expected_answer, expected_sources_json)
setting(key, value)
```

---

## 11. Provider LLM e privacy

- **Interfaccia unica** `LlmProvider { chat_stream, supports_tools, supports_vision, context_window, supports_caching, list_models }`.
- **Gemini è il provider predefinito**: l'utente crea una chiave gratuita da Google AI Studio e la incolla nell'app; l'app elenca i modelli disponibili per quella chiave e propone un modello veloce come predefinito. Nessun nome di modello scritto fisso nel codice: l'elenco arriva dall'API, così l'app non va aggiornata quando Google rilascia o ritira modelli.
- Altri provider (Anthropic, OpenAI, endpoint OpenAI-compatibili) dietro la stessa interfaccia, per chi ha già un abbonamento.
- Chiave API nel portachiavi di sistema, mai nel database del workspace né nei file esportati.
- **Privacy — da comunicare al committente**: secondo i termini dell'API Gemini, con il **piano gratuito** Google può usare prompt e risposte per migliorare i propri prodotti (anche con revisione umana); con il piano a pagamento no. Dato che i documenti sono regolamenti interni del network, va deciso consapevolmente. L'app mostra questo avviso quando viene inserita una chiave del piano gratuito. (Verificare i termini aggiornati prima del rilascio.)
- **Quote**: il piano gratuito ha limiti di richieste e token al minuto e al giorno. L'app gestisce gli errori di quota (attesa e nuovo tentativo con backoff, messaggio chiaro) e mostra un contatore delle richieste e dei token per giorno.
- Costi sul piano a pagamento: con context caching e corpus da ~80k token, pochi centesimi per domanda; contatore stimato visibile per workspace.

---

## 12. Qualità e valutazione

- **Golden set**: 30–50 domande reali scritte con il committente, con risposta attesa e fonte, **in maggioranza procedurali** ("come si fa…", "cosa serve per…", "quale regola si applica se…"). Le domande e le risposte attese del caso pilota contengono dati del committente e stanno solo in locale (`esempi/golden.yaml`).
- Metriche: correttezza risposta (giudice LLM + verifica manuale), correttezza citazione, recall del retrieval, latenza, costo.
- Comando di valutazione eseguibile in CI e dalla UI ("Verifica knowledge base").

### 12.1 Dati reali e istanza di test

- I documenti del committente stanno in `esempi/` (in `.gitignore`), insieme all'analisi del caso pilota e al golden set. Non finiscono mai nel repository, nei test di CI o nelle build distribuite.
- L'app di sviluppo si avvia con un **profilo di dati separato** (`KBA_DATA_DIR`, predefinito: cartella dati dell'utente; in sviluppo `./.kba-dev/`, anch'essa ignorata). Lì si importano i documenti reali per provare l'app.
- I test automatici del core usano **documenti sintetici** generati nei test (`core/tests/fixtures/`). I test sul corpus reale sono marcati come ignorati e si attivano solo in locale con `KBA_SAMPLES_DIR=esempi cargo test -- --ignored`.

---

## 13. UX — schermate principali

1. **Home**: elenco workspace, stato indicizzazione, provider attivo.
2. **Documenti**: drag & drop, stato per file (in coda / elaborazione / pronto / da verificare), pin, versione/validità, sostituisci.
3. **Anteprima conversione**: PDF originale a sinistra, Markdown/tabella a destra, segnalazioni di bassa qualità.
4. **Chat**: risposta in streaming, citazioni a chip cliccabili, pannello laterale con fonte evidenziata, tool usati espandibili.
5. **Impostazioni**: provider e chiavi, modello di embedding, istruzioni di sistema del workspace, lingua.

---

## 14. Roadmap

| Fase | Contenuto | Esito |
|---|---|---|
| **0. Spike** (1–2 sett.) | Progetto Flutter + Rust bridge; estrazione PDF→Markdown sul corpus pilota (locale); mappa della conoscenza generata; prova full-context con Gemini su 10 domande procedurali; verifica delle quote del piano gratuito. | Conferma dello stack, della qualità di estrazione e della sostenibilità del piano gratuito. |
| **1. MVP** (4–6 sett.) | Workspace singolo, import PDF/DOCX/XLSX, full-context con caching, risposte procedurali con citazioni a pagina/§, viewer PDF, configurazione chiave Gemini, descrizione immagini via vision, installer Windows. | Il committente lo usa davvero. |
| **2. Qualità** | Anteprima/correzione conversione, golden set + valutazione, versioni e validità, tool tabelle (tariffe), altri provider cloud, RAG ibrido come ripiego. | Risposte misurabili e affidabili. |
| **3. Prodotto** | Più workspace, mappa della conoscenza navigabile, profili di settore, export/import workspace, auto-update, Linux AppImage/Flatpak. | Distribuibile ad altri utenti. |
| **4. Oltre** | Cartelle sorvegliate, email, connettori (SharePoint/Drive), multiutente su LAN, endpoint OpenAI-compatibili locali. | — |

---

## 15. Rischi

| Rischio | Impatto | Mitigazione |
|---|---|---|
| Parsing Excel con layout "umani" (celle unite, multi-intestazione) | Prezzi sbagliati | Normalizzatore dedicato + anteprima tabella + test con valori noti; possibilità di mappare manualmente la struttura. |
| Quote del piano gratuito Gemini insufficienti con ~80k token per domanda | Errori 429, attese | Context caching, ripiego automatico su RAG (meno token), contatore quote; eventuale passaggio al piano a pagamento (costo basso). |
| Uso dei dati da parte di Google sul piano gratuito | Riservatezza dei regolamenti | Avviso esplicito in app; decisione consapevole del committente; piano a pagamento se necessario. |
| Modelli ritirati o rinominati dal provider | App che smette di rispondere | Modelli letti dall'API, mai scritti fissi; ripiego automatico su un modello disponibile. |
| Allucinazioni su numeri/procedure | Errori operativi | Tool per numeri, citazioni obbligatorie e verificate, risposta "non trovato nei documenti" quando manca la fonte. |
| Costo di scrittura parser in Rust | Ritardi | Piano B: sidecar Python solo per l'ingestione. |
| Packaging/firma su Windows (SmartScreen) | Attrito installazione | Certificato di firma codice in fase 3. |

---

## 16. Decisioni

### Prese
- **Provider**: solo cloud, chiave API dell'utente, **Gemini predefinito** (piano gratuito). Niente modelli locali.
- **Tipo di domande**: prevalentemente procedurali e di orientamento → full-context + mappa della conoscenza come modalità principale; tabelle secondarie.
- **Stack**: Flutter + Rust (`flutter_rust_bridge`).
- **Repository**: GitHub `KnowledgeBaseAssistant` (pubblico). I documenti del committente restano solo in locale (`esempi/`, in `.gitignore`) e servono solo all'istanza di test.

### Aperte
1. **Dati e piano gratuito**: il committente accetta che, col piano gratuito, Google possa usare i contenuti inviati? (§11)
2. **Utenti**: un solo PC o più postazioni che condividono la stessa knowledge base?
3. **Aggiornamento documenti**: chi carica le nuove versioni (tariffe annuali, aggiornamenti del regolamento) e con che frequenza?
4. **Golden set**: ottenere dal committente 30+ domande reali che oggi gli vengono poste.
5. **Licenza/modello commerciale**: progetto solo per lui o prodotto per altri clienti (impatta multi-tenant e branding)?

---

## 17. Stato dell'implementazione (2026-12-02)

Fatto (MVP, prima iterazione):
- Devcontainer (Flutter 3.50 + Rust + flutter_rust_bridge + PDFium), CI GitHub per Linux e Windows.
- Core Rust: ingestione PDF/DOCX/XLSX/CSV/TXT/MD → Markdown canonico (rimozione intestazioni/piè di pagina, ricostruzione titoli e paragrafi numerati, tabelle con celle unite riempite e blocchi con intestazione ripetuta), avvisi di qualità per pagina, SQLite + FTS5, workspace multipli.
- Risposte: modalità completa (documenti fissati) + estratti da ricerca per i documenti non fissati; ripiego automatico sulla ricerca sopra il budget; istruzioni per risposte procedurali con citazioni.
- Gemini: verifica chiave ed elenco modelli, modello automatico, streaming, conversione AI dei PDF (immagini comprese), messaggi d'errore per quote/chiave.
- UI: chat con citazioni cliccabili, documenti (import, fissa/non fissare, anteprima per pagina, correzione manuale, conversione AI), mappa della conoscenza, impostazioni (chiave, modello, budget, istruzioni per workspace, avviso privacy).

Da fare (prossime iterazioni):
- Prova con chiave reale e golden set del caso pilota; taratura delle istruzioni.
- Tool strutturati per le tabelle (lookup esatto delle tariffe) — oggi le tabelle arrivano al modello come estratti Markdown.
- Riassunto per documento nella mappa della conoscenza (generato dal modello).
- Trascinamento dei file nella finestra, apertura del PDF originale alla pagina citata, esportazione/importazione workspace.
- Installer (MSIX/Inno Setup, AppImage/Flatpak), icona, firma del codice.
