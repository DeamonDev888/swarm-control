//! Plan de lancement d'un run Grokbot : arguments, environnement, fallbackModels, délai.

use super::args::{self, ExtraArgs};
use crate::agents::{grokbot_prompt_path, grokbot_settings_path, grokbot_skill_path};
use crate::config;
use crate::runners::claude::aliases;
use crate::runners::{RunRequest, RunResult};
use crate::store::read_json;
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub struct Plan {
    pub args: Vec<String>,
    pub env: Map<String, Value>,
    pub timeout: Duration,
    pub model: Option<String>,
    pub fallback_models: Vec<String>,
    pub cwd: PathBuf,
}

impl Plan {
    pub fn with_model(&self, fallback_model: &str) -> Plan {
        let mut args = self.args.clone();
        if let Some(pos) = args.iter().position(|a| a == "--model") {
            if pos + 1 < args.len() {
                args[pos + 1] = fallback_model.to_string();
            }
        } else {
            args.push("--model".to_string());
            args.push(fallback_model.to_string());
        }
        Plan {
            args,
            env: self.env.clone(),
            timeout: self.timeout,
            model: Some(fallback_model.to_string()),
            fallback_models: Vec::new(),
            cwd: self.cwd.clone(),
        }
    }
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
    let env = extract_env(settings.as_ref());
    let model = pick_model(req, settings.as_ref(), &env);
    let fallback_models =
        pick_fallback_models(&req.workspace, settings.as_ref(), &env, model.as_deref());
    let timeout = pick_timeout(&env).unwrap_or_else(config::default_timeout);
    let json_schema = pick_str(settings.as_ref(), &env, "jsonSchema", "GROKBOT_JSON_SCHEMA");

    let extra = ExtraArgs { skill: skill.as_deref(), json_schema: json_schema.as_deref() };
    let args = args::build(req, persona.as_deref(), model.as_deref(), resume, &extra);
    Ok(Plan { args, env, timeout, model, fallback_models, cwd: req.working_dir() })
}

#[allow(clippy::result_large_err)]
fn load_settings(ws: &Path, name: &str) -> Result<Option<Value>, RunResult> {
    let path = grokbot_settings_path(ws, name);
    if !path.is_file() {
        return Err(RunResult::err(format!(
            "Agent Grokbot '{name}' introuvable ({}).",
            path.display()
        )));
    }
    let raw = read_json(&path).ok_or_else(|| {
        RunResult::err(format!("settings_{name}.json invalide ({}).", path.display()))
    })?;
    Ok(Some(config::interpolate_json(&raw)))
}

fn load_persona(ws: &Path, name: &str) -> Option<String> {
    std::fs::read_to_string(grokbot_prompt_path(ws, name)).ok().filter(|p| !p.trim().is_empty())
}

fn load_skill(ws: &Path, name: &str) -> Option<String> {
    std::fs::read_to_string(grokbot_skill_path(ws, name)).ok().filter(|s| !s.trim().is_empty())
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

fn pick_model(
    req: &RunRequest,
    settings: Option<&Value>,
    env: &Map<String, Value>,
) -> Option<String> {
    req.model
        .clone()
        .or_else(|| settings.and_then(|s| s.get("model")).and_then(Value::as_str).map(String::from))
        .or_else(|| env.get("GROKBOT_MODEL").and_then(Value::as_str).map(String::from))
        .filter(|m| !m.is_empty())
        .map(|m| aliases::resolve_model(&req.workspace, &m))
}

fn pick_fallback_models(
    ws: &Path,
    settings: Option<&Value>,
    env: &Map<String, Value>,
    primary: Option<&str>,
) -> Vec<String> {
    let mut out = Vec::new();
    let mut push_unique = |raw: &str| {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return;
        }
        let resolved = aliases::resolve_model(ws, trimmed);
        if primary.is_some_and(|p| p == resolved) || out.contains(&resolved) {
            return;
        }
        out.push(resolved);
    };
    if let Some(arr) = settings.and_then(|s| s.get("fallbackModels")).and_then(Value::as_array) {
        for item in arr {
            if let Some(s) = item.as_str() {
                push_unique(s);
            }
        }
    }
    if let Some(raw) = env.get("GROKBOT_FALLBACK_MODELS").and_then(Value::as_str) {
        for part in raw.split([',', ';']) {
            push_unique(part);
        }
    }
    out
}

fn pick_timeout(env: &Map<String, Value>) -> Option<Duration> {
    env.get("AGENT_TIMEOUT_MS")
        .and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
        .filter(|&ms| ms > 0)
        .map(Duration::from_millis)
}
