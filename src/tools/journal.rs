//! Journal des tours lancés par l'instance (`run_agent`, `run_agent {tasks}`).
//!
//! Un tour d'agent **nommé** exécuté ici est écrit dans `bridge/history/`, comme le ferait
//! son résident : `from` = cette instance, `queuedMs` = 0 (pas de file). Un tour jetable
//! (sans nom) n'a pas de journal ; un tour transmis au résident est journalisé par lui.

use crate::history;
use crate::owners;
use crate::runners::{RunRequest, RunResult};
use std::time::Duration;

/// Écrit le tour `req` → `result` dans le journal de l'agent (sans effet si l'agent est anonyme).
pub fn record(req: &RunRequest, result: &RunResult, elapsed: Duration) {
    let Some(agent) = req.agent.as_deref() else {
        return;
    };
    history::record(
        &req.workspace,
        req.runner_name(),
        agent,
        history::Entry {
            from: Some(owners::instance_name()),
            prompt: req.prompt.clone(),
            reply: result.result.clone(),
            error: result.error.clone(),
            session_id: result.session_id.clone(),
            duration_ms: u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX),
            ..Default::default()
        },
    );
}

#[cfg(test)]
mod tests {
    use super::record;
    use crate::agents::Runner;
    use crate::history;
    use crate::runners::{RunRequest, RunResult};
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    fn demande(ws: &Path, agent: Option<&str>) -> RunRequest {
        RunRequest {
            runner: Runner::Claude,
            generic: None,
            prompt: "bonjour".into(),
            agent: agent.map(String::from),
            session_id: None,
            auto_resume: true,
            model: None,
            provider: None,
            cwd: None,
            workspace: ws.to_path_buf(),
        }
    }

    fn ws(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "swarm-journal-{tag}-{}-{}",
            std::process::id(),
            crate::store::now_ms()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn un_tour_d_agent_nomme_est_journalise_avec_sa_reponse_et_sa_session() {
        let ws = ws("nomme");
        let result = RunResult {
            result: "salut".into(),
            session_id: Some("sess-1".into()),
            ..Default::default()
        };
        record(&demande(&ws, Some("alice")), &result, Duration::from_millis(42));
        let tours = history::read(&ws, "claude", "alice", 10, None).unwrap();
        assert_eq!(tours.len(), 1);
        let tour = &tours[0];
        assert_eq!((tour.prompt.as_str(), tour.reply.as_str()), ("bonjour", "salut"));
        assert_eq!(tour.session_id.as_deref(), Some("sess-1"));
        assert_eq!(tour.duration_ms, 42);
        assert!(
            tour.from.as_deref().is_some_and(|f| f.starts_with("swarm-control")),
            "{:?}",
            tour.from
        );
        assert!(tour.ok());
        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn un_echec_est_journalise_avec_son_erreur() {
        let ws = ws("echec");
        record(&demande(&ws, Some("bob")), &RunResult::err("runner absent"), Duration::ZERO);
        let tours = history::read(&ws, "claude", "bob", 10, None).unwrap();
        assert_eq!(tours[0].error.as_deref(), Some("runner absent"));
        assert!(!tours[0].ok());
        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn un_tour_jetable_n_ecrit_aucun_journal() {
        let ws = ws("jetable");
        record(&demande(&ws, None), &RunResult::default(), Duration::ZERO);
        assert!(!ws.join("bridge").join("history").exists());
        let _ = std::fs::remove_dir_all(&ws);
    }
}
