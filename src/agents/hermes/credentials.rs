//! Détection des credentials Hermes (profil et repli sur le home par défaut).

use crate::store::read_json;
use std::path::Path;

/// Le dossier a-t-il une credential pour `provider` ? (pool de `auth.json`,
/// entrée `providers`, ou un `.env` non vide.)
pub fn has_credentials(profile_dir: &Path, provider: &str) -> bool {
    in_auth_file(profile_dir, provider) || has_env_entries(profile_dir)
}

/// Comme [`has_credentials`], mais tient compte du partage par défaut de Hermes v0.23+ :
/// un profil nommé hérite des connexions de `<HERMES_HOME>/auth.json` et `.env`.
pub fn has_credentials_with_shared(profile_dir: &Path, hermes_home: &Path, provider: &str) -> bool {
    has_credentials(profile_dir, provider)
        || (profile_dir != hermes_home && has_credentials(hermes_home, provider))
}

fn in_auth_file(dir: &Path, provider: &str) -> bool {
    let Some(auth) = read_json(&dir.join("auth.json")) else {
        return false;
    };
    let ptr_seg = provider.replace('~', "~0").replace('/', "~1");
    let in_pool = auth
        .pointer(&format!("/credential_pool/{ptr_seg}"))
        .and_then(serde_json::Value::as_array)
        .is_some_and(|l| !l.is_empty());
    in_pool || auth.pointer(&format!("/providers/{ptr_seg}")).is_some()
}

fn has_env_entries(dir: &Path) -> bool {
    std::fs::read_to_string(dir.join(".env"))
        .map(|c| c.lines().any(|l| l.contains('=') && !l.trim_start().starts_with('#')))
        .unwrap_or(false)
}

/// Préfixes / suffixes de variables d'environnement reconnus comme clés de provider.
const CRED_PREFIXES: &[&str] = &[
    "NOUS_",
    "OPENROUTER_",
    "ANTHROPIC_",
    "OPENAI_",
    "DEEPSEEK_",
    "ZAI_",
    "MINIMAX_",
    "GEMINI_",
    "XAI_",
    "KIMI_",
    "MISTRAL_",
    "MOONSHOT_",
];

/// Noms des variables de credentials non vides dans `<dir>/.env` (jamais leurs valeurs).
pub fn env_provider_keys(dir: &Path) -> Vec<String> {
    let Ok(raw) = std::fs::read_to_string(dir.join(".env")) else {
        return Vec::new();
    };
    let mut keys = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let stripped = trimmed.strip_prefix("export ").unwrap_or(trimmed).trim_start();
        let Some((key, val)) = stripped.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let val = val.trim().trim_matches(['"', '\'']).trim();
        if key.is_empty() || val.is_empty() {
            continue;
        }
        let upper = key.to_ascii_uppercase();
        let is_cred = upper.ends_with("_API_KEY")
            || upper.ends_with("_TOKEN")
            || upper.ends_with("_SECRET")
            || CRED_PREFIXES.iter().any(|p| upper.starts_with(p));
        if is_cred && !keys.iter().any(|k| k == key) {
            keys.push(key.to_string());
        }
    }
    keys.sort();
    keys
}
