//! Agents Antigravity (`agy`) sur disque : `.antigravity/agents/<n>.md`,
//! `.antigravity/settings_<n>.json`.

pub mod auth;
pub mod configs;
pub mod create;
pub mod delete;
pub mod skill;
pub mod update;

#[cfg(test)]
mod tests;
