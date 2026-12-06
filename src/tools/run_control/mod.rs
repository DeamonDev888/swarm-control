//! Outil `run_control` : status / stream / wait / kill / list des runs.
//!
//! Un run absent de la mémoire (serveur redémarré depuis) est cherché dans le
//! registre disque (`disk.rs`).

mod args;
mod disk;
mod find;
mod kill;
mod list;
mod snapshot;
mod stream;
mod wait;

use super::errors::invalid;
use super::schema::{config_opt, name_schema, runner_opt};
use crate::config;
use args::ControlArgs;
use litemcp::prelude::*;
use litemcp::zod;

const DESCRIPTION: &str = "Contrôle les runs : status (état + PID + session), stream (sortie en direct, \
    since=timestamp), wait (bloque jusqu'à la fin), kill (arrêt de l'arbre de processus), list (tous les runs).";

pub fn register(builder: ServerBuilder) -> ServerBuilder {
    let schema = zod::object()
        .field("action", zod::enumeration(&["status", "stream", "wait", "kill", "list"]))
        .opt("agentName", name_schema("Agent ciblé"))
        .opt(
            "runId",
            zod::describe(
                "Run ciblé (rendu par run_agent background:true ou par un build)",
                zod::string().min(1),
            ),
        )
        .opt("runner", runner_opt())
        .opt(
            "timeoutMs",
            zod::describe(
                "Délai de wait en ms (défaut 900000, max 3600000)",
                zod::uint().min(1000).max(3_600_000),
            ),
        )
        .opt(
            "sinceTimestamp",
            zod::describe("stream : sortie après ce timestamp (ms)", zod::uint()),
        )
        .opt("config", config_opt())
        .strict();
    builder
        .tool_parse("run_control", DESCRIPTION, schema, handle)
        .annotate("run_control", ToolAnnotations::new().title("Contrôler les runs"))
}

