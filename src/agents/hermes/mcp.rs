//! Écriture de la section `mcp_servers:` du `config.yaml` Hermes.

use super::yaml::{strip_mcp_section, yaml_scalar};
use crate::agents::files::io;
use crate::agents::mcp::global_mcp_servers;
use serde_json::Value;
use std::path::Path;

/// Réécrit la section `mcp_servers:` avec les `servers` demandés (connus du `.mcp.json`).
pub fn set_hermes_mcp(ws: &Path, profile_dir: &Path, servers: &[String]) -> Result<(), String> {
    let all = global_mcp_servers(ws);
    let blocks: Vec<(String, Vec<String>)> = servers
        .iter()
        .filter_map(|name| all.get(name).map(|cfg| (name.clone(), render_body(cfg))))
        .collect();
    write_blocks(profile_dir, &blocks)
}

/// Réécrit la section `mcp_servers:` avec des blocs déjà rendus (`nom` + lignes
/// indentées de 4). Le reste du `config.yaml` est conservé.
pub fn write_blocks(profile_dir: &Path, blocks: &[(String, Vec<String>)]) -> Result<(), String> {
    let config_path = profile_dir.join("config.yaml");
    let current = std::fs::read_to_string(&config_path).unwrap_or_default();

    let mut body = strip_mcp_section(&current);
    if !blocks.is_empty() {
        body.push_str("\n\nmcp_servers:\n");
        for (name, lines) in blocks {
            body.push_str(&format!("  {name}:\n"));
            for line in lines {
                body.push_str(line);
                body.push('\n');
            }
        }
    }
    body.push('\n');
    std::fs::write(&config_path, body).map_err(io)
}

/// Lignes YAML du corps d'un serveur (`url` [+ `headers`] ou `command` + `args`), indentées de 4.
///
/// Les valeurs de `headers` peuvent référencer une variable du `.env` du profil (`${NOM}`,
/// résolue par Hermes au lancement) : le secret reste dans le `.env`, jamais dans `config.yaml`.
pub fn render_body(cfg: &Value) -> Vec<String> {
    if let Some(url) = cfg.get("url").and_then(Value::as_str) {
        let mut lines = vec![format!("    url: {}", yaml_scalar(url))];
        if let Some(headers) = cfg.get("headers").and_then(Value::as_object) {
            let rendered: Vec<String> = headers
                .iter()
                .filter_map(|(k, v)| {
                    v.as_str().map(|v| format!("      {}: {}", yaml_scalar(k), yaml_scalar(v)))
                })
                .collect();
            if !rendered.is_empty() {
                lines.push("    headers:".into());
                lines.extend(rendered);
            }
        }
        return lines;
    }
    let Some(command) = cfg.get("command").and_then(Value::as_str) else {
        return Vec::new();
    };
    let mut lines = vec![format!("    command: {}", yaml_scalar(command))];
    let args: Vec<&str> = cfg
        .get("args")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    if !args.is_empty() {
        lines.push("    args:".into());
        lines.extend(args.iter().map(|a| format!("    - {}", yaml_scalar(a))));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::render_body;
    use serde_json::json;

    #[test]
    fn renders_url_and_command_servers() {
        assert_eq!(
            render_body(&json!({"url": "http://127.0.0.1:3099/mcp"})),
            vec!["    url: http://127.0.0.1:3099/mcp"]
        );
        let cmd = render_body(&json!({"command": "node", "args": ["db.js"]}));
        assert_eq!(cmd, vec!["    command: node", "    args:", "    - db.js"]);
        assert!(render_body(&json!({})).is_empty());
    }

    #[test]
    fn renders_http_headers_keeping_env_references() {
        let body = render_body(&json!({
            "url": "http://127.0.0.1:23080/mcp",
            "headers": {"Authorization": "Bearer ${ARENA_AGENT_TOKEN}"}
        }));
        assert_eq!(
            body,
            vec![
                "    url: http://127.0.0.1:23080/mcp",
                "    headers:",
                "      Authorization: \"Bearer ${ARENA_AGENT_TOKEN}\"",
            ]
        );
    }
}
