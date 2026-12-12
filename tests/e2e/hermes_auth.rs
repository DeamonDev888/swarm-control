//! Gestion complète et authentification Hermes via `swarm-control`.

use crate::harness::{Harness, fake_cli, start};
use crate::rpc::{call, ok};
use serde_json::{Value, json};
use std::process::Command;

fn cli(h: &Harness, args: &[&str]) -> (i32, String, String) {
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
        .env_remove("SWARM_WORKSPACE");
    let out = cmd.output().expect("lancement CLI");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn hermes_auth_et_cli_complet() {
    let h = start(&[]);

    // 1. Avant connexion : `hermes status --json` réussit (code 0, non authentifié) mais
    //    `auth status --runner hermes` retourne code 1. `doctor` signale `✗ auth hermes`.
    let (code, out, err) = cli(&h, &["hermes", "status", "--json"]);
    assert_eq!(code, 0, "{out}\n{err}");
    let status: Value = serde_json::from_str(&out).expect("JSON hermes status");
    assert_eq!(status["authenticated"], false);
    assert_eq!(status["binaryFound"], true);
    assert!(status["version"].as_str().is_some_and(|v| v.contains("v0.23.4")), "{status}");

    let (code, _, _) = cli(&h, &["auth", "status", "--runner", "hermes", "--json"]);
    assert_eq!(code, 1);

    let (code, out, err) = cli(&h, &["doctor"]);
    assert_eq!(code, 0, "{out}\n{err}");
    assert!(out.contains("✓ auth hermes") && out.contains("aucun profil Hermes"), "{out}");

    // 2. Connexion via `swarm-control hermes login anthropic` → écrit <HERMES_HOME>/auth.json.
    let (code, out, err) = cli(&h, &["hermes", "login", "anthropic"]);
    assert_eq!(code, 0, "{out}\n{err}");
    assert!(h.hermes_home.join("auth.json").is_file());

    // 3. `auth status --runner hermes --json` passe en code 0 sans exposer aucun secret.
    let (code, out, err) = cli(&h, &["auth", "status", "--runner", "hermes", "--json"]);
    assert_eq!(code, 0, "{out}\n{err}");
    let after: Value = serde_json::from_str(&out).expect("JSON auth status hermes");
    assert_eq!(after["authenticated"], true);
    assert_eq!(after["activeProvider"], "anthropic");
    assert!(!out.contains("fake-hermes-secret-token"), "le secret ne doit pas fuiter");

    let (code, out, err) = cli(&h, &["doctor"]);
    assert_eq!(code, 0, "{out}\n{err}");
    assert!(out.contains("✓ auth hermes"), "{out}");

    // 4. `create_agent` avec un modèle Anthropic bénéficie du partage depuis le profil par défaut :
    //    aucun warning de credential !
    let hera = ok(
        &h,
        "create_agent",
        json!({"name": "hera", "runner": "hermes", "model": "claude-sonnet-4", "prompt": "Tu es Hera."}),
    );
    assert!(hera.get("warnings").is_none(), "partage défaut doit éviter l'alerte : {hera}");

    // 5. `create_agent` avec un `provider` explicite (openrouter sans credential) avertit, puis
    //    `swarm-control hermes --agent orion auth add openrouter` configure ce profil.
    let orion = ok(
        &h,
        "create_agent",
        json!({
            "name": "orion",
            "runner": "hermes",
            "model": "custom-model",
            "provider": "openrouter",
            "prompt": "Tu es Orion."
        }),
    );
    assert!(
        orion["warnings"].to_string().contains("openrouter"),
        "avertissement attendu pour openrouter : {orion}"
    );
    let yaml = std::fs::read_to_string(h.hermes_home.join("profiles/orion/config.yaml")).unwrap();
    assert!(yaml.contains("provider: openrouter"), "{yaml}");

    let (code, out, err) = cli(&h, &["hermes", "--agent", "orion", "auth", "add", "openrouter"]);
    assert_eq!(code, 0, "{out}\n{err}");

    // 6. `agent_config(get)` expose `auth.json` avec le jeton masqué (`***`).
    let cfg = ok(&h, "agent_config", json!({"action": "get", "name": "orion", "runner": "hermes"}));
    let auth_txt = cfg["files"]["auth.json"].as_str().expect("auth.json présent dans agent_config");
    assert!(auth_txt.contains("openrouter"), "{auth_txt}");
    assert!(auth_txt.contains("***"), "{auth_txt}");
    assert!(!auth_txt.contains("fake-hermes-secret-token"), "{auth_txt}");

    // 7. `agent_config(set)` met à jour `provider` indépendamment.
    let updated = ok(
        &h,
        "agent_config",
        json!({"action": "set", "name": "orion", "runner": "hermes", "provider": "nous"}),
    );
    assert!(updated["changes"].to_string().contains("nous"), "{updated}");
    let yaml = std::fs::read_to_string(h.hermes_home.join("profiles/orion/config.yaml")).unwrap();
    assert!(yaml.contains("provider: nous"), "{yaml}");

    // 8. Passe-plat complet vers les commandes natives Hermes (`skills`, `fallback`, `portal`, `--help`).
    for args in [
        &["hermes", "--agent", "orion", "skills", "list"][..],
        &["hermes", "fallback", "list"][..],
        &["hermes", "portal"][..],
        &["hermes", "--help"][..],
    ] {
        let (code, out, err) = cli(&h, args);
        assert_eq!(code, 0, "{args:?}: {out}\n{err}");
    }

    // 9. `auth logout --runner hermes` déconnecte le home par défaut ; `doctor` signale alors
    //    `✗ auth hermes` car des profils Hermes existent.
    let (code, out, err) = cli(&h, &["auth", "logout", "--runner", "hermes", "--json"]);
    assert_eq!(code, 0, "{out}\n{err}");
    let (code, _, _) = cli(&h, &["auth", "status", "--runner", "hermes"]);
    assert_eq!(code, 1);
    let (code, out, err) = cli(&h, &["doctor"]);
    assert_eq!(code, 0, "{out}\n{err}");
    assert!(out.contains("✗ auth hermes"), "{out}");

    // 10. Antigravity gère `auth status` (depuis 0.7.10) : l'état vient de `agy usage`,
    //     ici le faux `agy` du harnais, qui répond → compte connecté.
    let (code, out, err) = cli(&h, &["auth", "status", "--runner", "antigravity"]);
    assert_eq!(code, 0, "{out}\n{err}");
    assert!(out.contains("compte agy"), "{out}");

    let (err_flag, _) = call(&h, "list_agents", json!({}));
    assert!(!err_flag);
}

#[test]
fn hermes_run_remplit_le_modele_et_reprend_session() {
    let h = start(&[]);
    ok(
        &h,
        "create_agent",
        json!({"name": "pythia", "runner": "hermes", "prompt": "Tu es Pythia.", "model": "glm-5.3-flash"}),
    );
    let reply =
        ok(&h, "run_agent", json!({"runner": "hermes", "agentName": "pythia", "prompt": "ping"}));
    assert_eq!(reply["model"], "glm-5.3-flash", "{reply}");
}
