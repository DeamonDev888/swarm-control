//! Suppression d'un agent arena : retrait d'`arena.toml` (`arena swarm remove`, l'historique
//! de saison reste dans Postgres), puis du profil swarm-control.

use super::cli;
use crate::agents::Deleted;
use crate::agents::paths::{arena_profile_dir, arena_prompt_path, arena_settings_path};
use std::io::ErrorKind;
use std::path::Path;

pub fn delete(ws: &Path, name: &str) -> Deleted {
    let mut out = Deleted { files: Vec::new(), errors: Vec::new() };
    if let Err(e) = cli::run_json(&["remove", name]) {
        out.errors.push(e);
    }
    for path in [arena_prompt_path(ws, name), arena_settings_path(ws, name)] {
        match std::fs::remove_file(&path) {
            Ok(()) => out.files.push(path.display().to_string()),
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => out.errors.push(format!("{}: {e}", path.display())),
        }
    }
    let dir = arena_profile_dir(ws, name);
    let _ = std::fs::remove_dir(&dir);
    if let Some(parent) = dir.parent() {
        let _ = std::fs::remove_dir(parent);
    }
    out
}
