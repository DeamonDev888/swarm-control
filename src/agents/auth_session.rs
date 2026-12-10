//! Sessions de connexion OAuth interactives (capture de l'URL de login, envoi de code
//! sur stdin, suivi non bloquant) pour **Claude Code**, **Antigravity (`agy`)** et
//! **AutoClaw / `zcode`**.

use crate::agents::autoclaw::{engine as autoclaw_engine, settings as autoclaw_settings};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

const SESSION_TTL: Duration = Duration::from_secs(300);
const MAX_OUTPUT_BYTES: usize = 32 * 1024;
const POLL_STEP: Duration = Duration::from_millis(80);

static SESSION_SEQ: AtomicU64 = AtomicU64::new(1);

/// Cible d'une session de connexion OAuth.
#[derive(Clone, Debug)]
pub enum LoginTarget {
    Claude {
        claudeai: bool,
        console: bool,
        sso: bool,
        email: Option<String>,
    },
    Autoclaw {
        workspace: PathBuf,
        agent: String,
        provider: String,
    },
    Antigravity {
        account: Option<String>,
    },
}

impl LoginTarget {
    pub fn runner_name(&self) -> &'static str {
        match self {
            LoginTarget::Claude { .. } => "claude",
            LoginTarget::Autoclaw { .. } => "autoclaw",
            LoginTarget::Antigravity { .. } => "antigravity",
        }
    }
}

/// Instantané sérialisable d'une session de connexion OAuth (aucun secret exposé).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoginSnapshot {
    pub session_id: String,
    pub runner: String,
    pub status: String,
    pub login_url: Option<String>,
    pub output: String,
    pub command: String,
    pub exit_code: Option<i32>,
    pub error: Option<String>,
}

impl LoginSnapshot {
    pub fn to_json(&self) -> Value {
        json!({
            "sessionId": self.session_id,
            "runner": self.runner,
            "status": self.status,
            "loginUrl": self.login_url,
            "output": self.output,
            "command": self.command,
            "exitCode": self.exit_code,
            "error": self.error,
        })
    }
}

struct LiveLogin {
    runner: String,
    command: String,
    child: Child,
    stdin: Option<ChildStdin>,
    buffer: Arc<Mutex<String>>,
    created_at: Instant,
    status: String,
    exit_code: Option<i32>,
    error: Option<String>,
}

fn sessions() -> &'static Mutex<HashMap<String, LiveLogin>> {
    static STORE: OnceLock<Mutex<HashMap<String, LiveLogin>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn reap_expired(map: &mut HashMap<String, LiveLogin>) {
    let expired: Vec<String> = map
        .iter()
        .filter(|(_, s)| s.created_at.elapsed() >= SESSION_TTL)
        .map(|(k, _)| k.clone())
        .collect();
    for id in expired {
        if let Some(mut s) = map.remove(&id) {
            let _ = s.child.kill();
            let _ = s.child.wait();
        }
    }
}

/// Supprime les séquences ANSI CSI (couleurs / curseur) d'une sortie terminal.
pub fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            if matches!(chars.peek(), Some('[')) {
                chars.next();
                for nc in chars.by_ref() {
                    if ('@'..='~').contains(&nc) {
                        break;
                    }
                }
                continue;
            }
            if matches!(chars.peek(), Some(']')) {
                chars.next();
                while let Some(nc) = chars.next() {
                    if nc == '\x07' {
                        break;
                    }
                    if nc == '\x1b' && matches!(chars.peek(), Some('\\')) {
                        chars.next();
                        break;
                    }
                }
                continue;
            }
        }
        out.push(c);
    }
    out
}

/// Extrait la première URL OAuth (`https://...`) d'une sortie CLI.
pub fn extract_login_url(raw: &str) -> Option<String> {
    let clean = strip_ansi(raw);
    for token in clean.split_whitespace() {
        let trimmed = token
            .trim_start_matches(['(', '[', '<', '"', '\'', '`'])
            .trim_end_matches([')', ']', '>', '"', '\'', '`', '.', ',', ';', ':']);
        if (trimmed.starts_with("https://") || trimmed.starts_with("http://127.0.0.1"))
            && trimmed.len() > 12
        {
            return Some(trimmed.to_string());
        }
    }
    None
}

