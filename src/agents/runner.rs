//! Les runners pris en charge.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Runner {
    Claude,
    Hermes,
    Antigravity,
    /// AgentArena : identité et conversation gérées par le binaire `arena`.
    Arena,
    /// AutoClaw : un agent = un **profil** AutoClaw (dossier de données = un compte) ;
    /// ses tours tournent sur le moteur `zcode` embarqué, en mode headless et isolé
    /// (voir `agents::autoclaw` et `docs/AUTOCLAW.md`).
    Autoclaw,
}

impl Runner {
    pub fn as_str(self) -> &'static str {
        match self {
            Runner::Claude => "claude",
            Runner::Hermes => "hermes",
            Runner::Antigravity => "antigravity",
            Runner::Arena => "arena",
            Runner::Autoclaw => "autoclaw",
        }
    }

    pub fn parse(s: &str) -> Option<Runner> {
        match s {
            "claude" => Some(Runner::Claude),
            "hermes" => Some(Runner::Hermes),
            "antigravity" => Some(Runner::Antigravity),
            "arena" => Some(Runner::Arena),
            "autoclaw" => Some(Runner::Autoclaw),
            _ => None,
        }
    }
}
