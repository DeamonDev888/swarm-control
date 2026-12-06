//! Authentification compte Claude Code (`claude auth login | status | logout`).

use crate::store::read_json;
use serde_json::{Value, json};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const STATUS_PROBE_TIMEOUT: Duration = Duration::from_secs(5);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// Origine de l'authentification Claude détectée sur la machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthSource {
    Account,
    EnvToken,
    None,
}

impl AuthSource {
    /// Libellé stable pour la sérialisation JSON.
    pub fn as_str(self) -> &'static str {
        match self {
            AuthSource::Account => "account",
            AuthSource::EnvToken => "env_token",
            AuthSource::None => "none",
        }
    }
}

/// Résultat parsé de `claude auth status --json`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CliAuthStatus {
    pub logged_in: bool,
    pub auth_method: Option<String>,
    pub subscription_type: Option<String>,
    pub email: Option<String>,
    pub api_provider: Option<String>,
    pub login_expires_at: Option<String>,
}

/// État complet de l'authentification Claude (compte connecté ou jeton d'env).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountStatus {
    pub logged_in: bool,
    pub auth_method: Option<String>,
    pub subscription_type: Option<String>,
    pub email: Option<String>,
    pub api_provider: Option<String>,
    pub login_expires_at: Option<String>,
    pub binary: PathBuf,
    pub env_token_var: Option<String>,
    pub source: AuthSource,
}

impl AccountStatus {
    /// Indique si au moins une authentification (compte ou jeton) est utilisable.
    pub fn authenticated(&self) -> bool {
        self.logged_in || self.env_token_var.is_some()
    }

    /// Représentation JSON sans jamais exposer de secret.
    pub fn to_json(&self) -> Value {
        json!({
            "authenticated": self.authenticated(),
            "loggedIn": self.logged_in,
            "authMethod": self.auth_method,
            "subscriptionType": self.subscription_type,
            "email": self.email,
            "apiProvider": self.api_provider,
            "loginExpiresAt": self.login_expires_at,
            "binary": self.binary.display().to_string(),
            "envTokenVar": self.env_token_var,
            "source": self.source.as_str(),
        })
    }
}

/// Options passées à `claude auth login`.
#[derive(Default)]
pub struct LoginOptions<'a> {
    pub claudeai: bool,
    pub console: bool,
    pub sso: bool,
    pub email: Option<&'a str>,
}

/// Extrait l'état d'authentification depuis la sortie JSON de `claude auth status --json`.
pub fn parse_status_json(raw: &str) -> Option<CliAuthStatus> {
    let v = extract_json_object(raw)?;
    let str_field = |key: &str| {
        v.get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
    };
    let logged_in = v.get("loggedIn").and_then(Value::as_bool)?;
    Some(CliAuthStatus {
        logged_in,
        auth_method: str_field("authMethod"),
        subscription_type: str_field("subscriptionType"),
        email: str_field("email"),
        api_provider: str_field("apiProvider"),
        login_expires_at: str_field("loginExpiresAt"),
    })
}

fn extract_json_object(raw: &str) -> Option<Value> {
    let t = raw.trim();
    if let Ok(v) = serde_json::from_str::<Value>(t) {
        if v.is_object() {
            return Some(v);
        }
    }
    for (end, _) in t.rmatch_indices('}') {
        let mut cursor = end;
        while let Some(start) = t[..cursor].rfind('{') {
            if let Ok(v) = serde_json::from_str::<Value>(&t[start..=end]) {
                if v.is_object() {
                    return Some(v);
                }
            }
            cursor = start;
        }
    }
    None
}

/// Dossier de configuration Claude Code (`CLAUDE_CONFIG_DIR` ou `~/.claude`).
pub fn claude_config_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("CLAUDE_CONFIG_DIR").filter(|s| !s.is_empty()) {
        return PathBuf::from(dir);
    }
    crate::config::home_dir().join(".claude")
}

