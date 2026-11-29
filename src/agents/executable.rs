//! Exécutable dédié à un agent, et unit systemd pour le lancer sans terminal.
//!
//! - binaire : `<ws>/bin/<agent><EXE_SUFFIX>`, **compilé** pour cet agent par
//!   `agents::compile` (crate généré sous `<ws>/agents/<agent>/build/`, identité gravée
//!   dans le binaire — PLAN §4.8, décision 2 du §3). Plus de copie de `current_exe()` ;
//! - unit : `<ws>/bridge/units/swarm-<agent>.service`, écrite mais **jamais**
//!   installée ni activée (pas de `/etc`, pas de root).
//!
//! Politique de partage : chaque agent reçoit **son** binaire, nommé d'après lui — un
//! fichier `bin/<agent>` n'est donc référencé que par l'agent qui porte son nom, et
//! `remove` n'a pas de référence croisée à vérifier. Les agents partagent seulement le
//! dossier de compilation (`<ws>/build/target`) et la version de swarm-control.

use super::compile;
use std::path::{Path, PathBuf};

/// Chemin de l'exécutable de l'agent : `<ws>/bin/<agent><EXE_SUFFIX>`.
pub fn path(ws: &Path, agent: &str) -> PathBuf {
    ws.join("bin").join(format!("{agent}{}", std::env::consts::EXE_SUFFIX))
}

/// Chemin de l'unit systemd de l'agent : `<ws>/bridge/units/swarm-<agent>.service`.
pub fn service_path(ws: &Path, agent: &str) -> PathBuf {
    ws.join("bridge").join("units").join(format!("swarm-{agent}.service"))
}

/// Supprime l'exécutable compilé de l'agent **et** son dossier de compilation
/// (`<ws>/agents/<agent>/build/`) s'ils existent. Rend le chemin du binaire s'il a été
/// retiré (le contrat historique de `agents::delete`), `None` sinon.
pub fn remove(ws: &Path, agent: &str) -> Option<PathBuf> {
    let binary = path(ws, agent);
    compile::remove(ws, agent).contains(&binary).then_some(binary)
}

/// Contenu de l'unit systemd sans `--bridge` (délègue à [`unit_text_with_bridge`]).
#[allow(dead_code)] // conservée pour compatibilité de signature ; write_unit passe par unit_text_with_bridge.
pub fn unit_text(agent: &str, exe: &Path, ws: &Path) -> String {
    unit_text_with_bridge(agent, exe, ws, false)
}

/// Contenu de l'unit systemd : `--headless`, `--bridge` optionnel (quand l'agent déclare un
/// `bridgePort`), workspace en argument, redémarrage sur échec. `%` est doublé
/// (spécificateur systemd) et les chemins sont cités.
pub fn unit_text_with_bridge(agent: &str, exe: &Path, ws: &Path, bridge: bool) -> String {
    let description = format!("Agent swarm-control '{agent}'").replace('%', "%%");
    let exe = quoted(exe);
    let ws = quoted(ws);
    let bridge_flag = if bridge { " --bridge" } else { "" };
    format!(
        "[Unit]\nDescription={description}\n\n\
         [Service]\nType=simple\nExecStart={exe} --headless{bridge_flag} --workspace {ws}\n\
         Restart=on-failure\nRestartSec=5\n\n\
         [Install]\nWantedBy=default.target\n"
    )
}

/// Écrit `<ws>/bridge/units/swarm-<agent>.service` (sans l'activer). Le fichier
/// peut être préparé ici (Windows) puis copié sur l'hôte Linux : d'où l'écriture
/// inconditionnelle, l'activation restant à la charge de l'administrateur.
pub fn write_unit(ws: &Path, agent: &str, exe: &Path) -> Result<PathBuf, String> {
    let dir = ws.join("bridge").join("units");
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Dossier '{}' impossible à créer : {e}", dir.display()))?;
    let has_bridge = super::resolve(ws, agent, None)
        .ok()
        .and_then(|r| super::templates::bridge_port_of(ws, agent, r))
        .is_some();
    let path = service_path(ws, agent);
    std::fs::write(&path, unit_text_with_bridge(agent, exe, ws, has_bridge))
        .map_err(|e| format!("Écriture de '{}' impossible : {e}", path.display()))?;
    Ok(path)
}

/// Commande à lancer en root pour installer et activer l'unit (chemins génériques).
pub fn install_hint(agent: &str) -> String {
    format!(
        "sudo cp <ws>/bridge/units/swarm-{agent}.service /etc/systemd/system/ && \
         sudo systemctl daemon-reload && sudo systemctl enable --now swarm-{agent}.service"
    )
}

/// Chemin entre guillemets doubles, `%` doublé pour systemd.
fn quoted(path: &Path) -> String {
    format!("\"{}\"", path.display().to_string().replace('%', "%%"))
}

#[cfg(test)]
mod tests {
    use super::{
        install_hint, path, remove, service_path, unit_text, unit_text_with_bridge, write_unit,
    };
    use crate::agents::compile::build_dir;
    use crate::agents::{Runner, claude_settings_path, templates};
    use crate::store::write_json_atomic;
    use serde_json::json;
    use std::path::{Path, PathBuf};

