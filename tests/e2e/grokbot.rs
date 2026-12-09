//! Cycle de vie, sessions, MCP, fallback 429 et résilience d'un agent Grokbot (`grokbot`).

use crate::harness::start;
use crate::rpc::{call, lease_file, ok, session_of};
use serde_json::json;

#[test]
fn grokbot_agent_lifecycle_sessions_and_fallback() {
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

    // Premier run : persona injectée, session_id sauvegardé.
    let first = ok(
        &h,
        "run_agent",
        json!({"runner": "grokbot", "agentName": "grokalpha", "prompt": "bonjour"}),
    );
    let text = first["result"].as_str().unwrap();
    assert!(text.contains("Tu es GrokAlpha."), "{text}");
    assert!(text.contains("model:grok-4"), "{text}");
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

    // Fallback sur exhaust 429.
    ok(
        &h,
        "agent_config",
        json!({
            "action": "set",
            "name": "grokalpha",
            "model": "grok-primary",
            "mcpServers": ["db"],
            "env": {
                "XAI_API_KEY": "xai-secret-12345",
                "GROKBOT_FALLBACK_MODELS": "grok-4-fast"
            }
        }),
    );
    let cfg = ok(&h, "agent_config", json!({"action": "get", "name": "grokalpha"}));
    assert!(!cfg["files"]["settings.json"].as_str().unwrap().contains("xai-secret-12345"));
    assert!(cfg["files"][".mcp.json"].as_str().unwrap().contains("\"db\""));

    let rotated = ok(
        &h,
        "run_agent",
        json!({"runner": "grokbot", "agentName": "grokalpha", "prompt": "GBEXHAUST ping"}),
    );
    assert!(rotated["error"].is_null(), "{rotated}");
    assert_eq!(rotated["model"], "grok-4-fast");

    // Erreur explicite.
    let (err, msg) = call(
        &h,
        "run_agent",
        json!({"runner": "grokbot", "agentName": "grokalpha", "prompt": "GBFAIL"}),
    );
    assert!(err && msg.to_string().contains("GROKBOT_ERROR"), "{msg}");

    // Suppression propre.
    ok(&h, "delete_agent", json!({"name": "grokalpha"}));
    assert!(!profile.join("agents/grokalpha.md").exists());
}
