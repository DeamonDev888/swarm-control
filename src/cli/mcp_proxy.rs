//! `mcp-proxy` : pont stdio ↔ MCP Streamable HTTP avec expansion dynamique des `${VAR}`.
//!
//! Permet de déclarer une entrée stdio partagée (notamment dans `.agents/mcp_config.json`
//! pour Antigravity) qui résout les variables d'environnement (`--header "Authorization: Bearer ${VAR}"`)
//! au moment de l'exécution, dans l'environnement propre à chaque agent.
//!
//! Protocole :
//! - lit les messages JSON-RPC 2.0 ligne par ligne sur `stdin` ;
//! - les transmet en `POST` HTTP/1.1 (`http://` natif en Rust, `https://` via `curl`) ;
//! - propage `Mcp-Session-Id` d'une requête à l'autre ;
//! - gère les réponses `application/json`, `text/event-stream` (SSE) et `202`/`204` vides ;
//! - écrit uniquement du JSON-RPC sur `stdout` (les diagnostics vont sur `stderr`).

use crate::config;
use serde_json::{Value, json};
use std::fs::OpenOptions;
use std::io::{self, BufRead, BufReader, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Point d'entrée CLI : `swarm-control mcp-proxy <url> [--header "K: V"]…`.
pub fn run(url: &str, raw_headers: &[String], timeout_ms: u64) -> Result<(), String> {
    let endpoint = Endpoint::parse(url)?;
    let headers = parse_headers(raw_headers)?;
    let timeout = Duration::from_millis(timeout_ms.max(1_000));
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());
    serve_stdio(BufReader::new(stdin.lock()), &mut out, &endpoint, &headers, timeout)
}

/// Cible HTTP/HTTPS analysée.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    pub url: String,
    pub https: bool,
    pub host: String,
    pub port: u16,
    pub path: String,
}

impl Endpoint {
    pub fn parse(url: &str) -> Result<Self, String> {
        let trimmed = url.trim();
        if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err(format!("mcp-proxy: URL invalide « {url} »"));
        }
        let (https, rest) = if let Some(r) = trimmed.strip_prefix("http://") {
            (false, r)
        } else if let Some(r) = trimmed.strip_prefix("https://") {
            (true, r)
        } else {
            return Err(format!("mcp-proxy: schéma http:// ou https:// attendu (« {url} »)"));
        };
        let (authority, path) = match rest.split_once('/') {
            Some((a, p)) => (a, format!("/{p}")),
            None => (rest, "/".to_string()),
        };
        if authority.is_empty() {
            return Err(format!("mcp-proxy: hôte manquant dans « {url} »"));
        }
        let default_port = if https { 443 } else { 80 };
        let (host, port) = split_authority(authority, default_port)
            .ok_or_else(|| format!("mcp-proxy: autorité invalide dans « {url} »"))?;
        Ok(Self { url: trimmed.to_string(), https, host, port, path })
    }

    fn host_header(&self) -> String {
        let default_port = if self.https { 443 } else { 80 };
        let formatted_host =
            if self.host.contains(':') { format!("[{}]", self.host) } else { self.host.clone() };
        if self.port == default_port {
            formatted_host
        } else {
            format!("{formatted_host}:{}", self.port)
        }
    }
}

fn split_authority(authority: &str, default_port: u16) -> Option<(String, u16)> {
    if let Some(rest) = authority.strip_prefix('[') {
        let (host, after) = rest.split_once(']')?;
        if host.is_empty() {
            return None;
        }
        if after.is_empty() {
            return Some((host.to_string(), default_port));
        }
        let port = after.strip_prefix(':')?.parse::<u16>().ok()?;
        return Some((host.to_string(), port));
    }
    match authority.rsplit_once(':') {
        Some((host, port_str)) if !host.is_empty() => {
            let port = port_str.parse::<u16>().ok()?;
            Some((host.to_string(), port))
        }
        Some(_) => None,
        None => Some((authority.to_string(), default_port)),
    }
}

