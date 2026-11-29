//! Les 12 agents modèles, un par un, de bout en bout (faux runner) : création depuis le modèle,
//! relecture, tours avec reprise de session, résidence et outils du résident, mémoire,
//! mode agent avec pont HTTP, suppression.
//!
//! Un test par modèle et par runner (claude, hermes, antigravity) : un échec nomme
//! l'agent et le runner fautifs, et les 36 tournent en parallèle.

use crate::agent_mode::{http, send};
use crate::harness::{Harness, start, start_agent};
use crate::rpc::{ok, ok_at, port_of};
use serde_json::{Value, json};
use std::path::PathBuf;

/// Variables requises par les modèles qui en déclarent (valeurs factices).
const REQUISES: &[(&str, &str)] = &[
    ("DISCORD_BOT_TOKEN", "jeton-de-test"),
    ("X_API_TOKEN", "jeton-de-test"),
    ("GOOGLE_CLIENT_ID", "id-de-test"),
    ("GOOGLE_CLIENT_SECRET", "secret-de-test"),
];

fn texte(v: &Value) -> String {
    v.to_string()
}

fn modele(h: &Harness, nom: &str) -> Value {
    let liste = ok(h, "list_agents", json!({"templates": true}));
    liste["templates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == nom)
        .unwrap_or_else(|| panic!("modèle {nom} absent : {liste}"))
        .clone()
}

fn journal(h: &Harness, runner: &str, agent: &str) -> Vec<Value> {
    let file = h.ws.join("bridge").join("history").join(format!("{runner}-{agent}.jsonl"));
    std::fs::read_to_string(&file)
        .unwrap_or_default()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

fn verifier_agent(nom: &str, runner: &str, complet: bool) {
    let h = start(REQUISES);
    let tpl = modele(&h, nom);
    assert_eq!(tpl["class"], nom, "la classe d'un modèle porte son nom : {tpl}");
    let persistant = tpl["defaults"]["executable"] == true;

    // 1. Création depuis le modèle : classe posée, modèle intégré, serveurs MCP attendus.
    let cree = ok(&h, "create_agent", json!({"name": nom, "template": nom, "runner": runner}));
    assert_eq!(cree["created"], nom, "{cree}");
    assert_eq!(cree["runner"], runner, "{cree}");
    assert_eq!(cree["template"]["name"], nom, "{cree}");
    assert_eq!(cree["template"]["class"], nom, "{cree}");
    assert_eq!(cree["template"]["source"], "builtin", "{cree}");
    assert_eq!(cree["template"]["expectedMcpServers"], tpl["expectedMcpServers"], "{cree}");

    // 2. Un agent persistant génère son crate (sans secret) ; un agent d'essaim n'en génère pas.
    if persistant {
        assert_eq!(cree["build"]["status"], "skipped", "{cree}");
        let dir = PathBuf::from(cree["build"]["buildDir"].as_str().expect("buildDir"));
        for fichier in ["Cargo.toml", "src/main.rs", "agent.json", "build.rs", "resources/icon.ico"]
        {
            assert!(dir.join(fichier).is_file(), "{fichier} absent de {}", dir.display());
        }
        let main = std::fs::read_to_string(dir.join("src/main.rs")).unwrap();
        assert!(main.contains(&format!("const AGENT: &str = \"{nom}\";")), "{main}");
        assert!(main.contains(&format!("const CLASS: &str = \"{nom}\";")), "{main}");
        for fichier in ["Cargo.toml", "src/main.rs", "agent.json"] {
            let contenu = std::fs::read_to_string(dir.join(fichier)).unwrap();
            assert!(!contenu.contains("jeton-de-test"), "secret dans {fichier}");
        }
    } else {
        assert!(cree.get("build").is_none(), "pas de compilation pour {nom} : {cree}");
    }

    // 3. Relecture : liste (classe, runner), persona, secrets masqués.
    let liste = ok(&h, "list_agents", json!({"details": true}));
    let fiche = liste["agents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["name"] == nom && a["runner"] == runner)
        .expect("listé")
        .clone();
    assert_eq!(
        (fiche["class"].as_str(), fiche["runner"].as_str()),
        (Some(nom), Some(runner)),
        "{fiche}"
    );
    assert_eq!(fiche["running"], false);
    assert!(fiche["promptBytes"].as_u64().unwrap() > 100, "persona vide : {fiche}");
    let config = ok(&h, "agent_config", json!({"action": "get", "name": nom, "runner": runner}));
    let fichiers = texte(&config["files"]);
    assert!(fichiers.contains("Tu es "), "persona absente : {fichiers}");
    for secret in ["jeton-de-test", "secret-de-test", "primary-token"] {
        assert!(!fichiers.contains(secret), "{secret} en clair dans la config de {nom}");
    }

    // 4. Deux tours : réponse, session créée puis reprise, journal écrit.
    let un = ok(&h, "run_agent", json!({"runner": runner, "agentName": nom, "prompt": "bonjour"}));
    assert!(un["result"].as_str().unwrap().contains("echo:"), "{un}");
    assert!(un["result"].as_str().unwrap().contains("bonjour"), "{un}");
    let session = un["sessionId"].as_str().expect("sessionId").to_string();
    let deux =
        ok(&h, "run_agent", json!({"runner": runner, "agentName": nom, "prompt": "et ensuite"}));
    assert!(deux["result"].as_str().unwrap().contains(&format!("resumed:{session}")), "{deux}");
    assert_eq!(journal(&h, runner, nom).len(), 2, "deux tours journalisés");

    if complet {
        // 5. Résident : serveur MCP propre, `status` avec la classe, `ask`, mémoire, historique.
        let info = ok(&h, "agent_resident", json!({"action": "start", "name": nom}));
        let port = port_of(info["url"].as_str().expect("url"));
        let listes = ok(&h, "agent_resident", json!({"action": "list"}));
        assert_eq!(listes["residents"][0]["name"], nom, "{listes}");

        let etat = ok_at(port, "status", json!({}));
        assert_eq!(
            (etat["class"].as_str(), etat["state"].as_str()),
            (Some(nom), Some("idle")),
            "{etat}"
        );
        assert_eq!(etat["session"], session.as_str(), "la session survit à la résidence");
        let reponse = ok_at(port, "ask", json!({"prompt": "tu es là ?"}));
        assert!(reponse["reply"].as_str().unwrap().contains("echo:tu es là ?"), "{reponse}");

        let souvenir =
            ok_at(port, "memory_store", json!({"text": format!("le salon de {nom} est calme")}));
        let id = souvenir["id"].as_str().expect("id").to_string();
        let trouve = ok_at(port, "memory_search", json!({"query": "salon calme"}));
        assert_eq!(trouve["results"][0]["id"], id.as_str(), "{trouve}");
        ok_at(port, "memory_forget", json!({"id": id}));
        let vide = ok_at(port, "memory_search", json!({"query": "salon calme"}));
        assert!(vide["results"].as_array().unwrap().is_empty(), "{vide}");

        let hist = ok_at(port, "history", json!({"limit": 10}));
        assert_eq!(
            hist["entries"].as_array().unwrap().len(),
            3,
            "2 tours d'instance + 1 ask : {hist}"
        );
        ok_at(port, "logs", json!({}));
        ok_at(port, "config", json!({}));
        assert_eq!(ok_at(port, "session", json!({"action": "show"}))["session"], session.as_str());
        ok_at(port, "reload", json!({}));

        ok(&h, "agent_resident", json!({"action": "stop", "name": nom}));
        assert!(
            ok(&h, "agent_resident", json!({"action": "list"}))["residents"]
                .as_array()
                .unwrap()
                .is_empty()
        );

        // 6. Mode agent avec pont HTTP : /health, /status (classe), /send, /reset.
        let agent = start_agent(
            &h,
            std::path::Path::new(env!("CARGO_BIN_EXE_swarm-control")),
            &["--agent", nom, "--bridge", "0"],
        );
        let pont = agent.bridge.expect("port du pont");
        let (statut, sante) = http(pont, "GET", "/health", None);
        assert_eq!(
            (statut, sante["agent"].as_str(), sante["status"].as_str()),
            (200, Some(nom), Some("ok")),
            "{sante}"
        );
        let (_, etat) = http(pont, "GET", "/status", None);
        assert_eq!(
            (etat["agent"].as_str(), etat["class"].as_str()),
            (Some(nom), Some(nom)),
            "{etat}"
        );
        let envoye = send(pont, "message par le pont");
        assert!(envoye["result"].as_str().unwrap().contains("message par le pont"), "{envoye}");
        let (statut, remis) = http(pont, "POST", "/reset", None);
        assert_eq!((statut, &remis["ok"]), (200, &json!(true)), "{remis}");
        drop(agent);
    }

    // 7. Suppression : définition, session et liste.
    ok(&h, "delete_agent", json!({"name": nom, "runner": runner}));
    let apres = ok(&h, "list_agents", json!({}));
    assert!(
        apres["agents"]
            .as_array()
            .unwrap()
            .iter()
            .all(|a| !(a["name"] == nom && a["runner"] == runner)),
        "{apres}"
    );
}

macro_rules! agents_modeles {
    ($($claude:ident, $hermes:ident, $agy:ident => $nom:literal),+ $(,)?) => {
        $(
            #[test]
            fn $claude() {
                verifier_agent($nom, "claude", true);
            }
            #[test]
            fn $hermes() {
                verifier_agent($nom, "hermes", false);
            }
            #[test]
            fn $agy() {
                verifier_agent($nom, "antigravity", false);
            }
        )+
    };
}

agents_modeles! {
    l_agent_discord_est_nominal, l_agent_discord_hermes_est_nominal, l_agent_discord_antigravity_est_nominal => "discord",
    l_agent_whatsapp_est_nominal, l_agent_whatsapp_hermes_est_nominal, l_agent_whatsapp_antigravity_est_nominal => "whatsapp",
    l_agent_x_est_nominal, l_agent_x_hermes_est_nominal, l_agent_x_antigravity_est_nominal => "x",
    l_agent_google_est_nominal, l_agent_google_hermes_est_nominal, l_agent_google_antigravity_est_nominal => "google",
    l_agent_trading_est_nominal, l_agent_trading_hermes_est_nominal, l_agent_trading_antigravity_est_nominal => "trading",
    l_agent_custom_est_nominal, l_agent_custom_hermes_est_nominal, l_agent_custom_antigravity_est_nominal => "custom",
    l_agent_coordinator_est_nominal, l_agent_coordinator_hermes_est_nominal, l_agent_coordinator_antigravity_est_nominal => "coordinator",
    l_agent_coder_est_nominal, l_agent_coder_hermes_est_nominal, l_agent_coder_antigravity_est_nominal => "coder",
    l_agent_explorer_est_nominal, l_agent_explorer_hermes_est_nominal, l_agent_explorer_antigravity_est_nominal => "explorer",
    l_agent_browser_est_nominal, l_agent_browser_hermes_est_nominal, l_agent_browser_antigravity_est_nominal => "browser",
    l_agent_monitor_est_nominal, l_agent_monitor_hermes_est_nominal, l_agent_monitor_antigravity_est_nominal => "monitor",
    l_agent_verifier_est_nominal, l_agent_verifier_hermes_est_nominal, l_agent_verifier_antigravity_est_nominal => "verifier",
}

/// La liste des modèles de ce fichier est exactement celle des modèles intégrés : un modèle
/// ajouté sans test nominal fait échouer celui-ci.
#[test]
fn every_builtin_template_has_a_nominal_agent_test() {
    let h = start(REQUISES);
    let mut noms: Vec<String> = ok(&h, "list_agents", json!({"templates": true}))["templates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect();
    noms.sort();
    assert_eq!(
        noms,
        [
            "browser",
            "coder",
            "coordinator",
            "custom",
            "discord",
            "explorer",
            "google",
            "monitor",
            "trading",
            "verifier",
            "whatsapp",
            "x"
        ]
    );
}
