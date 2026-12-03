//! Valutazione locale: pone le domande di prova a una knowledge base con la
//! stessa logica dell'app e scrive domande, risposte e consumi in Markdown.
//!
//!     cargo run --example eval_questions -- <cartella_dati> <workspace> <file_chiave> <file_domande> <output.md> [modello]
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
    let g = Gemini::new(std::fs::read_to_string(key_file)?.trim())?;
    // Riserva facoltativa: chiave OpenRouter in KBA_OPENROUTER_KEY_FILE.
    let openrouter = std::env::var("KBA_OPENROUTER_KEY_FILE")
        .ok()
        .map(|f| llm::openai::OpenAiCompat::openrouter(std::fs::read_to_string(f).unwrap().trim()))
        .transpose()?;
    let mut models = gemini::candidates(&g.list_models()?);
    if let Some(m) = a.get(5) {
        models.insert(0, m.clone());
    }
    if let Some(o) = &openrouter {
        for m in llm::openai::free_candidates(&o.list_models()?, 128_000) {
            models.push(format!("{}{m}", llm::OPENROUTER_PREFIX));
        }
    }
    let clients = llm::Clients { gemini: Some(g), openrouter };
    let model = models[0].clone();
    let instructions = store.get_setting("instructions")?;
    let mut report = format!("# Valutazione — {model}\n\n");
    let qs: Vec<String> = std::fs::read_to_string(questions)?
        .lines().filter(|l| !l.trim().is_empty()).map(str::to_string).collect();
    for (i, q) in qs.iter().enumerate() {
        let p = answer::prepare(&store, instructions.as_deref(), q, workspace::DEFAULT_CONTEXT_BUDGET)?;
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
        println!("[{}/{}] {q} → {meta}", i + 1, qs.len());
        let _ = write!(
            report,
            "## {}. {q}\n\n_{meta} · contesto {} ~{} token_\n\n{}{text}\n\n---\n\n",
            i + 1,
            p.mode,
            p.context_tokens,
            calls.iter().map(|c| format!("> {c}\n")).collect::<String>() + if calls.is_empty() { "" } else { "\n" }
        );
        std::fs::write(out, &report)?;
        if i + 1 < qs.len() {
            std::thread::sleep(Duration::from_secs(5));
        }
    }
    Ok(())
}
