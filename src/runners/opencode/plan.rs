//! Plan de lancement d'un run OpenCode : arguments, `OPENCODE_CONFIG_CONTENT`, délai.

use super::args::{self, ExtraArgs};
use crate::agents::{
    opencode_mcp_path, opencode_prompt_path, opencode_settings_path, opencode_skill_path,
    opencode_to_mcp_map,
};
use crate::config;
use crate::runners::claude::aliases;
use crate::runners::{RunRequest, RunResult};
use crate::store::read_json;
use serde_json::{Map, Value, json};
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
    /// Clone ce plan en remplaçant `--model <m>` par `fallback_model`.
    pub fn with_model(&self, fallback_model: &str) -> Plan {
        let mut args = self.args.clone();
        if let Some(pos) = args.iter().position(|a| a == "--model") {
            if pos + 1 < args.len() {
                args[pos + 1] = fallback_model.to_string();
            }
        } else if !args.is_empty() {
            // Insère `--model <m>` juste avant le prompt positionnel final.
            let insert_at = args.len() - 1;
            args.insert(insert_at, fallback_model.to_string());
            args.insert(insert_at, "--model".to_string());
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
    let mut env = extract_env(settings.as_ref());
    let model = pick_model(req, settings.as_ref(), &env);
    let fallback_models =
        pick_fallback_models(&req.workspace, settings.as_ref(), &env, model.as_deref());
    let timeout = pick_timeout(&env).unwrap_or_else(config::default_timeout);
    let variant = pick_str(settings.as_ref(), &env, "variant", "OPENCODE_VARIANT");
    let opencode_agent = pick_str(settings.as_ref(), &env, "opencodeAgent", "OPENCODE_AGENT");
    let attach = pick_str(settings.as_ref(), &env, "attach", "OPENCODE_ATTACH");
    let title = pick_str(settings.as_ref(), &env, "title", "OPENCODE_TITLE");
    let port = pick_port(settings.as_ref(), &env);
    let share = pick_bool(settings.as_ref(), &env, "share", "OPENCODE_SHARE").unwrap_or(false);
    let files = pick_files(settings.as_ref(), &env);

    if let Some(cfg_json) =
        build_config_content(&req.workspace, req.agent.as_deref(), settings.as_ref(), &env)
    {
        env.insert("OPENCODE_CONFIG_CONTENT".into(), Value::String(cfg_json));
    }

    let extra = ExtraArgs {
        skill: skill.as_deref(),
        variant: variant.as_deref(),
        opencode_agent: opencode_agent.as_deref(),
        attach: attach.as_deref(),
        port,
        share,
        title: title.as_deref(),
        files: &files,
    };
    let args = args::build(req, persona.as_deref(), model.as_deref(), resume, &extra);
    Ok(Plan { args, env, timeout, model, fallback_models, cwd: req.working_dir() })
}

/// Construit `OPENCODE_CONFIG_CONTENT` en fusionnant :
/// 1. la valeur existante de `OPENCODE_CONFIG_CONTENT` (si JSON objet) ;
/// 2. `opencodeConfig` dans `settings_<nom>.json` ;
/// 3. les serveurs MCP de `.mcp.<nom>.json` convertis au format OpenCode (`mcp`) ;
/// 4. `"permission": "allow"` par défaut en mode headless (sauf si déjà défini).
fn build_config_content(
    ws: &Path,
    agent: Option<&str>,
    settings: Option<&Value>,
    env: &Map<String, Value>,
) -> Option<String> {
    let mut cfg = env
        .get("OPENCODE_CONFIG_CONTENT")
        .and_then(Value::as_str)
        .and_then(|s| serde_json::from_str::<Value>(s).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();

    if let Some(extra_cfg) =
        settings.and_then(|s| s.get("opencodeConfig")).and_then(Value::as_object)
    {
        for (k, v) in extra_cfg {
            cfg.insert(k.clone(), v.clone());
        }
    }

    if let Some(name) = agent {
        let mcp_path = opencode_mcp_path(ws, name);
        if let Some(raw) = read_json(&mcp_path) {
            let interpolated = config::interpolate_json(&raw);
            if let Some(servers) = interpolated.get("mcpServers").and_then(Value::as_object) {
                let converted = opencode_to_mcp_map(servers);
                if !converted.is_empty() {
                    let target = cfg.entry("mcp").or_insert_with(|| Value::Object(Map::new()));
                    if !target.is_object() {
                        *target = Value::Object(Map::new());
                    }
                    let map = target.as_object_mut().expect("objet mcp");
                    for (k, v) in converted {
                        map.entry(k).or_insert(v);
                    }
                }
            }
        }
    }

    // En mode headless, OpenCode bloquerait sur une demande de permission interactive
    // si `permission` n'est pas réglé. On autorise par défaut sauf configuration explicite.
    let auto_approve =
        pick_bool(settings, env, "autoApprove", "OPENCODE_AUTO_APPROVE").unwrap_or(true);
    if auto_approve && !cfg.contains_key("permission") {
        cfg.insert("permission".into(), json!("allow"));
    }

    if cfg.is_empty() { None } else { serde_json::to_string(&Value::Object(cfg)).ok() }
}

#[allow(clippy::result_large_err)]
fn load_settings(ws: &Path, name: &str) -> Result<Option<Value>, RunResult> {
    let path = opencode_settings_path(ws, name);
    if !path.is_file() {
        return Err(RunResult::err(format!(
            "Agent OpenCode '{name}' introuvable ({}).",
            path.display()
        )));
    }
    let raw = read_json(&path).ok_or_else(|| {
        RunResult::err(format!("settings_{name}.json invalide ({}).", path.display()))
    })?;
    Ok(Some(config::interpolate_json(&raw)))
}

fn load_persona(ws: &Path, name: &str) -> Option<String> {
    std::fs::read_to_string(opencode_prompt_path(ws, name)).ok().filter(|p| !p.trim().is_empty())
}

fn load_skill(ws: &Path, name: &str) -> Option<String> {
    std::fs::read_to_string(opencode_skill_path(ws, name)).ok().filter(|s| !s.trim().is_empty())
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

fn pick_port(settings: Option<&Value>, env: &Map<String, Value>) -> Option<u16> {
    let parse = |v: &Value| {
        v.as_u64()
            .and_then(|n| u16::try_from(n).ok())
            .or_else(|| v.as_str().and_then(|s| s.trim().parse::<u16>().ok()))
    };
    settings
        .and_then(|s| s.get("port"))
        .and_then(parse)
        .or_else(|| env.get("OPENCODE_PORT").and_then(parse))
}

fn pick_files(settings: Option<&Value>, env: &Map<String, Value>) -> Vec<PathBuf> {
    let mut files = Vec::new();
    if let Some(arr) = settings.and_then(|s| s.get("files")).and_then(Value::as_array) {
        for item in arr {
            if let Some(s) = item.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                let p = PathBuf::from(s);
                if !files.contains(&p) {
                    files.push(p);
                }
            }
        }
    }
    if let Some(raw) = env.get("OPENCODE_FILES").and_then(Value::as_str) {
        for part in raw.split([',', ';']) {
            let s = part.trim();
            if !s.is_empty() {
                let p = PathBuf::from(s);
                if !files.contains(&p) {
                    files.push(p);
                }
            }
        }
    }
    files
}

fn pick_model(
    req: &RunRequest,
    settings: Option<&Value>,
    env: &Map<String, Value>,
) -> Option<String> {
    req.model
        .clone()
        .or_else(|| settings.and_then(|s| s.get("model")).and_then(Value::as_str).map(String::from))
        .or_else(|| env.get("OPENCODE_MODEL").and_then(Value::as_str).map(String::from))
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
    if let Some(raw) = env.get("OPENCODE_FALLBACK_MODELS").and_then(Value::as_str) {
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
    use super::build;
    use crate::agents::{self, CreateArgs, Runner, opencode_mcp_path, opencode_settings_path};
    use crate::runners::RunRequest;
    use serde_json::{Value, json};
    use std::time::Duration;

    #[test]
    fn plan_resolves_model_alias_timeout_and_injects_mcp_config() {
        let ws = std::env::temp_dir().join(format!("swarm-oc-plan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&ws);
        std::fs::create_dir_all(&ws).unwrap();
        std::fs::write(
            ws.join("model-aliases.json"),
            r#"{"sonnet":"anthropic/claude-sonnet-4-5"}"#,
        )
        .unwrap();
        agents::create(
            &ws,
            &CreateArgs {
                name: "ocbot",
                prompt: "Tu es OCBot.",
                runner: Runner::Opencode,
                model: Some("sonnet"),
                copy_env_from: None,
                auth_mode: None,
                clone_from: None,
                provider: None,
            },
        )
        .unwrap();
        let settings = opencode_settings_path(&ws, "ocbot");
        std::fs::write(
            &settings,
            r#"{"model":"sonnet","variant":"high","opencodeAgent":"build","env":{"AGENT_TIMEOUT_MS":"45000"},"agent":"ocbot","runner":"opencode"}"#,
        )
        .unwrap();
        let mcp = opencode_mcp_path(&ws, "ocbot");
        std::fs::write(&mcp, r#"{"mcpServers":{"pg":{"command":"npx","args":["-y","@mcp/pg"]}}}"#)
            .unwrap();

        let req = RunRequest {
            runner: Runner::Opencode,
            generic: None,
            prompt: "ping".into(),
            agent: Some("ocbot".into()),
            session_id: None,
            auto_resume: true,
            model: None,
            provider: None,
            cwd: None,
            workspace: ws.clone(),
        };
        let plan = build(&req, None).unwrap();
        assert_eq!(plan.model.as_deref(), Some("anthropic/claude-sonnet-4-5"));
        assert_eq!(plan.timeout, Duration::from_millis(45_000));
        assert!(plan.args.windows(2).any(|w| w == ["--variant", "high"]));
        assert!(plan.args.windows(2).any(|w| w == ["--agent", "build"]));
        assert!(plan.args.last().unwrap().contains("Tu es OCBot."));

        let cfg_raw = plan.env.get("OPENCODE_CONFIG_CONTENT").and_then(Value::as_str).unwrap();
        let cfg: Value = serde_json::from_str(cfg_raw).unwrap();
        assert_eq!(cfg["permission"], "allow");
        assert_eq!(cfg["mcp"]["pg"]["type"], "local");
        assert_eq!(cfg["mcp"]["pg"]["command"], json!(["npx", "-y", "@mcp/pg"]));
        let _ = std::fs::remove_dir_all(&ws);
    }
}
