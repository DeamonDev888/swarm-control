//! Découverte des agents résidents annoncés dans le registre LiteMCP.
//!
//! LiteMCP publie `%TEMP%/litemcp-registry/<nom>.json` à chaque `announce()` :
//! `{name, addr, port, pid, instance, exe, args, cwd, ts}`. Les agents de swarm-control
//! s'appellent `swarm-<agent>` ; ce module les rend utilisables par la TUI et, plus tard,
//! par l'injection automatique des pairs dans la configuration MCP.

use crate::process;
use litemcp::registry::{Announcement, announcements};
use serde::Serialize;

/// Un agent résident vu dans le registre.
#[derive(Clone, Debug, Serialize)]
pub struct Peer {
    /// Nom complet annoncé (`swarm-alice`).
    pub name: String,
    /// Nom de l'agent (`alice`).
    pub agent: String,
    /// URL MCP (`http://127.0.0.1:<port>/mcp`).
    pub url: String,
    pub pid: u32,
    /// Le PID annoncé est-il vivant ?
    pub alive: bool,
}

/// Tous les `swarm-*` du registre, triés par nom. Une annonce illisible est ignorée.
pub fn discover() -> Vec<Peer> {
    all().into_iter().filter(|p| !p.is_instance()).collect()
}

/// Les instances d'administration annoncées (`swarm-control-N`).
pub fn instances() -> Vec<Peer> {
    all().into_iter().filter(Peer::is_instance).collect()
}

fn all() -> Vec<Peer> {
    from_announcements(announcements())
}

/// Garde les `swarm-*`. L'adresse est celle que l'annonce publie : un agent qui écoute sur
/// une adresse précise du réseau n'est pas joignable en `127.0.0.1`.
fn from_announcements(found: Vec<Announcement>) -> Vec<Peer> {
    let found: Vec<Announcement> =
        found.into_iter().filter(|a| a.name.starts_with("swarm-")).collect();
    found
        .into_iter()
        .map(|a| Peer {
            agent: a.name["swarm-".len()..].to_string(),
            url: a.url(),
            pid: a.pid.unwrap_or(0),
            // Un PID à la fois, au doute réputé vivant : l'annonce (format LiteMCP) ne porte pas
            // d'heure de démarrage à comparer, et la connexion tranchera.
            alive: a.pid.is_some_and(process::pid_alive),
            name: a.name,
        })
        .collect()
}

/// L'agent résident `agent` (le premier vivant, sinon le premier annoncé).
pub fn find(agent: &str) -> Option<Peer> {
    let mut matches: Vec<Peer> = discover().into_iter().filter(|p| p.agent == agent).collect();
    let alive = matches.iter().position(|p| p.alive);
    match alive {
        Some(i) => Some(matches.swap_remove(i)),
        None => matches.into_iter().next(),
    }
}

impl Peer {
    /// Annonce d'une instance d'administration (`swarm-control-N`).
    pub fn is_instance(&self) -> bool {
        self.name
            .strip_prefix("swarm-control-")
            .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
    }
}

#[cfg(test)]
mod tests {
    use super::{Peer, from_announcements};
    use litemcp::registry::announcements_in;

    /// Lit ces fichiers comme un dossier d'annonces, dans un dossier privé jetable.
    fn read(tag: &str, files: &[(&str, &str)]) -> Vec<Peer> {
        let dir = std::env::temp_dir().join(format!("swarm-peer-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        for (name, body) in files {
            std::fs::write(dir.join(name), body).unwrap();
        }
        let peers = from_announcements(announcements_in(&dir));
        let _ = std::fs::remove_dir_all(&dir);
        peers
    }

    #[test]
    fn reads_the_announced_address() {
        let peers = read(
            "adresse",
            &[
                // Un PID impossible (au-delà de `pid_max` Linux) : jamais vivant.
                ("swarm-alice.json", r#"{"addr":"0.0.0.0:23082","port":23082,"pid":2000000000}"#),
                ("swarm-bob.json", r#"{"addr":"192.168.1.9:23083","port":23083}"#),
                ("swarm-carol.json", r#"{"port":23084}"#),
            ],
        );
        let urls: Vec<_> = peers.iter().map(|p| (p.agent.as_str(), p.url.as_str())).collect();
        assert_eq!(
            urls,
            [
                ("alice", "http://127.0.0.1:23082/mcp"),
                ("bob", "http://192.168.1.9:23083/mcp"),
                ("carol", "http://127.0.0.1:23084/mcp"),
            ]
        );
        assert!(peers.iter().all(|p| !p.alive));
    }

    #[test]
    fn ignores_other_servers_and_broken_files() {
        let peers = read(
            "autres",
            &[
                ("litemcp-test.json", r#"{"port":1,"pid":1}"#),
                ("swarm-casse.json", "pas du json"),
                ("swarm-sans-port.json", r#"{"pid":1}"#),
            ],
        );
        assert!(peers.is_empty(), "{peers:?}");
    }

    /// Témoins de la 0.1.2 (TODO-TESTS §2) : LiteMCP annonce `{name, addr, port, pid,
    /// instance, exe, args, cwd, ts, version}` ; les champs en trop sont ignorés.
    #[test]
    fn une_annonce_de_la_0_1_2_est_lue_nom_port_et_pid() {
        let names = ["swarm-alice.json", "swarm-bob.json", "swarm-control-1.json"];
        let bodies = names.map(|name| {
            std::fs::read_to_string(crate::temoins::path(&format!("litemcp-registry/{name}")))
                .unwrap()
        });
        let files: Vec<(&str, &str)> =
            names.iter().zip(&bodies).map(|(name, body)| (*name, body.as_str())).collect();
        let peers = read("temoins", &files);
        for (p, (agent, port)) in peers.iter().zip([("alice", 23081), ("bob", 23082)]) {
            assert_eq!(p.name, format!("swarm-{agent}"));
            assert_eq!(p.agent, agent);
            assert_eq!(p.url, format!("http://127.0.0.1:{port}/mcp"));
            assert_eq!(p.pid, 28936);
            assert!(!p.is_instance(), "un agent, pas une instance");
        }
        let instance = &peers[2];
        assert_eq!(instance.name, "swarm-control-1");
        assert!(instance.is_instance());
        assert_eq!(instance.url, "http://127.0.0.1:57522/mcp");
    }
}
