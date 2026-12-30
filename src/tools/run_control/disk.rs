//! Run absent de la mémoire : repli sur l'état de l'agent sur disque.
//!
//! Le run tourne dans une autre instance, ou le serveur a redémarré depuis son
//! lancement : on connaît son PID et son statut, pas sa sortie.

use super::args::ControlArgs;
use crate::agents::Runner;
use crate::process::{self, Liveness};
use crate::tools::errors::invalid;
use crate::{owners, peers, registry, residents};
use litemcp::prelude::{ToolError, ToolResult};
use serde_json::{Value, json};
use std::path::Path;
use std::time::{Duration, Instant};

const STOP_TIMEOUT: Duration = Duration::from_secs(15);
const GRACE: Duration = Duration::from_secs(10);

struct StopOutcome {
    stopped: bool,
    cleared: usize,
}

pub fn from_disk(args: &ControlArgs, workspace: &Path) -> ToolResult {
    if let Some(id) = args.run_id.as_deref() {
        let Some((runner, name, entry)) = registry::disk_entry_by_run_id(workspace, id) else {
            return Err(invalid(format!("run introuvable: {id}")));
        };
        if args.agent_name.as_deref().is_some_and(|a| a != name)
            || args.runner.as_deref().is_some_and(|r| r != runner)
        {
            return Err(invalid(format!("run introuvable: {id}")));
        }
        return apply(args, workspace, &runner, &name, &entry, true);
    }
    let Some(name) = args.agent_name.as_deref() else {
        return Err(invalid("run introuvable: ?"));
    };
    let Some((runner, entry)) = registry::disk_entry(workspace, name, args.runner.as_deref())
    else {
        if args.action == "kill"
            && let Some(stopped) = try_stop_residents(workspace, name, args.runner.as_deref(), None)
        {
            return Ok(stopped);
        }
        return Err(invalid(format!("aucun run connu pour l'agent '{name}'")));
    };
    apply(args, workspace, &runner, name, &entry, false)
}

/// Tente d'arrêter un run actif ailleurs (sur disque ou sur un résident) quand la mémoire
/// locale ne garde qu'un run déjà terminé pour `agentName`. Rend `Ok(None)` si rien n'est actif.
pub fn kill_if_active(args: &ControlArgs, workspace: &Path) -> Result<Option<Value>, ToolError> {
    let Some(name) = args.agent_name.as_deref() else {
        return Ok(None);
    };
    let mut skip_runner = None;
    if let Some((runner, entry)) = registry::disk_entry(workspace, name, args.runner.as_deref()) {
        let out = kill(workspace, &runner, name, &inspect(&entry), false);
        if out.get("killed").and_then(Value::as_bool) == Some(true) {
            return Ok(Some(out));
        }
        skip_runner = Some(runner);
    }
    Ok(try_stop_residents(workspace, name, args.runner.as_deref(), skip_runner.as_deref()))
}

/// Un run relu sur disque et l'état de son process.
struct DiskRun<'a> {
    pid: Option<u32>,
    /// Heure de démarrage écrite avec le PID (absente d'une version antérieure).
    start: Option<&'a str>,
    process: Liveness,
    /// Statut écrit, ou « orphaned » si le process d'un run « running » est mort.
    status: &'a str,
}

impl DiskRun<'_> {
    fn now(&self) -> Liveness {
        self.pid.map_or(Liveness::Dead, |pid| process::liveness(pid, self.start))
    }
}

fn inspect(entry: &Value) -> DiskRun<'_> {
    let (pid, start, process) = match registry::run_process(entry) {
        Some((pid, start, process)) => (Some(pid), start, process),
        None => (None, None, Liveness::Dead),
    };
    let recorded = entry.get("status").and_then(Value::as_str).unwrap_or("unknown");
    let orphaned = recorded == "running" && process == Liveness::Dead;
    DiskRun { pid, start, process, status: if orphaned { "orphaned" } else { recorded } }
}

fn apply(
    args: &ControlArgs,
    workspace: &Path,
    runner: &str,
    name: &str,
    entry: &Value,
    by_run_id: bool,
) -> ToolResult {
    let run = inspect(entry);
    match args.action.as_str() {
        "status" | "stream" | "wait" => Ok(describe(name, &run, entry)),
        "kill" => Ok(kill(workspace, runner, name, &run, by_run_id)),
        other => Err(ToolError::invalid_input(format!("action inconnue '{other}'"))),
    }
}

