//! Garde-fou de publication des agents x et google (PLAN §4.2 et §5) : le tour porte
//! `[PUBLICATION] verrouillée` tant que `SWARM_ALLOW_PUBLISH=1` n'est pas posé, puis le
//! marqueur disparaît à chaud quand le `.env` du workspace l'autorise.

use crate::harness::{Harness, start};
use crate::rpc::{ok, ok_at, port_of};
use serde_json::json;

const REQUISES: &[(&str, &str)] = &[
    ("X_API_TOKEN", "jeton-de-test"),
    ("GOOGLE_CLIENT_ID", "id-de-test"),
    ("GOOGLE_CLIENT_SECRET", "secret-de-test"),
    ("DISCORD_BOT_TOKEN", "jeton-discord"),
];

fn start_resident_from_template(h: &Harness, name: &str, template: &str) -> u16 {
    let created =
        ok(h, "create_agent", json!({ "name": name, "template": template, "resident": true }));
    let url = created["resident"]["url"].as_str().expect("résidence démarrée");
    port_of(url)
}

#[test]
fn x_and_google_residents_receive_publish_lock_marker_by_default() {
    let h = start(REQUISES);
    let port_x = start_resident_from_template(&h, "veilleur-x", "x");
    let port_google = start_resident_from_template(&h, "agenda-g", "google");

    for (port, prompt) in [(port_x, "poste une annonce"), (port_google, "envoie un mail")] {
        let rep = ok_at(port, "ask", json!({ "prompt": prompt }));
        let text = rep["reply"].as_str().unwrap();
        assert!(
            text.starts_with(&format!("echo:{prompt}")),
            "le marqueur doit être suffixé, jamais préfixé : {text}"
        );
        assert!(text.contains("[PUBLICATION] verrouillée"), "{text}");
        assert!(text.contains("brouillon"), "{text}");
        assert!(text.contains("SWARM_ALLOW_PUBLISH=1"), "{text}");

        let hist = ok_at(port, "history", json!({ "limit": 1 }));
        let entry = &hist["entries"][0];
        assert_eq!(entry["prompt"], prompt);
        assert!(
            entry["reply"].as_str().unwrap().contains("[PUBLICATION] verrouillée"),
            "journal attendu avec le marqueur : {entry}"
        );
    }
}

#[test]
fn hot_reloading_swarm_allow_publish_unlocks_and_relocks_without_restart() {
    let h = start(REQUISES);
    let port_x = start_resident_from_template(&h, "veilleur-x", "x");
    let port_google = start_resident_from_template(&h, "agenda-g", "google");

    // 1. Par défaut : verrouillé.
    for port in [port_x, port_google] {
        let rep = ok_at(port, "ask", json!({ "prompt": "tour initial" }));
        let text = rep["reply"].as_str().unwrap();
        assert!(text.contains("[PUBLICATION] verrouillée"), "{text}");
    }

    // 2. Autorisation ajoutée à chaud dans `<ws>/.env`, sans redémarrer les résidents.
    std::fs::write(h.ws.join(".env"), "SWARM_ALLOW_PUBLISH=1\n").unwrap();
    for (port, prompt) in [(port_x, "publie le post"), (port_google, "envoie la réponse")] {
        let rep = ok_at(port, "ask", json!({ "prompt": prompt }));
        let text = rep["reply"].as_str().unwrap();
        assert!(text.contains(&format!("echo:{prompt}")), "{text}");
        assert!(!text.contains("[PUBLICATION] verrouillée"), "doit être déverrouillé : {text}");
        assert!(!text.contains("brouillon"), "doit être déverrouillé : {text}");
    }

    // 3. Suppression du `.env` à chaud : le verrouillage revient au tour suivant.
    std::fs::remove_file(h.ws.join(".env")).unwrap();
    let relocked = ok_at(port_x, "ask", json!({ "prompt": "tour suivant" }));
    let text = relocked["reply"].as_str().unwrap();
    assert!(text.contains("[PUBLICATION] verrouillée"), "doit reverrouiller : {text}");
}

#[test]
fn non_one_values_keep_publish_locked_and_one_unlocks_from_start() {
    let h_locked = start(&[("X_API_TOKEN", "jeton-de-test"), ("SWARM_ALLOW_PUBLISH", "true")]);
    let port_locked = start_resident_from_template(&h_locked, "veilleur-true", "x");
    let rep_locked = ok_at(port_locked, "ask", json!({ "prompt": "essai" }));
    let text_locked = rep_locked["reply"].as_str().unwrap();
    assert!(text_locked.contains("[PUBLICATION] verrouillée"), "{text_locked}");

    let h_open = start(&[("X_API_TOKEN", "jeton-de-test"), ("SWARM_ALLOW_PUBLISH", "1")]);
    let port_open = start_resident_from_template(&h_open, "veilleur-un", "x");
    let rep_open = ok_at(port_open, "ask", json!({ "prompt": "essai ouvert" }));
    let text_open = rep_open["reply"].as_str().unwrap();
    assert!(text_open.contains("echo:essai ouvert"), "{text_open}");
    assert!(!text_open.contains("[PUBLICATION] verrouillée"), "{text_open}");
}

#[test]
fn other_models_never_receive_publish_lock_marker() {
    let h = start(REQUISES);
    let port_coder = start_resident_from_template(&h, "codeur", "coder");
    let port_discord = start_resident_from_template(&h, "salon", "discord");

    let created_raw = ok(
        &h,
        "create_agent",
        json!({ "name": "brut", "prompt": "Agent sans modèle.", "resident": true }),
    );
    let port_raw = port_of(created_raw["resident"]["url"].as_str().unwrap());

    for (port, prompt) in [
        (port_coder, "écris un module"),
        (port_discord, "salue le salon"),
        (port_raw, "réponds simplement"),
    ] {
        let rep = ok_at(port, "ask", json!({ "prompt": prompt }));
        let text = rep["reply"].as_str().unwrap();
        assert!(text.contains(&format!("echo:{prompt}")), "{text}");
        assert!(!text.contains("[PUBLICATION] verrouillée"), "{text}");
        assert!(!text.contains("brouillon"), "{text}");
    }
}
