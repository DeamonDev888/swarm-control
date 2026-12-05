//! `AutoClaw2` (AutoClaw, Z.AI) : l'application de bureau et le moteur d'agent `zcode`
//! qu'elle embarque — exécuteur des tours du runner `autoclaw`.
//!
//! Le binaire sert deux fois : lancé tel quel (avec `ZWORK_USER_DATA`), c'est la fenêtre
//! d'un profil ; lancé avec `ELECTRON_RUN_AS_NODE=1` et `zcode.cjs` en argument, c'est le
//! moteur d'agent en mode headless (`zcode -p <prompt> --json`).

use super::path_lookup::Lookup;
use std::path::PathBuf;

/// Dossiers d'installation par défaut (Windows) : `%LOCALAPPDATA%\Programs\AutoClaw2`
/// et `..\Program Files\AutoClaw2` (segments séparés pour que les tests multi-OS fonctionnent).
const WIN_DIRS: [&[&str]; 2] = [&["Programs", "AutoClaw2"], &["..", "Program Files", "AutoClaw2"]];

fn join_segments(base: &std::path::Path, segments: &[&str]) -> PathBuf {
    segments.iter().fold(base.to_path_buf(), |p, seg| p.join(seg))
}

/// `AutoClaw2` : `AUTOCLAW_BIN`, emplacements d'installation, puis le PATH.
pub fn autoclaw_binary() -> PathBuf {
    autoclaw_binary_in(&Lookup::from_env())
}

/// [`autoclaw_binary`] sur un environnement injecté.
pub fn autoclaw_binary_in(env: &Lookup<'_>) -> PathBuf {
    if let Some(bin) = env.non_empty_var("AUTOCLAW_BIN") {
        return PathBuf::from(bin);
    }
    if env.windows {
        if let Some(local) = env.localappdata.as_deref() {
            let local_path = PathBuf::from(local);
            for dir in WIN_DIRS {
                let candidate = join_segments(&local_path, dir).join("AutoClaw2.exe");
                if candidate.is_file() {
                    return candidate;
                }
            }
        }
        let home_local = env.home.join("AppData").join("Local");
        for dir in WIN_DIRS {
            let candidate = join_segments(&home_local, dir).join("AutoClaw2.exe");
            if candidate.is_file() {
                return candidate;
            }
        }
    } else if cfg!(target_os = "macos") {
        for app in ["/Applications/AutoClaw2.app", "~/Applications/AutoClaw2.app"] {
            let base = if let Some(rest) = app.strip_prefix("~/") {
                env.home.join(rest)
            } else {
                PathBuf::from(app)
            };
            let candidate = base.join("Contents").join("MacOS").join("AutoClaw2");
            if candidate.is_file() {
                return candidate;
            }
        }
    }
    let names: &[&str] =
        if env.windows { &["AutoClaw2.exe", "autoclaw2.exe"] } else { &["AutoClaw2", "autoclaw2"] };
    env.on_path(names)
        .unwrap_or_else(|| PathBuf::from(if env.windows { "AutoClaw2.exe" } else { "AutoClaw2" }))
}

/// `zcode.cjs` : `AUTOCLAW_ENGINE`, sinon le moteur embarqué à côté du binaire
/// (`resources/vendor/zcode/zcode.cjs`, ou dans le `.app` sous macOS).
pub fn autoclaw_engine() -> PathBuf {
    autoclaw_engine_in(&Lookup::from_env(), &autoclaw_binary())
}

/// [`autoclaw_engine`] sur un environnement injecté, pour un binaire donné.
pub fn autoclaw_engine_in(env: &Lookup<'_>, bin: &std::path::Path) -> PathBuf {
    if let Some(engine) = env.non_empty_var("AUTOCLAW_ENGINE") {
        return PathBuf::from(engine);
    }
    let bundled = |resources: PathBuf| resources.join("vendor").join("zcode").join("zcode.cjs");
    if cfg!(target_os = "macos") {
        if let Some(contents) = bin.ancestors().nth(3) {
            let candidate = bundled(contents.join("Resources").join("app"));
            if candidate.is_file() {
                return candidate;
            }
        }
    }
    let Some(dir) = bin.parent() else {
        return bundled(PathBuf::from("resources"));
    };
    bundled(dir.join("resources"))
}

/// Version affichée par l'application (fichier `version` posé par l'installeur Windows),
/// sans rien lancer.
pub fn installed_version(bin: &std::path::Path) -> Option<String> {
    let file = bin.parent()?.join("version");
    std::fs::read_to_string(file).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use super::{autoclaw_binary_in, autoclaw_engine_in, installed_version};
    use crate::binaries::path_lookup::Lookup;
    use crate::binaries::path_lookup::tests::{fake_exe, temp_dir};
    use std::path::PathBuf;

    fn lookup<'a>(
        var: &'a dyn Fn(&str) -> Option<String>,
        local: Option<&std::path::Path>,
        windows: bool,
    ) -> Lookup<'a> {
        Lookup {
            var,
            path: None,
            appdata: None,
            localappdata: local.map(|p| p.as_os_str().to_os_string()),
            home: PathBuf::from("/nulle-part"),
            windows,
        }
    }

    #[test]
    fn la_variable_autoclaw_bin_prime_et_le_moteur_suit_le_binaire() {
        let with = |k: &str| (k == "AUTOCLAW_BIN").then(|| "/x/AutoClaw2.exe".to_string());
        let none = |_: &str| None;
        let l = lookup(&with, None, true);
        assert_eq!(autoclaw_binary_in(&l), PathBuf::from("/x/AutoClaw2.exe"));
        assert_eq!(
            autoclaw_engine_in(&l, Path::new("/x/AutoClaw2.exe")),
            PathBuf::from("/x/resources/vendor/zcode/zcode.cjs")
        );
        let engine = |k: &str| (k == "AUTOCLAW_ENGINE").then(|| "/e/zcode.cjs".to_string());
        let l = lookup(&engine, None, true);
        assert_eq!(
            autoclaw_engine_in(&l, Path::new("/x/AutoClaw2.exe")),
            PathBuf::from("/e/zcode.cjs")
        );
        // Rien : nom nu, pas de recherche sur disque.
        assert_eq!(autoclaw_binary_in(&lookup(&none, None, true)), PathBuf::from("AutoClaw2.exe"));
    }

    #[test]
    fn le_binaire_est_cherche_dans_localappdata_puis_le_home() {
        let none = |_: &str| None;
        let root = temp_dir("autoclaw");
        let local = root.join("Local");
        let exe = fake_exe(&local.join("Programs").join("AutoClaw2"), "AutoClaw2.exe");
        assert_eq!(autoclaw_binary_in(&lookup(&none, Some(&local), true)), exe);
        // Sans LOCALAPPDATA : repli sur `<home>/AppData/Local`.
        let home = root.join("home");
        let mut l = lookup(&none, None, true);
        l.home = home.clone();
        let exe2 = fake_exe(
            &home.join("AppData").join("Local").join("Programs").join("AutoClaw2"),
            "AutoClaw2.exe",
        );
        assert_eq!(autoclaw_binary_in(&l), exe2);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn la_version_lue_est_celle_du_fichier_version() {
        let root = temp_dir("version");
        let bin = fake_exe(&root, "AutoClaw2.exe");
        assert_eq!(installed_version(&bin), None);
        std::fs::write(root.join("version"), "44.7.0\n").unwrap();
        assert_eq!(installed_version(&bin).as_deref(), Some("44.7.0"));
        let _ = std::fs::remove_dir_all(&root);
    }

    use std::path::Path;
}
