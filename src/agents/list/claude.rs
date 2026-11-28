//! Inventaire des agents Claude : `.claude/agents/*.md`.

use super::info::AgentInfo;
use crate::agents::Runner;
use crate::agents::name::validate_name;
use crate::agents::paths::{
    claude_agents_dir, claude_mcp_path, claude_profile_prompt_path, claude_settings_path,
    profiles_root,
};
use crate::config;
use crate::store::read_json;
use serde_json::Value;
use std::path::Path;

pub fn scan(ws: &Path) -> Vec<AgentInfo> {
    let mut out = scan_legacy(ws);
    out.extend(scan_profiles(ws));
    out
}

/// Agents sur l'emplacement historique partagé : `.claude/agents/*.md`.
fn scan_legacy(ws: &Path) -> Vec<AgentInfo> {
    let Ok(entries) = std::fs::read_dir(claude_agents_dir(ws)) else {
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

/// Agents en profil dédié : `agents/<nom>/.claude/agents/<nom>.md`.
/// Le nom vient du dossier du profil ; sans prompt dédié, ce n'est pas un
/// agent Claude (restes de suppression, profil d'un autre runner).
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
            let prompt = claude_profile_prompt_path(ws, &name);
            let prompt_bytes = std::fs::metadata(&prompt).ok()?.len();
            Some(describe(ws, name, prompt_bytes))
        })
        .collect()
}

fn describe(ws: &Path, name: String, prompt_bytes: u64) -> AgentInfo {
    let settings = read_json(&claude_settings_path(ws, &name));
    let model = settings
        .as_ref()
        .map(config::interpolate_json)
        .and_then(|s| {
            s.pointer("/env/ANTHROPIC_MODEL")
                .or_else(|| s.get("model"))
                .and_then(Value::as_str)
                .map(String::from)
        })
        .unwrap_or_else(|| "settings-default".into());
    let mut mcp_servers: Vec<String> = settings
        .as_ref()
        .and_then(|s| s.get("enabledMcpjsonServers"))
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
        .unwrap_or_default();
    let mcp_path = claude_mcp_path(ws, &name);
    let injected: std::collections::HashSet<String> =
        read_json(&mcp_path.with_file_name(format!(".swarm-peers.{name}.json")))
            .and_then(|doc| doc.as_array().cloned())
            .map(|names| names.iter().filter_map(Value::as_str).map(String::from).collect())
            .unwrap_or_default();
    if let Some(obj) =
        read_json(&mcp_path).and_then(|d| d.get("mcpServers").and_then(Value::as_object).cloned())
    {
        for k in obj.keys() {
            if !injected.contains(k) && !mcp_servers.iter().any(|s| s == k) {
                mcp_servers.push(k.clone());
            }
        }
    }
    AgentInfo {
        name,
        runner: Runner::Claude,
        model,
        mcp_servers,
        prompt_bytes,
        missing_config: settings.is_none(),
    }
}
