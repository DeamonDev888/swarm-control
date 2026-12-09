//! Chaque outil et chaque option de bout en bout (faux runner) : `run_control` complet, les trois
//! runners avec un même modèle, `copyEnvFrom`, `unit`, les dialectes du pont, la tâche planifiée.

use crate::agent_mode::http;
use crate::harness::{Harness, start, start_agent};
use crate::rpc::{call, ok, ok_at, port_of};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

fn texte(v: &Value) -> String {
    v.to_string()
}

fn attendre(secondes: u64, mut condition: impl FnMut() -> bool) -> bool {
    let fin = Instant::now() + Duration::from_secs(secondes);
    while Instant::now() < fin {
        if condition() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

fn lancer_en_fond(h: &Harness, prompt: &str) -> String {
    let r = ok(h, "run_agent", json!({"runner": "claude", "prompt": prompt, "background": true}));
    assert_eq!(r["status"], "running", "{r}");
    r["runId"].as_str().expect("runId").to_string()
}

// ---- run_control : les cinq actions ----------------------------------------------------

/// `stream` rend la sortie et un horodatage réutilisable (`sinceTimestamp`), `wait` bloque
/// jusqu'à la fin, `status` et `list` voient le run.
#[test]
fn run_control_streams_waits_and_reports_a_background_run() {
    let h = start(&[]);
    let run_id = lancer_en_fond(&h, "SLOW tour long");

    let flux = ok(&h, "run_control", json!({"action": "stream", "runId": run_id}));
    assert_eq!(flux["runId"], run_id.as_str(), "{flux}");
    assert!(flux["timestamp"].as_u64().is_some(), "{flux}");
    assert!(flux["isComplete"].is_boolean(), "{flux}");

    let listes = ok(&h, "run_control", json!({"action": "list"}));
    assert!(listes["count"].as_u64().unwrap() >= 1, "{listes}");

    // `wait` borné : le tour dure plus d'une seconde, le délai minimal expire.
    let (err, msg) =
        call(&h, "run_control", json!({"action": "wait", "runId": run_id, "timeoutMs": 1000}));
    assert!(err && texte(&msg).contains("délai 1000ms atteint"), "{msg}");

    let fin = ok(&h, "run_control", json!({"action": "wait", "runId": run_id}));
    assert_eq!(fin["status"], "done", "{fin}");

    let apres = ok(&h, "run_control", json!({"action": "stream", "runId": run_id}));
    assert_eq!(apres["isComplete"], true, "{apres}");
    assert!(texte(&apres["output"]).contains("echo:SLOW"), "{apres}");
    // Après le dernier horodatage rendu : plus rien de nouveau.
    let since = apres["timestamp"].as_u64().unwrap();
    let rien = ok(
        &h,
        "run_control",
        json!({"action": "stream", "runId": run_id, "sinceTimestamp": since + 1}),
    );
    assert!(texte(&rien["output"]).len() <= 4, "{rien}");

    let etat = ok(&h, "run_control", json!({"action": "status", "runId": run_id}));
    assert_eq!(etat["status"], "done", "{etat}");
}

/// Un run inconnu est une erreur claire, jamais un silence.
#[test]
fn run_control_refuses_an_unknown_run() {
    let h = start(&[]);
    for action in ["status", "stream", "wait", "kill"] {
        let (err, msg) =
            call(&h, "run_control", json!({"action": action, "runId": "run-inexistant"}));
        assert!(err, "{action} : {msg}");
    }
}

// ---- les trois runners avec le même modèle ----------------------------------------------

/// Claude, Hermes et Antigravity : création depuis le modèle `coder`, tour avec reprise,
/// résidence, suppression.
#[test]
fn a_template_agent_is_nominal_on_each_runner() {
    for runner in ["claude", "hermes", "antigravity", "opencode", "grokbot"] {
        let h = start(&[]);
        let nom = format!("lot_{runner}");
        let cree =
            ok(&h, "create_agent", json!({"name": nom, "template": "coder", "runner": runner}));
        assert_eq!(cree["runner"], runner, "{cree}");
        assert_eq!(cree["template"]["class"], "coder", "{cree}");

        let fiche = ok(&h, "list_agents", json!({}));
        let agent = fiche["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["name"] == nom.as_str())
            .expect("listé")
            .clone();
        assert_eq!(
            (agent["runner"].as_str(), agent["class"].as_str()),
            (Some(runner), Some("coder")),
            "{agent}"
        );

        let un =
            ok(&h, "run_agent", json!({"runner": runner, "agentName": nom, "prompt": "bonjour"}));
        assert!(un["result"].as_str().unwrap().contains("echo:"), "{runner} : {un}");
        let session = un["sessionId"].as_str().unwrap_or_default().to_string();
        let deux =
            ok(&h, "run_agent", json!({"runner": runner, "agentName": nom, "prompt": "suite"}));
        if !session.is_empty() {
            assert!(texte(&deux).contains(&session), "{runner} : session non reprise : {deux}");
        }

        let info =
            ok(&h, "agent_resident", json!({"action": "start", "name": nom, "runner": runner}));
        let port = port_of(info["url"].as_str().unwrap());
        assert_eq!(ok_at(port, "status", json!({}))["class"], "coder", "{runner}");
        assert!(
            ok_at(port, "ask", json!({"prompt": "présent ?"}))["reply"]
                .as_str()
                .unwrap()
                .contains("echo:")
        );
        ok(&h, "agent_resident", json!({"action": "stop", "name": nom, "runner": runner}));

        ok(&h, "delete_agent", json!({"name": nom, "runner": runner}));
        let apres = ok(&h, "list_agents", json!({}));
        assert!(
            apres["agents"].as_array().unwrap().iter().all(|a| a["name"] != nom.as_str()),
            "{runner} : {apres}"
        );
    }
}

// ---- create_agent : options ---------------------------------------------------------------

/// `copyEnvFrom` copie l'env d'un settings existant du workspace ; ni sortie du workspace ni
/// fichier absent.
#[test]
fn create_agent_copies_env_from_an_existing_settings_and_refuses_bad_sources() {
    let h = start(&[]);
    ok(&h, "create_agent", json!({"name": "source", "prompt": "p"}));
    ok(
        &h,
        "agent_config",
        json!({"action": "set", "name": "source", "env": {"MA_VARIABLE": "valeur-copiee"}}),
    );
    let cree = ok(
        &h,
        "create_agent",
        json!({"name": "copie", "prompt": "p", "copyEnvFrom": "agents/source/.claude/settings_source.json"}),
    );
    assert_eq!(cree["created"], "copie", "{cree}");
    let settings =
        std::fs::read_to_string(h.ws.join("agents/copie/.claude/settings_copie.json")).unwrap();
    assert!(settings.contains("MA_VARIABLE") && settings.contains("valeur-copiee"), "{settings}");

    let (err, msg) = call(
        &h,
        "create_agent",
        json!({"name": "evade", "prompt": "p", "copyEnvFrom": "../hors.json"}),
    );
    assert!(err && texte(&msg).contains("sort du workspace"), "{msg}");
    let (err, msg) = call(
        &h,
        "create_agent",
        json!({"name": "absent", "prompt": "p", "copyEnvFrom": "nexiste-pas.json"}),
    );
    assert!(err && texte(&msg).contains("illisible"), "{msg}");
    assert!(
        !h.ws.join("agents/evade").exists() && !h.ws.join("agents/absent").exists(),
        "rien de créé"
    );
}

/// `unit:true` écrit une unit systemd sous Linux ; ailleurs l'agent est créé et l'erreur le dit.
#[test]
fn create_agent_unit_writes_a_systemd_file_on_linux_only() {
    let h = start(&[]);
    let (err, out) =
        call(&h, "create_agent", json!({"name": "service", "prompt": "p", "unit": true}));
    if cfg!(target_os = "linux") {
        assert!(!err, "{out}");
        let chemin = out["unit"]["path"].as_str().expect("unit.path");
        let contenu = std::fs::read_to_string(chemin).unwrap();
        assert!(contenu.contains("--headless"), "{contenu}");
    } else {
        assert!(err && texte(&out).contains("Linux uniquement"), "{out}");
    }
    // Dans les deux cas l'agent existe.
    let liste = ok(&h, "list_agents", json!({}));
    assert!(liste["agents"].as_array().unwrap().iter().any(|a| a["name"] == "service"), "{liste}");
}

// ---- les dialectes du pont --------------------------------------------------------------------

fn pont(h: &Harness, nom: &str, dialecte: &str) -> (crate::harness::AgentProcess, u16) {
    let agent = start_agent(
        h,
        std::path::Path::new(env!("CARGO_BIN_EXE_swarm-control")),
        &["--agent", nom, "--bridge", "0", "--bridge-dialect", dialecte],
    );
    let port = agent.bridge.expect("port du pont");
    (agent, port)
}

/// WhatsApp habille le message d'un bloc de contexte propre et trace `whatsapp:<expéditeur>`.
#[test]
fn the_whatsapp_dialect_wraps_the_message_and_traces_the_sender() {
    let h = start(&[]);
    ok(&h, "create_agent", json!({"name": "wa", "prompt": "p"}));
    let (_agent, port) = pont(&h, "wa", "whatsapp");
    let (statut, rep) = http(
        port,
        "POST",
        "/send",
        Some(json!({"message": "salut", "chat": "chat-9", "sender": "alice", "group": "famille"})),
    );
    assert_eq!(statut, 200, "{rep}");
    let texte_rep = rep["result"].as_str().unwrap();
    assert!(texte_rep.contains("[WHATSAPP CONTEXT]") && texte_rep.contains("salut"), "{texte_rep}");
    assert!(!texte_rep.contains("[DISCORD CONTEXT]"), "{texte_rep}");
    let journal = std::fs::read_to_string(h.ws.join("bridge/history/claude-wa.jsonl")).unwrap();
    assert!(journal.contains("whatsapp:alice"), "{journal}");
}

/// `raw` transmet le message tel quel, sans aucun bloc de contexte.
#[test]
fn the_raw_dialect_passes_the_message_untouched() {
    let h = start(&[]);
    ok(&h, "create_agent", json!({"name": "brut", "prompt": "p"}));
    let (_agent, port) = pont(&h, "brut", "raw");
    let (statut, rep) = http(port, "POST", "/send", Some(json!({"message": "tel quel"})));
    assert_eq!(statut, 200, "{rep}");
    let texte_rep = rep["result"].as_str().unwrap();
    assert!(texte_rep.contains("echo:tel quel|"), "{texte_rep}");
    assert!(!texte_rep.contains("CONTEXT"), "{texte_rep}");
}

/// `/send {async:true}` rend 202 et un `turnId` ; `GET /turn/<id>` rend ensuite la réponse.
#[test]
fn an_async_send_returns_a_turn_id_then_the_reply() {
    let h = start(&[]);
    ok(&h, "create_agent", json!({"name": "asynchrone", "prompt": "p"}));
    let (_agent, port) = pont(&h, "asynchrone", "raw");
    let (statut, rep) =
        http(port, "POST", "/send", Some(json!({"message": "plus tard", "async": true})));
    assert_eq!(statut, 202, "{rep}");
    let id = rep["turnId"].as_str().expect("turnId").to_string();
    let mut dernier = Value::Null;
    assert!(
        attendre(15, || {
            let (s, corps) = http(port, "GET", &format!("/turn/{id}"), None);
            dernier = corps;
            s == 200 && texte(&dernier).contains("echo:plus tard")
        }),
        "pas de réponse : {dernier}"
    );
    let (statut, _) = http(port, "GET", "/turn/inconnu", None);
    assert_eq!(statut, 404);
}

/// Un dialecte inconnu est refusé au lancement, pas au premier message.
#[test]
fn an_unknown_dialect_is_refused_at_launch() {
    let h = start(&[]);
    ok(&h, "create_agent", json!({"name": "dialecte", "prompt": "p"}));
    let mut cmd = crate::harness::subcommand(&h);
    let sortie = cmd
        .args(["--agent", "dialecte", "--bridge", "0", "--bridge-dialect", "telegram"])
        .output()
        .expect("lancement");
    assert_eq!(sortie.status.code(), Some(2), "{}", String::from_utf8_lossy(&sortie.stderr));
    assert!(
        String::from_utf8_lossy(&sortie.stderr)
            .contains("--bridge-dialect: discord, whatsapp ou raw attendu")
    );
}

// ---- tâche planifiée --------------------------------------------------------------------------

/// `--every 1s` : des tours arrivent dans le journal, marqués `from: "schedule"`, espacés
/// (pas de rafale), avec le prompt demandé.
#[test]
fn a_scheduled_turn_arrives_marked_schedule_without_a_burst() {
    let h = start(&[]);
    ok(&h, "create_agent", json!({"name": "planifie", "prompt": "p"}));
    let _agent = start_agent(
        &h,
        std::path::Path::new(env!("CARGO_BIN_EXE_swarm-control")),
        &["--agent", "planifie", "--every", "1s", "ping planifié"],
    );
    let fichier = h.ws.join("bridge/history/claude-planifie.jsonl");
    let lire = || -> Vec<Value> {
        std::fs::read_to_string(&fichier)
            .unwrap_or_default()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    };
    assert!(attendre(20, || lire().len() >= 2), "moins de 2 tours planifiés : {:?}", lire());
    let tours = lire();
    for t in &tours {
        assert_eq!(t["from"], "schedule", "{t}");
        assert_eq!(t["prompt"], "ping planifié", "{t}");
    }
    let ecart = tours[1]["ts"].as_u64().unwrap() - tours[0]["ts"].as_u64().unwrap();
    assert!(ecart >= 800, "rafale : {ecart} ms entre deux tours d'un intervalle d'1 s");
}