    fn temp_ws(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!("swarm-exe-{tag}-{}", std::process::id()))
    }

    #[test]
    fn path_follows_the_platform_suffix() {
        let ws = Path::new("ws");
        let expected = ws.join("bin").join(format!("alice{}", std::env::consts::EXE_SUFFIX));
        assert_eq!(path(ws, "alice"), expected);
        #[cfg(windows)]
        assert_eq!(path(ws, "alice").file_name().unwrap(), "alice.exe");
        #[cfg(unix)]
        assert_eq!(path(ws, "alice").file_name().unwrap(), "alice");
    }

    #[test]
    fn unit_text_names_the_agent_and_escapes_percent() {
        let ws = Path::new("/srv/ws 100%");
        let exe = path(ws, "alice");
        let text = unit_text("alice", &exe, ws);
        assert!(text.contains("Description=Agent swarm-control 'alice'"), "{text}");
        assert!(text.contains("Type=simple"), "{text}");
        assert!(text.contains("--headless"), "{text}");
        assert!(text.contains("--workspace"), "{text}");
        assert!(text.contains("Restart=on-failure"), "{text}");
        assert!(text.contains("RestartSec=5"), "{text}");
        assert!(text.contains("WantedBy=default.target"), "{text}");
        // Le `%` du workspace est doublé, et les deux chemins sont cités.
        assert!(text.contains("--workspace \"/srv/ws 100%%\""), "{text}");
        assert!(!text.contains("\"/srv/ws 100%\""), "{text}");
        let quoted_exe = format!("\"{}\"", exe.display().to_string().replace('%', "%%"));
        assert!(text.contains(&quoted_exe), "{text}");
    }

    #[test]
    fn remove_takes_the_binary_and_the_build_dir_then_nothing() {
        let ws = temp_ws("remove");
        let _ = std::fs::remove_dir_all(&ws);
        let agent = format!("gone-{}", std::process::id());
        let dest = path(&ws, &agent);
        std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
        std::fs::write(&dest, b"binaire").unwrap();
        let build = build_dir(&ws, &agent).join("src");
        std::fs::create_dir_all(&build).unwrap();
        std::fs::write(build.join("main.rs"), b"fn main() {}").unwrap();
        assert_eq!(remove(&ws, &agent), Some(dest.clone()));
        assert!(!dest.exists());
        assert!(!build_dir(&ws, &agent).exists(), "le dossier de compilation part avec le binaire");
        assert_eq!(remove(&ws, &agent), None);
        // Le profil de l'agent lui-même reste : seul `build/` part.
        std::fs::create_dir_all(ws.join("agents").join(&agent).join("profil")).unwrap();
        assert_eq!(remove(&ws, &agent), None);
        assert!(ws.join("agents").join(&agent).join("profil").is_dir());
        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn write_unit_lands_under_bridge_units() {
        let ws = temp_ws("unit");
        let _ = std::fs::remove_dir_all(&ws);
        let exe = path(&ws, "alice");
        let unit = write_unit(&ws, "alice", &exe).unwrap();
        assert_eq!(unit, service_path(&ws, "alice"));
        assert!(unit.ends_with(Path::new("bridge/units/swarm-alice.service")));
        assert!(std::fs::read_to_string(&unit).unwrap().contains("--headless"));
        assert!(install_hint("alice").contains("systemctl enable --now swarm-alice.service"));
        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn unit_text_with_bridge_emits_flag_only_when_requested() {
        let ws = Path::new("/srv/ws");
        let exe = path(ws, "discord");
        let with = unit_text_with_bridge("discord", &exe, ws, true);
        assert!(with.contains("--headless --bridge --workspace \"/srv/ws\""), "{with}");
        let without = unit_text_with_bridge("discord", &exe, ws, false);
        assert!(without.contains("--headless --workspace \"/srv/ws\""), "{without}");
        assert!(!without.contains("--bridge"), "{without}");
    }

    #[test]
    fn write_unit_adds_bridge_only_when_agent_defines_bridge_port() {
        let ws = temp_ws("unit-bridge");
        let _ = std::fs::remove_dir_all(&ws);

        write_json_atomic(&claude_settings_path(&ws, "discord"), &json!({ "env": {} })).unwrap();
        templates::stamp_with_port(
            &ws,
            "discord",
            Runner::Claude,
            "discord",
            Some("discord"),
            Some(3011),
        )
        .unwrap();
        let with_unit = write_unit(&ws, "discord", &path(&ws, "discord")).unwrap();
        let with_text = std::fs::read_to_string(&with_unit).unwrap();
        assert!(with_text.contains("--headless --bridge --workspace"), "{with_text}");

        write_json_atomic(&claude_settings_path(&ws, "coder"), &json!({ "env": {} })).unwrap();
        let without_unit = write_unit(&ws, "coder", &path(&ws, "coder")).unwrap();
        let without_text = std::fs::read_to_string(&without_unit).unwrap();
        assert!(without_text.contains("--headless --workspace"), "{without_text}");
        assert!(!without_text.contains("--bridge"), "{without_text}");

        let _ = std::fs::remove_dir_all(&ws);
    }
}
