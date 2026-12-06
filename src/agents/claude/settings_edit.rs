//! Édition de `settings_<nom>.json` : modèle, variables d'environnement, MCP.

use super::mcp::write_agent_mcp;
use crate::agents::Updates;
use crate::agents::files::io;
use crate::agents::mcp::mcp_server_names;
use crate::agents::paths::claude_settings_path;
use crate::store::{read_json, write_json_atomic};
use serde_json::{Map, Value, json};
use std::path::Path;

pub fn apply(ws: &Path, name: &str, up: &Updates, changes: &mut Vec<String>) -> Result<(), String> {
    let path = claude_settings_path(ws, name);
    let mut settings = read_json(&path)
        .filter(Value::is_object)
        .ok_or_else(|| format!("settings_{name}.json introuvable ou invalide."))?;

    let env = env_object(&mut settings);
    if let Some(model) = &up.model {
        set_model(env, model, changes);
    }
    if let Some(extra) = &up.env {
        merge_env(env, extra, changes);
    }
    if let Some(auth_mode) = &up.auth_mode {
        apply_auth_mode(&mut settings, auth_mode, changes)?;
    }
    if let Some(servers) = &up.mcp_servers {
        settings["enabledMcpjsonServers"] = json!(servers);
        write_agent_mcp(ws, name, servers)?;
        note_servers(ws, servers, changes);
    }
    write_json_atomic(&path, &settings).map_err(io)
}

fn apply_auth_mode(
    settings: &mut Value,
    raw: &str,
    changes: &mut Vec<String>,
) -> Result<(), String> {
    match raw.trim() {
        "account" => {
            settings["authMode"] = json!("account");
            if let Some(env) = settings.get_mut("env").and_then(Value::as_object_mut) {
                env.remove("ANTHROPIC_AUTH_TOKEN");
                env.remove("ANTHROPIC_API_KEY");
                env.remove("CLAUDE_CODE_OAUTH_TOKEN");
            }
            changes.push("Auth : compte Claude (account)".into());
            Ok(())
        }
        "token" => {
            settings["authMode"] = json!("token");
            changes.push("Auth : jeton (token)".into());
            Ok(())
        }
        "auto" => {
            if let Some(obj) = settings.as_object_mut() {
                obj.remove("authMode");
            }
            changes.push("Auth : automatique (auto)".into());
            Ok(())
        }
        other => Err(format!("authMode invalide '{other}' (attendu : auto, account ou token).")),
    }
}

/// L'objet `env` des settings (créé s'il manque ou s'il n'est pas un objet).
fn env_object(settings: &mut Value) -> &mut Map<String, Value> {
    let env =
        settings.as_object_mut().expect("objet vérifié").entry("env").or_insert_with(|| json!({}));
    if !env.is_object() {
        *env = json!({});
    }
    env.as_object_mut().expect("objet vérifié")
}

fn set_model(env: &mut Map<String, Value>, model: &str, changes: &mut Vec<String>) {
    let old = env.get("ANTHROPIC_MODEL").and_then(Value::as_str).unwrap_or("(aucun)").to_string();
    env.insert("ANTHROPIC_MODEL".into(), json!(model));
    changes.push(format!("Modèle : {old} → {model}"));
}

fn merge_env(env: &mut Map<String, Value>, extra: &Map<String, Value>, changes: &mut Vec<String>) {
    for (k, v) in extra {
        env.insert(k.clone(), v.clone());
        let shown = if v.as_str().is_some_and(str::is_empty) { "(vide)" } else { "***" };
        changes.push(format!("Env '{k}' → {shown}"));
    }
}

/// Compte rendu des serveurs MCP, avec alerte pour ceux absents de `.mcp.json`.
fn note_servers(ws: &Path, servers: &[String], changes: &mut Vec<String>) {
    let known = mcp_server_names(ws);
    let unknown: Vec<&str> =
        servers.iter().filter(|s| !known.contains(s)).map(String::as_str).collect();
    if !unknown.is_empty() && !known.is_empty() {
        changes.push(format!(
            "ATTENTION: serveurs absents de .mcp.json: {} (valides: {})",
            unknown.join(", "),
            known.join(", ")
        ));
    }
    changes.push(format!("Serveurs MCP → [{}]", servers.join(", ")));
}

#[cfg(test)]
mod tests {
    use super::apply;
    use crate::agents::Updates;
    use crate::agents::paths::claude_settings_path;
    use serde_json::{Value, json};
    use std::path::PathBuf;