fn describe(name: &str, run: &DiskRun, entry: &Value) -> Value {
    // `null` : le système n'a pas permis de trancher.
    let alive = match run.process {
        Liveness::Alive => Some(true),
        Liveness::Dead => Some(false),
        Liveness::Unknown => None,
    };
    json!({
        "source": "disk",
        "agentName": name,
        "pid": run.pid,
        "status": run.status,
        "alive": alive,
        "sessionId": entry.get("id"),
        "note": "run hors de ce process (autre instance ou serveur redémarré) : pas de sortie en direct disponible",
    })
}

fn kill(workspace: &Path, runner: &str, agent: &str, run: &DiskRun, by_run_id: bool) -> Value {
    let running = run.status == "running";
    // Un état inconnu ne suffit pas pour tuer.
    let killable = running && run.process == Liveness::Alive;
    // Si le run visé par `runId` est déjà terminé, on ne touche pas à un éventuel résident actif.
    let stop = if !by_run_id || killable { stop_host(workspace, runner, agent) } else { None };
    if let Some(pid) = run.pid.filter(|_| killable) {
        if let Some(outcome) = &stop
            && outcome.stopped
        {
            wait_disk_stop(workspace, runner, agent, run);
            if run.now() == Liveness::Alive {
                process::kill_tree(pid);
                registry::mark_killed(workspace, runner, agent);
            }
            return json!({
                "killed": true,
                "pid": pid,
                "source": "disk",
                "cleared": outcome.cleared,
            });
        }
        // Rejugé juste avant : l'appel à l'hôte a pu durer, et le PID changer de main.
        if run.now() == Liveness::Alive {
            process::kill_tree(pid);
            registry::mark_killed(workspace, runner, agent);
            let mut out = json!({ "killed": true, "pid": pid, "source": "disk" });
            if let Some(outcome) = stop {
                out["cleared"] = json!(outcome.cleared);
            }
            return out;
        }
    }
    if let Some(outcome) = stop.filter(|o| o.stopped || o.cleared > 0) {
        return json!({
            "killed": true,
            "source": "resident",
            "agentName": agent,
            "stopped": outcome.stopped,
            "cleared": outcome.cleared,
        });
    }
    let reason = if running && run.now() == Liveness::Unknown {
        "état du process inconnu : rien n'a été tué, réessaie"
    } else {
        "aucun process vivant"
    };
    json!({ "killed": false, "reason": reason, "status": run.status })
}

fn stop_host(workspace: &Path, runner: &str, agent: &str) -> Option<StopOutcome> {
    if let Some(ctx) = Runner::parse(runner).and_then(|r| residents::ctx_of(agent, r)) {
        let cleared = ctx.clear_queue("CANCELLED: file vidée par stop.");
        let stopped = ctx.kill_current();
        return Some(StopOutcome { stopped, cleared });
    }
    let host = owners::host_of(workspace, runner, agent)?;
    let url = host.url.as_deref()?;
    let reply = peers::call_tool(url, "stop", json!({ "clearQueue": true }), STOP_TIMEOUT).ok()?;
    let stopped = reply.get("stopped").and_then(Value::as_bool).unwrap_or(false);
    let cleared = reply.get("cleared").and_then(Value::as_u64).unwrap_or(0) as usize;
    Some(StopOutcome { stopped, cleared })
}

