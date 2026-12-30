//! Serveurs MCP déclarés dans le `.mcp.json` du workspace.

use super::paths::global_mcp_path;
use crate::store::{read_existing, read_json};
use serde_json::{Map, Value};
use std::path::Path;

/// Configuration complète des serveurs (`mcpServers`), vide si absente.
pub fn global_mcp_servers(ws: &Path) -> Map<String, Value> {
    read_json(&global_mcp_path(ws))
        .and_then(|v| v.get("mcpServers").and_then(Value::as_object).cloned())
        .unwrap_or_default()
}

/// Comme [`global_mcp_servers`], mais un `.mcp.json` mal formé est une erreur : à employer
/// avant de réécrire la configuration d'un agent.
pub fn existing_mcp_servers(ws: &Path) -> Result<Map<String, Value>, String> {
    servers_in(&global_mcp_path(ws))
}

/// Section `mcpServers` d'un fichier ; vide s'il est absent, erreur s'il est illisible.
pub fn servers_in(path: &Path) -> Result<Map<String, Value>, String> {
    Ok(read_existing(path)?
        .and_then(|v| v.get("mcpServers").and_then(Value::as_object).cloned())
        .unwrap_or_default())
}

pub fn mcp_server_names(ws: &Path) -> Vec<String> {
    global_mcp_servers(ws).keys().cloned().collect()
}
