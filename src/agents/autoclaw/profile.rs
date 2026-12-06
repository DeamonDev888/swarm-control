//! Profils AutoClaw : un profil = un dossier de données = un compte (ou plusieurs, gérés
//! par l'application). C'est l'unité d'un agent du runner `autoclaw`.
//!
//! Racine des profils : `AUTOCLAW_PROFILES_ROOT`, sinon `~/AutoClaw-profils` (convention
//! du harnais multi-profils) ; un profil créé à la main sous `~/AutoClaw-<nom>` est réutilisé.
//! Rien ici ne touche aux identifiants : seuls `account-profile.json` (compte connecté) et
//! `remote-snapshot.json` (catalogue de modèles du compte) sont lus.

use super::instances::{self, Instance};
use crate::config;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// Nom d'un profil : 2 à 40 caractères `[A-Za-z0-9_-]` (règle des lanceurs du harnais).
pub fn validate_profile_name(name: &str) -> Result<(), String> {
    let ok = (2..=40).contains(&name.len())
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    if ok {
        Ok(())
    } else {
        Err(format!(
            "Nom de profil AutoClaw invalide '{name}' : 2 à 40 caractères, [A-Za-z0-9_-] uniquement."
        ))
    }
}

/// Racine des profils du harnais : `AUTOCLAW_PROFILES_ROOT`, sinon `~/AutoClaw-profils`.
pub fn root() -> PathBuf {
    root_in(&config::var, &config::home_dir())
}

/// [`root`] sur un environnement injecté.
pub fn root_in(var: &dyn Fn(&str) -> Option<String>, home: &Path) -> PathBuf {
    var("AUTOCLAW_PROFILES_ROOT")
        .filter(|s| !s.trim().is_empty())
        .map_or_else(|| home.join("AutoClaw-profils"), PathBuf::from)
}

/// Dossier d'un profil : `<racine>/<nom>`, ou le profil historique `~/AutoClaw-<nom>` s'il
/// existe seul. Le dossier n'est pas créé ici.
pub fn dir(root: &Path, home: &Path, name: &str) -> PathBuf {
    let current = root.join(name);
    let legacy = home.join(format!("AutoClaw-{name}"));
    if !current.exists() && legacy.is_dir() { legacy } else { current }
}

/// Compte connecté dans un profil (aucun secret : identité publique du compte).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub display_name: String,
    pub email: String,
    /// Fournisseur de la dernière connexion (`zai`, `bigmodel`…).
    pub provider: String,
    /// Dernière connexion (ms depuis l'époque), si connue.
    pub last_login_at: Option<u64>,
}

/// Modèle du catalogue d'un compte AutoClaw (snapshot `remote-snapshot.json`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    pub id: String,
    pub name: String,
    pub reasoning: bool,
    pub context_window: Option<u64>,
    pub max_tokens: Option<u64>,
    pub reasoning_levels: Vec<String>,
    pub credit_level: Option<String>,
    pub tooltip: Option<String>,
}

/// Fiche d'un profil AutoClaw.
#[derive(Debug, Clone, Default)]
pub struct Profile {
    pub name: String,
    pub path: PathBuf,
    pub exists: bool,
    pub legacy: bool,
    pub accounts: Vec<Account>,
    pub models: Vec<Model>,
    /// Taille du dossier (octets), seulement pour `inspect`.
    pub size_bytes: Option<u64>,
    pub running: Option<Instance>,
}

impl Profile {
    pub fn to_json(&self) -> Value {
        let mut v = json!({
            "name": self.name,
            "path": self.path.display().to_string(),
            "exists": self.exists,
            "legacy": self.legacy,
            "accounts": self.accounts.iter().map(account_json).collect::<Vec<_>>(),
            "models": self.models.iter().map(model_json).collect::<Vec<_>>(),
            "running": self.running.is_some(),
        });
        if let Some(size) = self.size_bytes {
            v["sizeBytes"] = json!(size);
        }
        if let Some(instance) = &self.running {
            v["instance"] = json!({ "pid": instance.pid });
        }
        if let Some(account) = self.accounts.first() {
            v["account"] = json!(if account.email.is_empty() {
                account.display_name.clone()
            } else {
                account.email.clone()
            });
        }
        v
    }
}

