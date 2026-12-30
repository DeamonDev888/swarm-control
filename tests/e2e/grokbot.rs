//! Cycle de vie, sessions, MCP, fallback 429, `copyEnvFrom` et résilience d'un agent Grokbot.

use crate::harness::{cli, start};
use crate::rpc::{call, lease_file, ok, session_of};
use serde_json::{Value, json};

#[test]
fn grokbot_agent_lifecycle_sessions_and_config() {
    let h = start(&[]);
    let created = ok(
        &h,
        "create_agent",
        json!({
            "name": "grokalpha",
            "runner": "grokbot",
            "prompt": "Tu es GrokAlpha.",
            "model": "grok-4"
        }),
    );
    assert_eq!(created["runner"], "grokbot");
    let profile = h.ws.join("agents").join("grokalpha").join(".grokbot");
    assert!(profile.join("agents/grokalpha.md").is_file());
    assert!(profile.join("settings_grokalpha.json").is_file());

    // Doublon refusé.
    let (dup_err, _) =
        call(&h, "create_agent", json!({"name": "grokalpha", "runner": "grokbot", "prompt": "x"}));
    assert!(dup_err);

    // Présent dans list_agents (avec details:true).
    let listed = ok(&h, "list_agents", json!({"details": true}));
    let agents = listed["agents"].as_array().unwrap();
    let alpha = agents.iter().find(|a| a["name"] == "grokalpha").expect("grokalpha listé");
    assert_eq!(alpha["runner"], "grokbot");
    assert_eq!(alpha["model"], "grok-4");

    // Premier run : persona injectée, session_id sauvegardé.
    let first = ok(
        &h,
        "run_agent",
        json!({"runner": "grokbot", "agentName": "grokalpha", "prompt": "bonjour"}),
    );
    let text = first["result"].as_str().unwrap();
    assert!(text.contains("Tu es GrokAlpha."), "{text}");
    assert!(text.contains("resumed:none"), "{text}");
    assert!(text.contains("model:grok-4"), "{text}");
    assert!(text.contains("agent:grokalpha"), "{text}");
    let sid = first["sessionId"].as_str().unwrap().to_string();
    assert_eq!(session_of(&h.ws, "grokbot", "grokalpha").as_deref(), Some(sid.as_str()));
    assert!(!lease_file(&h.ws, "grokbot", "grokalpha").exists());

    // Deuxième run : reprise via --resume sans réinjecter la persona.
    let second = ok(
        &h,
        "run_agent",
        json!({"runner": "grokbot", "agentName": "grokalpha", "prompt": "encore"}),
    );
    let text2 = second["result"].as_str().unwrap();
    assert!(text2.contains(&format!("resumed:{sid}")), "{text2}");
    assert!(!text2.contains("Tu es GrokAlpha."), "{text2}");
    assert_eq!(second["sessionId"], sid.as_str());

    // autoResume:false → nouvelle session avec persona réinjectée.
    let fresh = ok(
        &h,
        "run_agent",
        json!({
            "runner": "grokbot",
            "agentName": "grokalpha",
            "prompt": "neuf!",
            "autoResume": false
        }),
    );
    assert!(fresh["result"].as_str().unwrap().contains("resumed:none"));
    assert!(fresh["result"].as_str().unwrap().contains("Tu es GrokAlpha."));
    assert_ne!(fresh["sessionId"], sid.as_str());

    // agent_config set/get : modèle, MCP et secrets masqués.
    ok(
        &h,
        "agent_config",
        json!({
            "action": "set",
            "name": "grokalpha",
            "model": "grok-4-fast",
            "mcpServers": ["db"],
            "env": {"XAI_API_KEY": "xai-secret-12345"}
        }),
    );
    let cfg = ok(&h, "agent_config", json!({"action": "get", "name": "grokalpha"}));
    let settings_str = cfg["files"]["settings.json"].as_str().unwrap();
    assert!(settings_str.contains("grok-4-fast"), "{settings_str}");
    assert!(!settings_str.contains("xai-secret-12345"), "secret non masqué");
    assert!(cfg["files"][".mcp.json"].as_str().unwrap().contains("\"db\""));

    // Réécriture directe de skill.md + rejet JSON invalide / fichier non supporté.
    ok(
        &h,
        "agent_config",
        json!({
            "action": "set",
            "name": "grokalpha",
            "file": "skill.md",
            "content": "Toujours répondre en JSON."
        }),
    );
    let with_skill = ok(
        &h,
        "run_agent",
        json!({
            "runner": "grokbot",
            "agentName": "grokalpha",
            "prompt": "test skill",
            "autoResume": false
        }),
    );
    assert!(with_skill["result"].as_str().unwrap().contains("Toujours répondre en JSON."));

    let (bad_json, _) = call(
        &h,
        "agent_config",
        json!({"action": "set", "name": "grokalpha", "file": "settings.json", "content": "{invalide"}),
    );
    assert!(bad_json);

    // Suppression propre.
    ok(&h, "delete_agent", json!({"name": "grokalpha"}));
    assert!(!profile.join("agents/grokalpha.md").exists());
    assert!(!profile.join("settings_grokalpha.json").exists());
    assert!(!profile.join("agents/grokalpha_skill.md").exists());
}

