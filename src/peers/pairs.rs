//! Pairs automatiques : les autres agents résidents **vivants** du registre.
//!
//! Chaque pair devient un serveur MCP nommé comme son agent : le modèle peut
//! appeler `bob.ask` sans configuration manuelle. Ce module ne lit ni n'écrit
//! aucun fichier ; il rend la section des pairs, que `agents::peers` n'insère dans
//! la configuration de l'agent que sur un nom libre — la priorité reste aux serveurs
//! déjà déclarés par l'utilisateur.

use super::Peer;
use super::discover;
use super::url;
use serde_json::{Map, Value, json};

/// Serveurs des pairs vivants, triés par nom d'agent, sans `exclude` (l'agent
/// lui-même) ni les annonces mortes ou dont l'URL est illisible.
pub fn servers(exclude: &str) -> Map<String, Value> {
    from_peers(discover(), exclude)
}

fn from_peers(peers: Vec<Peer>, exclude: &str) -> Map<String, Value> {
    let mut peers = peers;
    peers.sort_by(|a, b| a.agent.cmp(&b.agent));
    let mut out = Map::new();
    for peer in peers {
        if !peer.alive || peer.agent.is_empty() || peer.agent == exclude {
            continue;
        }
        if url::parse(&peer.url).is_none() {
            continue;
        }
        out.insert(peer.agent, json!({ "url": peer.url }));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::from_peers;
    use crate::peers::Peer;
    use serde_json::Map;

    fn peer(agent: &str, url: &str, alive: bool) -> Peer {
        Peer { name: format!("swarm-{agent}"), agent: agent.into(), url: url.into(), pid: 1, alive }
    }

    fn names(servers: &Map<String, serde_json::Value>) -> Vec<&str> {
        servers.keys().map(String::as_str).collect()
    }

    #[test]
    fn excludes_the_agent_itself() {
        let peers = vec![
            peer("alice", "http://127.0.0.1:23080/mcp", true),
            peer("bob", "http://127.0.0.1:23081/mcp", true),
        ];
        let servers = from_peers(peers, "alice");
        assert_eq!(names(&servers), ["bob"]);
    }

    #[test]
    fn ignores_a_dead_peer() {
        let peers = vec![
            peer("bob", "http://127.0.0.1:23081/mcp", false),
            peer("carl", "http://127.0.0.1:23082/mcp", true),
        ];
        let servers = from_peers(peers, "alice");
        assert_eq!(names(&servers), ["carl"]);
    }

    #[test]
    fn sorts_by_agent_name() {
        let peers = vec![
            peer("carl", "http://127.0.0.1:23082/mcp", true),
            peer("bob", "http://127.0.0.1:23081/mcp", true),
            peer("alice", "http://127.0.0.1:23080/mcp", true),
        ];
        let servers = from_peers(peers, "");
        assert_eq!(names(&servers), ["alice", "bob", "carl"]);
    }

    #[test]
    fn ignores_a_malformed_url() {
        let peers = vec![
            peer("bob", "pas-une-url", true),
            peer("carl", "http://127.0.0.1:23082/mcp", true),
        ];
        let servers = from_peers(peers, "alice");
        assert_eq!(names(&servers), ["carl"]);
    }
}