/// Vérifie la présence d'un jeton OAuth Claude dans `<config_dir>/.credentials.json`.
pub fn has_credentials_file_in(config_dir: &Path) -> bool {
    let Some(doc) = read_json(&config_dir.join(".credentials.json")) else {
        return false;
    };
    ["/claudeAiOauth/accessToken", "/claudeAiOauth/refreshToken"]
        .iter()
        .any(|ptr| doc.pointer(ptr).and_then(Value::as_str).is_some_and(|s| !s.trim().is_empty()))
}

/// Interroge `claude auth status --json` avec un délai court et sans clé API masquante.
pub fn probe_cli_status(binary: &Path) -> Option<CliAuthStatus> {
    let mut cmd = crate::process::command(binary);
    cmd.args(["auth", "status", "--json"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env_remove("ANTHROPIC_API_KEY")
        .env_remove("ANTHROPIC_AUTH_TOKEN");

    let mut child = cmd.spawn().ok()?;
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let out_handle = std::thread::spawn(move || read_pipe(stdout_pipe));
    let err_handle = std::thread::spawn(move || read_pipe(stderr_pipe));

    let deadline = Instant::now() + STATUS_PROBE_TIMEOUT;
    let exited = loop {
        match child.try_wait() {
            Ok(Some(_)) => break true,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break false;
                }
                std::thread::sleep(POLL_INTERVAL);
            }
            Err(_) => break false,
        }
    };

    let stdout = out_handle.join().unwrap_or_default();
    let _ = err_handle.join();
    if !exited {
        return None;
    }
    parse_status_json(&stdout)
}

fn read_pipe(pipe: Option<impl Read>) -> String {
    let Some(mut reader) = pipe else {
        return String::new();
    };
    let mut buf = String::new();
    let _ = reader.read_to_string(&mut buf);
    buf
}

/// Retourne l'état d'authentification Claude (CLI + repli `.credentials.json` + env).
pub fn account_status() -> AccountStatus {
    let binary = crate::binaries::claude_binary();
    let cli_status = probe_cli_status(&binary).or_else(|| {
        if has_credentials_file_in(&claude_config_dir()) {
            Some(CliAuthStatus {
                logged_in: true,
                auth_method: Some("claude.ai".into()),
                ..Default::default()
            })
        } else {
            None
        }
    });

    let cli = cli_status.unwrap_or_default();
    let env_token_var = super::token::detected_token_var();
    let source = if cli.logged_in {
        AuthSource::Account
    } else if env_token_var.is_some() {
        AuthSource::EnvToken
    } else {
        AuthSource::None
    };

    AccountStatus {
        logged_in: cli.logged_in,
        auth_method: cli.auth_method,
        subscription_type: cli.subscription_type,
        email: cli.email,
        api_provider: cli.api_provider,
        login_expires_at: cli.login_expires_at,
        binary,
        env_token_var,
        source,
    }
}

/// Indique si un compte Claude est actuellement connecté.
pub fn is_account_logged_in() -> bool {
    account_status().logged_in
}

/// Lance la connexion interactive `claude auth login` (stdio héritée pour navigateur / code).
pub fn login(opts: &LoginOptions<'_>) -> Result<(), String> {
    let binary = crate::binaries::claude_binary();
    let mut cmd = Command::new(&binary);
    cmd.args(["auth", "login"]);
    if opts.claudeai {
        cmd.arg("--claudeai");
    }
    if opts.console {
        cmd.arg("--console");
    }
    if opts.sso {
        cmd.arg("--sso");
    }
    if let Some(email) = opts.email {
        cmd.args(["--email", email]);
    }
    cmd.stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .env_remove("ANTHROPIC_API_KEY")
        .env_remove("ANTHROPIC_AUTH_TOKEN");

    let status = cmd.status().map_err(|e| {
        format!(
            "impossible de lancer `claude auth login` ({} : {e}). Définis CLAUDE_BIN si Claude Code est ailleurs.",
            binary.display()
        )
    })?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "`claude auth login` a échoué (code {}).",
            status.code().map_or("?".into(), |c| c.to_string())
        ))
    }
}

