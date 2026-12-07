//! Annonce de démarrage (stderr) et bannière ASCII `SWARM-CONTROL`.

use std::io::IsTerminal;
use std::path::Path;

/// Bannière ASCII `SWARM-CONTROL` affichée en terminal interactif au démarrage.
pub const SWARM_ASCII: &str = r"
  ███████╗██╗    ██╗ █████╗ ██████╗ ███╗   ███╗      ██████╗ ██████╗ ███╗   ██╗████████╗██████╗  ██████╗ ██╗
  ██╔════╝██║    ██║██╔══██╗██╔══██╗████╗ ████║     ██╔════╝██╔═══██╗████╗  ██║╚══██╔══╝██╔══██╗██╔═══██╗██║
  ███████╗██║ █╗ ██║███████║██████╔╝██╔████╔██║█████╗██║     ██║   ██║██╔██╗ ██║   ██║   ██████╔╝██║   ██║██║
  ╚════██║██║███╗██║██╔══██║██╔══██╗██║╚██╔╝██║╚════╝██║     ██║   ██║██║╚██╗██║   ██║   ██╔══██╗██║   ██║██║
  ███████║╚███╔███╔╝██║  ██║██║  ██║██║ ╚═╝ ██║     ╚██████╗╚██████╔╝██║ ╚████║   ██║   ██║  ██║╚██████╔╝███████╗
  ╚══════╝ ╚══╝╚══╝ ╚═╝  ╚═╝╚═╝  ╚═╝╚═╝     ╚═╝      ╚═════╝ ╚═════╝ ╚═╝  ╚═══╝   ╚═╝   ╚═╝  ╚═╝ ╚═════╝ ╚══════╝
";

/// Affiche la bannière ASCII `SWARM-CONTROL` sur stderr si la sortie est un terminal interactif.
pub fn announce_ascii() {
    if !std::io::stderr().is_terminal() {
        return;
    }
    if std::env::var_os("NO_COLOR").is_none() {
        eprint!("\x1b[36m{SWARM_ASCII}\x1b[0m");
    } else {
        eprint!("{SWARM_ASCII}");
    }
}

/// Une ligne contenant l'URL MCP : lue par les tests et par les humains.
pub fn announce(name: &str, addr: &str, workspace: &Path) {
    announce_ascii();
    eprintln!(
        "{name} {} — MCP sur http://{addr}/mcp  (workspace: {})",
        env!("CARGO_PKG_VERSION"),
        workspace.display()
    );
}
