//! Démarrage du serveur.

use super::args::Options;
use crate::{agents, config, instance, registry, residents, server};
use std::path::Path;
use std::process::ExitCode;

pub fn start(options: Options) -> ExitCode {
    // Le dialecte du pont (`--bridge-dialect`) est process-wide : posé ici, une fois,
    // avant la délégation au mode agent (seul consommateur de `open_bridge`). Sans effet
    // en mode instance, qui n'ouvre pas de pont.
    residents::request_dialect(options.bridge_dialect.unwrap_or_default());
    if options.agent.is_some() {
        return super::agent::start(options);
    }
    if options.bridge.is_some() {
        eprintln!(
            "swarm-control: --bridge sert un seul agent : ajoute --agent NAME (ou renomme l'exécutable d'après l'agent)"
        );
        return ExitCode::from(2);
    }
    // La tâche planifiée est celle d'un agent résident (PLAN §4.4) : une instance n'en a pas.
    if options.every.is_some() || options.window.is_some() || options.prompt.is_some() {
        eprintln!(
            "swarm-control: --every sert un seul agent : ajoute --agent NAME (ou lance le binaire compilé de l'agent)"
        );
        return ExitCode::from(2);
    }
    let number = match instance::claim(options.instance) {
        Ok(n) => n,
        Err(e) => {
            eprintln!("swarm-control: {e}");
            return ExitCode::FAILURE;
        }
    };
    let cfg = config::init(options.workspace);
    registry::start_sweeper(cfg.workspace.clone());
    if let Err(e) = host_residents(&options.residents, &cfg.workspace) {
        eprintln!("swarm-control: {e}");
        return ExitCode::FAILURE;
    }
    host_arena_agents(&options.residents, &cfg.workspace);
    match server::serve(&instance::name(number), &options.host, options.port, &cfg.workspace) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("swarm-control: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Les agents arena (AgentArena) sont résidents dès le démarrage de l'instance : le conductor
/// les opère par leur file, MCP Control les affiche. `SWARM_ARENA_AUTOHOST=0` désactive.
/// Un échec (agent déjà hébergé ailleurs…) est signalé sans bloquer le démarrage.
fn host_arena_agents(already: &[String], ws: &Path) {
    if config::var("SWARM_ARENA_AUTOHOST").is_some_and(|v| v.trim() == "0") {
        return;
    }
    for agent in agents::list(ws) {
        if agent.runner != agents::Runner::Arena || already.contains(&agent.name) {
            continue;
        }
        match residents::start(ws, agents::Runner::Arena, &agent.name, None) {
            Ok(info) => eprintln!("agent arena résident {} → {}", info.agent, info.url),
            Err(e) => eprintln!("swarm-control: agent arena {} non hébergé : {e}", agent.name),
        }
    }
}

/// Rend résidents les agents demandés par `--resident` ; la première erreur arrête le démarrage.
fn host_residents(names: &[String], ws: &Path) -> Result<(), String> {
    for name in names {
        let runner =
            agents::resolve(ws, name, None).map_err(|e| format!("--resident {name}: {e}"))?;
        let info = residents::start(ws, runner, name, None)
            .map_err(|e| format!("--resident {name}: {e}"))?;
        eprintln!("agent résident {} ({}) → {}", info.agent, info.runner, info.url);
    }
    Ok(())
}
