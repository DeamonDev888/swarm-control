//! Modification d'un agent Grokbot : prompt, modèle, variables, MCP, ou réécriture de fichier.

use super::mcp::write_agent_mcp;
use crate::agents::Updates;
use crate::agents::files::io;
use crate::agents::paths::{
    grokbot_mcp_path, grokbot_prompt_path, grokbot_settings_path, grokbot_skill_path,
};
use crate::store::{read_json, write_json_atomic};
use serde_json::{Map, Value, json};
use std::path::Path;

pub fn apply(ws: &Path, name: &str, up: &Updates, changes: &mut Vec<String>) -> Result<(), String> {
    if let Some((file, content)) = &up.file {
        return rewrite_file(ws, name, file, content, changes);
    }
    if let Some(prompt) = &up.prompt {
        let path = grokbot_prompt_path(ws, name);
        std::fs::create_dir_all(path.parent().expect("agents/ a un parent")).map_err(io)?;
        std::fs::write(&path, prompt).map_err(io)?;
        changes.push("Prompt mis à jour".into());
    }
    if up.model.is_some() || up.env.is_some() || up.mode.is_some() || up.mcp_servers.is_some() {
        edit_settings(ws, name, up, changes)?;
    }
    if let Some(servers) = &up.mcp_servers {
        write_agent_mcp(ws, name, servers)?;
        changes.push(format!("MCP : {}", servers.join(", ")));
    }
    Ok(())
}

fn edit_settings(
    ws: &Path,
    name: &str,
    up: &Updates,
    changes: &mut Vec<String>,
) -> Result<(), String> {
    let path = grokbot_settings_path(ws, name);
    let mut settings = read_json(&path)
        .filter(Value::is_object)
        .ok_or_else(|| format!("settings_{name}.json introuvable ou invalide."))?;

    if let Some(model) = &up.model {
        let old = settings.get("model").and_then(Value::as_str).unwrap_or("(défaut)").to_string();
        settings["model"] = json!(model);
        changes.push(format!("Modèle : {old} → {model}"));
    }
    if let Some(mode) = &up.mode {
        let trimmed = mode.trim();
        if trimmed.is_empty() {
            if let Some(obj) = settings.as_object_mut() {
                obj.remove("mode");
            }
            changes.push("Mode Grokbot → (défaut)".into());
        } else {
            let old =
                settings.get("mode").and_then(Value::as_str).unwrap_or("(défaut)").to_string();
            settings["mode"] = json!(trimmed);
            changes.push(format!("Mode Grokbot : {old} → {trimmed}"));
        }
    }
    if let Some(servers) = &up.mcp_servers {
        settings["enabledMcpjsonServers"] = json!(servers);
    }
    if let Some(extra) = &up.env {
        let env = env_object(&mut settings);
        for (k, v) in extra {
            env.insert(k.clone(), v.clone());
            let shown = if v.as_str().is_some_and(str::is_empty) { "(vide)" } else { "***" };
            changes.push(format!("Env '{k}' → {shown}"));
        }
        sync_top_level_from_env(&mut settings, extra);
    }
    write_json_atomic(&path, &settings).map_err(io)
}

fn sync_top_level_from_env(settings: &mut Value, extra: &Map<String, Value>) {
    let Some(obj) = settings.as_object_mut() else {
        return;
    };
    for &(env_k, top_k) in &[("GROKBOT_MODE", "mode"), ("GROKBOT_JSON_SCHEMA", "jsonSchema")] {
        if let Some(v) = extra.get(env_k) {
            let s = v.as_str().map(str::trim).unwrap_or("");
            if s.is_empty() {
                obj.remove(top_k);
            } else {
                obj.insert(top_k.to_string(), json!(s));
            }
        }
    }
    if let Some(v) = extra.get("GROKBOT_FALLBACK_MODELS") {
        let raw = v.as_str().unwrap_or("");
        let models: Vec<Value> = raw
            .split([',', ';'])
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| json!(s))
            .collect();
        if models.is_empty() {
            obj.remove("fallbackModels");
        } else {
            obj.insert("fallbackModels".into(), Value::Array(models));
        }
    }
}

fn env_object(settings: &mut Value) -> &mut Map<String, Value> {
    let env =
        settings.as_object_mut().expect("objet vérifié").entry("env").or_insert_with(|| json!({}));
    if !env.is_object() {
        *env = json!({});
    }
    env.as_object_mut().expect("objet vérifié")
}

fn rewrite_file(
    ws: &Path,
    name: &str,
    file: &str,
    content: &str,
    changes: &mut Vec<String>,
) -> Result<(), String> {
    let target = match file {
        "prompt.md" => grokbot_prompt_path(ws, name),
        "settings.json" => {
            serde_json::from_str::<Value>(content)
                .map_err(|e| format!("{file} n'est pas du JSON valide: {e}"))?;
            grokbot_settings_path(ws, name)
        }
        "skill.md" => grokbot_skill_path(ws, name),
        ".mcp.json" => {
            serde_json::from_str::<Value>(content)
                .map_err(|e| format!("{file} n'est pas du JSON valide: {e}"))?;
            grokbot_mcp_path(ws, name)
        }
        other => return Err(format!("Fichier non supporté pour Grokbot: {other}")),
    };
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(io)?;
    }
    std::fs::write(&target, content).map_err(io)?;
    changes.push(format!("{file} réécrit → {}", target.display()));
    Ok(())
}
