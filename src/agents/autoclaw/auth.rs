//! Connexion du moteur headless d'un agent : `zcode login <zai|bigmodel>` (autorisation dans
//! le navigateur, propre au dossier de données de l'agent), statut, déconnexion.
//!
//! Les identifiants chiffrés (`credentials.json`) ne sont jamais lus ni affichés : seul leur
//! existence compte. Le compte d'une **fenêtre** AutoClaw (profil de l'application) reste
//! dans l'application ; un tour headless utilise la connexion faite ici.

use super::engine::{Engine, PROVIDERS};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Stdio;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthStatus {
    pub logged_in: bool,
    /// Fournisseur du compte connecté, si le moteur a déjà sélectionné un modèle.
    pub provider: Option<String>,
    pub model: Option<String>,
    pub data_dir: PathBuf,
}

impl AuthStatus {
    pub fn to_json(&self) -> Value {
        let mut v = json!({
            "loggedIn": self.logged_in,
            "provider": self.provider,
            "model": self.model,
            "dataDir": self.data_dir.display().to_string(),
        });
        if !self.logged_in {
            v["hint"] = json!("swarm-control auth login --runner autoclaw --agent <nom>");
        }
        v
    }
}

/// Fichier de identifiants chiffrés du moteur pour ce dossier de données.
fn credentials_file(data_dir: &Path) -> PathBuf {
    data_dir.join(".zcode").join("v2").join("credentials.json")
}

/// État de connexion : fichier d'identifiants présent, fournisseur et modèle sélectionnés
/// (`provider_config.json`).
pub fn status(data_dir: &Path) -> AuthStatus {
    let selection = super::settings::read_selection(data_dir);
    AuthStatus {
        logged_in: std::fs::metadata(credentials_file(data_dir)).is_ok_and(|m| m.len() > 2),
        provider: selection
            .as_ref()
            .and_then(|s| provider_family(&s.provider_id))
            .map(String::from),
        model: selection.map(|s| s.model_id),
        data_dir: data_dir.to_path_buf(),
    }
}

/// Famille lisible d'un fournisseur (`account:zai-individual-coding-plan` → `zai`).
pub fn provider_family(provider_id: &str) -> Option<&'static str> {
    if provider_id.starts_with("account:zai-") {
        Some("zai")
    } else if provider_id.starts_with("account:bigmodel-") {
        Some("bigmodel")
    } else {
        None
    }
}

/// Lance `zcode login <fournisseur> --no-browser` avec les entrées/sorties du terminal :
/// le moteur affiche l'URL d'autorisation et attend la validation dans le navigateur.
pub fn login(
    engine: &Engine,
    data_dir: &Path,
    secret: &Path,
    provider: &str,
) -> Result<(), String> {
    let Some(provider) = PROVIDERS.contains(&provider).then_some(provider) else {
        return Err(format!("fournisseur '{provider}' inconnu (zai | bigmodel)"));
    };
    engine.prepare_storage(data_dir, secret)?;
    let status = engine
        .command(&["login", provider, "--no-browser", "--no-color"], data_dir, secret)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
        .map_err(|e| format!("SPAWN_ERROR: {e} ({})", engine.binary.display()))?;
    if !status.success() {
        return Err(format!("zcode login a échoué ({status})"));
    }
    Ok(())
}

/// Déconnecte le moteur (`zcode logout`).
pub fn logout(engine: &Engine, data_dir: &Path, secret: &Path) -> Result<(), String> {
    let out = engine
        .command(&["logout"], data_dir, secret)
        .output()
        .map_err(|e| format!("SPAWN_ERROR: {e} ({})", engine.binary.display()))?;
    if !out.status.success() {
        return Err(format!("zcode logout a échoué ({})", out.status));
    }
    Ok(())
}

/// Version du moteur (`zcode version`), sans rien d'autre.
pub fn version(engine: &Engine, data_dir: &Path, secret: &Path) -> Option<String> {
    let _ = engine.prepare_storage(data_dir, secret);
    let out = engine.command(&["version"], data_dir, secret).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::{provider_family, status};
    use crate::agents::autoclaw::settings::{Selection, write_selection};
    use std::path::PathBuf;

    #[test]
    fn le_statut_ne_lit_que_l_existence_des_identifiants() {
        let dir = std::env::temp_dir().join(format!("swarm-autoclaw-auth-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = status(&dir);
        assert!(!s.logged_in && s.model.is_none());
        assert!(s.to_json()["hint"].as_str().unwrap().contains("auth login"));
        // Fichier trop court : pas une connexion.
        std::fs::create_dir_all(dir.join(".zcode").join("v2")).unwrap();
        std::fs::write(dir.join(".zcode").join("v2").join("credentials.json"), "{}").unwrap();
        assert!(!status(&dir).logged_in);
        std::fs::write(dir.join(".zcode").join("v2").join("credentials.json"), "{\"zai\":\"x\"}")
            .unwrap();
        write_selection(
            &dir,
            Selection {
                provider_id: "account:zai-individual-coding-plan".into(),
                model_id: "GLM-5.3".into(),
            },
        )
        .unwrap();
        let s = status(&dir);
        assert!(s.logged_in);
        assert_eq!((s.provider.as_deref(), s.model.as_deref()), (Some("zai"), Some("GLM-5.3")));
        assert_eq!(s.data_dir, PathBuf::from(&dir));
        assert_eq!(provider_family("account:bigmodel-team-coding-plan"), Some("bigmodel"));
        assert_eq!(provider_family("custom"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
