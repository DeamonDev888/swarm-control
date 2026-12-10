//! Authentification et credentials Antigravity CLI (`agy`).
//!
//! - Sondage live via `agy usage` (détection réelle de la session OAuth Google + quotas).
//! - Détection des variables d'environnement (`GEMINI_API_KEY`, `GOOGLE_APPLICATION_CREDENTIALS`,
//!   `AGY_ACCOUNT`) et du compte actif (`~/.gemini/google_accounts.json`, métadonnée publique).
//! - Connexion interactive (`agy`), déconnexion locale des jetons fichier, et gestion des
//!   credentials dans `<workspace>/.env` sans jamais exposer aucune valeur secrète.

use crate::store::read_json;
use serde_json::{Value, json};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const USAGE_PROBE_TIMEOUT: Duration = Duration::from_secs(15);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// Origine de l'authentification Antigravity détectée sur la machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthSource {
    Adc,
    ApiKey,
    GoogleAccount,
    None,
}

impl AuthSource {
    /// Libellé stable pour la sérialisation JSON.
    pub fn as_str(self) -> &'static str {
        match self {
            AuthSource::Adc => "adc",
            AuthSource::ApiKey => "api_key",
            AuthSource::GoogleAccount => "google_account",
            AuthSource::None => "none",
        }
    }
}

/// Une ligne de quota retournée par `agy usage` (colonnes séparées par `\t`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsageEntry {
    pub group: String,
    pub metric: String,
    pub remaining: String,
    pub reset_at: Option<String>,
}

impl UsageEntry {
    pub fn to_json(&self) -> Value {
        json!({
            "group": self.group,
            "metric": self.metric,
            "remaining": self.remaining,
            "resetAt": self.reset_at,
        })
    }
}

/// État complet de l'authentification Antigravity (sans aucun secret).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountStatus {
    pub installed: bool,
    pub logged_in: bool,
    pub email: Option<String>,
    pub account: Option<String>,
    pub binary: PathBuf,
    pub has_api_key: bool,
    pub has_adc: bool,
    pub source: AuthSource,
    pub usage: Vec<UsageEntry>,
    pub probe_error: Option<String>,
}

impl AccountStatus {
    /// Indique si au moins une authentification (compte Google, clé API ou ADC) est active.
    pub fn authenticated(&self) -> bool {
        self.logged_in || self.has_api_key || self.has_adc
    }

    /// Représentation JSON sans jamais exposer de secret.
    pub fn to_json(&self) -> Value {
        json!({
            "installed": self.installed,
            "authenticated": self.authenticated(),
            "loggedIn": self.logged_in,
            "email": self.email,
            "account": self.account,
            "binary": self.binary.display().to_string(),
            "hasApiKey": self.has_api_key,
            "hasAdc": self.has_adc,
            "source": self.source.as_str(),
            "usage": self.usage.iter().map(UsageEntry::to_json).collect::<Vec<_>>(),
            "probeError": self.probe_error,
        })
    }
}

/// Dossier `~/.gemini`.
pub fn gemini_dir() -> PathBuf {
    crate::config::home_dir().join(".gemini")
}

/// Lit l'adresse e-mail du compte Google actif depuis `<gemini_dir>/google_accounts.json`
/// (métadonnée publique uniquement, jamais de jeton).
pub fn read_active_email_from(dir: &Path) -> Option<String> {
    let doc = read_json(&dir.join("google_accounts.json"))?;
    doc.get("active")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
}

/// Parse la sortie tabulée de `agy usage` :
/// `<groupe>\t<métrique>\t<restant>[\t<reset_iso>]`.
pub fn parse_usage_output(raw: &str) -> Vec<UsageEntry> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || !trimmed.contains('\t') {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').map(str::trim).collect();
        if cols.len() < 3 || cols[0].is_empty() || cols[1].is_empty() || cols[2].is_empty() {
            continue;
        }
        let reset_at = cols.get(3).copied().filter(|s| !s.is_empty()).map(String::from);
        out.push(UsageEntry {
            group: cols[0].to_string(),
            metric: cols[1].to_string(),
            remaining: cols[2].to_string(),
            reset_at,
        });
    }
    out
}

