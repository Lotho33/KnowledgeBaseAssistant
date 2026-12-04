//! Valutazione locale: pone le domande di prova a una knowledge base con la
//! stessa logica dell'app e scrive domande, risposte e consumi in Markdown.
//!
//!     cargo run --example eval_questions -- <cartella_dati> <workspace> <file_chiave> <file_domande> <output.md> [modello]
//!
//! Ogni riga del file domande: `domanda || atteso1 ; atteso2`, dove ogni
//! atteso è un testo che deve comparire nella risposta (senza distinzione di
//! maiuscole; alternative separate da `|`, es. `34,90|34.9`). Le righe che
//! iniziano con `#` sono commenti. `KBA_BUDGET` cambia il budget di contesto
//! (es. 25000 per provare la modalità ricerca).
//!
//! La chiave viene letta da file e non viene mai stampata.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use kba_core::{answer, llm::{self, gemini::{self, Gemini}, Turn}, workspace};

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [data, ws, key_file, questions, out] = &a[..5] else { panic!("argomenti mancanti") };
    workspace::set_data_dir(std::path::Path::new(data))?;
    let store = workspace::open_store(ws)?;
    // `app` al posto del file chiave: stessi provider e modelli dell'app
    // (portachiavi di sistema, impostazioni «Usa Gemini» comprese).
    let (clients, mut models) = if key_file == "app" {
        let mut c = kba_core::api::settings::clients()?;
        // KBA_REASONING=low|medium|high: sforzo di ragionamento su OpenRouter.
        if let (Some(o), Ok(e)) = (c.openrouter.as_mut(), std::env::var("KBA_REASONING")) {
            eprintln!("ragionamento OpenRouter: {e}");
            o.reasoning_effort = Some(e);
        }
        if let Some(o) = &c.openrouter {
            if let Ok(q) = o.free_quota() {
                eprintln!("OpenRouter: {} richieste gratuite usate oggi su {}", q.used, q.limit);
            }
        }
        let m = kba_core::api::settings::chat_candidates(&c, true)?;
        (c, m)
    } else {
        let g = Gemini::new(std::fs::read_to_string(key_file)?.trim())?;
        // Riserva facoltativa: chiave OpenRouter in KBA_OPENROUTER_KEY_FILE.
        let openrouter = std::env::var("KBA_OPENROUTER_KEY_FILE")
            .ok()
            .map(|f| llm::openai::OpenAiCompat::openrouter(std::fs::read_to_string(f).unwrap().trim()))
            .transpose()?;
        let mut models = gemini::candidates(&g.list_models()?);
        if let Some(o) = &openrouter {
            for m in llm::openai::free_candidates(&o.list_models()?, 128_000) {
                models.push(format!("{}{m}", llm::OPENROUTER_PREFIX));
            }
        }
        (llm::Clients { gemini: Some(g), openrouter }, models)
    };
    if let Some(m) = a.get(5) {
        models.insert(0, m.clone());
    }
    eprintln!("modelli: {}", models.iter().map(|m| llm::display_name(m)).collect::<Vec<_>>().join(", "));
    let model = models[0].clone();
    let instructions = store.get_setting("instructions")?;
    let mut report = format!("# Valutazione — {model}\n\n");
    // KBA_BUDGET forza il budget; altrimenti come nell'app (OpenRouter → ricerca).
    let budget: i64 = std::env::var("KBA_BUDGET")
        .ok()
        .and_then(|b| b.parse().ok())
        .unwrap_or_else(|| answer::budget_for(&model, workspace::DEFAULT_CONTEXT_BUDGET));
    eprintln!("budget di contesto: {budget} token");
    let lines: Vec<String> = std::fs::read_to_string(questions)?
        .lines().filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#')).map(str::to_string).collect();
    let qs: Vec<(String, Vec<String>)> = lines
        .iter()
        .map(|l| match l.split_once("||") {
            Some((q, e)) => (q.trim().to_string(), e.split(';').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect()),
            None => (l.trim().to_string(), vec![]),
        })
        .collect();
    let (mut passed, mut checked) = (0, 0);
    for (i, (q, expected)) in qs.iter().enumerate() {
        let p = answer::prepare(&store, instructions.as_deref(), q, budget)?;
        let t0 = Instant::now();
        let mut text = String::new();
        let mut calls = Vec::new();
        let res = llm::generate_with_tools(
            &clients,
            &models,
            &p.system,
            &[Turn::user(q.clone())],
            &p.tools,
            |c| {
                let r = kba_core::archive::run_tool(&store.dir, &c.name, &c.args);
                eprintln!("    strumento {} {} → {} caratteri", c.name, c.args, r.len());
                calls.push(format!("`{}` {}", c.name, c.args));
                r
            },
            |s| eprintln!("    {s}"),
            |d| {
                text.push_str(d);
                Ok(())
            },
        );
        let secs = t0.elapsed().as_secs_f32();
        let meta = match &res {
            Ok((m, u)) => format!("{} · {secs:.1}s · in {} (cache {}) · out {}", llm::display_name(m), u.prompt_tokens, u.cached_tokens, u.output_tokens),
            Err(e) => format!("ERRORE: {e:#}"),
        };
        let lower = text.to_lowercase();
        let missing: Vec<&String> = expected
            .iter()
            .filter(|e| !e.split('|').any(|alt| lower.contains(&alt.trim().to_lowercase())))
            .collect();
        let verdict = if expected.is_empty() {
            String::new()
        } else {
            checked += 1;
            if missing.is_empty() && res.is_ok() {
                passed += 1;
                " · ✅ OK".to_string()
            } else {
                format!(" · ❌ NO (manca: {})", missing.iter().map(|m| m.as_str()).collect::<Vec<_>>().join("; "))
            }
        };
        let meta = format!("{meta}{verdict}");
        println!("[{}/{}] {q} → {meta}", i + 1, qs.len());
        let _ = write!(
            report,
            "## {}. {q}\n\n_{meta} · contesto {} ~{} token_\n\n{}{text}\n\n---\n\n",
            i + 1,
            p.mode,
            p.context_tokens,
            calls.iter().map(|c| format!("> {c}\n")).collect::<String>() + if calls.is_empty() { "" } else { "\n" }
        );
        std::fs::write(out, format!("{report}\n**Esito: {passed}/{checked} superate**\n"))?;
        if i + 1 < qs.len() {
            std::thread::sleep(Duration::from_secs(5));
        }
    }
    println!("Esito: {passed}/{checked} superate");
    Ok(())
}