fn wait_disk_stop(workspace: &Path, runner: &str, agent: &str, run: &DiskRun) {
    let deadline = Instant::now() + GRACE;
    while Instant::now() < deadline {
        let still_running = registry::disk_entry(workspace, agent, Some(runner))
            .is_some_and(|(_, e)| e.get("status").and_then(Value::as_str) == Some("running"));
        if !still_running && run.now() == Liveness::Dead {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    if run.now() == Liveness::Dead {
        registry::mark_killed(workspace, runner, agent);
    }
}

fn try_stop_residents(
    workspace: &Path,
    agent: &str,
    runner: Option<&str>,
    skip: Option<&str>,
) -> Option<Value> {
    let candidates: Vec<&str> = runner.map_or_else(|| Runner::ALL_NAMES.to_vec(), |r| vec![r]);
    for r in candidates {
        if skip == Some(r) {
            continue;
        }
        if let Some(outcome) = stop_host(workspace, r, agent)
            && (outcome.stopped || outcome.cleared > 0)
        {
            return Some(json!({
                "killed": true,
                "source": "resident",
                "agentName": agent,
                "stopped": outcome.stopped,
                "cleared": outcome.cleared,
            }));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::from_disk;
    use crate::process;
    use crate::registry;
    use crate::store::now_ms;
    use crate::tools::run_control::args::ControlArgs;
    use litemcp::prelude::ToolResult;
    use serde_json::{Value, json};
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::{Duration, Instant};

    static SEQ: AtomicU32 = AtomicU32::new(0);

    /// Workspace temporaire unique (pid + rang), supprimé à la fin du test.
    struct TempWs(PathBuf);

    impl TempWs {
        fn new(tag: &str) -> Self {
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let dir =
                std::env::temp_dir().join(format!("swarm-disque-{tag}-{}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            TempWs(dir)
        }
    }

    impl Drop for TempWs {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn args(action: &str, agent: Option<&str>) -> ControlArgs {
        ControlArgs {
            action: action.into(),
            agent_name: agent.map(String::from),
            run_id: None,
            runner: None,
            config: None,
            timeout_ms: None,
            since_timestamp: None,
        }
    }

    /// Dernier run de `agent` sur disque (et sa session), comme un serveur l'aurait écrit.
    fn dernier_run(ws: &Path, runner: &str, agent: &str, run: Value) {
        crate::state::update(ws, runner, agent, |doc| {
            doc["lastRun"] = run.clone();
            doc["session"] = json!({ "id": format!("s-{agent}"), "ts": now_ms() });
        })
        .unwrap();
    }

    /// Message d'un outil refusé.
    fn refusal(result: ToolResult) -> String {
        result.expect_err("refusé").message
    }

    /// Commande système inoffensive qui dort (jamais un CLI d'agent).
    fn dort() -> Command {
        let mut cmd = if cfg!(windows) {
            let script = "ping -n 60 127.0.0.1 >nul";
            let mut cmd = process::command(Path::new("cmd"));
            cmd.args(["/C", script]);
            cmd
        } else {
            let mut cmd = process::command(Path::new("sh"));
            cmd.args(["-c", "sleep 60"]);
            cmd
        };
        cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        cmd
    }

    #[test]
    fn sans_agent_le_run_est_introuvable_et_sans_run_l_agent_n_a_rien() {
        let ws = TempWs::new("introuvable");
        assert!(refusal(from_disk(&args("status", None), &ws.0)).contains("run introuvable: ?"));
        let mut avec_id = args("status", None);
        avec_id.run_id = Some("run-7".into());
        assert!(refusal(from_disk(&avec_id, &ws.0)).contains("run introuvable: run-7"));
        let rien = refusal(from_disk(&args("kill", Some("personne")), &ws.0));
        assert!(rien.contains("aucun run connu pour l'agent 'personne'"), "{rien}");
        // Un agent connu d'un runner seulement : rien sous l'autre.
        dernier_run(&ws.0, "claude", "alice", json!({ "pid": 4242, "status": "done", "ts": 1 }));
        let mut hermes = args("status", Some("alice"));
        hermes.runner = Some("hermes".into());
        assert!(
            refusal(from_disk(&hermes, &ws.0)).contains("aucun run connu pour l'agent 'alice'")
        );
    }

    #[test]
    fn un_run_termine_est_decrit_depuis_le_disque() {
        let ws = TempWs::new("termine");
        dernier_run(
            &ws.0,
            "claude",
            "bob",
            // PID impossible (au-delà de `pid_max`) : jamais vivant, quel que soit le runner.
            json!({ "pid": 2_000_000_000u32, "status": "done", "exitCode": 0, "ts": 5 }),
        );
        let corps = from_disk(&args("status", Some("bob")), &ws.0).unwrap();
        assert_eq!(corps["source"], "disk");
        assert_eq!(corps["agentName"], "bob");
        assert_eq!(corps["pid"], 2_000_000_000u32);
        assert_eq!(corps["status"], "done");
        assert_eq!(corps["alive"], false, "un PID mort n'est pas vivant");
        assert_eq!(corps["sessionId"], "s-bob", "la session vient du fichier d'état");
        assert!(corps["note"].as_str().unwrap().contains("pas de sortie en direct"), "{corps}");
        // `stream` et `wait` rendent la même description : sans run en mémoire, pas de sortie à suivre.
        assert_eq!(from_disk(&args("stream", Some("bob")), &ws.0).unwrap(), corps);
        assert_eq!(from_disk(&args("wait", Some("bob")), &ws.0).unwrap(), corps);
        // Sans statut écrit : « unknown », jamais un silence.
        dernier_run(&ws.0, "claude", "bob", json!({ "pid": 4242 }));
        assert_eq!(from_disk(&args("status", Some("bob")), &ws.0).unwrap()["status"], "unknown");
    }

    #[test]
    fn un_run_running_au_pid_mort_est_orphelin_et_pas_tuable() {
        let ws = TempWs::new("orphelin");
        dernier_run(
            &ws.0,
            "claude",
            "carl",
            json!({ "pid": u32::MAX, "status": "running", "ts": 1 }),
        );
        let corps = from_disk(&args("status", Some("carl")), &ws.0).unwrap();
        assert_eq!(corps["status"], "orphaned");
        assert_eq!(corps["alive"], false);
        let tue = from_disk(&args("kill", Some("carl")), &ws.0).unwrap();
        assert_eq!(tue["killed"], false);
        assert_eq!(tue["reason"], "aucun process vivant");
        assert_eq!(tue["status"], "orphaned");
        // Rien n'a été réécrit sur disque.
        let (_, entree) = registry::disk_entry(&ws.0, "carl", None).unwrap();
        assert_eq!(entree["status"], "running");
    }

    #[test]
    fn un_run_vivant_est_tue_puis_marque_sur_disque() {
        let ws = TempWs::new("tuer");
        let mut enfant = dort().spawn().unwrap();
        dernier_run(
            &ws.0,
            "claude",
            "dana",
            json!({ "pid": enfant.id(), "status": "running", "ts": 1 }),
        );
        let tue = from_disk(&args("kill", Some("dana")), &ws.0).unwrap();
        assert_eq!(tue["killed"], true);
        assert_eq!(tue["pid"], enfant.id());
        assert_eq!(tue["source"], "disk");
        // Le process est bien mort (attendu, pas laissé orphelin) et le dernier run est
        // marqué arrêté.
        let echeance = Instant::now() + Duration::from_secs(10);
        while enfant.try_wait().unwrap().is_none() && Instant::now() < echeance {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(enfant.try_wait().unwrap().is_some(), "le process dort encore");
        let (_, entree) = registry::disk_entry(&ws.0, "dana", None).unwrap();
        assert_eq!(entree["status"], "failed", "sur disque, tué se dit failed");
        assert!(entree["exitCode"].is_null());
        assert!(entree["lastOutputAt"].as_u64().is_some());
    }

    /// Le PID du run a été repris par un autre process : rien à tuer, surtout pas lui.
    #[test]
    fn un_pid_recycle_n_est_jamais_tue() {
        let ws = TempWs::new("recycle");
        let mut enfant = dort().spawn().unwrap();
        let pid = enfant.id();
        let run =
            |start: &str| json!({ "pid": pid, "pidStart": start, "status": "running", "ts": 1 });
        dernier_run(&ws.0, "claude", "hal", run("autre process"));
        let corps = from_disk(&args("status", Some("hal")), &ws.0).unwrap();
        let refus = from_disk(&args("kill", Some("hal")), &ws.0).unwrap();
        let indemne = enfant.try_wait().unwrap().is_none();
        // Avec la bonne heure, le même process est bien celui du run.
        dernier_run(&ws.0, "claude", "hal", run(&process::start_of(pid).unwrap()));
        let tue = from_disk(&args("kill", Some("hal")), &ws.0).unwrap();
        let _ = enfant.kill();
        enfant.wait().unwrap();
        assert_eq!((&corps["status"], &corps["alive"]), (&json!("orphaned"), &json!(false)));
        assert_eq!(refus["killed"], false);
        assert_eq!(refus["reason"], "aucun process vivant");
        assert!(indemne, "le process qui a repris le PID a été tué");
        assert_eq!(tue["killed"], true);
    }

    #[test]
    fn un_etat_inconnu_n_est_ni_orphelin_ni_tue() {
        let ws = TempWs::new("inconnu");
        let run = json!({ "pid": process::PID_INCONNU, "status": "running", "ts": 1 });
        dernier_run(&ws.0, "claude", "ivy", run);
        let corps = from_disk(&args("status", Some("ivy")), &ws.0).unwrap();
        assert_eq!((&corps["status"], &corps["alive"]), (&json!("running"), &Value::Null));
        let refus = from_disk(&args("kill", Some("ivy")), &ws.0).unwrap();
        assert_eq!(refus["killed"], false);
        assert!(refus["reason"].as_str().unwrap().contains("inconnu"), "{refus}");
        let (_, entree) = registry::disk_entry(&ws.0, "ivy", None).unwrap();
        assert_eq!(entree["status"], "running", "rien n'a été réécrit");
    }

    #[test]
    fn une_action_inconnue_est_refusee() {
        let ws = TempWs::new("action");
        dernier_run(&ws.0, "claude", "erin", json!({ "pid": 4242, "status": "done", "ts": 1 }));
        let err = refusal(from_disk(&args("hop", Some("erin")), &ws.0));
        assert!(err.contains("action inconnue 'hop'"), "{err}");
    }

    #[test]
    fn status_et_kill_sur_disque_fonctionnent_avec_run_id_seul() {
        let ws = TempWs::new("runid-seul");
        let mut enfant = dort().spawn().unwrap();
        dernier_run(
            &ws.0,
            "hermes",
            "fay",
            json!({ "runId": "run-distant-1", "pid": enfant.id(), "status": "running", "ts": 5 }),
        );

        let mut a_status = args("status", None);
        a_status.run_id = Some("run-distant-1".into());
        let st = from_disk(&a_status, &ws.0).unwrap();
        assert_eq!(st["source"], "disk");
        assert_eq!(st["agentName"], "fay");
        assert_eq!(st["status"], "running");
        assert_eq!(st["alive"], true);

        let mut a_kill = args("kill", None);
        a_kill.run_id = Some("run-distant-1".into());
        let tue = from_disk(&a_kill, &ws.0).unwrap();
        assert_eq!(tue["killed"], true);
        assert_eq!(tue["pid"], enfant.id());
        assert_eq!(tue["source"], "disk");

        let echeance = Instant::now() + Duration::from_secs(10);
        while enfant.try_wait().unwrap().is_none() && Instant::now() < echeance {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(enfant.try_wait().unwrap().is_some(), "le process dort encore");
        let (_, entree) = registry::disk_entry(&ws.0, "fay", Some("hermes")).unwrap();
        assert_eq!(entree["status"], "failed");
    }

    #[test]
    fn kill_if_active_retourne_none_si_rien_ne_tourne_et_tue_sinon() {
        let ws = TempWs::new("kill-active");
        dernier_run(
            &ws.0,
            "claude",
            "gus",
            json!({ "runId": "run-fini", "pid": 4242, "status": "done", "ts": 1 }),
        );
        assert_eq!(super::kill_if_active(&args("kill", Some("gus")), &ws.0).unwrap(), None);

        let mut enfant = dort().spawn().unwrap();
        dernier_run(
            &ws.0,
            "claude",
            "gus",
            json!({ "runId": "run-actif", "pid": enfant.id(), "status": "running", "ts": 2 }),
        );
        let tue = super::kill_if_active(&args("kill", Some("gus")), &ws.0)
            .unwrap()
            .expect("run actif tué");
        assert_eq!(tue["killed"], true);
        assert_eq!(tue["source"], "disk");

        let echeance = Instant::now() + Duration::from_secs(10);
        while enfant.try_wait().unwrap().is_none() && Instant::now() < echeance {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(enfant.try_wait().unwrap().is_some());
    }
}