fn spawn_pipe_reader(pipe: Option<impl Read + Send + 'static>, buf: Arc<Mutex<String>>) {
    let Some(mut reader) = pipe else {
        return;
    };
    std::thread::spawn(move || {
        let mut chunk = [0u8; 1024];
        loop {
            match reader.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let text = String::from_utf8_lossy(&chunk[..n]);
                    if let Ok(mut guard) = buf.lock() {
                        if guard.len() < MAX_OUTPUT_BYTES {
                            guard.push_str(&text);
                        }
                    }
                }
            }
        }
    });
}

fn build_command(target: &LoginTarget) -> Result<(std::process::Command, String), String> {
    match target {
        LoginTarget::Claude { claudeai, console, sso, email } => {
            let bin = crate::binaries::claude_binary();
            let mut cmd = crate::process::command(&bin);
            let mut args = vec!["auth".to_string(), "login".to_string()];
            if *claudeai {
                args.push("--claudeai".into());
            }
            if *console {
                args.push("--console".into());
            }
            if *sso {
                args.push("--sso".into());
            }
            if let Some(em) = email.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                args.push("--email".into());
                args.push(em.into());
            }
            cmd.args(&args)
                .env("BROWSER", "echo")
                .env_remove("ANTHROPIC_API_KEY")
                .env_remove("ANTHROPIC_AUTH_TOKEN");
            let display = format!("{} {}", bin.display(), args.join(" "));
            Ok((cmd, display))
        }
        LoginTarget::Autoclaw { workspace, agent, provider } => {
            let eng = autoclaw_engine::engine();
            if let Some(missing) = eng.missing() {
                return Err(missing);
            }
            let prov = provider.trim().to_ascii_lowercase();
            let prov = if prov.is_empty() { "zai".to_string() } else { prov };
            let files = autoclaw_settings::files(workspace, agent);
            eng.prepare_storage(&files.data_dir, &files.secret)?;
            let cmd = eng.command(&["login", &prov, "--no-browser"], &files.data_dir, &files.secret);
            let display = format!(
                "{} {} login {prov} --no-browser",
                eng.binary.display(),
                eng.script.display()
            );
            Ok((cmd, display))
        }
        LoginTarget::Antigravity { account } => {
            let bin = crate::binaries::antigravity_binary();
            let mut cmd = crate::process::command(&bin);
            cmd.env("BROWSER", "echo");
            if let Some(acc) = account.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                cmd.env("AGY_ACCOUNT", acc);
            }
            let display = bin.display().to_string();
            Ok((cmd, display))
        }
    }
}

fn snapshot_of(id: &str, live: &mut LiveLogin) -> LoginSnapshot {
    if live.status == "pending" {
        if let Ok(Some(st)) = live.child.try_wait() {
            live.exit_code = st.code();
            live.status = if st.success() { "completed".into() } else { "failed".into() };
            if !st.success() && live.error.is_none() {
                live.error = Some(format!(
                    "processus terminé avec le code {}",
                    st.code().map_or("?".into(), |c| c.to_string())
                ));
            }
        }
    }
    let raw = live.buffer.lock().map(|g| g.clone()).unwrap_or_default();
    let clean = strip_ansi(&raw);
    let login_url = extract_login_url(&clean);
    LoginSnapshot {
        session_id: id.to_string(),
        runner: live.runner.clone(),
        status: live.status.clone(),
        login_url,
        output: clean,
        command: live.command.clone(),
        exit_code: live.exit_code,
        error: live.error.clone(),
    }
}

