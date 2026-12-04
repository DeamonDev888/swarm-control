use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const EXE_EXT: &str = std::env::consts::EXE_SUFFIX;

/// Racine du dépôt (`parent` du dossier `xtask`).
pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask doit résider à la racine du dépôt")
        .to_path_buf()
}

pub fn step(msg: &str) {
    eprintln!("\n==> {msg}");
}

/// Vérifie le format semver `X.Y.Z` ou `X.Y.Z-prerelease`.
pub fn is_valid_semver(v: &str) -> bool {
    let (core, pre) = match v.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (v, None),
    };
    let parts: Vec<&str> = core.split('.').collect();
    if parts.len() != 3 {
        return false;
    }
    if parts.iter().any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit())) {
        return false;
    }
    if let Some(p) = pre {
        if p.is_empty() || !p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-') {
            return false;
        }
    }
    true
}

/// Exécute une commande en héritant de stdout/stderr et échoue si son code != 0.
pub fn run_status(cmd: &mut Command, label: &str) -> Result<(), String> {
    let status = cmd.status().map_err(|e| format!("impossible de lancer {label} : {e}"))?;
    if !status.success() {
        return Err(format!("{label} a échoué (code {:?})", status.code()));
    }
    Ok(())
}

/// Exécute une commande et renvoie son stdout UTF-8.
pub fn run_output(cmd: &mut Command, label: &str) -> Result<String, String> {
    let out = cmd.output().map_err(|e| format!("impossible de lancer {label} : {e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!("{label} a échoué (code {:?}) : {}", out.status.code(), stderr.trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Date UTC au format `YYYY-MM-DD`.
pub fn today_ymd() -> String {
    let (y, m, d, _, _, _) = utc_components();
    format!("{y:04}-{m:02}-{d:02}")
}

/// Horodatage UTC ISO-8601 (`YYYY-MM-DDTHH:MM:SSZ`).
pub fn utc_now_iso8601() -> String {
    let (y, m, d, hh, mm, ss) = utc_components();
    format!("{y:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}Z")
}

/// Algorithme civil-from-days (Howard Hinnant) sans dépendance externe.
fn utc_components() -> (i64, u32, u32, u32, u32, u32) {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64;
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400) as u32;
    let hh = sod / 3600;
    let mm = (sod % 3600) / 60;
    let ss = sod % 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y, m as u32, d as u32, hh, mm, ss)
}

/// Dossier temporaire supprimé automatiquement au `Drop`.
pub struct TempDir {
    path: PathBuf,
}

impl TempDir {
    pub fn new(prefix: &str) -> Result<Self, String> {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let pid = std::process::id();
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("{prefix}-{pid}-{nanos}-{n}"));
        fs::create_dir_all(&path)
            .map_err(|e| format!("création du dossier temporaire {} : {e}", path.display()))?;
        Ok(Self { path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// Processus enfant arrêté proprement (y compris son arbre) au `Drop`.
pub struct ChildGuard {
    child: Option<Child>,
}

impl ChildGuard {
    pub fn new(child: Child) -> Self {
        Self { child: Some(child) }
    }

    pub fn id(&self) -> Option<u32> {
        self.child.as_ref().map(Child::id)
    }

    pub fn try_wait(&mut self) -> Result<Option<std::process::ExitStatus>, std::io::Error> {
        match self.child.as_mut() {
            Some(c) => c.try_wait(),
            None => Ok(None),
        }
    }

    pub fn stop(&mut self) {
        let Some(mut child) = self.child.take() else {
            return;
        };
        let pid = child.id();
        if let Ok(Some(_)) = child.try_wait() {
            return;
        }
        #[cfg(windows)]
        {
            let _ = Command::new("taskkill")
                .args(["/F", "/T", "/PID", &pid.to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            let _ = child.kill();
            let _ = child.wait();
        }
        #[cfg(not(windows))]
        {
            let _ = Command::new("kill")
                .args(["-TERM", &pid.to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            let deadline = Instant::now() + Duration::from_secs(3);
            while Instant::now() < deadline {
                if let Ok(Some(_)) = child.try_wait() {
                    return;
                }
                thread::sleep(Duration::from_millis(100));
            }
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Attend que `needle` apparaisse dans `logfile` tout en vérifiant que `child` reste vivant.
pub fn wait_banner(
    child: &mut ChildGuard,
    logfile: &Path,
    needle: &str,
    timeout: Duration,
) -> Result<String, String> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if let Ok(content) = fs::read_to_string(logfile) {
            if content.contains(needle) {
                return Ok(content);
            }
        }
        if let Ok(Some(status)) = child.try_wait() {
            let log = fs::read_to_string(logfile).unwrap_or_default();
            return Err(format!(
                "le processus s'est arrêté prématurément (code {:?}) avant '{needle}'. Log :\n{log}",
                status.code()
            ));
        }
        thread::sleep(Duration::from_millis(100));
    }
    let log = fs::read_to_string(logfile).unwrap_or_default();
    Err(format!("délai dépassé en attendant '{needle}' dans {}. Log :\n{log}", logfile.display()))
}

/// Extrait la première URL `http://127.0.0.1:<port><suffix>` suivant `prefix` dans `text`.
pub fn extract_local_url(text: &str, prefix: &str) -> Option<String> {
    let idx = text.find(prefix)?;
    let rest = &text[idx + prefix.len()..];
    let url: String = rest
        .chars()
        .take_while(|c| !c.is_whitespace() && *c != ')' && *c != ',' && *c != '"')
        .collect();
    if url.starts_with("http://127.0.0.1:") { Some(url) } else { None }
}

/// Requête HTTP/1.1 minimale vers `http://127.0.0.1:PORT/path` (zéro dépendance réseau externe).
pub fn http_request(
    method: &str,
    url: &str,
    extra_headers: &[(&str, &str)],
    body: Option<&str>,
    timeout: Duration,
) -> Result<(u16, String), String> {
    let stripped = url.strip_prefix("http://").ok_or_else(|| format!("URL non HTTP : {url}"))?;
    let (host_port, path) = match stripped.find('/') {
        Some(i) => (&stripped[..i], &stripped[i..]),
        None => (stripped, "/"),
    };

    let mut stream = TcpStream::connect(host_port)
        .map_err(|e| format!("connexion HTTP vers {host_port} : {e}"))?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));

    let body_bytes = body.map(str::as_bytes).unwrap_or(&[]);
    let mut req = format!("{method} {path} HTTP/1.1\r\nHost: {host_port}\r\nConnection: close\r\n");
    for (k, v) in extra_headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    if body.is_some() {
        req.push_str(&format!("Content-Length: {}\r\n", body_bytes.len()));
    }
    req.push_str("\r\n");

    stream
        .write_all(req.as_bytes())
        .and_then(|_| stream.write_all(body_bytes))
        .and_then(|_| stream.flush())
        .map_err(|e| format!("envoi HTTP vers {url} : {e}"))?;

    let mut reader = BufReader::new(stream);
    let mut status_line = String::new();
    reader
        .read_line(&mut status_line)
        .map_err(|e| format!("lecture statut HTTP depuis {url} : {e}"))?;
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| format!("ligne de statut HTTP invalide : {status_line:?}"))?;

    let mut headers: BTreeMap<String, String> = BTreeMap::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).map_err(|e| format!("lecture en-tête HTTP : {e}"))?;
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }

    let is_chunked = headers
        .get("transfer-encoding")
        .is_some_and(|v| v.to_ascii_lowercase().contains("chunked"));

    let raw_body = if is_chunked {
        read_chunked(&mut reader)?
    } else if let Some(len_str) = headers.get("content-length") {
        let len: usize =
            len_str.parse().map_err(|e| format!("Content-Length invalide ({len_str}) : {e}"))?;
        let mut buf = vec![0u8; len];
        reader
            .read_exact(&mut buf)
            .map_err(|e| format!("lecture corps HTTP ({len} octets) : {e}"))?;
        buf
    } else {
        let mut buf = Vec::new();
        reader.read_to_end(&mut buf).map_err(|e| format!("lecture corps HTTP : {e}"))?;
        buf
    };

    let body_text = String::from_utf8_lossy(&raw_body).into_owned();
    Ok((status, body_text))
}

fn read_chunked<R: BufRead>(reader: &mut R) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    loop {
        let mut size_line = String::new();
        reader.read_line(&mut size_line).map_err(|e| format!("lecture taille chunk : {e}"))?;
        let hex = size_line.trim().split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(hex, 16)
            .map_err(|e| format!("taille chunk invalide ({hex:?}) : {e}"))?;
        if size == 0 {
            break;
        }
        let mut chunk = vec![0u8; size];
        reader
            .read_exact(&mut chunk)
            .map_err(|e| format!("lecture chunk ({size} octets) : {e}"))?;
        out.extend_from_slice(&chunk);
        let mut crlf = String::new();
        let _ = reader.read_line(&mut crlf);
    }
    Ok(out)
}

/// Appel JSON-RPC `tools/call` sur `/mcp` et extraction de `structuredContent` (ou `content[0].text`).
pub fn mcp_call(url: &str, tool: &str, args: &Value) -> Result<Value, String> {
    let payload = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {
            "name": tool,
            "arguments": args,
            "_meta": {
                "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                "io.modelcontextprotocol/clientCapabilities": {},
            },
        },
    });
    let body = serde_json::to_string(&payload)
        .map_err(|e| format!("sérialisation requête MCP {tool} : {e}"))?;
    let (status, resp) = http_request(
        "POST",
        url,
        &[
            ("Content-Type", "application/json"),
            ("Accept", "application/json"),
            ("MCP-Protocol-Version", "2026-07-28"),
            ("Mcp-Method", "tools/call"),
            ("Mcp-Name", tool),
        ],
        Some(&body),
        Duration::from_secs(120),
    )?;
    if status != 200 {
        return Err(format!("{tool} HTTP {status} : {resp}"));
    }
    let doc: Value =
        serde_json::from_str(&resp).map_err(|e| format!("{tool} JSON invalide ({e}) : {resp}"))?;
    if let Some(err) = doc.get("error").filter(|v| !v.is_null()) {
        return Err(format!("{tool} JSON-RPC error : {err}"));
    }
    let res = doc
        .get("result")
        .and_then(Value::as_object)
        .ok_or_else(|| format!("{tool} sans result : {resp}"))?;
    if res.get("isError").and_then(Value::as_bool) == Some(true) {
        return Err(format!("{tool} isError=true : {resp}"));
    }
    if let Some(sc) = res.get("structuredContent").filter(|v| !v.is_null()) {
        return Ok(sc.clone());
    }
    let text = res
        .get("content")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|c| c.get("text"))
        .cloned()
        .unwrap_or(Value::Null);
    Ok(text)
}

