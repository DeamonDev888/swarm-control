//! Plusieurs instances sur le même workspace : un agent n'a qu'un seul exécutant à la fois.

use crate::harness::{start, start_sharing};
use crate::resident::eventually;
use crate::rpc::{call, call_at, last_run, lease_file, ok, ok_at, port_of, session_of, state_file};
use serde_json::json;

/// Attend que le run en arrière-plan de `agent` ait un PID (le CLI est lancé).
fn wait_for_pid(h: &crate::harness::Harness, agent: &str) {
    let started = || {
        let status = ok(h, "run_control", json!({"action": "status", "agentName": agent}));
        status["pid"].is_number()
    };
    assert!(eventually(8, started), "le run de {agent} n'a jamais démarré");
}

#[test]
fn another_instance_cannot_run_an_agent_that_is_running() {
    let a = start(&[]);
    let b = start_sharing(&a, &[]);
    ok(&a, "create_agent", json!({"name": "alice", "prompt": "p"}));

    ok(
        &a,
        "run_agent",
        json!({"runner": "claude", "agentName": "alice", "prompt": "SLEEP", "background": true}),
    );
    wait_for_pid(&a, "alice");

    // L'instance B (autre process) voit le bail de A et refuse.
    let (err, msg) =
        call(&b, "run_agent", json!({"runner": "claude", "agentName": "alice", "prompt": "x"}));
    let msg = msg.to_string();
    assert!(err && msg.contains("AGENT_BUSY") && msg.contains("autre instance"), "{msg}");

    // B ne peut pas non plus supprimer un agent qui tourne ailleurs.
    let (err, msg) = call(&b, "delete_agent", json!({"name": "alice"}));
    assert!(err && msg.to_string().contains("run en cours"), "{msg}");

    // B retrouve le run de A depuis le disque (il n'est pas dans sa mémoire).
    let status = ok(&b, "run_control", json!({"action": "status", "agentName": "alice"}));
    assert_eq!(status["source"], "disk", "{status}");
    assert_eq!(status["status"], "running");
    assert_eq!(status["alive"], true);

    // Une fois le run de A arrêté, le bail est libéré et B peut lancer l'agent.
    ok(&a, "run_control", json!({"action": "kill", "agentName": "alice"}));
    // Le run tué libère son bail en se terminant : on l'attend au lieu de le supposer.
    assert!(
        eventually(5, || !lease_file(&a.ws, "claude", "alice").exists()),
        "bail non libéré après kill"
    );
    ok(&b, "run_agent", json!({"runner": "claude", "agentName": "alice", "prompt": "après"}));
}

#[test]
fn two_instances_share_the_agents_session() {
    let a = start(&[]);
    let b = start_sharing(&a, &[]);
    ok(&a, "create_agent", json!({"name": "alice", "prompt": "p"}));

    let first =
        ok(&a, "run_agent", json!({"runner": "claude", "agentName": "alice", "prompt": "un"}));
    let sid = first["sessionId"].as_str().unwrap().to_string();

    // L'instance B reprend la session créée par A.
    let second =
        ok(&b, "run_agent", json!({"runner": "claude", "agentName": "alice", "prompt": "deux"}));
    assert!(second["result"].as_str().unwrap().contains(&format!("resumed:{sid}")), "{second}");
    assert_eq!(session_of(&a.ws, "claude", "alice").as_deref(), Some(sid.as_str()));
}

#[test]
fn different_agents_run_in_parallel_across_instances() {
    let a = start(&[]);
    let b = start_sharing(&a, &[]);
    ok(&a, "create_agent", json!({"name": "alice", "prompt": "p"}));
    ok(&a, "create_agent", json!({"name": "bob", "prompt": "p"}));

    ok(
        &a,
        "run_agent",
        json!({"runner": "claude", "agentName": "alice", "prompt": "SLEEP", "background": true}),
    );
    wait_for_pid(&a, "alice");
    // Un autre agent n'est pas bloqué par le bail d'alice.
    ok(&b, "run_agent", json!({"runner": "claude", "agentName": "bob", "prompt": "libre"}));
    // Chaque agent a son propre fichier d'état : pas de réécriture croisée.
    assert!(state_file(&a.ws, "claude", "alice").is_file());
    assert!(state_file(&a.ws, "claude", "bob").is_file());
    assert_eq!(last_run(&a.ws, "claude", "alice")["status"], "running");
    assert_eq!(last_run(&a.ws, "claude", "bob")["status"], "done");
}

#[test]
fn a_dead_processs_lease_does_not_block_the_agent() {
    let h = start(&[]);
    ok(&h, "create_agent", json!({"name": "alice", "prompt": "p"}));
    // Bail laissé par un process mort (PID impossible) : doit être repris.
    let owners = h.ws.join("bridge").join("owners");
    std::fs::create_dir_all(&owners).unwrap();
    let now =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis()
            as u64;
    std::fs::write(
        lease_file(&h.ws, "claude", "alice"),
        json!({"instance": "mort", "pid": 4_000_000_000u64, "run_id": "r0", "ts": now}).to_string(),
    )
    .unwrap();

    ok(&h, "run_agent", json!({"runner": "claude", "agentName": "alice", "prompt": "reprise"}));
    assert!(!lease_file(&h.ws, "claude", "alice").exists(), "bail repris puis libéré");
}

