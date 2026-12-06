//! Création d'un agent Antigravity : prompt, settings JSON et profil optionnel.

use super::skill;
use crate::agents::files::io;
use crate::agents::paths::{
    antigravity_prompt_path, antigravity_settings_path, antigravity_skill_path,
    claude_settings_path,
};
use crate::agents::{CreateArgs, Created};
use crate::config;
use crate::store::{read_json, write_json_atomic};
use serde_json::{Map, Value, json};
use std::path::{Component, Path, PathBuf};

#[derive(Default)]
struct CopiedSource {
    env: Map<String, Value>,
    model: Option<String>,
    effort: Option<String>,
    mode: Option<String>,
    account: Option<String>,
    sandbox: Option<bool>,
    skip_permissions: Option<bool>,
    disable_slash_commands: Option<bool>,
    agy_agent: Option<String>,
    project: Option<String>,
    remote_agent: Option<bool>,
    remote_control: Option<bool>,
    print_timeout: Option<String>,
    json_schema: Option<String>,
    add_dirs: Option<Value>,
    agy_settings: Option<Value>,
    skill: Option<String>,
}

pub fn create(ws: &Path, args: &CreateArgs) -> Result<Created, String> {
    let copied = match args.copy_env_from {
        Some(rel) => copy_source(ws, rel)?,
        None => CopiedSource::default(),
    };

    let model = args
        .model
        .map(String::from)
        .or_else(|| config::var("AGY_MODEL"))
        .or_else(|| config::var("ANTIGRAVITY_MODEL"))
        .or(copied.model)
        .filter(|m| !m.is_empty());

    let effort =
        copied.effort.or_else(|| config::var("AGY_EFFORT")).filter(|v| !v.trim().is_empty());
    let mode = copied.mode.or_else(|| config::var("AGY_MODE")).filter(|v| !v.trim().is_empty());
    let account =
        copied.account.or_else(|| config::var("AGY_ACCOUNT")).filter(|v| !v.trim().is_empty());

    let prompt_path = antigravity_prompt_path(ws, args.name);
    std::fs::create_dir_all(prompt_path.parent().expect("agents/ a un parent")).map_err(io)?;
    std::fs::write(&prompt_path, args.prompt).map_err(io)?;

    let mut settings = json!({
        "env": copied.env,
        "agent": args.name,
        "runner": "antigravity",
    });
    if let Some(m) = model {
        settings["model"] = json!(m);
    }
    if let Some(v) = effort {
        settings["effort"] = json!(v);
    }
    if let Some(v) = mode {
        settings["mode"] = json!(v);
    }
    if let Some(v) = account {
        settings["account"] = json!(v);
    }
    if let Some(v) = copied.sandbox {
        settings["sandbox"] = json!(v);
    }
    if let Some(v) = copied.skip_permissions {
        settings["skipPermissions"] = json!(v);
    }
    if let Some(v) = copied.disable_slash_commands {
        settings["disableSlashCommands"] = json!(v);
    }
    if let Some(v) = copied.agy_agent {
        settings["agyAgent"] = json!(v);
    }
    if let Some(v) = copied.project {
        settings["project"] = json!(v);
    }
    if let Some(v) = copied.remote_agent {
        settings["remoteAgent"] = json!(v);
    }
    if let Some(v) = copied.remote_control {
        settings["remoteControl"] = json!(v);
    }
    if let Some(v) = copied.print_timeout {
        settings["printTimeout"] = json!(v);
    }
    if let Some(v) = copied.json_schema {
        settings["jsonSchema"] = json!(v);
    }
    if let Some(v) = copied.add_dirs {
        settings["addDirs"] = v;
    }
    if let Some(v) = copied.agy_settings {
        settings["agySettings"] = v;
    }

    if let Some(skill_md) = copied.skill {
        let skill_path = antigravity_skill_path(ws, args.name);
        if let Some(parent) = skill_path.parent() {
            std::fs::create_dir_all(parent).map_err(io)?;
        }
        std::fs::write(&skill_path, &skill_md).map_err(io)?;
        skill::sync_native_skill(ws, args.name, &skill_md)?;
    }

    let config_path = antigravity_settings_path(ws, args.name);
    write_json_atomic(&config_path, &settings).map_err(io)?;
    Ok(Created { prompt_path, config_path, warnings: Vec::new() })
}

fn copy_source(ws: &Path, rel: &str) -> Result<CopiedSource, String> {
    let (path, agent_name) = resolve_source_path(ws, rel)?;
    let src =
        read_json(&path).ok_or_else(|| format!("copyEnvFrom introuvable: {}", path.display()))?;
    let skill = agent_name.and_then(|name| {
        let p = antigravity_skill_path(ws, name);
        std::fs::read_to_string(p).ok().filter(|s| !s.trim().is_empty())
    });
    Ok(CopiedSource {
        env: src.get("env").and_then(Value::as_object).cloned().unwrap_or_default(),
        model: str_field(&src, "model"),
        effort: str_field(&src, "effort"),
        mode: str_field(&src, "mode"),
        account: str_field(&src, "account"),
        sandbox: src.get("sandbox").and_then(Value::as_bool),
        skip_permissions: src.get("skipPermissions").and_then(Value::as_bool),
        disable_slash_commands: src.get("disableSlashCommands").and_then(Value::as_bool),
        agy_agent: str_field(&src, "agyAgent"),
        project: str_field(&src, "project"),
        remote_agent: src.get("remoteAgent").and_then(Value::as_bool),
        remote_control: src.get("remoteControl").and_then(Value::as_bool),
        print_timeout: str_field(&src, "printTimeout"),
        json_schema: str_field(&src, "jsonSchema"),
        add_dirs: src.get("addDirs").cloned().filter(Value::is_array),
        agy_settings: src.get("agySettings").cloned().filter(|v| !v.is_null()),
        skill,
    })
}

fn str_field(doc: &Value, key: &str) -> Option<String> {
    doc.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

fn resolve_source_path<'a>(ws: &Path, rel: &'a str) -> Result<(PathBuf, Option<&'a str>), String> {
    let p = Path::new(rel);
    if p.is_absolute()
        || p.components()
            .any(|c| matches!(c, Component::Prefix(_) | Component::RootDir | Component::ParentDir))
    {
        return Err(format!("copyEnvFrom sort du workspace: {rel}"));
    }
    let looks_like_agent_name =
        !rel.contains('/') && !rel.contains('\\') && !rel.ends_with(".json");
    let (resolved, matched_agy) = if looks_like_agent_name {
        let agy = antigravity_settings_path(ws, rel);
        if agy.is_file() {
            (agy, Some(rel))
        } else {
            let claude = claude_settings_path(ws, rel);
            if claude.is_file() { (claude, None) } else { (ws.join(p), None) }
        }
    } else {
        (ws.join(p), None)
    };
    if resolved.exists() {
        let canon_ws = ws.canonicalize().map_err(|e| format!("workspace illisible: {e}"))?;
        let canon_src =
            resolved.canonicalize().map_err(|e| format!("copyEnvFrom illisible: {e}"))?;
        if !canon_src.starts_with(&canon_ws) {
            return Err(format!("copyEnvFrom sort du workspace: {rel}"));
        }
    }
    Ok((resolved, matched_agy))
}
