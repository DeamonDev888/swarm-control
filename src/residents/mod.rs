//! Agents **résidents** : un agent chargé en mémoire dans ce process.
//!
//! Un agent résident a :
//! - son **serveur MCP** propre (`mcp/` : `ask`, `status`, `stop`), annoncé dans le
//!   registre LiteMCP sous `swarm-<agent>` ;
//! - une **file** de demandes (`inbox.rs`) et **un fil de travail** (`worker.rs`) qui
//!   exécute les tours l'un après l'autre : une session n'est jamais reprise deux fois ;
//! - un **bail d'hébergement** (`owners`) : un seul process héberge un agent.
//!
//! En option (mode agent), un **pont HTTP** (`bridge/`) met ses demandes dans la même
//! file, dans un dialecte choisi (`--bridge-dialect` : `discord` par défaut, `whatsapp`,
//! `raw`) ; `/send` peut répondre `202 {turnId}` (envoi asynchrone), l'issue étant lisible
//! par `GET /turn/<turnId>`, et la file est plafonnée (`429`).
//!
//! Rien d'autre n'est gardé en RAM : la conversation reste dans la session du CLI
//! (`--resume`), relancé une fois par tour.
//!
//! Une **tâche planifiée** ([`Schedule`], PLAN §4.4) peut tourner à côté : celle de la ligne de
//! commande (`--every`, passée à [`start`] / [`start_on`]) prime sur le `schedule` de la
//! définition de l'agent ; ses tours vont dans la même file, marqués `from: "schedule"`.

mod activity;
mod bridge;
mod control;
mod ctx;
mod host;
mod inbox;
mod info;
mod mcp;
mod reset;
mod schedule;
mod server;
mod start;
mod status;
mod stop;
mod table;
pub(crate) mod turn;
mod waiting;
mod worker;

pub use bridge::Dialect;
pub use bridge::open as open_bridge;
pub(crate) use bridge::request_dialect;
pub use ctx::Ctx;
pub use schedule::Schedule;
pub use start::{start, start_on};
pub use stop::stop;

use crate::agents::Runner;
use std::sync::Arc;

/// Contexte d'un agent hébergé **par ce process** (TUI, outils internes).
pub fn ctx_of(agent: &str, runner: Runner) -> Option<Arc<Ctx>> {
    table::find(agent, Some(runner)).first().map(|host| Arc::clone(host.ctx()))
}

/// Rafraîchit le bail d'hébergement de tous les agents résidents actifs dans ce process.
pub(crate) fn heartbeat() {
    table::heartbeat_all();
}

#[cfg(test)]
mod tests {
    use super::ctx::Ctx;
    use super::host::AgentHost;
    use super::{ctx_of, table};
    use crate::agents::Runner;
    use litemcp::prelude::ServerBuilder;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};

    static SEQ: AtomicU32 = AtomicU32::new(0);

    struct GardeHote {
        runner: Runner,
        agent: String,
        ws: PathBuf,
    }

    impl GardeHote {
        fn inserer(runner: Runner, tag: &str) -> (Self, Arc<Ctx>) {
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let agent = format!("ut-res-{tag}-{}-{n}", std::process::id());
            let ws =
                std::env::temp_dir().join(format!("swarm-resmod-{tag}-{}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&ws);
            let ctx = Arc::new(Ctx::new(&agent, runner, ws.clone(), "inst-test".into()));
            let lie = ServerBuilder::new(&ctx.name(), "0.1.0").bind("127.0.0.1:0").unwrap();
            let handle = lie.handle();
            drop(lie);
            let worker = std::thread::Builder::new().spawn(|| {}).unwrap();
            table::insert(Arc::new(AgentHost::new(Arc::clone(&ctx), handle, worker)));
            (GardeHote { runner, agent, ws }, ctx)
        }
    }

    impl Drop for GardeHote {
        fn drop(&mut self) {
            if let Some(host) = table::remove(self.runner, &self.agent) {
                host.shutdown();
            }
            let _ = std::fs::remove_dir_all(&self.ws);
        }
    }

    #[test]
    fn ctx_of_retourne_none_quand_l_agent_n_est_pas_heberge() {
        let absent = format!("ut-absent-{}", std::process::id());
        assert!(ctx_of(&absent, Runner::Claude).is_none());
        assert!(ctx_of(&absent, Runner::Hermes).is_none());
    }

    #[test]
    fn ctx_of_distingue_agent_et_runner_puis_disparait_au_retrait() {
        let (garde_claude, ctx_claude) = GardeHote::inserer(Runner::Claude, "multi");
        let (_garde_hermes, ctx_hermes) = GardeHote::inserer(Runner::Hermes, "autre");

        let trouve_claude =
            ctx_of(&garde_claude.agent, Runner::Claude).expect("hôte Claude trouvé");
        assert!(Arc::ptr_eq(&trouve_claude, &ctx_claude));
        assert!(ctx_of(&garde_claude.agent, Runner::Hermes).is_none());
        assert!(ctx_of(&garde_claude.agent, Runner::Antigravity).is_none());

        let trouve_hermes = ctx_of(&ctx_hermes.agent, Runner::Hermes).expect("hôte Hermes trouvé");
        assert_eq!(trouve_hermes.instance, "inst-test");

        if let Some(host) = table::remove(Runner::Claude, &garde_claude.agent) {
            host.shutdown();
        }
        assert!(ctx_of(&garde_claude.agent, Runner::Claude).is_none());
    }
}
