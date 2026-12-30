//! Plan de lancement d'un run Grokbot : arguments, environnement, fallbackModels, délai.

use super::args::{self, ExtraArgs};
use super::dialect::Dialect;
use crate::agents::{
    grokbot_mcp_path, grokbot_prompt_path, grokbot_settings_path, grokbot_skill_path,
};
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
pub fn build(dialect: Dialect, req: &RunRequest, resume: Option<&str>) -> Result<Plan, RunResult> {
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
    let mode = pick_str(settings.as_ref(), &env, "mode", "GROKBOT_MODE");
    let json_schema = pick_str(settings.as_ref(), &env, "jsonSchema", "GROKBOT_JSON_SCHEMA");
    let mcp_config = req
        .agent
        .as_deref()
        .map(|name| grokbot_mcp_path(&req.workspace, name))
        .filter(|path| path.is_file())
        .map(|path| path.display().to_string());

    let extra = ExtraArgs {
        skill: skill.as_deref(),
        mode: mode.as_deref(),
        mcp_config: mcp_config.as_deref(),
        json_schema: json_schema.as_deref(),
    };
    let args = args::build(dialect, req, persona.as_deref(), model.as_deref(), resume, &extra);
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

#[cfg(test)]
mod tests {
    use super::{Dialect, build};
    use crate::agents::{
        Runner, grokbot_mcp_path, grokbot_prompt_path, grokbot_settings_path, grokbot_skill_path,
    };
    use crate::runners::RunRequest;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::Duration;

    static SEQ: AtomicU32 = AtomicU32::new(0);

    struct TempWs(PathBuf);

    impl TempWs {
        fn new(tag: &str) -> Self {
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir()
                .join(format!("swarm-grokbot-plan-{tag}-{}-{n}", std::process::id()));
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

    fn req(ws: PathBuf, agent: Option<&str>, model: Option<&str>) -> RunRequest {
        RunRequest {
            runner: Runner::Grokbot,
            generic: None,
            prompt: "salut".into(),
            agent: agent.map(String::from),
            session_id: None,
            auto_resume: true,
            model: model.map(String::from),
            provider: None,
            cwd: None,
            workspace: ws,
        }
    }

    #[test]
    fn build_loads_settings_mode_mcp_skill_fallbacks_and_timeout() {
        let ws = TempWs::new("full");
        let name = "gbtest";
        let prompt_path = grokbot_prompt_path(&ws.0, name);
        std::fs::create_dir_all(prompt_path.parent().unwrap()).unwrap();
        std::fs::write(&prompt_path, "Tu es GBTest.").unwrap();
        std::fs::write(grokbot_skill_path(&ws.0, name), "Utilise MCP.").unwrap();
        let mcp_path = grokbot_mcp_path(&ws.0, name);
        std::fs::write(&mcp_path, r#"{"mcpServers":{"db":{}}}"#).unwrap();
        std::fs::write(
            grokbot_settings_path(&ws.0, name),
            r#"{
                "model": "grok-4",
                "mode": "plan",
                "jsonSchema": "{\"type\":\"object\"}",
                "fallbackModels": ["grok-4", "grok-4-fast"],
                "env": {
                    "GROKBOT_FALLBACK_MODELS": "grok-4-fast, grok-3-mini",
                    "AGENT_TIMEOUT_MS": "45000"
                }
            }"#,
        )
        .unwrap();

        let plan = build(Dialect::Headless, &req(ws.0.clone(), Some(name), None), None)
            .expect("plan valide");
        assert_eq!(plan.model.as_deref(), Some("grok-4"));
        assert_eq!(plan.fallback_models, vec!["grok-4-fast", "grok-3-mini"]);
        assert_eq!(plan.timeout, Duration::from_millis(45_000));
        assert!(plan.args[1].contains("Tu es GBTest."));
        assert!(plan.args[1].contains("## Skill\n\nUtilise MCP."));
        assert!(plan.args.windows(2).any(|w| w == ["--model", "grok-4"]));
        assert!(plan.args.windows(2).any(|w| w == ["--mode", "plan"]));
        assert!(
            plan.args.windows(2).any(|w| w == ["--mcp-config", &mcp_path.display().to_string()])
        );
        assert!(plan.args.windows(2).any(|w| w == ["--json-schema", "{\"type\":\"object\"}"]));

        // with_model remplace --model en place.
        let fb = plan.with_model("grok-4-fast");
        assert_eq!(fb.model.as_deref(), Some("grok-4-fast"));
        assert!(fb.args.windows(2).any(|w| w == ["--model", "grok-4-fast"]));
        assert!(!fb.args.windows(2).any(|w| w == ["--model", "grok-4"]));
    }

    #[test]
    fn build_anonymous_and_with_model_appends_flag_when_missing() {
        let ws = TempWs::new("anon");
        let plan =
            build(Dialect::Headless, &req(ws.0.clone(), None, None), None).expect("plan anonyme");
        assert!(plan.model.is_none());
        assert!(!plan.args.iter().any(|a| a == "--model"));

        let fb = plan.with_model("grok-4-fast");
        assert_eq!(fb.model.as_deref(), Some("grok-4-fast"));
        assert!(fb.args.windows(2).any(|w| w == ["--model", "grok-4-fast"]));
    }

    #[test]
    fn build_rejects_missing_or_invalid_settings() {
        let ws = TempWs::new("err");
        let missing = build(Dialect::Headless, &req(ws.0.clone(), Some("absent"), None), None)
            .err()
            .expect("agent absent");
        assert!(missing.error.unwrap().contains("introuvable"));

        let bad_path = grokbot_settings_path(&ws.0, "broken");
        std::fs::create_dir_all(bad_path.parent().unwrap()).unwrap();
        std::fs::write(&bad_path, "{pas du json").unwrap();
        let invalid = build(Dialect::Headless, &req(ws.0.clone(), Some("broken"), None), None)
            .err()
            .expect("settings invalide");
        assert!(invalid.error.unwrap().contains("invalide"));
    }
}
