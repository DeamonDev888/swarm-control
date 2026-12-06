//! Gestion complète et authentification Hermes Agent (`hermes auth | model | portal | …`).

use super::credentials::{env_provider_keys, has_credentials_with_shared};
use super::yaml::{yaml_mcp_servers, yaml_model, yaml_provider};
use crate::agents::name::validate_hermes_name;
use crate::store::read_json;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const VERSION_PROBE_TIMEOUT: Duration = Duration::from_secs(15);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// Commandes globales de `hermes` qui n'acceptent pas `-p <profil>` devant elles.
const GLOBAL_COMMANDS: &[&str] =
    &["profile", "update", "uninstall", "version", "--version", "-V", "--help", "-h"];

/// Résumé d'un provider configuré dans `auth.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderSummary {
    pub name: String,
    pub source: String,
    pub auth_types: Vec<String>,
    pub labels: Vec<String>,
    pub pool_count: usize,
    pub active_count: usize,
}

impl ProviderSummary {
    pub fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "source": self.source,
            "authTypes": self.auth_types,
            "labels": self.labels,
            "poolCount": self.pool_count,
            "activeCount": self.active_count,
        })
    }
}

/// Résumé d'un profil Hermes présent sous `<HERMES_HOME>/profiles/`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileSummary {
    pub name: String,
    pub model: Option<String>,
    pub provider: Option<String>,
    pub mcp_count: usize,
    pub skills_count: usize,
    pub has_credentials: bool,
}

impl ProfileSummary {
    pub fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "model": self.model,
            "provider": self.provider,
            "mcpCount": self.mcp_count,
            "skillsCount": self.skills_count,
            "hasCredentials": self.has_credentials,
        })
    }
}

/// État complet de l'installation et de l'authentification Hermes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HermesAuthStatus {
    pub authenticated: bool,
    pub binary: PathBuf,
    pub binary_found: bool,
    pub version: Option<String>,
    pub hermes_home: PathBuf,
    pub profile: Option<String>,
    pub active_provider: Option<String>,
    pub providers: Vec<ProviderSummary>,
    pub env_vars: Vec<String>,
    pub profiles: Vec<ProfileSummary>,
}

impl HermesAuthStatus {
    /// Sérialisation JSON sans jamais exposer de secret.
    pub fn to_json(&self) -> Value {
        json!({
            "authenticated": self.authenticated,
            "binary": self.binary.display().to_string(),
            "binaryFound": self.binary_found,
            "version": self.version,
            "hermesHome": self.hermes_home.display().to_string(),
            "profile": self.profile,
            "activeProvider": self.active_provider,
            "providers": self.providers.iter().map(ProviderSummary::to_json).collect::<Vec<_>>(),
            "envVars": self.env_vars,
            "profiles": self.profiles.iter().map(ProfileSummary::to_json).collect::<Vec<_>>(),
        })
    }
}

/// Inspecte l'installation et l'authentification Hermes sur la machine courante.
pub fn inspect(profile: Option<&str>) -> HermesAuthStatus {
    inspect_in(&crate::config::native_hermes_home(), &crate::binaries::hermes_binary(), profile)
}

/// Variante injectable pour les tests sans toucher au vrai `HERMES_HOME`.
pub fn inspect_in(home: &Path, binary: &Path, profile: Option<&str>) -> HermesAuthStatus {
    let binary_found = binary.is_file();
    let version = if binary_found { probe_version_in(home, binary) } else { None };

    let mut active_provider: Option<String> = None;
    let mut by_provider: BTreeMap<String, ProviderSummary> = BTreeMap::new();
    read_auth_into(home, "default", &mut active_provider, &mut by_provider);

    let mut env_vars = env_provider_keys(home);
    if let Some(prof) = profile {
        if crate::agents::validate_hermes_name(prof).is_ok() {
            let pdir = home.join("profiles").join(prof);
            read_auth_into(&pdir, "profile", &mut active_provider, &mut by_provider);
            for key in env_provider_keys(&pdir) {
                if !env_vars.iter().any(|existing| existing == &key) {
                    env_vars.push(key);
                }
            }
            env_vars.sort();
        }
    }

    let providers: Vec<ProviderSummary> = by_provider.into_values().collect();
    let profiles = scan_profiles(home);
    let authenticated = !providers.is_empty() || !env_vars.is_empty();

    HermesAuthStatus {
        authenticated,
        binary: binary.to_path_buf(),
        binary_found,
        version,
        hermes_home: home.to_path_buf(),
        profile: profile.map(String::from),
        active_provider,
        providers,
        env_vars,
        profiles,
    }
}

