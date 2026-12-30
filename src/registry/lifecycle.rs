//! Étapes de vie d'un run : démarrage du process, session, fin.
//!
//! Seuls les agents nommés sont écrits sur disque (fichier d'état de l'agent).

use super::{LiveRun, Outcome, Status, disk};
use crate::process;
use crate::store::now_ms;
use serde_json::json;

impl LiveRun {
    /// Un nouveau process (premier lancement ou retente) démarre.
    pub fn set_pid(&self, pid: u32) {
        let start = process::start_of(pid);
        self.write_disk(|run| {
            *run = json!({
                "runId": self.run_id,
                "pid": pid,
                "status": "running",
                "exitCode": null,
                "ts": now_ms(),
            });
            // Sans elle, une autre instance ne saurait pas distinguer ce process d'un autre
            // qui aurait repris son PID.
            if let Some(start) = start {
                run["pidStart"] = json!(start);
            }
        });
        // Après le disque : qui lit ce PID ici doit pouvoir retrouver le run depuis une
        // autre instance.
        self.state().pid = Some(pid);
    }

    /// Comme [`set_pid`](Self::set_pid), sans rien écrire sur disque : pour les runs de
    /// service (compilation d'agent), qui ne décrivent pas un tour de l'agent.
    pub fn set_pid_quiet(&self, pid: u32) {
        self.state().pid = Some(pid);
    }

    pub fn set_session(&self, session_id: &str) {
        self.state().session_id = Some(session_id.to_string());
    }

    pub fn finish(&self, status: Status, exit_code: Option<i32>, outcome: Outcome) {
        {
            let mut s = self.state();
            s.status = status;
            s.exit_code = exit_code;
            s.finished_at = Some(now_ms());
            s.outcome = Some(outcome);
        }
        self.write_disk(|run| {
            run["status"] = json!(status.disk_str());
            run["exitCode"] = json!(exit_code);
            run["lastOutputAt"] = json!(now_ms());
        });
        self.release_lease();
    }

    /// Comme [`finish`](Self::finish), sans rien écrire sur disque : la fin d'un run de
    /// service (compilation d'agent) ne doit pas devenir le `lastRun` de l'agent.
    pub fn finish_quiet(&self, status: Status, exit_code: Option<i32>, outcome: Outcome) {
        let mut s = self.state();
        s.status = status;
        s.exit_code = exit_code;
        s.finished_at = Some(now_ms());
        s.outcome = Some(outcome);
    }

