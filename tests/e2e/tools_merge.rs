//! Outils MCP regroupés (PLAN §4.7) : 7 outils, sans alias — les anciens noms n'existent plus.
//!
//! `run_agent {tasks}` (absorbe `run_agents_parallel`), `run_control`, `agent_resident
//! {start|stop|list}`, `agent_config {get|set}` et `list_agents {templates}`.

use crate::harness::{Harness, start};
use crate::rpc::{call, ok, ok_at, port_of, rpc};
use serde_json::{Value, json};

fn tache(prompt: &str) -> Value {
    json!({"runner": "claude", "prompt": prompt})
}

fn texte(v: &Value) -> String {
    v.to_string()
}

/// Les anciens noms ne sont plus des outils : l'appel échoue au niveau du protocole.
#[test]
fn the_old_tool_names_are_gone() {
    let h = start(&[]);
    for ancien in [
        "agent_control",
        "agent_start",
        "agent_stop",
        "get_agent_configs",
        "update_agent_config",
        "run_agents_parallel",
        "list_templates",
    ] {
        let resp = rpc(&h, "tools/call", Some(ancien), json!({"name": ancien, "arguments": {}}));
        assert!(resp.get("error").is_some(), "{ancien} répond encore : {resp}");
    }
}

// ---- run_agent {tasks, waitAll} ------------------------------------------------------

/// Un lot d'une seule tâche rend la même synthèse qu'un lot de dix, dans l'ordre des tâches.
#[test]
fn tasks_run_one_and_ten_in_parallel_and_keep_their_order() {
    let h = start(&[]);
    let un = ok(&h, "run_agent", json!({"tasks": [tache("seule")]}));
    assert_eq!((un["total"].as_u64(), un["failed"].as_u64()), (Some(1), Some(0)), "{un}");
    assert!(un["results"][0]["result"].as_str().unwrap().contains("echo:seule"));

    let dix: Vec<Value> = (0..10).map(|i| tache(&format!("t{i}"))).collect();
    let r = ok(&h, "run_agent", json!({"tasks": dix}));
    assert_eq!(
        (r["total"].as_u64(), r["completed"].as_u64(), r["failed"].as_u64()),
        (Some(10), Some(10), Some(0)),
        "{r}"
    );
    for (i, res) in r["results"].as_array().unwrap().iter().enumerate() {
        assert!(res["result"].as_str().unwrap().contains(&format!("echo:t{i}")), "{i} : {res}");
    }
}

/// Plus de dix tâches, ou aucune : refus de schéma (-32602), rien n'est lancé.
#[test]
fn tasks_are_bounded_between_one_and_ten() {
    let h = start(&[]);
    for n in [0usize, 11] {
        let tasks: Vec<Value> = (0..n).map(|i| tache(&format!("t{i}"))).collect();
        let resp = rpc(
            &h,
            "tools/call",
            Some("run_agent"),
            json!({"name": "run_agent", "arguments": {"tasks": tasks}}),
        );
        assert_eq!(resp["error"]["code"], -32602, "{n} tâches : {resp}");
    }
}

/// `tasks` exclut les champs d'un run seul à la tête de l'appel, et `waitAll` exige `tasks`.
#[test]
fn tasks_exclude_a_single_run_and_wait_all_needs_tasks() {
    let h = start(&[]);
    let (err, msg) =
        call(&h, "run_agent", json!({"runner": "claude", "prompt": "x", "tasks": [tache("y")]}));
    assert!(err && texte(&msg).contains("tasks exclut"), "{msg}");
    let (err, msg) =
        call(&h, "run_agent", json!({"runner": "claude", "prompt": "x", "waitAll": false}));
    assert!(err && texte(&msg).contains("waitAll"), "{msg}");
    // Un run seul sans runner ni prompt n'est pas un run.
    let (err, msg) = call(&h, "run_agent", json!({}));
    assert!(err, "{msg}");
}

/// `waitAll:false` rend la main au premier succès : la tâche rapide revient, la lente reste suivie.
#[test]
fn wait_all_false_returns_at_the_first_success() {
    let h = start(&[]);
    let r = ok(
        &h,
        "run_agent",
        json!({"waitAll": false, "tasks": [
            tache("SLOW lente"),
            tache("rapide"),
        ]}),
    );
    assert_eq!(r["total"], 2, "{r}");
    let completed = r["completed"].as_u64().unwrap();
    let encore = r["stillRunning"].as_u64().unwrap();
    assert!(completed >= 1, "{r}");
    assert_eq!(completed + encore, 2, "{r}");
    assert!(
        r["results"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["result"].as_str().is_some_and(|s| s.contains("echo:rapide"))),
        "{r}"
    );
}

/// Dans un lot, chaque tâche porte son propre `taskId`, son agent et son archétype.
#[test]
fn each_task_keeps_its_own_agent_task_id_and_archetype() {
    let h = start(&[]);
    ok(&h, "create_agent", json!({"name": "lot", "prompt": "p"}));
    let r = ok(
        &h,
        "run_agent",
        json!({"tasks": [
            {"runner": "claude", "agentName": "lot", "prompt": "nommé", "taskId": "a"},
            {"runner": "claude", "prompt": "jetable", "archetype": "explorer", "taskId": "b"},
        ]}),
    );
    assert_eq!(r["failed"], 0, "{r}");
    assert_eq!(r["results"][0]["taskId"], "a");
    assert_eq!(r["results"][1]["taskId"], "b");
    assert!(r["results"][1]["result"].as_str().unwrap().contains("explorateur"), "{r}");
}

