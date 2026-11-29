//! Mode agent : un seul agent par process, servi par `--agent NAME`, et le pont HTTP parlant
//! le dialecte Discord.

use crate::harness::{AgentProcess, Harness, command, start, start_agent};
use crate::resident::eventually;
use crate::rpc::{ok, ok_at, rpc_at};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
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

/// Démarre un agent en mode `--agent --bridge 0` (avec variables d'environnement optionnelles).
fn start_bridge_agent(name: &str, env: Value) -> (Harness, AgentProcess, u16) {
    let h = start(&[]);
    ok(&h, "create_agent", json!({"name": name, "prompt": format!("Tu es {name}.") }));
    if env.as_object().is_some_and(|m| !m.is_empty()) {
        ok(&h, "agent_config", json!({"action": "set", "name": name, "env": env}));
    }
    let agent = start_agent(
        &h,
        std::path::Path::new(env!("CARGO_BIN_EXE_swarm-control")),
        &["--agent", name, "--bridge", "0"],
    );
    let port = agent.bridge.expect("port du pont dans la bannière");
    (h, agent, port)
}

/// Envoie une requête HTTP brute (en-têtes et corps arbitraires) et lit `(statut, corps JSON)`.
fn raw_http(port: u16, raw_request: &[u8], shutdown_write: bool) -> Result<(u16, Value), String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).map_err(|e| e.to_string())?;
    stream.set_read_timeout(Some(Duration::from_secs(10))).map_err(|e| e.to_string())?;
    stream.write_all(raw_request).map_err(|e| e.to_string())?;
    if shutdown_write {
        let _ = stream.shutdown(Shutdown::Write);
    }
    let mut raw = String::new();
    stream.read_to_string(&mut raw).map_err(|e| e.to_string())?;
    if raw.is_empty() {
        return Err("connexion fermée sans réponse".into());
    }
    let (head, body) =
        raw.split_once("\r\n\r\n").ok_or_else(|| format!("réponse HTTP incomplète : {raw}"))?;
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| format!("statut HTTP illisible : {head}"))?;
    Ok((status, serde_json::from_str(body).unwrap_or(Value::Null)))
}

/// Construit une requête HTTP `POST /send` avec un `Content-Length` brut et un corps brut.
fn raw_send_request(port: u16, content_length: &str, body: &[u8]) -> Vec<u8> {
    let mut req = format!(
        "POST /send HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\n\
         Content-Length: {content_length}\r\nConnection: close\r\n\r\n"
    )
    .into_bytes();
    req.extend_from_slice(body);
    req
}

#[test]
fn bridge_rejects_invalid_json_and_recovers() {
    let (_h, _agent, port) = start_bridge_agent("pont_json", json!({}));

    // JSON tronqué puis JSON syntaxiquement faux : 400 sans panique.
    for malformed in [br#"{"message":"tronque"#.as_slice(), br#"{pas: du json!!}"#.as_slice()] {
        let req = raw_send_request(port, &malformed.len().to_string(), malformed);
        let (status, body) = raw_http(port, &req, false).expect("réponse 400 attendue");
        assert_eq!(status, 400, "{body}");
        assert!(body["error"].as_str().unwrap_or_default().contains("JSON invalide"), "{body}");
    }

    // Le pont reste sain et sert ensuite normalement.
    assert_eq!(
        http(port, "GET", "/health", None),
        (200, json!({"status": "ok", "agent": "pont_json"}))
    );
    let reply = send(port, "toujours vivant");
    assert!(reply["result"].as_str().unwrap().contains("MESSAGE: toujours vivant"), "{reply}");
}

