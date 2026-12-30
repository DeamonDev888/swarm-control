//! Définition d'un agent autoclaw (`<ws>/agents/<nom>/.autoclaw/settings.json`) et sélection
//! de modèle du moteur headless (`<données>/.zcode/v2/provider_config.json`).
//!
//! `settings.json` ne porte aucun secret : `profile` (profil AutoClaw lié), `model`, `mode`,
//! `provider`, `class`, `template`. Le modèle est un identifiant du catalogue **du moteur**
//! (`GLM-5.3`, `GLM-5.3-Flash`…), pas celui de la fenêtre AutoClaw.

use crate::agents::{
    autoclaw_data_dir, autoclaw_prompt_path, autoclaw_secret_path, autoclaw_settings_path,
};
use crate::store::{read_existing, read_json, write_json_atomic};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// Mode de permission par défaut d'un tour (`yolo`, comme `zcode --prompt`).
pub const DEFAULT_MODE: &str = "yolo";

/// Sélection de modèle du moteur (`defaultModelSelection` de `provider_config.json`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    pub provider_id: String,
    pub model_id: String,
}

/// Identifiant de fournisseur du catalogue du moteur : `zai` → `account:zai-individual-coding-plan`,
/// `bigmodel` → `account:bigmodel-individual-coding-plan` ; un identifiant complet
/// (`account:…`) est pris tel quel.
pub fn provider_id(provider: &str) -> String {
    match provider.trim() {
        "zai" => "account:zai-individual-coding-plan".into(),
        "bigmodel" => "account:bigmodel-individual-coding-plan".into(),
        other => other.to_string(),
    }
}

fn provider_config_path(data_dir: &Path) -> PathBuf {
    data_dir.join(".zcode").join("v2").join("provider_config.json")
}

/// Document `provider_config.json` minimal attendu par le moteur.
fn empty_provider_config() -> Value {
    json!({
        "schemaVersion": 1,
        "config": {
            "providerConfigRules": { "providerRules": [] },
            "modelConfigRules": { "providerModelRules": [], "manualProviderModelRules": [] }
        }
    })
}

/// Sélection de modèle enregistrée pour ce dossier de données, si le document est valide.
pub fn read_selection(data_dir: &Path) -> Option<Selection> {
    let doc = read_json(&provider_config_path(data_dir))?;
    let sel = doc.get("config")?.get("defaultModelSelection")?;
    Some(Selection {
        provider_id: sel.get("providerId")?.as_str()?.to_string(),
        model_id: sel.get("modelId")?.as_str()?.to_string(),
    })
}

/// Écrit (ou remplace) la sélection de modèle, sans toucher au reste du document.
pub fn write_selection(data_dir: &Path, selection: Selection) -> Result<(), String> {
    let path = provider_config_path(data_dir);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut doc = read_existing(&path)?.unwrap_or_else(empty_provider_config);
    if !doc.get("config").is_some_and(Value::is_object) {
        doc = empty_provider_config();
    }
    doc["config"]["defaultModelSelection"] = json!({
        "providerId": selection.provider_id,
        "modelId": selection.model_id,
    });
    write_json_atomic(&path, &doc).map_err(|e| e.to_string())
}

/// Efface la sélection de modèle (le moteur choisit lui-même).
pub fn clear_selection(data_dir: &Path) -> Result<(), String> {
    let path = provider_config_path(data_dir);
    let Some(mut doc) = read_json(&path) else {
        return Ok(());
    };
    if let Some(config) = doc.get_mut("config").and_then(Value::as_object_mut) {
        config.remove("defaultModelSelection");
    }
    write_json_atomic(&path, &doc).map_err(|e| e.to_string())
}

/// Applique le modèle (et le fournisseur) d'un agent à son dossier de données du moteur.
pub fn apply_model(
    ws: &Path,
    name: &str,
    model: Option<&str>,
    provider: Option<&str>,
) -> Result<(), String> {
    let data_dir = autoclaw_data_dir(ws, name);
    let Some(model) = model else {
        return clear_selection(&data_dir);
    };
    let current = read_selection(&data_dir);
    let provider_id = provider
        .filter(|p| !p.trim().is_empty())
        .map(provider_id)
        .or_else(|| current.as_ref().map(|s| s.provider_id.clone()))
        .unwrap_or_else(|| provider_id("zai"));
    write_selection(&data_dir, Selection { provider_id, model_id: model.to_string() })
}

/// Définition de l'agent écrite à la création.
pub fn definition(
    ws: &Path,
    name: &str,
    model: Option<&str>,
    provider: Option<&str>,
    mode: &str,
) -> Value {
    let mut settings = json!({
        "agent": name,
        "runner": "autoclaw",
        "profile": name,
        "mode": mode,
        "prompt": autoclaw_prompt_path(ws, name).display().to_string(),
        "dataDir": autoclaw_data_dir(ws, name).display().to_string(),
    });
    if let Some(m) = model {
        settings["model"] = json!(m);
    }
    if let Some(p) = provider {
        settings["provider"] = json!(p);
    }
    settings
}

/// Chemins des fichiers d'un agent (définition, persona, données, secret).
pub struct Files {
    pub settings: PathBuf,
    pub prompt: PathBuf,
    pub data_dir: PathBuf,
    pub secret: PathBuf,
}

pub fn files(ws: &Path, name: &str) -> Files {
    Files {
        settings: autoclaw_settings_path(ws, name),
        prompt: autoclaw_prompt_path(ws, name),
        data_dir: autoclaw_data_dir(ws, name),
        secret: autoclaw_secret_path(ws, name),
    }
}

#[cfg(test)]
mod tests {
    use super::{apply_model, clear_selection, provider_id, read_selection, write_selection};
    use crate::agents::Runner;

    #[test]
    fn la_selection_de_modele_est_ecrite_dans_provider_config() {
        let dir = std::env::temp_dir().join(format!("swarm-autoclaw-sel-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(read_selection(&dir).is_none());
        write_selection(
            &dir,
            super::Selection {
                provider_id: provider_id("bigmodel"),
                model_id: "GLM-5.3-Flash".into(),
            },
        )
        .unwrap();
        assert_eq!(
            read_selection(&dir),
            Some(super::Selection {
                provider_id: "account:bigmodel-individual-coding-plan".into(),
                model_id: "GLM-5.3-Flash".into()
            })
        );
        let doc =
            crate::store::read_json(&dir.join(".zcode").join("v2").join("provider_config.json"))
                .unwrap();
        assert_eq!(doc["schemaVersion"], 1, "le document reste complet pour le moteur");
        clear_selection(&dir).unwrap();
        assert!(read_selection(&dir).is_none());
        assert_eq!(provider_id("account:x"), "account:x");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn le_modele_d_un_agent_s_applique_a_son_dossier_de_donnees() {
        let ws = std::env::temp_dir().join(format!("swarm-autoclaw-apply-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&ws);
        let name = "ut-applique";
        assert_eq!(Runner::Autoclaw.as_str(), "autoclaw");
        apply_model(&ws, name, Some("GLM-5.3"), Some("bigmodel")).unwrap();
        assert_eq!(
            read_selection(&crate::agents::autoclaw_data_dir(&ws, name)).map(|s| s.model_id),
            Some("GLM-5.3".into())
        );
        // Sans modèle : sélection effacée, sans erreur.
        apply_model(&ws, name, None, None).unwrap();
        assert!(read_selection(&crate::agents::autoclaw_data_dir(&ws, name)).is_none());
        let _ = std::fs::remove_dir_all(&ws);
    }
}
