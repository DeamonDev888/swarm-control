//! Configuration MCP d'un agent : ses serveurs persistants + les pairs vivants.
//!
//! Réécrite au démarrage de la résidence et au début de chaque tour : un pair
//! démarré plus tard entre dans la config au tour suivant, un pair arrêté en
//! sort. Chaque runner garde son format :
//!
//! - Claude : `.mcp.<agent>.json` (`mcpServers`), à partir de
//!   `enabledMcpjsonServers` (à défaut, tous les serveurs du `.mcp.json`) ;
//! - Hermes : section `mcp_servers:` du `config.yaml` du profil ;
//! - Antigravity : `.agents/mcp_config.json` du workspace.
//!
//! Un fichier de trace par emplacement retient les serveurs injectés au passage
//! précédent : un serveur de l'utilisateur n'est jamais écrasé, et un pair
//! arrêté n'est pas pris pour un serveur persistant.

use super::Runner;
use super::files::io;
use super::hermes::mcp::{render_body, write_blocks};
use super::hermes::yaml::mcp_blocks;
use super::mcp::{existing_mcp_servers, servers_in};
use super::paths::{
    claude_mcp_path, claude_settings_path, grokbot_mcp_path, grokbot_settings_path,
    hermes_profile_dir, opencode_mcp_path, opencode_settings_path,
};
use crate::peers::pairs;
use crate::store::{read_existing, read_json, write_json_atomic};
use serde_json::{Map, Value, json};
use std::collections::HashSet;
use std::path::Path;

/// Trace des serveurs injectés au passage précédent.
const INJECTED: &str = ".swarm-peers.json";

/// Réécrit la config MCP de `agent` avec ses serveurs persistants + les pairs
/// vivants. Un agent inexistant est laissé tranquille.
pub fn refresh(ws: &Path, runner: Runner, agent: &str) -> Result<(), String> {
    if !super::exists_for(ws, agent, runner) {
        return Ok(());
    }
    match runner {
        Runner::Claude => claude(ws, agent),
        Runner::Hermes => hermes(ws, agent),
        Runner::Antigravity => antigravity(ws, agent),
        // Les serveurs MCP d'un agent autoclaw se règlent dans son dossier de données zcode.
        Runner::Autoclaw => Ok(()),
        Runner::Opencode => opencode(ws, agent),
        Runner::Grokbot => grokbot(ws, agent),
    }
}

fn grokbot(ws: &Path, agent: &str) -> Result<(), String> {
    let mcp_path = grokbot_mcp_path(ws, agent);
    let injected_path = mcp_path.with_file_name(format!(".swarm-peers.{agent}.json"));
    let settings_path = grokbot_settings_path(ws, agent);
    refresh_mcp_json(ws, agent, &mcp_path, &injected_path, &settings_path)
}

fn opencode(ws: &Path, agent: &str) -> Result<(), String> {
    let mcp_path = opencode_mcp_path(ws, agent);
    let injected_path = mcp_path.with_file_name(format!(".swarm-peers.{agent}.json"));
    let settings_path = opencode_settings_path(ws, agent);
    refresh_mcp_json(ws, agent, &mcp_path, &injected_path, &settings_path)
}

fn claude_injected_path(ws: &Path, agent: &str) -> std::path::PathBuf {
    claude_mcp_path(ws, agent).with_file_name(format!(".swarm-peers.{agent}.json"))
}

fn claude(ws: &Path, agent: &str) -> Result<(), String> {
    let mcp_path = claude_mcp_path(ws, agent);
    let injected_path = claude_injected_path(ws, agent);
    let settings_path = claude_settings_path(ws, agent);
    refresh_mcp_json(ws, agent, &mcp_path, &injected_path, &settings_path)
}