/// Interroge `agy usage` avec un délai borné.
/// `Ok(entries)` si connecté, `Err(msg)` sinon ou en cas de timeout.
pub fn probe_usage(binary: &Path) -> Result<Vec<UsageEntry>, String> {
    let mut cmd = crate::process::command(binary);
    cmd.arg("usage").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());

    let mut child =
        cmd.spawn().map_err(|e| format!("impossible de lancer `agy usage` ({e})"))?;
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let out_handle = std::thread::spawn(move || read_pipe(stdout_pipe));
    let err_handle = std::thread::spawn(move || read_pipe(stderr_pipe));

    let deadline = Instant::now() + USAGE_PROBE_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Some(st),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                std::thread::sleep(POLL_INTERVAL);
            }
            Err(_) => break None,
        }
    };

    let stdout = out_handle.join().unwrap_or_default();
    let stderr = err_handle.join().unwrap_or_default();

    let Some(st) = status else {
        return Err("timeout de la sonde `agy usage`".into());
    };
    if st.success() {
        Ok(parse_usage_output(&stdout))
    } else {
        let detail = [stderr.trim(), stdout.trim()]
            .into_iter()
            .find(|s| !s.is_empty())
            .unwrap_or("non connecté");
        Err(detail.lines().next().unwrap_or("non connecté").to_string())
    }
}

fn read_pipe(pipe: Option<impl Read>) -> String {
    let Some(mut reader) = pipe else {
        return String::new();
    };
    let mut buf = String::new();
    let _ = reader.read_to_string(&mut buf);
    buf
}

fn non_empty_env(name: &str) -> Option<String> {
    std::env::var(name).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

/// Retourne l'état complet d'authentification Antigravity (sonde `agy usage` + env).
pub fn account_status() -> AccountStatus {
    let binary = crate::binaries::antigravity_binary();
    let installed = binary.is_file() || binary == Path::new("agy");
    let has_adc = non_empty_env("GOOGLE_APPLICATION_CREDENTIALS").is_some();
    let has_api_key = non_empty_env("GEMINI_API_KEY").is_some();
    let account = non_empty_env("AGY_ACCOUNT");
    let email = read_active_email_from(&gemini_dir());

    let (logged_in, usage, probe_error) = match probe_usage(&binary) {
        Ok(entries) => (true, entries, None),
        Err(err) => (false, Vec::new(), Some(err)),
    };

    let source = pick_source(has_adc, has_api_key, logged_in);

    AccountStatus {
        installed: installed && (binary.is_file() || logged_in),
        logged_in,
        email: if logged_in { email } else { None },
        account,
        binary,
        has_api_key,
        has_adc,
        source,
        usage,
        probe_error,
    }
}

/// Détermine la source d'authentification prioritaire (`adc` > `api_key` > `google_account` > `none`).
pub fn pick_source(has_adc: bool, has_api_key: bool, logged_in: bool) -> AuthSource {
    if has_adc {
        AuthSource::Adc
    } else if has_api_key {
        AuthSource::ApiKey
    } else if logged_in {
        AuthSource::GoogleAccount
    } else {
        AuthSource::None
    }
}

/// Lance la connexion interactive `agy` (stdio héritée pour le flux OAuth navigateur / SSH).
pub fn login(account: Option<&str>) -> Result<(), String> {
    let binary = crate::binaries::antigravity_binary();
    let mut cmd = Command::new(&binary);
    if let Some(acc) = account.map(str::trim).filter(|s| !s.is_empty()) {
        cmd.env("AGY_ACCOUNT", acc);
    }
    cmd.stdin(Stdio::inherit()).stdout(Stdio::inherit()).stderr(Stdio::inherit());

    let status = cmd.status().map_err(|e| {
        format!(
            "impossible de lancer `agy` ({} : {e}). Définis AGY_BIN si Antigravity CLI est ailleurs.",
            binary.display()
        )
    })?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "`agy` s'est terminé avec le code {}.",
            status.code().map_or("?".into(), |c| c.to_string())
        ))
    }
}

