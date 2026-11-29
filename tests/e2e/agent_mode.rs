//! Mode agent : un seul agent par process, servi par `--agent NAME`, et le pont HTTP parlant
//! le dialecte Discord.

use crate::harness::{command, start, start_agent};
use crate::rpc::{ok, ok_at, rpc_at};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

/// Requête HTTP brute sur le pont ; rend (statut, corps JSON).
pub fn http(port: u16, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
    let payload = body.map(|b| b.to_string()).unwrap_or_default();
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
    let head = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n",
        payload.len()
    );
    stream.write_all(head.as_bytes()).unwrap();
    stream.write_all(payload.as_bytes()).unwrap();
    let mut raw = String::new();
    stream.read_to_string(&mut raw).unwrap();
    let (head, body) = raw.split_once("\r\n\r\n").expect("réponse HTTP");
    let status = head.split_whitespace().nth(1).unwrap().parse().unwrap();
    (status, serde_json::from_str(body).unwrap_or(Value::Null))
}

pub fn send(port: u16, message: &str) -> Value {
    let (status, body) = http(
        port,
        "POST",
        "/send",
        Some(
            json!({"message": message, "userId": "42", "username": "bob", "channelId": "1442317829998383235"}),
        ),
    );
    assert_eq!(status, 200, "{body}");
    body
}

