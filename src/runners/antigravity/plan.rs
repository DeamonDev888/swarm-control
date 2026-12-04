//! Plan de lancement d'un run Antigravity : arguments, environnement, délai.

use super::args::{self, ExtraArgs};
use crate::agents::{
    antigravity_prompt_path, antigravity_settings_path, antigravity_skill_path, profile_dir,
    sync_antigravity_native_skill,
};
use crate::config;
use crate::runners::claude::aliases;
use crate::runners::{RunRequest, RunResult};
use crate::store::read_json;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::time::Duration;

const VALID_EFFORTS: &[&str] = &["low", "medium", "high", "xhigh", "max"];
const VALID_MODES: &[&str] = &["accept-edits", "auto", "plan"];

pub struct Plan {
    pub args: Vec<String>,
    pub env: Map<String, Value>,
    pub timeout: Duration,
    pub model: Option<String>,
    pub cwd: PathBuf,
}

pub fn build(req: &RunRequest, resume: Option<&str>) -> Result<Plan, RunResult> {
    let (settings, persona, skill) = match &req.agent {
        Some(name) => (
            load_settings(&req.workspace, name)?,
            load_persona(&req.workspace, name),
            load_skill(&req.workspace, name),
        ),
        None => (None, None, None),
    };
    let mut env = extract_env(settings.as_ref());
    let model = pick_model(req, settings.as_ref(), &env);
    let timeout = pick_timeout(&env).unwrap_or_else(config::default_timeout);
    let effort = pick_option(settings.as_ref(), &env, "effort", "AGY_EFFORT", VALID_EFFORTS);
    let mode = pick_option(settings.as_ref(), &env, "mode", "AGY_MODE", VALID_MODES);
    let account = pick_str(settings.as_ref(), &env, "account", "AGY_ACCOUNT");
    if let Some(acc) = &account {
        env.entry("AGY_ACCOUNT".to_string()).or_insert_with(|| json!(acc));
    }
    let agy_settings = pick_agy_settings(settings.as_ref());

    let mut add_dirs = Vec::new();
    if let (Some(name), Some(skill_text)) = (&req.agent, &skill) {
        let _ = sync_antigravity_native_skill(&req.workspace, name, skill_text);
        add_dirs.push(profile_dir(&req.workspace, name));
    }

    let extra = ExtraArgs {
        skill: skill.as_deref(),
        effort: effort.as_deref(),
        mode: mode.as_deref(),
        agy_settings: agy_settings.as_deref(),
        add_dirs: &add_dirs,
    };
    let args = args::build(req, persona.as_deref(), model.as_deref(), resume, &extra);
    Ok(Plan { args, env, timeout, model, cwd: req.working_dir() })
}

fn load_settings(ws: &Path, name: &str) -> Result<Option<Value>, RunResult> {
    let path = antigravity_settings_path(ws, name);
    if !path.is_file() {
        return Err(RunResult::err(format!(
            "Agent Antigravity '{name}' introuvable ({}).",
            path.display()
        )));
    }
    let raw = read_json(&path).ok_or_else(|| {
        RunResult::err(format!("settings_{name}.json invalide ({}).", path.display()))
    })?;
    Ok(Some(config::interpolate_json(&raw)))
}

fn load_persona(ws: &Path, name: &str) -> Option<String> {
    std::fs::read_to_string(antigravity_prompt_path(ws, name)).ok().filter(|p| !p.trim().is_empty())
}

fn load_skill(ws: &Path, name: &str) -> Option<String> {
    std::fs::read_to_string(antigravity_skill_path(ws, name)).ok().filter(|s| !s.trim().is_empty())
}

fn extract_env(settings: Option<&Value>) -> Map<String, Value> {
    settings.and_then(|s| s.get("env")).and_then(Value::as_object).cloned().unwrap_or_default()
}

fn pick_str(
    settings: Option<&Value>,
    env: &Map<String, Value>,
    settings_key: &str,
    env_key: &str,
) -> Option<String> {
    settings
        .and_then(|s| s.get(settings_key))
        .and_then(Value::as_str)
        .or_else(|| env.get(env_key).and_then(Value::as_str))
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(String::from)
}

fn pick_option(
    settings: Option<&Value>,
    env: &Map<String, Value>,
    settings_key: &str,
    env_key: &str,
    allowed: &[&str],
) -> Option<String> {
    let raw = pick_str(settings, env, settings_key, env_key)?.to_ascii_lowercase();
    allowed.contains(&raw.as_str()).then_some(raw)
}

fn pick_agy_settings(settings: Option<&Value>) -> Option<String> {
    let val = settings.and_then(|s| s.get("agySettings"))?;
    match val {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        Value::Object(_) => serde_json::to_string(val).ok(),
        _ => None,
    }
}