    /// Modifie `lastRun` dans le fichier d'état de l'agent.
    fn write_disk(&self, edit: impl FnOnce(&mut serde_json::Value)) {
        if let Some(agent) = &self.agent {
            disk::record(&self.workspace, &self.runner, agent, edit);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::owners;
    use crate::registry::{LiveRun, Outcome, Status};
    use crate::state;
    use crate::store::now_ms;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    static SEQ: AtomicU32 = AtomicU32::new(0);

    struct TempWs(PathBuf);

    impl TempWs {
        fn new(tag: &str) -> Self {
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir()
                .join(format!("swarm-lifecycle-{tag}-{}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            TempWs(dir)
        }
    }

    impl Drop for TempWs {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn nom(prefix: &str) -> String {
        format!("ut-lc-{prefix}-{}-{}", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed))
    }

    #[test]
    fn set_pid_ecrit_sur_disque_pour_un_agent_nomme_pas_pour_un_anonyme() {
        let ws = TempWs::new("pid");
        let agent = nom("pid");
        let nomme = LiveRun::new("run-1".into(), "claude", Some(&agent), &ws.0, 100);
        nomme.set_pid(1234);

        assert_eq!(nomme.snapshot().pid, Some(1234));
        let doc = state::read(&ws.0, "claude", &agent);
        assert_eq!(doc["lastRun"]["runId"], "run-1");
        assert_eq!(doc["lastRun"]["pid"], 1234);
        assert_eq!(doc["lastRun"]["status"], "running");
        assert!(doc["lastRun"]["exitCode"].is_null());
        assert!(doc["lastRun"]["ts"].as_u64().is_some());

        nomme.set_pid(std::process::id());
        let doc = state::read(&ws.0, "claude", &agent);
        assert_eq!(
            doc["lastRun"]["pidStart"].as_str().map(String::from),
            crate::process::start_of(std::process::id()),
            "le PID est écrit avec l'heure de démarrage de son process"
        );

        let ws_anon = TempWs::new("pid-anon");
        let anonyme = LiveRun::new("run-2".into(), "claude", None, &ws_anon.0, 100);
        anonyme.set_pid(5678);
        assert_eq!(anonyme.snapshot().pid, Some(5678));
        assert!(!state::dir(&ws_anon.0).exists());
    }

    #[test]
    fn set_pid_quiet_met_a_jour_la_memoire_sans_ecrire_sur_disque() {
        let ws = TempWs::new("pid-quiet");
        let agent = nom("quiet");
        let run = LiveRun::new("build-1".into(), "build", Some(&agent), &ws.0, 100);
        run.set_pid_quiet(9999);

        assert_eq!(run.snapshot().pid, Some(9999));
        assert!(!state::dir(&ws.0).exists(), "aucun fichier d'état écrit en mode quiet");
    }

    #[test]
    fn set_session_enregistre_la_session_en_memoire() {
        let ws = TempWs::new("session");
        let run = LiveRun::new("run-s".into(), "claude", None, &ws.0, 10);
        assert_eq!(run.snapshot().session_id, None);
        run.set_session("sess-abc");
        assert_eq!(run.snapshot().session_id.as_deref(), Some("sess-abc"));
    }

    #[test]
    fn finish_clot_memoire_disque_et_libere_le_bail() {
        let ws = TempWs::new("finish");
        let agent = nom("fin");
        let bail = owners::acquire(&ws.0, "claude", &agent, "run-f").unwrap();
        let run = LiveRun::new("run-f".into(), "claude", Some(&agent), &ws.0, now_ms());
        run.attach_lease(Some(bail));
        run.set_pid(2222);

        run.finish(
            Status::Killed,
            None,
            Outcome { result: "partiel".into(), error: Some("interrompu".into()) },
        );

        let snap = run.snapshot();
        assert_eq!(snap.status, Status::Killed);
        assert_eq!(snap.exit_code, None);
        assert!(run.finished_at().is_some());
        let outcome = snap.outcome.expect("outcome présent");
        assert_eq!(outcome.result, "partiel");
        assert_eq!(outcome.error.as_deref(), Some("interrompu"));

        let doc = state::read(&ws.0, "claude", &agent);
        assert_eq!(doc["lastRun"]["status"], "failed", "killed s'écrit failed sur disque");
        assert!(doc["lastRun"]["exitCode"].is_null());
        assert!(doc["lastRun"]["lastOutputAt"].as_u64().is_some());
        assert_eq!(owners::holder_of(&ws.0, "claude", &agent), None, "bail libéré");
    }

    #[test]
    fn finish_quiet_clot_uniquement_en_memoire_sans_toucher_disque_ni_bail() {
        let ws = TempWs::new("finish-quiet");
        let agent = nom("fq");
        let bail = owners::acquire(&ws.0, "claude", &agent, "run-fq").unwrap();
        let run = LiveRun::new("build-fq".into(), "build", Some(&agent), &ws.0, 50);
        run.attach_lease(Some(bail));
        run.set_pid_quiet(3333);

        run.finish_quiet(Status::Done, Some(0), Outcome { result: "compilé".into(), error: None });

        let snap = run.snapshot();
        assert_eq!(snap.status, Status::Done);
        assert_eq!(snap.exit_code, Some(0));
        assert!(run.finished_at().is_some());
        assert_eq!(snap.outcome.unwrap().result, "compilé");
        assert!(!state::dir(&ws.0).exists(), "finish_quiet n'écrit pas lastRun");
        assert!(owners::holder_of(&ws.0, "claude", &agent).is_some(), "bail non libéré par quiet");
        run.release_lease();
    }
}
