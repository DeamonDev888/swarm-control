//! Agents **arena** (AgentArena) : agents de trading dont l'identité (clé Ed25519,
//! bloc `[[agents]]` d'`arena.toml`) et la conversation de saison (Postgres) sont gérées
//! par le binaire `arena` ; swarm-control les crée, les héberge en résidents
//! (`swarm-<agent>`, onglet Swarm de MCP Control) et exécute leurs tours.
//!
//! Profil : `<ws>/agents/<nom>/.arena/{prompt.md, settings.json}` (aucun secret).
//! Création / suppression déléguées à `arena swarm add|remove` ; un tour = `arena swarm
//! turn <nom>` (voir `runners::arena`).

pub mod cli;
pub mod configs;
pub mod create;
pub mod delete;
pub mod update;