fn refresh_mcp_json(
    ws: &Path,
    agent: &str,
    mcp_path: &Path,
    injected_path: &Path,
    settings_path: &Path,
) -> Result<(), String> {
    let prev_injected: HashSet<String> = read_json(injected_path)
        .and_then(|doc| doc.as_array().cloned())
        .map(|names| names.iter().filter_map(Value::as_str).map(String::from).collect())
        .unwrap_or_default();
    let existing_mcp: Map<String, Value> = servers_in(mcp_path)?;

    let settings = read_existing(settings_path)?.unwrap_or(Value::Null);
    let global = existing_mcp_servers(ws)?;
    let mut persistent: Map<String, Value> =
        match settings.get("enabledMcpjsonServers").and_then(Value::as_array) {
            Some(names) => names
                .iter()
                .filter_map(Value::as_str)
                .filter_map(|name| global.get(name).map(|cfg| (name.to_string(), cfg.clone())))
                .collect(),
            None => global.clone(),
        };
    for (k, v) in existing_mcp {
        if !prev_injected.contains(&k) && !global.contains_key(&k) {
            persistent.entry(k).or_insert(v);
        }
    }
    let mut added = Vec::new();
    let expose = settings.get("exposePeers").and_then(Value::as_bool).unwrap_or(true);
    if expose {
        for (name, cfg) in pairs::servers(agent) {
            if persistent.contains_key(&name) {
                continue;
            }
            persistent.insert(name.clone(), cfg);
            added.push(name);
        }
    }
    write_json_atomic(injected_path, &json!(added)).map_err(io)?;
    write_json_atomic(mcp_path, &json!({ "mcpServers": persistent })).map_err(io)
}

fn hermes_expose_peers(yaml: &str) -> bool {
    !yaml.lines().any(|line| {
        let t = line.trim();
        t == "expose_peers: false" || t == "peers: none"
    })
}

fn hermes(_ws: &Path, agent: &str) -> Result<(), String> {
    let dir = hermes_profile_dir(agent);
    let current = std::fs::read_to_string(dir.join("config.yaml")).unwrap_or_default();
    let injected = injected(&dir);
    let mut blocks: Vec<(String, Vec<String>)> =
        mcp_blocks(&current).into_iter().filter(|(name, _)| !injected.contains(name)).collect();
    let mut added = Vec::new();
    if hermes_expose_peers(&current) {
        for (name, cfg) in pairs::servers(agent) {
            if blocks.iter().any(|(known, _)| known == &name) {
                continue;
            }
            blocks.push((name.clone(), render_body(&cfg)));
            added.push(name);
        }
    }
    remember(&dir, &added)?;
    write_blocks(&dir, &blocks)
}

fn antigravity(ws: &Path, _agent: &str) -> Result<(), String> {
    let dir = ws.join(".agents");
    let path = dir.join("mcp_config.json");
    let injected = injected(&dir);
    let mut servers: Map<String, Value> = servers_in(&path)?;
    servers.retain(|name, _| !injected.contains(name));
    let mut added = Vec::new();
    // Serveurs HTTP du `.mcp.json` avec des `${VAR}` dans `headers` : on génère
    // automatiquement l'entrée stdio vers `swarm-control mcp-proxy` afin que chaque
    // agent Antigravity résolve ses propres variables d'environnement au runtime.
    for (name, cfg) in existing_mcp_servers(ws)? {
        if servers.contains_key(&name) {
            continue;
        }
        if let Some(proxy_cfg) = antigravity_proxy_entry(&cfg) {
            servers.insert(name.clone(), proxy_cfg);
            added.push(name);
        }
    }
    // Fichier partagé par les agents du workspace : on n'exclut personne, sinon le
    // dernier rafraîchissement retirerait son propre serveur aux autres.
    for (name, cfg) in pairs::servers("") {
        // Antigravity n'interpole pas `${VAR}` : un pair protégé passe par `mcp-proxy`.
        let cfg = antigravity_proxy_entry(&cfg).unwrap_or(cfg);
        if servers.contains_key(&name) {
            continue;
        }
        servers.insert(name.clone(), cfg);
        added.push(name);
    }
    remember(&dir, &added)?;
    write_json_atomic(&path, &json!({ "mcpServers": servers })).map_err(io)
}

