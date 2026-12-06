//! Les runners pris en charge.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Runner {
    Claude,
    Hermes,
    Antigravity,
    /// AutoClaw : un agent = un **profil** AutoClaw (dossier de données = un compte) ;
    /// ses tours tournent sur le moteur `zcode` embarqué, en mode headless et isolé
    /// (voir `agents::autoclaw` et `docs/AUTOCLAW.md`).
    Autoclaw,
}

impl Runner {
    pub const ALL: [Runner; 4] =
        [Runner::Claude, Runner::Hermes, Runner::Antigravity, Runner::Autoclaw];
    pub const ALL_NAMES: [&'static str; 4] = ["claude", "hermes", "antigravity", "autoclaw"];

    pub fn as_str(self) -> &'static str {
        match self {
            Runner::Claude => "claude",
            Runner::Hermes => "hermes",
            Runner::Antigravity => "antigravity",
            Runner::Autoclaw => "autoclaw",
        }
    }

    pub fn parse(s: &str) -> Option<Runner> {
        match s {
            "claude" => Some(Runner::Claude),
            "hermes" => Some(Runner::Hermes),
            "antigravity" => Some(Runner::Antigravity),
            "autoclaw" => Some(Runner::Autoclaw),
            _ => None,
        }
    }
}
