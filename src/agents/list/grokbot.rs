//! Inventaire des agents Grokbot : `agents/<nom>/.grokbot/agents/<nom>.md`
//! et `.grokbot/agents/*.md`.

use super::info::AgentInfo;
use crate::agents::Runner;
use crate::agents::name::validate_name;
use crate::agents::paths::{
    grokbot_agents_dir, grokbot_mcp_path, grokbot_profile_prompt_path, grokbot_settings_path,
    profiles_root,
};
use crate::config;
use crate::store::read_json;
use serde_json::Value;
use std::path::Path;

pub fn scan(ws: &Path) -> Vec<AgentInfo> {
    let mut out = scan_profiles(ws);
    let mut seen: std::collections::HashSet<String> = out.iter().map(|a| a.name.clone()).collect();
    for a in scan_legacy(ws) {
        if seen.insert(a.name.clone()) {
            out.push(a);
        }
    }
    out
}

fn scan_legacy(ws: &Path) -> Vec<AgentInfo> {
    let Ok(entries) = std::fs::read_dir(grokbot_agents_dir(ws)) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let file = entry.file_name().to_string_lossy().into_owned();
            let name = file.strip_suffix(".md")?.to_string();
            if name.ends_with("_skill") || validate_name(&name).is_err() {
                return None;
            }
            let prompt_bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
            Some(describe(ws, name, prompt_bytes))
        })
        .collect()
}

fn scan_profiles(ws: &Path) -> Vec<AgentInfo> {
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
            if validate_name(&name).is_err() {
                return None;
            }
            let prompt = grokbot_profile_prompt_path(ws, &name);
            let prompt_bytes = std::fs::metadata(&prompt).ok()?.len();
            Some(describe(ws, name, prompt_bytes))
        })
        .collect()
}

fn describe(ws: &Path, name: String, prompt_bytes: u64) -> AgentInfo {
    let settings = read_json(&grokbot_settings_path(ws, &name));
    let model = settings
        .as_ref()
        .map(config::interpolate_json)
        .and_then(|s| {
            s.get("model")
                .or_else(|| s.pointer("/env/GROKBOT_MODEL"))
                .and_then(Value::as_str)
                .filter(|m| !m.is_empty())
                .map(String::from)
        })
        .unwrap_or_else(|| "default".into());
    let mcp_servers = read_mcp_names(ws, &name, settings.as_ref());
    AgentInfo {
        name,
        runner: Runner::Grokbot,
        model,
        mcp_servers,
        prompt_bytes,
        missing_config: settings.is_none(),
    }
}

fn read_mcp_names(ws: &Path, name: &str, settings: Option<&Value>) -> Vec<String> {
    if let Some(doc) = read_json(&grokbot_mcp_path(ws, name)) {
        if let Some(map) = doc.get("mcpServers").and_then(Value::as_object) {
            let mut names: Vec<String> = map.keys().cloned().collect();
            names.sort();
            return names;
        }
    }
    settings
        .and_then(|s| s.get("enabledMcpjsonServers"))
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_str).map(String::from).collect())
        .unwrap_or_default()
}
