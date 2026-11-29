//! Création d'un agent Claude : prompt, settings et fichier MCP.

use super::env::{copy_from, default_env, has_credentials};
use super::mcp::write_agent_mcp;
use crate::agents::files::io;
use crate::agents::mcp::mcp_server_names;
use crate::agents::paths::{claude_prompt_path, claude_settings_path};
use crate::agents::{CreateArgs, Created};
use crate::config;
use crate::store::write_json_atomic;
use serde_json::json;
use std::path::Path;

const DEFAULT_MODEL: &str = "claude-sonnet-5-5";

pub fn create(ws: &Path, args: &CreateArgs) -> Result<Created, String> {
    let model = args
        .model
        .map(String::from)
        .or_else(|| config::var("ANTHROPIC_MODEL"))
        .unwrap_or_else(|| DEFAULT_MODEL.into());

    let mut env = default_env(&model, args.name);
    let mut servers = mcp_server_names(ws);
    if let Some(rel) = args.copy_env_from {
        let copied = copy_from(ws, rel)?;
        env.extend(copied.env);
        servers = copied.servers.unwrap_or(servers);
    }
    env.insert("ANTHROPIC_MODEL".into(), json!(model));

    // Sans jeton, l'agent ne pourrait pas s'authentifier : on refuse plutôt
    // que de créer un agent inutilisable.
    if !has_credentials(&env) {
        return Err("MISSING_AUTH_TOKEN: ANTHROPIC_AUTH_TOKEN (ou ANTHROPIC_AUTH_TOKEN_<N>) absent \
                    de l'environnement et des .env — ou passe copyEnvFrom vers un settings existant."
            .into());
    }

    let prompt_path = claude_prompt_path(ws, args.name);
    std::fs::create_dir_all(prompt_path.parent().expect("agents/ a un parent")).map_err(io)?;
    std::fs::write(&prompt_path, args.prompt).map_err(io)?;

    let settings = json!({
        "env": env,
        "enableAllProjectMcpServers": false,
        "enabledMcpjsonServers": servers,
        "agent": args.name,
        "runner": "claude",
    });
    let config_path = claude_settings_path(ws, args.name);
    write_json_atomic(&config_path, &settings).map_err(io)?;
    write_agent_mcp(ws, args.name, &servers)?;
    Ok(Created { prompt_path, config_path, warnings: Vec::new() })
}

#[cfg(test)]
mod tests {
    use super::create;
    use crate::agents::paths::{claude_mcp_path, claude_prompt_path, claude_settings_path};
    use crate::agents::{CreateArgs, Runner};
    use crate::store::{read_json, write_json_atomic};
    use serde_json::json;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    static SEQ: AtomicU32 = AtomicU32::new(0);

    struct TempWs(PathBuf);