/// Déconnecte le compte Claude (`claude auth logout`).
pub fn logout() -> Result<(), String> {
    let binary = crate::binaries::claude_binary();
    let mut cmd = Command::new(&binary);
    cmd.args(["auth", "logout"])
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());

    let status = cmd.status().map_err(|e| {
        format!(
            "impossible de lancer `claude auth logout` ({} : {e}). Définis CLAUDE_BIN si Claude Code est ailleurs.",
            binary.display()
        )
    })?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "`claude auth logout` a échoué (code {}).",
            status.code().map_or("?".into(), |c| c.to_string())
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::{AccountStatus, AuthSource, has_credentials_file_in, parse_status_json};
    use crate::store::write_json_atomic;
    use serde_json::json;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    static SEQ: AtomicU32 = AtomicU32::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir()
                .join(format!("swarm-claude-auth-{tag}-{}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn parse_status_json_lit_connecte_deconnecte_et_tolere_bruit() {
        let connected = parse_status_json(
            r#"warning noise
{"loggedIn":true,"authMethod":"claude.ai","subscriptionType":"max","email":"dev@example.test","apiProvider":"firstParty","loginExpiresAt":"2027-01-01T00:00:00.000Z"}
trailer"#,
        )
        .expect("connecté");
        assert!(connected.logged_in);
        assert_eq!(connected.auth_method.as_deref(), Some("claude.ai"));
        assert_eq!(connected.subscription_type.as_deref(), Some("max"));
        assert_eq!(connected.email.as_deref(), Some("dev@example.test"));
        assert_eq!(connected.api_provider.as_deref(), Some("firstParty"));
        assert_eq!(connected.login_expires_at.as_deref(), Some("2027-01-01T00:00:00.000Z"));

        let disconnected =
            parse_status_json(r#"{"loggedIn":false,"authMethod":"none","subscriptionType":""}"#)
                .expect("déconnecté");
        assert!(!disconnected.logged_in);
        assert_eq!(disconnected.auth_method.as_deref(), Some("none"));
        assert_eq!(disconnected.subscription_type, None);

        assert!(parse_status_json("pas du json").is_none());
        assert!(parse_status_json(r#"{"authMethod":"none"}"#).is_none());
    }

    #[test]
    fn credentials_file_detecte_oauth_valide_et_ignore_vide_ou_casse() {
        let dir = TempDir::new("creds");
        assert!(!has_credentials_file_in(&dir.0));

        let path = dir.0.join(".credentials.json");
        std::fs::write(&path, "{invalide").unwrap();
        assert!(!has_credentials_file_in(&dir.0));

        write_json_atomic(&path, &json!({"claudeAiOauth": {"accessToken": ""}})).unwrap();
        assert!(!has_credentials_file_in(&dir.0));

        write_json_atomic(&path, &json!({"claudeAiOauth": {"accessToken": "tok-123"}})).unwrap();
        assert!(has_credentials_file_in(&dir.0));

        write_json_atomic(&path, &json!({"claudeAiOauth": {"refreshToken": "ref-456"}})).unwrap();
        assert!(has_credentials_file_in(&dir.0));
    }

    #[test]
    fn account_status_to_json_n_expose_aucun_secret() {
        let status = AccountStatus {
            logged_in: false,
            auth_method: None,
            subscription_type: None,
            email: None,
            api_provider: None,
            login_expires_at: None,
            binary: PathBuf::from("claude"),
            env_token_var: Some("ANTHROPIC_AUTH_TOKEN".into()),
            source: AuthSource::EnvToken,
        };
        assert!(status.authenticated());
        let doc = status.to_json();
        assert_eq!(doc["authenticated"], true);
        assert_eq!(doc["loggedIn"], false);
        assert_eq!(doc["envTokenVar"], "ANTHROPIC_AUTH_TOKEN");
        assert_eq!(doc["source"], "env_token");
        assert_eq!(doc["binary"], "claude");
    }
}
