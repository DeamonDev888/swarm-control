//! Harnais AutoClaw : les opérations du harnais multi-profils, en JSON — partagées par la
//! commande `swarm-control autoclaw <cmd>` et l'outil MCP `autoclaw_profile`.
//!
//! list · inspect · launch · stop · adopt · purge · models · doctor. Aucune ne lit de
//! secret : les fenêtres se lancent par `ZWORK_USER_DATA`, les comptes sont ceux que
//! l'application a déjà connectés dans chaque profil.

use super::{engine, instances, launch, profile};
use crate::agents::paths::autoclaw_profile_dir;
use crate::agents::{self, CreateArgs, Runner};
use crate::binaries;
use crate::config;
use serde_json::{Value, json};
use std::path::Path;

/// Résultat commun : binaire, version, racine des profils.
fn header() -> Value {
    let bin = binaries::autoclaw_binary();
    json!({
        "label": super::LABEL,
        "binary": bin.display().to_string(),
        "installed": bin.is_file(),
        "version": binaries::installed_version(&bin),
        "engine": binaries::autoclaw_engine().display().to_string(),
        "profilesRoot": profile::root().display().to_string(),
    })
}

/// Tous les profils : fiche de chacun, instances comprises, et union des modèles.
pub fn list() -> Value {
    let profiles = profile::list();
    let models: Vec<Value> = profile::union_models(&profiles)
        .iter()
        .map(|m| {
            let mut v = json!({ "id": m.id, "name": m.name, "reasoning": m.reasoning });
            if let Some(w) = m.context_window {
                v["contextWindow"] = json!(w);
            }
            if let Some(t) = m.max_tokens {
                v["maxTokens"] = json!(t);
            }
            v
        })
        .collect();
    let running = profiles.iter().filter(|p| p.running.is_some()).count();
    let connected = profiles.iter().filter(|p| !p.accounts.is_empty()).count();
    let mut out = header();
    out["count"] = json!(profiles.len());
    out["running"] = json!(running);
    out["connected"] = json!(connected);
    out["profiles"] = json!(profiles.iter().map(profile::Profile::to_json).collect::<Vec<_>>());
    out["models"] = json!(models);
    out
}

/// Fiche détaillée d'un profil (taille du dossier, compte, modèles, instance, agent lié).
pub fn inspect(ws: &Path, name: &str) -> Result<Value, String> {
    let p = profile::inspect(name)?;
    let mut out = header();
    let mut fiche = p.to_json();
    if let Some(agent) = linked_agent(ws, &p.name) {
        fiche["agent"] = json!(agent);
        fiche["agentRunning"] = json!(instances::of_profile(&p.path).is_some());
    }
    out["profile"] = fiche;
    Ok(out)
}

/// Agent du workspace lié à ce profil (`settings.json` → `profile`), s'il existe.
pub fn linked_agent(ws: &Path, profile_name: &str) -> Option<String> {
    agents::list(ws)
        .into_iter()
        .find(|a| a.runner == Runner::Autoclaw && a.name == profile_name)
        .map(|a| a.name)
}

/// Ouvre la fenêtre du profil (déjà ouverte : rien de lancé, PID rendu).
pub fn launch_profile(name: &str) -> Result<Value, String> {
    profile::validate_profile_name(name)?;
    let bin = binaries::autoclaw_binary();
    let dir = profile::dir(&profile::root(), &config::home_dir(), name);
    let mut out = match launch::launch(&bin, &dir) {
        Ok(launch::Launched::Started(pid)) => json!({
            "launched": true, "alreadyRunning": false, "pid": pid,
            "profile": name, "path": dir.display().to_string(),
        }),
        Ok(launch::Launched::AlreadyRunning(pid)) => json!({
            "launched": false, "alreadyRunning": true, "pid": pid,
            "profile": name, "path": dir.display().to_string(),
        }),
        Err(e) => return Err(e),
    };
    if out["launched"] == true && !dir.join("accounts").is_dir() {
        out["hint"] =
            json!("profil vierge : connecte le compte voulu dans la fenêtre qui s'ouvre.");
    }
    Ok(out)
}

