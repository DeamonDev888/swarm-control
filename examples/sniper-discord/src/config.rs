use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

/// Top-level configuration loaded from `sniper.toml`.
#[derive(Debug, Clone, Deserialize)]
pub struct AppConfig {
    pub swarm: SwarmConfig,
    #[serde(default)]
    pub discord: DiscordConfig,
    #[serde(default)]
    pub routes: Vec<RouteConfig>,
}

/// Connection settings for `swarm-control` (MCP `2026-07-28`).
#[derive(Debug, Clone, Deserialize)]
pub struct SwarmConfig {
    /// Base MCP endpoint, e.g. `http://127.0.0.1:23081/mcp`.
    #[serde(default = "default_swarm_url")]
    pub url: String,
    /// Optional env var name holding a Bearer token (empty/unset = no auth header).
    #[serde(default = "default_swarm_token_env")]
    pub token_env: String,
    /// Per-turn timeout in seconds for `run_agent`.
    #[serde(default = "default_turn_timeout_secs")]
    pub turn_timeout_secs: u64,
    /// Watchdog interval in seconds to verify resident agents stay awake (0 disables periodic checks).
    #[serde(default = "default_watchdog_interval_secs")]
    pub watchdog_interval_secs: u64,
}

/// Discord client settings.
#[derive(Debug, Clone, Deserialize)]
pub struct DiscordConfig {
    /// Env var name holding the Discord bot token.
    #[serde(default = "default_discord_token_env")]
    pub token_env: String,
    /// Seconds before auto-deleting the completion status embed (0 disables auto-delete).
    #[serde(default = "default_auto_delete_secs")]
    pub status_auto_delete_secs: u64,
    /// Show a progress embed while the agent is working (in addition to typing indicator).
    #[serde(default = "default_true")]
    pub show_progress_embed: bool,
    /// Allowed channel IDs (empty = all channels accessible to the bot).
    #[serde(default)]
    pub allowed_channel_ids: Vec<u64>,
}

impl Default for DiscordConfig {
    fn default() -> Self {
        Self {
            token_env: default_discord_token_env(),
            status_auto_delete_secs: default_auto_delete_secs(),
            show_progress_embed: true,
            allowed_channel_ids: Vec::new(),
        }
    }
}

/// How the Discord bot handles the agent's final response.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum OutputMode {
    /// Agent posts exclusively via its Discord MCP server (`serveur_discord`).
    /// The Rust bot never duplicates the agent's text; it only manages typing/progress/error embeds.
    #[default]
    McpOnly,
    /// If the agent already posted via MCP Discord, stay silent; otherwise post the text reply in chunks.
    Hybrid,
    /// The Rust bot always posts the agent's text reply split cleanly into <= 2000-char chunks.
    Direct,
}

/// Maps a Discord command prefix (e.g. `!sniper`) to a `swarm-control` agent.
#[derive(Debug, Clone, Deserialize)]
pub struct RouteConfig {
    /// Command prefix (case-insensitive match on word boundary), e.g. `!sniper`.
    pub prefix: String,
    /// Agent name in `swarm-control`, e.g. `sniperbot_analyst`.
    pub agent_name: String,
    /// Harness runner in `swarm-control`, e.g. `hermes`, `claude`, `antigravity`.
    #[serde(default = "default_runner")]
    pub runner: String,
    /// Display name used in embeds and status replies.
    #[serde(default)]
    pub display_name: Option<String>,
    /// Keep this agent alive as a resident in `swarm-control`.
    #[serde(default = "default_true")]
    pub resident: bool,
    /// Response delivery mode (`mcp_only`, `hybrid`, or `direct`).
    #[serde(default)]
    pub output_mode: OutputMode,
    /// Optional embed accent color (24-bit RGB hex integer, e.g. `0x00FF41`).
    #[serde(default = "default_embed_color")]
    pub embed_color: u32,
}

impl RouteConfig {
    pub fn label(&self) -> &str {
        self.display_name.as_deref().unwrap_or(&self.agent_name)
    }
}

/// Runtime secrets resolved from environment variables (never serialized or logged).
#[derive(Clone)]
pub struct Secrets {
    pub discord_token: String,
    pub swarm_token: Option<String>,
}

impl std::fmt::Debug for Secrets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Secrets")
            .field("discord_token", &"[REDACTED]")
            .field(
                "swarm_token",
                &self.swarm_token.as_ref().map(|_| "[REDACTED]"),
            )
            .finish()
    }
}

impl AppConfig {
    /// Load and validate configuration from a TOML file.
    pub fn load(path: &Path) -> Result<Self> {
        let raw = std::fs::read_to_string(path)
            .with_context(|| format!("impossible de lire la config {}", path.display()))?;
        Self::from_toml_str(&raw)
    }

    /// Parse and validate configuration from a TOML string.
    pub fn from_toml_str(raw: &str) -> Result<Self> {
        let cfg: Self = toml::from_str(raw).context("configuration TOML invalide")?;
        cfg.validate()?;
        Ok(cfg)
    }

