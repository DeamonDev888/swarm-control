use std::io::IsTerminal;
use std::path::Path;

use crate::config::{AppConfig, OutputMode};

/// Classic `SWARM-CONTROL` ASCII banner printed on interactive CLI startup and `--help`.
pub const SWARM_ASCII: &str = r"
  ███████╗██╗    ██╗ █████╗ ██████╗ ███╗   ███╗      ██████╗ ██████╗ ███╗   ██╗████████╗██████╗  ██████╗ ██╗
  ██╔════╝██║    ██║██╔══██╗██╔══██╗████╗ ████║     ██╔════╝██╔═══██╗████╗  ██║╚══██╔══╝██╔══██╗██╔═══██╗██║
  ███████╗██║ █╗ ██║███████║██████╔╝██╔████╔██║█████╗██║     ██║   ██║██╔██╗ ██║   ██║   ██████╔╝██║   ██║██║
  ╚════██║██║███╗██║██╔══██║██╔══██╗██║╚██╔╝██║╚════╝██║     ██║   ██║██║╚██╗██║   ██║   ██╔══██╗██║   ██║██║
  ███████║╚███╔███╔╝██║  ██║██║  ██║██║ ╚═╝ ██║     ╚██████╗╚██████╔╝██║ ╚████║   ██║   ██║  ██║╚██████╔╝███████╗
  ╚══════╝ ╚══╝╚══╝ ╚═╝  ╚═╝╚═╝  ╚═╝╚═╝     ╚═╝      ╚═════╝ ╚═════╝ ╚═╝  ╚═══╝   ╚═╝   ╚═╝  ╚═╝ ╚═════╝ ╚══════╝
";

const CYAN: &str = "\x1b[36m";
const GREEN: &str = "\x1b[32m";
const BOLD: &str = "\x1b[1m";
const DIM: &str = "\x1b[90m";
const RESET: &str = "\x1b[0m";

fn use_color() -> bool {
    std::env::var_os("NO_COLOR").is_none() && std::io::stderr().is_terminal()
}

/// Prints the `SWARM-CONTROL` ASCII header + runtime summary to stderr.
pub fn print_startup(cfg: &AppConfig, config_path: &Path) {
    eprint!("{}", render_startup(cfg, config_path, use_color()));
}

/// Renders the startup banner (pure function for deterministic unit testing).
pub fn render_startup(cfg: &AppConfig, config_path: &Path, color: bool) -> String {
    use std::fmt::Write as _;

    let (cyan, green, bold, dim, reset) = if color {
        (CYAN, GREEN, BOLD, DIM, RESET)
    } else {
        ("", "", "", "", "")
    };

    let mut out = String::new();
    let _ = writeln!(out, "{cyan}{SWARM_ASCII}{reset}");
    let _ = writeln!(
        out,
        "  {bold}sniper-discord v{}{reset}  {dim}•{reset}  Discord Agent Router for {cyan}swarm-control{reset} (MCP 2026-07-28, zero OverMind)",
        env!("CARGO_PKG_VERSION")
    );
    let _ = writeln!(
        out,
        "  {dim}──────────────────────────────────────────────────────────────────────────────────────────{reset}"
    );
    let _ = writeln!(out, "  {dim}Config   :{reset} {}", config_path.display());
    let _ = writeln!(out, "  {dim}Swarm MCP:{reset} {}", cfg.swarm.url);
    let _ = writeln!(
        out,
        "  {dim}Watchdog :{reset} {}s  {dim}•{reset}  {dim}Timeout:{reset} {}s",
        cfg.swarm.watchdog_interval_secs, cfg.swarm.turn_timeout_secs
    );
    let _ = writeln!(out, "  {dim}Routes   :{reset}");
    for route in &cfg.routes {
        let mode = match route.output_mode {
            OutputMode::McpOnly => "mcp_only",
            OutputMode::Hybrid => "hybrid",
            OutputMode::Direct => "direct",
        };
        let res = if route.resident { "resident:ON" } else { "resident:OFF" };
        let _ = writeln!(
            out,
            "    {green}▸{reset} {bold}{:<10}{reset} → {}  {dim}[runner:{} • {res} • {mode}]{reset}",
            route.prefix, route.agent_name, route.runner
        );
    }
    let _ = writeln!(
        out,
        "  {dim}──────────────────────────────────────────────────────────────────────────────────────────{reset}"
    );
    out
}

/// Renders `--help` output with the `SWARM-CONTROL` ASCII header.
pub fn render_help(color: bool) -> String {
    let (c, b, d, r) = if color {
        (CYAN, BOLD, DIM, RESET)
    } else {
        ("", "", "", "")
    };
    format!(
        "{c}{SWARM_ASCII}{r}\n\
         {b}sniper-discord v{}{r} — Routeur Discord léger pour agents résidents swarm-control\n\n\
         {b}USAGE:{r}\n\
         \x20\x20sniper-discord [OPTIONS]\n\n\
         {b}OPTIONS:{r}\n\
         \x20\x20-c, --config <FILE>   Fichier de configuration TOML {d}(défaut: sniper.toml){r}\n\
         \x20\x20-e, --env <FILE>      Fichier .env contenant DISCORD_BOT_TOKEN\n\
         \x20\x20    --check           Valide la config et l'état des résidents swarm-control, puis quitte\n\
         \x20\x20    --no-banner       N'affiche pas la bannière ASCII au démarrage\n\
         \x20\x20-V, --version         Affiche la version et quitte\n\
         \x20\x20-h, --help            Affiche cette aide et quitte\n",
        env!("CARGO_PKG_VERSION")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_ascii_banner_and_routes() {
        let cfg = AppConfig::from_toml_str(
            r#"
[swarm]
url = "http://127.0.0.1:23081/mcp"

[[routes]]
prefix = "!sniper"
agent_name = "sniperbot_analyst"
runner = "hermes"
"#,
        )
        .expect("valid cfg");

        let plain = render_startup(&cfg, Path::new("sniper.toml"), false);
        assert!(plain.contains("███████╗"));
        assert!(plain.contains("sniper-discord"));
        assert!(plain.contains("!sniper"));
        assert!(plain.contains("sniperbot_analyst"));
        assert!(plain.contains("resident:ON"));
        assert!(!plain.contains("\x1b["));

        let help = render_help(false);
        assert!(help.contains("--check"));
        assert!(help.contains("--no-banner"));
    }
}