/// Analyse chaque `--header "Nom: Valeur"` et interpole `${VAR}` / `$VAR` depuis l'environnement.
pub fn parse_headers(raw_headers: &[String]) -> Result<Vec<(String, String)>, String> {
    parse_headers_with(raw_headers, config::interpolate)
}

fn parse_headers_with(
    raw_headers: &[String],
    expand: impl Fn(&str) -> String,
) -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::with_capacity(raw_headers.len());
    for raw in raw_headers {
        let Some((name, val)) = raw.split_once(':') else {
            return Err(format!("mcp-proxy: --header attend « Nom: Valeur » (reçu « {raw} »)"));
        };
        let name = name.trim();
        let value = expand(val.trim());
        if name.is_empty() || name.chars().any(|c| c == '\r' || c == '\n' || c.is_control()) {
            return Err(format!("mcp-proxy: nom d'en-tête invalide « {name} »"));
        }
        if value.chars().any(|c| c == '\r' || c == '\n') {
            return Err(format!("mcp-proxy: valeur d'en-tête invalide pour « {name} »"));
        }
        out.push((name.to_string(), value));
    }
    Ok(out)
}

/// Boucle principale stdio ↔ HTTP (testable sans stdin/stdout globaux).
pub fn serve_stdio<R: BufRead, W: Write>(
    mut reader: R,
    writer: &mut W,
    endpoint: &Endpoint,
    headers: &[(String, String)],
    timeout: Duration,
) -> Result<(), String> {
    let mut session_id: Option<String> = None;
    let mut line = String::new();
    loop {
        line.clear();
        let n =
            reader.read_line(&mut line).map_err(|e| format!("mcp-proxy: lecture stdin: {e}"))?;
        if n == 0 {
            break;
        }
        let payload = line.trim();
        if payload.is_empty() {
            continue;
        }
        let parsed: Value = match serde_json::from_str(payload) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("mcp-proxy: JSON-RPC invalide ignoré: {e}");
                let err = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": { "code": -32700, "message": format!("Parse error: {e}") }
                });
                write_json_line(writer, &err.to_string())?;
                continue;
            }
        };
        let req_id = parsed.get("id").cloned();

        match post_mcp(endpoint, headers, session_id.as_deref(), payload, timeout) {
            Ok(resp) => {
                if let Some(sid) = resp.session_id {
                    session_id = Some(sid);
                }
                if !(200..300).contains(&resp.status) {
                    let msg = format!(
                        "mcp-proxy: HTTP {} — {}",
                        resp.status,
                        resp.body.trim().chars().take(300).collect::<String>()
                    );
                    eprintln!("{msg}");
                    if let Some(id) = req_id {
                        write_rpc_error(writer, id, &msg)?;
                    }
                    continue;
                }
                for out_line in extract_response_messages(&resp.content_type, &resp.body) {
                    write_json_line(writer, &out_line)?;
                }
            }
            Err(err) => {
                let msg = format!("mcp-proxy: {err}");
                eprintln!("{msg}");
                if let Some(id) = req_id {
                    write_rpc_error(writer, id, &msg)?;
                }
            }
        }
    }
    Ok(())
}

fn write_rpc_error<W: Write>(writer: &mut W, id: Value, message: &str) -> Result<(), String> {
    let err = json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": -32000,
            "message": message,
        }
    });
    write_json_line(writer, &err.to_string())
}

fn write_json_line<W: Write>(writer: &mut W, line: &str) -> Result<(), String> {
    writer.write_all(line.as_bytes()).map_err(|e| format!("mcp-proxy: écriture stdout: {e}"))?;
    writer.write_all(b"\n").map_err(|e| format!("mcp-proxy: écriture stdout: {e}"))?;
    writer.flush().map_err(|e| format!("mcp-proxy: flush stdout: {e}"))
}