/// Démarre une session OAuth et attend jusqu'à `wait_url_ms` qu'une URL `https://` apparaisse.
pub fn start_login(target: LoginTarget, wait_url_ms: u64) -> Result<LoginSnapshot, String> {
    let (mut cmd, display) = build_command(&target)?;
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("impossible de lancer `{display}` : {e}"))?;
    let stdin = child.stdin.take();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let buffer = Arc::new(Mutex::new(String::new()));
    spawn_pipe_reader(stdout, Arc::clone(&buffer));
    spawn_pipe_reader(stderr, Arc::clone(&buffer));

    let id = format!("login-{}-{}", target.runner_name(), SESSION_SEQ.fetch_add(1, Ordering::Relaxed));
    let live = LiveLogin {
        runner: target.runner_name().to_string(),
        command: display,
        child,
        stdin,
        buffer,
        created_at: Instant::now(),
        status: "pending".into(),
        exit_code: None,
        error: None,
    };

    {
        let mut map = sessions().lock().map_err(|_| "verrou session corrompu".to_string())?;
        reap_expired(&mut map);
        map.insert(id.clone(), live);
    }

    let deadline = Instant::now() + Duration::from_millis(wait_url_ms.min(15_000));
    loop {
        let snap = poll_login(&id)?;
        if snap.login_url.is_some() || snap.status != "pending" || Instant::now() >= deadline {
            return Ok(snap);
        }
        std::thread::sleep(POLL_STEP);
    }
}

/// Lit l'état courant d'une session de connexion OAuth.
pub fn poll_login(session_id: &str) -> Result<LoginSnapshot, String> {
    let mut map = sessions().lock().map_err(|_| "verrou session corrompu".to_string())?;
    reap_expired(&mut map);
    let live = map
        .get_mut(session_id)
        .ok_or_else(|| format!("session de connexion introuvable ou expirée : {session_id}"))?;
    Ok(snapshot_of(session_id, live))
}

/// Envoie un code OAuth sur `stdin` d'une session de connexion en attente.
pub fn submit_code(session_id: &str, code: &str) -> Result<LoginSnapshot, String> {
    let clean = code.trim();
    if clean.is_empty() {
        return Err("code OAuth vide".into());
    }
    {
        let mut map = sessions().lock().map_err(|_| "verrou session corrompu".to_string())?;
        let live = map
            .get_mut(session_id)
            .ok_or_else(|| format!("session de connexion introuvable : {session_id}"))?;
        let stdin = live
            .stdin
            .as_mut()
            .ok_or_else(|| "entrée standard déjà fermée pour cette session".to_string())?;
        writeln!(stdin, "{clean}")
            .map_err(|e| format!("impossible d'envoyer le code OAuth : {e}"))?;
        let _ = stdin.flush();
    }
    std::thread::sleep(Duration::from_millis(600));
    poll_login(session_id)
}

/// Annule et termine une session de connexion OAuth.
pub fn cancel_login(session_id: &str) -> Result<LoginSnapshot, String> {
    let mut map = sessions().lock().map_err(|_| "verrou session corrompu".to_string())?;
    let mut live = map
        .remove(session_id)
        .ok_or_else(|| format!("session de connexion introuvable : {session_id}"))?;
    let _ = live.child.kill();
    let _ = live.child.wait();
    live.status = "cancelled".into();
    Ok(snapshot_of(session_id, &mut live))
}

#[cfg(test)]
mod tests {
    use super::{extract_login_url, strip_ansi};

    #[test]
    fn strip_ansi_retire_les_couleurs_et_osc() {
        let raw = "\x1b[32mOpen:\x1b[0m https://claude.ai/oauth/authorize?code=1\x1b[0m";
        assert_eq!(strip_ansi(raw), "Open: https://claude.ai/oauth/authorize?code=1");
    }

    #[test]
    fn extract_login_url_trouve_urls_claude_zai_et_google() {
        let claude = "Please visit:\n  \x1b[36mhttps://claude.ai/oauth/authorize?client_id=abc&state=123\x1b[0m\n";
        assert_eq!(
            extract_login_url(claude).as_deref(),
            Some("https://claude.ai/oauth/authorize?client_id=abc&state=123")
        );

        let zai = "Authorize in browser: (https://open.bigmodel.cn/oauth?token=xyz).";
        assert_eq!(
            extract_login_url(zai).as_deref(),
            Some("https://open.bigmodel.cn/oauth?token=xyz")
        );

        let google = "Sign in: `https://accounts.google.com/o/oauth2/v2/auth?scope=openid`";
        assert_eq!(
            extract_login_url(google).as_deref(),
            Some("https://accounts.google.com/o/oauth2/v2/auth?scope=openid")
        );

        assert_eq!(extract_login_url("pas de lien ici"), None);
    }
}
