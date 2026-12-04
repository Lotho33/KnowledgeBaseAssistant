//! Aggiornamenti dell'app dalle release GitHub del progetto.
//!
//! Ogni release contiene l'installer per Windows, il pacchetto per Linux e
//! `SHA256SUMS.txt` con l'impronta di ogni file: l'installer scaricato viene
//! eseguito solo se l'impronta corrisponde.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use serde::Deserialize;
use sha2::{Digest, Sha256};

pub const REPO: &str = "Lotho33/KnowledgeBaseAssistant";
pub const SUMS_FILE: &str = "SHA256SUMS.txt";

/// Versione di questa build (uguale in Cargo.toml e pubspec.yaml).
pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// "v1.2.3" o "1.2.3" → (1, 2, 3); None se non è una versione.
pub fn parse_version(v: &str) -> Option<(u64, u64, u64)> {
    let v = v.trim().trim_start_matches('v');
    let core = v.split(['-', '+']).next()?;
    let mut it = core.split('.').map(|p| p.parse::<u64>().ok());
    let major = it.next()??;
    let minor = it.next().unwrap_or(Some(0))?;
    let patch = it.next().unwrap_or(Some(0))?;
    Some((major, minor, patch))
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Asset {
    pub name: String,
    pub browser_download_url: String,
    #[serde(default)]
    pub size: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Release {
    pub tag_name: String,
    #[serde(default)]
    pub body: Option<String>,
    pub html_url: String,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub assets: Vec<Asset>,
}

impl Release {
    /// Il file da scaricare per questo sistema: l'installer su Windows, il
    /// pacchetto tar.gz su Linux.
    pub fn asset_for(&self, os: &str) -> Option<&Asset> {
        self.assets.iter().find(|a| match os {
            "windows" => a.name.starts_with("KnowledgeBaseAssistant-Setup") && a.name.ends_with(".exe"),
            "linux" => a.name.contains("linux-x64") && a.name.ends_with(".tar.gz"),
            _ => false,
        })
    }

    pub fn sums_url(&self) -> Option<&str> {
        self.assets.iter().find(|a| a.name == SUMS_FILE).map(|a| a.browser_download_url.as_str())
    }
}

fn http() -> Result<reqwest::blocking::Client> {
    Ok(reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(900))
        // GitHub richiede un User-Agent; nessun dato dell'utente.
        .user_agent(concat!("KnowledgeBaseAssistant/", env!("CARGO_PKG_VERSION")))
        .build()?)
}

/// Ultima release pubblicata (non bozza, non pre-release).
pub fn latest_release() -> Result<Release> {
    let r = http()?
        .get(format!("https://api.github.com/repos/{REPO}/releases/latest"))
        .header("Accept", "application/vnd.github+json")
        .send()
        .context("impossibile contattare GitHub")?;
    if r.status() == reqwest::StatusCode::NOT_FOUND {
        bail!("nessuna versione pubblicata");
    }
    if !r.status().is_success() {
        bail!("GitHub ha risposto {}", r.status());
    }
    let rel: Release = r.json().context("risposta di GitHub non valida")?;
    if rel.draft || rel.prerelease {
        bail!("nessuna versione stabile pubblicata");
    }
    Ok(rel)
}

/// Impronta attesa per `name` in un file SHA256SUMS («<hex>  <nome>»).
pub fn expected_sha256(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let mut parts = l.split_whitespace();
        let hash = parts.next()?;
        let file = parts.next()?.trim_start_matches('*');
        (file == name && hash.len() == 64).then(|| hash.to_lowercase())
    })
}

pub fn sha256_file(path: &Path) -> Result<String> {
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(format!("{:x}", h.finalize()))
}

