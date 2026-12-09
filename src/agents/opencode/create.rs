//! Création d'un agent OpenCode : prompt, settings JSON et profil dédié `.opencode/`.

use crate::agents::files::io;
use crate::agents::paths::{
    claude_settings_path, opencode_prompt_path, opencode_settings_path, opencode_skill_path,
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
    variant: Option<String>,
    opencode_agent: Option<String>,
    attach: Option<String>,
    port: Option<u16>,
    share: Option<bool>,
    title: Option<String>,
    files: Option<Value>,
    fallback_models: Option<Value>,
    opencode_config: Option<Value>,
    enabled_mcp: Option<Value>,
    expose_peers: Option<bool>,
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
        .or_else(|| config::var("OPENCODE_MODEL"))
        .or(copied.model)
        .filter(|m| !m.is_empty());

    let variant =
        copied.variant.or_else(|| config::var("OPENCODE_VARIANT")).filter(|v| !v.trim().is_empty());
    let opencode_agent = copied
        .opencode_agent
        .or_else(|| config::var("OPENCODE_AGENT"))
        .filter(|v| !v.trim().is_empty());
    let attach =
        copied.attach.or_else(|| config::var("OPENCODE_ATTACH")).filter(|v| !v.trim().is_empty());

    let prompt_path = opencode_prompt_path(ws, args.name);
    std::fs::create_dir_all(prompt_path.parent().expect("agents/ a un parent")).map_err(io)?;
    std::fs::write(&prompt_path, args.prompt).map_err(io)?;

    let mut settings = json!({
        "env": copied.env,
        "agent": args.name,
        "runner": "opencode",
    });
    if let Some(m) = model {
        settings["model"] = json!(m);
    }
    if let Some(v) = variant {
        settings["variant"] = json!(v);
    }
    if let Some(v) = opencode_agent {
        settings["opencodeAgent"] = json!(v);
    }
    if let Some(v) = attach {
        settings["attach"] = json!(v);
    }
    if let Some(v) = copied.port {
        settings["port"] = json!(v);
    }
    if let Some(v) = copied.share {
        settings["share"] = json!(v);
    }
    if let Some(v) = copied.title {
        settings["title"] = json!(v);
    }
    if let Some(v) = copied.files {
        settings["files"] = v;
    }
    if let Some(v) = copied.fallback_models {
        settings["fallbackModels"] = v;
    }
    if let Some(v) = copied.opencode_config {
        settings["opencodeConfig"] = v;
    }
    if let Some(v) = copied.enabled_mcp {
        settings["enabledMcpjsonServers"] = v;
    }
    if let Some(v) = copied.expose_peers {
        settings["exposePeers"] = json!(v);
    }

    if let Some(skill_md) = copied.skill {
        let skill_path = opencode_skill_path(ws, args.name);
        if let Some(parent) = skill_path.parent() {
            std::fs::create_dir_all(parent).map_err(io)?;
        }
        std::fs::write(&skill_path, &skill_md).map_err(io)?;
    }

    let config_path = opencode_settings_path(ws, args.name);
    write_json_atomic(&config_path, &settings).map_err(io)?;
    Ok(Created { prompt_path, config_path, warnings: Vec::new() })
}

fn copy_source(ws: &Path, rel: &str) -> Result<CopiedSource, String> {
    let (path, agent_name) = resolve_source_path(ws, rel)?;
    let src =
        read_json(&path).ok_or_else(|| format!("copyEnvFrom introuvable: {}", path.display()))?;
    let skill = agent_name.and_then(|name| {
        let p = opencode_skill_path(ws, name);
        std::fs::read_to_string(p).ok().filter(|s| !s.trim().is_empty())
    });
    Ok(CopiedSource {
        env: src.get("env").and_then(Value::as_object).cloned().unwrap_or_default(),
        model: str_field(&src, "model"),
        variant: str_field(&src, "variant"),
        opencode_agent: str_field(&src, "opencodeAgent"),
        attach: str_field(&src, "attach"),
        port: src.get("port").and_then(Value::as_u64).and_then(|n| u16::try_from(n).ok()),
        share: src.get("share").and_then(Value::as_bool),
        title: str_field(&src, "title"),
        files: src.get("files").cloned().filter(Value::is_array),
        fallback_models: src.get("fallbackModels").cloned().filter(Value::is_array),
        opencode_config: src.get("opencodeConfig").cloned().filter(|v| !v.is_null()),
        enabled_mcp: src.get("enabledMcpjsonServers").cloned().filter(Value::is_array),
        expose_peers: src.get("exposePeers").and_then(Value::as_bool),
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
    let (resolved, matched_oc) = if looks_like_agent_name {
        let oc = opencode_settings_path(ws, rel);
        if oc.is_file() {
            (oc, Some(rel))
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
    Ok((resolved, matched_oc))
}