/// Retourne `(memory_bytes, threads)` pour le processus `pid`.
pub fn proc_stats(pid: u32) -> Result<(u64, u64), String> {
    #[cfg(windows)]
    {
        let script = format!(
            "$p = Get-Process -Id {pid} -ErrorAction Stop; Write-Output (\"$($p.WorkingSet64) $($p.Threads.Count)\")"
        );
        let out = run_output(
            Command::new("powershell.exe").args(["-NoProfile", "-Command", &script]),
            "Get-Process",
        )?;
        let parts: Vec<&str> = out.split_whitespace().collect();
        if parts.len() != 2 {
            return Err(format!("mesure mémoire/fils illisible (pid={pid}, sortie='{out}')"));
        }
        let b: u64 = parts[0].parse().map_err(|_| format!("mémoire invalide : {}", parts[0]))?;
        let t: u64 = parts[1].parse().map_err(|_| format!("fils invalide : {}", parts[1]))?;
        if b == 0 || t == 0 {
            return Err(format!("mesure mémoire/fils nulle (pid={pid})"));
        }
        Ok((b, t))
    }
    #[cfg(target_os = "linux")]
    {
        let out = run_output(
            Command::new("ps").args(["-o", "rss=,nlwp=", "-p", &pid.to_string()]),
            "ps",
        )?;
        let parts: Vec<&str> = out.split_whitespace().collect();
        if parts.len() != 2 {
            return Err(format!("mesure mémoire/fils illisible (pid={pid}, sortie='{out}')"));
        }
        let rss_kib: u64 = parts[0].parse().map_err(|_| format!("RSS invalide : {}", parts[0]))?;
        let t: u64 = parts[1].parse().map_err(|_| format!("nlwp invalide : {}", parts[1]))?;
        let b = rss_kib * 1024;
        if b == 0 || t == 0 {
            return Err(format!("mesure mémoire/fils nulle (pid={pid})"));
        }
        Ok((b, t))
    }
    #[cfg(all(not(windows), not(target_os = "linux")))]
    {
        let rss_out =
            run_output(Command::new("ps").args(["-o", "rss=", "-p", &pid.to_string()]), "ps rss")?;
        let rss_kib: u64 =
            rss_out.trim().parse().map_err(|_| format!("RSS invalide : {rss_out}"))?;
        let thr_out = run_output(Command::new("ps").args(["-M", "-p", &pid.to_string()]), "ps -M")?;
        let t = thr_out.lines().skip(1).count() as u64;
        let b = rss_kib * 1024;
        if b == 0 || t == 0 {
            return Err(format!("mesure mémoire/fils nulle (pid={pid})"));
        }
        Ok((b, t))
    }
}

