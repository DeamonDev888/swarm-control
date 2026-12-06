//! Runner AutoClaw : un tour = le moteur `zcode` embarqué, en mode headless, dans le dossier
//! de données isolé de l'agent (`AutoClaw2 zcode.cjs -p <prompt> --cwd … --mode … --json`).
//!
//! La persona (`prompt.md`) ouvre chaque tour ; la session rendue (`sess_…`) est reprise au
//! tour suivant. La connexion est celle du moteur de l'agent (`auth login --runner autoclaw`),
//! indépendante du compte de la fenêtre AutoClaw du profil.

use super::{RunRequest, RunResult};
use crate::agents::autoclaw::{engine, settings};
use crate::process::{self, End};
use crate::registry::LiveRun;
use litemcp::cancel::CancelToken;
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;

/// Plafond d'un tour headless (marge pour les outils du moteur).
const DEFAULT_TIMEOUT_SECS: u64 = 1800;

pub fn run(
    req: &RunRequest,
    live: &Arc<LiveRun>,
    resume: Option<&str>,
    cancel: Option<&CancelToken>,
) -> RunResult {
    let Some(agent) = req.agent.as_deref() else {
        return RunResult::err(
            "INVALID_INPUT: le runner autoclaw exige agentName (dossier de données et connexion de l'agent).",
        );
    };
    let files = settings::files(&req.workspace, agent);
    let engine = engine::engine();
    if let Some(missing) = engine.missing() {
        return RunResult::err(format!("SPAWN_ERROR: {missing}"));
    }
    if let Err(e) = engine.prepare_storage(&files.data_dir, &files.secret) {
        return RunResult::err(format!("SPAWN_ERROR: {e}"));
    }
    let mode = profile_mode(&req.workspace, agent);
    let prompt = if resume.is_some() {
        req.prompt.clone()
    } else {
        compose_prompt(&std::fs::read_to_string(&files.prompt).unwrap_or_default(), &req.prompt)
    };
    let prompt_dir = files.prompt.parent().unwrap_or(files.data_dir.as_path());
    let (args, _prompt_guard) =
        engine::turn_args_guarded(&prompt, &req.working_dir(), &mode, resume, Some(prompt_dir));
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let mut cmd = engine.command(&refs, &files.data_dir, &files.secret);
    cmd.current_dir(req.working_dir());
    cmd.env("SWARM_RUNNER", "autoclaw").env("SWARM_AGENT_NAME", agent);
    let timeout = Duration::from_secs(
        crate::config::var("AUTOCLAW_TURN_TIMEOUT_SECS")
            .and_then(|v| v.trim().parse().ok())
            .filter(|&s: &u64| s > 0)
            .unwrap_or(DEFAULT_TIMEOUT_SECS),
    );
    let output = match process::run(cmd, None, live, timeout, cancel) {
        Ok(o) => o,
        Err(e) => return RunResult::err(format!("SPAWN_ERROR: {e}")),
    };
    parse(&output.stdout, &output.stderr, output.code, &output.end, timeout, agent)
}

/// Mode de permission de l'agent (`settings.json` → `mode`), sinon `yolo`.
fn profile_mode(ws: &std::path::Path, agent: &str) -> String {
    crate::store::read_json(&settings::files(ws, agent).settings)
        .and_then(|d| d.get("mode").and_then(Value::as_str).map(String::from))
        .filter(|m| engine::MODES.contains(&m.as_str()))
        .unwrap_or_else(|| settings::DEFAULT_MODE.into())
}

/// Persona de l'agent en tête du tour, puis la demande.
fn compose_prompt(persona: &str, prompt: &str) -> String {
    let persona = persona.trim();
    if persona.is_empty() {
        prompt.to_string()
    } else {
        format!("{persona}\n\n---\n\n# Demande\n\n{}", prompt.trim())
    }
}

