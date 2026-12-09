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
    /// OpenCode CLI (`opencode run --format json`) avec profil dédié `.opencode/` et
    /// configuration MCP / permissions injectée via `OPENCODE_CONFIG_CONTENT`.
    Opencode,
    /// Grokbot CLI (`grokbot -p <prompt> --output-format json`) avec profil dédié `.grokbot/`,
    /// reprise `--resume`, MCP/pairs et rotation `fallbackModels`.
    Grokbot,
}

impl Runner {
    pub const ALL: [Runner; 6] = [
        Runner::Claude,
        Runner::Hermes,
        Runner::Antigravity,
        Runner::Autoclaw,
        Runner::Opencode,
        Runner::Grokbot,
    ];
    pub const ALL_NAMES: [&'static str; 6] =
        ["claude", "hermes", "antigravity", "autoclaw", "opencode", "grokbot"];

    pub fn as_str(self) -> &'static str {
        match self {
            Runner::Claude => "claude",
            Runner::Hermes => "hermes",
            Runner::Antigravity => "antigravity",
            Runner::Autoclaw => "autoclaw",
            Runner::Opencode => "opencode",
            Runner::Grokbot => "grokbot",
        }
    }

    pub fn parse(s: &str) -> Option<Runner> {
        match s {
            "claude" => Some(Runner::Claude),
            "hermes" => Some(Runner::Hermes),
            "antigravity" => Some(Runner::Antigravity),
            "autoclaw" => Some(Runner::Autoclaw),
            "opencode" => Some(Runner::Opencode),
            "grokbot" => Some(Runner::Grokbot),
            _ => None,
        }
    }
}