#[test]
fn kill_from_another_instance_stops_the_resident_turn_and_clears_its_queue() {
    let a = start(&[]);
    let b = start_sharing(&a, &[]);
    ok(&a, "create_agent", json!({"name": "alice", "prompt": "p"}));
    let hosted = ok(&a, "agent_resident", json!({"action": "start", "name": "alice"}));
    let port_a = port_of(hosted["url"].as_str().unwrap());

    let running = std::thread::spawn(move || call_at(port_a, "ask", json!({"prompt": "SLEEP"})));
    assert!(
        eventually(10, || ok_at(port_a, "status", json!({}))["state"] == "busy"),
        "le tour actif n'a pas démarré"
    );
    let waiting = std::thread::spawn(move || call_at(port_a, "ask", json!({"prompt": "attend"})));
    assert!(
        eventually(5, || ok_at(port_a, "status", json!({}))["queueLength"] == 1),
        "la demande suivante n'est pas en file"
    );
    wait_for_pid(&b, "alice");

    // B tue le run depuis son propre serveur MCP : le tour en cours est interrompu ET la file vidée.
    let killed = ok(&b, "run_control", json!({"action": "kill", "agentName": "alice"}));
    assert_eq!(killed["killed"], true, "{killed}");
    assert_eq!(killed["cleared"], 1, "{killed}");

    let (waiting_err, waiting_msg) = waiting.join().unwrap();
    assert!(waiting_err && waiting_msg.to_string().contains("CANCELLED"), "{waiting_msg}");
    let (running_err, running_msg) = running.join().unwrap();
    assert!(running_err && running_msg.to_string().contains("KILLED"), "{running_msg}");

    assert!(
        eventually(5, || {
            let st = ok_at(port_a, "status", json!({}));
            st["state"] == "idle" && st["queueLength"] == 0
        }),
        "le résident doit redevenir disponible avec une file vide"
    );
    let after = ok_at(port_a, "ask", json!({"prompt": "après"}));
    assert!(after["reply"].as_str().unwrap().contains("echo:après"), "{after}");
}

#[test]
fn kill_by_agent_name_reaches_remote_run_even_with_a_recent_finished_local_run() {
    let a = start(&[]);
    let b = start_sharing(&a, &[]);
    ok(&a, "create_agent", json!({"name": "alice", "prompt": "p"}));

    // B exécute un premier tour qui se termine (gardé < 1 h en mémoire locale de B).
    ok(&b, "run_agent", json!({"runner": "claude", "agentName": "alice", "prompt": "fini"}));
    assert_eq!(
        ok(&b, "run_control", json!({"action": "status", "agentName": "alice"}))["status"],
        "done"
    );

    // Puis A lance un run long sur le même agent.
    ok(
        &a,
        "run_agent",
        json!({"runner": "claude", "agentName": "alice", "prompt": "SLEEP", "background": true}),
    );
    wait_for_pid(&a, "alice");
    // B ne voit le run de A que par le disque : attendre qu'il y soit inscrit « running »
    // (le pid vivant côté A peut précéder de peu l'écriture sur disque).
    assert!(
        eventually(5, || {
            let run = last_run(&a.ws, "claude", "alice");
            run["status"] == "running" && run["pid"].is_number()
        }),
        "le run de A n'est jamais inscrit sur disque"
    );

    // B demande kill par agentName seul : ne s'arrête pas à son ancien run terminé en mémoire.
    let killed = ok(&b, "run_control", json!({"action": "kill", "agentName": "alice"}));
    assert_eq!(killed["killed"], true, "{killed}");
    assert_eq!(killed["source"], "disk", "{killed}");
    assert_eq!(last_run(&a.ws, "claude", "alice")["status"], "failed");
    assert!(
        eventually(5, || !lease_file(&a.ws, "claude", "alice").exists()),
        "bail non libéré après kill"
    );
    ok(&b, "run_agent", json!({"runner": "claude", "agentName": "alice", "prompt": "reprise"}));
}

#[test]
fn kill_and_status_fall_back_to_disk_with_run_id_alone() {
    let a = start(&[]);
    let b = start_sharing(&a, &[]);
    ok(&a, "create_agent", json!({"name": "alice", "prompt": "p"}));

    let started = ok(
        &a,
        "run_agent",
        json!({"runner": "claude", "agentName": "alice", "prompt": "SLEEP", "background": true}),
    );
    let run_id = started["runId"].as_str().unwrap().to_string();
    wait_for_pid(&a, "alice");

    // B n'a ni le run en mémoire ni agentName dans sa requête : repli disque via runId seul.
    let status = ok(&b, "run_control", json!({"action": "status", "runId": run_id}));
    assert_eq!(status["source"], "disk", "{status}");
    assert_eq!(status["agentName"], "alice", "{status}");
    assert_eq!(status["status"], "running", "{status}");
    assert_eq!(status["alive"], true, "{status}");

    let killed = ok(&b, "run_control", json!({"action": "kill", "runId": run_id}));
    assert_eq!(killed["killed"], true, "{killed}");
    assert_eq!(killed["source"], "disk", "{killed}");
    assert_eq!(last_run(&a.ws, "claude", "alice")["status"], "failed");
    assert!(
        eventually(5, || !lease_file(&a.ws, "claude", "alice").exists()),
        "bail non libéré après kill"
    );
    ok(&b, "run_agent", json!({"runner": "claude", "agentName": "alice", "prompt": "après"}));
}
