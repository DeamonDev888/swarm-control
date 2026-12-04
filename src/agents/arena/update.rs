//! Modification d'un agent arena : la persona est republiée vers AgentArena
//! (`arena swarm add --persona-file`, idempotent : clés conservées).

use super::cli;
use crate::agents::Updates;
use crate::agents::files::io;
use crate::agents::paths::{arena_prompt_path, arena_settings_path};
use crate::store::{read_json, write_json_atomic};
use serde_json::{Value, json};
use std::path::Path;

pub fn apply(ws: &Path, name: &str, up: &Updates, changes: &mut Vec<String>) -> Result<(), String> {
    let mut prompt = up.prompt.clone();
    if let Some((file, content)) = &up.file {
        match file.as_str() {
            "prompt.md" => prompt = Some(content.clone()),
            "settings.json" => {
                let v: Value = serde_json::from_str(content)
                    .map_err(|e| format!("settings.json invalide : {e}"))?;
                write_json_atomic(&arena_settings_path(ws, name), &v).map_err(io)?;
                changes.push("settings.json réécrit".into());
            }
            other => return Err(format!("fichier '{other}' inconnu pour un agent arena")),
        }
    }
    if let Some(p) = prompt {
        let path = arena_prompt_path(ws, name);
        std::fs::write(&path, &p).map_err(io)?;
        let persona = path.display().to_string();
        cli::run_json(&["add", name, "--persona-file", persona.as_str()])?;
        changes.push("Persona mise à jour (prise en compte à la prochaine saison)".into());
    }
    if let Some(model) = &up.model {
        let path = arena_settings_path(ws, name);
        let mut settings = read_json(&path).unwrap_or_else(|| json!({}));
        settings["model"] = json!(model);
        write_json_atomic(&path, &settings).map_err(io)?;
        changes.push(format!(
            "Modèle noté : {model} — à reporter dans arena.toml ([[agents]] model) puis redémarrer arena-conduct"
        ));
    }
    if up.env.is_some() || up.mcp_servers.is_some() || up.provider.is_some() {
        changes.push(
            "Note : env, serveurs MCP et provider d'un agent arena se règlent dans arena.toml / arena.env."
                .into(),
        );
    }
    Ok(())
}