    fn ws(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "swarm-settings-{tag}-{}-{}",
            std::process::id(),
            crate::store::now_ms()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn poser(ws: &std::path::Path, name: &str, settings: &Value) -> PathBuf {
        let path = claude_settings_path(ws, name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, settings.to_string()).unwrap();
        path
    }

    fn lire(path: &std::path::Path) -> Value {
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    fn rien() -> Updates {
        Updates::default()
    }

    #[test]
    fn le_modele_change_et_l_ancien_est_rapporte() {
        let ws = ws("modele");
        let path = poser(&ws, "alice", &json!({"env": {"ANTHROPIC_MODEL": "ancien"}}));
        let mut changes = Vec::new();
        let up = Updates { model: Some("nouveau".into()), ..rien() };
        apply(&ws, "alice", &up, &mut changes).unwrap();
        assert_eq!(lire(&path)["env"]["ANTHROPIC_MODEL"], "nouveau");
        assert_eq!(changes, ["Modèle : ancien → nouveau"]);
        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn sans_modele_precedent_le_compte_rendu_dit_aucun() {
        let ws = ws("sans-modele");
        poser(&ws, "alice", &json!({}));
        let mut changes = Vec::new();
        let up = Updates { model: Some("m".into()), ..rien() };
        apply(&ws, "alice", &up, &mut changes).unwrap();
        assert_eq!(changes, ["Modèle : (aucun) → m"]);
        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn les_variables_sont_fusionnees_et_leurs_valeurs_ne_sont_jamais_rapportees() {
        let ws = ws("env");
        let path = poser(&ws, "alice", &json!({"env": {"GARDEE": "1"}}));
        let mut changes = Vec::new();
        let extra = json!({"SECRET": "abc123", "VIDE": ""});
        let up = Updates { env: extra.as_object().cloned(), ..rien() };
        apply(&ws, "alice", &up, &mut changes).unwrap();
        let env = &lire(&path)["env"];
        assert_eq!((env["GARDEE"].as_str(), env["SECRET"].as_str()), (Some("1"), Some("abc123")));
        assert!(changes.iter().all(|c| !c.contains("abc123")), "{changes:?}");
        assert!(changes.contains(&"Env 'SECRET' → ***".to_string()), "{changes:?}");
        assert!(changes.contains(&"Env 'VIDE' → (vide)".to_string()), "{changes:?}");
        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn un_env_qui_n_est_pas_un_objet_est_remplace() {
        let ws = ws("env-faux");
        let path = poser(&ws, "alice", &json!({"env": "pas un objet"}));
        let up = Updates { model: Some("m".into()), ..rien() };
        apply(&ws, "alice", &up, &mut Vec::new()).unwrap();
        assert_eq!(lire(&path)["env"]["ANTHROPIC_MODEL"], "m");
        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn des_settings_absents_ou_invalides_sont_une_erreur_claire() {
        let ws = ws("absents");
        let err = apply(&ws, "fantome", &rien(), &mut Vec::new()).unwrap_err();
        assert!(err.contains("settings_fantome.json introuvable ou invalide"), "{err}");
        let path = claude_settings_path(&ws, "casse");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "[1, 2]").unwrap();
        let err = apply(&ws, "casse", &rien(), &mut Vec::new()).unwrap_err();
        assert!(err.contains("introuvable ou invalide"), "{err}");
        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn des_serveurs_mcp_inconnus_sont_signales_quand_mcp_json_existe() {
        let ws = ws("mcp");
        std::fs::write(ws.join(".mcp.json"), r#"{"mcpServers":{"memoire":{"url":"http://x"}}}"#)
            .unwrap();
        let path = poser(&ws, "alice", &json!({}));
        let mut changes = Vec::new();
        let up = Updates { mcp_servers: Some(vec!["memoire".into(), "fantome".into()]), ..rien() };
        apply(&ws, "alice", &up, &mut changes).unwrap();
        assert_eq!(lire(&path)["enabledMcpjsonServers"], json!(["memoire", "fantome"]));
        assert!(
            changes.iter().any(|c| c.starts_with("ATTENTION") && c.contains("fantome")),
            "{changes:?}"
        );
        assert!(changes.contains(&"Serveurs MCP → [memoire, fantome]".to_string()), "{changes:?}");
        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn auth_mode_bascule_account_token_et_auto_et_nettoie_les_jetons() {
        let ws = ws("auth-mode");
        let path = poser(
            &ws,
            "alice",
            &json!({"env": {"ANTHROPIC_AUTH_TOKEN": "tok", "ANTHROPIC_API_KEY": "key", "KEEP": "1"}}),
        );
        let mut changes = Vec::new();
        let up = Updates { auth_mode: Some("account".into()), ..rien() };
        apply(&ws, "alice", &up, &mut changes).unwrap();
        let saved = lire(&path);
        assert_eq!(saved["authMode"], "account");
        assert!(saved["env"].get("ANTHROPIC_AUTH_TOKEN").is_none());
        assert!(saved["env"].get("ANTHROPIC_API_KEY").is_none());
        assert_eq!(saved["env"]["KEEP"], "1");
        assert!(changes.contains(&"Auth : compte Claude (account)".to_string()));

        changes.clear();
        apply(&ws, "alice", &Updates { auth_mode: Some("token".into()), ..rien() }, &mut changes)
            .unwrap();
        assert_eq!(lire(&path)["authMode"], "token");

        changes.clear();
        apply(&ws, "alice", &Updates { auth_mode: Some("auto".into()), ..rien() }, &mut changes)
            .unwrap();
        assert!(lire(&path).get("authMode").is_none());

        let err = apply(
            &ws,
            "alice",
            &Updates { auth_mode: Some("nope".into()), ..rien() },
            &mut changes,
        )
        .unwrap_err();
        assert!(err.contains("authMode invalide"), "{err}");
        let _ = std::fs::remove_dir_all(&ws);
    }
}
