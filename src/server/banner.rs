//! Annonce de démarrage (stderr) et bannière ASCII `SWARM-CONTROL`.

use std::fmt::Write as _;
use std::io::IsTerminal;
use std::path::Path;

/// Bannière ASCII `SWARM-CONTROL` affichée en terminal interactif au démarrage et dans `--help`.
pub(crate) const ASCII_BANNER: &str = r"
  ███████╗██╗    ██╗ █████╗ ██████╗ ███╗   ███╗      ██████╗ ██████╗ ███╗   ██╗████████╗██████╗  ██████╗ ██╗
  ██╔════╝██║    ██║██╔══██╗██╔══██╗████╗ ████║     ██╔════╝██╔═══██╗████╗  ██║╚══██╔══╝██╔══██╗██╔═══██╗██║
  ███████╗██║ █╗ ██║███████║██████╔╝██╔████╔██║█████╗██║     ██║   ██║██╔██╗ ██║   ██║   ██████╔╝██║   ██║██║
  ╚════██║██║███╗██║██╔══██║██╔══██╗██║╚██╔╝██║╚════╝██║     ██║   ██║██║╚██╗██║   ██║   ██╔══██╗██║   ██║██║
  ███████║╚███╔███╔╝██║  ██║██║  ██║██║ ╚═╝ ██║     ╚██████╗╚██████╔╝██║ ╚████║   ██║   ██║  ██║╚██████╔╝███████╗
  ╚══════╝ ╚══╝╚══╝ ╚═╝  ╚═╝╚═╝  ╚═╝╚═╝     ╚═╝      ╚═════╝ ╚═════╝ ╚═╝  ╚═══╝   ╚═╝   ╚═╝  ╚═╝ ╚═════╝ ╚══════╝
";

const CYAN: &str = "\x1b[36m";
const GREEN: &str = "\x1b[32m";
const YELLOW: &str = "\x1b[33m";
const BOLD: &str = "\x1b[1m";
const DIM: &str = "\x1b[90m";
const RESET: &str = "\x1b[0m";

/// Informations affichées dans la fiche de démarrage d'un agent résident / compilé.
pub(crate) struct AgentBanner<'a> {
    pub name: &'a str,
    pub agent: &'a str,
    pub class: Option<&'a str>,
    pub runner: &'a str,
    pub model: Option<&'a str>,
    pub workspace: &'a Path,
    pub mcp_url: &'a str,
    pub bridge_addr: Option<&'a str>,
    pub bridge_dialect: Option<&'a str>,
    pub schedule: Option<&'a str>,
    pub headless: bool,
    pub debug: bool,
}

fn stderr_color() -> bool {
    std::env::var_os("NO_COLOR").is_none() && std::io::stderr().is_terminal()
}

/// Affiche la bannière ASCII `SWARM-CONTROL` sur stderr si la sortie est un terminal interactif.
pub fn announce_ascii() {
    if !std::io::stderr().is_terminal() {
        return;
    }
    if stderr_color() {
        eprint!("{CYAN}{ASCII_BANNER}{RESET}");
    } else {
        eprint!("{ASCII_BANNER}");
    }
}

