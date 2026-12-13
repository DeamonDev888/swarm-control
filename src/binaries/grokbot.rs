//! Binaire Grokbot CLI (`grokbot`, ou repli sur `grok`).

use super::path_lookup::Lookup;
use std::path::PathBuf;

/// `grokbot` : `GROKBOT_BIN`, emplacements d'installation courants, puis le PATH (`grokbot`, puis `grok`).
pub fn grokbot_binary() -> PathBuf {
    grokbot_binary_in(&Lookup::from_env())
}

/// [`grokbot_binary`] sur un environnement injecté (les tests ne posent pas de variable).
pub fn grokbot_binary_in(env: &Lookup<'_>) -> PathBuf {
    if let Some(bin) = env.non_empty_var("GROKBOT_BIN") {
        return PathBuf::from(bin);
    }
    for installed in default_install_exes(env) {
        if installed.is_file() {
            return installed;
        }
    }
    let names: &[&str] = if env.windows {
        &["grokbot.exe", "grokbot.cmd", "grokbot", "grok.exe", "grok.cmd", "grok"]
    } else {
        &["grokbot", "grok"]
    };
    env.on_path(names).unwrap_or_else(|| PathBuf::from("grokbot"))
}

fn default_install_exes(env: &Lookup<'_>) -> Vec<PathBuf> {
    if env.windows {
        let mut out = vec![
            env.home.join(".grokbot").join("bin").join("grokbot.exe"),
            env.home.join(".cargo").join("bin").join("grokbot.exe"),
        ];
        if let Some(local) = env.localappdata.as_deref() {
            out.push(PathBuf::from(local).join("Programs").join("grokbot").join("grokbot.exe"));
        }
        let roaming = env
            .appdata
            .as_deref()
            .map(PathBuf::from)
            .unwrap_or_else(|| env.home.join("AppData").join("Roaming"));
        out.push(roaming.join("npm").join("grokbot.cmd"));
        out.push(roaming.join("npm").join("grok.cmd"));
        out
    } else {
        vec![
            env.home.join(".grokbot").join("bin").join("grokbot"),
            env.home.join(".cargo").join("bin").join("grokbot"),
            env.home.join(".local").join("bin").join("grokbot"),
            env.home.join(".local").join("bin").join("grok"),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::grokbot_binary_in;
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
    fn grokbot_bin_env_wins_over_disk_and_path() {
        let root = temp_dir("gb-bin");
        fake_exe(&root, "grokbot.exe");
        let with_var = |name: &str| (name == "GROKBOT_BIN").then(|| "C:/custom/grokbot".into());
        assert_eq!(
            grokbot_binary_in(&env_with(&root, &with_var, None, Some(path_of(&[&root])), true)),
            PathBuf::from("C:/custom/grokbot")
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn path_lookup_prefers_grokbot_over_grok_and_falls_back_to_bare() {
        let root = temp_dir("gb-path");
        let env = env_with(&root, &|_| None, None, Some(path_of(&[&root])), false);
        assert_eq!(grokbot_binary_in(&env), PathBuf::from("grokbot"));

        let grok = fake_exe(&root, "grok");
        assert_eq!(grokbot_binary_in(&env), grok);

        let grokbot = fake_exe(&root, "grokbot");
        assert_eq!(grokbot_binary_in(&env), grokbot);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn real_resolver_agrees_with_injected_lookup() {
        assert_eq!(super::grokbot_binary(), grokbot_binary_in(&Lookup::from_env()));
    }
}
