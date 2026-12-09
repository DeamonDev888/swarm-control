//! Suppression d'un agent : aiguillage vers le runner, puis oubli de la session et de l'état.

use super::runner::Runner;
use super::{antigravity, autoclaw, claude, executable, grokbot, hermes, lookup, opencode};
use crate::{owners, registry, sessions, state};
use std::io::ErrorKind;
use std::path::Path;

pub struct Deleted {
    pub files: Vec<String>,
    pub errors: Vec<String>,
}

pub fn delete(ws: &Path, name: &str, wanted: Option<Runner>) -> Result<Deleted, String> {
    let runner = lookup::resolve(ws, name, wanted)?;
    refuse_if_busy(ws, name, runner)?;
    let mut deleted = match runner {
        Runner::Claude => claude::delete::delete(ws, name),
        Runner::Hermes => hermes::delete::delete(name),
        Runner::Antigravity => antigravity::delete::delete(ws, name),
        Runner::Autoclaw => autoclaw::delete::delete(ws, name),
        Runner::Opencode => opencode::delete::delete(ws, name),
        Runner::Grokbot => grokbot::delete::delete(ws, name),
    };
    if !Runner::ALL.iter().any(|&r| r != runner && super::exists_for(ws, name, r)) {
        remove_local(ws, name, &mut deleted);
    }
    sessions::delete(ws, runner.as_str(), name);
    state::remove(ws, runner.as_str(), name);
    Ok(deleted)
}

/// Retire l'exécutable dédié et l'unit systemd, quel que soit le runner.
/// L'absence de l'un ou de l'autre n'est pas une erreur.
fn remove_local(ws: &Path, name: &str, deleted: &mut Deleted) {
    match executable::remove(ws, name) {
        Some(path) => deleted.files.push(path.display().to_string()),
        None => {
            let path = executable::path(ws, name);
            if path.exists() {
                deleted.errors.push(format!("{}: suppression impossible", path.display()));
            }
        }
    }
    let unit = executable::service_path(ws, name);
    match std::fs::remove_file(&unit) {
        Ok(()) => deleted.files.push(unit.display().to_string()),
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => deleted.errors.push(format!("{}: {e}", unit.display())),
    }
}

/// Refus si l'agent tourne (ici, ou dans une autre instance par son bail) ou s'il est résident.
fn refuse_if_busy(ws: &Path, name: &str, runner: Runner) -> Result<(), String> {
    let running_here = registry::find(name, Some(runner.as_str()))
        .is_some_and(|run| run.snapshot().status == registry::Status::Running);
    if running_here || owners::holder_of(ws, runner.as_str(), name).is_some() {
        return Err(format!("L'agent '{name}' a un run en cours : run_control(kill) d'abord."));
    }
    if owners::host_of(ws, runner.as_str(), name).is_some() {
        return Err(format!("L'agent '{name}' est résident : agent_resident(stop) d'abord."));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::delete;
    use crate::agents::Runner;
    use crate::agents::{claude_prompt_path, claude_settings_path};
    use crate::registry::{self, Outcome, Status};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU32, Ordering};

    static SEQ: AtomicU32 = AtomicU32::new(0);

    fn ws() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "swarm-delete-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn nom() -> String {
        format!("ut-del-{}-{}", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed))
    }

    fn definir(ws: &Path, name: &str) {
        for path in [claude_settings_path(ws, name), claude_prompt_path(ws, name)] {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "x").unwrap();
        }
    }

    #[test]
    fn un_agent_inconnu_est_une_erreur_claire() {
        let ws = ws();
        let nom = nom();
        let err = delete(&ws, &nom, None).err().expect("refusé");
        assert!(err.contains(&nom) && err.contains("introuvable"), "{err}");
        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn la_suppression_retire_la_definition_la_session_et_l_etat() {
        let ws = ws();
        let nom = nom();
        definir(&ws, &nom);
        crate::sessions::save(&ws, "claude", &nom, "sess-1").unwrap();
        assert_eq!(crate::sessions::get(&ws, "claude", &nom).as_deref(), Some("sess-1"));

        let deleted = delete(&ws, &nom, Some(Runner::Claude)).expect("supprimé");
        assert!(deleted.errors.is_empty(), "{:?}", deleted.errors);
        assert!(!claude_settings_path(&ws, &nom).exists());
        assert!(!claude_prompt_path(&ws, &nom).exists());
        assert_eq!(crate::sessions::get(&ws, "claude", &nom), None, "session oubliée");
        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn un_agent_qui_travaille_n_est_pas_supprime() {
        let ws = ws();
        let nom = nom();
        definir(&ws, &nom);
        let run = registry::begin("claude", Some(&nom), &ws).expect("run réservé");
        let err = delete(&ws, &nom, Some(Runner::Claude)).err().expect("refusé");
        assert!(err.contains("run en cours") && err.contains("run_control(kill)"), "{err}");
        assert!(claude_settings_path(&ws, &nom).exists(), "rien n'a été supprimé");
        run.finish(Status::Done, None, Outcome { result: String::new(), error: None });
        let _ = std::fs::remove_dir_all(&ws);
    }
}
