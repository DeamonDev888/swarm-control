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

#[allow(clippy::result_large_err)]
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
    let skip_permissions =
        pick_bool(settings.as_ref(), &env, "skipPermissions", "AGY_SKIP_PERMISSIONS");
    let sandbox = pick_bool(settings.as_ref(), &env, "sandbox", "AGY_SANDBOX").unwrap_or(false);
    let disable_slash_commands =
        pick_bool(settings.as_ref(), &env, "disableSlashCommands", "AGY_DISABLE_SLASH_COMMANDS")
            .unwrap_or(false);
    let agy_agent = pick_str(settings.as_ref(), &env, "agyAgent", "AGY_AGENT");
    let project = pick_str(settings.as_ref(), &env, "project", "AGY_PROJECT");
    let remote_agent =
        pick_bool(settings.as_ref(), &env, "remoteAgent", "AGY_REMOTE_AGENT").unwrap_or(false);
    let remote_control =
        pick_bool(settings.as_ref(), &env, "remoteControl", "AGY_REMOTE_CONTROL").unwrap_or(false);
    let print_timeout = pick_str(settings.as_ref(), &env, "printTimeout", "AGY_PRINT_TIMEOUT");
    let json_schema = pick_str(settings.as_ref(), &env, "jsonSchema", "AGY_JSON_SCHEMA");

    let mut add_dirs = pick_dirs(settings.as_ref(), &env);
    if let (Some(name), Some(skill_text)) = (&req.agent, &skill) {
        let _ = sync_antigravity_native_skill(&req.workspace, name, skill_text);
        let prof = profile_dir(&req.workspace, name);
        if !add_dirs.contains(&prof) {
            add_dirs.push(prof);
        }
    }

    let extra = ExtraArgs {
        skill: skill.as_deref(),
        effort: effort.as_deref(),
        mode: mode.as_deref(),
        agy_settings: agy_settings.as_deref(),
        add_dirs: &add_dirs,
        skip_permissions,
        sandbox,
        disable_slash_commands,
        agy_agent: agy_agent.as_deref(),
        project: project.as_deref(),
        remote_agent,
        remote_control,
        print_timeout: print_timeout.as_deref(),
        json_schema: json_schema.as_deref(),
    };
    let args = args::build(req, persona.as_deref(), model.as_deref(), resume, &extra);
    Ok(Plan { args, env, timeout, model, cwd: req.working_dir() })
}

#[allow(clippy::result_large_err)]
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

fn parse_bool_val(v: &Value) -> Option<bool> {
    if let Some(b) = v.as_bool() {
        return Some(b);
    }
    let s = v.as_str()?.trim().to_ascii_lowercase();
    match s.as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

fn pick_bool(
    settings: Option<&Value>,
    env: &Map<String, Value>,
    settings_key: &str,
    env_key: &str,
) -> Option<bool> {
    settings
        .and_then(|s| s.get(settings_key))
        .and_then(parse_bool_val)
        .or_else(|| env.get(env_key).and_then(parse_bool_val))
}

fn pick_dirs(settings: Option<&Value>, env: &Map<String, Value>) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(arr) = settings.and_then(|s| s.get("addDirs")).and_then(Value::as_array) {
        for item in arr {
            if let Some(s) = item.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                let p = PathBuf::from(s);
                if !dirs.contains(&p) {
                    dirs.push(p);
                }
            }
        }
    }
    if let Some(raw) = env.get("AGY_ADD_DIRS").and_then(Value::as_str) {
        for part in raw.split([',', ';']) {
            let s = part.trim();
            if !s.is_empty() {
                let p = PathBuf::from(s);
                if !dirs.contains(&p) {
                    dirs.push(p);
                }
            }
        }
    }
    dirs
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

    #[test]
    fn plan_wires_all_modern_agy_cli_flags() {
        let ws = std::env::temp_dir().join(format!("swarm-agy-plan-flags-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&ws);
        std::fs::create_dir_all(&ws).unwrap();
        agents::create(
            &ws,
            &CreateArgs {
                name: "fbot",
                prompt: "Tu es FBot.",
                runner: Runner::Antigravity,
                model: Some("gemini-4-neon-medium"),
                copy_env_from: None,
                auth_mode: None,
                clone_from: None,
                provider: None,
            },
        )
        .unwrap();
        let mut env = serde_json::Map::new();
        env.insert("AGY_EFFORT".into(), serde_json::json!("xhigh"));
        env.insert("AGY_MODE".into(), serde_json::json!("accept-edits"));
        env.insert("AGY_SANDBOX".into(), serde_json::json!("1"));
        env.insert("AGY_SKIP_PERMISSIONS".into(), serde_json::json!("0"));
        env.insert("AGY_DISABLE_SLASH_COMMANDS".into(), serde_json::json!("true"));
        env.insert("AGY_AGENT".into(), serde_json::json!("reviewer"));
        env.insert("AGY_PROJECT".into(), serde_json::json!("my-proj"));
        env.insert("AGY_REMOTE_AGENT".into(), serde_json::json!("1"));
        env.insert("AGY_REMOTE_CONTROL".into(), serde_json::json!("1"));
        env.insert("AGY_PRINT_TIMEOUT".into(), serde_json::json!("3m"));
        env.insert("AGY_ADD_DIRS".into(), serde_json::json!("dir_a, dir_b"));
        agents::update(
            &ws,
            "fbot",
            Some(Runner::Antigravity),
            &agents::Updates { env: Some(env), ..Default::default() },
        )
        .unwrap();

        let req = RunRequest {
            runner: Runner::Antigravity,
            generic: None,
            prompt: "check".into(),
            agent: Some("fbot".into()),
            session_id: None,
            auto_resume: true,
            model: None,
            provider: None,
            cwd: None,
            workspace: ws.clone(),
        };
        let plan = build(&req, None).unwrap();
        assert!(!plan.args.iter().any(|a| a == "--dangerously-skip-permissions"));
        assert!(plan.args.iter().any(|a| a == "--sandbox"));
        assert!(plan.args.iter().any(|a| a == "--disable-slash-commands"));
        assert!(plan.args.iter().any(|a| a == "--remote-agent"));
        assert!(plan.args.iter().any(|a| a == "--remote-control"));
        assert!(plan.args.windows(2).any(|w| w == ["--effort", "xhigh"]));
        assert!(plan.args.windows(2).any(|w| w == ["--mode", "accept-edits"]));
        assert!(plan.args.windows(2).any(|w| w == ["--agent", "reviewer"]));
        assert!(plan.args.windows(2).any(|w| w == ["--project", "my-proj"]));
        assert!(plan.args.windows(2).any(|w| w == ["--print-timeout", "3m"]));
        assert!(plan.args.windows(2).any(|w| w == ["--add-dir", "dir_a"]));
        assert!(plan.args.windows(2).any(|w| w == ["--add-dir", "dir_b"]));
        let _ = std::fs::remove_dir_all(&ws);
    }
}
