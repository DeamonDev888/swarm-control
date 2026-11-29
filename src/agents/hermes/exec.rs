//! Exécution d'une commande courte avec délai dur.

use std::io::Read;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Lance `cmd` et renvoie `(succès, stdout+stderr)`. Ne bloque jamais plus de `timeout`.
pub fn run_with_timeout(mut cmd: Command, timeout: Duration) -> Result<(bool, String), String> {
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("lancement impossible: {e}"))?;
    let out = drain(child.stdout.take());
    let err = drain(child.stderr.take());
    let status = wait(&mut child, timeout)?;
    let text = format!("{}{}", out.join().unwrap_or_default(), err.join().unwrap_or_default());
    match status {
        Some(s) => Ok((s.success(), text)),
        None => Err(format!("délai dépassé ({}s)", timeout.as_secs())),
    }
}

fn drain<R: Read + Send + 'static>(stream: Option<R>) -> JoinHandle<String> {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut s) = stream {
            let _ = s.read_to_end(&mut bytes);
        }
        String::from_utf8_lossy(&bytes).into_owned()
    })
}

/// `None` si le délai est dépassé (le process est alors tué).
fn wait(child: &mut Child, timeout: Duration) -> Result<Option<ExitStatus>, String> {
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(Some(status)),
            Ok(None) if start.elapsed() < timeout => std::thread::sleep(Duration::from_millis(50)),
            Ok(None) => {
                crate::process::kill_tree(child.id());
                let _ = child.kill();
                let _ = child.wait();
                return Ok(None);
            }
            Err(e) => return Err(e.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::run_with_timeout;
    use std::path::Path;
    use std::process::Command;
    use std::time::{Duration, Instant};

    fn shell_cmd(win_script: &str, unix_script: &str) -> Command {
        if cfg!(windows) {
            let mut cmd = crate::process::command(Path::new("cmd"));
            cmd.args(["/C", win_script]);
            cmd
        } else {
            let mut cmd = crate::process::command(Path::new("sh"));
            cmd.args(["-c", unix_script]);
            cmd
        }
    }

    #[test]
    fn capture_stdout_stderr_et_code_succes() {
        let cmd = shell_cmd("echo salut && echo alerte 1>&2", "echo salut; echo alerte >&2");
        let (ok, output) = run_with_timeout(cmd, Duration::from_secs(10)).unwrap();
        assert!(ok);
        assert!(output.contains("salut"), "{output}");
        assert!(output.contains("alerte"), "{output}");
    }

    #[test]
    fn code_non_nul_renvoie_false_avec_sortie() {
        let cmd = shell_cmd("echo echec && exit /B 4", "echo echec; exit 4");
        let (ok, output) = run_with_timeout(cmd, Duration::from_secs(10)).unwrap();
        assert!(!ok);
        assert!(output.contains("echec"), "{output}");
    }

    #[test]
    fn binaire_inexistant_renvoie_erreur_lancement() {
        let cmd = crate::process::command(Path::new("binaire-introuvable-swarm-exec-test"));
        let err = run_with_timeout(cmd, Duration::from_secs(5)).unwrap_err();
        assert!(err.starts_with("lancement impossible:"), "{err}");
    }

    #[test]
    fn depassement_delai_tue_le_processus_et_renvoie_erreur() {
        let cmd = if cfg!(windows) {
            let mut c = crate::process::command(Path::new("powershell"));
            c.args(["-NoProfile", "-NonInteractive", "-Command", "Start-Sleep -Seconds 10"]);
            c
        } else {
            shell_cmd("", "sleep 10")
        };
        let started = Instant::now();
        let err = run_with_timeout(cmd, Duration::from_millis(200)).unwrap_err();
        assert!(err.contains("délai dépassé (0s)"), "{err}");
        assert!(started.elapsed() < Duration::from_secs(8), "l'arrêt a traîné");
    }
}
