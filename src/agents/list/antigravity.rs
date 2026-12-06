//! Inventaire des agents Antigravity : `.antigravity/agents/*.md`.

use super::info::AgentInfo;
use crate::agents::Runner;
use crate::agents::name::validate_name;
use crate::agents::paths::{
    antigravity_agents_dir, antigravity_profile_prompt_path, antigravity_settings_path,
    profiles_root,
};
use crate::config;
use crate::store::read_json;
use serde_json::Value;
use std::path::Path;

pub fn scan(ws: &Path) -> Vec<AgentInfo> {
    let mut out = scan_profiles(ws);
    let mut seen: std::collections::HashSet<String> = out.iter().map(|a| a.name.clone()).collect();
    for a in scan_legacy(ws) {
        if seen.insert(a.name.clone()) {
            out.push(a);
        }
    }
    out
}

/// Agents sur l'emplacement historique partagé : `.antigravity/agents/*.md`.
fn scan_legacy(ws: &Path) -> Vec<AgentInfo> {
    let Ok(entries) = std::fs::read_dir(antigravity_agents_dir(ws)) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let file = entry.file_name().to_string_lossy().into_owned();
            let name = file.strip_suffix(".md")?.to_string();
            if name.ends_with("_skill") || validate_name(&name).is_err() {
                return None;
            }
            let prompt_bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
            Some(describe(ws, name, prompt_bytes))
        })
        .collect()
}

/// Agents en profil dédié : `agents/<nom>/.antigravity/agents/<nom>.md`.
/// Le nom vient du dossier du profil ; sans prompt dédié, ce n'est pas un
/// agent Antigravity (restes de suppression, profil d'un autre runner).
fn scan_profiles(ws: &Path) -> Vec<AgentInfo> {
    let Ok(entries) = std::fs::read_dir(profiles_root(ws)) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            if !entry.file_type().ok()?.is_dir() {
                return None;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if validate_name(&name).is_err() {
                return None;
            }
            let prompt = antigravity_profile_prompt_path(ws, &name);
            let prompt_bytes = std::fs::metadata(&prompt).ok()?.len();
            Some(describe(ws, name, prompt_bytes))
        })
        .collect()
}

fn describe(ws: &Path, name: String, prompt_bytes: u64) -> AgentInfo {
    let settings = read_json(&antigravity_settings_path(ws, &name));
    let model = settings
        .as_ref()
        .map(config::interpolate_json)
        .and_then(|s| {
            s.get("model")
                .or_else(|| s.pointer("/env/AGY_MODEL"))
                .or_else(|| s.pointer("/env/ANTIGRAVITY_MODEL"))
                .and_then(Value::as_str)
                .filter(|m| !m.is_empty())
                .map(String::from)
        })
        .unwrap_or_else(|| "default".into());
    AgentInfo {
        name,
        runner: Runner::Antigravity,
        model,
        mcp_servers: Vec::new(),
        prompt_bytes,
        missing_config: settings.is_none(),
    }
}

#[cfg(test)]
mod tests {
    use super::scan;
    use crate::agents::Runner;
    use crate::temoins;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    static SEQ: AtomicU32 = AtomicU32::new(0);

    fn ws(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "swarm-list-agy-{tag}-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn ecrire(file: &PathBuf, contenu: &str) {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, contenu).unwrap();
    }

    /// Témoin de la 0.1.2 (TODO-TESTS §2) : `trade` est inventoriée, sans modèle posé.
    #[test]
    fn les_agents_de_la_0_1_2_sont_inventories() {
        let ws = ws("temoins");
        temoins::copy_tree(".antigravity", &ws.join(".antigravity"));
        let listed = scan(&ws);
        assert_eq!(listed.len(), 1, "{:?}", listed);
        let trade = &listed[0];
        assert_eq!((trade.name.as_str(), trade.runner), ("trade", Runner::Antigravity));
        assert_eq!(trade.model, "default", "pas de modèle dans les settings");
        assert!(trade.mcp_servers.is_empty());
        assert!(!trade.missing_config);
        assert_eq!(
            trade.prompt_bytes,
            std::fs::metadata(temoins::path(".antigravity/agents/trade.md")).unwrap().len()
        );
        let _ = std::fs::remove_dir_all(&ws);
    }

    /// Le modèle se lit dans `model`, sinon `env.AGY_MODEL` / `env.ANTIGRAVITY_MODEL` ; un
    /// agent sans settings est signalé ; un nom refusé n'est pas un agent.
    #[test]
    fn le_modele_se_lit_dans_le_settings_et_un_agent_sans_settings_est_signale() {
        let ws = ws("formes");
        let agents = ws.join(".antigravity").join("agents");
        ecrire(&agents.join("alpha.md"), "Alpha");
        ecrire(&agents.join("beta.md"), "Beta");
        ecrire(&agents.join("gamma.md"), "Gamma");
        ecrire(&agents.join("mauvais nom.md"), "refusé");
        ecrire(&ws.join(".antigravity").join("settings_alpha.json"), r#"{"model":"gemini"}"#);
        ecrire(
            &ws.join(".antigravity").join("settings_beta.json"),
            r#"{"env":{"AGY_MODEL":"agy-pro"}}"#,
        );
        let listed = scan(&ws);
        assert_eq!(listed.len(), 3, "{:?}", listed);
        let par =
            |nom: &str| listed.iter().find(|a| a.name == nom).unwrap_or_else(|| panic!("{nom}"));
        let (alpha, beta, gamma) = (par("alpha"), par("beta"), par("gamma"));
        assert_eq!(alpha.model, "gemini");
        assert_eq!(beta.model, "agy-pro");
        assert_eq!(gamma.model, "default");
        assert!(gamma.missing_config && !alpha.missing_config);
        let _ = std::fs::remove_dir_all(&ws);
    }
}
