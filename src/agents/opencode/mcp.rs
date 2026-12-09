//! Fichier MCP propre à un agent OpenCode (`.mcp.<nom>.json`) et conversion vers
//! le format `opencode.json` (`"mcp": { "<nom>": { "type": "local"|"remote", ... } }`).

use crate::agents::files::io;
use crate::agents::mcp::global_mcp_servers;
use crate::agents::paths::opencode_mcp_path;
use crate::store::write_json_atomic;
use serde_json::{Map, Value, json};
use std::path::Path;

/// Écrit `.mcp.<nom>.json` avec les seuls `servers` demandés (connus du `.mcp.json`).
pub fn write_agent_mcp(ws: &Path, name: &str, servers: &[String]) -> Result<(), String> {
    let all = global_mcp_servers(ws);
    let picked: Map<String, Value> =
        servers.iter().filter_map(|s| all.get(s).map(|cfg| (s.clone(), cfg.clone()))).collect();
    write_json_atomic(&opencode_mcp_path(ws, name), &json!({ "mcpServers": picked })).map_err(io)
}

/// Convertit un objet `mcpServers` (format `.mcp.json` / Claude / pairs) au format
/// attendu par OpenCode dans `opencode.json` (`OPENCODE_CONFIG_CONTENT.mcp`).
pub fn to_opencode_mcp_map(servers: &Map<String, Value>) -> Map<String, Value> {
    let mut out = Map::new();
    for (name, cfg) in servers {
        if let Some(entry) = convert_server(cfg) {
            out.insert(name.clone(), entry);
        }
    }
    out
}

fn convert_server(cfg: &Value) -> Option<Value> {
    let obj = cfg.as_object()?;

    // Déjà au format natif OpenCode (`type: "local"` ou `type: "remote"`).
    if let Some(kind) = obj.get("type").and_then(Value::as_str) {
        if kind == "local" || kind == "remote" {
            return Some(cfg.clone());
        }
    }

    // Serveur distant (HTTP / SSE) : `{ url, headers? }`.
    if let Some(url) = obj.get("url").and_then(Value::as_str).filter(|u| !u.trim().is_empty()) {
        let mut remote = Map::new();
        remote.insert("type".into(), json!("remote"));
        remote.insert("url".into(), json!(url));
        remote.insert("enabled".into(), json!(true));
        if let Some(headers) = obj.get("headers").and_then(Value::as_object) {
            if !headers.is_empty() {
                remote.insert("headers".into(), Value::Object(headers.clone()));
            }
        }
        return Some(Value::Object(remote));
    }

    // Serveur local stdio : `{ command: "npx", args?: [...], env?: {...} }`.
    let mut cmd_vec: Vec<Value> = match obj.get("command") {
        Some(Value::String(s)) if !s.trim().is_empty() => vec![json!(s)],
        Some(Value::Array(arr)) if !arr.is_empty() => arr.clone(),
        _ => return None,
    };
    if let Some(args) = obj.get("args").and_then(Value::as_array) {
        cmd_vec.extend(args.iter().cloned());
    }
    let mut local = Map::new();
    local.insert("type".into(), json!("local"));
    local.insert("command".into(), Value::Array(cmd_vec));
    local.insert("enabled".into(), json!(true));
    if let Some(env) = obj
        .get("env")
        .or_else(|| obj.get("environment"))
        .and_then(Value::as_object)
        .filter(|e| !e.is_empty())
    {
        local.insert("environment".into(), Value::Object(env.clone()));
    }
    Some(Value::Object(local))
}

#[cfg(test)]
mod tests {
    use super::to_opencode_mcp_map;
    use serde_json::json;

    #[test]
    fn converts_stdio_and_remote_mcp_servers_to_opencode_format() {
        let input = json!({
            "local_pg": {
                "command": "npx",
                "args": ["-y", "@mcp/postgres"],
                "env": { "PG_URI": "postgres://localhost/db" }
            },
            "peer_bob": {
                "type": "http",
                "url": "http://127.0.0.1:4100/mcp",
                "headers": { "Authorization": "Bearer tok" }
            },
            "already_native": {
                "type": "local",
                "command": ["uvx", "my-tool"],
                "enabled": true
            }
        });
        let map = to_opencode_mcp_map(input.as_object().unwrap());
        assert_eq!(map["local_pg"]["type"], "local");
        assert_eq!(map["local_pg"]["command"], json!(["npx", "-y", "@mcp/postgres"]));
        assert_eq!(map["local_pg"]["environment"]["PG_URI"], "postgres://localhost/db");
        assert_eq!(map["local_pg"]["enabled"], true);

        assert_eq!(map["peer_bob"]["type"], "remote");
        assert_eq!(map["peer_bob"]["url"], "http://127.0.0.1:4100/mcp");
        assert_eq!(map["peer_bob"]["headers"]["Authorization"], "Bearer tok");

        assert_eq!(map["already_native"]["type"], "local");
        assert_eq!(map["already_native"]["command"], json!(["uvx", "my-tool"]));
    }
}
