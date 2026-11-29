//! Interruption : tuer le tour en cours, vider la file, arrêter l'agent.

use super::ctx::Ctx;
use crate::registry::{self, Status};
use std::sync::atomic::Ordering;

impl Ctx {
    /// Identifiant du tour en cours de ce résident, s'il y en a un.
    pub fn current_run_id(&self) -> Option<String> {
        self.current.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|c| c.run_id.clone())
    }

    /// Tue le tour en cours (arbre de processus). `true` s'il y en avait un.
    pub fn kill_current(&self) -> bool {
        let running = registry::find(&self.agent, Some(self.runner.as_str()))
            .filter(|run| run.snapshot().status == Status::Running);
        match running {
            Some(run) => {
                run.request_kill();
                true
            }
            None => false,
        }
    }

    /// Annule les tours en attente ; chaque appelant reçoit `reason`. Rend leur nombre.
    pub fn clear_queue(&self, reason: &str) -> usize {
        let pending = self.inbox.drain();
        let count = pending.len();
        for turn in pending {
            turn.fail(reason);
        }
        count
    }

    /// Première étape de l'arrêt : plus de nouvelle demande, file vidée avant de tuer le tour
    /// en cours (évite que le fil de travail ne dépile le suivant pendant l'arrêt).
    pub fn begin_stop(&self) {
        self.stopping.store(true, Ordering::SeqCst);
        self.clear_queue("STOPPED: l'agent a été arrêté.");
        self.kill_current();
        self.inbox.wake_all();
    }
}

#[cfg(test)]
mod tests {
    use super::Ctx;
    use crate::agents::Runner;
    use crate::residents::turn::Turn;
    use crate::runners::RunResult;
    use std::time::Duration;

    #[test]
    fn current_run_id_et_clear_queue_refletent_l_etat_du_resident() {
        let ws = std::env::temp_dir().join(format!("swarm-res-ctrl-{}", std::process::id()));
        let ctx = Ctx::new("alice", Runner::Claude, ws, "inst-1".into());
        assert_eq!(ctx.current_run_id(), None);

        ctx.begin_turn(None, "run-10");
        assert_eq!(ctx.current_run_id().as_deref(), Some("run-10"));

        let (turn, outcome) = Turn::new("en attente".into(), None, None);
        ctx.submit(turn).unwrap();
        assert_eq!(ctx.clear_queue("CANCELLED: test"), 1);
        let done = outcome.recv().expect("appelant notifié");
        assert_eq!(done.result.error.as_deref(), Some("CANCELLED: test"));

        ctx.end_turn(&RunResult::default(), Duration::from_millis(1));
        assert_eq!(ctx.current_run_id(), None);
    }
}
