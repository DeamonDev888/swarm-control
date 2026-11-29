//! Client MCP minimal (HTTP/1.1 sur `TcpStream`) pour les déclencheurs mémoire du faux CLI.

use crate::args::Args;
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

const PROTOCOL: &str = "2026-07-28";
const IO_TIMEOUT: Duration = Duration::from_secs(10);

struct Target {
    host: String,
    port: u16,
    path: String,
}

/// Appelle `memory_store` sur le serveur `memory` configuré via `--mcp-config`.
pub fn store(args: &Args, text: &str) -> Result<String, String> {
    call_memory_tool(args, "memory_store", json!({ "text": text.trim() }))
}

/// Appelle `memory_search` sur le serveur `memory` configuré via `--mcp-config`.
pub fn search(args: &Args, query: &str) -> Result<String, String> {
    call_memory_tool(args, "memory_search", json!({ "query": query.trim() }))
}

fn call_memory_tool(args: &Args, tool: &str, arguments: Value) -> Result<String, String> {
    let url = memory_url(args)?;
    let target = parse_url(&url)?;

    let init_params = json!({
        "protocolVersion": PROTOCOL,
        "capabilities": {},
        "clientInfo": { "name": "fake_cli", "version": "0.1.0" },
        "_meta": meta()
    });
    // LiteMCP 2026-07-28 (sans état) répond -32601 sur `initialize` ; on tente d'abord
    // l'initialisation pour compatibilité avec les serveurs avec session, puis on enchaîne.
    let session_id = match post_rpc(&target, "initialize", None, None, 1, init_params) {
        Ok((init_resp, sid)) => {
            if let Some(err) = init_resp.get("error") {
                if err.get("code").and_then(Value::as_i64) != Some(-32601) {
                    return Err(format!("échec initialize MCP : {err}"));
                }
            }
            sid
        }
        Err(err) if err.contains("-32601") || err.contains("Unknown method") => None,
        Err(err) => return Err(err),
    };

    let call_params = json!({
        "name": tool,
        "arguments": arguments,
        "_meta": meta()
    });
    let (resp, _) =
        post_rpc(&target, "tools/call", Some(tool), session_id.as_deref(), 2, call_params)?;
    extract_tool_output(tool, &resp)
}

fn meta() -> Value {
    json!({
        "io.modelcontextprotocol/protocolVersion": PROTOCOL,
        "io.modelcontextprotocol/clientCapabilities": {}
    })
}

fn memory_url(args: &Args) -> Result<String, String> {
    let path =
        args.after("--mcp-config").ok_or_else(|| "drapeau --mcp-config absent".to_string())?;
    let raw = std::fs::read_to_string(&path)
        .map_err(|e| format!("lecture de {path} impossible : {e}"))?;
    let doc: Value =
        serde_json::from_str(&raw).map_err(|e| format!("JSON invalide dans {path} : {e}"))?;
    doc.pointer("/mcpServers/memory/url")
        .and_then(Value::as_str)
        .map(String::from)
        .ok_or_else(|| format!("mcpServers.memory.url absent de {path}"))
}

fn parse_url(url: &str) -> Result<Target, String> {
    let rest =
        url.strip_prefix("http://").ok_or_else(|| format!("schéma http:// attendu dans {url}"))?;
    let (authority, path) = match rest.split_once('/') {
        Some((a, p)) => (a, format!("/{p}")),
        None => (rest, "/".to_string()),
    };
    let (host, port_str) =
        authority.rsplit_once(':').ok_or_else(|| format!("port absent dans {url}"))?;
    let port: u16 = port_str.parse().map_err(|e| format!("port invalide dans {url} : {e}"))?;
    Ok(Target { host: host.to_string(), port, path })
}

fn post_rpc(
    target: &Target,
    method: &str,
    tool: Option<&str>,
    session_id: Option<&str>,
    id: u64,
    params: Value,
) -> Result<(Value, Option<String>), String> {
    let body = json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": method,
        "params": params
    })
    .to_string();

    let mut head = format!(
        "POST {} HTTP/1.1\r\n\
         Host: {}:{}\r\n\
         Content-Type: application/json\r\n\
         Accept: application/json, text/event-stream\r\n\
         MCP-Protocol-Version: {PROTOCOL}\r\n\
         Mcp-Method: {method}\r\n",
        target.path, target.host, target.port
    );
    if let Some(name) = tool {
        head.push_str(&format!("Mcp-Name: {name}\r\n"));
    }
    if let Some(sid) = session_id {
        head.push_str(&format!("Mcp-Session-Id: {sid}\r\n"));
    }
    head.push_str(&format!("Content-Length: {}\r\nConnection: close\r\n\r\n", body.len()));

    let mut stream = TcpStream::connect((target.host.as_str(), target.port))
        .map_err(|e| format!("connexion MCP impossible ({}:{}) : {e}", target.host, target.port))?;
    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
    stream.write_all(head.as_bytes()).map_err(|e| format!("envoi en-tête MCP : {e}"))?;
    stream.write_all(body.as_bytes()).map_err(|e| format!("envoi corps MCP : {e}"))?;

    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).map_err(|e| format!("lecture réponse MCP : {e}"))?;
    let text = String::from_utf8_lossy(&raw);
    parse_http_response(&text)
}

