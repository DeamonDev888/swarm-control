//! Runner Grokbot CLI : `grokbot -p <prompt> --output-format json [--resume <id>]`, ou
//! `grokbot ask <prompt> --json` pour le paquet npm (voir [`dialect`]).

mod args;
mod dialect;
mod envelope;
mod plan;

use super::{RunRequest, RunResult};
use crate::registry::LiveRun;
use crate::{binaries, config, process};
use dialect::Dialect;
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
    let dialect = dialect::of(&binaries::grokbot_binary());
    let plan = match plan::build(dialect, req, resume) {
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
                "grokbot exhaust sur {} -> bascule vers fallback {}",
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
    if dialect == Dialect::Ask {
        // Identifiant de conversation que ce CLI ne sait pas reprendre : ne pas l'annoncer
        // comme une session.
        result.session_id = None;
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
        crate::debug::command_line(&binaries::grokbot_binary(), &plan.args)
    );
    let output = match process::run(command(req, plan), None, live, plan.timeout, cancel) {
        Ok(output) => output,
        Err(e) => return spawn_error(&e),
    };
    envelope::parse(&output, plan.timeout, plan.model.clone())
}

fn command(req: &RunRequest, plan: &Plan) -> Command {
    let mut cmd = process::command(&binaries::grokbot_binary());
    cmd.args(&plan.args).current_dir(&plan.cwd);
    for (k, v) in &config::get().dotenv() {
        cmd.env(k, v);
    }
    for (k, v) in &plan.env {
        if let Some(s) = v.as_str() {
            cmd.env(k, s);
        }
    }
    cmd.env("SWARM_RUNNER", "grokbot");
    if let Some(name) = &req.agent {
        cmd.env("SWARM_AGENT_NAME", name);
    }
    cmd
}

fn spawn_error(e: &str) -> RunResult {
    RunResult::err(format!(
        "SPAWN_ERROR: {e} (binaire: {}). Définis GROKBOT_BIN si `grokbot` est ailleurs.",
        binaries::grokbot_binary().display()
    ))
}
