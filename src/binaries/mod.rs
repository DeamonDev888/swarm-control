//! Localisation des CLI externes pilotés (`claude`, `hermes`, `agy`, `AutoClaw2`, `opencode`, `grokbot`).

mod antigravity;
mod autoclaw;
mod claude;
mod grokbot;
pub mod harness;
mod hermes;
mod opencode;
mod path_lookup;

pub use antigravity::antigravity_binary;
pub use autoclaw::{autoclaw_binary, autoclaw_engine, installed_version};
pub use claude::claude_binary;
pub use grokbot::grokbot_binary;
pub use hermes::hermes_binary;
pub use opencode::opencode_binary;