/// Arrête l'instance du profil (gracieux, puis forcé si `force`).
pub fn stop_profile(name: &str, force: bool) -> Result<Value, String> {
    profile::validate_profile_name(name)?;
    let dir = profile::dir(&profile::root(), &config::home_dir(), name);
    let mut out = launch::stop(&dir, force).to_json();
    out["profile"] = json!(name);
    Ok(out)
}

/// Crée l'agent du runner `autoclaw` lié à un profil existant (persona par défaut).
pub fn adopt(ws: &Path, name: &str, prompt: Option<&str>) -> Result<Value, String> {
    adopt_in(ws, name, prompt)
}

/// [`adopt`] sur un workspace donné.
pub fn adopt_in(ws: &Path, name: &str, prompt: Option<&str>) -> Result<Value, String> {
    profile::validate_profile_name(name)?;
    if agents::exists_for(ws, name, Runner::Autoclaw) {
        return Ok(json!({ "adopted": false, "exists": true, "agent": name }));
    }
    let persona = prompt.unwrap_or(
        "Tu es un agent AutoClaw de l'essaim swarm-control : tu travailles dans le répertoire \
         demandé, avec les outils du moteur zcode, et tu rends compte de façon concise.",
    );
    let created = agents::create(
        ws,
        &CreateArgs {
            name,
            prompt: persona,
            runner: Runner::Autoclaw,
            model: None,
            copy_env_from: None,
            auth_mode: None,
            clone_from: None,
            provider: None,
        },
    )?;
    Ok(json!({
        "adopted": true,
        "agent": name,
        "promptPath": created.prompt_path.display().to_string(),
        "configPath": created.config_path.display().to_string(),
        "warnings": created.warnings,
    }))
}

/// Supprime définitivement le dossier d'un profil (compte et données). Refusé si l'instance
/// tourne ou si un agent du workspace y est lié (supprimer l'agent d'abord).
pub fn purge(ws: &Path, name: &str) -> Result<Value, String> {
    profile::validate_profile_name(name)?;
    let dir = profile::dir(&profile::root(), &config::home_dir(), name);
    if !dir.is_dir() {
        return Ok(
            json!({ "purged": false, "profile": name, "path": dir.display().to_string(), "missing": true }),
        );
    }
    if !is_harness_dir(&dir) {
        return Err(format!(
            "profil '{name}' : {} n'est pas un dossier du harnais, refusé.",
            dir.display()
        ));
    }
    if instances::of_profile(&dir).is_some() {
        return Err(format!(
            "profil '{name}' : instance en cours, autoclaw_profile {{action:\"stop\"}} d'abord."
        ));
    }
    if agents::exists_for(ws, name, Runner::Autoclaw) {
        return Err(format!(
            "profil '{name}' : un agent du workspace y est lié, delete_agent(runner:\"autoclaw\") d'abord."
        ));
    }
    let size = profile::dir_size(&dir);
    std::fs::remove_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let _ = std::fs::remove_dir(autoclaw_profile_dir(ws, name));
    Ok(
        json!({ "purged": !dir.is_dir(), "profile": name, "path": dir.display().to_string(), "sizeBytes": size }),
    )
}

/// Catalogue de modèles : d'un profil, sinon union de tous les profils.
pub fn models(name: Option<&str>) -> Result<Value, String> {
    let mut out = header();
    match name {
        Some(name) => {
            let p = profile::inspect(name)?;
            out["profile"] = json!(name);
            out["models"] = json!(p.models.iter().map(model_json).collect::<Vec<_>>());
        }
        None => {
            let profiles = profile::list();
            out["models"] =
                json!(profile::union_models(&profiles).iter().map(model_json).collect::<Vec<_>>());
        }
    }
    Ok(out)
}

