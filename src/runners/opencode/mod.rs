//! Runner OpenCode CLI : `opencode run --format json [--session <id>] [--model <p/m>] <prompt>`.

mod args;
mod envelope;
mod plan;

use super::{RunRequest, RunResult};
use crate::registry::LiveRun;
use crate::{binaries, config, process};
use litemcp::cancel::CancelToken;
use plan::Plan;
use std::process::Command;
use std::sync::Arc;

pub fn run(
    req: &RunRequest,
    live: &Arc<LiveRun>,
    resume: Option<&str>,
    cancel: Option<&CancelToken>,
) -> RunResult {
    let plan = match plan::build(req, resume) {
        Ok(plan) => plan,
        Err(result) => return result,
    };
    let mut result = run_plan(req, &plan, live, cancel);
    if envelope::is_exhausted(&result) && !live.kill_requested() {
        for fb in &plan.fallback_models {
            if live.kill_requested() || cancel.is_some_and(|c| c.is_cancelled()) {
                break;
            }
            crate::debug!(
                "opencode exhaust sur {} -> bascule vers fallback {}",
                plan.model.as_deref().unwrap_or("(défaut)"),
                fb
            );
            let fb_plan = plan.with_model(fb);
            result = run_plan(req, &fb_plan, live, cancel);
            if !envelope::is_exhausted(&result) {
                break;
            }
        }
    }
    result
}

fn run_plan(
    req: &RunRequest,
    plan: &Plan,
    live: &Arc<LiveRun>,
    cancel: Option<&CancelToken>,
) -> RunResult {
    crate::debug!(
        "commande {}",
        crate::debug::command_line(&binaries::opencode_binary(), &plan.args)
    );
    let output = match process::run(command(req, plan), None, live, plan.timeout, cancel) {
        Ok(output) => output,
        Err(e) => return spawn_error(&e),
    };
    envelope::parse(&output, plan.timeout, plan.model.clone())
}

fn command(req: &RunRequest, plan: &Plan) -> Command {
    let mut cmd = process::command(&binaries::opencode_binary());
    cmd.args(&plan.args).current_dir(&plan.cwd);
    for (k, v) in &config::get().dotenv() {
        cmd.env(k, v);
    }
    for (k, v) in &plan.env {
        if let Some(s) = v.as_str() {
            cmd.env(k, s);
        }
    }
    cmd.env("SWARM_RUNNER", "opencode");
    if let Some(name) = &req.agent {
        cmd.env("SWARM_AGENT_NAME", name);
    }
    cmd
}

fn spawn_error(e: &str) -> RunResult {
    RunResult::err(format!(
        "SPAWN_ERROR: {e} (binaire: {}). Définis OPENCODE_BIN si `opencode` est ailleurs.",
        binaries::opencode_binary().display()
    ))
}

#[cfg(test)]
mod tests {
    use super::{command, plan, run, spawn_error};
    use crate::agents::{Runner, opencode_settings_path};
    use crate::binaries::opencode_binary;
    use crate::registry::{self, LiveRun, Outcome, Status};
    use crate::runners::RunRequest;
    use crate::store::write_json_atomic;
    use serde_json::{Value, json};
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU32, Ordering};

    static SEQ: AtomicU32 = AtomicU32::new(0);

    fn nom() -> String {
        format!("oc-ut-{}-{}", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed))
    }

    struct TempWs(PathBuf);

    impl TempWs {
        fn new(tag: &str) -> Self {
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let dir =
                std::env::temp_dir().join(format!("swarm-oc-mod-{tag}-{}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            TempWs(dir)
        }

        fn requete(&self, agent: Option<&str>) -> RunRequest {
            RunRequest {
                runner: Runner::Opencode,
                generic: None,
                prompt: "un tour".into(),
                agent: agent.map(String::from),
                session_id: None,
                auto_resume: true,
                model: None,
                provider: None,
                cwd: None,
                workspace: self.0.clone(),
            }
        }
    }

    impl Drop for TempWs {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn settings(ws: &Path, name: &str, value: &Value) {
        write_json_atomic(&opencode_settings_path(ws, name), value).unwrap();
    }

    fn fermer(live: &LiveRun) {
        live.finish(Status::Done, Some(0), Outcome::default());
    }

    fn envs(cmd: &std::process::Command) -> HashMap<String, String> {
        cmd.get_envs()
            .map(|(k, v)| {
                (
                    k.to_string_lossy().into_owned(),
                    v.map(|v| v.to_string_lossy().into_owned()).unwrap_or_default(),
                )
            })
            .collect()
    }

    #[test]
    fn missing_agent_is_rejected_before_spawning() {
        let ws = TempWs::new("absent");
        let agent = nom();
        let live = registry::begin("opencode", Some(&agent), &ws.0).unwrap();
        let req = ws.requete(Some(&agent));

        let result = run(&req, &live, None, None);
        let err = result.error.expect("erreur attendue");
        assert!(err.contains(&agent) && err.contains("introuvable"), "{err}");
        fermer(&live);
    }

    #[test]
    fn command_sets_binary_args_cwd_and_env() {
        let ws = TempWs::new("cmd");
        let agent = nom();
        settings(
            &ws.0,
            &agent,
            &json!({
                "model": "anthropic/claude-sonnet-4-5",
                "env": { "CUSTOM_KEY": "val-1" },
                "agent": agent,
                "runner": "opencode",
            }),
        );
        crate::config::init(Some(ws.0.clone()));

        let req = ws.requete(Some(&agent));
        let built = plan::build(&req, Some("ses_7")).expect("plan");
        let cmd = command(&req, &built);
        // Un lanceur npm (`.cmd`) est remplacé par le programme qu'il désigne.
        let launched = crate::process::command(&opencode_binary());
        assert_eq!(cmd.get_program(), launched.get_program());
        let vars = envs(&cmd);
        assert_eq!(vars.get("SWARM_RUNNER").map(String::as_str), Some("opencode"));
        assert_eq!(vars.get("SWARM_AGENT_NAME").map(String::as_str), Some(agent.as_str()));
        assert_eq!(vars.get("CUSTOM_KEY").map(String::as_str), Some("val-1"));
        assert!(vars.contains_key("OPENCODE_CONFIG_CONTENT"));
    }

    #[test]
    fn spawn_error_names_opencode_bin() {
        let err = spawn_error("os error 2").error.unwrap();
        assert!(
            err.starts_with("SPAWN_ERROR: os error 2") && err.contains("OPENCODE_BIN"),
            "{err}"
        );
    }
}