/// Tous les profils de la racine (noms valides seulement), triés par nom.
pub fn list() -> Vec<Profile> {
    list_in(&root(), &config::home_dir(), &instances::scan())
}

/// [`list`] sur une racine et un relevé d'instances injectés (sans taille, rapide).
pub fn list_in(root: &Path, home: &Path, running: &[Instance]) -> Vec<Profile> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut out: Vec<Profile> = entries
        .flatten()
        .filter_map(|entry| {
            if !entry.file_type().ok()?.is_dir() {
                return None;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            validate_profile_name(&name).ok()?;
            Some(inspect_in(root, home, &name, false, running))
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Fiche détaillée d'un profil (taille du dossier comprise).
pub fn inspect(name: &str) -> Result<Profile, String> {
    validate_profile_name(name)?;
    Ok(inspect_in(&root(), &config::home_dir(), name, true, &instances::scan()))
}

/// [`inspect`] sur des chemins et un relevé d'instances injectés.
pub fn inspect_in(
    root: &Path,
    home: &Path,
    name: &str,
    with_size: bool,
    running: &[Instance],
) -> Profile {
    let path = dir(root, home, name);
    let legacy = path.parent() == Some(home) && path != root.join(name);
    let exists = path.is_dir();
    let accounts_dir = path.join("accounts");
    let accounts = read_accounts(&accounts_dir);
    let models = read_models(&accounts_dir, &active_account_key(&path));
    let size_bytes = if with_size { dir_size(&path) } else { None };
    let running = running.iter().find(|i| same_path(&i.profile_dir, &path)).cloned();
    Profile { name: name.to_string(), path, exists, legacy, accounts, models, size_bytes, running }
}

/// Clé du compte actif (`device/active-product-account.json`), s'il est lisible.
fn active_account_key(profile: &Path) -> Option<String> {
    let doc = crate::store::read_json(&profile.join("device").join("active-product-account.json"))?;
    doc.get("accountKey").and_then(Value::as_str).map(String::from)
}

/// Comptes connectés : un dossier par compte sous `accounts/`, chacun avec sa fiche publique.
pub fn read_accounts(accounts_dir: &Path) -> Vec<Account> {
    let Ok(entries) = std::fs::read_dir(accounts_dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            if !entry.file_type().ok()?.is_dir() {
                return None;
            }
            let doc = crate::store::read_json(&entry.path().join("account-profile.json"))?;
            let profile = doc.get("profile")?;
            Some(Account {
                display_name: profile
                    .get("displayName")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .into(),
                email: profile.get("email").and_then(Value::as_str).unwrap_or_default().into(),
                provider: doc
                    .get("lastOAuthProvider")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .into(),
                last_login_at: profile.get("lastLoginAt").and_then(Value::as_u64),
            })
        })
        .collect()
}

/// Catalogue de modèles du compte actif (sinon du premier compte qui en a un).
fn read_models(accounts_dir: &Path, active: &Option<String>) -> Vec<Model> {
    let candidates: Vec<PathBuf> = match active {
        Some(key) => vec![accounts_dir.join(key)],
        None => std::fs::read_dir(accounts_dir)
            .map(|entries| entries.flatten().map(|e| e.path()).collect())
            .unwrap_or_default(),
    };
    for account_dir in candidates {
        let snapshot =
            account_dir.join("runtime").join("model-catalog").join("remote-snapshot.json");
        if let Some(doc) = crate::store::read_json(&snapshot) {
            let models = parse_models(&doc);
            if !models.is_empty() {
                return models;
            }
        }
    }
    Vec::new()
}

/// Modèles d'un snapshot `remote-snapshot.json` (`models[]`).
pub fn parse_models(snapshot: &Value) -> Vec<Model> {
    snapshot
        .get("models")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|m| {
                    let id = m.get("id").and_then(Value::as_str)?;
                    Some(Model {
                        id: id.into(),
                        name: m.get("name").and_then(Value::as_str).unwrap_or(id).into(),
                        reasoning: m.get("reasoning").and_then(Value::as_bool).unwrap_or(false),
                        context_window: m.get("contextWindow").and_then(Value::as_u64),
                        max_tokens: m.get("maxTokens").and_then(Value::as_u64),
                        reasoning_levels: m
                            .get("reasoningLevels")
                            .and_then(Value::as_array)
                            .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
                            .unwrap_or_default(),
                        credit_level: m
                            .get("creditConsumptionLevel")
                            .and_then(Value::as_str)
                            .map(String::from),
                        tooltip: m.get("tooltip").and_then(Value::as_str).map(String::from),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Union des modèles de plusieurs profils (ordre de première rencontre conservé).
pub fn union_models<'a>(profiles: impl IntoIterator<Item = &'a Profile>) -> Vec<Model> {
    let mut out: Vec<Model> = Vec::new();
    for profile in profiles {
        for model in &profile.models {
            if !out.iter().any(|m| m.id == model.id) {
                out.push(model.clone());
            }
        }
    }
    out
}

fn account_json(a: &Account) -> Value {
    let mut v = json!({
        "displayName": a.display_name,
        "email": a.email,
        "provider": a.provider,
    });
    if let Some(at) = a.last_login_at {
        v["lastLoginAt"] = json!(at);
    }
    v
}

fn model_json(m: &Model) -> Value {
    let mut v = json!({
        "id": m.id,
        "name": m.name,
        "reasoning": m.reasoning,
        "reasoningLevels": m.reasoning_levels,
    });
    if let Some(w) = m.context_window {
        v["contextWindow"] = json!(w);
    }
    if let Some(t) = m.max_tokens {
        v["maxTokens"] = json!(t);
    }
    if let Some(level) = &m.credit_level {
        v["creditConsumptionLevel"] = json!(level);
    }
    if let Some(tip) = &m.tooltip {
        v["tooltip"] = json!(tip);
    }
    v
}

/// Comparaison de chemins tolérante à la casse (Windows) et aux séparateurs.
pub(crate) fn same_path(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| {
        let s = p.to_string_lossy().replace('\\', "/");
        let trimmed = s.trim_end_matches('/');
        #[cfg(windows)]
        {
            trimmed.to_lowercase()
        }
        #[cfg(not(windows))]
        {
            trimmed.to_string()
        }
    };
    norm(a) == norm(b)
}

/// Poids total d'un dossier (somme récursive des fichiers ; sous-dossiers illisibles ignorés).
pub fn dir_size(dir: &Path) -> Option<u64> {
    let first = std::fs::read_dir(dir).ok()?;
    let mut total = 0u64;
    let mut stack = vec![first];
    while let Some(entries) = stack.pop() {
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                if let Ok(sub) = std::fs::read_dir(entry.path()) {
                    stack.push(sub);
                }
            } else if kind.is_file() {
                total += entry.metadata().map(|m| m.len()).unwrap_or(0);
            }
        }
    }
    Some(total)
}

#[cfg(test)]
mod tests {
    use super::{
        dir, inspect_in, list_in, parse_models, root_in, union_models, validate_profile_name,
    };
    use crate::agents::autoclaw::instances::Instance;
    use serde_json::json;
    use std::path::{Path, PathBuf};

    fn arbre(tag: &str) -> (PathBuf, PathBuf) {
        let base =
            std::env::temp_dir().join(format!("swarm-autoclaw-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (root, home) = (base.join("racine"), base.join("home"));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        (root, home)
    }

    fn profil(root: &Path, name: &str, key: &str, email: &str, models: &[&str]) {
        let account = root.join(name).join("accounts").join(key);
        std::fs::create_dir_all(account.join("runtime").join("model-catalog")).unwrap();
        std::fs::write(
            account.join("account-profile.json"),
            json!({
                "profile": { "displayName": "Test", "email": email, "lastLoginAt": 1700000000000u64 },
                "lastOAuthProvider": "zai"
            })
            .to_string(),
        )
        .unwrap();
        let items: Vec<_> = models
            .iter()
            .map(|id| json!({ "id": id, "name": id.to_uppercase(), "reasoning": true, "contextWindow": 1048576u64 }))
            .collect();
        std::fs::write(
            account.join("runtime").join("model-catalog").join("remote-snapshot.json"),
            json!({ "models": items }).to_string(),
        )
        .unwrap();
    }

    #[test]
    fn le_nom_de_profil_suit_la_regle_du_harnais() {
        for ok in ["compte2", "zai_9", "a-b", "ab"] {
            assert!(validate_profile_name(ok).is_ok(), "{ok}");
        }
        for ko in ["", "a", "avec espace", "é", "a/b"] {
            assert!(validate_profile_name(ko).is_err(), "{ko:?}");
        }
        assert!(validate_profile_name(&"x".repeat(41)).is_err());
    }

    #[test]
    fn la_racine_est_surchageable_et_le_profil_historique_est_repris() {
        let home = Path::new("/home/u");
        assert_eq!(root_in(&|_| None, home), PathBuf::from("/home/u/AutoClaw-profils"));
        assert_eq!(
            root_in(&|k| (k == "AUTOCLAW_PROFILES_ROOT").then(|| "/p".to_string()), home),
            PathBuf::from("/p")
        );
        // Profil actuel absent, historique présent : c'est lui.
        let (root, home) = arbre("legacy");
        std::fs::create_dir_all(home.join("AutoClaw-vieux")).unwrap();
        assert_eq!(dir(&root, &home, "vieux"), home.join("AutoClaw-vieux"));
        assert_eq!(dir(&root, &home, "neuf"), root.join("neuf"));
        let _ = std::fs::remove_dir_all(root.parent().unwrap());
    }

    #[test]
    fn un_profil_est_lu_avec_son_compte_ses_modeles_et_son_instance() {
        let (root, home) = arbre("lecture");
        profil(&root, "compte12", "k1", "a@b.c", &["zai_glm-5.4", "zai_auto"]);
        std::fs::create_dir_all(root.join("invalide!")).unwrap();
        std::fs::create_dir_all(root.join("x")).unwrap();
        let running = [Instance { pid: 4242, profile_dir: root.join("compte12") }];
        let list = list_in(&root, &home, &running);
        assert_eq!(list.len(), 1, "seuls les noms valides sont listés");
        let p = &list[0];
        assert!(p.exists && !p.legacy);
        assert_eq!(p.accounts.len(), 1);
        assert_eq!(p.accounts[0].email, "a@b.c");
        assert_eq!(p.accounts[0].provider, "zai");
        let ids: Vec<&str> = p.models.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["zai_glm-5.4", "zai_auto"]);
        assert_eq!(p.running.as_ref().map(|i| i.pid), Some(4242));
        assert_eq!(p.to_json()["account"], "a@b.c");
        assert_eq!(p.to_json()["instance"]["pid"], 4242);
        // Détail : taille mesurée ; profil inconnu : fiche vide, sans erreur.
        let detail = inspect_in(&root, &home, "compte12", true, &[]);
        assert!(detail.size_bytes.is_some_and(|s| s > 0));
        let absent = inspect_in(&root, &home, "absent", true, &[]);
        assert!(!absent.exists && absent.accounts.is_empty() && absent.size_bytes.is_none());
        let _ = std::fs::remove_dir_all(root.parent().unwrap());
    }

    #[test]
    fn le_catalogue_du_compte_actif_prime_et_l_union_deduplique() {
        let (root, home) = arbre("catalogue");
        profil(&root, "p", "k1", "a@b.c", &["m1"]);
        profil(&root, "p", "k2", "c@d.e", &["m2", "m1"]);
        std::fs::create_dir_all(root.join("p").join("device")).unwrap();
        std::fs::write(
            root.join("p").join("device").join("active-product-account.json"),
            r#"{"accountKey":"k2"}"#,
        )
        .unwrap();
        let p = inspect_in(&root, &home, "p", false, &[]);
        let ids: Vec<&str> = p.models.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["m2", "m1"], "catalogue du compte actif");
        assert_eq!(union_models([&p, &p]).len(), 2);
        assert!(parse_models(&json!({})).is_empty());
        let _ = std::fs::remove_dir_all(root.parent().unwrap());
    }
}