fn parse_http_response(text: &str) -> Result<(Value, Option<String>), String> {
    let (headers, payload) = text
        .split_once("\r\n\r\n")
        .or_else(|| text.split_once("\n\n"))
        .ok_or_else(|| "réponse HTTP MCP vide ou tronquée".to_string())?;
    let status: u16 = headers
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse().ok())
        .ok_or_else(|| format!("ligne de statut HTTP invalide : {headers}"))?;

    let sid = header_value(headers, "mcp-session-id");
    let chunked = header_value(headers, "transfer-encoding")
        .is_some_and(|v| v.to_ascii_lowercase().contains("chunked"));
    let body = if chunked { dechunk(payload) } else { payload.to_string() };

    if status >= 400 {
        return Err(format!("statut HTTP MCP {status} : {}", body.trim()));
    }

    let is_sse = header_value(headers, "content-type")
        .is_some_and(|v| v.to_ascii_lowercase().contains("text/event-stream"))
        || body.trim_start().starts_with("data:")
        || body.trim_start().starts_with("event:");

    let value = if is_sse { parse_sse_json(&body)? } else { parse_plain_json(&body)? };
    Ok((value, sid))
}

fn header_value(headers: &str, name: &str) -> Option<String> {
    let needle = name.to_ascii_lowercase();
    for line in headers.lines().skip(1) {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().to_ascii_lowercase() == needle {
                return Some(v.trim().to_string());
            }
        }
    }
    None
}

fn dechunk(mut s: &str) -> String {
    let mut out = String::new();
    while let Some((size, rest)) = s.split_once("\r\n") {
        let hex = size.split(';').next().unwrap_or("").trim();
        let n = usize::from_str_radix(hex, 16).unwrap_or(0);
        if n == 0 || rest.len() < n {
            break;
        }
        out.push_str(&rest[..n]);
        s = rest[n..].trim_start_matches("\r\n");
    }
    out
}

fn parse_plain_json(body: &str) -> Result<Value, String> {
    serde_json::from_str(body.trim())
        .map_err(|e| format!("JSON MCP invalide ({e}) : {}", body.trim()))
}

fn parse_sse_json(body: &str) -> Result<Value, String> {
    let mut data_lines: Vec<&str> = Vec::new();
    let mut last_err = None;
    for line in body.lines().chain(std::iter::once("")) {
        let line = line.trim_end_matches('\r');
        if line.is_empty() {
            if !data_lines.is_empty() {
                let joined = data_lines.join("\n");
                data_lines.clear();
                match serde_json::from_str::<Value>(joined.trim()) {
                    Ok(v) if v.get("result").is_some() || v.get("error").is_some() => return Ok(v),
                    Ok(_) => {}
                    Err(e) => last_err = Some(e.to_string()),
                }
            }
        } else if let Some(rest) = line.strip_prefix("data:") {
            data_lines.push(rest.strip_prefix(' ').unwrap_or(rest));
        }
    }
    Err(format!(
        "aucun message JSON-RPC dans le flux SSE ({}) : {}",
        last_err.unwrap_or_else(|| "vide".into()),
        body.trim()
    ))
}

fn extract_tool_output(tool: &str, resp: &Value) -> Result<String, String> {
    if let Some(err) = resp.get("error") {
        return Err(format!("erreur JSON-RPC {tool} : {err}"));
    }
    let result =
        resp.get("result").ok_or_else(|| format!("réponse {tool} sans result : {resp}"))?;
    let payload = result
        .get("structuredContent")
        .cloned()
        .or_else(|| result["content"][0]["text"].as_str().map(|s| Value::String(s.to_string())))
        .unwrap_or_else(|| result.clone());
    if result.get("isError").and_then(Value::as_bool).unwrap_or(false) {
        return Err(format!("outil {tool} en erreur : {payload}"));
    }
    Ok(match payload {
        Value::String(s) => s,
        other => other.to_string(),
    })
}
