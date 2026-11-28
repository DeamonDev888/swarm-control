//! Concurrence : même si 16 fils (comme 16 process) tentent de prendre le bail en
//! même temps — frais ou laissé par un mort — un seul réussit.

use super::holder::{Holder, STALE_MS};
use super::inspect::{holder_of, host_of};
use super::{acquire, path};
use crate::store::now_ms;
use crate::temoins;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Barrier};
// Utilisés seulement par les tests `#[cfg(windows)]` ci-dessous (sondes tasklist) :
// confinés à Windows pour ne pas alerter clippy (unused_imports) sur les autres cibles.
#[cfg(windows)]
use std::time::{Duration, Instant};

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
    // Prémisses et calme avant la course : le PID fantôme doit être jugé mort, et la
    // sonde initiale (un `tasklist` sous Windows, 50–100 ms, plus lent sous charge) est
    // faite UNE fois avant la barrière — sinon les 16 fils partent ensemble en
    // cache-miss et chacun lance son propre `tasklist`, rafale d'autant plus lente que
    // la suite est chargée. La sémantique testée ne change pas : la course reste
    // décidée par la reprise d'un bail au détenteur mort.
    assert!(!crate::process::pid_alive(u32::MAX), "PID fantôme jugé vivant");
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

/// C2 : un bail déjà périmé par l'âge doit être déclaré stale **sans** test de PID
/// (sous Windows, ce test lance `tasklist`, 50–100 ms). On mesure donc : même avec un
/// PID invérifiable, `is_stale` doit répondre quasi immédiatement ; on prend le plus
/// rapide de 5 essais, car une simple soustraction ne peut pas être ralentie cinq fois.
#[test]
#[cfg(windows)]
fn an_expired_lease_is_declared_stale_without_probing_the_pid() {
    let silent = Holder {
        instance: "x".into(),
        // Impair : les PID Windows sont des multiples de 4 — si `is_stale` testait le
        // PID avant l'âge, il lancerait un `tasklist` entier et trahirait la mesure.
        pid: 3_000_000_001,
        run_id: "r".into(),
        ts: now_ms() - STALE_MS - 1_000,
        ..Default::default()
    };
    let fastest = (0..5)
        .map(|_| {
            let start = Instant::now();
            assert!(silent.is_stale(now_ms()));
            start.elapsed()
        })
        .min()
        .unwrap();
    assert!(
        fastest < Duration::from_millis(20),
        "bail périmé par l'âge jugé trop lentement ({fastest:?}) : le PID a été testé avant l'âge ?"
    );
}

/// Invalidation du cache de `pid_alive` (TTL d'une seconde, voir `src/process/alive.rs`).
/// On n'utilise pas de vrai fils : sur une machine chargée, un PID libéré peut être
/// recyclé en quelques secondes, et la valeur rapportée changerait pour de mauvaises
/// raisons. On prend donc un PID fantôme jamais allouable (impair : les PID Windows sont
/// des multiples de 4) — la valeur reste « mort » d'un bout à l'autre, et c'est la
/// **latence** qui prouve l'expiration : dans le TTL la réponse vient du cache (µs),
/// après le TTL elle exige une nouvelle sonde `tasklist` (≥ 50 ms).
#[test]
#[cfg(windows)]
fn the_pid_cache_entry_expires_after_the_ttl() {
    let ghost = 3_000_000_001_u32;
    // Sonde initiale (tasklist, lent) : met « mort » en cache.
    let start = Instant::now();
    assert!(!crate::process::pid_alive(ghost));
    let probe = start.elapsed();
    // Toujours dans le TTL : servi du cache, quasi immédiat.
    let hit = Instant::now();
    assert!(!crate::process::pid_alive(ghost));
    let served = hit.elapsed();
    assert!(
        served < Duration::from_millis(15),
        "réponse servie trop lentement pour venir du cache : {served:?}"
    );
    // Expiration : TTL compté depuis la mise en cache, c'est-à-dire la fin de la sonde.
    let deadline = start + probe + Duration::from_millis(1_400);
    if let Some(rest) = deadline.checked_duration_since(Instant::now()) {
        std::thread::sleep(rest);
    }
    // Après expiration : l'entrée ne peut plus servir, il faut re-sonder tasklist.
    let after = Instant::now();
    assert!(!crate::process::pid_alive(ghost));
    let requeted = after.elapsed();
    assert!(
        requeted >= Duration::from_millis(15),
        "après le TTL, la réponse est encore venue du cache : {requeted:?} — entrée non invalidée ?"
    );
}
