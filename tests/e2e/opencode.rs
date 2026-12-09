//! Cycle de vie, sessions, MCP et résilience d'un agent OpenCode (`opencode`).

use crate::harness::{cli, start};
use crate::rpc::{call, lease_file, ok, session_of};
use serde_json::{Value, json};

#[test]
fn opencode_agent_lifecycle_and_sessions() {
    let h = start(&[]);
    let created = ok(
        &h,
        "create_agent",
        json!({
            "name": "forge",
            "runner": "opencode",
            "prompt": "Tu es Forge.",
            "model": "anthropic/claude-sonnet-4-5"
        }),
    );
    assert_eq!(created["runner"], "opencode");
    let profile = h.ws.join("agents").join("forge").join(".opencode");
    assert!(profile.join("agents/forge.md").is_file());
    assert!(profile.join("settings_forge.json").is_file());

    // Doublon refusé.
    let (err, _) =
        call(&h, "create_agent", json!({"name": "forge", "runner": "opencode", "prompt": "x"}));
    assert!(err);

    // Présent dans list_agents (avec details:true pour le modèle).
    let listed = ok(&h, "list_agents", json!({"details": true}));
    let agents = listed["agents"].as_array().unwrap();
    let forge = agents.iter().find(|a| a["name"] == "forge").expect("forge listé");
    assert_eq!(forge["runner"], "opencode");
    assert_eq!(forge["model"], "anthropic/claude-sonnet-4-5");

    // Premier run : persona injectée, sessionID (ses_…) sauvegardé.
    let first = ok(
        &h,
        "run_agent",
        json!({"runner": "opencode", "agentName": "forge", "prompt": "bonjour"}),
    );
    let text = first["result"].as_str().unwrap();
    assert!(text.contains("Tu es Forge."), "{text}");
    assert!(text.contains("bonjour"), "{text}");
    assert!(text.contains("resumed:none"), "{text}");
    assert!(text.contains("model:anthropic/claude-sonnet-4-5"), "{text}");
    assert!(text.contains("agent:forge"), "{text}");
    let sid = first["sessionId"].as_str().unwrap().to_string();
    assert!(sid.starts_with("ses_"), "{sid}");
    assert_eq!(session_of(&h.ws, "opencode", "forge").as_deref(), Some(sid.as_str()));
    assert!(!lease_file(&h.ws, "opencode", "forge").exists());

    // Deuxième run : reprise via --session sans réinjecter la persona.
    let second = ok(
        &h,
        "run_agent",
        json!({"runner": "opencode", "agentName": "forge", "prompt": "encore"}),
    );
    let text2 = second["result"].as_str().unwrap();
    assert!(text2.contains(&format!("resumed:{sid}")), "{text2}");
    assert!(!text2.contains("Tu es Forge."), "{text2}");
    assert_eq!(second["sessionId"], sid.as_str());

    // autoResume:false → nouvelle session avec persona.
    let fresh = ok(
        &h,
        "run_agent",
        json!({"runner": "opencode", "agentName": "forge", "prompt": "neuf!", "autoResume": false}),
    );
    assert!(fresh["result"].as_str().unwrap().contains("resumed:none"));
    assert!(fresh["result"].as_str().unwrap().contains("Tu es Forge."));
    assert_ne!(fresh["sessionId"], sid.as_str());

    // agent_config set/get : modèle, MCP et secrets masqués.
    ok(
        &h,
        "agent_config",
        json!({
            "action": "set",
            "name": "forge",
            "model": "openai/gpt-5",
            "mcpServers": ["db"],
            "env": {"OPENAI_API_KEY": "sk-super-secret-123456"}
        }),
    );
    let cfg = ok(&h, "agent_config", json!({"action": "get", "name": "forge"}));
    let settings_str = cfg["files"]["settings.json"].as_str().unwrap();
    assert!(settings_str.contains("openai/gpt-5"), "{settings_str}");
    assert!(!settings_str.contains("sk-super-secret-123456"), "secret non masqué");
    assert!(cfg["files"][".mcp.json"].as_str().unwrap().contains("\"db\""));

    // Suppression propre.
    ok(&h, "delete_agent", json!({"name": "forge"}));
    assert!(!profile.join("agents/forge.md").exists());
    assert!(!profile.join("settings_forge.json").exists());
}

