//! Tests unitaires des agents Antigravity (CRUD, secrets, lookup, inventaire).

use crate::agents::paths::antigravity_native_skill_path;
use crate::agents::{self, CreateArgs, Runner, Updates};
use serde_json::{Map, json};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

static SEQ: AtomicU32 = AtomicU32::new(0);

struct TempWs(PathBuf);

impl TempWs {
    fn new(tag: &str) -> Self {
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("swarm-agy-ut-{tag}-{}-{n}", std::process::id()));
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
fn create_read_update_delete_roundtrip() {
    let ws = TempWs::new("crud");
    let created = agents::create(
        &ws.0,
        &CreateArgs {
            name: "nova",
            prompt: "Tu es Nova.",
            runner: Runner::Antigravity,
            model: Some("gemini-4-neon-medium"),
            copy_env_from: None,
            auth_mode: None,
            clone_from: None,
            provider: None,
        },
    )
    .unwrap();
    assert!(created.prompt_path.is_file());
    assert!(created.config_path.is_file());
    assert!(agents::exists_for(&ws.0, "nova", Runner::Antigravity));
    assert_eq!(agents::peek_runner(&ws.0, "nova"), Some(Runner::Antigravity));

    let listed = agents::list(&ws.0);
    let info = listed.iter().find(|a| a.name == "nova").expect("nova listé");
    assert_eq!(info.runner, Runner::Antigravity);
    assert_eq!(info.model, "gemini-4-neon-medium");

    // Mise à jour modèle + env secret + prompt.
    let mut env = Map::new();
    env.insert("GEMINI_API_KEY".into(), json!("secret-api-key-99999"));
    let changes = agents::update(
        &ws.0,
        "nova",
        Some(Runner::Antigravity),
        &Updates {
            model: Some("gemini-4-neon-high".into()),
            env: Some(env),
            prompt: Some("Tu es Nova v2.".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(changes.iter().any(|c| c.contains("gemini-4-neon-high")));

    // Secrets masqués à la lecture.
    let files = agents::get_configs(&ws.0, "nova", Some(Runner::Antigravity)).unwrap();
    let settings = &files.iter().find(|(k, _)| k == "settings.json").unwrap().1;
    assert!(settings.contains("gemini-4-neon-high"));
    assert!(!settings.contains("secret-api-key-99999"));

    // Réécriture fichier invalide refusée, fichier non supporté refusé.
    let bad_json = agents::update(
        &ws.0,
        "nova",
        Some(Runner::Antigravity),
        &Updates { file: Some(("settings.json".into(), "{invalide".into())), ..Default::default() },
    );
    assert!(bad_json.is_err());
    let bad_file = agents::update(
        &ws.0,
        "nova",
        Some(Runner::Antigravity),
        &Updates { file: Some((".mcp.json".into(), "{}".into())), ..Default::default() },
    );
    assert!(bad_file.is_err());

    // Suppression propre.
    let del = super::delete::delete(&ws.0, "nova");
    assert_eq!(del.files.len(), 2);
    assert!(del.errors.is_empty());
    assert!(!agents::exists_for(&ws.0, "nova", Runner::Antigravity));
}

#[test]
fn skill_md_syncs_native_skill_with_frontmatter_and_cleans_on_delete() {
    let ws = TempWs::new("skill");
    agents::create(
        &ws.0,
        &CreateArgs {
            name: "my_bot",
            prompt: "Tu es MyBot.",
            runner: Runner::Antigravity,
            model: Some("gemini-4-carbon-low"),
            copy_env_from: None,
            auth_mode: None,
            clone_from: None,
            provider: None,
        },
    )
    .unwrap();

    // Pas de skill.md par défaut dans get_configs.
    let before = agents::get_configs(&ws.0, "my_bot", Some(Runner::Antigravity)).unwrap();
    assert!(before.iter().all(|(k, _)| k != "skill.md"));

    // Écriture de skill.md sans frontmatter -> préfixe YAML généré automatiquement.
    agents::update(
        &ws.0,
        "my_bot",
        Some(Runner::Antigravity),
        &Updates {
            file: Some(("skill.md".into(), "Toujours signer [OK].".into())),
            ..Default::default()
        },
    )
    .unwrap();
    let native = antigravity_native_skill_path(&ws.0, "my_bot");
    assert!(native.is_file());
    let native_text = std::fs::read_to_string(&native).unwrap();
    assert!(native_text.starts_with("---\nname: my-bot\n"));
    assert!(native_text.contains("Toujours signer [OK]."));

    let after = agents::get_configs(&ws.0, "my_bot", Some(Runner::Antigravity)).unwrap();
    assert_eq!(
        after.iter().find(|(k, _)| k == "skill.md").map(|(_, c)| c.as_str()),
        Some("Toujours signer [OK].")
    );

    // Suppression supprime aussi skill.md + SKILL.md natif.
    let del = super::delete::delete(&ws.0, "my_bot");
    assert_eq!(del.files.len(), 3);
    assert!(del.errors.is_empty());
    assert!(!native.exists());
    assert!(!agents::profile_dir(&ws.0, "my_bot").exists());
}

#[test]
fn copy_env_from_supports_agent_name_and_rejects_parent_dir() {
    let ws = TempWs::new("copyagent");
    agents::create(
        &ws.0,
        &CreateArgs {
            name: "src_agy",
            prompt: "Source",
            runner: Runner::Antigravity,
            model: Some("gemini-4-carbon-low"),
            copy_env_from: None,
            auth_mode: None,
            clone_from: None,
            provider: None,
        },
    )
    .unwrap();
    agents::update(
        &ws.0,
        "src_agy",
        Some(Runner::Antigravity),
        &Updates {
            file: Some(("skill.md".into(), "---\nname: custom\ndescription: d\n---\nBody".into())),
            ..Default::default()
        },
    )
    .unwrap();
    let created = agents::create(
        &ws.0,
        &CreateArgs {
            name: "dst_agy",
            prompt: "Dest",
            runner: Runner::Antigravity,
            model: None,
            copy_env_from: Some("src_agy"),
            auth_mode: None,
            clone_from: None,
            provider: None,
        },
    )
    .unwrap();
    let raw = std::fs::read_to_string(&created.config_path).unwrap();
    assert!(raw.contains("\"model\": \"gemini-4-carbon-low\""));
    assert!(agents::antigravity_skill_path(&ws.0, "dst_agy").is_file());
    assert!(antigravity_native_skill_path(&ws.0, "dst_agy").is_file());

    let traversal = agents::create(
        &ws.0,
        &CreateArgs {
            name: "bad_agy",
            prompt: "Bad",
            runner: Runner::Antigravity,
            model: None,
            copy_env_from: Some("../outside.json"),
            auth_mode: None,
            clone_from: None,
            provider: None,
        },
    );
    assert!(traversal.is_err());
}

#[test]
fn copy_env_from_copies_env_and_rejects_missing_source() {
    let ws = TempWs::new("copyenv");
    std::fs::write(
        ws.0.join("src_settings.json"),
        r#"{"env":{"GEMINI_API_KEY":"k1","CUSTOM":"v1"}}"#,
    )
    .unwrap();
    let created = agents::create(
        &ws.0,
        &CreateArgs {
            name: "cloned",
            prompt: "p",
            runner: Runner::Antigravity,
            model: None,
            copy_env_from: Some("src_settings.json"),
            auth_mode: None,
            clone_from: None,
            provider: None,
        },
    )
    .unwrap();
    // Lu via le chemin rendu par create : l'emplacement (profil dédié ou
    // historique) ne doit pas être épinglé par le test.
    let raw = std::fs::read_to_string(&created.config_path).unwrap();
    assert!(raw.contains("\"CUSTOM\": \"v1\""));

    let err = agents::create(
        &ws.0,
        &CreateArgs {
            name: "fail",
            prompt: "p",
            runner: Runner::Antigravity,
            model: None,
            copy_env_from: Some("absent.json"),
            auth_mode: None,
            clone_from: None,
            provider: None,
        },
    );
    assert!(err.is_err());
}

#[test]
fn resolve_detects_ambiguity_between_claude_and_antigravity() {
    let ws = TempWs::new("ambig");
    std::fs::create_dir_all(ws.0.join(".claude")).unwrap();
    std::fs::write(ws.0.join(".claude/settings_dual.json"), r#"{"env":{}}"#).unwrap();
    agents::create(
        &ws.0,
        &CreateArgs {
            name: "dual",
            prompt: "p",
            runner: Runner::Antigravity,
            model: None,
            copy_env_from: None,
            auth_mode: None,
            clone_from: None,
            provider: None,
        },
    )
    .unwrap();

    let err = agents::resolve(&ws.0, "dual", None).unwrap_err();
    assert!(err.contains("claude") && err.contains("antigravity"), "{err}");
    assert_eq!(agents::resolve(&ws.0, "dual", Some(Runner::Antigravity)), Ok(Runner::Antigravity));
}