#[test]
fn the_agent_flag_serves_the_agent_alone() {
    let h = start(&[]);
    ok(&h, "create_agent", json!({"name": "alice", "prompt": "Tu es Alice."}));
    // Depuis la 0.2.0, seul `--agent NAME` sur le vrai binaire sert un agent : une copie
    // renommée (`alice.exe`) est refusée, `--agent` compris (voir
    // `agent_cli::a_renamed_binary_is_refused_with_the_migration_message`).
    let agent = start_agent(
        &h,
        std::path::Path::new(env!("CARGO_BIN_EXE_swarm-control")),
        &["--agent", "alice"],
    );

    // Son serveur MCP : les outils de l'agent, pas ceux d'une instance d'administration.
    let listed = rpc_at(agent.port, "tools/list", None, json!({}));
    let mut tools: Vec<&str> = listed["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    tools.sort();
    assert_eq!(
        tools,
        [
            "ask",
            "config",
            "history",
            "logs",
            "memory_forget",
            "memory_search",
            "memory_store",
            "reload",
            "session",
            "status",
            "stop"
        ]
    );
    let reply = ok_at(agent.port, "ask", json!({"prompt": "bonjour"}));
    assert!(reply["reply"].as_str().unwrap().contains("echo:bonjour"), "{reply}");
    assert_eq!(agent.bridge, None, "pas de pont sans --bridge");

    // L'instance d'administration voit l'agent comme résident, hébergé ailleurs.
    let seen = ok(&h, "list_agents", json!({}));
    assert!(
        seen["agents"][0]["resident"]["url"].as_str().unwrap().contains(&agent.port.to_string())
    );
}

#[test]
fn the_bridge_speaks_the_discord_dialect() {
    let h = start(&[]);
    ok(&h, "create_agent", json!({"name": "discord", "prompt": "Tu es Discord."}));
    // `--agent` choisit l'agent servi ; le nom de l'exécutable ne le désigne plus.
    let agent = start_agent(
        &h,
        std::path::Path::new(env!("CARGO_BIN_EXE_swarm-control")),
        &["--agent", "discord", "--bridge", "0"],
    );
    let port = agent.bridge.expect("port du pont dans la bannière");

    // Le message arrive avec le contexte Discord attendu par les SOUL.md existantes.
    let first = send(port, "analyse AAPL");
    let text = first["result"].as_str().unwrap();
    for part in [
        "[DISCORD CONTEXT]",
        "CHANNEL_ID: 1442317829998383235",
        "USER_NAME: bob",
        "USER_ID: 42",
        "MESSAGE: analyse AAPL",
        "resumed:none",
    ] {
        assert!(text.contains(part), "{part} absent de : {text}");
    }
    let sid = first["session_id"].as_str().expect("session_id").to_string();

    // Même session au message suivant : l'agent se souvient.
    let second = send(port, "et MSFT ?");
    assert!(second["result"].as_str().unwrap().contains(&format!("resumed:{sid}")), "{second}");

    // /reset : la session est oubliée, le prochain message repart à neuf.
    let (status, reset) = http(port, "POST", "/reset", None);
    assert_eq!((status, &reset["hadSession"]), (200, &json!(true)), "{reset}");
    let fresh = send(port, "on recommence");
    assert!(fresh["result"].as_str().unwrap().contains("resumed:none"), "{fresh}");

    // /status et /health ; erreurs propres.
    let (status, state) = http(port, "GET", "/status", None);
    assert_eq!(
        (status, state["agent"].as_str(), state["turnsDone"].as_u64()),
        (200, Some("discord"), Some(3))
    );
    assert_eq!(
        http(port, "GET", "/health", None),
        (200, json!({"status": "ok", "agent": "discord"}))
    );
    let (status, missing) = http(port, "POST", "/send", Some(json!({"userId": "42"})));
    assert_eq!((status, missing["error"].as_str()), (400, Some("Message is required")));
    assert_eq!(http(port, "GET", "/send", None).0, 405);
    assert_eq!(http(port, "GET", "/nope", None).0, 404);
}

#[test]
fn bad_agent_mode_launches_fail_clearly() {
    let h = start(&[]);
    let run = |args: &[&str]| {
        let out = command(&h.ws, &h.ws, &h.hermes_home).args(args).output().expect("lancement");
        (out.status.code(), String::from_utf8_lossy(&out.stderr).into_owned())
    };
    let (code, err) = run(&["--bridge", "0"]);
    assert_eq!(code, Some(2), "{err}");
    assert!(err.contains("--agent"), "{err}");
    let (code, err) = run(&["--bridge"]);
    assert_eq!(code, Some(2), "{err}");
    assert!(err.contains("--agent"), "{err}");
    let (code, err) = run(&["--agent", "fantome"]);
    assert_ne!(code, Some(0));
    assert!(err.contains("fantome") && err.contains("introuvable"), "{err}");

    ok(&h, "create_agent", json!({"name": "sans_pont", "prompt": "Tu es SansPont."}));
    let (code, err) = run(&["--agent", "sans_pont", "--bridge"]);
    assert_ne!(code, Some(0));
    assert!(err.contains("--bridge sans port") && err.contains("sans_pont"), "{err}");
    assert!(err.contains("bridgePort"), "{err}");
}

#[test]
fn bridge_without_value_uses_definition_port_and_explicit_overrides() {
    let h = start(&[]);
    let exe = std::path::Path::new(env!("CARGO_BIN_EXE_swarm-control"));
    let templates_dir = h.ws.join("templates");
    std::fs::create_dir_all(&templates_dir).unwrap();

    // 1a. `bridgePort: 0` dans la définition : `--bridge` sans valeur ouvre un port éphémère.
    std::fs::write(
        templates_dir.join("pont_zero.json"),
        r#"{"name":"pont_zero","description":"test","defaults":{"bridgePort":0}}"#,
    )
    .unwrap();
    std::fs::write(templates_dir.join("pont_zero.md"), "Tu es PontZero.").unwrap();
    ok(&h, "create_agent", json!({"name": "pont_zero", "template": "pont_zero"}));
    {
        let agent = start_agent(&h, exe, &["--agent", "pont_zero", "--bridge"]);
        let port = agent.bridge.expect("port du pont dans la bannière");
        assert_eq!(
            http(port, "GET", "/health", None),
            (200, json!({"status": "ok", "agent": "pont_zero"}))
        );
        let reply = send(port, "bonjour pont");
        assert!(reply["result"].as_str().unwrap().contains("MESSAGE: bonjour pont"), "{reply}");
    }

    // 1b. `bridgePort` explicite (> 0) dans la définition : `--bridge` sans valeur l'utilise.
    let free_port = {
        let probe = TcpListener::bind("127.0.0.1:0").unwrap();
        probe.local_addr().unwrap().port()
    };
    std::fs::write(
        templates_dir.join("pont_fixe.json"),
        format!(
            r#"{{"name":"pont_fixe","description":"test","defaults":{{"bridgePort":{free_port}}}}}"#
        ),
    )
    .unwrap();
    std::fs::write(templates_dir.join("pont_fixe.md"), "Tu es PontFixe.").unwrap();
    ok(&h, "create_agent", json!({"name": "pont_fixe", "template": "pont_fixe"}));
    {
        let agent = start_agent(&h, exe, &["--agent", "pont_fixe", "--bridge"]);
        assert_eq!(agent.bridge, Some(free_port));
        assert_eq!(
            http(free_port, "GET", "/health", None),
            (200, json!({"status": "ok", "agent": "pont_fixe"}))
        );
        let reply = send(free_port, "port exact");
        assert!(reply["result"].as_str().unwrap().contains("MESSAGE: port exact"), "{reply}");
    }

    // 2. `--bridge <autre_port>` explicite prime sur le `bridgePort` de la définition.
    let blocked = TcpListener::bind("127.0.0.1:0").unwrap();
    let blocked_port = blocked.local_addr().unwrap().port();
    std::fs::write(
        templates_dir.join("pont_priorite.json"),
        format!(
            r#"{{"name":"pont_priorite","description":"test","defaults":{{"bridgePort":{blocked_port}}}}}"#
        ),
    )
    .unwrap();
    std::fs::write(templates_dir.join("pont_priorite.md"), "Tu es PontPriorite.").unwrap();
    ok(&h, "create_agent", json!({"name": "pont_priorite", "template": "pont_priorite"}));
    {
        let agent = start_agent(&h, exe, &["--agent", "pont_priorite", "--bridge", "0"]);
        let port = agent.bridge.expect("port explicite dans la bannière");
        assert_ne!(port, blocked_port);
        assert_eq!(
            http(port, "GET", "/health", None),
            (200, json!({"status": "ok", "agent": "pont_priorite"}))
        );
        let reply = send(port, "priorite");
        assert!(reply["result"].as_str().unwrap().contains("MESSAGE: priorite"), "{reply}");
    }
    drop(blocked);
}