#[test]
fn grokbot_dead_session_retries_once() {
    let h = start(&[]);
    ok(
        &h,
        "create_agent",
        json!({"name": "gbphoenix", "runner": "grokbot", "prompt": "Tu es Phoenix."}),
    );
    let first = ok(
        &h,
        "run_agent",
        json!({"runner": "grokbot", "agentName": "gbphoenix", "prompt": "tour1"}),
    );
    let old_sid = first["sessionId"].as_str().unwrap().to_string();

    // DEADSESSION échoue sur reprise → relance à neuf une seule fois.
    let retry = ok(
        &h,
        "run_agent",
        json!({"runner": "grokbot", "agentName": "gbphoenix", "prompt": "DEADSESSION"}),
    );
    assert!(retry["error"].is_null(), "{retry}");
    assert!(retry["result"].as_str().unwrap().contains("resumed:none"));
    assert_ne!(retry["sessionId"].as_str().unwrap(), old_sid);
}

#[test]
fn grokbot_exhaustion_rotates_through_multiple_fallbacks() {
    let h = start(&[]);
    ok(
        &h,
        "create_agent",
        json!({
            "name": "gbrot",
            "runner": "grokbot",
            "prompt": "Tu es GbRot.",
            "model": "grok-primary"
        }),
    );
    ok(
        &h,
        "agent_config",
        json!({
            "action": "set",
            "name": "gbrot",
            "env": {
                "GROKBOT_FALLBACK_MODELS": "grok-secondary, grok-4-fast"
            }
        }),
    );

    // grok-primary (429) -> grok-secondary (429) -> grok-4-fast (OK).
    let rotated = ok(
        &h,
        "run_agent",
        json!({"runner": "grokbot", "agentName": "gbrot", "prompt": "GBEXHAUST ping"}),
    );
    assert!(rotated["error"].is_null(), "{rotated}");
    assert_eq!(rotated["model"], "grok-4-fast");
    assert!(rotated["result"].as_str().unwrap().contains("model:grok-4-fast"), "{rotated}");

    // Si tous les fallbacks sont épuisés, l'erreur remonte avec le conseil fallbackModels.
    ok(
        &h,
        "agent_config",
        json!({
            "action": "set",
            "name": "gbrot",
            "env": {"GROKBOT_FALLBACK_MODELS": "grok-secondary"}
        }),
    );
    let (err, msg) = call(
        &h,
        "run_agent",
        json!({"runner": "grokbot", "agentName": "gbrot", "prompt": "GBEXHAUST all"}),
    );
    let msg = msg.to_string();
    assert!(err && msg.contains("GROKBOT_ERROR") && msg.contains("fallbackModels"), "{msg}");
}