/// Compte les processus `fake_cli` enfants directs de `parent_pid`.
pub fn count_fake_cli(parent_pid: u32) -> Result<u64, String> {
    #[cfg(windows)]
    {
        let script = format!(
            "@(Get-CimInstance Win32_Process -Filter \"Name='fake_cli.exe'\" | Where-Object {{ $_.ParentProcessId -eq {parent_pid} }}).Count"
        );
        let out = run_output(
            Command::new("powershell.exe").args(["-NoProfile", "-Command", &script]),
            "count_fake_cli",
        )?;
        out.trim()
            .parse::<u64>()
            .map_err(|_| format!("comptage fake_cli impossible (sortie='{out}')"))
    }
    #[cfg(not(windows))]
    {
        let out = run_output(Command::new("ps").args(["-eo", "ppid=,args="]), "ps")?;
        let count = out
            .lines()
            .filter(|line| {
                let mut it = line.split_whitespace();
                let ppid_ok = it.next().and_then(|s| s.parse::<u32>().ok()) == Some(parent_pid);
                ppid_ok && line.contains("fake_cli")
            })
            .count() as u64;
        Ok(count)
    }
}

/// Arrondit des octets en Mio à 2 décimales (ex. `3.61`).
pub fn bytes_to_mib(bytes: u64) -> f64 {
    ((bytes as f64 / 1_048_576.0) * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_validation() {
        assert!(is_valid_semver("0.4.2"));
        assert!(is_valid_semver("1.0.0-rc.1"));
        assert!(is_valid_semver("10.20.30-alpha-1"));
        assert!(!is_valid_semver("0.4"));
        assert!(!is_valid_semver("v0.4.2"));
        assert!(!is_valid_semver("0.4.2-"));
        assert!(!is_valid_semver("0.4.x"));
    }

    #[test]
    fn extract_url_from_banner() {
        let log = "2026-12-01 swarm-control MCP sur http://127.0.0.1:45123/mcp prêt\n";
        assert_eq!(
            extract_local_url(log, "MCP sur ").as_deref(),
            Some("http://127.0.0.1:45123/mcp")
        );
    }
}