// ---- agent_resident ------------------------------------------------------------------

fn residents(h: &Harness) -> Vec<String> {
    let r = ok(h, "agent_resident", json!({"action": "list"}));
    r["residents"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["name"].as_str().unwrap().to_string())
        .collect()
}

/// `start` → `list` montre l'agent avec son URL → `stop` le retire.
#[test]
fn agent_resident_starts_lists_and_stops() {
    let h = start(&[]);
    ok(&h, "create_agent", json!({"name": "res", "prompt": "p"}));
    assert!(residents(&h).is_empty());

    let info = ok(&h, "agent_resident", json!({"action": "start", "name": "res"}));
    let url = info["url"].as_str().expect("url").to_string();
    let listed = ok(&h, "agent_resident", json!({"action": "list"}));
    assert_eq!(listed["count"], 1, "{listed}");
    assert_eq!(listed["residents"][0]["name"], "res");
    assert_eq!(listed["residents"][0]["url"], url.as_str());
    // L'agent répond bien sur l'URL annoncée.
    ok_at(port_of(&url), "status", json!({}));

    let stopped = ok(&h, "agent_resident", json!({"action": "stop", "name": "res"}));
    assert_eq!(stopped["stopped"]["agent"], "res", "{stopped}");
    assert!(residents(&h).is_empty());
}

/// `start` et `stop` exigent `name` ; une action inconnue est refusée au schéma.
#[test]
fn agent_resident_requires_a_name_for_start_and_stop() {
    let h = start(&[]);
    for action in ["start", "stop"] {
        let (err, msg) = call(&h, "agent_resident", json!({"action": action}));
        assert!(err && texte(&msg).contains("exige name"), "{action} : {msg}");
    }
    let resp = rpc(
        &h,
        "tools/call",
        Some("agent_resident"),
        json!({"name": "agent_resident", "arguments": {"action": "restart"}}),
    );
    assert_eq!(resp["error"]["code"], -32602, "{resp}");
}

// ---- agent_config --------------------------------------------------------------------

/// `set` modifie, `get` relit (secrets masqués) ; `get` refuse un champ de modification.
#[test]
fn agent_config_sets_then_gets_and_refuses_set_fields_on_get() {
    let h = start(&[]);
    ok(&h, "create_agent", json!({"name": "cfg", "prompt": "p"}));

    let set = ok(
        &h,
        "agent_config",
        json!({"action": "set", "name": "cfg", "model": "claude-haiku-5-5", "class": "coder"}),
    );
    assert_eq!(set["agent"], "cfg", "{set}");
    assert!(!set["changes"].as_array().unwrap().is_empty(), "{set}");

    let get = ok(&h, "agent_config", json!({"action": "get", "name": "cfg"}));
    let files = texte(&get["files"]);
    assert!(files.contains("claude-haiku-5-5"), "{files}");
    assert!(!files.contains("primary-token"), "secret en clair : {files}");
    assert_eq!(ok(&h, "list_agents", json!({}))["agents"][0]["class"], "coder");

    let (err, msg) =
        call(&h, "agent_config", json!({"action": "get", "name": "cfg", "model": "x"}));
    assert!(err && texte(&msg).contains("get ne modifie rien"), "{msg}");
    let (err, msg) =
        call(&h, "agent_config", json!({"action": "set", "name": "cfg", "file": "prompt.md"}));
    assert!(err && texte(&msg).contains("file et content"), "{msg}");
}

// ---- list_agents {templates} ---------------------------------------------------------

/// `templates:true` rend les modèles ; il exclut `details`.
#[test]
fn list_agents_lists_templates_instead_of_agents() {
    let h = start(&[]);
    let r = ok(&h, "list_agents", json!({"templates": true}));
    assert_eq!(r["count"], 12, "{r}");
    let noms: Vec<&str> =
        r["templates"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert!(noms.contains(&"discord") && noms.contains(&"trading"), "{noms:?}");
    assert!(r.get("agents").is_none(), "{r}");
    let (err, msg) = call(&h, "list_agents", json!({"templates": true, "details": true}));
    assert!(err && texte(&msg).contains("s'excluent"), "{msg}");
}

// ---- autoclaw_profile (contrat MCP ↔ mcp-control) ------------------------------------

/// Verrouille le schéma de `autoclaw_profile` (les 8 actions + `config` + `force`) pour
/// garantir la compatibilité entre `swarm-control` et `mcp-control`.
#[test]
fn autoclaw_profile_contract_matches_mcp_control() {
    let h = start(&[]);
    let resp = rpc(&h, "tools/list", None, json!({}));
    let tools = resp["result"]["tools"].as_array().expect("tools/list doit renvoyer un tableau");
    let tool = tools
        .iter()
        .find(|t| t["name"] == "autoclaw_profile")
        .expect("outil autoclaw_profile exposé");
    let props = &tool["inputSchema"]["properties"];
    let actions: Vec<&str> = props["action"]["enum"]
        .as_array()
        .expect("enum action sur autoclaw_profile")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    for expected in ["list", "inspect", "launch", "stop", "adopt", "purge", "models", "doctor"] {
        assert!(
            actions.contains(&expected),
            "action `{expected}` manquante dans le schéma autoclaw_profile: {actions:?}"
        );
    }
    assert_eq!(actions.len(), 8, "nombre d'actions autoclaw_profile inattendu: {actions:?}");
    assert!(props.get("config").is_some(), "propriété `config` manquante sur autoclaw_profile");
    assert!(props.get("force").is_some(), "propriété `force` manquante sur autoclaw_profile");
}
