//! `arena` (AgentArena) : exécuteur des tours du runner `arena`.

use super::path_lookup::Lookup;
use std::path::PathBuf;

/// Emplacement du déploiement Linux d'AgentArena (`deploy-server.sh`).
const DEPLOYED: &str = "/opt/agent-arena/bin/arena";

/// `arena` : `ARENA_BIN`, binaire déployé (`/opt/agent-arena/bin/arena`, Linux), puis le PATH.
pub fn arena_binary() -> PathBuf {
    arena_binary_in(&Lookup::from_env())
}

/// [`arena_binary`] sur un environnement injecté.
pub fn arena_binary_in(env: &Lookup<'_>) -> PathBuf {
    if let Some(bin) = env.non_empty_var("ARENA_BIN") {
        return PathBuf::from(bin);
    }
    if !env.windows {
        let deployed = PathBuf::from(DEPLOYED);
        if deployed.is_file() {
            return deployed;
        }
    }
    let names: &[&str] = if env.windows { &["arena.exe", "arena"] } else { &["arena"] };
    env.on_path(names).unwrap_or_else(|| PathBuf::from("arena"))
}

#[cfg(test)]
mod tests {
    use super::arena_binary_in;
    use crate::binaries::path_lookup::Lookup;
    use std::path::PathBuf;

    fn lookup<'a>(var: &'a dyn Fn(&str) -> Option<String>) -> Lookup<'a> {
        Lookup {
            var,
            path: None,
            appdata: None,
            localappdata: None,
            home: PathBuf::from("/nulle-part"),
            windows: true,
        }
    }

    #[test]
    fn arena_bin_prime_puis_nom_nu() {
        let with = |k: &str| (k == "ARENA_BIN").then(|| "/x/arena".to_string());
        assert_eq!(arena_binary_in(&lookup(&with)), PathBuf::from("/x/arena"));
        let none = |_: &str| None;
        assert_eq!(arena_binary_in(&lookup(&none)), PathBuf::from("arena"));
    }
}
