use super::info::AgentInfo;
use crate::agents::Runner;
use crate::agents::name::validate_name;
use crate::agents::paths::{arena_prompt_path, arena_settings_path, profiles_root};
use crate::store::read_json;
use serde_json::Value;
use std::path::Path;

/// Agents arena : `<ws>/agents/<nom>/.arena/settings.json`.
pub fn scan(ws: &Path) -> Vec<AgentInfo> {
    let Ok(entries) = std::fs::read_dir(profiles_root(ws)) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            if !entry.file_type().ok()?.is_dir() {
                return None;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            validate_name(&name).ok()?;
            let settings_path = arena_settings_path(ws, &name);
            let prompt_bytes = std::fs::metadata(arena_prompt_path(ws, &name)).map(|m| m.len());
            if !settings_path.is_file() && prompt_bytes.is_err() {
                return None;
            }
            let settings = read_json(&settings_path);
            let model = settings
                .as_ref()
                .and_then(|s| s.get("model").and_then(Value::as_str).map(String::from))
                .unwrap_or_else(|| "arena.toml".into());
            Some(AgentInfo {
                name,
                runner: Runner::Arena,
                model,
                mcp_servers: vec!["agent-arena".into()],
                prompt_bytes: prompt_bytes.unwrap_or(0),
                missing_config: settings.is_none(),
            })
        })
        .collect()
}
