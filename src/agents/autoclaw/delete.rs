//! Suppression d'un agent autoclaw : définition, persona et moteur headless (identifiants
//! chiffrés, sessions). Le dossier du profil AutoClaw (`~/AutoClaw-profils/<nom>`) est
//! **conservé** : il porte la connexion du compte — `autoclaw_profile {action:"purge"}` le
//! supprime explicitement.

use crate::agents::Deleted;
use crate::agents::paths::autoclaw_profile_dir;
use std::io::ErrorKind;
use std::path::Path;

pub fn delete(ws: &Path, name: &str) -> Deleted {
    let mut out = Deleted { files: Vec::new(), errors: Vec::new() };
    let dir = autoclaw_profile_dir(ws, name);
    match std::fs::remove_dir_all(&dir) {
        Ok(()) => out.files.push(dir.display().to_string()),
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => out.errors.push(format!("{}: {e}", dir.display())),
    }
    if let Some(parent) = dir.parent() {
        let _ = std::fs::remove_dir(parent);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::delete;
    use crate::agents::{CreateArgs, Runner, autoclaw_settings_path};
    use std::path::PathBuf;

    #[test]
    fn la_suppression_retire_la_definition_et_le_moteur() {
        let ws: PathBuf =
            std::env::temp_dir().join(format!("swarm-autoclaw-delete-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&ws);
        crate::agents::create(
            &ws,
            &CreateArgs {
                name: "jetable",
                prompt: "x",
                runner: Runner::Autoclaw,
                model: None,
                copy_env_from: None,
                auth_mode: None,
                clone_from: None,
                provider: None,
            },
        )
        .unwrap();
        let deleted = delete(&ws, "jetable");
        assert!(deleted.errors.is_empty(), "{:?}", deleted.errors);
        assert!(!autoclaw_settings_path(&ws, "jetable").exists());
        assert!(!ws.join("agents").join("jetable").exists(), "profil dédié vide retiré");
        // Déjà absent : rien à signaler.
        assert!(delete(&ws, "jetable").files.is_empty());
        let _ = std::fs::remove_dir_all(&ws);
    }
}
