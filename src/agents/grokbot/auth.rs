//! État d'authentification Grokbot (`XAI_API_KEY` / `GROK_API_KEY` ou config locale `~/.grokbot/`).

use crate::{binaries, config};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// Source active d'authentification Grokbot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthSource {
    ApiKey,
    CliConfig,
    None,
}

impl AuthSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ApiKey => "api_key",
            Self::CliConfig => "cli_config",
            Self::None => "none",
        }
    }
}

/// Photographie de l'authentification Grokbot sur la machine.
#[derive(Debug, Clone)]
pub struct AccountStatus {
    pub installed: bool,
    pub binary: PathBuf,
    pub has_api_key: bool,
    pub api_key_var: Option<String>,
    pub has_cli_config: bool,
    pub config_path: Option<PathBuf>,
    pub source: AuthSource,
}

impl AccountStatus {
    pub fn authenticated(&self) -> bool {
        self.has_api_key || self.has_cli_config
    }

    pub fn to_json(&self) -> Value {
        json!({
            "runner": "grokbot",
            "installed": self.installed,
            "binary": self.binary.display().to_string(),
            "authenticated": self.authenticated(),
            "hasApiKey": self.has_api_key,
            "apiKeyVar": self.api_key_var,
            "hasCliConfig": self.has_cli_config,
            "configPath": self.config_path.as_ref().map(|p| p.display().to_string()),
            "source": self.source.as_str(),
        })
    }
}

/// Inspecte l'authentification Grokbot à partir de `.env`, de l'environnement et de `~/.grokbot/`.
pub fn account_status() -> AccountStatus {
    let binary = binaries::grokbot_binary();
    let installed = binary.is_file();
    let api_key_var = detect_api_key_var(config::var);
    let home = home_dir();
    let config_path = home.as_deref().and_then(find_cli_config);
    build_status(binary, installed, api_key_var, config_path)
}

fn build_status(
    binary: PathBuf,
    installed: bool,
    api_key_var: Option<String>,
    config_path: Option<PathBuf>,
) -> AccountStatus {
    let has_api_key = api_key_var.is_some();
    let has_cli_config = config_path.is_some();
    let source = if has_api_key {
        AuthSource::ApiKey
    } else if has_cli_config {
        AuthSource::CliConfig
    } else {
        AuthSource::None
    };
    AccountStatus {
        installed,
        binary,
        has_api_key,
        api_key_var,
        has_cli_config,
        config_path,
        source,
    }
}

fn detect_api_key_var(get: impl Fn(&str) -> Option<String>) -> Option<String> {
    for key in ["XAI_API_KEY", "GROK_API_KEY"] {
        if get(key).is_some_and(|v| !v.trim().is_empty()) {
            return Some(key.to_string());
        }
    }
    None
}

fn find_cli_config(home: &Path) -> Option<PathBuf> {
    let candidates = [
        home.join(".grokbot").join("auth.json"),
        home.join(".grokbot").join("config.json"),
        home.join(".grok").join("auth.json"),
        home.join(".grok").join("config.json"),
        home.join(".config").join("grokbot").join("config.json"),
    ];
    candidates.into_iter().find(|p| p.is_file() && file_has_credentials(p))
}

fn file_has_credentials(path: &Path) -> bool {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return false;
    };
    let Ok(doc) = serde_json::from_str::<Value>(&raw) else {
        return false;
    };
    for key in ["apiKey", "api_key", "xaiApiKey", "xai_api_key", "token", "access_token"] {
        if doc.get(key).and_then(Value::as_str).is_some_and(|s| !s.trim().is_empty()) {
            return true;
        }
    }
    false
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::{AuthSource, build_status, detect_api_key_var, find_cli_config};
    use std::path::PathBuf;

    #[test]
    fn prefers_xai_api_key_over_grok_api_key() {
        let both = detect_api_key_var(|k| match k {
            "XAI_API_KEY" => Some("xai-123".into()),
            "GROK_API_KEY" => Some("grok-456".into()),
            _ => None,
        });
        assert_eq!(both.as_deref(), Some("XAI_API_KEY"));

        let fallback = detect_api_key_var(|k| (k == "GROK_API_KEY").then(|| "grok-456".into()));
        assert_eq!(fallback.as_deref(), Some("GROK_API_KEY"));

        let blank = detect_api_key_var(|_| Some("   ".into()));
        assert_eq!(blank, None);
    }

    #[test]
    fn detects_cli_config_only_when_credentials_present() {
        let root = std::env::temp_dir().join(format!("swarm-gb-auth-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join(".grokbot");
        std::fs::create_dir_all(&dir).unwrap();

        let cfg = dir.join("config.json");
        std::fs::write(&cfg, r#"{"model":"grok-4"}"#).unwrap();
        assert_eq!(find_cli_config(&root), None);

        std::fs::write(&cfg, r#"{"apiKey":"xai-local-token"}"#).unwrap();
        assert_eq!(find_cli_config(&root), Some(cfg.clone()));

        let st = build_status(PathBuf::from("grokbot"), true, None, Some(cfg));
        assert!(st.authenticated());
        assert_eq!(st.source, AuthSource::CliConfig);
        assert_eq!(st.to_json()["source"], "cli_config");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn unauthenticated_status_reports_none() {
        let st = build_status(PathBuf::from("grokbot"), false, None, None);
        assert!(!st.authenticated());
        assert_eq!(st.source, AuthSource::None);
        assert_eq!(st.to_json()["authenticated"], false);
    }
}
