//! Mesures de taille, mémoire et charge de swarm-control (PLAN §5 « Optimisations ») :
//!   1. taille du binaire release (octets et Mio) ;
//!   2. mémoire au repos d'un agent headless (WorkingSet64 sous Windows, RSS sous Linux/macOS) ;
//!   3. (`--load`) campagnes de charge sur une instance isolée (`--headless --port 0`, `fake_cli`) :
//!      - 24 résidents au repos (démarrage, list=24, arrêt), mémoire + fils ;
//!      - 10 tâches parallèles de runners mélangés (claude, hermes, antigravity) ;
//!      - kill pendant un lot SLEEP (temps d'arrêt, 0 processus fake_cli orphelin, mémoire + fils).

use crate::util::{
    ChildGuard, EXE_EXT, TempDir, bytes_to_mib, count_fake_cli, extract_local_url, mcp_call,
    proc_stats, repo_root, run_output, step, utc_now_iso8601, wait_banner,
};
use serde_json::{Value, json};
use std::env;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

fn usage() {
    println!(
        "Usage : cargo xtask measure [--json] [--load]\n  \
         (sans option)    taille du binaire release + mémoire au repos d'un agent headless,\n                   \
         deux lignes prêtes à coller dans le CHANGELOG (stdout)\n  \
         --json           les mêmes mesures en un objet JSON (stdout)\n  \
         --load           campagnes de charge (24 résidents, 10 tâches parallèles, kill pendant un lot)\n  \
         --load --json    résultats des campagnes de charge en un objet JSON (stdout)\n  \
         -h, --help       cette aide\n\
         Ne construit pas : lance `cargo build --release --bin swarm-control --example fake_cli` d'abord."
    );
}

pub fn run(args: &[String]) -> Result<(), String> {
    let mut json_mode = false;
    let mut load_mode = false;
    for arg in args {
        match arg.as_str() {
            "--json" => json_mode = true,
            "--load" => load_mode = true,
            "-h" | "--help" => {
                usage();
                return Ok(());
            }
            other => {
                usage();
                return Err(format!("option inconnue : {other}"));
            }
        }
    }

    let root = repo_root();
    let target_dir =
        env::var("CARGO_TARGET_DIR").map(PathBuf::from).unwrap_or_else(|_| root.join("target"));
    let exe = target_dir.join("release").join(format!("swarm-control{EXE_EXT}"));
    if !exe.is_file() {
        return Err(format!(
            "pas de build release ({}) : le programme ne construit pas, lance `cargo build --release --bin swarm-control --example fake_cli` d'abord.",
            exe.display()
        ));
    }

    let fake_cli = target_dir.join("release").join("examples").join(format!("fake_cli{EXE_EXT}"));
    if load_mode && !fake_cli.is_file() {
        return Err(format!(
            "pas de faux CLI release ({}) : le programme ne construit pas, lance `cargo build --release --bin swarm-control --example fake_cli` d'abord.",
            fake_cli.display()
        ));
    }

    let version = run_output(Command::new(&exe).arg("--version"), "swarm-control --version")?
        .trim()
        .to_string();

    if !load_mode {
        run_idle_measure(&exe, &version, json_mode)
    } else {
        run_load_measure(&exe, &fake_cli, &version, json_mode)
    }
}

