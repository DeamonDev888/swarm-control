//! Modification d'un agent : aiguillage vers le runner.

use super::runner::Runner;
use super::{antigravity, autoclaw, claude, grokbot, hermes, lookup, opencode};
use serde_json::{Map, Value};
use std::path::Path;

#[derive(Default)]
pub struct Updates {
    pub model: Option<String>,
    pub mcp_servers: Option<Vec<String>>,
    pub env: Option<Map<String, Value>>,
    pub prompt: Option<String>,
    /// AutoClaw : mode de permission d'un tour (`yolo`, `build`, `edit`, `plan`, `guarded`).
    pub mode: Option<String>,
    pub class: Option<String>,
    pub auth_mode: Option<String>,
    /// Hermes : provider d'inférence explicite (`model.provider`).
    pub provider: Option<String>,
    /// Réécriture complète d'un fichier : (`prompt.md` | `settings.json` |
    /// `.mcp.json` | `skill.md`, contenu).
    pub file: Option<(String, String)>,
}

/// Applique les modifications et renvoie la liste des changements.
pub fn update(
    ws: &Path,
    name: &str,
    wanted: Option<Runner>,
    up: &Updates,
) -> Result<Vec<String>, String> {
    let runner = lookup::resolve(ws, name, wanted)?;
    let validated_class = match up.class.as_deref() {
        Some(raw_cls) => {
            let trimmed = raw_cls.trim();
            if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("auto") {
                Some(None)
            } else if let Some(&valid) = super::logo::CLASSES.iter().find(|&&c| c == trimmed) {
                Some(Some(valid))
            } else {
                return Err(format!(
                    "classe d'agent inconnue '{trimmed}' (attendu : {} ou 'auto')",
                    super::logo::CLASSES.join(", ")
                ));
            }
        }
        None => None,
    };
    let mut changes = Vec::new();
    match runner {
        Runner::Claude => claude::update::apply(ws, name, up, &mut changes)?,
        Runner::Hermes => hermes::update::apply(ws, name, up, &mut changes)?,
        Runner::Antigravity => antigravity::update::apply(ws, name, up, &mut changes)?,
        Runner::Autoclaw => autoclaw::update::apply(ws, name, up, &mut changes)?,
        Runner::Opencode => opencode::update::apply(ws, name, up, &mut changes)?,
        Runner::Grokbot => grokbot::update::apply(ws, name, up, &mut changes)?,
    }
    if let Some(target_cls) = validated_class {
        super::templates::set_class(ws, name, runner, target_cls)?;
        changes.push(format!("class -> {}", target_cls.unwrap_or("none")));
    }
    if changes.is_empty() {
        changes.push("Aucune modification demandée.".into());
    }
    Ok(changes)
}

#[cfg(test)]
mod tests {
    use super::{Updates, update};
    use crate::agents::{
        self, CreateArgs, Runner, antigravity_prompt_path, class_of, claude_mcp_path,
        claude_prompt_path, claude_settings_path,
    };
    use crate::store::{read_json, write_json_atomic};
    use serde_json::{Map, json};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    static SEQ: AtomicU32 = AtomicU32::new(0);

    struct TempWs(PathBuf);

