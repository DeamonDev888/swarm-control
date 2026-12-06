//! Le serveur MCP propre à un agent résident.

use super::ctx::Ctx;
use super::mcp;
use litemcp::http::{BoundServer, ServerHandle};
use litemcp::prelude::ServerBuilder;
use std::sync::Arc;

/// Construit et lie le serveur de l'agent : nom `swarm-<agent>`, annoncé dans le registre
/// LiteMCP, sur `listen` (`host:port`) ou, sans, sur `SWARM_AGENT_PORT` s'il est défini
/// (`127.0.0.1:<port>`, `0` = port éphémère attribué par l'OS — override du harnais e2e,
/// pour qu'aucun serveur ne se dispute la tranche fixe), sinon sur le premier port libre de
/// 23080..=23099 (repli éphémère si la tranche est pleine).
pub fn bind(ctx: &Arc<Ctx>, listen: Option<&str>) -> Result<(BoundServer, ServerHandle), String> {
    let token = crate::server::token();
    let exposed = listen.and_then(|addr| addr.rsplit_once(':').map(|(host, _)| host));
    crate::server::check_exposure(exposed.unwrap_or("127.0.0.1"), token.as_deref())?;
    let builder = ServerBuilder::new(&ctx.name(), env!("CARGO_PKG_VERSION"))
        // Un tour dure des minutes ; `ask` borne lui-même son attente.
        .no_tool_timeout()
        // Une ligne par requête MCP reçue (`--debug`, PLAN §4.2).
        .on_call(|event| crate::debug!("mcp ← {} {}", event.method, event.name.unwrap_or("-")))
        .announce();
    let builder = crate::server::guard(builder, token.as_deref());
    let builder = mcp::register(builder, Arc::clone(ctx));
    let bound = match listen {
        Some(addr) => builder.bind(addr),
        None => match env_listen()? {
            Some(addr) => builder.bind(&addr),
            None => builder.bind_default(),
        },
    }
    .map_err(|e| format!("écoute impossible pour l'agent '{}': {e}", ctx.agent))?;
    let handle = bound.handle();
    Ok((bound, handle))
}

/// Adresse d'écoute demandée par `SWARM_AGENT_PORT` (override du harnais e2e, l'équivalent
/// de `--port 0` pour l'instance) : `127.0.0.1:<port>`, `0` = port éphémère. Absente ou
/// vide = pas d'override ; valeur non numérique = erreur claire, jamais un silence.
fn env_listen() -> Result<Option<String>, String> {
    match std::env::var("SWARM_AGENT_PORT") {
        Ok(raw) if !raw.is_empty() => {
            let port: u16 = raw.parse().map_err(|_| {
                format!("SWARM_AGENT_PORT : nombre 0-65535 attendu (reçu « {raw} »)")
            })?;
            Ok(Some(format!("127.0.0.1:{port}")))
        }
        _ => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::{bind, env_listen};
    use crate::agents::Runner;
    use crate::peers;
    use crate::residents::ctx::Ctx;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::Duration;

    static SEQ: AtomicU32 = AtomicU32::new(0);

    struct TempWs(PathBuf);

    impl TempWs {
        fn new(tag: &str) -> Self {
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let dir =
                std::env::temp_dir().join(format!("swarm-ressrv-{tag}-{}-{n}", std::process::id()));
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

    fn ctx(ws: &TempWs, agent: &str) -> Arc<Ctx> {
        Arc::new(Ctx::new(agent, Runner::Claude, ws.0.clone(), "inst-srv".into()))
    }

    #[test]
    fn bind_sur_loopback_ephemere_enregistre_les_outils_du_resident() {
        let ws = TempWs::new("tools");
        let ctx = ctx(&ws, "alice");
        let (bound, handle) = bind(&ctx, Some("127.0.0.1:0")).expect("écoute locale réussie");
        let addr = bound.local_addr().unwrap();
        assert!(addr.ip().is_loopback());
        assert_ne!(addr.port(), 0);

        let srv = std::thread::spawn(move || {
            let _ = bound.serve();
        });
        let listed =
            peers::list_tools(&format!("http://{addr}/mcp"), Duration::from_secs(5)).unwrap();
        handle.shutdown();
        let _ = srv.join();

        let noms: Vec<&str> =
            listed["tools"].as_array().unwrap().iter().filter_map(|t| t["name"].as_str()).collect();
        for attendu in ["ask", "status", "stop", "history", "session", "logs", "config", "reload"] {
            assert!(noms.contains(&attendu), "outil '{attendu}' absent de {noms:?}");
        }
        for interdit in ["memory_store", "memory_search", "memory_forget"] {
            assert!(
                !noms.contains(&interdit),
                "outil mémoire par défaut '{interdit}' ne doit plus être exposé : {noms:?}"
            );
        }
    }

    #[test]
    fn bind_refuse_une_ecoute_exposee_sans_jeton() {
        if crate::server::token().is_some() {
            return;
        }
        let ws = TempWs::new("expose");
        let ctx = ctx(&ws, "bob");
        let err = match bind(&ctx, Some("0.0.0.0:0")) {
            Ok((_, h)) => {
                h.shutdown();
                if crate::server::token().is_some() {
                    return;
                }
                panic!("l'écoute exposée sans jeton aurait dû être refusée");
            }
            Err(e) => e,
        };
        assert!(err.contains("refusée"), "{err}");
    }

    #[test]
    fn bind_avec_adresse_invalide_nomme_l_agent() {
        let ws = TempWs::new("invalide");
        let ctx = ctx(&ws, "carol");
        let err = match bind(&ctx, Some("127.0.0.1:pas-un-port")) {
            Ok((_, h)) => {
                h.shutdown();
                panic!("l'adresse invalide aurait dû échouer");
            }
            Err(e) => e,
        };
        assert!(err.contains("écoute impossible") && err.contains("carol"), "{err}");
    }

    #[test]
    fn env_listen_lit_swarm_agent_port_sans_echouer_quand_absente() {
        match std::env::var("SWARM_AGENT_PORT") {
            Ok(raw) if !raw.is_empty() => match raw.parse::<u16>() {
                Ok(p) => assert_eq!(env_listen(), Ok(Some(format!("127.0.0.1:{p}")))),
                Err(_) => assert!(env_listen().is_err()),
            },
            _ => assert_eq!(env_listen(), Ok(None)),
        }
    }

    #[test]
    fn bind_sans_adresse_ecoute_sur_loopback() {
        if let Ok(raw) = std::env::var("SWARM_AGENT_PORT") {
            if !raw.is_empty() && raw.parse::<u16>().is_err() {
                return;
            }
        }
        let ws = TempWs::new("default");
        let ctx = ctx(&ws, "dana");
        let (bound, handle) = bind(&ctx, None).expect("écoute par défaut réussie");
        let addr = bound.local_addr().unwrap();
        assert!(addr.ip().is_loopback(), "{addr}");
        handle.shutdown();
        drop(bound);
    }
}
