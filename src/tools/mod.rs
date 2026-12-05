//! Les 8 outils MCP de l'instance. Un outil = un fichier (ou dossier) avec sa fonction
//! `register`, qui déclare à la fois son schéma et son handler.
//!
//! | outil                | rôle                                                                      |
//! |----------------------|---------------------------------------------------------------------------|
//! | `create_agent`       | crée un agent (`template`, `class`, `resident`, `executable`)             |
//! | `delete_agent`       | supprime un agent, sa session et son exécutable                           |
//! | `list_agents`        | liste les agents (`details`) ou les modèles (`templates`)                 |
//! | `agent_config`       | `get` / `set` : lit (secrets masqués) ou modifie la config d'un agent     |
//! | `agent_resident`     | `start` / `stop` / `list` : résidence (serveur MCP propre, file)          |
//! | `run_agent`          | lance un agent, reprise de session ; `tasks` = lot parallèle (10 max)     |
//! | `run_control`        | `status` / `stream` / `wait` / `kill` / `list` des runs                   |
//! | `autoclaw_profile`   | harnais AutoClaw : `list` / `launch` / `stop` / `adopt` / `purge` / `models` |
//!
//! Les outils d'un agent résident (`ask`, `status`, `stop`…) sont dans `residents/mcp/`.

mod agent_config;
mod agent_resident;
mod autoclaw_profile;
mod create_agent;
mod delete_agent;
mod errors;
mod journal;
mod list_agents;
mod run_agent;
/// `pub(crate)` : le runner Claude lit l'archétype courant du tour (permissions
/// restreintes explorer/verifier, PLAN §4.3) — posé par `run_agent`.
pub(crate) mod run_args;
mod run_batch;
mod run_control;
mod schema;

use litemcp::prelude::ServerBuilder;

/// Enregistre les 8 outils sur le serveur de l'instance.
pub fn register(builder: ServerBuilder) -> ServerBuilder {
    let builder = create_agent::register(builder);
    let builder = delete_agent::register(builder);
    let builder = list_agents::register(builder);
    let builder = agent_config::register(builder);
    let builder = agent_resident::register(builder);
    let builder = autoclaw_profile::register(builder);
    let builder = run_agent::register(builder);
    run_control::register(builder)
}
