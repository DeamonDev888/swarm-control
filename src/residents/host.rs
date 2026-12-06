//! Un agent résident hébergé : son contexte, son serveur, son fil de travail.

use super::ctx::Ctx;
use super::info::HostInfo;
use crate::owners::Lease;
use litemcp::http::ServerHandle;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Attente maximale de la fin du fil de travail à l'arrêt.
const JOIN_GRACE: Duration = Duration::from_secs(10);

pub struct AgentHost {
    ctx: Arc<Ctx>,
    server: ServerHandle,
    worker: Mutex<Option<JoinHandle<()>>>,
    lease: Mutex<Option<Arc<Lease>>>,
}

impl AgentHost {
    pub fn new(ctx: Arc<Ctx>, server: ServerHandle, worker: JoinHandle<()>) -> Self {
        AgentHost { ctx, server, worker: Mutex::new(Some(worker)), lease: Mutex::new(None) }
    }

    pub fn attach_lease(&self, lease: Arc<Lease>) {
        *self.lease.lock().unwrap_or_else(|e| e.into_inner()) = Some(lease);
    }

    pub fn touch_lease(&self) {
        let lease = self.lease.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(l) = lease {
            l.touch();
        }
    }

    pub fn ctx(&self) -> &Arc<Ctx> {
        &self.ctx
    }

    pub fn info(&self) -> HostInfo {
        HostInfo {
            agent: self.ctx.agent.clone(),
            runner: self.ctx.runner.as_str().to_string(),
            name: self.ctx.name(),
            url: self.ctx.url().unwrap_or_default().to_string(),
            instance: self.ctx.instance.clone(),
        }
    }

    /// Arrête l'agent : tour en cours tué, file vidée, serveur fermé (annonce retirée),
    /// bail d'hébergement libéré par la fin du fil de travail.
    pub fn shutdown(&self) {
        self.ctx.begin_stop();
        self.server.shutdown();
        let _dropped_lease = self.lease.lock().unwrap_or_else(|e| e.into_inner()).take();
        let worker = self.worker.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(handle) = worker {
            let deadline = Instant::now() + JOIN_GRACE;
            while !handle.is_finished() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(20));
            }
            if handle.is_finished() {
                let _ = handle.join();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::AgentHost;
    use crate::agents::Runner;
    use crate::residents::ctx::Ctx;
    use litemcp::prelude::ServerBuilder;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::time::{Duration, Instant};

    static SEQ: AtomicU32 = AtomicU32::new(0);

    fn temp_ws(tag: &str) -> PathBuf {
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!("swarm-host-{tag}-{}-{n}", std::process::id()))
    }

    #[test]
    fn info_reflete_le_contexte_et_l_url_une_fois_definie() {
        let ws = temp_ws("info");
        let ctx = Arc::new(Ctx::new("alice", Runner::Hermes, ws, "inst-42".into()));
        let bound = ServerBuilder::new(&ctx.name(), "0.1.0").bind("127.0.0.1:0").unwrap();
        let handle = bound.handle();
        drop(bound);
        let worker = std::thread::spawn(|| {});
        let host = AgentHost::new(Arc::clone(&ctx), handle, worker);

        assert!(Arc::ptr_eq(host.ctx(), &ctx));
        let avant = host.info();
        assert_eq!(avant.agent, "alice");
        assert_eq!(avant.runner, "hermes");
        assert_eq!(avant.name, "swarm-alice");
        assert_eq!(avant.url, "");
        assert_eq!(avant.instance, "inst-42");

        ctx.set_url("http://127.0.0.1:23081/mcp".into());
        assert_eq!(host.info().url, "http://127.0.0.1:23081/mcp");
        host.shutdown();
    }

    #[test]
    fn shutdown_demande_l_arret_ferme_le_serveur_et_joint_le_worker() {
        let ws = temp_ws("stop");
        let ctx = Arc::new(Ctx::new("bob", Runner::Claude, ws, "inst-stop".into()));
        let bound = ServerBuilder::new(&ctx.name(), "0.1.0").bind("127.0.0.1:0").unwrap();
        let handle = bound.handle();
        let srv_fini = Arc::new(AtomicBool::new(false));
        let srv_flag = Arc::clone(&srv_fini);
        let srv_thread = std::thread::spawn(move || {
            let _ = bound.serve();
            srv_flag.store(true, Ordering::SeqCst);
        });

        let worker_ctx = Arc::clone(&ctx);
        let worker_fini = Arc::new(AtomicBool::new(false));
        let worker_flag = Arc::clone(&worker_fini);
        let worker = std::thread::spawn(move || {
            while !worker_ctx.stopping() {
                std::thread::sleep(Duration::from_millis(5));
            }
            worker_flag.store(true, Ordering::SeqCst);
        });

        let host = AgentHost::new(Arc::clone(&ctx), handle, worker);
        host.shutdown();

        assert!(ctx.stopping());
        assert!(worker_fini.load(Ordering::SeqCst), "le fil de travail doit être joint");
        assert!(
            host.worker.lock().unwrap_or_else(|e| e.into_inner()).is_none(),
            "le handle worker est consommé"
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        while !srv_fini.load(Ordering::SeqCst) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(srv_fini.load(Ordering::SeqCst), "le serveur doit s'arrêter après shutdown");
        let _ = srv_thread.join();
    }

    #[test]
    fn shutdown_est_idempotent() {
        let ws = temp_ws("idem");
        let ctx = Arc::new(Ctx::new("carol", Runner::Claude, ws, "inst-idem".into()));
        let bound = ServerBuilder::new(&ctx.name(), "0.1.0").bind("127.0.0.1:0").unwrap();
        let handle = bound.handle();
        drop(bound);
        let worker = std::thread::spawn(|| {});
        let deadline = Instant::now() + Duration::from_secs(5);
        while !worker.is_finished() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }

        let host = AgentHost::new(Arc::clone(&ctx), handle, worker);
        host.shutdown();
        host.shutdown();
        assert!(ctx.stopping());
    }
}