#[test]
fn grokbot_error_envelope_and_copy_env_from() {
    let h = start(&[]);
    ok(
        &h,
        "create_agent",
        json!({
            "name": "gbsource",
            "runner": "grokbot",
            "prompt": "Source.",
            "model": "grok-4"
        }),
    );
    ok(
        &h,
        "agent_config",
        json!({
            "action": "set",
            "name": "gbsource",
            "env": {"GROKBOT_FALLBACK_MODELS": "grok-4-fast"}
        }),
    );
    ok(
        &h,
        "agent_config",
        json!({
            "action": "set",
            "name": "gbsource",
            "file": "skill.md",
            "content": "Skill hérité."
        }),
    );

    // Erreur explicite avec indice XAI_API_KEY.
    let (err, msg) = call(
        &h,
        "run_agent",
        json!({"runner": "grokbot", "agentName": "gbsource", "prompt": "GBFAIL"}),
    );
    let msg = msg.to_string();
    assert!(err && msg.contains("GROKBOT_ERROR") && msg.contains("XAI_API_KEY"), "{msg}");

    // Création par copie depuis gbsource : modèle, fallbacks et skill.md suivent.
    ok(
        &h,
        "create_agent",
        json!({
            "name": "gbclone",
            "runner": "grokbot",
            "prompt": "Clone.",
            "copyEnvFrom": "gbsource"
        }),
    );
    let run = ok(
        &h,
        "run_agent",
        json!({"runner": "grokbot", "agentName": "gbclone", "prompt": "hello"}),
    );
    let text = run["result"].as_str().unwrap();
    assert!(text.contains("Clone."), "{text}");
    assert!(text.contains("Skill hérité."), "{text}");
    assert!(text.contains("model:grok-4"), "{text}");
}

#[test]
fn grokbot_anonymous_and_parallel_tasks() {
    let h = start(&[]);
    let anon = ok(
        &h,
        "run_agent",
        json!({"runner": "grokbot", "prompt": "jetable", "model": "grok-4-fast"}),
    );
    let text = anon["result"].as_str().unwrap();
    assert!(text.contains("jetable") && text.contains("model:grok-4-fast"), "{text}");

    ok(
        &h,
        "create_agent",
        json!({"name": "gbpar", "runner": "grokbot", "prompt": "Par.", "model": "grok-4"}),
    );
    let batch = ok(
        &h,
        "run_agent",
        json!({
            "tasks": [
                {"runner": "grokbot", "agentName": "gbpar", "prompt": "tâche 1"},
                {"runner": "grokbot", "prompt": "tâche 2", "model": "grok-4-fast"}
            ]
        }),
    );
    assert_eq!(batch["completed"], 2, "{batch}");
    assert_eq!(batch["failed"], 0, "{batch}");
}

#[test]
fn grokbot_mode_mcp_config_and_json_schema_forwarded() {
    let h = start(&[]);
    ok(
        &h,
        "create_agent",
        json!({
            "name": "gbflags",
            "runner": "grokbot",
            "prompt": "Tu es GbFlags.",
            "model": "grok-4"
        }),
    );
    ok(
        &h,
        "agent_config",
        json!({
            "action": "set",
            "name": "gbflags",
            "mode": "plan",
            "mcpServers": ["db"],
            "env": {"GROKBOT_JSON_SCHEMA": "{\"type\":\"object\"}"}
        }),
    );

    let res = ok(
        &h,
        "run_agent",
        json!({"runner": "grokbot", "agentName": "gbflags", "prompt": "vérifie les drapeaux"}),
    );
    let text = res["result"].as_str().unwrap();
    assert!(text.contains("|mode:plan"), "{text}");
    assert!(text.contains("|mcp:") && text.contains(".mcp.gbflags.json"), "{text}");
    assert!(text.contains("|schema:{\"type\":\"object\"}"), "{text}");
}

