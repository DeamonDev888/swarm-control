//! Agents Grokbot (`grokbot` / `grok`) sur disque :
//! - `<ws>/agents/<n>/.grokbot/agents/<n>.md` (prompt)
//! - `<ws>/agents/<n>/.grokbot/settings_<n>.json` (settings)
//! - `<ws>/agents/<n>/.grokbot/.mcp.<n>.json` (serveurs MCP + pairs)

pub mod auth;
pub mod configs;
pub mod create;
pub mod delete;
pub mod mcp;
pub mod models;
pub mod update;