pub fn parse(
    stdout: &str,
    stderr: &str,
    code: Option<i32>,
    end: &End,
    timeout: Duration,
    agent: &str,
) -> RunResult {
    let raw = format!("{stdout}\n{stderr}");
    match end {
        End::TimedOut => {
            return RunResult {
                error: Some(format!("TIMEOUT: tour autoclaw au-delà de {} s", timeout.as_secs())),
                raw,
                exit_code: code,
                ..Default::default()
            };
        }
        End::Killed | End::Cancelled => {
            return RunResult {
                error: Some("KILLED: tour autoclaw interrompu".into()),
                raw,
                exit_code: code,
                ..Default::default()
            };
        }
        End::Exited => {}
    }
    let summary = stdout
        .trim()
        .starts_with('{')
        .then(|| serde_json::from_str::<Value>(stdout.trim()).ok())
        .flatten()
        .or_else(|| last_json_object(stdout));
    let text = |v: &Value, k: &str| {
        v.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()).map(String::from)
    };
    let error_line = stderr
        .lines()
        .map(str::trim)
        .find(|l| l.starts_with("Error:") || l.starts_with("error:"))
        .map(|l| l.trim_start_matches("Error:").trim_start_matches("error:").trim().to_string());
    let error = match (&summary, code) {
        (Some(v), _) if v.get("error").is_some_and(|e| !e.is_null()) => Some(
            v.get("error")
                .and_then(Value::as_str)
                .map(|e| format!("ENGINE_ERROR: {e}"))
                .unwrap_or_else(|| "ENGINE_ERROR: tour refusé par le moteur".into()),
        ),
        (_, Some(0)) if summary.is_some() => None,
        _ => error_line.map(|e| format!("ENGINE_ERROR: {}", with_auth_hint(&e, agent))).or_else(
            || {
                let code_str = code.map_or_else(|| "?".to_string(), |c| c.to_string());
                let tail: Vec<&str> = stderr.trim().lines().rev().take(6).collect();
                let tail: Vec<&str> = tail.into_iter().rev().collect();
                Some(format!("EXIT_CODE_{code_str}: {}", with_auth_hint(&tail.join("\n"), agent)))
            },
        ),
    };
    RunResult {
        result: summary.as_ref().and_then(|v| text(v, "response")).unwrap_or_default(),
        session_id: summary.as_ref().and_then(|v| text(v, "sessionId")),
        error,
        raw,
        model: summary.as_ref().and_then(|v| text(v, "model")),
        exit_code: code,
    }
}

/// Une sortie JSON précédée de journaux : dernier objet de la sortie.
fn last_json_object(stdout: &str) -> Option<Value> {
    let start = stdout.rfind("\n{")?;
    serde_json::from_str(stdout[start + 1..].trim()).ok()
}

/// Le moteur sans connexion rend « Select a model before sending a message » : on nomme la cause.
fn with_auth_hint(message: &str, agent: &str) -> String {
    let lower = message.to_lowercase();
    if lower.contains("select a model") || lower.contains("sign in") || lower.contains("login") {
        format!(
            "{message} — moteur autoclaw non connecté pour '{agent}' : swarm-control auth login --runner autoclaw --agent {agent}"
        )
    } else {
        message.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::{compose_prompt, parse};
    use crate::process::End;
    use std::time::Duration;

    const T: Duration = Duration::from_secs(9);

    #[test]
    fn un_tour_reussi_rend_response_et_session() {
        let out = "{\n  \"sessionId\": \"sess_abc\",\n  \"traceId\": \"t1\",\n  \"response\": \"OK\",\n  \"eventCount\": 4\n}\n";
        let r = parse(out, "", Some(0), &End::Exited, T, "a");
        assert!(r.error.is_none(), "{:?}", r.error);
        assert_eq!(r.result, "OK");
        assert_eq!(r.session_id.as_deref(), Some("sess_abc"));
        // Journaux avant le JSON, texte en sortie : le dernier objet gagne.
        let r = parse(
            "INFO start\n{\"sessionId\":\"sess_2\",\"response\":\"fait\"}\n",
            "",
            Some(0),
            &End::Exited,
            T,
            "a",
        );
        assert_eq!((r.result.as_str(), r.session_id.as_deref()), ("fait", Some("sess_2")));
    }

    #[test]
    fn les_echecs_sont_nommes_et_le_defaut_de_connexion_est_explique() {
        let r = parse(
            "",
            "Error: Select a model before sending a message (traceId: x)\n",
            Some(1),
            &End::Exited,
            T,
            "veille",
        );
        let err = r.error.unwrap();
        assert!(
            err.starts_with("ENGINE_ERROR: Select a model")
                && err.contains("auth login --runner autoclaw --agent veille"),
            "{err}"
        );
        let r = parse("", "Error: Session not found: sess_1", Some(1), &End::Exited, T, "a");
        assert!(r.error.as_deref().unwrap().contains("Session not found"));
        let r = parse("texte brut", "", Some(0), &End::Exited, T, "a");
        assert!(r.error.unwrap().starts_with("EXIT_CODE_"), "sortie non JSON = échec signalé");
        assert!(parse("", "", None, &End::TimedOut, T, "a").error.unwrap().starts_with("TIMEOUT"));
    }

    #[test]
    fn la_persona_ouvre_le_tour() {
        assert_eq!(
            compose_prompt("  Tu es veille.  ", "  Résume.  "),
            "Tu es veille.\n\n---\n\n# Demande\n\nRésume."
        );
        assert_eq!(compose_prompt("", "Résume."), "Résume.");
    }
}
