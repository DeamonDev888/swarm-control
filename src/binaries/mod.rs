//! Localisation des CLI externes pilotés (`claude`, `hermes`, `agy`, `arena`, `AutoClaw2`).

mod antigravity;
mod arena;
mod autoclaw;
mod claude;
mod hermes;
mod path_lookup;

pub use antigravity::antigravity_binary;
pub use arena::arena_binary;
pub use autoclaw::{autoclaw_binary, autoclaw_engine, installed_version};
pub use claude::claude_binary;
pub use hermes::hermes_binary;
