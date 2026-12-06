//! Création d'un agent Claude : prompt, settings et fichier MCP.

use super::env::{account_env, copy_from, default_env, has_credentials};
use super::mcp::write_agent_mcp;
use crate::agents::files::io;
use crate::agents::mcp::mcp_server_names;
use crate::agents::paths::{claude_prompt_path, claude_settings_path};
use crate::agents::{CreateArgs, Created};
use crate::config;
use crate::store::write_json_atomic;
use serde_json::{Map, Value, json};
use std::path::Path;

const DEFAULT_MODEL: &str = "claude-sonnet-5-5";

#[derive(Clone, Copy, PartialEq, Eq)]
enum AuthMode {
    Auto,
    Account,
    Token,
}

impl AuthMode {
    fn parse(raw: Option<&str>) -> Result<Self, String> {
        match raw.map(str::trim).filter(|s| !s.is_empty()) {
            None | Some("auto") => Ok(AuthMode::Auto),
            Some("account") => Ok(AuthMode::Account),
            Some("token") => Ok(AuthMode::Token),
            Some(other) => {
                Err(format!("authMode invalide '{other}' (attendu : auto, account ou token)."))
            }
        }
    }
}

pub fn create(ws: &Path, args: &CreateArgs) -> Result<Created, String> {
    create_with_account_check(ws, args, super::auth::is_account_logged_in)
}

pub(crate) fn create_with_account_check(
    ws: &Path,
    args: &CreateArgs,
    is_account_logged_in: impl FnOnce() -> bool,
) -> Result<Created, String> {
    let mode = AuthMode::parse(args.auth_mode)?;
    let model = args
        .model
        .map(String::from)
        .or_else(|| config::var("ANTHROPIC_MODEL"))
        .unwrap_or_else(|| DEFAULT_MODEL.into());

    let mut servers = mcp_server_names(ws);
    let copied = match args.copy_env_from {
        Some(rel) => Some(copy_from(ws, rel)?),
        None => None,
    };

    let mut env = match mode {
        AuthMode::Account => account_env(&model, args.name),
        AuthMode::Auto | AuthMode::Token => default_env(&model, args.name),
    };
    let mut copied_auth_mode = None;
    if let Some(c) = copied {
        env.extend(c.env);
        servers = c.servers.unwrap_or(servers);
        copied_auth_mode = c.auth_mode;
    }
    env.insert("ANTHROPIC_MODEL".into(), json!(model));

    let mut warnings = Vec::new();
    let persisted_auth_mode: Option<&str> = match mode {
        AuthMode::Account => {
            strip_api_tokens(&mut env);
            if !is_account_logged_in() {
                warnings.push(
                    "Aucun compte Claude connecté détecté : connecte-toi avec `swarm-control auth login` (ou `claude auth login`) avant de lancer l'agent.".into(),
                );
            }
            Some("account")
        }
        AuthMode::Token => {
            if !has_credentials(&env) {
                return Err(missing_token_error());
            }
            Some("token")
        }
        AuthMode::Auto => {
            if copied_auth_mode.as_deref() == Some("account") {
                strip_api_tokens(&mut env);
                if !is_account_logged_in() {
                    warnings.push(
                        "Aucun compte Claude connecté détecté : connecte-toi avec `swarm-control auth login` (ou `claude auth login`) avant de lancer l'agent.".into(),
                    );
                }
                Some("account")
            } else if has_credentials(&env) {
                None
            } else if args.copy_env_from.is_none() && is_account_logged_in() {
                env = account_env(&model, args.name);
                Some("account")
            } else {
                return Err(missing_token_error());
            }
        }
    };

    let prompt_path = claude_prompt_path(ws, args.name);
    std::fs::create_dir_all(prompt_path.parent().expect("agents/ a un parent")).map_err(io)?;
    std::fs::write(&prompt_path, args.prompt).map_err(io)?;

    let mut settings = json!({
        "env": env,
        "enableAllProjectMcpServers": false,
        "enabledMcpjsonServers": servers,
        "agent": args.name,
        "runner": "claude",
    });
    if let Some(auth_mode) = persisted_auth_mode {
        settings["authMode"] = json!(auth_mode);
    }
    let config_path = claude_settings_path(ws, args.name);
    write_json_atomic(&config_path, &settings).map_err(io)?;
    write_agent_mcp(ws, args.name, &servers)?;
    Ok(Created { prompt_path, config_path, warnings })
}

