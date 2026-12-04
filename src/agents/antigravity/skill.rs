//! Synchronisation du skill `.md` vers la découverte native d'Antigravity (`SKILL.md`).

use crate::agents::files::io;
use crate::agents::paths::{antigravity_native_skill_path, antigravity_skill_slug, profile_dir};
use std::io::ErrorKind;
use std::path::Path;

/// Synchronise `skill.md` vers `<ws>/agents/<nom>/.agents/skills/<slug>/SKILL.md`
/// avec un frontmatter YAML valide pour la découverte progressive par `agy`.
pub fn sync_native_skill(ws: &Path, name: &str, raw_content: &str) -> Result<(), String> {
    let target = antigravity_native_skill_path(ws, name);
    if raw_content.trim().is_empty() {
        let _ = remove_native_skill(ws, name);
        return Ok(());
    }
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(io)?;
    }
    let rendered = format_skill_md(name, raw_content);
    std::fs::write(&target, rendered).map_err(io)
}

/// Supprime le `SKILL.md` natif et nettoie les dossiers vides sous `.agents`.
pub fn remove_native_skill(ws: &Path, name: &str) -> Vec<String> {
    let mut errors = Vec::new();
    let target = antigravity_native_skill_path(ws, name);
    match std::fs::remove_file(&target) {
        Ok(()) => {}
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => errors.push(format!("{}: {e}", target.display())),
    }
    let stop_at = profile_dir(ws, name);
    prune_empty_parents(target.parent(), &[ws, &stop_at]);
    errors
}

fn format_skill_md(name: &str, raw_content: &str) -> String {
    if raw_content.trim_start().starts_with("---") {
        return raw_content.to_string();
    }
    let slug = antigravity_skill_slug(name);
    format!(
        "---\nname: {slug}\ndescription: Skill dédié de l'agent Antigravity {name}.\n---\n\n{raw_content}"
    )
}

pub(crate) fn prune_empty_parents(start: Option<&Path>, stop_at: &[&Path]) {
    let mut cur = start;
    while let Some(dir) = cur {
        if stop_at.contains(&dir) {
            break;
        }
        if std::fs::remove_dir(dir).is_err() {
            break;
        }
        cur = dir.parent();
    }
}
