//! Agents OpenCode (`opencode`) sur disque :
//! - `<ws>/agents/<n>/.opencode/agents/<n>.md` (prompt)
//! - `<ws>/agents/<n>/.opencode/settings_<n>.json` (settings)
//! - `<ws>/agents/<n>/.opencode/.mcp.<n>.json` (serveurs MCP + pairs)

pub mod configs;
pub mod create;
pub mod delete;
pub mod mcp;
pub mod models;
pub mod update;
