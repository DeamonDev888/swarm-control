//! Authentification par compte Claude (`auth login | status | logout`, `authMode`).

use crate::harness::{Harness, fake_cli, start};
use crate::rpc::ok;
use serde_json::{Value, json};
use std::process::Command;

fn cli_without_token(h: &Harness, args: &[&str]) -> (i32, String, String) {
    let root = h.ws.parent().expect("root").to_path_buf();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_swarm-control"));
    cmd.arg("--workspace")
        .arg(&h.ws)
        .args(args)
        .env("USERPROFILE", &root)
        .env("HOME", &root)
        .env("TEMP", &root)
        .env("TMP", &root)
        .env("TMPDIR", &root)
        .env("HERMES_HOME", &h.hermes_home)
        .env("CLAUDE_BIN", fake_cli())
        .env("HERMES_BIN", fake_cli())
        .env("AGY_BIN", fake_cli())
        .env_remove("ANTHROPIC_AUTH_TOKEN")
        .env_remove("ANTHROPIC_API_KEY")
        .env_remove("CLAUDE_CODE_OAUTH_TOKEN")
        .env_remove("SWARM_WORKSPACE");
    let out = cmd.output().expect("lancement CLI");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn claude_account_login_status_logout_and_doctor() {
    let h = start(&[("ANTHROPIC_AUTH_TOKEN", "")]);

    // 1. Déconnecté et sans jeton → status rend code 1.
    let (code, out, err) = cli_without_token(&h, &["auth", "status", "--json"]);
    assert_eq!(code, 1, "out={out}\nerr={err}");
    let status: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(status["authenticated"], false);
    assert_eq!(status["loggedIn"], false);
    assert_eq!(status["source"], "none");

    // 2. Connexion interactive via fake_cli.
    let (code, out, err) = cli_without_token(&h, &["auth", "login", "--email", "dev@example.test"]);
    assert_eq!(code, 0, "out={out}\nerr={err}");
    assert!(out.contains("dev@example.test"), "{out}");

    // 3. Status après login → code 0, source=account.
    let (code, out, err) = cli_without_token(&h, &["auth", "status", "--json"]);
    assert_eq!(code, 0, "out={out}\nerr={err}");
    let status: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(status["authenticated"], true);
    assert_eq!(status["loggedIn"], true);
    assert_eq!(status["authMethod"], "claude.ai");
    assert_eq!(status["subscriptionType"], "max");
    assert_eq!(status["email"], "dev@example.test");
    assert_eq!(status["source"], "account");

    // 4. `doctor` remonte la ligne `auth claude`.
    let (code, doc_out, doc_err) = cli_without_token(&h, &["doctor"]);
    assert_eq!(code, 0, "out={doc_out}\nerr={doc_err}");
    assert!(
        doc_out.contains("auth claude") && doc_out.contains("compte Claude connecté"),
        "{doc_out}"
    );

    // 5. Déconnexion → repasse à déconnecté.
    let (code, out, err) = cli_without_token(&h, &["auth", "logout"]);
    assert_eq!(code, 0, "out={out}\nerr={err}");
    let (code, out, _) = cli_without_token(&h, &["auth", "status", "--json"]);
    assert_eq!(code, 1, "{out}");
    let status: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(status["loggedIn"], false);
}

#[test]
fn claude_account_agent_creation_isolation_and_config_switch() {
    // Serveur sans jeton d'env : seul le compte Claude connecté permet la création auto.
    let h = start(&[("ANTHROPIC_AUTH_TOKEN", "")]);

    // 1. Compte déconnecté + authMode:"account" explicite → créé avec warning.
    let warned = ok(
        &h,
        "create_agent",
        json!({"name": "acc_warn", "prompt": "Tu es Warn.", "authMode": "account"}),
    );
    let warnings = warned["warnings"].as_array().expect("warnings");
    assert!(!warnings.is_empty());
    assert!(warnings[0].as_str().unwrap().contains("swarm-control auth login"), "{warnings:?}");

    // 2. Connexion compte Claude, puis création sans jeton (mode auto).
    let (code, _, err) = cli_without_token(&h, &["auth", "login"]);
    assert_eq!(code, 0, "{err}");

    let created = ok(&h, "create_agent", json!({"name": "acc_auto", "prompt": "Tu es Auto."}));
    assert!(created.get("warnings").is_none(), "{created}");
    let settings_raw = std::fs::read_to_string(
        h.ws.join("agents").join("acc_auto").join(".claude").join("settings_acc_auto.json"),
    )
    .unwrap();
    let settings: Value = serde_json::from_str(&settings_raw).unwrap();
    assert_eq!(settings["authMode"], "account");
    assert!(settings["env"].get("ANTHROPIC_AUTH_TOKEN").is_none());

    // 3. Même avec ANTHROPIC_AUTH_TOKEN=primary-token dans l'env système du serveur,
    //    un agent `authMode:"account"` n'envoie pas de jeton API.
    let h_tok = start(&[]);
    let (code, _, err) = cli_without_token(&h_tok, &["auth", "login"]);
    assert_eq!(code, 0, "{err}");

    ok(
        &h_tok,
        "create_agent",
        json!({"name": "acc_isolated", "prompt": "Tu es Isolé.", "authMode": "account"}),
    );
    let run_acc = ok(
        &h_tok,
        "run_agent",
        json!({"runner": "claude", "agentName": "acc_isolated", "prompt": "bonjour"}),
    );
    let text = run_acc["result"].as_str().unwrap();
    assert!(text.ends_with("token:"), "{text}");
    assert!(!text.contains("primary-token"), "{text}");

    // 4. Un agent créé par jeton peut basculer en mode compte via agent_config(set).
    ok(
        &h_tok,
        "create_agent",
        json!({"name": "tok_then_acc", "prompt": "Tu es Tok.", "authMode": "token"}),
    );
    let switched = ok(
        &h_tok,
        "agent_config",
        json!({"action": "set", "name": "tok_then_acc", "authMode": "account"}),
    );
    assert!(switched["changes"].to_string().contains("account"), "{switched}");
    let run_switched = ok(
        &h_tok,
        "run_agent",
        json!({"runner": "claude", "agentName": "tok_then_acc", "prompt": "salut"}),
    );
    let switched_text = run_switched["result"].as_str().unwrap();
    assert!(switched_text.ends_with("token:"), "{switched_text}");
    assert!(!switched_text.contains("primary-token"), "{switched_text}");
}
