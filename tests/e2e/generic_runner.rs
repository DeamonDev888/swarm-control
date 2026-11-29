//! Runners génériques décrits en JSON : intégrés, surcharges `<ws>/runners/*.json`,
//! reprise de session sur 2 tours, erreurs, modèle requis et lot mixte natif + générique.

use crate::harness::{fake_cli, start};
use crate::rpc::{call, ok, session_of};
use serde_json::json;

fn write_runner(ws: &std::path::Path, name: &str, body: serde_json::Value) {
    let dir = ws.join("runners");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(format!("{name}.json")), body.to_string()).unwrap();
}

#[test]
fn generic_runner_workspace_spec_sessions_and_dead_session_retry() {
    let h = start(&[]);
    let cli = fake_cli().display().to_string();
    write_runner(
        &h.ws,
        "faux",
        json!({
            "name": "faux",
            "description": "Faux CLI JSON via stdin",
            "command": cli,
            "args": ["--flag-fixe"],
            "prompt": { "mode": "stdin" },
            "resume": { "flag": "--resume" },
            "model": { "flag": "--model" },
            "response": {
                "mode": "json",
                "resultPath": "/result",
                "sessionPath": "/session_id",
                "errorPath": "/error"
            }
        }),
    );

    // Tour 1 : agent nommé sans profil natif, session sauvegardée sous `faux-gbot.json`.
    let first = ok(
        &h,
        "run_agent",
        json!({"runner": "faux", "agentName": "gbot", "prompt": "bonjour", "model": "m-1"}),
    );
    assert_eq!(first["runner"], "faux");
    let text1 = first["result"].as_str().unwrap();
    assert!(text1.contains("echo:bonjour"), "{text1}");
    assert!(text1.contains("resumed:none"), "{text1}");
    assert!(text1.contains("model:m-1"), "{text1}");
    assert!(text1.contains("agent:gbot"), "{text1}");
    let sid = first["sessionId"].as_str().unwrap().to_string();
    assert_eq!(session_of(&h.ws, "faux", "gbot").as_deref(), Some(sid.as_str()));

    // Tour 2 : reprise automatique de la session.
    let second =
        ok(&h, "run_agent", json!({"runner": "faux", "agentName": "gbot", "prompt": "suite"}));
    let text2 = second["result"].as_str().unwrap();
    assert!(text2.contains("echo:suite"), "{text2}");
    assert!(text2.contains(&format!("resumed:{sid}")), "{text2}");
    assert_eq!(second["sessionId"], sid.as_str());

    // Tour 3 : DEADSESSION → oubli de la session morte et relance à neuf.
    let retry = ok(
        &h,
        "run_agent",
        json!({"runner": "faux", "agentName": "gbot", "prompt": "DEADSESSION"}),
    );
    let text3 = retry["result"].as_str().unwrap();
    assert!(text3.contains("resumed:none"), "{text3}");
    let new_sid = retry["sessionId"].as_str().unwrap();
    assert_ne!(new_sid, sid);
    assert_eq!(session_of(&h.ws, "faux", "gbot").as_deref(), Some(new_sid));
}