fn pick_model(
    req: &RunRequest,
    settings: Option<&Value>,
    env: &Map<String, Value>,
) -> Option<String> {
    req.model
        .clone()
        .or_else(|| settings.and_then(|s| s.get("model")).and_then(Value::as_str).map(String::from))
        .or_else(|| env.get("AGY_MODEL").and_then(Value::as_str).map(String::from))
        .or_else(|| env.get("ANTIGRAVITY_MODEL").and_then(Value::as_str).map(String::from))
        .filter(|m| !m.is_empty())
        .map(|m| aliases::resolve_model(&req.workspace, &m))
}

fn pick_timeout(env: &Map<String, Value>) -> Option<Duration> {
    env.get("AGENT_TIMEOUT_MS")
        .and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
        .filter(|&ms| ms > 0)
        .map(Duration::from_millis)
}

#[cfg(test)]
mod tests {
    use super::build;
    use crate::agents::{self, CreateArgs, Runner};
    use crate::runners::RunRequest;
    use std::time::Duration;

    #[test]
    fn plan_resolves_model_alias_and_agent_timeout() {
        let ws = std::env::temp_dir().join(format!("swarm-agy-plan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&ws);
        std::fs::create_dir_all(&ws).unwrap();
        std::fs::write(ws.join("model-aliases.json"), r#"{"neon":"gemini-4-neon-medium"}"#)
            .unwrap();
        agents::create(
            &ws,
            &CreateArgs {
                name: "pbot",
                prompt: "Tu es PBot.",
                runner: Runner::Antigravity,
                model: Some("neon"),
                copy_env_from: None,
                auth_mode: None,
                clone_from: None,
                provider: None,
            },
        )
        .unwrap();
        // Le profil dédié (PLAN §4.4) est l'emplacement d'écriture des nouveaux agents.
        let settings = agents::antigravity_settings_path(&ws, "pbot");
        std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
        std::fs::write(
            settings,
            r#"{"model":"neon","env":{"AGENT_TIMEOUT_MS":"42000"},"agent":"pbot","runner":"antigravity"}"#,
        )
        .unwrap();

        let req = RunRequest {
            runner: Runner::Antigravity,
            generic: None,
            prompt: "ping".into(),
            agent: Some("pbot".into()),
            session_id: None,
            auto_resume: true,
            model: None,
            provider: None,
            cwd: None,
            workspace: ws.clone(),
        };
        let plan = build(&req, None).unwrap();
        assert_eq!(plan.model.as_deref(), Some("gemini-4-neon-medium"));
        assert_eq!(plan.timeout, Duration::from_millis(42_000));
        assert!(plan.args[1].contains("Tu es PBot."));
        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn plan_wires_skill_effort_mode_and_account() {
        let ws = std::env::temp_dir().join(format!("swarm-agy-plan-skill-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&ws);
        std::fs::create_dir_all(&ws).unwrap();
        agents::create(
            &ws,
            &CreateArgs {
                name: "sbot",
                prompt: "Tu es SBot.",
                runner: Runner::Antigravity,
                model: Some("gemini-4-carbon-low"),
                copy_env_from: None,
                auth_mode: None,
                clone_from: None,
                provider: None,
            },
        )
        .unwrap();
        agents::update(
            &ws,
            "sbot",
            Some(Runner::Antigravity),
            &agents::Updates {
                file: Some(("skill.md".into(), "Toujours répondre en JSON.".into())),
                ..Default::default()
            },
        )
        .unwrap();
        let settings = agents::antigravity_settings_path(&ws, "sbot");
        std::fs::write(
            settings,
            r#"{"model":"gemini-4-carbon-low","effort":"low","mode":"plan","env":{"AGY_ACCOUNT":"work"},"agent":"sbot","runner":"antigravity"}"#,
        )
        .unwrap();

        let req = RunRequest {
            runner: Runner::Antigravity,
            generic: None,
            prompt: "go".into(),
            agent: Some("sbot".into()),
            session_id: None,
            auto_resume: true,
            model: None,
            provider: None,
            cwd: None,
            workspace: ws.clone(),
        };
        let plan = build(&req, None).unwrap();
        assert!(plan.args[1].contains("Tu es SBot."));
        assert!(plan.args[1].contains("Toujours répondre en JSON."));
        assert!(plan.args.windows(2).any(|w| w == ["--effort", "low"]));
        assert!(plan.args.windows(2).any(|w| w == ["--mode", "plan"]));
        assert!(plan.args.windows(2).any(|w| w[0] == "--add-dir" && w[1].ends_with("sbot")));
        assert_eq!(plan.env.get("AGY_ACCOUNT").and_then(|v| v.as_str()), Some("work"));
        assert!(
            crate::agents::profile_dir(&ws, "sbot")
                .join(".agents")
                .join("skills")
                .join("sbot")
                .join("SKILL.md")
                .is_file()
        );
        let _ = std::fs::remove_dir_all(&ws);
    }
}