#[test]
fn opencode_dead_session_retries_once() {
    let h = start(&[]);
    ok(
        &h,
        "create_agent",
        json!({"name": "ocphoenix", "runner": "opencode", "prompt": "Tu es Phoenix."}),
    );
    let first = ok(
        &h,
        "run_agent",
        json!({"runner": "opencode", "agentName": "ocphoenix", "prompt": "tour1"}),
    );
    let old_sid = first["sessionId"].as_str().unwrap().to_string();

    // DEADSESSION échoue avec "Session not found" sur reprise → relance à neuf.
    let retry = ok(
        &h,
        "run_agent",
        json!({"runner": "opencode", "agentName": "ocphoenix", "prompt": "DEADSESSION"}),
    );
    assert!(retry["error"].is_null(), "{retry}");
    assert!(retry["result"].as_str().unwrap().contains("resumed:none"));
    assert_ne!(retry["sessionId"].as_str().unwrap(), old_sid);
}

#[test]
fn opencode_error_envelope_is_reported() {
    let h = start(&[]);
    ok(
        &h,
        "create_agent",
        json!({"name": "ocerr", "runner": "opencode", "prompt": "Tu es ErrBot."}),
    );
    let (err, msg) = call(
        &h,
        "run_agent",
        json!({"runner": "opencode", "agentName": "ocerr", "prompt": "OCFAIL"}),
    );
    let msg = msg.to_string();
    assert!(err && msg.contains("OPENCODE_ERROR") && msg.contains("bad/model"), "{msg}");
}

#[test]
fn opencode_exhaustion_rotates_to_fallback_model() {
    let h = start(&[]);
    ok(
        &h,
        "create_agent",
        json!({
            "name": "ocrot",
            "runner": "opencode",
            "prompt": "Tu es OcRot.",
            "model": "opencode/primary-free"
        }),
    );
    ok(
        &h,
        "agent_config",
        json!({
            "action": "set",
            "name": "ocrot",
            "env": {
                "OPENCODE_FALLBACK_MODELS": "opencode/fallback-free, opencode/second-free"
            }
        }),
    );
    let res = ok(
        &h,
        "run_agent",
        json!({"runner": "opencode", "agentName": "ocrot", "prompt": "OCEXHAUST ping"}),
    );
    assert!(res["error"].is_null(), "{res}");
    assert_eq!(res["model"], "opencode/fallback-free");
    assert!(res["result"].as_str().unwrap().contains("model:opencode/fallback-free"), "{res}");
}

#[test]
fn opencode_models_cli_and_mcp_filter_free_models() {
    let h = start(&[]);

    // MCP : list_agents { models: true, runner: "opencode", free: true }
    let mcp_free =
        ok(&h, "list_agents", json!({"models": true, "runner": "opencode", "free": true}));
    assert_eq!(mcp_free["runner"], "opencode");
    assert_eq!(mcp_free["freeOnly"], true);
    assert_eq!(mcp_free["count"], 1, "{mcp_free}");
    assert_eq!(mcp_free["models"][0]["id"], "opencode/big-pickle");

    // MCP : sans filtre free -> 2 modèles (gratuit + payant)
    let mcp_all = ok(&h, "list_agents", json!({"models": true, "runner": "opencode"}));
    assert_eq!(mcp_all["count"], 2, "{mcp_all}");

    // CLI : swarm-control opencode models --free --json
    let (code, stdout, stderr) = cli(&h, &["opencode", "models", "--free", "--json"]);
    assert_eq!(code, 0, "stderr={stderr}");
    let doc: Value = serde_json::from_str(&stdout).expect("json valide");
    assert_eq!(doc["count"], 1, "{doc}");
    assert_eq!(doc["models"][0]["id"], "opencode/big-pickle");

    // CLI : swarm-control opencode doctor --json
    let (dcode, dstdout, dstderr) = cli(&h, &["opencode", "doctor", "--json"]);
    assert_eq!(dcode, 0, "stderr={dstderr}");
    let ddoc: Value = serde_json::from_str(&dstdout).expect("json valide");
    assert_eq!(ddoc["runner"], "opencode");
    assert_eq!(ddoc["found"], true);
}
