//! Modification d'un agent autoclaw : persona, définition (`settings.json`), modèle et
//! fournisseur (appliqués au moteur headless de l'agent).

use super::{engine, settings};
use crate::agents::Updates;
use crate::agents::paths::{autoclaw_data_dir, autoclaw_prompt_path, autoclaw_settings_path};
use crate::store::{read_existing, read_json, write_json_atomic};
use serde_json::Value;
use std::path::Path;

pub fn apply(ws: &Path, name: &str, up: &Updates, changes: &mut Vec<String>) -> Result<(), String> {
    let mut model = None;
    let mut provider = None;
    if let Some((file, content)) = &up.file {
        match file.as_str() {
            "prompt.md" => write_prompt(ws, name, content, changes)?,
            "settings.json" => {
                let v: Value = serde_json::from_str(content)
                    .map_err(|e| format!("settings.json invalide : {e}"))?;
                if v.get("runner").and_then(Value::as_str) != Some("autoclaw") {
                    return Err(
                        "settings.json d'un agent autoclaw : champ runner = \"autoclaw\" attendu."
                            .into(),
                    );
                }
                write_json_atomic(&autoclaw_settings_path(ws, name), &v)
                    .map_err(|e| e.to_string())?;
                changes.push("settings.json réécrit".into());
            }
            other => return Err(format!("fichier '{other}' inconnu pour un agent autoclaw")),
        }
    }
    if let Some(prompt) = &up.prompt {
        write_prompt(ws, name, prompt, changes)?;
    }
    if let Some(m) = &up.model {
        let path = autoclaw_settings_path(ws, name);
        let mut doc = read_existing(&path)?.unwrap_or_else(|| serde_json::json!({}));
        let old = doc.get("model").and_then(Value::as_str).unwrap_or("-").to_string();
        doc["model"] = Value::String(m.clone());
        write_json_atomic(&path, &doc).map_err(|e| e.to_string())?;
        changes.push(format!("Modèle : {old} → {m}"));
        model = Some(m.as_str());
    }
    if let Some(p) = &up.provider {
        let path = autoclaw_settings_path(ws, name);
        let mut doc = read_existing(&path)?.unwrap_or_else(|| serde_json::json!({}));
        doc["provider"] = Value::String(p.clone());
        write_json_atomic(&path, &doc).map_err(|e| e.to_string())?;
        changes.push(format!("Provider : {p}"));
        provider = Some(p.as_str());
    }
    if let Some(m) = &up.mode {
        let path = autoclaw_settings_path(ws, name);
        if !engine::MODES.contains(&m.as_str()) {
            return Err(format!("mode '{m}' inconnu ({})", engine::MODES.join(" | ")));
        }
        let mut doc = read_existing(&path)?.unwrap_or_else(|| serde_json::json!({}));
        let old = doc.get("mode").and_then(Value::as_str).unwrap_or("-").to_string();
        doc["mode"] = Value::String(m.clone());
        write_json_atomic(&path, &doc).map_err(|e| e.to_string())?;
        changes.push(format!("Mode : {old} → {m}"));
    }
    if model.is_some() || provider.is_some() {
        let effective_model = model.map(String::from).or_else(|| {
            let doc_model = read_json(&autoclaw_settings_path(ws, name))
                .and_then(|d| d.get("model").and_then(Value::as_str).map(String::from));
            doc_model.or_else(|| {
                settings::read_selection(&autoclaw_data_dir(ws, name)).map(|s| s.model_id)
            })
        });
        if effective_model.is_some() || model.is_some() {
            settings::apply_model(ws, name, effective_model.as_deref(), provider)?;
        }
    }
    if up.env.is_some() || up.mcp_servers.is_some() {
        changes.push(
            "Note : serveurs MCP et variables d'un agent autoclaw se règlent dans son dossier de données \
             (<données>/.zcode/cli/config.json) et le .env du workspace."
                .into(),
        );
    }
    Ok(())
}

fn write_prompt(
    ws: &Path,
    name: &str,
    prompt: &str,
    changes: &mut Vec<String>,
) -> Result<(), String> {
    let path = autoclaw_prompt_path(ws, name);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(&path, prompt).map_err(|e| e.to_string())?;
    changes.push("Prompt mis à jour".into());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::apply;
    use crate::agents::autoclaw::settings;
    use crate::agents::{
        CreateArgs, Runner, Updates, autoclaw_prompt_path, autoclaw_settings_path,
    };
    use serde_json::json;

    #[test]
    fn prompt_modele_et_provider_sont_appliques_et_les_fichiers_inconnus_refuses() {
        let ws = std::env::temp_dir().join(format!("swarm-autoclaw-update-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&ws);
        crate::agents::create(
            &ws,
            &CreateArgs {
                name: "maj",
                prompt: "init",
                runner: Runner::Autoclaw,
                model: Some("GLM-5.3"),
                copy_env_from: None,
                auth_mode: None,
                clone_from: None,
                provider: None,
            },
        )
        .unwrap();
        let mut changes = Vec::new();
        apply(&ws, "maj", &Updates::default(), &mut changes).unwrap();
        assert!(changes.is_empty(), "{changes:?}");
        apply(
            &ws,
            "maj",
            &Updates {
                prompt: Some("nouvelle persona".into()),
                model: Some("GLM-5.3-Flash".into()),
                provider: Some("bigmodel".into()),
                mcp_servers: Some(vec!["x".into()]),
                ..Default::default()
            },
            &mut changes,
        )
        .unwrap();
        assert!(changes.iter().any(|c| c.contains("GLM-5.3 → GLM-5.3-Flash")), "{changes:?}");
        assert!(
            changes.iter().any(|c| c.contains("mcpServers") || c.contains("serveurs MCP")),
            "{changes:?}"
        );
        assert_eq!(
            std::fs::read_to_string(autoclaw_prompt_path(&ws, "maj")).unwrap(),
            "nouvelle persona"
        );
        let doc = crate::store::read_json(&autoclaw_settings_path(&ws, "maj")).unwrap();
        assert_eq!(
            (doc["model"].as_str(), doc["provider"].as_str()),
            (Some("GLM-5.3-Flash"), Some("bigmodel"))
        );
        let sel = settings::read_selection(&settings::files(&ws, "maj").data_dir).unwrap();
        assert_eq!(sel.provider_id, "account:bigmodel-individual-coding-plan");
        // Fichier inconnu, puis settings.json sans le bon runner.
        let mut changes = Vec::new();
        assert!(
            apply(
                &ws,
                "maj",
                &Updates { file: Some((".mcp.json".into(), "{}".into())), ..Default::default() },
                &mut changes
            )
            .is_err()
        );
        assert!(
            apply(
                &ws,
                "maj",
                &Updates {
                    file: Some(("settings.json".into(), json!({"runner":"claude"}).to_string())),
                    ..Default::default()
                },
                &mut changes
            )
            .is_err()
        );
        apply(
            &ws,
            "maj",
            &Updates {
                file: Some((
                    "settings.json".into(),
                    json!({"runner":"autoclaw","profile":"autre"}).to_string(),
                )),
                ..Default::default()
            },
            &mut changes,
        )
        .unwrap();
        assert_eq!(
            crate::store::read_json(&autoclaw_settings_path(&ws, "maj")).unwrap()["profile"],
            "autre"
        );
        let _ = std::fs::remove_dir_all(&ws);
    }
}