/// Si `cfg` déclare un serveur MCP HTTP (sans `command`) avec au moins un `${VAR}`
/// dans `headers`, retourne l'entrée stdio correspondante pointant vers `mcp-proxy`.
fn antigravity_proxy_entry(cfg: &Value) -> Option<Value> {
    if cfg.get("command").is_some() {
        return None;
    }
    let url = ["url", "serverUrl", "httpUrl"]
        .into_iter()
        .find_map(|k| cfg.get(k).and_then(Value::as_str))
        .map(str::trim)
        .filter(|u| u.starts_with("http://") || u.starts_with("https://"))?;
    let headers = cfg.get("headers").and_then(Value::as_object)?;
    let has_env_var = headers.values().filter_map(Value::as_str).any(contains_env_placeholder);
    if !has_env_var {
        return None;
    }
    let mut args = vec!["mcp-proxy".to_string(), url.to_string()];
    for (key, val) in headers {
        if let Some(s) = val.as_str() {
            args.push("--header".to_string());
            args.push(format!("{key}: {s}"));
        }
    }
    Some(json!({
        "command": proxy_command(),
        "args": args,
    }))
}

fn contains_env_placeholder(s: &str) -> bool {
    let mut rest = s;
    while let Some(pos) = rest.find("${") {
        let after = &rest[pos + 2..];
        let Some(end) = after.find('}') else {
            return false;
        };
        let name = &after[..end];
        if !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return true;
        }
        rest = &after[end + 1..];
    }
    false
}

fn proxy_command() -> String {
    if let Ok(exe) = std::env::current_exe() {
        let is_swarm_control = exe
            .file_stem()
            .and_then(|s| s.to_str())
            .is_some_and(|stem| stem.eq_ignore_ascii_case("swarm-control"));
        if is_swarm_control {
            return exe.display().to_string();
        }
    }
    "swarm-control".to_string()
}

/// Noms injectés au passage précédent dans ce dossier.
fn injected(dir: &Path) -> HashSet<String> {
    read_json(&dir.join(INJECTED))
        .and_then(|doc| doc.as_array().cloned())
        .map(|names| names.iter().filter_map(Value::as_str).map(String::from).collect())
        .unwrap_or_default()
}

fn remember(dir: &Path, names: &[String]) -> Result<(), String> {
    write_json_atomic(&dir.join(INJECTED), &json!(names)).map_err(io)
}

#[cfg(test)]
mod tests {
    use super::{Runner, refresh};
    use crate::agents::paths::{claude_mcp_path, claude_settings_path};
    use crate::store::read_json;
    use serde_json::json;

