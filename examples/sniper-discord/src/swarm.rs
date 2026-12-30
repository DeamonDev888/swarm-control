use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};
use thiserror::Error;
use tracing::{info, warn};

use crate::config::RouteConfig;

/// Strict `LiteMCP` / swarm-control protocol version (no `initialize` handshake).
pub const MCP_PROTOCOL_VERSION: &str = "2026-07-28";

/// Errors returned by the `swarm-control` MCP client.
#[derive(Debug, Error)]
pub enum SwarmError {
    #[error("swarm-control injoignable ({url}): {source}")]
    Unreachable { url: String, source: reqwest::Error },

    #[error("swarm-control timeout après {secs}s")]
    Timeout { secs: u64 },

    #[error("swarm-control HTTP {status}: {body}")]
    Http { status: u16, body: String },

    #[error("swarm-control JSON illisible: {0}")]
    InvalidJson(String),

    #[error("swarm-control JSON-RPC: {0}")]
    JsonRpc(String),

    #[error("swarm-control {tool}: {message}")]
    ToolFailed { tool: String, message: String },
}

impl SwarmError {
    /// Raw diagnostic text of tool / JSON-RPC failures (empty for transport errors).
    fn upstream_text(&self) -> &str {
        match self {
            Self::ToolFailed { message, .. }
            | Self::JsonRpc(message)
            | Self::InvalidJson(message) => message,
            Self::Http { body, .. } => body,
            Self::Unreachable { .. } | Self::Timeout { .. } => "",
        }
    }

    /// `true` when the model provider refused every credential (quota, balance, invalid key):
    /// retrying immediately cannot succeed.
    pub fn is_credential_failure(&self) -> bool {
        let lower = self.upstream_text().to_ascii_lowercase();
        [
            "insufficient balance",
            "insufficient_balance",
            "rate_limit",
            "token plan",
            "authentication failed",
            "authentication_error",
            "invalid api key",
            "http 401",
            "http 402",
            "http 429",
        ]
        .iter()
        .any(|needle| lower.contains(needle))
    }

    /// `true` when one immediate retry is worth it: swarm-control unreachable (restart in
    /// progress) or an upstream failure flagged `"retryable":true` that is not a credential
    /// exhaustion. Timeouts are never retried (the turn may still be running).
    pub fn is_retryable(&self) -> bool {
        match self {
            Self::Unreachable { .. } => true,
            Self::Timeout { .. } => false,
            _ => {
                self.upstream_text().contains("\"retryable\":true") && !self.is_credential_failure()
            }
        }
    }

    /// Short, secret-free message safe to show in a public Discord channel. The raw error
    /// (which may contain token prefixes or internal paths) stays in the service journal.
    pub fn user_message(&self) -> String {
        let lower = self.upstream_text().to_ascii_lowercase();
        match self {
            Self::Unreachable { .. } => "swarm-control injoignable (redémarrage en cours ?).".into(),
            Self::Timeout { secs } => format!("délai dépassé après {secs}s."),
            _ if self.is_credential_failure() => {
                "clés du modèle épuisées ou invalides (quota, solde ou clé refusée). Réessaie plus tard."
                    .into()
            }
            _ if lower.contains("context length")
                || lower.contains("context_length")
                || lower.contains("prompt is too long") =>
            {
                "contexte de session saturé : lance `reset` puis réessaie.".into()
            }
            _ => "erreur interne de l'agent (détails dans le journal du service).".into(),
        }
    }
}

/// Summary of an agent returned by `list_agents { details: true }`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentInfo {
    pub name: String,
    pub runner: String,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub resident: Option<ResidentInfo>,
}

/// Resident endpoint info when an agent is actively resident.
#[derive(Debug, Clone, Deserialize)]
pub struct ResidentInfo {
    #[serde(default)]
    pub url: Option<String>,
}

/// Async client talking to `swarm-control` over MCP `2026-07-28`.
pub struct SwarmClient {
    url: String,
    token: Option<String>,
    http: reqwest::Client,
    turn_timeout: Duration,
    next_id: AtomicU64,
}

