//! Interface du CLI Grokbot installé.
//!
//! Le paquet npm `grokbot` attend `ask <prompt> --json` et n'a ni reprise de session, ni
//! `--mcp-config`, `--mode` ou `--json-schema`. Il ignore les options inconnues, affiche
//! son aide et sort en code 0 : appelé avec `-p`, cette aide passerait pour la réponse de
//! l'agent. L'aide du programme dit donc quelle interface employer.

use crate::process;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant, SystemTime};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialect {
    /// `-p <prompt> --output-format json [--resume …]`.
    Headless,
    /// `ask <prompt> --json` (paquet npm `grokbot`) : chaque tour est indépendant.
    Ask,
}

const HELP_TIMEOUT: Duration = Duration::from_secs(10);

/// Interface de `binary`, relue seulement si le fichier change.
pub fn of(binary: &Path) -> Dialect {
    type Cache = Mutex<HashMap<PathBuf, (Option<SystemTime>, Dialect)>>;
    static CACHE: OnceLock<Cache> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    let modified = std::fs::metadata(binary).and_then(|m| m.modified()).ok();
    if let Some((seen, dialect)) = cache.lock().unwrap_or_else(PoisonError::into_inner).get(binary)
        && *seen == modified
    {
        return *dialect;
    }
    // Aide illisible (délai, lancement impossible) : rien n'est retenu, le run dira l'erreur.
    let Some(help) = help_text(binary) else {
        return Dialect::Headless;
    };
    let dialect = from_help(&help);
    cache
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(binary.to_path_buf(), (modified, dialect));
    dialect
}

fn from_help(help: &str) -> Dialect {
    if help.lines().any(|l| l.trim_start().starts_with("ask <prompt>")) {
        Dialect::Ask
    } else {
        Dialect::Headless
    }
}

fn help_text(binary: &Path) -> Option<String> {
    let mut child = process::command(binary)
        .arg("--help")
        .env("SWARM_RUNNER", "grokbot")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = std::io::Read::read_to_end(
            &mut std::io::Read::take(&mut stdout, 256 * 1024),
            &mut bytes,
        );
        let _ = tx.send(bytes);
    });
    let deadline = Instant::now() + HELP_TIMEOUT;
    let bytes = rx.recv_timeout(HELP_TIMEOUT).ok();
    while bytes.is_some() && Instant::now() < deadline {
        match child.try_wait() {
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            _ => return bytes.map(|b| String::from_utf8_lossy(&b).into_owned()),
        }
    }
    process::kill_tree(child.id());
    let _ = child.kill();
    let _ = child.wait();
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn help_tells_the_interface() {
        let npm = "Usage:\n  grokbot <command> [options]\n\nCore Commands:\n  ask <prompt>             Query Grok\n";
        assert_eq!(from_help(npm), Dialect::Ask);
        assert_eq!(from_help("Usage: grokbot -p <prompt> --output-format json"), Dialect::Headless);
        assert_eq!(from_help(""), Dialect::Headless);
    }

    #[test]
    fn missing_binary_keeps_the_documented_interface() {
        assert_eq!(of(Path::new("/nulle/part/grokbot-absent")), Dialect::Headless);
    }
}