fn model_json(m: &profile::Model) -> Value {
    let mut v = json!({ "id": m.id, "name": m.name, "reasoning": m.reasoning, "reasoningLevels": m.reasoning_levels });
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

/// Diagnostic du harnais : binaire, moteur, racine, profils, instances, agent par défaut.
pub fn doctor(ws: &Path) -> Value {
    let mut out = list();
    let engine = engine::engine();
    out["engineInstalled"] = json!(engine.script.is_file());
    match engine.missing() {
        Some(missing) => out["error"] = json!(missing),
        None => {
            let probe =
                std::env::temp_dir().join(format!("swarm-autoclaw-doctor-{}", std::process::id()));
            out["engineVersion"] =
                json!(super::auth::version(&engine, &probe, &probe.join("credential-secret")));
            let _ = std::fs::remove_dir_all(&probe);
        }
    }
    out["agents"] = json!(
        agents::list(ws)
            .into_iter()
            .filter(|a| a.runner == Runner::Autoclaw)
            .map(|a| a.name)
            .collect::<Vec<_>>()
    );
    out["auth"] =
        super::auth::status(&super::settings::files(ws, super::DEFAULT_AGENT).data_dir).to_json();
    out
}

/// Vérifie qu'un chemin de profil est sous la racine ou le home attendu (défense en profondeur
/// de `purge` : jamais de dossier hors du harnais).
pub fn is_harness_dir(dir: &Path) -> bool {
    let root = profile::root();
    let home = config::home_dir();
    let under = |base: &Path| dir.starts_with(base);
    under(&root)
        || (dir.parent() == Some(home.as_path())
            && dir.file_name().is_some_and(|n| n.to_string_lossy().starts_with("AutoClaw-")))
}

#[cfg(test)]
mod tests {
    use super::{adopt_in, is_harness_dir, launch_profile, models, purge, stop_profile};
    use crate::agents::autoclaw::profile;
    use crate::config;
    use serde_json::json;
    use std::path::{Path, PathBuf};

    #[test]
    fn les_noms_invalides_sont_refuses_avant_toute_action() {
        let ws = Path::new("ws-ut");
        for name in ["", "a", "x y", "../p"] {
            assert!(launch_profile(name).is_err(), "{name:?}");
            assert!(stop_profile(name, true).is_err(), "{name:?}");
            assert!(purge(ws, name).is_err(), "{name:?}");
            assert!(models(Some(name)).is_err(), "{name:?}");
        }
    }

    #[test]
    fn un_profil_arrete_sans_instance_et_un_modele_inconnu_rendent_une_reponse() {
        let absent = format!("ut-absent-{}", std::process::id());
        let stopped = stop_profile(&absent, true).unwrap();
        assert_eq!(
            (stopped["running"].as_bool(), stopped["stopped"].as_bool()),
            (Some(false), Some(false))
        );
        let m = models(Some(&absent)).unwrap();
        assert_eq!(m["models"], json!([]));
    }

    #[test]
    fn l_adoption_cree_l_agent_une_seule_fois() {
        let ws: PathBuf =
            std::env::temp_dir().join(format!("swarm-autoclaw-adopt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&ws);
        let name = format!("ut-adopt-{}", std::process::id());
        let first = adopt_in(&ws, &name, Some("persona de test")).unwrap();
        assert_eq!(first["adopted"], true, "{first}");
        assert_eq!(
            std::fs::read_to_string(crate::agents::autoclaw_prompt_path(&ws, &name)).unwrap(),
            "persona de test"
        );
        let second = adopt_in(&ws, &name, None).unwrap();
        assert_eq!(
            (second["adopted"].as_bool(), second["exists"].as_bool()),
            (Some(false), Some(true))
        );
        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn purge_ne_vise_que_les_dossiers_du_harnais() {
        let root = profile::root();
        let home = config::home_dir();
        assert!(is_harness_dir(&root.join("compte2")));
        assert!(is_harness_dir(&home.join("AutoClaw-compte2")));
        assert!(!is_harness_dir(&home.join("Desktop").join("AutoClaw-profils")));
        assert!(!is_harness_dir(&home));
    }
}
