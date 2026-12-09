//! Inventaire des agents (Claude, Hermes, Antigravity, AutoClaw et OpenCode).

mod antigravity;
mod autoclaw;
mod claude;
mod grokbot;
mod hermes;
mod info;
mod opencode;

pub use info::AgentInfo;
use std::path::Path;

/// Tous les agents, triés par runner puis par nom.
pub fn list(ws: &Path) -> Vec<AgentInfo> {
    let mut out = claude::scan(ws);
    out.extend(hermes::scan());
    out.extend(antigravity::scan(ws));
    out.extend(autoclaw::scan(ws));
    out.extend(opencode::scan(ws));
    out.extend(grokbot::scan(ws));
    out.sort_by(|a, b| (a.runner.as_str(), &a.name).cmp(&(b.runner.as_str(), &b.name)));
    out
}
