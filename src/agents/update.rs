//! Modification d'un agent : aiguillage vers le runner.

use super::runner::Runner;
use super::{antigravity, claude, hermes, lookup};
use serde_json::{Map, Value};
use std::path::Path;

#[derive(Default)]
pub struct Updates {
    pub model: Option<String>,
    pub mcp_servers: Option<Vec<String>>,
    pub env: Option<Map<String, Value>>,
    pub prompt: Option<String>,
    pub class: Option<String>,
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
    let mut changes = Vec::new();
    match runner {
        Runner::Claude => claude::update::apply(ws, name, up, &mut changes)?,
        Runner::Hermes => hermes::update::apply(ws, name, up, &mut changes)?,
        Runner::Antigravity => antigravity::update::apply(ws, name, up, &mut changes)?,
    }
    if let Some(raw_cls) = up.class.as_deref() {
        let trimmed = raw_cls.trim();
        let target_cls = if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("auto") {
            None
        } else if let Some(&valid) = super::logo::CLASSES.iter().find(|&&c| c == trimmed) {
            Some(valid)
        } else {
            return Err(format!(
                "classe d'agent inconnue '{trimmed}' (attendu : {} ou 'auto')",
                super::logo::CLASSES.join(", ")
            ));
        };
        super::templates::set_class(ws, name, runner, target_cls)?;
        changes.push(format!("class -> {}", target_cls.unwrap_or("none")));
    }
    if changes.is_empty() {
        changes.push("Aucune modification demandée.".into());
    }
    Ok(changes)
}