impl SwarmClient {
    pub fn new(
        url: impl Into<String>,
        token: Option<String>,
        turn_timeout: Duration,
    ) -> Result<Self, reqwest::Error> {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .build()?;
        Ok(Self {
            url: url.into(),
            token: token.filter(|t| !t.trim().is_empty()),
            http,
            turn_timeout,
            next_id: AtomicU64::new(1),
        })
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    /// Invokes a `swarm-control` MCP tool with the strict `2026-07-28` envelope.
    pub async fn call_tool(
        &self,
        name: &str,
        arguments: Value,
        timeout: Duration,
    ) -> Result<Value, SwarmError> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let body = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": {
                "_meta": {
                    "io.modelcontextprotocol/protocolVersion": MCP_PROTOCOL_VERSION,
                    "io.modelcontextprotocol/clientCapabilities": {}
                },
                "name": name,
                "arguments": arguments,
            }
        });

        let mut req = self
            .http
            .post(&self.url)
            .timeout(timeout)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json")
            .header("MCP-Protocol-Version", MCP_PROTOCOL_VERSION)
            .header("Mcp-Method", "tools/call")
            .header("Mcp-Name", name)
            .json(&body);

        if let Some(token) = &self.token {
            req = req.header("Authorization", format!("Bearer {token}"));
        }

        let resp = req.send().await.map_err(|err| {
            if err.is_timeout() {
                SwarmError::Timeout {
                    secs: timeout.as_secs(),
                }
            } else {
                SwarmError::Unreachable {
                    url: self.url.clone(),
                    source: err,
                }
            }
        })?;

        let status = resp.status();
        if !status.is_success() {
            let text = resp.text().await.unwrap_or_default();
            return Err(SwarmError::Http {
                status: status.as_u16(),
                body: text.chars().take(300).collect(),
            });
        }

        let value: Value = resp
            .json()
            .await
            .map_err(|e| SwarmError::InvalidJson(e.to_string()))?;

        if let Some(err) = value.get("error") {
            return Err(SwarmError::JsonRpc(err.to_string()));
        }

        let result = value.get("result").cloned().unwrap_or(Value::Null);
        let payload = extract_tool_payload(&result);
        if result.get("isError").and_then(Value::as_bool) == Some(true) {
            return Err(SwarmError::ToolFailed {
                tool: name.to_owned(),
                message: payload.to_string(),
            });
        }

        Ok(payload)
    }

    /// Lists all configured agents in `swarm-control`.
    pub async fn list_agents(&self) -> Result<Vec<AgentInfo>, SwarmError> {
        let payload = self
            .call_tool(
                "list_agents",
                json!({ "details": true }),
                Duration::from_secs(15),
            )
            .await?;

        let agents_val = payload
            .get("agents")
            .cloned()
            .unwrap_or_else(|| Value::Array(Vec::new()));

        serde_json::from_value(agents_val)
            .map_err(|e| SwarmError::InvalidJson(format!("list_agents: {e}")))
    }

    /// Starts (or wakes) a resident agent in `swarm-control`.
    pub async fn start_resident(&self, name: &str, runner: &str) -> Result<Value, SwarmError> {
        self.call_tool(
            "agent_resident",
            json!({
                "action": "start",
                "name": name,
                "runner": runner,
            }),
            Duration::from_secs(30),
        )
        .await
    }

    /// Kills any currently running `run_control` job belonging to `agent_name`.
    /// Returns the number of runs killed.
    pub async fn kill_running_for(&self, agent_name: &str) -> Result<usize, SwarmError> {
        let listed = self
            .call_tool(
                "run_control",
                json!({ "action": "list" }),
                Duration::from_secs(15),
            )
            .await?;

        let runs = listed
            .get("runs")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        let mut killed = 0usize;
        for run in runs {
            let status = run.get("status").and_then(Value::as_str).unwrap_or("");
            let agent = run
                .get("agentName")
                .or_else(|| run.get("agent"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let run_id = run.get("runId").and_then(Value::as_str).unwrap_or("");
            if status == "running" && agent == agent_name && !run_id.is_empty() {
                let _ = self
                    .call_tool(
                        "run_control",
                        json!({ "action": "kill", "runId": run_id }),
                        Duration::from_secs(15),
                    )
                    .await?;
                killed += 1;
            }
        }
        Ok(killed)
    }

    /// Executes a turn on a persistent agent via `run_agent`.
    /// When `auto_resume` is `false`, `swarm-control` starts a fresh session for that turn.
    pub async fn run_agent(
        &self,
        runner: &str,
        agent_name: &str,
        prompt: &str,
        auto_resume: bool,
    ) -> Result<String, SwarmError> {
        let mut args = json!({
            "runner": runner,
            "agentName": agent_name,
            "prompt": prompt,
        });
        if !auto_resume {
            args["autoResume"] = json!(false);
        }

        let payload = self.call_tool("run_agent", args, self.turn_timeout).await?;

        if let Some(err) = payload.get("error").and_then(Value::as_str) {
            return Err(SwarmError::ToolFailed {
                tool: "run_agent".to_owned(),
                message: err.to_owned(),
            });
        }

        if let Some(text) = payload.get("result").and_then(Value::as_str) {
            return Ok(text.to_owned());
        }
        if let Some(text) = payload.as_str() {
            return Ok(text.to_owned());
        }

        Err(SwarmError::ToolFailed {
            tool: "run_agent".to_owned(),
            message: format!("réponse sans champ `result`: {payload}"),
        })
    }

    /// Watchdog: checks every route marked `resident = true` and starts any dormant agent.
    /// Returns the number of residents restarted.
    pub async fn ensure_residents_ready(&self, routes: &[RouteConfig]) -> Result<usize, SwarmError> {
        let agents = self.list_agents().await?;
        let mut restarted = 0usize;

        for route in routes.iter().filter(|r| r.resident) {
            let found = agents.iter().find(|a| a.name == route.agent_name);
            let is_live = found.is_some_and(|a| a.resident.is_some());

            if is_live {
                continue;
            }

            if found.is_none() {
                warn!(
                    agent = %route.agent_name,
                    runner = %route.runner,
                    "agent introuvable dans swarm-control (list_agents); tentative de démarrage résident ignorée"
                );
                continue;
            }

            info!(
                agent = %route.agent_name,
                runner = %route.runner,
                "agent résident dormant détecté — relance via agent_resident"
            );
            match self.start_resident(&route.agent_name, &route.runner).await {
                Ok(resp) => {
                    info!(
                        agent = %route.agent_name,
                        resident = %resp,
                        "résident démarré avec succès"
                    );
                    restarted += 1;
                }
                Err(err) => {
                    warn!(
                        agent = %route.agent_name,
                        error = %err,
                        "échec du redémarrage du résident"
                    );
                }
            }
        }

        Ok(restarted)
    }
}

/// Extracts the JSON value of a `LiteMCP` tool result (`structuredContent`, else the
/// first text content parsed as JSON, else the raw text).
fn extract_tool_payload(result: &Value) -> Value {
    if let Some(sc) = result.get("structuredContent") {
        return sc.clone();
    }
    let text = result
        .get("content")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|item| item.get("text"))
        .and_then(Value::as_str);

    match text {
        Some(t) => serde_json::from_str(t).unwrap_or_else(|_| Value::String(t.to_owned())),
        None => result.clone(),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Arc;

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio::sync::Mutex;

    use super::*;
    use crate::config::OutputMode;

    type RecordedRequest = (HashMap<String, String>, Value);

    async fn spawn_mock_mcp(
        responses: Vec<(&'static str, Value)>,
    ) -> (
        String,
        Arc<Mutex<Vec<RecordedRequest>>>,
        tokio::task::JoinHandle<()>,
    ) {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind mock listener");
        let addr = listener.local_addr().expect("local addr");
        let recorded = Arc::new(Mutex::new(Vec::new()));
        let recorded_clone = Arc::clone(&recorded);

        let handle = tokio::spawn(async move {
            for (status_line, body_json) in responses {
                let (mut stream, _) = listener.accept().await.expect("accept conn");
                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                let mut header_end = None;
                let mut content_length = 0usize;

                loop {
                    let n = stream.read(&mut tmp).await.expect("read req");
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    if header_end.is_none()
                        && let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n")
                    {
                        header_end = Some(pos + 4);
                        let hdr_str = String::from_utf8_lossy(&buf[..pos]);
                        for line in hdr_str.lines().skip(1) {
                            if let Some((k, v)) = line.split_once(':')
                                && k.trim().eq_ignore_ascii_case("content-length")
                            {
                                content_length = v.trim().parse().unwrap_or(0);
                            }
                        }
                    }
                    if let Some(end) = header_end
                        && buf.len() >= end + content_length
                    {
                        break;
                    }
                }

                let end = header_end.expect("http headers");
                let hdr_str = String::from_utf8_lossy(&buf[..end - 4]);
                let mut headers = HashMap::new();
                for line in hdr_str.lines().skip(1) {
                    if let Some((k, v)) = line.split_once(':') {
                        headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_owned());
                    }
                }
                let body_val: Value =
                    serde_json::from_slice(&buf[end..end + content_length]).expect("json req body");
                recorded_clone.lock().await.push((headers, body_val));

                let resp_bytes = serde_json::to_vec(&body_json).expect("serialize resp");
                let resp_http = format!(
                    "HTTP/1.1 {status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    resp_bytes.len()
                );
                stream
                    .write_all(resp_http.as_bytes())
                    .await
                    .expect("write hdr");
                stream.write_all(&resp_bytes).await.expect("write body");
            }
        });

        (format!("http://{addr}/mcp"), recorded, handle)
    }

    #[tokio::test]
    async fn sends_strict_2026_07_28_headers_and_parses_result() {
        let ok_resp = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "result": {
                "structuredContent": { "result": "ok-from-sniper" }
            }
        });
        let (url, recorded, handle) = spawn_mock_mcp(vec![("200 OK", ok_resp)]).await;
        let client = SwarmClient::new(&url, Some("secret-tok".to_owned()), Duration::from_secs(5))
            .expect("client");

        let reply = client
            .run_agent("hermes", "sniperbot_analyst", "ping", true)
            .await
            .expect("run_agent ok");
        assert_eq!(reply, "ok-from-sniper");
        handle.await.expect("mock done");

        let reqs = recorded.lock().await;
        assert_eq!(reqs.len(), 1);
        let (hdrs, body) = &reqs[0];
        assert_eq!(
            hdrs.get("mcp-protocol-version").map(String::as_str),
            Some("2026-07-28")
        );
        assert_eq!(
            hdrs.get("mcp-method").map(String::as_str),
            Some("tools/call")
        );
        assert_eq!(hdrs.get("mcp-name").map(String::as_str), Some("run_agent"));
        assert_eq!(
            hdrs.get("authorization").map(String::as_str),
            Some("Bearer secret-tok")
        );
        assert_eq!(
            body["params"]["_meta"]["io.modelcontextprotocol/protocolVersion"],
            "2026-07-28"
        );
        assert_eq!(
            body["params"]["arguments"],
            json!({
                "runner": "hermes",
                "agentName": "sniperbot_analyst",
                "prompt": "ping"
            })
        );
    }

    #[test]
    fn user_message_never_leaks_upstream_details() {
        let err = SwarmError::ToolFailed {
            tool: "run_agent".to_owned(),
            message: r#"EXIT_CODE_1: Anthropic 401 — authentication failed. Token prefix: sk-cp-Zj06O5... HTTP 401: invalid api key","retryable":true"#.to_owned(),
        };
        let shown = err.user_message();
        assert!(!shown.contains("sk-"), "préfixe de clé exposé : {shown}");
        assert!(shown.contains("clés du modèle"));
        assert!(err.is_credential_failure());
        assert!(!err.is_retryable(), "une panne de clés ne doit pas être relancée");
    }

    #[test]
    fn retries_only_transient_upstream_failures() {
        let transient = SwarmError::ToolFailed {
            tool: "run_agent".to_owned(),
            message: r#"{"error":{"code":"upstream","message":"EXIT_CODE_1: broken pipe","retryable":true}}"#
                .to_owned(),
        };
        assert!(transient.is_retryable());
        assert_eq!(
            transient.user_message(),
            "erreur interne de l'agent (détails dans le journal du service)."
        );

        let fatal = SwarmError::ToolFailed {
            tool: "run_agent".to_owned(),
            message: r#"{"error":{"code":"bad_request","retryable":false}}"#.to_owned(),
        };
        assert!(!fatal.is_retryable());
        assert!(!SwarmError::Timeout { secs: 600 }.is_retryable());
    }

    #[tokio::test]
    async fn watchdog_restarts_only_dormant_residents() {
        let list_resp = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "result": {
                "structuredContent": {
                    "agents": [
                        { "name": "sniperbot_analyst", "runner": "hermes", "resident": null },
                        { "name": "already_live", "runner": "hermes", "resident": { "url": "http://127.0.0.1:23084/mcp" } }
                    ]
                }
            }
        });
        let start_resp = json!({
            "jsonrpc": "2.0",
            "id": 2,
            "result": {
                "structuredContent": { "url": "http://127.0.0.1:23084/mcp" }
            }
        });
        let (url, recorded, handle) =
            spawn_mock_mcp(vec![("200 OK", list_resp), ("200 OK", start_resp)]).await;

        let client = SwarmClient::new(&url, None, Duration::from_secs(5)).expect("client");
        let routes = vec![
            RouteConfig {
                prefix: "!sniper".to_owned(),
                agent_name: "sniperbot_analyst".to_owned(),
                runner: "hermes".to_owned(),
                display_name: None,
                resident: true,
                output_mode: OutputMode::McpOnly,
                embed_color: 0x0000_FF41,
            },
            RouteConfig {
                prefix: "!live".to_owned(),
                agent_name: "already_live".to_owned(),
                runner: "hermes".to_owned(),
                display_name: None,
                resident: true,
                output_mode: OutputMode::Direct,
                embed_color: 0x0000_DDFF,
            },
        ];

        let restarted = client
            .ensure_residents_ready(&routes)
            .await
            .expect("watchdog ok");
        assert_eq!(restarted, 1);
        handle.await.expect("mock done");

        let reqs = recorded.lock().await;
        assert_eq!(reqs.len(), 2);
        assert_eq!(reqs[0].1["params"]["name"], "list_agents");
        assert_eq!(reqs[1].1["params"]["name"], "agent_resident");
        assert_eq!(
            reqs[1].1["params"]["arguments"],
            json!({
                "action": "start",
                "name": "sniperbot_analyst",
                "runner": "hermes"
            })
        );
    }
}