fn read_auth_into(
    dir: &Path,
    source: &str,
    active_provider: &mut Option<String>,
    by_provider: &mut BTreeMap<String, ProviderSummary>,
) {
    let Some(doc) = read_json(&dir.join("auth.json")) else {
        return;
    };
    if let Some(ap) = doc.get("active_provider").and_then(Value::as_str) {
        let trimmed = ap.trim();
        if !trimmed.is_empty() {
            *active_provider = Some(trimmed.to_string());
        }
    }
    if let Some(provs) = doc.get("providers").and_then(Value::as_object) {
        for (name, val) in provs {
            let entry = by_provider.entry(name.clone()).or_insert_with(|| ProviderSummary {
                name: name.clone(),
                source: source.to_string(),
                auth_types: Vec::new(),
                labels: Vec::new(),
                pool_count: 0,
                active_count: 0,
            });
            entry.source = source.to_string();
            if let Some(atype) =
                val.get("auth_type").or_else(|| val.get("mode")).and_then(Value::as_str)
            {
                push_unique(&mut entry.auth_types, atype);
            }
        }
    }
    if let Some(pools) = doc.get("credential_pool").and_then(Value::as_object) {
        for (name, arr) in pools {
            let Some(items) = arr.as_array() else {
                continue;
            };
            if items.is_empty() {
                continue;
            }
            let entry = by_provider.entry(name.clone()).or_insert_with(|| ProviderSummary {
                name: name.clone(),
                source: source.to_string(),
                auth_types: Vec::new(),
                labels: Vec::new(),
                pool_count: 0,
                active_count: 0,
            });
            entry.source = source.to_string();
            entry.pool_count = items.len();
            entry.active_count = items
                .iter()
                .filter(|item| {
                    item.get("status")
                        .and_then(Value::as_str)
                        .is_none_or(|s| s.eq_ignore_ascii_case("active"))
                })
                .count();
            for item in items {
                if let Some(atype) = item.get("auth_type").and_then(Value::as_str) {
                    push_unique(&mut entry.auth_types, atype);
                }
                if let Some(label) = item.get("label").and_then(Value::as_str) {
                    push_unique(&mut entry.labels, label);
                }
            }
        }
    }
}

fn push_unique(list: &mut Vec<String>, val: &str) {
    let trimmed = val.trim();
    if !trimmed.is_empty() && !list.iter().any(|s| s == trimmed) {
        list.push(trimmed.to_string());
    }
}

fn scan_profiles(home: &Path) -> Vec<ProfileSummary> {
    let Ok(entries) = std::fs::read_dir(home.join("profiles")) else {
        return Vec::new();
    };
    let mut dirs: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            if !e.file_type().ok().is_some_and(|ft| ft.is_dir()) {
                return None;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            let path = e.path();
            if validate_hermes_name(&name).is_err() || !path.join("config.yaml").is_file() {
                return None;
            }
            Some((name, path))
        })
        .collect();
    dirs.sort_by(|a, b| a.0.cmp(&b.0));

    dirs.into_iter()
        .map(|(name, dir)| {
            let yaml = std::fs::read_to_string(dir.join("config.yaml")).unwrap_or_default();
            let model = yaml_model(&yaml);
            let provider = yaml_provider(&yaml);
            let mcp_count = yaml_mcp_servers(&yaml).len();
            let skills_count = count_skills(&dir.join("skills"));
            let has_credentials = match provider.as_deref() {
                Some(p) => has_credentials_with_shared(&dir, home, p),
                None => has_any_credentials(&dir, home),
            };
            ProfileSummary { name, model, provider, mcp_count, skills_count, has_credentials }
        })
        .collect()
}