/// Extrait les messages JSON-RPC d'une réponse HTTP (`application/json` ou `text/event-stream`).
fn extract_response_messages(content_type: &str, body: &str) -> Vec<String> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if content_type.to_ascii_lowercase().contains("text/event-stream") {
        let mut messages = Vec::new();
        let mut data_lines: Vec<&str> = Vec::new();
        for raw_line in body.lines() {
            let line = raw_line.trim_end_matches('\r');
            if line.is_empty() {
                flush_sse_event(&mut data_lines, &mut messages);
            } else if let Some(rest) = line.strip_prefix("data:") {
                data_lines.push(rest.strip_prefix(' ').unwrap_or(rest));
            }
        }
        flush_sse_event(&mut data_lines, &mut messages);
        return messages;
    }
    vec![compact_json_line(trimmed)]
}

fn flush_sse_event(data_lines: &mut Vec<&str>, messages: &mut Vec<String>) {
    if data_lines.is_empty() {
        return;
    }
    let joined = data_lines.join("\n");
    data_lines.clear();
    let trimmed = joined.trim();
    if trimmed.is_empty() {
        return;
    }
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        messages.push(compact_json_line(trimmed));
    }
}

fn compact_json_line(raw: &str) -> String {
    match serde_json::from_str::<Value>(raw) {
        Ok(v) => serde_json::to_string(&v).unwrap_or_else(|_| raw.replace(['\r', '\n'], " ")),
        Err(_) => raw.replace(['\r', '\n'], " "),
    }
}

struct HttpResponse {
    status: u16,
    content_type: String,
    session_id: Option<String>,
    body: String,
}

fn post_mcp(
    endpoint: &Endpoint,
    headers: &[(String, String)],
    session_id: Option<&str>,
    body: &str,
    timeout: Duration,
) -> Result<HttpResponse, String> {
    if endpoint.https {
        post_via_curl(endpoint, headers, session_id, body, timeout)
    } else {
        post_plain_http(endpoint, headers, session_id, body, timeout)
    }
}

fn post_plain_http(
    endpoint: &Endpoint,
    headers: &[(String, String)],
    session_id: Option<&str>,
    body: &str,
    timeout: Duration,
) -> Result<HttpResponse, String> {
    let deadline = Instant::now() + timeout;
    let connect_timeout = timeout.min(Duration::from_secs(10));
    let mut addrs = (endpoint.host.as_str(), endpoint.port)
        .to_socket_addrs()
        .map_err(|e| format!("résolution {}:{}: {e}", endpoint.host, endpoint.port))?;
    let Some(first_addr) = addrs.next() else {
        return Err(format!("adresse introuvable: {}:{}", endpoint.host, endpoint.port));
    };
    let mut stream = TcpStream::connect_timeout(&first_addr, connect_timeout);
    if stream.is_err() {
        for addr in addrs {
            if let Ok(s) = TcpStream::connect_timeout(&addr, connect_timeout) {
                stream = Ok(s);
                break;
            }
        }
    }
    let mut stream =
        stream.map_err(|e| format!("connexion {}:{}: {e}", endpoint.host, endpoint.port))?;
    stream.set_read_timeout(Some(timeout)).map_err(|e| e.to_string())?;
    stream.set_write_timeout(Some(timeout)).map_err(|e| e.to_string())?;

    let mut head = format!(
        "POST {} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\nAccept: application/json, text/event-stream\r\n",
        endpoint.path,
        endpoint.host_header()
    );
    for (name, value) in headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    if let Some(sid) = session_id {
        head.push_str(&format!("Mcp-Session-Id: {sid}\r\n"));
    }
    head.push_str(&format!("Content-Length: {}\r\nConnection: close\r\n\r\n", body.len()));
    head.push_str(body);

    stream.write_all(head.as_bytes()).map_err(|e| e.to_string())?;
    stream.flush().map_err(|e| e.to_string())?;

    let raw = crate::peers::http::read_all(&mut stream, deadline)?;
    parse_http_response(&raw)
}

