//! Modification d'un agent Antigravity : prompt, modèle, variables, ou réécriture de fichier.

use super::skill;
use crate::agents::Updates;
use crate::agents::files::io;
use crate::agents::paths::{
    antigravity_prompt_path, antigravity_settings_path, antigravity_skill_path,
};
use crate::store::{read_json, write_json_atomic};
use serde_json::{Map, Value, json};
use std::path::Path;

pub fn apply(ws: &Path, name: &str, up: &Updates, changes: &mut Vec<String>) -> Result<(), String> {
    if let Some((file, content)) = &up.file {
        return rewrite_file(ws, name, file, content, changes);
    }
    if let Some(prompt) = &up.prompt {
        let path = antigravity_prompt_path(ws, name);
        std::fs::create_dir_all(path.parent().expect("agents/ a un parent")).map_err(io)?;
        std::fs::write(&path, prompt).map_err(io)?;
        changes.push("Prompt mis à jour".into());
    }
    if up.model.is_some() || up.env.is_some() || up.mode.is_some() {
        edit_settings(ws, name, up, changes)?;
    }
    if up.mcp_servers.is_some() {
        changes.push(
            "Note : Antigravity lit ses serveurs MCP depuis ~/.gemini/config/mcp_config.json \
             ou .agents/mcp_config.json (mcpServers ignoré)."
                .into(),
        );
    }
    Ok(())
}

fn edit_settings(
    ws: &Path,
    name: &str,
    up: &Updates,
    changes: &mut Vec<String>,
) -> Result<(), String> {
    let path = antigravity_settings_path(ws, name);
    let mut settings = read_json(&path)
        .filter(Value::is_object)
        .ok_or_else(|| format!("settings_{name}.json introuvable ou invalide."))?;

    if let Some(model) = &up.model {
        let old = settings.get("model").and_then(Value::as_str).unwrap_or("(défaut)").to_string();
        settings["model"] = json!(model);
        changes.push(format!("Modèle : {old} → {model}"));
    }
    if let Some(mode) = &up.mode {
        let trimmed = mode.trim().to_ascii_lowercase();
        if trimmed.is_empty() {
            if let Some(obj) = settings.as_object_mut() {
                obj.remove("mode");
            }
            changes.push("Mode Antigravity → (défaut)".into());
        } else if matches!(trimmed.as_str(), "accept-edits" | "auto" | "plan") {
            let old =
                settings.get("mode").and_then(Value::as_str).unwrap_or("(défaut)").to_string();
            settings["mode"] = json!(trimmed);
            changes.push(format!("Mode Antigravity : {old} → {trimmed}"));
        } else {
            return Err(format!(
                "mode Antigravity inconnu '{trimmed}' (attendu : accept-edits | auto | plan)"
            ));
        }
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

/// Maintient les champs racine de `settings_<nom>.json` synchronisés avec les clés `AGY_*`
/// posées via `env` pour éviter qu'une ancienne valeur racine ne masque une mise à jour.
fn sync_top_level_from_env(settings: &mut Value, extra: &Map<String, Value>) {
    let Some(obj) = settings.as_object_mut() else {
        return;
    };
    const STR_MAP: &[(&str, &str)] = &[
        ("AGY_EFFORT", "effort"),
        ("AGY_MODE", "mode"),
        ("AGY_ACCOUNT", "account"),
        ("AGY_AGENT", "agyAgent"),
        ("AGY_PROJECT", "project"),
        ("AGY_PRINT_TIMEOUT", "printTimeout"),
        ("AGY_JSON_SCHEMA", "jsonSchema"),
    ];
    for &(env_k, top_k) in STR_MAP {
        if let Some(v) = extra.get(env_k) {
            let s = v.as_str().map(str::trim).unwrap_or("");
            if s.is_empty() {
                obj.remove(top_k);
            } else {
                obj.insert(top_k.to_string(), json!(s));
            }
        }
    }
    const BOOL_MAP: &[(&str, &str)] = &[
        ("AGY_SANDBOX", "sandbox"),
        ("AGY_SKIP_PERMISSIONS", "skipPermissions"),
        ("AGY_DISABLE_SLASH_COMMANDS", "disableSlashCommands"),
        ("AGY_REMOTE_AGENT", "remoteAgent"),
        ("AGY_REMOTE_CONTROL", "remoteControl"),
    ];
    for &(env_k, top_k) in BOOL_MAP {
        if let Some(v) = extra.get(env_k) {
            let raw = v.as_str().map(|s| s.trim().to_ascii_lowercase());
            match raw.as_deref() {
                Some("1" | "true" | "yes" | "on") => {
                    obj.insert(top_k.to_string(), json!(true));
                }
                Some("0" | "false" | "no" | "off") => {
                    obj.insert(top_k.to_string(), json!(false));
                }
                Some("") => {
                    obj.remove(top_k);
                }
                _ => {
                    if let Some(b) = v.as_bool() {
                        obj.insert(top_k.to_string(), json!(b));
                    }
                }
            }
        }
    }
    if let Some(v) = extra.get("AGY_ADD_DIRS") {
        let raw = v.as_str().unwrap_or("");
        let dirs: Vec<Value> = raw
            .split([',', ';'])
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| json!(s))
            .collect();
        if dirs.is_empty() {
            obj.remove("addDirs");
        } else {
            obj.insert("addDirs".to_string(), Value::Array(dirs));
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
        "prompt.md" => antigravity_prompt_path(ws, name),
        "settings.json" => {
            serde_json::from_str::<Value>(content)
                .map_err(|e| format!("{file} n'est pas du JSON valide: {e}"))?;
            antigravity_settings_path(ws, name)
        }
        "skill.md" => antigravity_skill_path(ws, name),
        other => return Err(format!("Fichier non supporté pour Antigravity: {other}")),
    };
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(io)?;
    }
    std::fs::write(&target, content).map_err(io)?;
    if file == "skill.md" {
        skill::sync_native_skill(ws, name, content)?;
    }
    changes.push(format!("{file} réécrit → {}", target.display()));
    Ok(())
}
