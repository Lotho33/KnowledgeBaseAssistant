//! Chiave API: nel portachiavi di sistema (Windows Credential Manager,
//! Secret Service su Linux). Se il portachiavi non è disponibile (alcuni
//! desktop Linux minimali) si ripiega su un file nella cartella dati,
//! leggibile solo dall'utente.

use anyhow::Result;

const SERVICE: &str = "KnowledgeBaseAssistant";

fn fallback_path(provider: &str) -> Result<std::path::PathBuf> {
    Ok(crate::workspace::data_dir()?.join(format!(".{provider}.key")))
}

pub fn set(provider: &str, key: &str) -> Result<()> {
    let key = key.trim();
    if let Ok(entry) = keyring::Entry::new(SERVICE, provider) {
        if entry.set_password(key).is_ok() && entry.get_password().ok().as_deref() == Some(key) {
            let _ = std::fs::remove_file(fallback_path(provider)?);
            return Ok(());
        }
    }
    let p = fallback_path(provider)?;
    std::fs::write(&p, key)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

pub fn get(provider: &str) -> Result<Option<String>> {
    if let Ok(entry) = keyring::Entry::new(SERVICE, provider) {
        if let Ok(k) = entry.get_password() {
            return Ok(Some(k));
        }
    }
    Ok(std::fs::read_to_string(fallback_path(provider)?)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty()))
}

pub fn delete(provider: &str) -> Result<()> {
    if let Ok(entry) = keyring::Entry::new(SERVICE, provider) {
        let _ = entry.delete_credential();
    }
    let _ = std::fs::remove_file(fallback_path(provider)?);
    Ok(())
}
