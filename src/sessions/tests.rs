//! Sessions d'un agent : écriture, relecture, oubli, péremption (trente jours) et relecture
//! de l'état écrit par la 0.1.2.

use super::entry::TTL_MS;
use super::{delete, get, save};
use crate::state;
use crate::store::now_ms;
use crate::temoins;
use serde_json::json;
use std::path::PathBuf;

fn temp_ws(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("swarm-control-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn save_get_delete_roundtrip() {
    let ws = temp_ws("sessions");
    assert_eq!(get(&ws, "claude", "a"), None);
    save(&ws, "claude", "a", "s1").unwrap();
    save(&ws, "hermes", "a", "h1").unwrap();
    assert_eq!(get(&ws, "claude", "a").as_deref(), Some("s1"));
    assert_eq!(get(&ws, "hermes", "a").as_deref(), Some("h1"));
    assert!(delete(&ws, "claude", "a"));
    assert_eq!(get(&ws, "claude", "a"), None);
    assert_eq!(get(&ws, "hermes", "a").as_deref(), Some("h1"));
    assert!(!delete(&ws, "claude", "a"));
    let _ = std::fs::remove_dir_all(&ws);
}

/// La session est `{id, ts}` dans le document d'état de l'agent ; la sauvegarder et
/// l'oublier ne touchent à rien d'autre (le dernier run reste).
#[test]
fn une_session_est_ecrite_avec_son_horodatage_et_garde_le_dernier_run() {
    let ws = temp_ws("forme");
    state::update(&ws, "claude", "a", |d| d["lastRun"] = json!({ "status": "done" })).unwrap();
    save(&ws, "claude", "a", "s1").unwrap();
    let file = ws.join("bridge").join("state").join("claude-a.json");
    assert!(file.is_file(), "{}", file.display());
    let doc = state::read(&ws, "claude", "a");
    assert_eq!(doc["session"]["id"], "s1");
    let ts = doc["session"]["ts"].as_u64().expect("ts");
    let now = now_ms();
    assert!(ts <= now && now - ts < 60_000, "horodatage de la sauvegarde : {ts}");
    assert_eq!(doc["lastRun"]["status"], "done", "le dernier run est gardé");
    // Oublier ne retire que la session ; sans session, oublier rend faux et n'écrit rien.
    assert!(delete(&ws, "claude", "a"));
    let doc = state::read(&ws, "claude", "a");
    assert!(doc.get("session").is_none(), "{doc}");
    assert_eq!(doc["lastRun"]["status"], "done");
    let avant = std::fs::read(&file).unwrap();
    assert!(!delete(&ws, "claude", "a"));
    assert_eq!(std::fs::read(&file).unwrap(), avant, "rien réécrit");
    // Sauvegarder par-dessus remplace l'identifiant et la date.
    save(&ws, "claude", "a", "s2").unwrap();
    assert_eq!(get(&ws, "claude", "a").as_deref(), Some("s2"));
    let _ = std::fs::remove_dir_all(&ws);
}

/// Trente jours : une session plus vieille n'est plus reprise (limite incluse) ; une entrée
/// sans `ts` ne périt jamais ; une entrée sans identifiant n'est pas une session.
#[test]
fn une_session_de_trente_jours_n_est_plus_reprise() {
    let ws = temp_ws("ttl");
    assert_eq!(TTL_MS, 30 * 24 * 60 * 60 * 1000, "trente jours");
    let now = now_ms();
    let pose = |v: serde_json::Value| {
        state::update(&ws, "claude", "a", |d| d["session"] = v).unwrap();
    };
    pose(json!({ "id": "vieille", "ts": now - TTL_MS }));
    assert_eq!(get(&ws, "claude", "a"), None, "exactement le TTL : périmée");
    // Une minute de marge : l'horloge avance entre `now` et la lecture.
    pose(json!({ "id": "presque", "ts": now - TTL_MS + 60_000 }));
    assert_eq!(
        get(&ws, "claude", "a").as_deref(),
        Some("presque"),
        "une minute de moins : reprise"
    );
    // Ancienne forme (chaîne nue, sans ts) : lue, jamais périmée.
    pose(json!("nue"));
    assert_eq!(get(&ws, "claude", "a").as_deref(), Some("nue"));
    for vide in [json!({ "ts": 1 }), json!({ "id": "" }), json!({ "id": 42 }), json!(""), json!(7)]
    {
        pose(vide.clone());
        assert_eq!(get(&ws, "claude", "a"), None, "{vide}");
    }
    let _ = std::fs::remove_dir_all(&ws);
}

/// Fichier témoin écrit par la 0.1.2 : `session: {id, ts}` aux côtés de `lastRun`, relu tel
/// quel. Le témoin vieillit : la session n'est reprise que tant qu'elle a moins de trente
/// jours ; la copie de travail rajeunie la reprend toujours.
#[test]
fn un_etat_de_la_0_1_2_est_relu_session_et_dernier_run() {
    let ws = temp_ws("temoin");
    temoins::copy(
        "bridge/state/claude-alice.json",
        &ws.join("bridge").join("state").join("claude-alice.json"),
    );
    temoins::copy(
        "bridge/state/hermes-bob.json",
        &ws.join("bridge").join("state").join("hermes-bob.json"),
    );
    let doc = state::read(&ws, "claude", "alice");
    assert_eq!(doc["session"]["id"], "sess-16276-14");
    assert_eq!(doc["lastRun"]["status"], "done");
    assert_eq!((doc["runner"].as_str(), doc["agent"].as_str()), (Some("claude"), Some("alice")));
    assert_eq!(state::list(&ws).len(), 2, "les deux témoins sont listés");
    let ts = doc["session"]["ts"].as_u64().expect("ts");
    let fraiche = |ts: u64| (now_ms().saturating_sub(ts) < TTL_MS).then_some("reprise");
    assert_eq!(get(&ws, "claude", "alice").is_some(), fraiche(ts).is_some());
    // Copie de travail rajeunie : la session de la 0.1.2 est reprise.
    state::update(&ws, "claude", "alice", |d| d["session"]["ts"] = json!(now_ms())).unwrap();
    assert_eq!(get(&ws, "claude", "alice").as_deref(), Some("sess-16276-14"));
    // L'autre témoin, lui, n'est pas touché : périmé ou non selon son âge réel.
    let ts_bob = state::read(&ws, "hermes", "bob")["session"]["ts"].as_u64().expect("ts");
    assert_eq!(get(&ws, "hermes", "bob").is_some(), fraiche(ts_bob).is_some());
    // Le dernier run de la 0.1.2 : tel qu'écrit, plus l'identifiant de session.
    let (runner, run) = crate::registry::disk_entry(&ws, "alice", None).expect("dernier run");
    assert_eq!(runner, "claude");
    for (cle, valeur) in [
        ("status", json!("done")),
        ("runId", json!("run-1795833773502-6")),
        ("pid", json!(6244)),
        ("id", json!("sess-16276-14")),
    ] {
        assert_eq!(run[cle], valeur, "{cle}");
    }
    let _ = std::fs::remove_dir_all(&ws);
}