fn strip_api_tokens(env: &mut Map<String, Value>) {
    env.remove("ANTHROPIC_AUTH_TOKEN");
    env.remove("ANTHROPIC_API_KEY");
    env.remove("CLAUDE_CODE_OAUTH_TOKEN");
}

fn missing_token_error() -> String {
    "MISSING_AUTH_TOKEN: aucun identifiant Claude trouvé — connecte ton compte avec \
     `swarm-control auth login` (ou `claude auth login`), définis ANTHROPIC_AUTH_TOKEN / \
     ANTHROPIC_API_KEY / CLAUDE_CODE_OAUTH_TOKEN, ou passe copyEnvFrom / authMode:\"account\"."
        .into()
}

#[cfg(test)]
mod tests {
    use super::{create, create_with_account_check};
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

    fn base_args<'a>(name: &'a str, prompt: &'a str) -> CreateArgs<'a> {
        CreateArgs {
            name,
            prompt,
            runner: Runner::Claude,
            model: None,
            copy_env_from: None,
            auth_mode: None,
            clone_from: None,
            provider: None,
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
                auth_mode: None,
                clone_from: None,
                provider: None,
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
                auth_mode: None,
                clone_from: None,
                provider: None,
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

        let err = create_with_account_check(
            &ws.0,
            &CreateArgs { copy_env_from: Some("vide.json"), ..base_args("sans_jeton", "p") },
            || false,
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
            let err =
                create(&ws.0, &CreateArgs { copy_env_from: Some(rel), ..base_args("err", "p") })
                    .err()
                    .expect("erreur attendue");
            assert!(err.contains(attendu), "{rel} : {err}");
        }
    }

    #[test]
    fn mode_auto_sans_jeton_cree_en_compte_si_connecte() {
        let ws = TempWs::new("auto-account");
        crate::config::init(Some(ws.0.clone()));
        if crate::agents::claude::token::detected_token_var().is_some() {
            return;
        }

        let created =
            create_with_account_check(&ws.0, &base_args("oauth_auto", "Tu es OAuth."), || true)
                .unwrap();
        assert!(created.warnings.is_empty(), "{:?}", created.warnings);
        let settings = read_json(&created.config_path).unwrap();
        assert_eq!(settings["authMode"], "account");
        assert!(settings["env"].get("ANTHROPIC_AUTH_TOKEN").is_none());
        assert!(settings["env"].get("ANTHROPIC_API_KEY").is_none());
    }

    #[test]
    fn mode_account_explicite_cree_avec_warning_si_deconnecte_et_sans_warning_si_connecte() {
        let ws = TempWs::new("explicit-account");
        crate::config::init(Some(ws.0.clone()));

        let disconnected = create_with_account_check(
            &ws.0,
            &CreateArgs { auth_mode: Some("account"), ..base_args("acc_off", "p") },
            || false,
        )
        .unwrap();
        assert_eq!(disconnected.warnings.len(), 1);
        assert!(disconnected.warnings[0].contains("swarm-control auth login"));
        let settings = read_json(&disconnected.config_path).unwrap();
        assert_eq!(settings["authMode"], "account");
        assert!(settings["env"].get("ANTHROPIC_AUTH_TOKEN").is_none());

        let connected = create_with_account_check(
            &ws.0,
            &CreateArgs { auth_mode: Some("account"), ..base_args("acc_on", "p") },
            || true,
        )
        .unwrap();
        assert!(connected.warnings.is_empty(), "{:?}", connected.warnings);
    }

    #[test]
    fn mode_token_explicite_refuse_sans_jeton_meme_si_compte_connecte_et_invalide_refuse() {
        let ws = TempWs::new("explicit-token");
        crate::config::init(Some(ws.0.clone()));
        write_json_atomic(
            &ws.0.join("vide.json"),
            &json!({"env": {"ANTHROPIC_AUTH_TOKEN": "", "ANTHROPIC_API_KEY": ""}}),
        )
        .unwrap();

        let err = create_with_account_check(
            &ws.0,
            &CreateArgs {
                auth_mode: Some("token"),
                copy_env_from: Some("vide.json"),
                ..base_args("tok_only", "p")
            },
            || true,
        )
        .err()
        .expect("refus attendu");
        assert!(err.starts_with("MISSING_AUTH_TOKEN:"), "{err}");

        let err_bad = create_with_account_check(
            &ws.0,
            &CreateArgs { auth_mode: Some("oauth"), ..base_args("bad_mode", "p") },
            || true,
        )
        .err()
        .expect("authMode invalide");
        assert!(err_bad.contains("authMode invalide"), "{err_bad}");
    }
}
