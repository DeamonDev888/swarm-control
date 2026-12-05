use super::info::AgentInfo;
use crate::agents::Runner;
use crate::agents::autoclaw::profile;
use crate::agents::name::validate_name;
use crate::agents::paths::{autoclaw_prompt_path, autoclaw_settings_path, profiles_root};
use crate::store::read_json;
use serde_json::Value;
use std::path::Path;

/// Agents autoclaw : `<ws>/agents/<nom>/.autoclaw/settings.json` ; `model` = modèle du
/// moteur headless (sinon le choix de la fenêtre AutoClaw du profil lié).
pub fn scan(ws: &Path) -> Vec<AgentInfo> {
    let Ok(entries) = std::fs::read_dir(profiles_root(ws)) else {
        return Vec::new();
    };
    let running: Vec<crate::agents::autoclaw::profile::Profile> =
        profile::list_in(&profile::root(), &crate::config::home_dir(), &[]);
    entries
        .flatten()
        .filter_map(|entry| {
            if !entry.file_type().ok()?.is_dir() {
                return None;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            validate_name(&name).ok()?;
            let settings_path = autoclaw_settings_path(ws, &name);
            let prompt_bytes = std::fs::metadata(autoclaw_prompt_path(ws, &name)).map(|m| m.len());
            if !settings_path.is_file() && prompt_bytes.is_err() {
                return None;
            }
            let settings = read_json(&settings_path);
            let window_model = settings
                .as_ref()
                .and_then(|s| s.get("profile").and_then(Value::as_str))
                .and_then(|p| running.iter().find(|r| r.name == p))
                .and_then(|p| p.models.first())
                .map(|m| m.name.clone());
            let model = settings
                .as_ref()
                .and_then(|s| s.get("model").and_then(Value::as_str).map(String::from))
                .or(window_model)
                .unwrap_or_else(|| "moteur zcode".into());
            Some(AgentInfo {
                name,
                runner: Runner::Autoclaw,
                model,
                mcp_servers: vec!["zcode".into()],
                prompt_bytes: prompt_bytes.unwrap_or(0),
                missing_config: settings.is_none(),
            })
        })
        .collect()
}
