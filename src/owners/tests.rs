//! Concurrence : même si 16 fils (comme 16 process) tentent de prendre le bail en
//! même temps — frais ou laissé par un mort — un seul réussit.

use super::holder::{Holder, STALE_MS};
use super::inspect::{holder_of, host_of};
use super::{acquire, path};
use crate::store::now_ms;
use crate::temoins;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Barrier};

const THREADS: usize = 16;

fn temp_ws(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("swarm-owners-race-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// Lance `THREADS` tentatives simultanées ; rend le nombre de réussites (baux gardés jusqu'au bout).
fn race(ws: &Path) -> usize {
    let barrier = Arc::new(Barrier::new(THREADS));
    let handles: Vec<_> = (0..THREADS)
        .map(|i| {
            let (ws, barrier) = (ws.to_path_buf(), Arc::clone(&barrier));
            std::thread::spawn(move || {
                barrier.wait();
                acquire(&ws, "claude", "alice", &format!("run-{i}"))
            })
        })
        .collect();
    let results: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    // Les baux gagnants sont encore détenus ici : on compte avant de les libérer.
    results.iter().filter(|r| r.is_ok()).count()
}

#[test]
fn exactly_one_of_many_simultaneous_acquirers_wins() {
    let ws = temp_ws("fresh");
    assert_eq!(race(&ws), 1);
    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn exactly_one_taker_over_a_dead_lease_wins() {
    let ws = temp_ws("dead");
    std::fs::create_dir_all(path::dir(&ws)).unwrap();
    let ghost = Holder {
        instance: "mort".into(),
        pid: u32::MAX,
        run_id: "r0".into(),
        ts: now_ms(),
        ..Default::default()
    };
    std::fs::write(path::file(&ws, "claude", "alice"), serde_json::to_vec(&ghost).unwrap())
        .unwrap();
    assert_eq!(race(&ws), 1);
    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn an_expired_lease_is_taken_over_even_if_its_pid_lives() {
    let ws = temp_ws("expired");
    std::fs::create_dir_all(path::dir(&ws)).unwrap();
    let silent = Holder {
        instance: "silencieux".into(),
        // PID vivant (le nôtre) : seul l'âge rend le bail reprenable.
        pid: std::process::id(),
        run_id: "r0".into(),
        ts: now_ms() - STALE_MS - 1_000,
        ..Default::default()
    };
    std::fs::write(path::file(&ws, "claude", "alice"), serde_json::to_vec(&silent).unwrap())
        .unwrap();
    assert_eq!(race(&ws), 1);
    let _ = std::fs::remove_dir_all(&ws);
}

/// Témoins de la 0.1.2 (TODO-TESTS §2) : un bail d'hébergement porte l'agent, le runner et
/// l'URL du serveur ; un bail de run, ni l'un ni l'autre. Les champs supplémentaires d'une
/// annonce ne gênent pas, et les champs facultatifs absents se lisent `None`.
#[test]
fn les_baux_de_la_0_1_2_se_lisent_avec_leurs_champs() {
    let alice = super::holder::read(&temoins::path("bridge/hosts/claude-alice.json"))
        .expect("bail d'hébergement de la 0.1.2 lisible");
    assert_eq!(
        (alice.instance.as_str(), alice.run_id.as_str(), alice.pid, alice.ts),
        ("swarm-control-1", "host-28936-0", 28936, 1795833773632)
    );
    assert_eq!(
        (alice.agent.as_deref(), alice.runner.as_deref(), alice.url.as_deref()),
        (Some("alice"), Some("claude"), Some("http://127.0.0.1:23081/mcp"))
    );
    let bob = super::holder::read(&temoins::path("bridge/hosts/hermes-bob.json")).unwrap();
    assert_eq!(
        (bob.agent.as_deref(), bob.runner.as_deref(), bob.url.as_deref()),
        (Some("bob"), Some("hermes"), Some("http://127.0.0.1:23082/mcp"))
    );
    // Bail de run : `{instance, pid, run_id, ts}`, rien sur l'agent ni l'URL.
    let texte = temoins::text("bridge/owners/claude-alice.json");
    let run: Holder = serde_json::from_str(&texte).unwrap();
    assert_eq!(run.instance, "swarm-control-1");
    assert!(run.run_id.starts_with("run-"), "{}", run.run_id);
    assert!(run.pid > 0);
    assert!(run.ts > 1_700_000_000_000);
    assert_eq!((run.url, run.agent, run.runner), (None, None, None));
    // Un bail de run s'écrit compact, sans les champs facultatifs.
    assert!(!texte.contains("url") && !texte.contains("agent"), "{texte}");
}

/// Les témoins ont vieilli : périmés par l'âge (sans interroger le système), ils ne gênent
/// personne — ni `host_of` ni `holder_of` ne les rendent, et un run reprend le bail laissé
/// par la 0.1.2. Un PID hors des bornes d'Unix (`0`, au-delà de `i32::MAX`) est toujours mort.
#[test]
fn un_bail_temoin_perime_ne_gene_personne_et_un_pid_hors_bornes_est_mort() {
    let ws = temp_ws("temoins");
    temoins::copy("bridge/hosts/claude-alice.json", &path::host_file(&ws, "claude", "alice"));
    temoins::copy("bridge/owners/claude-alice.json", &path::file(&ws, "claude", "alice"));
    assert!(host_of(&ws, "claude", "alice").is_none(), "bail d'hébergement périmé");
    assert!(holder_of(&ws, "claude", "alice").is_none(), "bail de run périmé");
    // Le bail de run de la 0.1.2 est repris : le tour peut démarrer.
    let bail = acquire(&ws, "claude", "alice", "run-moi").expect("bail repris");
    drop(bail);
    assert!(!path::file(&ws, "claude", "alice").exists());
    // Un bail d'hébergement frais tenu par un PID mort ou hors bornes : périmé.
    for pid in [0u32, i32::MAX as u32 + 1, u32::MAX] {
        let mut mort =
            super::holder::read(&temoins::path("bridge/hosts/claude-alice.json")).unwrap();
        mort.ts = now_ms();
        mort.pid = pid;
        assert!(mort.is_stale(now_ms()), "pid {pid} jamais vivant");
    }
    // Frais et vivant (ce process) : pas périmé, et rendu par `host_of`.
    let mut vif = super::holder::read(&temoins::path("bridge/hosts/claude-alice.json")).unwrap();
    vif.ts = now_ms();
    vif.pid = std::process::id();
    assert!(!vif.is_stale(now_ms()));
    std::fs::write(path::host_file(&ws, "claude", "alice"), serde_json::to_vec(&vif).unwrap())
        .unwrap();
    assert_eq!(
        host_of(&ws, "claude", "alice").as_ref().map(|h| h.url.as_deref()),
        Some(Some("http://127.0.0.1:23081/mcp"))
    );
    let _ = std::fs::remove_dir_all(&ws);
}

/// C2 : un bail déjà périmé par l'âge est déclaré stale **sans** interroger le système : son
/// PID, d'état inconnu, ne le sauve pas.
#[test]
fn an_expired_lease_is_declared_stale_without_probing_the_pid() {
    let silent = Holder {
        instance: "x".into(),
        pid: crate::process::PID_INCONNU,
        run_id: "r".into(),
        ts: now_ms() - STALE_MS - 1_000,
        ..Default::default()
    };
    assert!(silent.is_stale(now_ms()));
}
