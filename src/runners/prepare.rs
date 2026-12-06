//! Validation d'une demande et réservation du run.

use super::{RunRequest, RunResult};
use crate::agents::{self, validate_name};
use crate::registry::{self, LiveRun};
use std::sync::Arc;

/// Réserve le run dans le registre, puis rafraîchit les pairs dans la config MCP
/// de l'agent (jamais bloquant). Les erreurs d'agent (nom, existence,
/// occupé) sont rendues ici, avant tout lancement.
#[allow(clippy::result_large_err)]
pub fn prepare(req: &RunRequest) -> Result<Arc<LiveRun>, RunResult> {
    // Même relecture que pour un tour de résident : chaque tour voit le `.env` à jour.
    crate::config::reload_env();
    if req.prompt.trim().is_empty() {
        return Err(RunResult::err("INVALID_PROMPT: prompt vide."));
    }
    if let Some(name) = &req.agent {
        validate_name(name).map_err(|e| RunResult::err(format!("INVALID_AGENT_NAME: {e}")))?;
        if req.generic.is_none() {
            check_exists(req, name)?;
        }
    }
    let live = registry::begin(req.runner_name(), req.agent.as_deref(), &req.workspace)
        .map_err(RunResult::err)?;
    // Tout tour (worker résident, `ask` local, `run_agent`) prépare son run ici :
    // c'est le point où les pairs vivants entrent dans la config MCP, après la
    // réservation (une fois par tour, pas à chaque essai du bail). Un échec de
    // refresh ne fait jamais échouer le tour (doc de `agents::peers`).
    if req.generic.is_none() {
        if let Some(name) = &req.agent {
            if let Err(e) = agents::peers::refresh(&req.workspace, req.runner, name) {
                crate::debug!("run {name} ({}): refresh des pairs ignoré · {e}", req.runner_name());
            }
        }
    }
    Ok(live)
}

#[allow(clippy::result_large_err)]
fn check_exists(req: &RunRequest, name: &str) -> Result<(), RunResult> {
    if agents::exists_for(&req.workspace, name, req.runner) {
        return Ok(());
    }
    let hint = match agents::peek_runner(&req.workspace, name) {
        Some(other) => format!(
            " L'agent existe côté {} : relance avec runner:\"{}\".",
            other.as_str(),
            other.as_str()
        ),
        None => " (create_agent d'abord)".to_string(),
    };
    Err(RunResult::err(format!(
        "INVALID_AGENT: agent '{name}' introuvable pour le runner {}.{hint}",
        req.runner.as_str()
    )))
}

#[cfg(test)]
mod tests {
    use super::prepare;
    use crate::agents::Runner;
    use crate::agents::{antigravity_settings_path, claude_settings_path};
    use crate::registry::{Outcome, Status};
    use crate::runners::RunRequest;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU32, Ordering};

    static SEQ: AtomicU32 = AtomicU32::new(0);

    fn ws() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "swarm-prepare-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn nom() -> String {
        format!("ut-prep-{}-{}", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed))
    }

    fn demande(ws: &Path, runner: Runner, agent: Option<&str>, prompt: &str) -> RunRequest {
        RunRequest {
            runner,
            generic: None,
            prompt: prompt.into(),
            agent: agent.map(String::from),
            session_id: None,
            auto_resume: false,
            model: None,
            provider: None,
            cwd: None,
            workspace: ws.to_path_buf(),
        }
    }

    fn poser(path: &Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "{}").unwrap();
    }

    fn erreur(req: &RunRequest) -> String {
        match prepare(req) {
            Ok(_) => panic!("la demande aurait dû être refusée"),
            Err(r) => r.error.unwrap_or_default(),
        }
    }

    #[test]
    fn un_prompt_vide_ou_blanc_est_refuse_avant_toute_reservation() {
        let ws = ws();
        for prompt in ["", "   ", "\n\t"] {
            let err = erreur(&demande(&ws, Runner::Claude, None, prompt));
            assert!(err.starts_with("INVALID_PROMPT"), "{prompt:?} : {err}");
        }
        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn un_nom_d_agent_invalide_est_refuse() {
        let ws = ws();
        for mauvais in ["", "..", "a/b", "../evasion"] {
            let err = erreur(&demande(&ws, Runner::Claude, Some(mauvais), "x"));
            assert!(err.starts_with("INVALID_AGENT_NAME"), "{mauvais:?} : {err}");
        }
        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn un_agent_inconnu_conseille_create_agent() {
        let ws = ws();
        let nom = nom();
        let err = erreur(&demande(&ws, Runner::Claude, Some(&nom), "x"));
        assert!(err.starts_with("INVALID_AGENT:") && err.contains("create_agent d'abord"), "{err}");
        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn un_agent_d_un_autre_runner_indique_le_bon_runner() {
        let ws = ws();
        let nom = nom();
        poser(&antigravity_settings_path(&ws, &nom));
        let err = erreur(&demande(&ws, Runner::Claude, Some(&nom), "x"));
        assert!(
            err.contains("existe côté antigravity") && err.contains("runner:\"antigravity\""),
            "{err}"
        );
        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn un_run_valide_est_reserve_puis_un_second_sur_le_meme_agent_est_refuse() {
        let ws = ws();
        let nom = nom();
        poser(&claude_settings_path(&ws, &nom));
        let live = prepare(&demande(&ws, Runner::Claude, Some(&nom), "premier"))
            .unwrap_or_else(|_| panic!("run non réservé"));
        let err = erreur(&demande(&ws, Runner::Claude, Some(&nom), "second"));
        assert!(err.contains("AGENT_BUSY"), "{err}");
        live.finish(Status::Done, None, Outcome { result: String::new(), error: None });
        // Libéré : un nouveau run est possible.
        let encore = prepare(&demande(&ws, Runner::Claude, Some(&nom), "troisième"))
            .unwrap_or_else(|_| panic!("agent non libéré"));
        encore.finish(Status::Done, None, Outcome { result: String::new(), error: None });
        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn un_tour_jetable_sans_agent_n_exige_aucune_definition() {
        let ws = ws();
        let live = prepare(&demande(&ws, Runner::Claude, None, "jetable"))
            .unwrap_or_else(|_| panic!("run non réservé"));
        live.finish(Status::Done, None, Outcome { result: String::new(), error: None });
        let _ = std::fs::remove_dir_all(&ws);
    }
}
