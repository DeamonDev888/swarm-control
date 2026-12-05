//! Runner Hermes : `hermes [-p profil] chat --query-file - -Q --yolo …`.
//!
//! Le prompt passe par stdin (aucun souci de guillemets ni de longueur) ; un Hermes plus ancien
//! sans `--query-file` (détecté une fois via `chat --help`) reçoit le prompt en `-q`.
//! L'identifiant de session sort sur stderr (`session_id: …`).

mod args;
mod command;
mod hints;
mod outcome;
mod session_id;

use super::{RunRequest, RunResult};
use crate::registry::LiveRun;
use crate::{binaries, config, process};
use litemcp::cancel::CancelToken;
use std::sync::{Arc, OnceLock};

pub fn run(
    req: &RunRequest,
    live: &Arc<LiveRun>,
    resume: Option<&str>,
    cancel: Option<&CancelToken>,
) -> RunResult {
    let timeout = config::default_timeout();
    let query_file = query_file_supported();
    if !query_file && req.prompt.len() > args::MAX_ARG_PROMPT {
        return RunResult::err(format!(
            "PROMPT_TOO_LONG: ce Hermes n'a pas --query-file et le prompt ({} octets) dépasse la limite d'un argument ({}). Mets Hermes à jour.",
            req.prompt.len(),
            args::MAX_ARG_PROMPT
        ));
    }
    let args = args::build(req, resume, query_file);
    // Une ligne par commande lancée, secrets masqués (l'environnement n'est pas imprimé).
    crate::debug!("commande {}", crate::debug::command_line(&binaries::hermes_binary(), &args));
    let cmd = command::build(req, &args);
    let stdin = query_file.then_some(req.prompt.as_str());
    match process::run(cmd, stdin, live, timeout, cancel) {
        Ok(output) => outcome::from_output(req, &output, timeout, resume),
        Err(e) => RunResult::err(format!(
            "SPAWN_ERROR: {e} (binaire: {}). Définis HERMES_BIN si Hermes est ailleurs.",
            binaries::hermes_binary().display()
        )),
    }
}

/// Le Hermes installé accepte-t-il `chat --query-file` ? Sondé une fois (`chat --help`).
fn query_file_supported() -> bool {
    static SUPPORTED: OnceLock<bool> = OnceLock::new();
    *SUPPORTED.get_or_init(|| {
        let mut cmd = process::command(&binaries::hermes_binary());
        cmd.args(["chat", "--help"])
            .env("HERMES_HOME", config::native_hermes_home())
            .env("TERM", "dumb");
        match cmd.output() {
            Ok(out) => {
                let help = format!(
                    "{}{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                );
                // Repli sur `-q` seulement si l'aide liste explicitement `--query` sans
                // `--query-file` (Hermes <= 0.19) ; aide absente ou muette : comportement nominal.
                !(help.contains("--query") && !help.contains("--query-file"))
            }
            // Binaire introuvable : on garde le comportement historique, l'erreur de lancement
            // sera celle de `process::run`.
            Err(_) => true,
        }
    })
}