/// Scarica `asset` nella cartella temporanea e ne verifica l'impronta;
/// `progress(scaricati, totale)` viene chiamato durante il download.
pub fn download(rel: &Release, asset: &Asset, mut progress: impl FnMut(i64, i64)) -> Result<PathBuf> {
    let sums_url = rel.sums_url().ok_or_else(|| anyhow!("la versione non contiene {SUMS_FILE}: impossibile verificarla"))?;
    let client = http()?;
    let sums = client.get(sums_url).send()?.error_for_status()?.text()?;
    let expected =
        expected_sha256(&sums, &asset.name).ok_or_else(|| anyhow!("impronta di {} non trovata", asset.name))?;

    let dir = std::env::temp_dir().join("kba-update");
    std::fs::create_dir_all(&dir)?;
    let dest = dir.join(&asset.name);
    let partial = dir.join(format!("{}.part", asset.name));
    let mut resp = client.get(&asset.browser_download_url).send()?.error_for_status()?;
    let total = resp.content_length().map(|n| n as i64).unwrap_or(asset.size);
    let mut out = std::fs::File::create(&partial)?;
    let mut buf = vec![0u8; 1 << 16];
    let mut done = 0i64;
    loop {
        let n = resp.read(&mut buf).context("download interrotto")?;
        if n == 0 {
            break;
        }
        std::io::Write::write_all(&mut out, &buf[..n])?;
        done += n as i64;
        progress(done, total);
    }
    drop(out);
    let got = sha256_file(&partial)?;
    if got != expected {
        let _ = std::fs::remove_file(&partial);
        bail!("il file scaricato non corrisponde all'impronta pubblicata: aggiornamento annullato");
    }
    std::fs::rename(&partial, &dest)?;
    Ok(dest)
}

/// Avvia l'installer scaricato (solo Windows): installazione silenziosa che
/// chiude l'app, sostituisce i file e la riapre. I dati non vengono toccati
/// (stanno nella cartella dei dati dell'utente, non in quella del programma).
pub fn launch_installer(path: &Path) -> Result<()> {
    if !cfg!(windows) {
        bail!("l'installazione automatica è disponibile solo su Windows");
    }
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if !(name.starts_with("KnowledgeBaseAssistant-Setup") && name.ends_with(".exe")) {
        bail!("file di installazione non valido");
    }
    std::process::Command::new(path)
        .args(["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/CLOSEAPPLICATIONS"])
        .spawn()
        .context("impossibile avviare l'installer")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert_eq!(parse_version("v1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse_version("1.4"), Some((1, 4, 0)));
        assert_eq!(parse_version("1.0.0+5"), Some((1, 0, 0)));
        assert_eq!(parse_version("ciao"), None);
        assert!(is_newer("v1.10.0", "1.9.3"));
        assert!(is_newer("v2.0.0", "1.99.99"));
        assert!(!is_newer("v1.0.0", "1.0.0"));
        assert!(!is_newer("v0.9.0", "1.0.0"));
        assert!(!is_newer("nightly", "1.0.0"));
    }

    #[test]
    fn picks_asset_and_checksum() {
        let rel: Release = serde_json::from_str(
            r#"{"tag_name":"v1.1.0","html_url":"https://example.com/r","body":"Novità",
                "assets":[
                  {"name":"KnowledgeBaseAssistant-linux-x64-1.1.0.tar.gz","browser_download_url":"https://e/l","size":10},
                  {"name":"KnowledgeBaseAssistant-Setup-1.1.0.exe","browser_download_url":"https://e/w","size":20},
                  {"name":"SHA256SUMS.txt","browser_download_url":"https://e/s","size":1}]}"#,
        )
        .unwrap();
        assert_eq!(rel.asset_for("windows").unwrap().browser_download_url, "https://e/w");
        assert_eq!(rel.asset_for("linux").unwrap().size, 10);
        assert!(rel.asset_for("macos").is_none());
        assert_eq!(rel.sums_url(), Some("https://e/s"));

        let h = "a".repeat(64);
        let sums = format!("{h}  KnowledgeBaseAssistant-Setup-1.1.0.exe\n{}  altro.txt\n", "b".repeat(64));
        assert_eq!(expected_sha256(&sums, "KnowledgeBaseAssistant-Setup-1.1.0.exe"), Some(h));
        assert_eq!(expected_sha256(&sums, "manca.exe"), None);
    }

    #[test]
    fn hashes_files() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("x");
        std::fs::write(&f, b"abc").unwrap();
        assert_eq!(sha256_file(&f).unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn refuses_unexpected_installer() {
        assert!(launch_installer(Path::new("/tmp/altro.exe")).is_err());
    }
}