/// Supprime les fichiers locaux de jeton OAuth Antigravity (utilisés notamment en session SSH).
/// Retourne la liste des chemins supprimés.
pub fn logout() -> Result<Vec<PathBuf>, String> {
    let home = crate::config::home_dir();
    let candidates = [
        home.join(".gemini").join("oauth_creds.json"),
        home.join(".config").join("antigravity").join("plugin-secrets.json"),
    ];
    let mut removed = Vec::new();
    for path in candidates {
        if path.is_file() {
            std::fs::remove_file(&path)
                .map_err(|e| format!("impossible de supprimer {} : {e}", path.display()))?;
            removed.push(path);
        }
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::{
        AccountStatus, AuthSource, UsageEntry, parse_usage_output, pick_source,
        read_active_email_from,
    };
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
                .join(format!("swarm-agy-auth-{tag}-{}-{n}", std::process::id()));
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
    fn parse_usage_output_lit_les_lignes_tabulees_et_ignore_le_bruit() {
        let raw = "Gemini Models\tWeekly Limit Remaining\t30%\t2026-12-12T21:52:58Z\n\
                   Gemini Models\tFive Hour Limit Remaining\t45%\t2026-12-09T04:17:28Z\n\
                   Claude and GPT models\tFive Hour Limit Remaining\tdisabled\t\n\
                   ligne sans tabulation ignoree\n";
        let entries = parse_usage_output(raw);
        assert_eq!(entries.len(), 3);
        assert_eq!(
            entries[0],
            UsageEntry {
                group: "Gemini Models".into(),
                metric: "Weekly Limit Remaining".into(),
                remaining: "30%".into(),
                reset_at: Some("2026-12-12T21:52:58Z".into()),
            }
        );
        assert_eq!(entries[2].remaining, "disabled");
        assert_eq!(entries[2].reset_at, None);
    }

    #[test]
    fn read_active_email_lit_google_accounts_sans_planter() {
        let dir = TempDir::new("accounts");
        assert_eq!(read_active_email_from(&dir.0), None);
        write_json_atomic(&dir.0.join("google_accounts.json"), &json!({"active": "u@example.com"}))
            .unwrap();
        assert_eq!(read_active_email_from(&dir.0).as_deref(), Some("u@example.com"));
        write_json_atomic(&dir.0.join("google_accounts.json"), &json!({"active": "  "})).unwrap();
        assert_eq!(read_active_email_from(&dir.0), None);
    }

    #[test]
    fn pick_source_respecte_la_priorite_adc_apikey_account() {
        assert_eq!(pick_source(true, true, true), AuthSource::Adc);
        assert_eq!(pick_source(false, true, true), AuthSource::ApiKey);
        assert_eq!(pick_source(false, false, true), AuthSource::GoogleAccount);
        assert_eq!(pick_source(false, false, false), AuthSource::None);
    }

    #[test]
    fn account_status_to_json_n_expose_aucun_secret() {
        let st = AccountStatus {
            installed: true,
            logged_in: true,
            email: Some("dev@example.test".into()),
            account: Some("work".into()),
            binary: PathBuf::from("/usr/local/bin/agy"),
            has_api_key: true,
            has_adc: false,
            source: AuthSource::ApiKey,
            usage: vec![UsageEntry {
                group: "Gemini Models".into(),
                metric: "Five Hour Limit Remaining".into(),
                remaining: "45%".into(),
                reset_at: None,
            }],
            probe_error: None,
        };
        assert!(st.authenticated());
        let doc = st.to_json();
        assert_eq!(doc["authenticated"], true);
        assert_eq!(doc["loggedIn"], true);
        assert_eq!(doc["source"], "api_key");
        assert_eq!(doc["usage"].as_array().unwrap().len(), 1);
    }
}