    impl TempWs {
        fn new(tag: &str) -> Self {
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let dir =
                std::env::temp_dir().join(format!("swarm-update-{tag}-{}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            TempWs(dir)
        }
    }

    impl Drop for TempWs {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn agent_inconnu_ou_nom_invalide_echoue() {
        let ws = TempWs::new("erreurs");
        let absent = format!("ut-upd-absent-{}", std::process::id());
        let err = update(&ws.0, &absent, None, &Updates::default()).unwrap_err();
        assert!(err.contains(&absent) && err.contains("introuvable"), "{err}");

        let err_nom = update(&ws.0, "../evil", None, &Updates::default()).unwrap_err();
        assert!(err_nom.starts_with("Nom d'agent invalide"), "{err_nom}");
    }

    #[test]
    fn agent_ambigu_exige_runner_et_l_explicite_tranche() {
        let ws = TempWs::new("ambigu");
        write_json_atomic(&claude_settings_path(&ws.0, "dual"), &json!({"env": {}})).unwrap();
        agents::create(
            &ws.0,
            &CreateArgs {
                name: "dual",
                prompt: "init agy",
                runner: Runner::Antigravity,
                model: None,
                copy_env_from: None,
                auth_mode: None,
                clone_from: None,
                provider: None,
            },
        )
        .unwrap();

        let err = update(&ws.0, "dual", None, &Updates::default()).unwrap_err();
        assert!(err.contains("claude") && err.contains("antigravity"), "{err}");

        let changes = update(
            &ws.0,
            "dual",
            Some(Runner::Antigravity),
            &Updates { prompt: Some("maj agy".into()), ..Default::default() },
        )
        .unwrap();
        assert!(changes.iter().any(|c| c.contains("Prompt")));
        assert_eq!(
            std::fs::read_to_string(antigravity_prompt_path(&ws.0, "dual")).unwrap(),
            "maj agy"
        );
    }

    #[test]
    fn mise_a_jour_claude_applique_prompt_modele_env_mcp_et_classe() {
        let ws = TempWs::new("claude");
        write_json_atomic(
            &ws.0.join(".mcp.json"),
            &json!({"mcpServers": {"srv_a": {"url": "http://127.0.0.1:4001/mcp"}, "srv_b": {"url": "http://127.0.0.1:4002/mcp"}}}),
        )
        .unwrap();
        write_json_atomic(
            &claude_settings_path(&ws.0, "alice"),
            &json!({
                "env": {"ANTHROPIC_MODEL": "ancien"},
                "template": "coder",
                "runner": "claude",
            }),
        )
        .unwrap();

        let mut env = Map::new();
        env.insert("CLE_TEST".into(), json!("secret_val"));
        let changes = update(
            &ws.0,
            "alice",
            Some(Runner::Claude),
            &Updates {
                model: Some("nouveau".into()),
                mcp_servers: Some(vec!["srv_a".into()]),
                env: Some(env),
                prompt: Some("Nouvelle persona".into()),
                mode: None,
                class: Some("  coder  ".into()),
                auth_mode: None,
                provider: None,
                file: None,
            },
        )
        .unwrap();

        assert!(changes.iter().any(|c| c == "Prompt mis à jour"), "{changes:?}");
        assert!(changes.iter().any(|c| c == "Modèle : ancien → nouveau"), "{changes:?}");
        assert!(changes.iter().any(|c| c == "Env 'CLE_TEST' → ***"), "{changes:?}");
        assert!(changes.iter().all(|c| !c.contains("secret_val")), "{changes:?}");
        assert!(changes.iter().any(|c| c == "Serveurs MCP → [srv_a]"), "{changes:?}");
        assert!(changes.iter().any(|c| c == "class -> coder"), "{changes:?}");

        assert_eq!(
            std::fs::read_to_string(claude_prompt_path(&ws.0, "alice")).unwrap(),
            "Nouvelle persona"
        );
        let saved = read_json(&claude_settings_path(&ws.0, "alice")).unwrap();
        assert_eq!(saved["env"]["ANTHROPIC_MODEL"], "nouveau");
        assert_eq!(saved["env"]["CLE_TEST"], "secret_val");
        assert_eq!(saved["template"], "coder");
        assert_eq!(saved["class"], "coder");
        let mcp = read_json(&claude_mcp_path(&ws.0, "alice")).unwrap();
        assert!(mcp["mcpServers"].get("srv_a").is_some());
        assert!(mcp["mcpServers"].get("srv_b").is_none());
    }

    #[test]
    fn mise_a_jour_antigravity_gere_mcp_classe_et_cas_vide() {
        let ws = TempWs::new("agy");
        agents::create(
            &ws.0,
            &CreateArgs {
                name: "nova",
                prompt: "init",
                runner: Runner::Antigravity,
                model: Some("m1"),
                copy_env_from: None,
                auth_mode: None,
                clone_from: None,
                provider: None,
            },
        )
        .unwrap();

        let vide = update(&ws.0, "nova", Some(Runner::Antigravity), &Updates::default()).unwrap();
        assert_eq!(vide, ["Aucune modification demandée."]);

        let changes = update(
            &ws.0,
            "nova",
            Some(Runner::Antigravity),
            &Updates {
                model: Some("m2".into()),
                mcp_servers: Some(vec!["srv".into()]),
                class: Some("trading".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(changes.iter().any(|c| c.contains("m1 → m2")), "{changes:?}");
        assert!(changes.iter().any(|c| c.contains("mcpServers ignoré")), "{changes:?}");
        assert!(changes.iter().any(|c| c == "class -> trading"), "{changes:?}");
        assert_eq!(class_of(&ws.0, "nova", Runner::Antigravity).as_deref(), Some("trading"));

        // `auto` et chaîne blanche retirent la classe sans toucher au reste.
        let cleared = update(
            &ws.0,
            "nova",
            Some(Runner::Antigravity),
            &Updates { class: Some("AUTO".into()), ..Default::default() },
        )
        .unwrap();
        assert_eq!(cleared, ["class -> none"]);
        assert_eq!(class_of(&ws.0, "nova", Runner::Antigravity), None);

        let cleared_blank = update(
            &ws.0,
            "nova",
            Some(Runner::Antigravity),
            &Updates { class: Some("   ".into()), ..Default::default() },
        )
        .unwrap();
        assert_eq!(cleared_blank, ["class -> none"]);
    }

    #[test]
    fn classe_inconnue_est_refusee_sans_perdre_la_classe_existante() {
        let ws = TempWs::new("classe-inconnue");
        write_json_atomic(
            &claude_settings_path(&ws.0, "bob"),
            &json!({"env": {}, "class": "coder"}),
        )
        .unwrap();

        let err = update(
            &ws.0,
            "bob",
            Some(Runner::Claude),
            &Updates { class: Some("sorcier".into()), ..Default::default() },
        )
        .unwrap_err();
        assert!(err.contains("classe d'agent inconnue 'sorcier'"), "{err}");
        assert!(err.contains("coder"), "{err}");
        assert_eq!(class_of(&ws.0, "bob", Runner::Claude).as_deref(), Some("coder"));
    }
}