/// Rendu pur de la fiche de démarrage d'un agent (testable sans terminal).
pub(crate) fn render_agent_startup(info: &AgentBanner<'_>, color: bool) -> String {
    let (cyan, green, yellow, bold, dim, reset) =
        if color { (CYAN, GREEN, YELLOW, BOLD, DIM, RESET) } else { ("", "", "", "", "", "") };

    let mut out = String::new();
    let _ = writeln!(out, "{cyan}{ASCII_BANNER}{reset}");
    let _ = writeln!(
        out,
        "  {bold}{} v{}{reset}  {dim}•{reset}  Agent persistant {cyan}swarm-control{reset}",
        info.name,
        env!("CARGO_PKG_VERSION")
    );
    let _ = writeln!(
        out,
        "  {dim}──────────────────────────────────────────────────────────────────────────────────────────{reset}"
    );

    let mut meta = Vec::new();
    if let Some(class) = info.class.filter(|c| !c.is_empty()) {
        meta.push(format!("classe:{class}"));
    }
    meta.push(format!("runner:{}", info.runner));
    if let Some(model) = info.model.filter(|m| !m.is_empty()) {
        meta.push(format!("modèle:{model}"));
    }
    let _ = writeln!(
        out,
        "  {dim}Agent    :{reset} {green}▸{reset} {bold}{}{reset}  {dim}[{}]{reset}",
        info.agent,
        meta.join(" • ")
    );
    let _ = writeln!(out, "  {dim}Workspace:{reset} {}", info.workspace.display());
    let _ = writeln!(out, "  {dim}MCP      :{reset} {}", info.mcp_url);
    if let Some(addr) = info.bridge_addr {
        let dialect = info.bridge_dialect.unwrap_or("discord");
        let _ = writeln!(
            out,
            "  {dim}Pont HTTP:{reset} http://{addr}  {dim}[dialecte:{dialect}]{reset}"
        );
    }
    if let Some(schedule) = info.schedule {
        let _ = writeln!(out, "  {dim}Planifié :{reset} {schedule}");
    }
    let mode = if info.headless { "headless" } else { "TUI interactive" };
    if info.debug {
        let _ = writeln!(
            out,
            "  {dim}Mode     :{reset} {mode}  {dim}•{reset}  {yellow}{bold}debug{reset}"
        );
    } else {
        let _ = writeln!(out, "  {dim}Mode     :{reset} {mode}");
    }
    let _ = writeln!(
        out,
        "  {dim}──────────────────────────────────────────────────────────────────────────────────────────{reset}"
    );
    out
}

/// Affiche la fiche de démarrage d'un agent sur stderr en terminal interactif, sauf si `--no-banner`.
pub(crate) fn announce_agent_startup(info: &AgentBanner<'_>, no_banner: bool) {
    if no_banner || !std::io::stderr().is_terminal() {
        return;
    }
    eprint!("{}", render_agent_startup(info, stderr_color()));
}

/// Une ligne contenant l'URL MCP : lue par les tests et par les humains.
pub fn announce_with_options(name: &str, addr: &str, workspace: &Path, no_banner: bool) {
    if !no_banner {
        announce_ascii();
    }
    eprintln!(
        "{name} {} — MCP sur http://{addr}/mcp  (workspace: {})",
        env!("CARGO_PKG_VERSION"),
        workspace.display()
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_agent_startup_shows_identity_mcp_bridge_and_schedule() {
        let info = AgentBanner {
            name: "swarm-sniper",
            agent: "sniper",
            class: Some("discord"),
            runner: "hermes",
            model: Some("MiniMax-M4"),
            workspace: Path::new("/srv/ws"),
            mcp_url: "http://127.0.0.1:23082/mcp",
            bridge_addr: Some("127.0.0.1:3011"),
            bridge_dialect: Some("discord"),
            schedule: Some("toutes les 15m (fenêtre 09:00-18:00)"),
            headless: true,
            debug: true,
        };
        let plain = render_agent_startup(&info, false);
        assert!(plain.contains("███████╗"));
        assert!(plain.contains("swarm-sniper"));
        assert!(plain.contains("classe:discord"));
        assert!(plain.contains("runner:hermes"));
        assert!(plain.contains("modèle:MiniMax-M4"));
        assert!(plain.contains("http://127.0.0.1:23082/mcp"));
        assert!(plain.contains("http://127.0.0.1:3011"));
        assert!(plain.contains("dialecte:discord"));
        assert!(plain.contains("toutes les 15m (fenêtre 09:00-18:00)"));
        assert!(plain.contains("headless"));
        assert!(plain.contains("debug"));
        assert!(!plain.contains("\x1b["));

        let colored = render_agent_startup(&info, true);
        assert!(colored.contains("\x1b[36m"));
    }

    #[test]
    fn render_agent_startup_omits_optional_fields_cleanly() {
        let info = AgentBanner {
            name: "swarm-alice",
            agent: "alice",
            class: None,
            runner: "claude",
            model: None,
            workspace: Path::new("/ws"),
            mcp_url: "http://127.0.0.1:23082/mcp",
            bridge_addr: None,
            bridge_dialect: None,
            schedule: None,
            headless: false,
            debug: false,
        };
        let plain = render_agent_startup(&info, false);
        assert!(plain.contains("[runner:claude]"), "{plain}");
        assert!(!plain.contains("Pont HTTP:"));
        assert!(!plain.contains("Planifié :"));
        assert!(plain.contains("TUI interactive"));
        assert!(!plain.contains("debug"));
    }
}
