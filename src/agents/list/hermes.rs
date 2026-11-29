//! Inventaire des agents Hermes : `profiles/*/config.yaml`.

use super::info::AgentInfo;
use crate::agents::Runner;
use crate::agents::hermes::{yaml_mcp_servers, yaml_model};
use crate::agents::name::validate_name;
use crate::config;
use std::path::Path;

pub fn scan() -> Vec<AgentInfo> {
    scan_in(&config::native_hermes_home())
}

pub(crate) fn scan_in(home: &Path) -> Vec<AgentInfo> {
    let Ok(entries) = std::fs::read_dir(home.join("profiles")) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let dir = entry.path();
            if !dir.join("config.yaml").is_file() || validate_name(&name).is_err() {
                return None;
            }
            let yaml = std::fs::read_to_string(dir.join("config.yaml")).unwrap_or_default();
            let soul = std::fs::metadata(dir.join("SOUL.md"));
            Some(AgentInfo {
                runner: Runner::Hermes,
                model: yaml_model(&yaml).unwrap_or_else(|| "unknown".into()),
                mcp_servers: yaml_mcp_servers(&yaml),
                prompt_bytes: soul.as_ref().map(|m| m.len()).unwrap_or(0),
                missing_config: soul.is_err(),
                name,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::scan_in;
    use crate::agents::Runner;
    use crate::temoins;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    static SEQ: AtomicU32 = AtomicU32::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir()
                .join(format!("swarm-list-hermes-{tag}-{}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn ecrire(file: &PathBuf, contenu: &str) {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, contenu).unwrap();
    }

    /// Témoin de la 0.1.2 (TODO-TESTS §2) : le profil `bob` est relu avec `MiniMax-M3` et la
    /// taille de son `SOUL.md`, sans serveur MCP configuré.
    #[test]
    fn les_profils_de_la_0_1_2_sont_inventories() {
        let home = TempDir::new("temoins");
        temoins::copy_tree("hermes-home", &home.0);
        let listed = scan_in(&home.0);
        assert_eq!(listed.len(), 1, "{listed:?}");
        let bob = &listed[0];
        assert_eq!((bob.name.as_str(), bob.runner), ("bob", Runner::Hermes));
        assert_eq!(bob.model, "MiniMax-M3");
        assert!(bob.mcp_servers.is_empty(), "{:?}", bob.mcp_servers);
        assert!(!bob.missing_config);
        assert_eq!(
            bob.prompt_bytes,
            std::fs::metadata(temoins::path("hermes-home/profiles/bob/SOUL.md")).unwrap().len()
        );
    }

    #[test]
    fn un_profil_sans_soul_est_signale_et_les_noms_invalides_sont_ignores() {
        let home = TempDir::new("formes");
        let profiles = home.0.join("profiles");
        ecrire(
            &profiles.join("alpha").join("config.yaml"),
            "model:\n  default: glm-5.3-flash\nmcp_servers:\n  memory:\n    url: http://x\n",
        );
        ecrire(&profiles.join("mauvais nom").join("config.yaml"), "model:\n  default: x\n");
        ecrire(&profiles.join("sansconfig").join("SOUL.md"), "Tu es SansConfig.");

        let listed = scan_in(&home.0);
        assert_eq!(listed.len(), 1, "{listed:?}");
        let alpha = &listed[0];
        assert_eq!(alpha.name, "alpha");
        assert_eq!(alpha.model, "glm-5.3-flash");
        assert_eq!(alpha.mcp_servers, ["memory"]);
        assert!(alpha.missing_config, "alpha : pas de SOUL.md");
        assert_eq!(alpha.prompt_bytes, 0);
    }
}
