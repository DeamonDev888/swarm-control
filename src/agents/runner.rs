//! Les runners pris en charge.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Runner {
    Claude,
    Hermes,
    Antigravity,
    /// AgentArena : identité et conversation gérées par le binaire `arena`.
    Arena,
}

impl Runner {
    pub fn as_str(self) -> &'static str {
        match self {
            Runner::Claude => "claude",
            Runner::Hermes => "hermes",
            Runner::Antigravity => "antigravity",
            Runner::Arena => "arena",
        }
    }

    pub fn parse(s: &str) -> Option<Runner> {
        match s {
            "claude" => Some(Runner::Claude),
            "hermes" => Some(Runner::Hermes),
            "antigravity" => Some(Runner::Antigravity),
            "arena" => Some(Runner::Arena),
            _ => None,
        }
    }
}