/// Repli `https://` via `curl`, en passant les en-têtes dans un fichier de config
/// temporaire (`-K`) afin qu'aucun secret n'apparaisse dans les arguments du process.
fn post_via_curl(
    endpoint: &Endpoint,
    headers: &[(String, String)],
    session_id: Option<&str>,
    body: &str,
    timeout: Duration,
) -> Result<HttpResponse, String> {
    let cfg = TempCurlConfig::create(endpoint, headers, session_id, timeout)?;
    let mut child = Command::new("curl")
        .args(["-sS", "-i", "-X", "POST", "-K"])
        .arg(&cfg.path)
        .args(["--data-binary", "@-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("impossible de lancer curl pour HTTPS: {e}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(body.as_bytes()).map_err(|e| format!("écriture stdin curl: {e}"))?;
    }
    let output = child.wait_with_output().map_err(|e| format!("attente curl: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("curl a échoué ({}): {}", output.status, stderr.trim()));
    }
    parse_http_response(&output.stdout)
}

struct TempCurlConfig {
    path: PathBuf,
}

impl TempCurlConfig {
    fn create(
        endpoint: &Endpoint,
        headers: &[(String, String)],
        session_id: Option<&str>,
        timeout: Duration,
    ) -> Result<Self, String> {
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
        let path = std::env::temp_dir()
            .join(format!("swarm-mcp-proxy-{}-{seq}-{nanos}.cfg", std::process::id()));
        let mut content = String::new();
        content.push_str(&format!("url = \"{}\"\n", escape_curl_cfg(&endpoint.url)));
        content.push_str(&format!("max-time = {}\n", timeout.as_secs().max(1)));
        content.push_str("header = \"Content-Type: application/json\"\n");
        content.push_str("header = \"Accept: application/json, text/event-stream\"\n");
        for (name, value) in headers {
            content.push_str(&format!(
                "header = \"{}: {}\"\n",
                escape_curl_cfg(name),
                escape_curl_cfg(value)
            ));
        }
        if let Some(sid) = session_id {
            content.push_str(&format!("header = \"Mcp-Session-Id: {}\"\n", escape_curl_cfg(sid)));
        }
        // Le fichier porte le jeton : créé neuf (jamais à travers un lien ou un
        // fichier préexistant) et lisible par son seul propriétaire.
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file =
            options.open(&path).map_err(|e| format!("création config temporaire curl: {e}"))?;
        // Construit avant l'écriture : `Drop` efface aussi un fichier partiel.
        let cfg = Self { path };
        file.write_all(content.as_bytes())
            .map_err(|e| format!("écriture config temporaire curl: {e}"))?;
        Ok(cfg)
    }
}

impl Drop for TempCurlConfig {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

fn escape_curl_cfg(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn parse_http_response(raw: &[u8]) -> Result<HttpResponse, String> {
    // Certains proxys ou `100 Continue` émettent plusieurs blocs d'en-têtes `HTTP/...`.
    let mut slice = raw;
    let (head_bytes, body_bytes) = loop {
        let Some(pos) = slice.windows(4).position(|w| w == b"\r\n\r\n") else {
            return Err("réponse HTTP vide ou incomplète".into());
        };
        let head = &slice[..pos];
        let rest = &slice[pos + 4..];
        let head_str = String::from_utf8_lossy(head);
        let status = parse_status_code(&head_str);
        if (status == Some(100) || head_str.contains("Connection established"))
            && rest.starts_with(b"HTTP/")
        {
            slice = rest;
            continue;
        }
        break (head, rest);
    };

    let head_str = String::from_utf8_lossy(head_bytes);
    let status = parse_status_code(&head_str).ok_or_else(|| {
        format!("statut HTTP illisible: {}", head_str.lines().next().unwrap_or(""))
    })?;

    let mut content_type = String::new();
    let mut session_id = None;
    let mut chunked = false;
    for line in head_str.lines().skip(1) {
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim();
            let val = v.trim();
            if key.eq_ignore_ascii_case("content-type") {
                content_type = val.to_string();
            } else if key.eq_ignore_ascii_case("mcp-session-id") && !val.is_empty() {
                session_id = Some(val.to_string());
            } else if key.eq_ignore_ascii_case("transfer-encoding")
                && val.to_ascii_lowercase().contains("chunked")
            {
                chunked = true;
            }
        }
    }

    let decoded = if chunked { dechunk_bytes(body_bytes) } else { body_bytes.to_vec() };
    Ok(HttpResponse {
        status,
        content_type,
        session_id,
        body: String::from_utf8_lossy(&decoded).into_owned(),
    })
}

fn parse_status_code(head_str: &str) -> Option<u16> {
    head_str.lines().next()?.split_whitespace().nth(1)?.parse::<u16>().ok()
}

fn dechunk_bytes(mut s: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(pos) = s.windows(2).position(|w| w == b"\r\n") {
        let size_line = String::from_utf8_lossy(&s[..pos]);
        let size_hex = size_line.split(';').next().unwrap_or("").trim();
        let n = usize::from_str_radix(size_hex, 16).unwrap_or(0);
        let rest = &s[pos + 2..];
        if n == 0 || rest.len() < n {
            break;
        }
        out.extend_from_slice(&rest[..n]);
        s = &rest[n..];
        if let Some(after) = s.strip_prefix(b"\r\n") {
            s = after;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{
        Endpoint, TempCurlConfig, extract_response_messages, parse_headers_with,
        parse_http_response, serve_stdio,
    };
    use serde_json::{Value, json};
    use std::io::{BufReader, Cursor, Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    #[test]
    fn config_curl_neuve_privee_et_effacee() {
        let endpoint = Endpoint::parse("https://exemple.invalid/mcp").unwrap();
        let headers = [("Authorization".to_string(), "Bearer secret".to_string())];
        let cfg =
            TempCurlConfig::create(&endpoint, &headers, None, Duration::from_secs(1)).unwrap();
        let path = cfg.path.clone();
        assert!(std::fs::read_to_string(&path).unwrap().contains("Bearer secret"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        drop(cfg);
        assert!(!path.exists());
    }

    #[test]
    fn parses_http_and_https_endpoints() {
        let a = Endpoint::parse("http://127.0.0.1:4000/mcp").unwrap();
        assert!(!a.https);
        assert_eq!((a.host.as_str(), a.port, a.path.as_str()), ("127.0.0.1", 4000, "/mcp"));

        let b = Endpoint::parse("http://example.local/api/mcp").unwrap();
        assert_eq!((b.host.as_str(), b.port, b.path.as_str()), ("example.local", 80, "/api/mcp"));

        let c = Endpoint::parse("https://arena.example.com/mcp").unwrap();
        assert!(c.https);
        assert_eq!((c.host.as_str(), c.port, c.path.as_str()), ("arena.example.com", 443, "/mcp"));

        let d = Endpoint::parse("http://[::1]:8080/mcp").unwrap();
        assert_eq!((d.host.as_str(), d.port, d.path.as_str()), ("::1", 8080, "/mcp"));
        assert_eq!(d.host_header(), "[::1]:8080");

        assert!(Endpoint::parse("ftp://127.0.0.1/mcp").is_err());
        assert!(Endpoint::parse("http://127.0.0.1:4000/bad path").is_err());
    }

    #[test]
    fn expands_env_placeholders_in_headers() {
        let headers = parse_headers_with(
            &["Authorization: Bearer ${ARENA_TOKEN}".into(), "X-Tenant: static".into()],
            |s| s.replace("${ARENA_TOKEN}", "secret-42"),
        )
        .unwrap();
        assert_eq!(
            headers,
            vec![
                ("Authorization".into(), "Bearer secret-42".into()),
                ("X-Tenant".into(), "static".into()),
            ]
        );
        assert!(parse_headers_with(&["MalformedHeader".into()], |s| s.to_string()).is_err());
        assert!(
            parse_headers_with(&["Authorization: bad\r\nX-Inject: 1".into()], |s| s.to_string())
                .is_err()
        );
    }

    #[test]
    fn extracts_sse_and_json_responses() {
        let sse =
            "event: message\ndata: {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"ok\":true}}\n\n";
        assert_eq!(
            extract_response_messages("text/event-stream; charset=utf-8", sse),
            vec![r#"{"id":1,"jsonrpc":"2.0","result":{"ok":true}}"#]
        );
        let pretty = "{\n  \"jsonrpc\": \"2.0\",\n  \"id\": 2,\n  \"result\": {}\n}";
        assert_eq!(
            extract_response_messages("application/json", pretty),
            vec![r#"{"id":2,"jsonrpc":"2.0","result":{}}"#]
        );
        assert!(extract_response_messages("application/json", "").is_empty());
    }

    #[test]
    fn parses_chunked_http_response_with_session_id() {
        let raw = concat!(
            "HTTP/1.1 200 OK\r\n",
            "Content-Type: application/json\r\n",
            "Mcp-Session-Id: sess-99\r\n",
            "Transfer-Encoding: chunked\r\n\r\n",
            "2\r\n{}\r\n0\r\n\r\n"
        );
        let resp = parse_http_response(raw.as_bytes()).unwrap();
        assert_eq!(resp.status, 200);
        assert_eq!(resp.session_id.as_deref(), Some("sess-99"));
        assert_eq!(resp.body, "{}");
    }

    #[test]
    fn proxies_stdio_jsonrpc_with_headers_session_id_and_notifications() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let seen = Arc::new(Mutex::new(Vec::<String>::new()));
        let seen_srv = Arc::clone(&seen);

        let server = std::thread::spawn(move || {
            for idx in 0..3 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut raw = Vec::new();
                let mut buf = [0u8; 4096];
                loop {
                    let n = stream.read(&mut buf).unwrap();
                    if n == 0 {
                        break;
                    }
                    raw.extend_from_slice(&buf[..n]);
                    if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&raw[..pos]);
                        let content_len = head
                            .lines()
                            .find_map(|l| {
                                let (k, v) = l.split_once(':')?;
                                k.trim()
                                    .eq_ignore_ascii_case("content-length")
                                    .then(|| v.trim().parse::<usize>().ok())
                                    .flatten()
                            })
                            .unwrap_or(0);
                        if raw.len() >= pos + 4 + content_len {
                            break;
                        }
                    }
                }
                let req = String::from_utf8_lossy(&raw).into_owned();
                seen_srv.lock().unwrap().push(req);
                let resp = match idx {
                    0 => concat!(
                        "HTTP/1.1 200 OK\r\n",
                        "Content-Type: application/json\r\n",
                        "Mcp-Session-Id: sid-abc\r\n",
                        "Content-Length: 42\r\n\r\n",
                        r#"{"jsonrpc":"2.0","id":1,"result":{"v":1}}"#
                    )
                    .to_string(),
                    1 => "HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\n\r\n".to_string(),
                    _ => {
                        let body = "event: message\ndata: {\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"tools\":[]}}\n\n";
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\n\r\n{body}",
                            body.len()
                        )
                    }
                };
                stream.write_all(resp.as_bytes()).unwrap();
                let _ = stream.shutdown(std::net::Shutdown::Both);
            }
        });

        let endpoint = Endpoint::parse(&format!("http://{addr}/mcp")).unwrap();
        let headers = vec![("Authorization".into(), "Bearer tok-agent-a".into())];
        let input = concat!(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
            "\n",
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}"#,
            "\n"
        );
        let mut output = Vec::new();
        serve_stdio(
            BufReader::new(Cursor::new(input)),
            &mut output,
            &endpoint,
            &headers,
            Duration::from_secs(5),
        )
        .unwrap();
        server.join().unwrap();

        let lines: Vec<Value> = String::from_utf8(output)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(lines.len(), 2, "la notification 202 ne doit rien écrire sur stdout");
        assert_eq!(lines[0]["id"], json!(1));
        assert_eq!(lines[0]["result"]["v"], json!(1));
        assert_eq!(lines[1]["id"], json!(2));
        assert_eq!(lines[1]["result"]["tools"], json!([]));

        let captured = seen.lock().unwrap();
        assert_eq!(captured.len(), 3);
        assert!(captured[0].contains("Authorization: Bearer tok-agent-a\r\n"));
        assert!(!captured[0].contains("Mcp-Session-Id:"));
        assert!(captured[1].contains("Mcp-Session-Id: sid-abc\r\n"));
        assert!(captured[2].contains("Mcp-Session-Id: sid-abc\r\n"));
    }
}