fn run_idle_measure(exe: &Path, version: &str, json_mode: bool) -> Result<(), String> {
    step(&format!("taille du binaire release ({})", exe.display()));
    let bytes = fs::metadata(exe).map_err(|e| format!("metadata {} : {e}", exe.display()))?.len();
    let mib = bytes_to_mib(bytes);

    step("mémoire au repos d'un agent headless (workspace temporaire)");
    let tmp = TempDir::new("swarm-measure")?;
    let ws = tmp.path().join("ws");
    let hermes_profile = tmp.path().join("hermes").join("profiles").join("mesure");
    fs::create_dir_all(&ws).map_err(|e| format!("création ws : {e}"))?;
    fs::create_dir_all(&hermes_profile).map_err(|e| format!("création profil hermes : {e}"))?;
    fs::write(
        hermes_profile.join("config.yaml"),
        "model:\n  default: mesure\n  provider: hermes\n",
    )
    .map_err(|e| format!("écriture config.yaml : {e}"))?;

    let log_path = tmp.path().join("banniere.log");
    let log_file = File::create(&log_path).map_err(|e| format!("création log : {e}"))?;

    let mut cmd = Command::new(exe);
    cmd.args(["--agent", "mesure", "--headless", "--workspace"])
        .arg(&ws)
        .args(["--port", "0"])
        .env("HERMES_HOME", tmp.path().join("hermes"))
        .env("TEMP", tmp.path())
        .env("TMP", tmp.path())
        .env("TMPDIR", tmp.path())
        .env("HOME", tmp.path())
        .env("USERPROFILE", tmp.path())
        .env("SWARM_AGENT_PORT", "0")
        .env_remove("SWARM_WORKSPACE")
        .env_remove("OVERMIND_WORKSPACE")
        .stdout(Stdio::null())
        .stderr(Stdio::from(log_file));

    let mut guard = ChildGuard::new(cmd.spawn().map_err(|e| format!("démarrage agent : {e}"))?);
    wait_banner(&mut guard, &log_path, "MCP sur http://127.0.0.1:", Duration::from_secs(10))?;
    thread::sleep(Duration::from_secs(3));

    let pid = guard.id().ok_or_else(|| "PID de l'agent introuvable".to_string())?;
    let (mem_bytes, _) = proc_stats(pid)?;
    let mem_mib = bytes_to_mib(mem_bytes);

    step("arrêt de l'agent et nettoyage du workspace temporaire");
    guard.stop();

    if json_mode {
        let obj = json!({
            "version": version,
            "binary": exe.display().to_string(),
            "bytes": bytes,
            "mib": mib,
            "memory_idle_bytes": mem_bytes,
            "memory_idle_mib": mem_mib,
            "measured_at": utc_now_iso8601(),
        });
        println!("{obj}");
    } else {
        println!(
            "\nÀ coller dans le CHANGELOG :\n\
             - Binaire release ({version}) : {mib:.2} Mio ({bytes} octets)\n\
             - Mémoire au repos d'un agent headless ({version}) : {mem_mib:.2} Mio"
        );
    }
    Ok(())
}

fn stat_json(bytes: u64, threads: u64) -> Value {
    json!({
        "memory_bytes": bytes,
        "memory_mib": bytes_to_mib(bytes),
        "threads": threads,
    })
}

