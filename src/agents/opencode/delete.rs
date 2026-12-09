//! Suppression des fichiers d'un agent OpenCode.

use crate::agents::Deleted;
use crate::agents::paths::{
    opencode_mcp_path, opencode_prompt_path, opencode_settings_path, opencode_skill_path,
    profiles_root,
};
use std::io::ErrorKind;
use std::path::Path;

pub fn delete(ws: &Path, name: &str) -> Deleted {
    let mut out = Deleted { files: Vec::new(), errors: Vec::new() };
    let mcp = opencode_mcp_path(ws, name);
    let peers_trace = mcp.with_file_name(format!(".swarm-peers.{name}.json"));
    let paths = [
        opencode_prompt_path(ws, name),
        opencode_settings_path(ws, name),
        opencode_skill_path(ws, name),
        mcp,
        peers_trace,
    ];
    for path in &paths {
        match std::fs::remove_file(path) {
            Ok(()) => out.files.push(path.display().to_string()),
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => out.errors.push(format!("{}: {e}", path.display())),
        }
    }
    let root = profiles_root(ws);
    for path in &paths {
        prune_empty_parents(path.parent(), &[ws, &root]);
    }
    out
}

fn prune_empty_parents(start: Option<&Path>, stops: &[&Path]) {
    let mut cur = start;
    while let Some(dir) = cur {
        if stops.contains(&dir) {
            break;
        }
        if std::fs::remove_dir(dir).is_err() {
            break;
        }
        cur = dir.parent();
    }
}
