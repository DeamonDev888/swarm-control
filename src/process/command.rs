//! Construction d'une commande sans fenêtre console.

use std::path::Path;
use std::process::Command;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Commande sans fenêtre console (Windows) et dans son propre groupe de
/// processus (Unix), pour pouvoir tuer tout l'arbre. Un lanceur `.cmd` de npm est remplacé
/// par le programme qu'il désigne (voir `npm_shim`).
pub fn command(program: &Path) -> Command {
    #[cfg(windows)]
    let mut cmd = match super::npm_shim::target(program) {
        Some((target, args)) => {
            let mut cmd = Command::new(target);
            cmd.args(args);
            cmd
        }
        None => Command::new(program),
    };
    #[cfg(not(windows))]
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    cmd
}