    impl TempWs {
        fn new(tag: &str) -> Self {
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir()
                .join(format!("swarm-claude-create-{tag}-{}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            TempWs(dir)
        }
    }

    impl Drop for TempWs {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn cree_prompt_settings_et_mcp_avec_copy_env_from() {
        let ws = TempWs::new("complet");
        crate::config::init(Some(ws.0.clone()));
        write_json_atomic(
            &ws.0.join(".mcp.json"),
            &json!({
                "mcpServers": {
                    "alpha": {"url": "http://127.0.0.1:4101/mcp"},
                    "beta": {"url": "http://127.0.0.1:4102/mcp"},
                }
            }),
        )
        .unwrap();
        write_json_atomic(
            &ws.0.join("source.json"),
            &json!({
                "env": {
                    "ANTHROPIC_AUTH_TOKEN": "jeton-factice-claude",
                    "ANTHROPIC_MODEL": "claude-haiku-4-5",
                    "EXTRA_VAR": "oui",
                },
                "enabledMcpjsonServers": ["alpha"],
            }),
        )
        .unwrap();

        let created = create(
            &ws.0,
            &CreateArgs {
                name: "bob",
                prompt: "Tu es Bob.",
                runner: Runner::Claude,
                model: Some("claude-opus-4-7"),
                copy_env_from: Some("source.json"),
                clone_from: None,
            },
        )
        .unwrap();

        assert!(created.warnings.is_empty());
        assert_eq!(created.prompt_path, claude_prompt_path(&ws.0, "bob"));
        assert_eq!(created.config_path, claude_settings_path(&ws.0, "bob"));
        assert_eq!(std::fs::read_to_string(&created.prompt_path).unwrap(), "Tu es Bob.");

        let settings = read_json(&created.config_path).unwrap();
        assert_eq!(settings["agent"], "bob");
        assert_eq!(settings["runner"], "claude");
        assert_eq!(settings["enableAllProjectMcpServers"], false);
        assert_eq!(settings["enabledMcpjsonServers"], json!(["alpha"]));
        assert_eq!(settings["env"]["ANTHROPIC_MODEL"], "claude-opus-4-7");
        assert_eq!(settings["env"]["ANTHROPIC_AUTH_TOKEN"], "jeton-factice-claude");
        assert_eq!(settings["env"]["EXTRA_VAR"], "oui");
        assert_eq!(settings["env"]["agent"], "bob");

        let mcp = read_json(&claude_mcp_path(&ws.0, "bob")).unwrap();
        assert!(mcp["mcpServers"].get("alpha").is_some());
        assert!(mcp["mcpServers"].get("beta").is_none());
    }

    #[test]
    fn copy_env_from_sans_liste_mcp_reprend_tous_les_serveurs_et_accepte_api_key() {
        let ws = TempWs::new("apikey");
        crate::config::init(Some(ws.0.clone()));
        write_json_atomic(
            &ws.0.join(".mcp.json"),
            &json!({
                "mcpServers": {
                    "s1": {"url": "http://127.0.0.1:4103/mcp"},
                    "s2": {"command": "node", "args": ["srv.js"]},
                }
            }),
        )
        .unwrap();
        write_json_atomic(
            &ws.0.join("src.json"),
            &json!({"env": {"ANTHROPIC_API_KEY": "cle-api-factice"}}),
        )
        .unwrap();

        let created = create(
            &ws.0,
            &CreateArgs {
                name: "claire",
                prompt: "Tu es Claire.",
                runner: Runner::Claude,
                model: None,
                copy_env_from: Some("src.json"),
                clone_from: None,
            },
        )
        .unwrap();

        let settings = read_json(&created.config_path).unwrap();
        let model = settings["env"]["ANTHROPIC_MODEL"].as_str().unwrap();
        assert!(!model.is_empty());
        let listed: Vec<&str> = settings["enabledMcpjsonServers"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| v.as_str())
            .collect();
        assert!(listed.contains(&"s1") && listed.contains(&"s2"), "{listed:?}");

        let mcp = read_json(&claude_mcp_path(&ws.0, "claire")).unwrap();
        assert!(mcp["mcpServers"].get("s1").is_some());
        assert!(mcp["mcpServers"].get("s2").is_some());
    }

    #[test]
    fn sans_jeton_creation_refusee_sans_ecrire_sur_disque() {
        let ws = TempWs::new("sans-jeton");
        crate::config::init(Some(ws.0.clone()));
        write_json_atomic(
            &ws.0.join("vide.json"),
            &json!({"env": {"ANTHROPIC_AUTH_TOKEN": "", "ANTHROPIC_API_KEY": ""}}),
        )
        .unwrap();

        let err = create(
            &ws.0,
            &CreateArgs {
                name: "sans_jeton",
                prompt: "p",
                runner: Runner::Claude,
                model: None,
                copy_env_from: Some("vide.json"),
                clone_from: None,
            },
        )
        .err()
        .expect("refus attendu");

        assert!(err.starts_with("MISSING_AUTH_TOKEN:"), "{err}");
        assert!(!claude_prompt_path(&ws.0, "sans_jeton").exists());
        assert!(!claude_settings_path(&ws.0, "sans_jeton").exists());
    }

    #[test]
    fn copy_env_from_absent_invalide_ou_hors_workspace_echoue() {
        let ws = TempWs::new("copy-err");
        crate::config::init(Some(ws.0.clone()));
        std::fs::write(ws.0.join("casse.json"), "{invalide").unwrap();

        for (rel, attendu) in [
            ("absent.json", "copyEnvFrom illisible"),
            ("casse.json", "copyEnvFrom n'est pas du JSON valide"),
            ("../dehors.json", "copyEnvFrom sort du workspace"),
        ] {
            let err = create(
                &ws.0,
                &CreateArgs {
                    name: "err",
                    prompt: "p",
                    runner: Runner::Claude,
                    model: None,
                    copy_env_from: Some(rel),
                    clone_from: None,
                },
            )
            .err()
            .expect("erreur attendue");
            assert!(err.contains(attendu), "{rel} : {err}");
        }
    }
}
