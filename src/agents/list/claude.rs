//! Inventaire des agents Claude : `.claude/agents/*.md`.

use super::info::AgentInfo;
use crate::agents::Runner;
use crate::agents::name::validate_name;
use crate::agents::paths::{
    claude_agents_dir, claude_mcp_path, claude_profile_prompt_path, claude_settings_path,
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

/// Agents sur l'emplacement historique partagé : `.claude/agents/*.md`.
fn scan_legacy(ws: &Path) -> Vec<AgentInfo> {
    let Ok(entries) = std::fs::read_dir(claude_agents_dir(ws)) else {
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

/// Agents en profil dédié : `agents/<nom>/.claude/agents/<nom>.md`.
/// Le nom vient du dossier du profil ; sans prompt dédié, ce n'est pas un
/// agent Claude (restes de suppression, profil d'un autre runner).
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
            let prompt = claude_profile_prompt_path(ws, &name);
            let prompt_bytes = std::fs::metadata(&prompt).ok()?.len();
            Some(describe(ws, name, prompt_bytes))
        })
        .collect()
}

fn describe(ws: &Path, name: String, prompt_bytes: u64) -> AgentInfo {
    let settings = read_json(&claude_settings_path(ws, &name));
    let model = settings
        .as_ref()
        .map(config::interpolate_json)
        .and_then(|s| {
            s.pointer("/env/ANTHROPIC_MODEL")
                .or_else(|| s.get("model"))
                .and_then(Value::as_str)
                .map(String::from)
        })
        .unwrap_or_else(|| "settings-default".into());
    let mut mcp_servers: Vec<String> = settings
        .as_ref()
        .and_then(|s| s.get("enabledMcpjsonServers"))
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
        .unwrap_or_default();
    let mcp_path = claude_mcp_path(ws, &name);
    let injected: std::collections::HashSet<String> =
        read_json(&mcp_path.with_file_name(format!(".swarm-peers.{name}.json")))
            .and_then(|doc| doc.as_array().cloned())
            .map(|names| names.iter().filter_map(Value::as_str).map(String::from).collect())
            .unwrap_or_default();
    if let Some(obj) =
        read_json(&mcp_path).and_then(|d| d.get("mcpServers").and_then(Value::as_object).cloned())
    {
        for k in obj.keys() {
            if !injected.contains(k) && !mcp_servers.iter().any(|s| s == k) {
                mcp_servers.push(k.clone());
            }
        }
    }
    AgentInfo {
        name,
        runner: Runner::Claude,
        model,
        mcp_servers,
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
            "swarm-list-claude-{tag}-{}-{}",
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

    /// Témoin de la 0.1.2 (TODO-TESTS §2) : `alice` est inventoriée avec le modèle de ses
    /// settings et la taille de son prompt, sans serveur MCP activé.
    #[test]
    fn les_agents_de_la_0_1_2_sont_inventories() {
        let ws = ws("temoins");
        temoins::copy_tree(".claude", &ws.join(".claude"));
        let listed = scan(&ws);
        assert_eq!(listed.len(), 1, "{:?}", listed);
        let alice = &listed[0];
        assert_eq!((alice.name.as_str(), alice.runner), ("alice", Runner::Claude));
        assert_eq!(alice.model, "claude-sonnet-4-6");
        assert!(alice.mcp_servers.is_empty(), "enabledMcpjsonServers vide");
        assert!(!alice.missing_config);
        assert_eq!(
            alice.prompt_bytes,
            std::fs::metadata(temoins::path(".claude/agents/alice.md")).unwrap().len()
        );
        let _ = std::fs::remove_dir_all(&ws);
    }

    /// Sans settings : signalé, modèle par défaut. Les skills et les noms refusés ne sont
    /// pas des agents ; un profil dédié (`agents/<nom>/`) est inventorié comme les autres.
    #[test]
    fn un_agent_sans_settings_est_signale_et_les_skills_sont_ignores() {
        let ws = ws("formes");
        let agents = ws.join(".claude").join("agents");
        ecrire(&agents.join("bob.md"), "Tu es Bob.");
        ecrire(&agents.join("bob_skill.md"), "skill");
        ecrire(&agents.join("mauvais nom.md"), "refusé");
        ecrire(&agents.join("carol.md"), "Tu es Carol.");
        ecrire(
            &ws.join(".claude").join("settings_carol.json"),
            r#"{"enabledMcpjsonServers":["memory","db"],"env":{"ANTHROPIC_MODEL":"$UT_MODELE_ABSENT"}}"#,
        );
        ecrire(
            &ws.join("agents").join("dana").join(".claude").join("agents").join("dana.md"),
            "Tu es Dana.",
        );
        ecrire(
            &ws.join("agents").join("dana").join(".claude").join("settings_dana.json"),
            r#"{"model":"sonnet"}"#,
        );
        // Un dossier de profil sans prompt dédié : restes de suppression, pas un agent.
        ecrire(&ws.join("agents").join("erin").join("lue.txt"), "x");
        let listed = scan(&ws);
        let noms: Vec<&str> = listed.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(noms.len(), 3, "{:?}", listed);
        let par =
            |nom: &str| listed.iter().find(|a| a.name == nom).unwrap_or_else(|| panic!("{nom}"));
        let (bob, carol, dana) = (par("bob"), par("carol"), par("dana"));
        assert!(bob.missing_config, "bob : pas de settings");
        assert_eq!(bob.model, "settings-default");
        assert_eq!(bob.prompt_bytes, 10);
        assert_eq!(carol.mcp_servers, ["memory", "db"]);
        assert_eq!(carol.model, "", "une référence `$VAR` absente s'interpole en vide");
        assert!(!carol.missing_config);
        assert_eq!((dana.model.as_str(), dana.prompt_bytes), ("sonnet", 11));
        let _ = std::fs::remove_dir_all(&ws);
    }
}
