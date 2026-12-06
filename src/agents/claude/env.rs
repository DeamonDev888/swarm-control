//! Variables d'environnement d'un nouvel agent Claude.

use super::token::{anthropic_api_key, anthropic_token, claude_oauth_token};
use crate::agents::paths::{antigravity_settings_path, claude_settings_path};
use crate::config;
use serde_json::{Map, Value, json};
use std::path::{Component, Path, PathBuf};

/// Variables par défaut d'un agent : modèle, jeton/clé, URL de l'API, délai.
pub fn default_env(model: &str, agent: &str) -> Map<String, Value> {
    let mut env = Map::new();
    env.insert("ANTHROPIC_MODEL".into(), json!(model));
    if let Some(token) = anthropic_token() {
        env.insert("ANTHROPIC_AUTH_TOKEN".into(), json!(token));
    } else if let Some(api_key) = anthropic_api_key() {
        env.insert("ANTHROPIC_API_KEY".into(), json!(api_key));
    } else if let Some(oauth) = claude_oauth_token() {
        env.insert("CLAUDE_CODE_OAUTH_TOKEN".into(), json!(oauth));
    }
    let base_url =
        config::var("ANTHROPIC_BASE_URL").unwrap_or_else(|| "https://api.anthropic.com".into());
    env.insert("ANTHROPIC_BASE_URL".into(), json!(base_url));
    let timeout = config::var("AGENT_TIMEOUT_MS").unwrap_or_else(|| "3000000".into());
    env.insert("AGENT_TIMEOUT_MS".into(), json!(timeout));
    env.insert("agent".into(), json!(agent));
    env
}

/// Variables d'un agent authentifié par compte Claude (`claude auth login`), sans jeton API.
pub fn account_env(model: &str, agent: &str) -> Map<String, Value> {
    let mut env = Map::new();
    env.insert("ANTHROPIC_MODEL".into(), json!(model));
    if let Some(base_url) = config::var("ANTHROPIC_BASE_URL").filter(|s| !s.trim().is_empty()) {
        env.insert("ANTHROPIC_BASE_URL".into(), json!(base_url));
    }
    let timeout = config::var("AGENT_TIMEOUT_MS").unwrap_or_else(|| "3000000".into());
    env.insert("AGENT_TIMEOUT_MS".into(), json!(timeout));
    env.insert("agent".into(), json!(agent));
    env
}

/// Le jeu de variables contient-il un moyen de s'authentifier ?
pub fn has_credentials(env: &Map<String, Value>) -> bool {
    ["ANTHROPIC_AUTH_TOKEN", "ANTHROPIC_API_KEY", "CLAUDE_CODE_OAUTH_TOKEN"]
        .iter()
        .any(|k| env.get(*k).and_then(Value::as_str).is_some_and(|s| !s.is_empty()))
}

/// Contenu repris d'un settings existant (`copyEnvFrom`).
pub struct Copied {
    pub env: Map<String, Value>,
    pub servers: Option<Vec<String>>,
    pub auth_mode: Option<String>,
}

pub fn copy_from(ws: &Path, rel: &str) -> Result<Copied, String> {
    let source = resolve_inside(ws, rel)?;
    let content = std::fs::read_to_string(&source)
        .map_err(|e| format!("copyEnvFrom illisible ({}): {e}", source.display()))?;
    let parsed: Value = serde_json::from_str(content.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("copyEnvFrom n'est pas du JSON valide: {e}"))?;
    Ok(Copied {
        env: parsed.get("env").and_then(Value::as_object).cloned().unwrap_or_default(),
        servers: parsed
            .get("enabledMcpjsonServers")
            .and_then(Value::as_array)
            .map(|l| l.iter().filter_map(|v| v.as_str().map(String::from)).collect()),
        auth_mode: parsed.get("authMode").and_then(Value::as_str).map(String::from),
    })
}

fn resolve_inside(ws: &Path, rel: &str) -> Result<PathBuf, String> {
    let p = Path::new(rel);
    if p.is_absolute()
        || p.components()
            .any(|c| matches!(c, Component::Prefix(_) | Component::RootDir | Component::ParentDir))
    {
        return Err(format!("copyEnvFrom sort du workspace: {rel}"));
    }
    let looks_like_agent_name =
        !rel.contains('/') && !rel.contains('\\') && !rel.ends_with(".json");
    let resolved = if looks_like_agent_name {
        let claude = claude_settings_path(ws, rel);
        if claude.is_file() {
            claude
        } else {
            let agy = antigravity_settings_path(ws, rel);
            if agy.is_file() { agy } else { ws.join(p) }
        }
    } else {
        ws.join(p)
    };
    if resolved.exists() {
        let canon_ws = ws.canonicalize().map_err(|e| format!("workspace illisible: {e}"))?;
        let canon_src =
            resolved.canonicalize().map_err(|e| format!("copyEnvFrom illisible: {e}"))?;
        if !canon_src.starts_with(&canon_ws) {
            return Err(format!("copyEnvFrom sort du workspace: {rel}"));
        }
    }
    Ok(resolved)
}

#[cfg(test)]
mod tests {
    use super::resolve_inside;
    use std::path::Path;

    #[test]
    fn parent_dir_is_refused() {
        assert!(resolve_inside(Path::new("/ws"), "../secret.json").is_err());
        assert!(resolve_inside(Path::new("/ws"), "/etc/passwd").is_err());
        assert!(resolve_inside(Path::new("/ws"), ".claude/settings_a.json").is_ok());
    }
}