fn count_skills(skills_dir: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(skills_dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|e| {
            let ft = e.file_type().ok();
            ft.is_some_and(|t| t.is_dir() || t.is_file())
        })
        .count()
}

fn has_any_credentials(dir: &Path, home: &Path) -> bool {
    if !env_provider_keys(dir).is_empty() || !env_provider_keys(home).is_empty() {
        return true;
    }
    has_any_in_auth_file(dir) || (dir != home && has_any_in_auth_file(home))
}

fn has_any_in_auth_file(dir: &Path) -> bool {
    let Some(doc) = read_json(&dir.join("auth.json")) else {
        return false;
    };
    let has_prov = doc.get("providers").and_then(Value::as_object).is_some_and(|m| !m.is_empty());
    let has_pool = doc
        .get("credential_pool")
        .and_then(Value::as_object)
        .is_some_and(|m| m.values().any(|v| v.as_array().is_some_and(|a| !a.is_empty())));
    has_prov || has_pool
}

/// Masque récursivement tout jeton / clé secrète dans `auth.json` tout en conservant les
/// métadonnées utiles (`active_provider`, `providers`, `auth_type`, `label`, `status`).
pub fn mask_auth_json(raw: &str) -> String {
    let Ok(mut doc) = serde_json::from_str::<Value>(raw) else {
        return "<auth.json illisible — contenu masqué>".into();
    };
    mask_value(&mut doc);
    serde_json::to_string_pretty(&doc).unwrap_or_else(|_| "<auth.json masqué>".into())
}

fn mask_value(val: &mut Value) {
    match val {
        Value::Object(map) => {
            for (k, v) in map.iter_mut() {
                if is_secret_key(k) {
                    if let Value::String(s) = v {
                        if !s.is_empty() {
                            *s = "***".to_string();
                        }
                        continue;
                    }
                }
                mask_value(v);
            }
        }
        Value::Array(items) => {
            for item in items {
                mask_value(item);
            }
        }
        _ => {}
    }
}

fn is_secret_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "auth_type" | "token_type" | "token_url" | "key_id" | "token_endpoint" | "grant_type"
    ) {
        return false;
    }
    lower.contains("token")
        || lower.contains("secret")
        || lower.contains("password")
        || lower.contains("bearer")
        || lower.contains("api_key")
        || lower.contains("apikey")
        || lower.ends_with("_key")
}

fn probe_version_in(home: &Path, binary: &Path) -> Option<String> {
    if !binary.is_file() {
        return None;
    }
    let mut cmd = crate::process::command(binary);
    cmd.arg("--version")
        .env("HERMES_HOME", home)
        .env("SWARM_RUNNER", "hermes")
        .env("PYTHONIOENCODING", "utf-8")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd.spawn().ok()?;
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let out_handle = std::thread::spawn(move || read_pipe(stdout_pipe));
    let err_handle = std::thread::spawn(move || read_pipe(stderr_pipe));

    let deadline = Instant::now() + VERSION_PROBE_TIMEOUT;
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
    let stderr = err_handle.join().unwrap_or_default();
    if exited {
        if let Some(line) = first_non_empty_line(&stdout).or_else(|| first_non_empty_line(&stderr))
        {
            return Some(line);
        }
    }
    fallback_version_from_disk(home)
}

