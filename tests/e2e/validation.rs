//! Refus d'entrées invalides.

use crate::harness::start;
use crate::rpc::{call, rpc};
use serde_json::json;

#[test]
fn run_validation_errors() {
    let h = start(&[]);
    // Agent inexistant.
    let (err, msg) =
        call(&h, "run_agent", json!({"runner": "claude", "agentName": "ghost", "prompt": "x"}));
    assert!(err && msg.to_string().contains("INVALID_AGENT"), "{msg}");
    // Nom piégé : refusé avant tout accès disque.
    let (err, msg) =
        call(&h, "run_agent", json!({"runner": "claude", "agentName": "../etc", "prompt": "x"}));
    assert!(err, "{msg}");
    // Schéma : runner vide → erreur JSON-RPC -32602.
    let resp = rpc(
        &h,
        "tools/call",
        Some("run_agent"),
        json!({"name": "run_agent", "arguments": {"runner": "", "prompt": "x"}}),
    );
    assert_eq!(resp["error"]["code"], -32602, "{resp}");
    // Runner inconnu (ni natif, ni intégré, ni dans <ws>/runners/) → refus clair.
    let (err, msg) = call(&h, "run_agent", json!({"runner": "runner-inconnu", "prompt": "x"}));
    assert!(err && msg.to_string().contains("runner inconnu 'runner-inconnu'"), "{msg}");
}