fn handle(args: ControlArgs) -> ToolResult {
    if args.action == "list" {
        return Ok(list::all());
    }
    let workspace = config::workspace_for(args.config.as_deref());
    let Some(run) = find::find_run(&args, &workspace)? else {
        return disk::from_disk(&args, &workspace);
    };
    // Run fini (< 1 h) encore en mémoire : avec agentName seul, un autre run peut tourner
    // ailleurs (sur un résident distant ou sur disque).
    if args.action == "kill"
        && args.run_id.is_none()
        && run.snapshot().status != crate::registry::Status::Running
    {
        if let Some(killed) = disk::kill_if_active(&args, &workspace)? {
            return Ok(killed);
        }
    }
    match args.action.as_str() {
        "status" => Ok(snapshot::to_json(&run.snapshot())),
        "stream" => Ok(stream::stream(&run, &args)),
        "kill" => Ok(kill::kill(&run)),
        "wait" => wait::wait(&run, &args),
        other => Err(invalid(format!(
            "action inconnue '{other}' (status | stream | kill | wait | list)"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::{ControlArgs, handle, register};
    use crate::peers;
    use crate::registry::{self, Outcome, Status};
    use crate::state;
    use litemcp::prelude::ServerBuilder;
    use serde_json::json;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::Duration;

    static SEQ: AtomicU32 = AtomicU32::new(0);

    struct TempWs(PathBuf);

    impl TempWs {
        fn new(tag: &str) -> Self {
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir()
                .join(format!("swarm-runctrl-{tag}-{}-{n}", std::process::id()));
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

    fn nom(prefix: &str) -> String {
        format!("ut-ctrl-{prefix}-{}-{}", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed))
    }

    fn args(action: &str, ws: Option<&Path>) -> ControlArgs {
        ControlArgs {
            action: action.into(),
            agent_name: None,
            run_id: None,
            runner: None,
            config: ws.map(|p| p.display().to_string()),
            timeout_ms: None,
            since_timestamp: None,
        }
    }

    #[test]
    fn register_declare_run_control_et_ses_actions() {
        let token = crate::server::token();
        let builder =
            crate::server::guard(ServerBuilder::new("test-ctrl", "0.1.0"), token.as_deref());
        let bound = register(builder).bind("127.0.0.1:0").unwrap();
        let addr = bound.local_addr().unwrap();
        let srv_handle = bound.handle();
        let thread = std::thread::spawn(move || {
            let _ = bound.serve();
        });

        let list =
            peers::list_tools(&format!("http://{addr}/mcp"), Duration::from_secs(5)).unwrap();
        srv_handle.shutdown();
        let _ = thread.join();

        let outil = list["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == "run_control")
            .expect("run_control enregistré");
        let actions: Vec<&str> = outil["inputSchema"]["properties"]["action"]["enum"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| v.as_str())
            .collect();
        assert_eq!(actions, ["status", "stream", "wait", "kill", "list"]);
    }

    #[test]
    fn list_inclut_un_run_ouvert_en_memoire() {
        let ws = TempWs::new("list");
        let agent = nom("list");
        let run = registry::begin("claude", Some(&agent), &ws.0).unwrap();

        let out = handle(args("list", Some(&ws.0))).unwrap();
        assert!(out["count"].as_u64().unwrap() >= 1);
        let trouve = out["runs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["runId"] == run.run_id && r["agentName"] == agent);
        assert!(trouve, "run absent de list: {out}");

        run.finish(Status::Done, Some(0), Outcome::default());
    }

    #[test]
    fn status_et_stream_lisent_le_run_en_memoire() {
        let ws = TempWs::new("stream");
        let agent = nom("stream");
        let run = registry::begin("claude", Some(&agent), &ws.0).unwrap();
        run.set_pid(4321);
        run.set_session("sess-ctrl");
        run.push_output("un ");
        let t1 = run.snapshot().last_output_at;
        std::thread::sleep(Duration::from_millis(2));
        run.push_output("deux");

        let mut a_status = args("status", Some(&ws.0));
        a_status.run_id = Some(run.run_id.clone());
        let st = handle(a_status).unwrap();
        assert_eq!(st["runId"], run.run_id);
        assert_eq!(st["status"], "running");
        assert_eq!(st["pid"], 4321);
        assert_eq!(st["sessionId"], "sess-ctrl");

        let mut a_stream = args("stream", Some(&ws.0));
        a_stream.agent_name = Some(agent);
        let flux_complet = handle(a_stream).unwrap();
        assert_eq!(flux_complet["isComplete"], false);
        assert_eq!(flux_complet["output"], "un deux");

        let mut a_inc = args("stream", Some(&ws.0));
        a_inc.run_id = Some(run.run_id.clone());
        a_inc.since_timestamp = Some(t1);
        let flux_inc = handle(a_inc).unwrap();
        assert_eq!(flux_inc["output"], "deux");

        run.finish(Status::Done, Some(0), Outcome::default());
        let mut a_fin = args("stream", Some(&ws.0));
        a_fin.run_id = Some(run.run_id.clone());
        assert_eq!(handle(a_fin).unwrap()["isComplete"], true);
    }

    #[test]
    fn kill_sur_un_run_termine_repond_killed_false() {
        let ws = TempWs::new("kill-fini");
        let run = registry::begin("claude", Some(&nom("kf")), &ws.0).unwrap();
        run.finish(Status::Done, Some(0), Outcome::default());

        let mut a = args("kill", Some(&ws.0));
        a.run_id = Some(run.run_id.clone());
        let out = handle(a).unwrap();
        assert_eq!(out["killed"], false);
        assert_eq!(out["reason"], "le run n'est pas en cours");
    }

    #[test]
    fn wait_bloque_jusqu_a_la_fin_du_run_puis_rend_son_snapshot() {
        let ws = TempWs::new("wait");
        let run = registry::begin("claude", Some(&nom("wait")), &ws.0).unwrap();
        let pour_fil = std::sync::Arc::clone(&run);
        let finisseur = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(25));
            pour_fil.finish(
                Status::Done,
                Some(0),
                Outcome { result: "terminé".into(), error: None },
            );
        });

        let mut a = args("wait", Some(&ws.0));
        a.run_id = Some(run.run_id.clone());
        a.timeout_ms = Some(2_000);
        let out = handle(a).unwrap();
        finisseur.join().unwrap();

        assert_eq!(out["status"], "done");
        assert_eq!(out["exitCode"], 0);
        assert_eq!(out["result"], "terminé");
    }

    #[test]
    fn run_absent_de_la_memoire_bascule_sur_le_registre_disque() {
        let ws = TempWs::new("disk");
        let agent = nom("disk");
        state::update(&ws.0, "claude", &agent, |doc| {
            doc["lastRun"] = json!({ "pid": 4242, "status": "done", "exitCode": 0, "ts": 10 });
        })
        .unwrap();

        let mut a = args("status", Some(&ws.0));
        a.agent_name = Some(agent.clone());
        let out = handle(a).unwrap();
        assert_eq!(out["source"], "disk");
        assert_eq!(out["agentName"], agent);
        assert_eq!(out["status"], "done");
    }

    #[test]
    fn arguments_invalides_et_action_inconnue_sont_refuses() {
        let ws = TempWs::new("erreurs");
        let err = handle(args("status", Some(&ws.0))).unwrap_err().message;
        assert!(err.contains("agentName ou runId requis"), "{err}");

        let mut bad_name = args("status", Some(&ws.0));
        bad_name.agent_name = Some("../evasion".into());
        assert!(handle(bad_name).is_err());

        let mut bad_runner = args("status", Some(&ws.0));
        bad_runner.agent_name = Some("alice".into());
        bad_runner.runner = Some("gpt".into());
        assert!(handle(bad_runner).unwrap_err().message.contains("runner inconnu"));

        let run = registry::begin("claude", Some(&nom("act")), &ws.0).unwrap();
        let mut bad_action = args("pause", Some(&ws.0));
        bad_action.run_id = Some(run.run_id.clone());
        let err = handle(bad_action).unwrap_err().message;
        assert!(err.contains("action inconnue 'pause'"), "{err}");
        run.finish(Status::Done, Some(0), Outcome::default());
    }

    #[test]
    fn kill_par_agent_tue_le_run_disque_meme_avec_un_run_local_fini_en_memoire() {
        let ws = TempWs::new("fini-puis-distant");
        let agent = nom("fini-distant");
        let local = registry::begin("claude", Some(&agent), &ws.0).unwrap();
        local.finish(Status::Done, Some(0), Outcome::default());

        let mut enfant = if cfg!(windows) {
            let mut cmd = crate::process::command(Path::new("cmd"));
            cmd.args(["/C", "ping -n 60 127.0.0.1 >nul"]);
            cmd
        } else {
            let mut cmd = crate::process::command(Path::new("sh"));
            cmd.args(["-c", "sleep 60"]);
            cmd
        };
        let mut enfant = enfant
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        state::update(&ws.0, "claude", &agent, |doc| {
            doc["lastRun"] = json!({
                "runId": "run-autre-instance",
                "pid": enfant.id(),
                "status": "running",
                "ts": crate::store::now_ms(),
            });
        })
        .unwrap();

        let mut a = args("kill", Some(&ws.0));
        a.agent_name = Some(agent.clone());
        let out = handle(a).unwrap();
        assert_eq!(out["killed"], true, "{out}");
        assert_eq!(out["source"], "disk", "{out}");

        let echeance = std::time::Instant::now() + Duration::from_secs(10);
        while enfant.try_wait().unwrap().is_none() && std::time::Instant::now() < echeance {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(enfant.try_wait().unwrap().is_some(), "le process distant doit être mort");
        assert_eq!(state::read(&ws.0, "claude", &agent)["lastRun"]["status"], "failed");
    }
}
