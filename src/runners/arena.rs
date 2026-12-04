//! Runner AgentArena : `arena swarm turn <agent>`, prompt sur stdin.
//!
//! La conversation de saison vit dans Postgres (côté arena) : la session rendue
//! (`arena-s<saison>-<agent>`) n'est qu'une étiquette, la reprise est implicite. Le prompt
//! est soit une enveloppe `arena-turn/1` du conductor (tick, réveil, compaction : le
//! `result` est alors un JSON lu par le conductor), soit un message libre d'un opérateur
//! (MCP Control, `ask`) : le `result` est le texte final de l'agent.

use super::{RunRequest, RunResult};
use crate::agents::arena::cli;
use crate::process::{self, End};
use crate::registry::LiveRun;
use litemcp::cancel::CancelToken;
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;

/// Plafond d'un tour (le conductor borne déjà un tick à 5 min ; marge pour les outils).
const DEFAULT_TIMEOUT_SECS: u64 = 900;

pub fn run(
    req: &RunRequest,
    live: &Arc<LiveRun>,
    _resume: Option<&str>,
    cancel: Option<&CancelToken>,
) -> RunResult {
    let Some(agent) = req.agent.as_deref() else {
        return RunResult::err(
            "INVALID_INPUT: le runner arena exige agentName (agent de l'arène).",
        );
    };
    let mut cmd = cli::command(&["turn", agent]);
    cmd.current_dir(req.working_dir());
    cmd.env("SWARM_RUNNER", "arena").env("SWARM_AGENT_NAME", agent);
    let timeout = Duration::from_secs(
        crate::config::var("ARENA_TURN_TIMEOUT_SECS")
            .and_then(|v| v.trim().parse().ok())
            .filter(|&s: &u64| s > 0)
            .unwrap_or(DEFAULT_TIMEOUT_SECS),
    );
    let output = match process::run(cmd, Some(&req.prompt), live, timeout, cancel) {
        Ok(o) => o,
        Err(e) => {
            return RunResult::err(format!(
                "SPAWN_ERROR: {e} (binaire: {}). Définis ARENA_BIN si `arena` est ailleurs.",
                crate::binaries::arena_binary().display()
            ));
        }
    };
    parse(&output.stdout, &output.stderr, output.code, &output.end, timeout)
}

fn parse(stdout: &str, stderr: &str, code: Option<i32>, end: &End, timeout: Duration) -> RunResult {
    let raw = format!("{stdout}\n{stderr}");
    match end {
        End::TimedOut => {
            return RunResult {
                error: Some(format!("TIMEOUT: tour arena au-delà de {} s", timeout.as_secs())),
                raw,
                ..Default::default()
            };
        }
        End::Killed | End::Cancelled => {
            return RunResult {
                error: Some("KILLED: tour arena interrompu".into()),
                raw,
                ..Default::default()
            };
        }
        End::Exited => {}
    }
    let parsed = cli::last_json_line(stdout);
    let field = |k: &str| {
        parsed
            .as_ref()
            .and_then(|v| v.get(k))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(String::from)
    };
    let error = field("error").or_else(|| {
        (code != Some(0) || parsed.is_none()).then(|| {
            let tail: Vec<&str> = stderr.trim().lines().rev().take(6).collect();
            let tail: Vec<&str> = tail.into_iter().rev().collect();
            format!("arena swarm turn a échoué (code {code:?}) : {}", tail.join("\n"))
        })
    });
    RunResult {
        result: field("result").unwrap_or_default(),
        session_id: field("session_id"),
        error,
        raw,
        model: None,
    }
}

#[cfg(test)]
mod tests {
    use super::parse;
    use crate::process::End;
    use std::time::Duration;

    const T: Duration = Duration::from_secs(9);

    #[test]
    fn un_tour_reussi_rend_result_et_session() {
        let r = parse(
            "log\n{\"result\":\"{\\\"kind\\\":\\\"compact\\\"}\",\"session_id\":\"arena-s1-trade2\"}\n",
            "",
            Some(0),
            &End::Exited,
            T,
        );
        assert!(r.error.is_none(), "{:?}", r.error);
        assert_eq!(r.result, "{\"kind\":\"compact\"}");
        assert_eq!(r.session_id.as_deref(), Some("arena-s1-trade2"));
    }

    #[test]
    fn les_echecs_sont_nommes() {
        let r = parse("", "Error: unknown agent `x`", Some(1), &End::Exited, T);
        assert!(r.error.unwrap().contains("unknown agent"));
        let r = parse(
            "{\"result\":\"\",\"error\":\"empty operator message\"}",
            "",
            Some(0),
            &End::Exited,
            T,
        );
        assert_eq!(r.error.as_deref(), Some("empty operator message"));
        assert!(parse("", "", None, &End::TimedOut, T).error.unwrap().starts_with("TIMEOUT"));
    }
}
