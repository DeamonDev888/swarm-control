//! Dernier run de chaque agent, dans son fichier d'état (`bridge/state/…`).

use super::debris;
use crate::process::{self, Liveness};
use crate::store::now_ms;
use crate::{owners, state};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::path::Path;

/// Modifie (ou crée) l'objet `lastRun` de l'agent.
pub fn record(ws: &Path, runner: &str, agent: &str, edit: impl FnOnce(&mut Value)) {
    let _ = state::update(ws, runner, agent, |doc| {
        let Some(object) = doc.as_object_mut() else { return };
        let run = object.entry("lastRun").or_insert_with(|| json!({}));
        if !run.is_object() {
            *run = json!({});
        }
        edit(run);
    });
}

/// Dernier run connu d'un agent, avec son runner : `(runner, {pid, status, id, …})`.
/// Sert quand le run n'est pas dans la mémoire de ce process (autre instance, ou
/// serveur redémarré depuis). Sans runner : le plus récent des deux.
pub fn disk_entry(ws: &Path, agent: &str, runner: Option<&str>) -> Option<(String, Value)> {
    let runners: Vec<&str> =
        runner.map_or_else(|| crate::agents::Runner::ALL_NAMES.to_vec(), |r| vec![r]);
    runners
        .into_iter()
        .filter_map(|r| {
            let doc = state::read(ws, r, agent);
            let run = with_session_id(&doc, doc.get("lastRun")?.clone());
            Some((r.to_string(), run))
        })
        .max_by_key(|(_, run)| run.get("ts").and_then(Value::as_u64).unwrap_or(0))
}

/// Dernier run connu portant `run_id`, avec son runner et son agent :
/// `(runner, agent, {pid, status, id, …})`.
pub fn disk_entry_by_run_id(ws: &Path, run_id: &str) -> Option<(String, String, Value)> {
    for doc in state::list(ws) {
        let (Some(runner), Some(agent)) =
            (doc.get("runner").and_then(Value::as_str), doc.get("agent").and_then(Value::as_str))
        else {
            continue;
        };
        let Some(last_run) = doc.get("lastRun") else { continue };
        if last_run.get("runId").and_then(Value::as_str) != Some(run_id) {
            continue;
        }
        let run = with_session_id(&doc, last_run.clone());
        return Some((runner.to_string(), agent.to_string(), run));
    }
    None
}

fn with_session_id(doc: &Value, mut run: Value) -> Value {
    run["id"] = doc.pointer("/session/id").cloned().unwrap_or_else(|| json!(""));
    run
}

/// Marque le dernier run (process hors de ce serveur) comme arrêté.
pub fn mark_killed(ws: &Path, runner: &str, agent: &str) {
    record(ws, runner, agent, |run| {
        run["status"] = json!("failed");
        run["exitCode"] = Value::Null;
        run["lastOutputAt"] = json!(now_ms());
    });
}

/// Un passage du balayeur sur les fichiers d'état et les baux d'un workspace.
pub fn sweep_workspace(ws: &Path, active_pids: &HashSet<u32>, now: u64) {
    for doc in state::list(ws) {
        let (Some(runner), Some(agent)) =
            (doc.get("runner").and_then(Value::as_str), doc.get("agent").and_then(Value::as_str))
        else {
            continue;
        };
        if is_orphan(doc.get("lastRun"), active_pids) {
            record(ws, runner, agent, |run| {
                run["status"] = json!("orphaned");
                run["lastOutputAt"] = json!(now);
            });
        }
    }
    owners::sweep(ws);
    debris::cleanup(&state::dir(ws));
    if let Some(bridge) = state::dir(ws).parent() {
        debris::cleanup(bridge);
    }
}

/// Process du run `run` (objet `lastRun`) : son PID, son heure de démarrage (absente si une
/// version antérieure l'a écrit) et son état. `None` sans PID.
pub fn run_process(run: &Value) -> Option<(u32, Option<&str>, Liveness)> {
    let pid = run.get("pid").and_then(Value::as_u64)? as u32;
    let start = run.get("pidStart").and_then(Value::as_str);
    Some((pid, start, process::liveness(pid, start)))
}

/// Un run « running » dont le process est mort, établi (et que ce process ne suit pas).
fn is_orphan(last_run: Option<&Value>, active_pids: &HashSet<u32>) -> bool {
    let Some(run) = last_run else { return false };
    if run.get("status").and_then(Value::as_str) != Some("running") {
        return false;
    }
    run_process(run)
        .is_some_and(|(pid, _, state)| state == Liveness::Dead && !active_pids.contains(&pid))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_dead_untracked_running_pids_are_orphans() {
        let none = HashSet::new();
        let running_dead = json!({"status": "running", "pid": u32::MAX});
        assert!(is_orphan(Some(&running_dead), &none));
        // Suivi par ce process : jamais orphelin.
        assert!(!is_orphan(Some(&running_dead), &HashSet::from([u32::MAX])));
        // Terminé ou sans run : rien à faire.
        assert!(!is_orphan(Some(&json!({"status": "done", "pid": u32::MAX})), &none));
        assert!(!is_orphan(None, &none));
    }

    #[test]
    fn un_doute_ne_fait_pas_d_orphelin_un_pid_recycle_si() {
        let none = HashSet::new();
        let run = |pid: u32| json!({"status": "running", "pid": pid});
        assert!(!is_orphan(Some(&run(process::PID_INCONNU)), &none), "inconnu n'est pas mort");
        // Sans heure (version antérieure) : le PID seul fait foi.
        let mut vivant = run(std::process::id());
        assert!(!is_orphan(Some(&vivant), &none));
        vivant["pidStart"] = json!(process::start_of(std::process::id()));
        assert!(!is_orphan(Some(&vivant), &none));
        vivant["pidStart"] = json!("autre process");
        assert!(is_orphan(Some(&vivant), &none), "le PID a changé de main");
    }

    #[test]
    fn disk_entry_by_run_id_retrouve_le_run_son_runner_son_agent_et_sa_session() {
        let ws = std::env::temp_dir().join(format!("swarm-disk-runid-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&ws);
        state::update(&ws, "hermes", "alice", |doc| {
            doc["session"] = json!({ "id": "sess-alice", "ts": 10 });
            doc["lastRun"] =
                json!({ "runId": "run-42", "pid": 1234, "status": "running", "ts": 10 });
        })
        .unwrap();
        state::update(&ws, "claude", "bob", |doc| {
            doc["lastRun"] = json!({ "runId": "run-99", "pid": 5678, "status": "done", "ts": 20 });
        })
        .unwrap();

        let (runner, agent, entry) =
            disk_entry_by_run_id(&ws, "run-42").expect("run-42 retrouvé sur disque");
        assert_eq!((runner.as_str(), agent.as_str()), ("hermes", "alice"));
        assert_eq!(entry["pid"], 1234);
        assert_eq!(entry["status"], "running");
        assert_eq!(entry["id"], "sess-alice");

        let (runner_b, agent_b, entry_b) =
            disk_entry_by_run_id(&ws, "run-99").expect("run-99 retrouvé sans session");
        assert_eq!((runner_b.as_str(), agent_b.as_str()), ("claude", "bob"));
        assert_eq!(entry_b["id"], "");

        assert!(disk_entry_by_run_id(&ws, "run-inconnu").is_none());
        let _ = std::fs::remove_dir_all(&ws);
    }
}
