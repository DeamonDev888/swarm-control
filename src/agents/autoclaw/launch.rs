//! Lancer et arrêter la fenêtre AutoClaw d'un profil (`ZWORK_USER_DATA` → verrou d'instance
//! différent → une fenêtre, un compte, par profil). Même mécanisme que les lanceurs du
//! harnais multi-profils ; un dossier inexistant est créé au premier lancement.

use super::instances;
use crate::process::{self, Liveness};
use serde_json::{Value, json};
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

/// Attente de fermeture gracieuse avant d'arrêter force.
const GRACE: Duration = Duration::from_secs(5);

pub enum Launched {
    Started(u32),
    AlreadyRunning(u32),
}

/// Ouvre la fenêtre du profil `profile_dir` (dossier créé s'il manque). Le processus est
/// détaché : rien n'est attendu, sa fin n'est pas surveillée.
pub fn launch(binary: &Path, profile_dir: &Path) -> Result<Launched, String> {
    if let Some(running) = instances::of_profile(profile_dir) {
        return Ok(Launched::AlreadyRunning(running.pid));
    }
    if !binary.is_file() {
        return Err(format!(
            "AutoClaw introuvable ({}) — installe AutoClaw ou définis AUTOCLAW_BIN.",
            binary.display()
        ));
    }
    std::fs::create_dir_all(profile_dir).map_err(|e| format!("{}: {e}", profile_dir.display()))?;
    let mut cmd = process::command(binary);
    cmd.env("ZWORK_USER_DATA", profile_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let child = cmd.spawn().map_err(|e| format!("SPAWN_ERROR: {e} ({})", binary.display()))?;
    let pid = child.id();
    // `process::command` : sous Unix l'instance vit dans son propre groupe — jamais tuée
    // avec un run de swarm-control.
    Ok(Launched::Started(pid))
}

pub enum Stopped {
    NotRunning,
    Closed(u32),
    Killed(u32),
    StillRunning(u32),
}

/// Arrête l'instance du profil : fermeture gracieuse d'abord (la fenêtre peut se replier
/// dans la barre de tâches sans quitter), puis arrêt forcé si `force`.
pub fn stop(profile_dir: &Path, force: bool) -> Stopped {
    let Some(instance) = instances::of_profile(profile_dir) else {
        return Stopped::NotRunning;
    };
    let pid = instance.pid;
    // Pendant la grâce, le PID peut changer de main : on suit ce process-là, pas son numéro.
    let start = process::start_of(pid);
    let state = || process::liveness(pid, start.as_deref());
    graceful(pid);
    let deadline = Instant::now() + GRACE;
    while state() != Liveness::Dead && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(200));
    }
    match state() {
        Liveness::Dead => Stopped::Closed(pid),
        Liveness::Alive if force => {
            process::kill_tree(pid);
            Stopped::Killed(pid)
        }
        // État inconnu : ni annoncé fermé, ni tué.
        Liveness::Alive | Liveness::Unknown => Stopped::StillRunning(pid),
    }
}

/// Demande de fermeture des fenêtres du processus (WM_CLOSE sous Windows, SIGTERM sous Unix).
#[cfg(windows)]
fn graceful(pid: u32) {
    use std::process::Stdio;
    let _ = process::command(Path::new("taskkill"))
        .args(["/PID", &pid.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[cfg(not(windows))]
fn graceful(pid: u32) {
    use std::process::Stdio;
    let _ = process::command(Path::new("kill"))
        .args(["-TERM", "--", &pid.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

impl Stopped {
    pub fn to_json(&self) -> Value {
        match self {
            Stopped::NotRunning => json!({ "running": false, "stopped": false }),
            Stopped::Closed(pid) => {
                json!({ "running": false, "stopped": true, "pid": pid, "mode": "graceful" })
            }
            Stopped::Killed(pid) => {
                json!({ "running": false, "stopped": true, "pid": pid, "mode": "forced" })
            }
            Stopped::StillRunning(pid) => {
                json!({ "running": true, "stopped": false, "pid": pid, "hint": "relance avec force:true" })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Stopped, launch};
    use std::path::Path;

    #[test]
    fn lancer_sans_binaire_est_une_erreur_claire() {
        let dir =
            std::env::temp_dir().join(format!("swarm-autoclaw-lancement-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let err = match launch(Path::new("/nulle-part/AutoClaw2.exe"), &dir) {
            Err(e) => e,
            Ok(_) => panic!("un binaire absent doit échouer"),
        };
        assert!(err.contains("introuvable") && err.contains("AUTOCLAW_BIN"), "{err}");
        assert!(!dir.exists(), "rien n'est créé sans binaire");
    }

    #[test]
    fn les_issues_d_arret_sont_decrites() {
        assert_eq!(Stopped::NotRunning.to_json()["stopped"], false);
        assert_eq!(Stopped::Closed(7).to_json()["mode"], "graceful");
        assert_eq!(Stopped::Killed(7).to_json()["mode"], "forced");
        assert_eq!(Stopped::StillRunning(7).to_json()["running"], true);
    }
}