#[test]
fn grokbot_models_doctor_and_auth_cli_and_mcp() {
    let h = start(&[]);
    std::fs::write(h.ws.join(".env"), "XAI_API_KEY=xai-test-key-999\n").unwrap();

    // MCP : list_agents { models: true, runner: "grokbot" }
    let mcp_all = ok(&h, "list_agents", json!({"models": true, "runner": "grokbot"}));
    assert_eq!(mcp_all["runner"], "grokbot");
    assert_eq!(mcp_all["source"], "cli");
    assert_eq!(mcp_all["count"], 2, "{mcp_all}");

    // MCP : list_agents { models: true, runner: "grokbot", free: true }
    let mcp_free =
        ok(&h, "list_agents", json!({"models": true, "runner": "grokbot", "free": true}));
    assert_eq!(mcp_free["count"], 1, "{mcp_free}");
    assert_eq!(mcp_free["models"][0]["id"], "grok-4-free");

    // CLI : swarm-control grokbot models --free --json
    let (code, stdout, stderr) = cli(&h, &["grokbot", "models", "--free", "--json"]);
    assert_eq!(code, 0, "stderr={stderr}");
    let doc: Value = serde_json::from_str(&stdout).expect("json valide");
    assert_eq!(doc["runner"], "grokbot");
    assert_eq!(doc["count"], 1, "{doc}");
    assert_eq!(doc["models"][0]["id"], "grok-4-free");

    // CLI : swarm-control grokbot doctor --json
    let (dcode, dstdout, dstderr) = cli(&h, &["grokbot", "doctor", "--json"]);
    assert_eq!(dcode, 0, "stderr={dstderr}");
    let ddoc: Value = serde_json::from_str(&dstdout).expect("json valide");
    assert_eq!(ddoc["runner"], "grokbot");
    assert_eq!(ddoc["installed"], true);
    assert_eq!(ddoc["authenticated"], true);
    assert_eq!(ddoc["apiKeyVar"], "XAI_API_KEY");

    // CLI : swarm-control auth status --runner grokbot --json
    let (acode, astdout, astderr) = cli(&h, &["auth", "status", "--runner", "grokbot", "--json"]);
    assert_eq!(acode, 0, "stderr={astderr}");
    let adoc: Value = serde_json::from_str(&astdout).expect("json valide");
    assert_eq!(adoc["runner"], "grokbot");
    assert_eq!(adoc["authenticated"], true);
    assert_eq!(adoc["source"], "api_key");

    // CLI : swarm-control harness status / install --dry-run / update --dry-run
    let (hcode, hstdout, hstderr) = cli(&h, &["harness", "status", "--json"]);
    assert_eq!(hcode, 0, "stderr={hstderr}");
    let hdoc: Value = serde_json::from_str(&hstdout).expect("json valide");
    assert_eq!(hdoc["count"], 6, "{hdoc}");
    assert!(
        hdoc["harnesses"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["runner"] == "grokbot" && x["autoInstallable"] == true),
        "{hdoc}"
    );

    let (icode, istdout, istderr) =
        cli(&h, &["harness", "install", "grokbot", "--dry-run", "--json"]);
    assert_eq!(icode, 0, "stderr={istderr}");
    let idoc: Value = serde_json::from_str(&istdout).expect("json valide");
    assert_eq!(idoc["runner"], "grokbot");
    assert_eq!(idoc["action"], "install");
    assert_eq!(idoc["dryRun"], true);
    assert_eq!(idoc["ok"], true);
    assert!(idoc["command"].as_str().unwrap().contains("grokbot@latest"), "{idoc}");

    let (ucode, ustdout, ustderr) =
        cli(&h, &["harness", "update", "grokbot", "--dry-run", "--json"]);
    assert_eq!(ucode, 0, "stderr={ustderr}");
    let udoc: Value = serde_json::from_str(&ustdout).expect("json valide");
    assert_eq!(udoc["action"], "update");
    assert_eq!(udoc["dryRun"], true);
    assert_eq!(udoc["ok"], true);
}

/// Paquet npm `grokbot` : son aide ne doit jamais passer pour la réponse de l'agent.
#[test]
fn grokbot_npm_package_is_called_with_ask() {
    let h = start(&[("FAKE_GROKBOT", "ask")]);
    ok(
        &h,
        "create_agent",
        json!({
            "name": "gbnpm",
            "runner": "grokbot",
            "prompt": "Tu es GbNpm.",
            "model": "grok-4"
        }),
    );
    // Chaque tour est indépendant : persona toujours présente, aucune session annoncée.
    for prompt in ["bonjour", "--encore"] {
        let run = ok(
            &h,
            "run_agent",
            json!({"runner": "grokbot", "agentName": "gbnpm", "prompt": prompt}),
        );
        let text = run["result"].as_str().unwrap();
        assert!(text.contains("Tu es GbNpm.") && text.contains(prompt), "{text}");
        assert!(text.ends_with("|args:--json --model grok-4"), "{text}");
        assert!(run["sessionId"].is_null(), "{run}");
    }
    assert!(session_of(&h.ws, "grokbot", "gbnpm").is_none());

    let (err, msg) = call(
        &h,
        "run_agent",
        json!({"runner": "grokbot", "agentName": "gbnpm", "prompt": "GBFAIL"}),
    );
    assert!(err && msg.to_string().contains("No accounts available"), "{msg}");
}
