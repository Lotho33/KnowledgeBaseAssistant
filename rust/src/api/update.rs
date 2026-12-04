//! Controllo e installazione degli aggiornamenti.

use anyhow::{anyhow, Result};

use crate::frb_generated::StreamSink;
use crate::update;

pub struct UpdateInfo {
    pub current: String,
    pub latest: String,
    /// Note della versione (Markdown).
    pub notes: String,
    /// Pagina della versione su GitHub.
    pub page_url: String,
    /// Nome del file da scaricare per questo sistema, se c'è.
    pub asset_name: Option<String>,
    pub asset_size: i64,
    /// Si può installare dall'app (Windows); altrimenti si apre la pagina.
    pub can_install: bool,
}

pub struct UpdateProgress {
    pub done: i64,
    pub total: i64,
    /// Percorso del file scaricato e verificato (solo all'ultimo evento).
    pub path: Option<String>,
}

#[flutter_rust_bridge::frb(sync)]
pub fn app_version() -> String {
    update::current_version().to_string()
}

fn os() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else if update::flatpak_id().is_some() {
        "flatpak"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        "other"
    }
}

/// Versione più recente, se è più nuova di quella installata.
pub fn check_for_update() -> Result<Option<UpdateInfo>> {
    let rel = update::latest_release()?;
    let current = update::current_version();
    if !update::is_newer(&rel.tag_name, current) {
        return Ok(None);
    }
    let asset = rel.asset_for(os());
    Ok(Some(UpdateInfo {
        current: current.to_string(),
        latest: rel.tag_name.trim_start_matches('v').to_string(),
        notes: rel.body.clone().unwrap_or_default(),
        page_url: rel.html_url.clone(),
        asset_name: asset.map(|a| a.name.clone()),
        asset_size: asset.map(|a| a.size).unwrap_or(0),
        can_install: update::can_self_install() && asset.is_some(),
    }))
}

/// Scarica e verifica l'aggiornamento; il progresso arriva su `sink`.
pub fn download_update(sink: StreamSink<UpdateProgress>) -> Result<()> {
    let rel = update::latest_release()?;
    let asset = rel.asset_for(os()).ok_or_else(|| anyhow!("nessun file per questo sistema"))?.clone();
    let mut last = -1;
    let path = update::download(&rel, &asset, |done, total| {
        // Un evento ogni punto percentuale.
        let pct = if total > 0 { done * 100 / total } else { 0 };
        if pct != last {
            last = pct;
            let _ = sink.add(UpdateProgress { done, total, path: None });
        }
    })?;
    let _ = sink.add(UpdateProgress {
        done: asset.size,
        total: asset.size,
        path: Some(path.to_string_lossy().to_string()),
    });
    Ok(())
}

/// Avvia l'installer scaricato; subito dopo l'app deve chiudersi.
pub fn install_update(path: String) -> Result<()> {
    update::install(std::path::Path::new(&path))
}