/// Repli rapide si `hermes --version` expire ou ne répond pas : `install-stamp.json`
/// puis tag git du dépôt `hermes-agent` (même ordre que `hermes_cli/version_info.py`).
fn fallback_version_from_disk(home: &Path) -> Option<String> {
    let repo = home.join("hermes-agent");
    if let Some(doc) = read_json(&repo.join("install-stamp.json")) {
        if let Some(v) = doc
            .get("base_version")
            .or_else(|| doc.get("version"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return Some(format!("Hermes Agent v{}", v.trim_start_matches('v')));
        }
    }
    if repo.join(".git").exists() {
        let out = crate::process::command(Path::new("git"))
            .args(["-C", &repo.to_string_lossy(), "describe", "--tags", "--abbrev=0"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        if out.status.success() {
            let tag = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !tag.is_empty() {
                return Some(format!("Hermes Agent v{}", tag.trim_start_matches('v')));
            }
        }
    }
    None
}

fn first_non_empty_line(text: &str) -> Option<String> {
    text.lines().map(str::trim).find(|l| !l.is_empty()).map(String::from)
}

fn read_pipe(pipe: Option<impl Read>) -> String {
    let Some(mut reader) = pipe else {
        return String::new();
    };
    let mut buf = String::new();
    let _ = reader.read_to_string(&mut buf);
    buf
}

/// Exécute n'importe quelle commande `hermes` en mode interactif (stdio héritée).
pub fn run_interactive(profile: Option<&str>, args: &[String]) -> Result<(), String> {
    if args.is_empty() {
        return Err("hermes: aucune sous-commande fournie.".into());
    }
    let binary = crate::binaries::hermes_binary();
    let mut cmd = Command::new(&binary);
    if let Some(p) = profile {
        validate_hermes_name(p)?;
        let already_scoped = matches!(args.first().map(String::as_str), Some("-p" | "--profile"))
            || args.first().is_some_and(|first| GLOBAL_COMMANDS.contains(&first.as_str()));
        if !already_scoped {
            cmd.args(["-p", p]);
        }
    }
    cmd.args(args)
        .env("HERMES_HOME", crate::config::native_hermes_home())
        .env("SWARM_RUNNER", "hermes")
        .env("PYTHONIOENCODING", "utf-8")
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());

    let status = cmd.status().map_err(|e| {
        format!(
            "hermes ({}) introuvable ou non exécutable : {e} — définis HERMES_BIN si Hermes est installé ailleurs.",
            binary.display()
        )
    })?;
    if status.success() {
        Ok(())
    } else {
        let sub = args.first().map(String::as_str).unwrap_or("");
        Err(format!(
            "hermes {sub} a échoué (code {}).",
            status.code().map_or("?".into(), |c| c.to_string())
        ))
    }
}

/// Connexion interactive à un provider Hermes (`auth add <P>`, `portal`, ou assistant `model`).
pub fn login(
    profile: Option<&str>,
    provider: Option<&str>,
    extra_args: &[String],
) -> Result<(), String> {
    let mut cmd_args: Vec<String> = match provider {
        Some("nous" | "portal") => vec!["portal".into()],
        Some(p) => vec!["auth".into(), "add".into(), p.into()],
        None => vec!["model".into()],
    };
    cmd_args.extend(extra_args.iter().cloned());
    run_interactive(profile, &cmd_args)
}

/// Déconnexion Hermes (`auth logout <P>` ou `logout`).
pub fn logout(profile: Option<&str>, provider: Option<&str>) -> Result<(), String> {
    let cmd_args: Vec<String> = match provider {
        Some(p) => vec!["auth".into(), "logout".into(), p.into()],
        None => vec!["logout".into()],
    };
    run_interactive(profile, &cmd_args)
}

#[cfg(test)]
mod tests {
    use super::{inspect_in, mask_auth_json};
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
                .join(format!("swarm-hermes-auth-{tag}-{}-{n}", std::process::id()));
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
    fn mask_auth_json_masque_secrets_et_garde_metadonnees() {
        let raw = serde_json::to_string(&json!({
            "version": 1,
            "active_provider": "openai-codex",
            "providers": {
                "openai-codex": { "enabled": true, "auth_type": "oauth" }
            },
            "credential_pool": {
                "openrouter": [{
                    "id": "cred-0",
                    "label": "primary-key",
                    "auth_type": "api_key",
                    "access_token": "sk-or-v1-secret-value",
                    "refresh_token": "ref-secret",
                    "api_key": "raw-api-key",
                    "status": "active",
                    "request_count": 42
                }]
            }
        }))
        .unwrap();

        let masked = mask_auth_json(&raw);
        assert!(!masked.contains("sk-or-v1-secret-value"), "{masked}");
        assert!(!masked.contains("ref-secret"), "{masked}");
        assert!(!masked.contains("raw-api-key"), "{masked}");
        assert!(masked.contains("openai-codex"), "{masked}");
        assert!(masked.contains("primary-key"), "{masked}");
        assert!(masked.contains("\"auth_type\": \"api_key\""), "{masked}");
        assert!(masked.contains("\"status\": \"active\""), "{masked}");
        assert!(masked.contains("***"), "{masked}");

        let broken = mask_auth_json("{pas du json");
        assert!(broken.contains("illisible"), "{broken}");
    }

    #[test]
    fn inspect_in_lit_auth_partage_profils_et_cles_env_sans_fuite() {
        let home = TempDir::new("inspect");
        let absent_bin = home.0.join("missing-hermes");

        // Vide au départ.
        let empty = inspect_in(&home.0, &absent_bin, None);
        assert!(!empty.authenticated);
        assert!(!empty.binary_found);
        assert!(empty.providers.is_empty());
        assert!(empty.env_vars.is_empty());
        assert!(empty.profiles.is_empty());

        // Connexion sur le home par défaut + .env avec secret + un profil nommé sans auth.json propre.
        write_json_atomic(
            &home.0.join("auth.json"),
            &json!({
                "version": 1,
                "active_provider": "anthropic",
                "providers": { "anthropic": { "auth_type": "oauth" } },
                "credential_pool": {
                    "anthropic": [{
                        "label": "perso",
                        "auth_type": "oauth",
                        "access_token": "secret-tok-123",
                        "status": "active"
                    }]
                }
            }),
        )
        .unwrap();
        std::fs::write(
            home.0.join(".env"),
            "# note\nOPENROUTER_API_KEY=sk-secret-value-never-exposed\nEMPTY_KEY=\n",
        )
        .unwrap();

        let pdir = home.0.join("profiles").join("coder");
        std::fs::create_dir_all(pdir.join("skills").join("audit")).unwrap();
        std::fs::write(
            pdir.join("config.yaml"),
            "model:\n  default: claude-opus-4-7\n  provider: anthropic\nmcp_servers:\n  memory:\n    url: http://127.0.0.1:3099/mcp\n",
        )
        .unwrap();

        let status = inspect_in(&home.0, &absent_bin, Some("coder"));
        assert!(status.authenticated);
        assert_eq!(status.active_provider.as_deref(), Some("anthropic"));
        assert_eq!(status.providers.len(), 1);
        assert_eq!(status.providers[0].name, "anthropic");
        assert_eq!(status.providers[0].source, "default");
        assert_eq!(status.providers[0].pool_count, 1);
        assert_eq!(status.providers[0].active_count, 1);
        assert_eq!(status.providers[0].labels, vec!["perso"]);
        assert_eq!(status.env_vars, vec!["OPENROUTER_API_KEY"]);
        assert_eq!(status.profiles.len(), 1);
        assert_eq!(status.profiles[0].name, "coder");
        assert_eq!(status.profiles[0].model.as_deref(), Some("claude-opus-4-7"));
        assert_eq!(status.profiles[0].provider.as_deref(), Some("anthropic"));
        assert_eq!(status.profiles[0].mcp_count, 1);
        assert_eq!(status.profiles[0].skills_count, 1);
        assert!(status.profiles[0].has_credentials, "hérite de auth.json par défaut");

        let json_out = status.to_json().to_string();
        assert!(!json_out.contains("secret-tok-123"), "{json_out}");
        assert!(!json_out.contains("sk-secret-value-never-exposed"), "{json_out}");

        // Surcharge dans le profil : `source` devient "profile".
        write_json_atomic(
            &pdir.join("auth.json"),
            &json!({
                "active_provider": "anthropic",
                "providers": { "anthropic": { "auth_type": "api_key" } }
            }),
        )
        .unwrap();
        let scoped = inspect_in(&home.0, &absent_bin, Some("coder"));
        assert_eq!(scoped.providers[0].source, "profile");
    }
}
