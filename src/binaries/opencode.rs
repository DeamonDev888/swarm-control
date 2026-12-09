//! Binaire OpenCode CLI (`opencode`).

use super::path_lookup::Lookup;
use std::path::PathBuf;

/// `opencode` : `OPENCODE_BIN`, emplacements d'installation courants, puis le PATH.
pub fn opencode_binary() -> PathBuf {
    opencode_binary_in(&Lookup::from_env())
}

/// [`opencode_binary`] sur un environnement injecté (les tests ne posent pas de variable).
///
/// Ordre : `OPENCODE_BIN` non vide → emplacements d'installation courants (`~/.opencode/bin/opencode`
/// ou `%APPDATA%\npm\opencode.cmd` sous Windows, `~/.opencode/bin/opencode` et `~/.local/bin/opencode`
/// ailleurs, seulement s'ils existent) → dans le PATH `opencode.exe`, `opencode.cmd`, `opencode`
/// (Windows) ou `opencode` (ailleurs) → le nom nu `opencode`, résolu par le shell au lancement.
pub fn opencode_binary_in(env: &Lookup<'_>) -> PathBuf {
    if let Some(bin) = env.non_empty_var("OPENCODE_BIN") {
        return PathBuf::from(bin);
    }
    for installed in default_install_exes(env) {
        if installed.is_file() {
            return installed;
        }
    }
    let names: &[&str] =
        if env.windows { &["opencode.exe", "opencode.cmd", "opencode"] } else { &["opencode"] };
    env.on_path(names).unwrap_or_else(|| PathBuf::from("opencode"))
}

/// Emplacements posés par les installeurs courants d'OpenCode (script officiel, npm global).
fn default_install_exes(env: &Lookup<'_>) -> Vec<PathBuf> {
    if env.windows {
        let mut out = vec![env.home.join(".opencode").join("bin").join("opencode.exe")];
        let roaming = env
            .appdata
            .as_deref()
            .map(PathBuf::from)
            .unwrap_or_else(|| env.home.join("AppData").join("Roaming"));
        out.push(roaming.join("npm").join("opencode.cmd"));
        out
    } else {
        vec![
            env.home.join(".opencode").join("bin").join("opencode"),
            env.home.join(".local").join("bin").join("opencode"),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::{default_install_exes, opencode_binary_in};
    use crate::binaries::path_lookup::Lookup;
    use crate::binaries::path_lookup::tests::{fake_exe, path_of, temp_dir};
    use std::ffi::OsString;
    use std::path::{Path, PathBuf};

    fn env_with<'a>(
        home: &'a Path,
        vars: &'a dyn Fn(&str) -> Option<String>,
        appdata: Option<OsString>,
        path: Option<OsString>,
        windows: bool,
    ) -> Lookup<'a> {
        Lookup { var: vars, path, appdata, localappdata: None, home: home.to_path_buf(), windows }
    }

    #[test]
    fn opencode_bin_env_wins_over_disk_and_path() {
        let root = temp_dir("oc-bin");
        let installed =
            default_install_exes(&env_with(&root, &|_| None, None, None, true))[0].clone();
        fake_exe(installed.parent().unwrap(), "opencode.exe");
        fake_exe(&root, "opencode.exe");
        let with_var = |name: &str| (name == "OPENCODE_BIN").then(|| "C:/custom/opencode".into());
        assert_eq!(
            opencode_binary_in(&env_with(&root, &with_var, None, Some(path_of(&[&root])), true)),
            PathBuf::from("C:/custom/opencode")
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn on_windows_installer_and_npm_locations_are_checked_before_path() {
        let root = temp_dir("oc-win-inst");
        let appdata = root.join("roaming");
        let npm = fake_exe(&appdata.join("npm"), "opencode.cmd");
        fake_exe(&root, "opencode.exe");
        let env = env_with(
            &root,
            &|_| None,
            Some(appdata.clone().into_os_string()),
            Some(path_of(&[&root])),
            true,
        );
        assert_eq!(opencode_binary_in(&env), npm);

        let native = fake_exe(&root.join(".opencode").join("bin"), "opencode.exe");
        assert_eq!(opencode_binary_in(&env), native);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn on_windows_path_prefers_exe_then_cmd_then_bare() {
        let root = temp_dir("oc-win-ext");
        let env = env_with(&root, &|_| None, None, Some(path_of(&[&root])), true);
        assert_eq!(opencode_binary_in(&env), PathBuf::from("opencode"));

        let bare = fake_exe(&root, "opencode");
        assert_eq!(opencode_binary_in(&env), bare);

        let cmd = fake_exe(&root, "opencode.cmd");
        assert_eq!(opencode_binary_in(&env), cmd);

        let exe = fake_exe(&root, "opencode.exe");
        assert_eq!(opencode_binary_in(&env), exe);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn on_unix_checks_dot_opencode_then_dot_local_then_path() {
        let root = temp_dir("oc-unix");
        let on_path = fake_exe(&root, "opencode");
        let env = env_with(&root, &|_| None, None, Some(path_of(&[&root])), false);
        assert_eq!(opencode_binary_in(&env), on_path);

        let local = fake_exe(&root.join(".local").join("bin"), "opencode");
        assert_eq!(opencode_binary_in(&env), local);

        let dot_oc = fake_exe(&root.join(".opencode").join("bin"), "opencode");
        assert_eq!(opencode_binary_in(&env), dot_oc);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn real_resolver_agrees_with_injected_lookup() {
        assert_eq!(super::opencode_binary(), opencode_binary_in(&Lookup::from_env()));
    }
}