#[test]
fn generic_runner_text_mode_and_errors() {
    let h = start(&[]);
    let cli = fake_cli().display().to_string();

    // Mode texte façon Hermes (`chat` + `session_id:` sur stderr).
    write_runner(
        &h.ws,
        "texte",
        json!({
            "name": "texte",
            "description": "Faux CLI texte",
            "command": cli,
            "args": ["chat"],
            "prompt": { "mode": "stdin" },
            "resume": { "args": ["--resume", "{session}"] },
            "response": {
                "mode": "text",
                "sessionPrefix": "session_id:",
                "sessionStream": "stderr"
            }
        }),
    );
    let r = ok(&h, "run_agent", json!({"runner": "texte", "prompt": "salut texte"}));
    assert!(r["result"].as_str().unwrap().contains("echo:salut texte"), "{r}");
    assert!(r["sessionId"].as_str().is_some_and(|s| !s.is_empty()), "{r}");

    // Code retour non nul.
    let (err, msg) = call(&h, "run_agent", json!({"runner": "texte", "prompt": "NOCRED"}));
    assert!(err && msg.to_string().contains("EXIT_CODE_1"), "{msg}");

    // Binaire absent → erreur claire `Runner non disponible`.
    write_runner(
        &h.ws,
        "absent",
        json!({
            "name": "absent",
            "description": "Binaire absent",
            "command": "binaire-totalement-absent-l15",
            "prompt": { "mode": "stdin" },
            "response": { "mode": "text" }
        }),
    );
    let (err, msg) = call(&h, "run_agent", json!({"runner": "absent", "prompt": "ping"}));
    assert!(err && msg.to_string().contains("Runner non disponible"), "{msg}");

    // Modèle requis absent → refus avant lancement.
    write_runner(
        &h.ws,
        "strict",
        json!({
            "name": "strict",
            "description": "Modèle requis",
            "command": cli,
            "prompt": { "mode": "stdin" },
            "model": { "flag": "--model", "required": true },
            "response": {
                "mode": "json",
                "resultPath": "/result",
                "sessionPath": "/session_id"
            }
        }),
    );
    let (err, msg) = call(&h, "run_agent", json!({"runner": "strict", "prompt": "ping"}));
    assert!(err && msg.to_string().contains("INVALID_MODEL"), "{msg}");
    let ok_model =
        ok(&h, "run_agent", json!({"runner": "strict", "prompt": "ping", "model": "m-ok"}));
    assert!(ok_model["result"].as_str().unwrap().contains("model:m-ok"), "{ok_model}");

    // JSON invalide dans `<ws>/runners/` → erreur explicite.
    std::fs::write(h.ws.join("runners/casse.json"), "{pas du json").unwrap();
    let (err, msg) = call(&h, "run_agent", json!({"runner": "casse", "prompt": "ping"}));
    assert!(err && msg.to_string().contains("runner invalide"), "{msg}");
}

#[test]
fn builtin_generic_runner_and_mixed_parallel_batch() {
    let cli = fake_cli().display().to_string();
    let h = start(&[("QWEN_BIN", &cli), ("GEMINI_BIN", &cli)]);

    // Runner intégré (`qwen` via `QWEN_BIN`, `gemini` via `GEMINI_BIN`).
    let q =
        ok(&h, "run_agent", json!({"runner": "qwen", "prompt": "bonjour", "model": "qwen-max"}));
    assert_eq!(q["runner"], "qwen");
    assert!(q["result"].as_str().unwrap().contains("model:qwen-max"), "{q}");
    assert!(q["sessionId"].as_str().is_some_and(|s| !s.is_empty()), "{q}");

    let g = ok(&h, "run_agent", json!({"runner": "gemini", "prompt": "bonjour"}));
    assert_eq!(g["runner"], "gemini");
    assert!(g["sessionId"].as_str().is_some_and(|s| !s.is_empty()), "{g}");

    // Lot parallèle mêlant natif (`claude`) et générique (`qwen`).
    let batch = ok(
        &h,
        "run_agent",
        json!({
            "tasks": [
                {"runner": "claude", "prompt": "tache-native", "taskId": "natif"},
                {"runner": "qwen", "prompt": "tache-gen", "model": "qwen-plus", "taskId": "gen"}
            ]
        }),
    );
    assert_eq!(batch["total"], 2);
    assert_eq!(batch["failed"], 0, "{batch}");
    let results = batch["results"].as_array().unwrap();
    assert_eq!(results[0]["taskId"], "natif");
    assert_eq!(results[0]["runner"], "claude");
    assert!(results[0]["result"].as_str().unwrap().contains("echo:tache-native"));
    assert_eq!(results[1]["taskId"], "gen");
    assert_eq!(results[1]["runner"], "qwen");
    assert!(results[1]["result"].as_str().unwrap().contains("model:qwen-plus"));
}