    /// Un agent Claude déclaré dans un workspace temporaire, et une annonce `swarm-<agent>`
    /// dans le registre LiteMCP (dossier temporaire partagé, fichier retiré à la fin).
    fn announced(tag: &str, pid: u32) -> (std::path::PathBuf, String, std::path::PathBuf) {
        let ws =
            std::env::temp_dir().join(format!("swarm-refresh-memory-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&ws);
        let agent = format!("memtest-{tag}-{}", std::process::id());
        let settings = claude_settings_path(&ws, &agent);
        std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
        std::fs::write(&settings, "{}").unwrap();
        let dir = std::env::temp_dir().join("litemcp-registry");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(format!("swarm-{agent}.json"));
        // Dossier partagé par tous les tests : un autre test peut le vider entre nos deux
        // appels. On réessaie une fois après l'avoir recréé.
        let body = format!(
            r#"{{"name":"swarm-{agent}","addr":"127.0.0.1:23099","port":23099,"pid":{pid}}}"#
        );
        if std::fs::write(&file, &body).is_err() {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(&file, &body).unwrap();
        }
        (ws, agent, file)
    }

    #[test]
    fn une_configuration_mal_formee_n_est_jamais_reecrite() {
        let casse = r#"{"mcpServers":{"precieux":{"url":"http://127.0.0.1:4000/mcp"},}}"#;
        let (ws, agent, file) = announced("casse", std::process::id());
        let mcp_path = claude_mcp_path(&ws, &agent);
        std::fs::write(&mcp_path, casse).unwrap();
        let err = refresh(&ws, Runner::Claude, &agent).unwrap_err();
        assert!(err.contains("JSON"), "{err}");
        assert_eq!(std::fs::read_to_string(&mcp_path).unwrap(), casse);

        let settings = crate::agents::paths::antigravity_settings_path(&ws, "alpha");
        std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
        std::fs::write(&settings, r#"{"agent":"alpha","runner":"antigravity"}"#).unwrap();
        let agy = ws.join(".agents").join("mcp_config.json");
        std::fs::create_dir_all(agy.parent().unwrap()).unwrap();
        std::fs::write(&agy, casse).unwrap();
        assert!(refresh(&ws, Runner::Antigravity, "alpha").is_err());
        assert_eq!(std::fs::read_to_string(&agy).unwrap(), casse);
        let _ = std::fs::remove_file(&file);
        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn an_unknown_agent_is_left_alone() {
        let ws = std::env::temp_dir().join(format!("swarm-refresh-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&ws);
        assert!(refresh(&ws, Runner::Claude, "fantome").is_ok());
        assert!(refresh(&ws, Runner::Hermes, "fantome").is_ok());
        assert!(refresh(&ws, Runner::Antigravity, "fantome").is_ok());
        assert!(!ws.exists(), "un agent inexistant ne crée aucun fichier");
    }

    #[test]
    fn a_live_resident_does_not_inject_default_memory_server() {
        // Notre propre PID : vivant par définition, sans lire le système.
        let (ws, agent, file) = announced("vivant", std::process::id());
        // Simule un ancien `.swarm-peers.<agent>.json` ayant injecté `memory` par défaut :
        // `refresh()` doit le retirer et ne jamais injecter `memory`.
        let mcp_path = claude_mcp_path(&ws, &agent);
        std::fs::write(
            &mcp_path,
            r#"{"mcpServers":{"memory":{"url":"http://127.0.0.1:23099/mcp"}}}"#,
        )
        .unwrap();
        std::fs::write(super::claude_injected_path(&ws, &agent), r#"["memory"]"#).unwrap();

        refresh(&ws, Runner::Claude, &agent).unwrap();
        let doc = read_json(&mcp_path).unwrap();
        assert!(
            doc["mcpServers"].get("memory").is_none(),
            "aucun serveur mémoire par défaut ne doit être injecté : {doc}"
        );
        let _ = std::fs::remove_file(&file);
        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn a_user_declared_memory_server_is_never_overwritten() {
        let (ws, agent, file) = announced("utilisateur", std::process::id());
        // Un `memory` déclaré par l'utilisateur dans le `.mcp.json`, activé pour l'agent.
        std::fs::write(
            ws.join(".mcp.json"),
            r#"{"mcpServers":{"memory":{"url":"http://127.0.0.1:4000/mcp"}}}"#,
        )
        .unwrap();
        let settings = claude_settings_path(&ws, &agent);
        std::fs::write(&settings, r#"{"enabledMcpjsonServers":["memory"]}"#).unwrap();
        refresh(&ws, Runner::Claude, &agent).unwrap();
        let doc = read_json(&claude_mcp_path(&ws, &agent)).unwrap();
        assert_eq!(doc["mcpServers"]["memory"]["url"], json!("http://127.0.0.1:4000/mcp"));
        let _ = std::fs::remove_file(&file);
        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn direct_agent_mcp_servers_survive_refresh_while_stale_peers_are_removed() {
        let (ws, agent, file) = announced("direct", std::process::id());
        let peer_name = format!("pair-direct-{}", std::process::id());
        let peer_file =
            std::env::temp_dir().join("litemcp-registry").join(format!("swarm-{peer_name}.json"));
        let peer_body = format!(
            r#"{{"name":"swarm-{peer_name}","addr":"127.0.0.1:23098","port":23098,"pid":{}}}"#,
            std::process::id()
        );
        std::fs::write(&peer_file, &peer_body).unwrap();

        let mcp_path = claude_mcp_path(&ws, &agent);
        std::fs::write(
            &mcp_path,
            r#"{"mcpServers":{"serveur_discord":{"command":"mcp-control","args":["bridge","--url","http://127.0.0.1:5090/mcp/s/discord"]}}}"#,
        )
        .unwrap();

        refresh(&ws, Runner::Claude, &agent).unwrap();
        let doc = read_json(&mcp_path).unwrap();
        assert_eq!(
            doc["mcpServers"]["serveur_discord"]["command"],
            json!("mcp-control"),
            "le serveur câblé dans .mcp.<agent>.json survit au refresh"
        );
        assert_eq!(
            doc["mcpServers"][&peer_name]["url"],
            json!("http://127.0.0.1:23098/mcp"),
            "le pair vivant est injecté en parallèle"
        );

        std::fs::write(
            &peer_file,
            format!(
                r#"{{"name":"swarm-{peer_name}","addr":"127.0.0.1:23098","port":23098,"pid":3000000201}}"#
            ),
        )
        .unwrap();
        refresh(&ws, Runner::Claude, &agent).unwrap();
        let doc = read_json(&mcp_path).unwrap();
        assert!(doc["mcpServers"].get(&peer_name).is_none(), "pair mort retiré");
        assert!(
            doc["mcpServers"].get("serveur_discord").is_some(),
            "le serveur utilisateur direct survit toujours au retrait des pairs"
        );

        let _ = std::fs::remove_file(&peer_file);
        let _ = std::fs::remove_file(&file);
        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn antigravity_generates_stdio_proxy_for_http_servers_with_env_headers() {
        let ws = std::env::temp_dir().join(format!("swarm-agy-proxy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&ws);
        let settings = crate::agents::paths::antigravity_settings_path(&ws, "alpha");
        std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
        std::fs::write(&settings, r#"{"agent":"alpha","runner":"antigravity"}"#).unwrap();

        std::fs::write(
            ws.join(".mcp.json"),
            r#"{
              "mcpServers": {
                "arena": {
                  "type": "http",
                  "url": "https://arena.example.com/mcp",
                  "headers": {
                    "Authorization": "Bearer ${ARENA_TOKEN}",
                    "X-Client": "swarm"
                  }
                },
                "public_http": {
                  "type": "http",
                  "url": "http://127.0.0.1:4000/mcp",
                  "headers": {
                    "X-Static": "value"
                  }
                },
                "manual_override": {
                  "type": "http",
                  "url": "http://127.0.0.1:4001/mcp",
                  "headers": {
                    "Authorization": "Bearer ${OTHER_TOKEN}"
                  }
                }
              }
            }"#,
        )
        .unwrap();

        // Entrée manuelle de l'utilisateur : ne doit jamais être écrasée.
        let agy_mcp = ws.join(".agents").join("mcp_config.json");
        std::fs::create_dir_all(agy_mcp.parent().unwrap()).unwrap();
        std::fs::write(
            &agy_mcp,
            r#"{"mcpServers":{"manual_override":{"command":"custom-proxy","args":[]}}}"#,
        )
        .unwrap();

        refresh(&ws, Runner::Antigravity, "alpha").unwrap();
        let doc = read_json(&agy_mcp).unwrap();
        let servers = doc["mcpServers"].as_object().unwrap();

        assert_eq!(servers["arena"]["command"], json!("swarm-control"));
        assert_eq!(
            servers["arena"]["args"],
            json!([
                "mcp-proxy",
                "https://arena.example.com/mcp",
                "--header",
                "Authorization: Bearer ${ARENA_TOKEN}",
                "--header",
                "X-Client: swarm"
            ])
        );
        assert!(
            !servers.contains_key("public_http"),
            "un serveur HTTP sans ${{VAR}} n'est pas proxifié automatiquement"
        );
        assert_eq!(
            servers["manual_override"]["command"],
            json!("custom-proxy"),
            "une entrée manuelle dans .agents/mcp_config.json n'est jamais écrasée"
        );

        // Si `arena` est retiré de `.mcp.json`, il est nettoyé au refresh suivant.
        std::fs::write(ws.join(".mcp.json"), r#"{"mcpServers":{}}"#).unwrap();
        refresh(&ws, Runner::Antigravity, "alpha").unwrap();
        let doc = read_json(&agy_mcp).unwrap();
        assert!(doc["mcpServers"].get("arena").is_none(), "proxy obsolète retiré");
        assert_eq!(
            doc["mcpServers"]["manual_override"]["command"],
            json!("custom-proxy"),
            "l'entrée manuelle survit au nettoyage"
        );

        let _ = std::fs::remove_dir_all(&ws);
    }
}