#[test]
fn bridge_handles_lying_content_length_without_blocking() {
    let (_h, _agent, port) = start_bridge_agent("pont_cl", json!({}));

    // 1. Content-Length non numérique → 400.
    let req_non_num = raw_send_request(port, "abc", b"{}");
    let (status, body) = raw_http(port, &req_non_num, false).expect("réponse 400 attendue");
    assert_eq!(status, 400, "{body}");
    assert!(
        body["error"].as_str().unwrap_or_default().contains("Content-Length invalide"),
        "{body}"
    );

    // 2. Content-Length supérieur au corps envoyé puis fermeture anticipée → erreur propre sans panique.
    let req_short = raw_send_request(port, "200", br#"{"message":"coupe"#);
    match raw_http(port, &req_short, true) {
        Ok((status, body)) => {
            assert_eq!(status, 400, "{body}");
            assert!(
                body["error"].as_str().unwrap_or_default().contains("corps incomplet"),
                "{body}"
            );
        }
        Err(err) => panic!("échec inattendu après fermeture côté écriture : {err}"),
    }
    // Même avec coupure brutale immédiate sans lire la réponse, le pont ne panique pas.
    {
        let mut abrupt = TcpStream::connect(("127.0.0.1", port)).unwrap();
        abrupt.write_all(&raw_send_request(port, "500", br#"{"message":"abrupt"#)).unwrap();
        let _ = abrupt.shutdown(Shutdown::Both);
    }

    // 3. Content-Length dépassant 1 Mio → 413 immédiat sans lire le corps.
    let req_too_large = raw_send_request(port, "1048577", b"");
    let (status, body) = raw_http(port, &req_too_large, false).expect("réponse 413 attendue");
    assert_eq!(status, 413, "{body}");
    assert!(body["error"].as_str().unwrap_or_default().contains("volumineux"), "{body}");

    // 4a. Content-Length plus petit que la charge utile envoyée → troncature bornée, sans blocage.
    let payload = br#"{"message":"bonjour"}"#;
    let req_smaller = raw_send_request(port, "5", payload);
    let (status, body) = raw_http(port, &req_smaller, false).expect("réponse 400 bornée attendue");
    assert_eq!(status, 400, "{body}");
    assert!(body["error"].as_str().unwrap_or_default().contains("JSON invalide"), "{body}");

    // 4b. Charge utile valide suivie d'octets en trop au-delà de Content-Length → octets en trop ignorés.
    let valid = json!({"message": "borne", "userId": "42", "username": "bob", "channelId": "1442317829998383235"})
        .to_string();
    let mut with_trailing = raw_send_request(port, &valid.len().to_string(), valid.as_bytes());
    with_trailing.extend_from_slice(b"OCTETS_EN_TROP_A_IGNORER");
    let (status, body) = raw_http(port, &with_trailing, false).expect("réponse 200 attendue");
    assert_eq!(status, 200, "{body}");
    assert!(body["result"].as_str().unwrap().contains("MESSAGE: borne"), "{body}");

    // Vérification finale : /health 200 et un POST /send standard réussit.
    assert_eq!(
        http(port, "GET", "/health", None),
        (200, json!({"status": "ok", "agent": "pont_cl"}))
    );
    let reply = send(port, "apres menteur");
    assert!(reply["result"].as_str().unwrap().contains("MESSAGE: apres menteur"), "{reply}");
}

#[test]
fn bridge_handles_two_consecutive_resets() {
    let (_h, _agent, port) = start_bridge_agent("pont_reset", json!({}));

    // 1. Juste après un tour, deux /reset consécutifs (le second à vide) → 200 chacun.
    let first = send(port, "premier tour");
    let sid1 = first["session_id"].as_str().expect("session_id").to_string();

    let (s1, r1) = http(port, "POST", "/reset", None);
    assert_eq!((s1, r1["ok"].clone(), r1["hadSession"].clone()), (200, json!(true), json!(true)));
    let (s2, r2) = http(port, "POST", "/reset", None);
    assert_eq!((s2, r2["ok"].clone(), r2["hadSession"].clone()), (200, json!(true), json!(false)));

    let second = send(port, "apres double reset");
    let text2 = second["result"].as_str().unwrap();
    assert!(text2.contains("resumed:none"), "{text2}");
    let sid2 = second["session_id"].as_str().expect("session_id").to_string();
    assert_ne!(sid2, sid1, "une nouvelle session distincte doit être ouverte");

    // 2. Pendant un tour en cours, deux /reset consécutifs → 200 et session oubliée à la fin du tour.
    let slow_handle = std::thread::spawn(move || send(port, "SLOW pendant reset"));
    assert!(
        eventually(10, || {
            let (st, body) = http(port, "GET", "/status", None);
            st == 200 && body["state"] == "busy"
        }),
        "le tour SLOW n'a pas démarré"
    );

    let (s3, r3) = http(port, "POST", "/reset", None);
    assert_eq!((s3, r3["ok"].clone(), r3["hadSession"].clone()), (200, json!(true), json!(true)));
    let (s4, r4) = http(port, "POST", "/reset", None);
    assert_eq!((s4, r4["ok"].clone(), r4["hadSession"].clone()), (200, json!(true), json!(false)));

    let slow_reply = slow_handle.join().unwrap();
    let sid_slow = slow_reply["session_id"].as_str().unwrap_or_default().to_string();
    assert!(
        eventually(5, || {
            let (st, body) = http(port, "GET", "/status", None);
            st == 200 && body["state"] == "idle" && body["session"].is_null()
        }),
        "la session doit rester oubliée après le tour"
    );

    let third = send(port, "session neuve apres tour");
    let text3 = third["result"].as_str().unwrap();
    assert!(text3.contains("resumed:none"), "{text3}");
    let sid3 = third["session_id"].as_str().expect("session_id").to_string();
    assert_ne!(sid3, sid2);
    assert_ne!(sid3, sid_slow);
}

#[test]
fn bridge_survives_client_disconnect_mid_turn() {
    // Délai court pour que le tour `SLEEP` s'achève proprement après le départ du client
    // (un tour déjà démarré continue jusqu'à sa fin ou son timeout, seul le client HTTP est coupé).
    let (_h, _agent, port) = start_bridge_agent("pont_deco", json!({"AGENT_TIMEOUT_MS": "2500"}));

    let payload = json!({
        "message": "SLEEP",
        "userId": "42",
        "username": "bob",
        "channelId": "1442317829998383235"
    })
    .to_string();
    let req = raw_send_request(port, &payload.len().to_string(), payload.as_bytes());
    let mut client = TcpStream::connect(("127.0.0.1", port)).unwrap();
    client.write_all(&req).unwrap();

    // Attendre que le tour `SLEEP` ait réellement démarré avant de couper brutalement le client.
    assert!(
        eventually(10, || {
            let (st, body) = http(port, "GET", "/status", None);
            st == 200 && body["state"] == "busy"
        }),
        "le tour SLEEP n'a pas démarré"
    );

    // Fermeture abrupte de la connexion TCP côté client en plein milieu du tour.
    let _ = client.shutdown(Shutdown::Both);
    drop(client);

    // Laisser le temps à la boucle `wait` (sonde toutes les 200 ms) de détecter le départ et de
    // terminer la gestion de connexion sans paniquer.
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(
        http(port, "GET", "/health", None),
        (200, json!({"status": "ok", "agent": "pont_deco"}))
    );

    // L'agent redevient `idle` et un nouveau `POST /send` valide réussit.
    assert!(
        eventually(15, || {
            let (st, body) = http(port, "GET", "/status", None);
            st == 200 && body["state"] == "idle" && body["queueLength"] == 0
        }),
        "l'agent ne revient pas à idle : {:?}",
        http(port, "GET", "/status", None)
    );
    let reply = send(port, "apres deconnexion");
    assert!(reply["result"].as_str().unwrap().contains("MESSAGE: apres deconnexion"), "{reply}");
}
