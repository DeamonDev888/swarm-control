//! Harnais AutoClaw : agent du runner `autoclaw` (profil + moteur headless isolé) et outil
//! MCP `autoclaw_profile` (profils, comptes, modèles, fenêtres).

use crate::harness::{cli, start};
use crate::rpc::{call, ok, session_of};
use serde_json::json;

#[test]
fn autoclaw_agent_lifecycle_sessions_and_errors() {
    let h = start(&[]);
    let created = ok(
        &h,
        "create_agent",
        json!({
            "name": "nova",
            "runner": "autoclaw",
            "prompt": "Tu es Nova.",
            "model": "GLM-5.3-Flash",
            "provider": "bigmodel"
        }),
    );
    assert_eq!(created["runner"], "autoclaw");
    // Définition de l'agent : `<ws>/agents/nova/.autoclaw/` (persona, réglages, moteur isolé).
    let profile = h.ws.join("agents").join("nova").join(".autoclaw");
    assert_eq!(std::fs::read_to_string(profile.join("prompt.md")).unwrap(), "Tu es Nova.");
    assert!(profile.join("settings.json").is_file());
    assert!(profile.join("zcode").is_dir(), "dossier de données du moteur");
    let secret = std::fs::read_to_string(profile.join("credential-secret")).unwrap();
    assert!(secret.len() >= 64, "secret du magasin d'identifiants");
    // Le dossier AutoClaw du profil (racine par défaut : <home>/AutoClaw-profils) est prêt.
    assert!(h.root().join("AutoClaw-profils").join("nova").is_dir());

    // Doublon refusé.
    let (err, _) =
        call(&h, "create_agent", json!({"name": "nova", "runner": "autoclaw", "prompt": "x"}));
    assert!(err);

    // Présent dans list_agents (avec details:true pour le modèle).
    let listed = ok(&h, "list_agents", json!({"details": true}));
    let nova = listed["agents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["name"] == "nova")
        .expect("nova listé");
    assert_eq!(
        (nova["runner"].as_str(), nova["model"].as_str()),
        (Some("autoclaw"), Some("GLM-5.3-Flash"))
    );

    // Premier tour : persona en tête, mode de l'agent, session rendue par le moteur.
    let first = ok(
        &h,
        "run_agent",
        json!({"runner": "autoclaw", "agentName": "nova", "prompt": "bonjour"}),
    );
    let text = first["result"].as_str().unwrap();
    assert!(text.contains("Tu es Nova."), "{text}");
    assert!(text.contains("bonjour"), "{text}");
    assert!(text.contains("resumed:none"), "{text}");
    assert!(text.contains("mode:yolo"), "{text}");
    assert!(text.contains("agent:nova"), "{text}");
    let sid = first["sessionId"].as_str().unwrap().to_string();
    assert!(!sid.is_empty());
    assert_eq!(session_of(&h.ws, "autoclaw", "nova").as_deref(), Some(sid.as_str()));

    // Deuxième tour : reprise de la session.
    let second =
        ok(&h, "run_agent", json!({"runner": "autoclaw", "agentName": "nova", "prompt": "encore"}));
    assert!(second["result"].as_str().unwrap().contains(&format!("resumed:{sid}")));
    assert_eq!(second["sessionId"], sid.as_str());

    // Session morte : relancé à neuf, sans erreur.
    let retry = ok(
        &h,
        "run_agent",
        json!({"runner": "autoclaw", "agentName": "nova", "prompt": "DEADSESSION"}),
    );
    assert!(retry["error"].is_null(), "{retry}");
    assert!(retry["result"].as_str().unwrap().contains("resumed:none"));
    assert_ne!(retry["sessionId"].as_str().unwrap(), sid.as_str());

    // Erreur du moteur : message d'erreur, code non nul.
    let (err, msg) = call(
        &h,
        "run_agent",
        json!({"runner": "autoclaw", "agentName": "nova", "prompt": "ENGINEFAIL"}),
    );
    let msg = msg.to_string();
    assert!(err && msg.contains("ENGINE_ERROR") && msg.contains("Unknown model"), "{msg}");

    // Moteur non connecté : la cause et la remédiation sont nommées.
    let (err, msg) = call(
        &h,
        "run_agent",
        json!({"runner": "autoclaw", "agentName": "nova", "prompt": "NOLOGIN"}),
    );
    let msg = msg.to_string();
    assert!(err && msg.contains("auth login --runner autoclaw --agent nova"), "{msg}");

    // agent_config : réglages (modèle) et état du moteur ; jamais le secret du magasin.
    let cfg = ok(&h, "agent_config", json!({"action": "get", "name": "nova"}));
    let settings = cfg["files"]["settings.json"].as_str().unwrap();
    assert!(settings.contains("GLM-5.3-Flash") && settings.contains("bigmodel"), "{settings}");
    assert!(!settings.contains(&secret), "secret du moteur exposé");
    let engine = cfg["files"]["engine.json"].as_str().unwrap();
    assert!(engine.contains("\"loggedIn\":false") && engine.contains("bigmodel"), "{engine}");
    ok(
        &h,
        "agent_config",
        json!({"action": "set", "name": "nova", "model": "GLM-5.3", "mode": "guarded"}),
    );
    let settings =
        ok(&h, "agent_config", json!({"action": "get", "name": "nova"}))["files"]["settings.json"]
            .as_str()
            .unwrap()
            .to_string();
    assert!(settings.contains("GLM-5.3\"") && settings.contains("guarded"), "{settings}");

    // CLI : `autoclaw doctor --json` voit l'agent et la version du moteur.
    let (code, out, err) = cli(&h, &["autoclaw", "doctor", "--json"]);
    assert_eq!((code, err.as_str()), (0, ""), "{out}");
    let doc: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(doc["agents"], json!(["nova"]));
    assert_eq!(doc["engineVersion"], "zcode 0.17.1 (fake-cli)");

    // Suppression : l'agent disparaît, le profil AutoClaw (compte et données) est conservé.
    ok(&h, "delete_agent", json!({"name": "nova", "runner": "autoclaw"}));
    assert!(!profile.join("settings.json").exists());
    assert!(
        h.root().join("AutoClaw-profils").join("nova").is_dir(),
        "delete_agent garde le profil"
    );
    let listed = cli(&h, &["autoclaw", "profiles", "--json"]).1;
    let listed: serde_json::Value = serde_json::from_str(&listed).unwrap();
    assert_eq!(listed["count"], 1, "{listed}");
    assert_eq!(listed["profiles"][0]["name"], "nova");
}

/// Un profil AutoClaw factice : compte public + catalogue de modèles, aucun identifiant.
fn fake_profile(root: &std::path::Path, name: &str) -> std::path::PathBuf {
    let dir = root.join(name);
    let account = dir.join("accounts").join("acc-1");
    std::fs::create_dir_all(account.join("runtime").join("model-catalog")).unwrap();
    std::fs::create_dir_all(dir.join("device")).unwrap();
    std::fs::write(
        dir.join("device").join("active-product-account.json"),
        json!({"accountKey": "acc-1"}).to_string(),
    )
    .unwrap();
    std::fs::write(
        account.join("account-profile.json"),
        json!({
            "lastOAuthProvider": "zai",
            "profile": {"displayName": "Compte 9", "email": "c9@example.test", "lastLoginAt": 1_700_000_000_000u64}
        })
        .to_string(),
    )
    .unwrap();
    std::fs::write(
        account.join("runtime").join("model-catalog").join("remote-snapshot.json"),
        json!({"models": [
            {"id": "zai_glm-5.3-flash", "name": "GLM-5.3-Flash", "reasoning": true,
             "contextWindow": 200_000, "reasoningLevels": ["low", "high"]},
            {"id": "zai_glm-5.4", "name": "GLM-5.4"}
        ]})
        .to_string(),
    )
    .unwrap();
    dir
}

#[test]
fn autoclaw_profile_tool_lists_inspects_adopts_and_purges() {
    let root = std::env::temp_dir().join(format!("swarm-autoclaw-profils-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let profiles = root.join("profils");
    let compte9 = fake_profile(&profiles, "compte9");
    std::fs::create_dir_all(profiles.join("vide")).unwrap();
    std::fs::create_dir_all(profiles.join("x y")).unwrap(); // nom invalide : ignoré
    let h = start(&[("AUTOCLAW_PROFILES_ROOT", profiles.to_str().unwrap())]);

    // list : profils triés, compte, modèles de l'union.
    let listed = ok(&h, "autoclaw_profile", json!({"action": "list"}));
    assert_eq!(listed["profilesRoot"].as_str(), Some(profiles.to_string_lossy().as_ref()));
    let items = listed["profiles"].as_array().unwrap();
    let names: Vec<&str> = items.iter().map(|p| p["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["compte9", "vide"]);
    assert_eq!((listed["count"].as_u64(), listed["connected"].as_u64()), (Some(2), Some(1)));
    let c9 = &items[0];
    assert_eq!(c9["account"], "c9@example.test");
    assert_eq!(c9["accounts"][0]["provider"], "zai");
    let ids: Vec<&str> =
        c9["models"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["zai_glm-5.3-flash", "zai_glm-5.4"]);
    assert_eq!(
        (c9["running"].as_bool(), items[1]["models"].as_array().unwrap().len()),
        (Some(false), 0)
    );

    // inspect : taille, compte, pas d'agent lié.
    let fiche = ok(&h, "autoclaw_profile", json!({"action": "inspect", "profile": "compte9"}));
    assert!(fiche["profile"]["sizeBytes"].as_u64().unwrap() > 0);
    assert!(fiche["profile"]["agent"].is_null());
    assert_eq!(fiche["profile"]["accounts"][0]["displayName"], "Compte 9");

    // models : d'un profil, puis de tous.
    let models = ok(&h, "autoclaw_profile", json!({"action": "models", "profile": "compte9"}));
    assert_eq!(models["models"][0]["reasoningLevels"], json!(["low", "high"]));
    assert_eq!(
        ok(&h, "autoclaw_profile", json!({"action": "models"}))["models"].as_array().unwrap().len(),
        2
    );

    // adopt : crée l'agent lié au profil (une seule fois).
    let adopted = ok(&h, "autoclaw_profile", json!({"action": "adopt", "profile": "compte9"}));
    assert_eq!((adopted["adopted"].as_bool(), adopted["exists"].as_bool()), (Some(true), None));
    let again = ok(&h, "autoclaw_profile", json!({"action": "adopt", "profile": "compte9"}));
    assert_eq!((again["adopted"].as_bool(), again["exists"].as_bool()), (Some(false), Some(true)));
    let agents = ok(&h, "list_agents", json!({}));
    assert!(
        agents["agents"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["name"] == "compte9" && a["runner"] == "autoclaw")
    );
    let fiche = ok(&h, "autoclaw_profile", json!({"action": "inspect", "profile": "compte9"}));
    assert_eq!(fiche["profile"]["agent"], "compte9");

    // purge refusé tant qu'un agent y est lié ; stop sans instance ; launch rend un PID.
    let (err, msg) = call(&h, "autoclaw_profile", json!({"action": "purge", "profile": "compte9"}));
    assert!(err && msg.to_string().contains("delete_agent"), "{msg}");
    assert!(compte9.is_dir());
    let stopped = ok(&h, "autoclaw_profile", json!({"action": "stop", "profile": "vide"}));
    assert_eq!(
        (stopped["running"].as_bool(), stopped["profile"].as_str()),
        (Some(false), Some("vide"))
    );
    let launched = ok(&h, "autoclaw_profile", json!({"action": "launch", "profile": "vide"}));
    assert_eq!(launched["launched"], true);
    assert!(launched["pid"].as_u64().unwrap() > 0);

    // Nom de profil invalide : refusé avant toute action.
    let (err, msg) = call(&h, "autoclaw_profile", json!({"action": "inspect", "profile": "../x"}));
    assert!(err && msg.to_string().contains("invalide"), "{msg}");

    // purge d'un profil non lié : dossier supprimé, puis profil absent.
    let purged = ok(&h, "autoclaw_profile", json!({"action": "purge", "profile": "vide"}));
    assert_eq!(purged["purged"], true);
    assert!(!profiles.join("vide").exists());
    let missing = ok(&h, "autoclaw_profile", json!({"action": "purge", "profile": "vide"}));
    assert_eq!(missing["missing"], true);

    // CLI : profils au format lisible, puis `autoclaw models --json`.
    let (code, out, _) = cli(&h, &["autoclaw", "profiles"]);
    assert_eq!(code, 0);
    assert!(out.contains("compte9") && out.contains("c9@example.test"), "{out}");
    let (code, out, _) = cli(&h, &["autoclaw", "models", "--json"]);
    assert_eq!(code, 0);
    assert!(out.contains("zai_glm-5.4"), "{out}");
    let _ = std::fs::remove_dir_all(&root);
}