    /// Resolve secrets from the process environment (after `.env` loading).
    pub fn resolve_secrets(&self) -> Result<Secrets> {
        let discord_token = std::env::var(&self.discord.token_env)
            .ok()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
            .with_context(|| {
                format!(
                    "variable d'environnement {} manquante ou vide",
                    self.discord.token_env
                )
            })?;

        let swarm_token = if self.swarm.token_env.trim().is_empty() {
            None
        } else {
            std::env::var(&self.swarm.token_env)
                .ok()
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty())
        };

        Ok(Secrets {
            discord_token,
            swarm_token,
        })
    }

    /// Match an incoming Discord message against configured routes (longest prefix first).
    /// Returns `(route, trimmed_argument)` if matched on a whitespace/end boundary.
    pub fn match_route<'a>(&'a self, content: &'a str) -> Option<(&'a RouteConfig, &'a str)> {
        let trimmed = content.trim();
        let lower = trimmed.to_ascii_lowercase();

        let mut best: Option<(&RouteConfig, usize)> = None;
        for route in &self.routes {
            let p_lower = route.prefix.to_ascii_lowercase();
            if lower.starts_with(&p_lower) {
                let rest = &trimmed[route.prefix.len()..];
                if rest.is_empty() || rest.starts_with(char::is_whitespace) {
                    let len = route.prefix.len();
                    if best.is_none_or(|(_, best_len)| len > best_len) {
                        best = Some((route, len));
                    }
                }
            }
        }

        best.map(|(route, len)| (route, trimmed[len..].trim()))
    }

    fn validate(&self) -> Result<()> {
        if self.swarm.url.trim().is_empty() {
            bail!("swarm.url ne peut pas être vide");
        }
        if self.swarm.turn_timeout_secs == 0 {
            bail!("swarm.turn_timeout_secs doit être > 0");
        }
        if self.routes.is_empty() {
            bail!("au moins une route [[routes]] doit être définie");
        }
        for r in &self.routes {
            if r.prefix.trim().is_empty() {
                bail!("route.prefix ne peut pas être vide");
            }
            if r.agent_name.trim().is_empty() {
                bail!("route.agent_name ne peut pas être vide");
            }
            if r.runner.trim().is_empty() {
                bail!("route.runner ne peut pas être vide");
            }
        }
        Ok(())
    }
}

fn default_swarm_url() -> String {
    "http://127.0.0.1:23081/mcp".to_owned()
}

fn default_swarm_token_env() -> String {
    "SWARM_TOKEN".to_owned()
}

fn default_discord_token_env() -> String {
    "DISCORD_BOT_TOKEN".to_owned()
}

fn default_turn_timeout_secs() -> u64 {
    600
}

fn default_watchdog_interval_secs() -> u64 {
    60
}

fn default_auto_delete_secs() -> u64 {
    8
}

fn default_runner() -> String {
    "hermes".to_owned()
}

fn default_embed_color() -> u32 {
    0x0000_FF41
}

fn default_true() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_TOML: &str = r#"
[swarm]
url = "http://127.0.0.1:23081/mcp"
turn_timeout_secs = 300
watchdog_interval_secs = 45

[discord]
token_env = "DISCORD_BOT_TOKEN"
status_auto_delete_secs = 8

[[routes]]
prefix = "!sniper"
agent_name = "sniperbot_analyst"
runner = "hermes"
display_name = "Sniperbot"
resident = true
output_mode = "mcp_only"
embed_color = 0x00FF41

[[routes]]
prefix = "!sniper-pro"
agent_name = "sniper_pro"
runner = "hermes"
output_mode = "direct"
"#;

    #[test]
    fn parses_sample_config_and_matches_longest_prefix() {
        let cfg = AppConfig::from_toml_str(SAMPLE_TOML).expect("valid config");
        assert_eq!(cfg.routes.len(), 2);
        assert_eq!(cfg.routes[0].output_mode, OutputMode::McpOnly);
        assert_eq!(cfg.routes[1].output_mode, OutputMode::Direct);

        let (r, arg) = cfg
            .match_route("!sniper AAPL 1D")
            .expect("should match !sniper");
        assert_eq!(r.agent_name, "sniperbot_analyst");
        assert_eq!(arg, "AAPL 1D");

        let (r2, arg2) = cfg
            .match_route("!SNIPER-PRO NVDA")
            .expect("should match longest prefix");
        assert_eq!(r2.agent_name, "sniper_pro");
        assert_eq!(arg2, "NVDA");

        // Word-boundary protection: "!sniper2" must NOT match "!sniper".
        assert!(cfg.match_route("!sniper2 AAPL").is_none());
        assert!(cfg.match_route("hello world").is_none());
    }

    #[test]
    fn rejects_empty_routes() {
        let err = AppConfig::from_toml_str("[swarm]\nurl = \"http://127.0.0.1:23081/mcp\"\n")
            .unwrap_err();
        assert!(err.to_string().contains("au moins une route"));
    }

    #[test]
    fn secrets_debug_redacts_tokens() {
        let s = Secrets {
            discord_token: "super-secret-discord-token".to_owned(),
            swarm_token: Some("super-secret-swarm-token".to_owned()),
        };
        let rendered = format!("{s:?}");
        assert!(!rendered.contains("super-secret"));
        assert!(rendered.contains("[REDACTED]"));
    }
}