fn run_load_measure(
    exe: &Path,
    fake_cli: &Path,
    version: &str,
    json_mode: bool,
) -> Result<(), String> {
    step("préparation du workspace isolé (--load)");
    let fake_cli_abs = fs::canonicalize(fake_cli).unwrap_or_else(|_| fake_cli.to_path_buf());
    let tmp = TempDir::new("swarm-load")?;
    let ws = tmp.path().join("ws");
    fs::create_dir_all(&ws).map_err(|e| format!("création ws : {e}"))?;
    fs::create_dir_all(tmp.path().join("hermes").join("profiles"))
        .map_err(|e| format!("création hermes/profiles : {e}"))?;

    step("démarrage de l'instance (--headless --port 0)");
    let log_path = tmp.path().join("banniere.log");
    let log_file = File::create(&log_path).map_err(|e| format!("création log : {e}"))?;

    let mut cmd = Command::new(exe);
    cmd.args(["--headless", "--workspace"])
        .arg(&ws)
        .args(["--port", "0"])
        .env("HERMES_HOME", tmp.path().join("hermes"))
        .env("TEMP", tmp.path())
        .env("TMP", tmp.path())
        .env("TMPDIR", tmp.path())
        .env("HOME", tmp.path())
        .env("USERPROFILE", tmp.path())
        .env("SWARM_AGENT_PORT", "0")
        .env("SWARM_SKIP_AGENT_BUILD", "1")
        .env("CLAUDE_BIN", &fake_cli_abs)
        .env("HERMES_BIN", &fake_cli_abs)
        .env("AGY_BIN", &fake_cli_abs)
        .env("ANTHROPIC_AUTH_TOKEN", "measure-token")
        .env_remove("SWARM_WORKSPACE")
        .env_remove("OVERMIND_WORKSPACE")
        .stdout(Stdio::null())
        .stderr(Stdio::from(log_file));

    let mut guard = ChildGuard::new(cmd.spawn().map_err(|e| format!("démarrage instance : {e}"))?);
    let banner =
        wait_banner(&mut guard, &log_path, "MCP sur http://127.0.0.1:", Duration::from_secs(10))?;
    let mcp_url = extract_local_url(&banner, "MCP sur ")
        .ok_or_else(|| "URL MCP introuvable dans la bannière".to_string())?;
    let pid = guard.id().ok_or_else(|| "PID de l'instance introuvable".to_string())?;

    thread::sleep(Duration::from_secs(2));
    let (base_bytes, base_threads) = proc_stats(pid)?;

    // ---- Campagne 1 : 24 résidents au repos ----
    step("campagne 1 : 24 résidents au repos");
    let (r24_before_bytes, r24_before_threads) = (base_bytes, base_threads);
    for i in 1..=24 {
        let name = format!("res-{i:02}");
        mcp_call(
            &mcp_url,
            "create_agent",
            &json!({ "name": name, "runner": "claude", "prompt": format!("résident {name}") }),
        )?;
        mcp_call(&mcp_url, "agent_resident", &json!({ "action": "start", "name": name }))?;
    }
    let list_doc = mcp_call(&mcp_url, "agent_resident", &json!({ "action": "list" }))?;
    if list_doc.get("count").and_then(Value::as_u64) != Some(24) {
        return Err(format!("attendu 24 résidents actifs, obtenu : {list_doc}"));
    }

    thread::sleep(Duration::from_secs(1));
    let (r24_active_bytes, r24_active_threads) = proc_stats(pid)?;

    for i in 1..=24 {
        let name = format!("res-{i:02}");
        mcp_call(&mcp_url, "agent_resident", &json!({ "action": "stop", "name": name }))?;
    }
    let list_after = mcp_call(&mcp_url, "agent_resident", &json!({ "action": "list" }))?;
    if list_after.get("count").and_then(Value::as_u64) != Some(0) {
        return Err(format!("attendu 0 résident après arrêt, obtenu : {list_after}"));
    }

    thread::sleep(Duration::from_secs(1));
    let (r24_stopped_bytes, r24_stopped_threads) = proc_stats(pid)?;

    // ---- Campagne 2 : 10 tâches parallèles ----
    step("campagne 2 : 10 tâches parallèles (claude, hermes, antigravity)");
    let (p10_before_bytes, p10_before_threads) = proc_stats(pid)?;
    let tasks_10 = json!({
        "tasks": [
            {"runner":"claude","prompt":"charge t1","taskId":"t1"},
            {"runner":"hermes","prompt":"charge t2","taskId":"t2"},
            {"runner":"antigravity","prompt":"charge t3","taskId":"t3"},
            {"runner":"claude","prompt":"charge t4","taskId":"t4"},
            {"runner":"hermes","prompt":"charge t5","taskId":"t5"},
            {"runner":"antigravity","prompt":"charge t6","taskId":"t6"},
            {"runner":"claude","prompt":"charge t7","taskId":"t7"},
            {"runner":"hermes","prompt":"charge t8","taskId":"t8"},
            {"runner":"antigravity","prompt":"charge t9","taskId":"t9"},
            {"runner":"claude","prompt":"charge t10","taskId":"t10"}
        ]
    });
    let t0 = Instant::now();
    let p10_doc = mcp_call(&mcp_url, "run_agent", &tasks_10)?;
    let p10_wall_ms = t0.elapsed().as_millis() as u64;

    let p10_total = p10_doc.get("total").and_then(Value::as_u64).unwrap_or(0);
    let p10_completed = p10_doc.get("completed").and_then(Value::as_u64).unwrap_or(0);
    let p10_failed = p10_doc.get("failed").and_then(Value::as_u64).unwrap_or(0);
    let p10_duration_ms = p10_doc.get("durationMs").and_then(Value::as_u64).unwrap_or(0);
    if p10_total != 10 || p10_completed != 10 || p10_failed != 0 {
        return Err(format!("lot parallèle invalide : {p10_doc}"));
    }
    let (p10_after_bytes, p10_after_threads) = proc_stats(pid)?;

    // ---- Campagne 3 : kill pendant un lot SLEEP ----
    step("campagne 3 : kill pendant un lot SLEEP");
    for (i, runner) in [(1, "claude"), (2, "hermes"), (3, "antigravity"), (4, "claude")] {
        mcp_call(
            &mcp_url,
            "create_agent",
            &json!({
                "name": format!("kill-{i}"),
                "runner": runner,
                "prompt": format!("agent kill {i}")
            }),
        )?;
    }
    let (k_before_bytes, k_before_threads) = proc_stats(pid)?;

    let tasks_sleep = json!({
        "tasks": [
            {"runner":"claude","agentName":"kill-1","prompt":"SLEEP","taskId":"k1"},
            {"runner":"hermes","agentName":"kill-2","prompt":"SLEEP","taskId":"k2"},
            {"runner":"antigravity","agentName":"kill-3","prompt":"SLEEP","taskId":"k3"},
            {"runner":"claude","agentName":"kill-4","prompt":"SLEEP","taskId":"k4"}
        ]
    });
    let bg_url = mcp_url.clone();
    let bg_handle = thread::spawn(move || mcp_call(&bg_url, "run_agent", &tasks_sleep));

    let mut running_ids = Vec::new();
    for _ in 0..100 {
        let doc = mcp_call(&mcp_url, "run_control", &json!({ "action": "list" }))?;
        running_ids = doc
            .get("runs")
            .and_then(Value::as_array)
            .map(|runs| {
                runs.iter()
                    .filter(|r| {
                        r.get("status").and_then(Value::as_str) == Some("running")
                            && r.get("pid").is_some_and(|p| !p.is_null())
                    })
                    .filter_map(|r| r.get("runId").and_then(Value::as_str).map(String::from))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if running_ids.len() == 4 {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    if running_ids.len() != 4 {
        return Err(format!(
            "attendu 4 runs actifs avec PID avant kill, obtenu {} ({running_ids:?})",
            running_ids.len()
        ));
    }

    let (k_during_bytes, k_during_threads) = proc_stats(pid)?;
    let fake_cli_during = count_fake_cli(pid)?;

    let k_t0 = Instant::now();
    let mut killed_count = 0u64;
    for rid in &running_ids {
        let doc = mcp_call(&mcp_url, "run_control", &json!({ "action": "kill", "runId": rid }))?;
        if doc.get("killed").and_then(Value::as_bool) == Some(true) {
            killed_count += 1;
        }
    }
    let _ = bg_handle.join();

    for _ in 0..50 {
        let doc = mcp_call(&mcp_url, "run_control", &json!({ "action": "list" }))?;
        let rem_running = doc
            .get("runs")
            .and_then(Value::as_array)
            .map(|runs| {
                runs.iter()
                    .filter(|r| r.get("status").and_then(Value::as_str) == Some("running"))
                    .count()
            })
            .unwrap_or(0);
        let rem_fake = count_fake_cli(pid)?;
        if rem_running == 0 && rem_fake == 0 {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    let kill_duration_ms = k_t0.elapsed().as_millis() as u64;

    let fake_cli_orphans = count_fake_cli(pid)?;
    if fake_cli_orphans != 0 {
        return Err(format!(
            "processus fake_cli orphelin(s) détecté(s) après kill : {fake_cli_orphans}"
        ));
    }
    if killed_count != 4 {
        return Err(format!("attendu 4 runs tués, obtenu : {killed_count}"));
    }

    thread::sleep(Duration::from_secs(1));
    let (k_after_bytes, k_after_threads) = proc_stats(pid)?;

    step("arrêt de l'instance et nettoyage");
    guard.stop();

    let measured_at = utc_now_iso8601();
    let platform = std::env::consts::OS;
    let os_info = format!("{} {}", std::env::consts::OS, std::env::consts::ARCH);

    if json_mode {
        let report = json!({
            "version": version,
            "platform": platform,
            "os": os_info,
            "measured_at": measured_at,
            "baseline": stat_json(base_bytes, base_threads),
            "residents_24": {
                "count": 24,
                "before": stat_json(r24_before_bytes, r24_before_threads),
                "active": stat_json(r24_active_bytes, r24_active_threads),
                "after_stop": stat_json(r24_stopped_bytes, r24_stopped_threads),
            },
            "parallel_10": {
                "tasks": p10_total,
                "runners": ["claude", "hermes", "antigravity"],
                "completed": p10_completed,
                "failed": p10_failed,
                "duration_ms": p10_duration_ms,
                "wall_ms": p10_wall_ms,
                "before": stat_json(p10_before_bytes, p10_before_threads),
                "after": stat_json(p10_after_bytes, p10_after_threads),
            },
            "kill_during_batch": {
                "tasks": 4,
                "killed": killed_count,
                "kill_duration_ms": kill_duration_ms,
                "fake_cli_during": fake_cli_during,
                "fake_cli_orphans": fake_cli_orphans,
                "before": stat_json(k_before_bytes, k_before_threads),
                "during": stat_json(k_during_bytes, k_during_threads),
                "after": stat_json(k_after_bytes, k_after_threads),
            },
        });
        println!("{report}");
    } else {
        println!(
            "\nMesures de charge ({version} — {platform}, {os_info} — {measured_at}) :\n\
             - Repos initial (baseline) : {:.2} Mio ({base_bytes} octets), {base_threads} fils\n\
             - 24 résidents au repos :\n  \
               - Avant   : {:.2} Mio, {r24_before_threads} fils\n  \
               - Actifs  : {:.2} Mio, {r24_active_threads} fils (24/24 vérifiés)\n  \
               - Arrêtés : {:.2} Mio, {r24_stopped_threads} fils\n\
             - 10 tâches parallèles (claude + hermes + antigravity) :\n  \
               - Succès  : {p10_completed}/{p10_total} (échecs : {p10_failed})\n  \
               - Durée   : {p10_duration_ms} ms (murale HTTP : {p10_wall_ms} ms)\n  \
               - Avant   : {:.2} Mio, {p10_before_threads} fils\n  \
               - Après   : {:.2} Mio, {p10_after_threads} fils\n\
             - Kill pendant un lot SLEEP (4 tâches) :\n  \
               - Tués    : {killed_count}/4 en {kill_duration_ms} ms (fake_cli pendant : {fake_cli_during}, orphelins : {fake_cli_orphans})\n  \
               - Avant   : {:.2} Mio, {k_before_threads} fils\n  \
               - Pendant : {:.2} Mio, {k_during_threads} fils\n  \
               - Après   : {:.2} Mio, {k_after_threads} fils",
            bytes_to_mib(base_bytes),
            bytes_to_mib(r24_before_bytes),
            bytes_to_mib(r24_active_bytes),
            bytes_to_mib(r24_stopped_bytes),
            bytes_to_mib(p10_before_bytes),
            bytes_to_mib(p10_after_bytes),
            bytes_to_mib(k_before_bytes),
            bytes_to_mib(k_during_bytes),
            bytes_to_mib(k_after_bytes),
        );
    }

    Ok(())
}
