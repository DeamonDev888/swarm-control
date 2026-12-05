//! Moteur `zcode` factice d'AutoClaw : `fake_cli zcode.cjs -p <prompt> … --json` (tour
//! headless, résumé JSON sur stdout), `login <fournisseur>`, `logout`, `version`.
//!
//! Déclencheurs dans le prompt : `SLEEP` (dort 60 s), `DEADSESSION` (échoue si une
//! session est reprise), `ENGINEFAIL` (erreur du moteur), `NOLOGIN` (moteur sans
//! connexion : « Select a model before sending a message »).

use crate::args::Args;
use serde_json::json;
use std::path::PathBuf;

/// Invocation du moteur : `fake_cli <script> -p … | login | logout | version`. Le script est
/// un **chemin** (séparateur présent, jamais un drapeau ni un mot-clé comme `auth` ou `chat`)
/// en premier argument, suivi d'une sous-commande connue.
pub fn is_engine(args: &Args) -> bool {
    let Some(script) = args.list.first() else { return false };
    if script.starts_with('-') || !(script.contains('/') || script.contains('\\')) {
        return false;
    }
    matches!(
        args.list.get(1).map(String::as_str),
        Some("-p" | "--prompt" | "login" | "logout" | "version" | "--version" | "--help")
    )
}

/// Traite les invocations du moteur ; `true` si la commande est finie.
pub fn handle(args: &Args) -> bool {
    if !is_engine(args) {
        return false;
    }
    match args.list.get(1).map(String::as_str).unwrap_or("") {
        "version" | "--version" | "-V" => {
            println!("zcode 0.17.1 (fake-cli)");
        }
        "login" => login(args),
        "logout" => logout(),
        "-p" | "--prompt" => turn(args),
        "--help" | "-h" => {
            println!("usage: zcode [-p <prompt>] [--cwd DIR] [--mode M] [--resume ID] [--json]")
        }
        other => {
            eprintln!("Error: unknown command '{other}'");
            std::process::exit(1);
        }
    }
    true
}

fn data_dir() -> PathBuf {
    PathBuf::from(std::env::var("ZCODE_DATA_BASE_DIR").unwrap_or_default())
}

fn credentials_file() -> PathBuf {
    data_dir().join(".zcode").join("v2").join("credentials.json")
}

/// `zcode login <zai|bigmodel> --no-browser` : pose un fichier d'identifiants factice
/// (jamais lu par swarm-control, seule sa présence compte).
fn login(args: &Args) {
    let provider = args
        .list
        .iter()
        .skip(2)
        .find(|a| !a.starts_with('-'))
        .cloned()
        .unwrap_or_else(|| "zai".into());
    let path = credentials_file();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "{\"fake\":true}").unwrap();
    println!("Logged in to {provider} (fake-cli)");
}

fn logout() {
    let _ = std::fs::remove_file(credentials_file());
    println!("Logged out (fake-cli)");
}

fn turn(args: &Args) {
    let prompt = args.after("-p").unwrap_or_default();
    let resume = args.after("--resume");
    if prompt.contains("SLEEP") {
        std::thread::sleep(std::time::Duration::from_secs(60));
    }
    if let (true, Some(sid)) = (prompt.contains("DEADSESSION"), resume.as_ref()) {
        eprintln!("Error: Session not found: {sid} (traceId: trace-dead)");
        std::process::exit(1);
    }
    if prompt.contains("ENGINEFAIL") {
        eprintln!("Error: Unknown model (traceId: trace-fail)");
        std::process::exit(1);
    }
    if prompt.contains("NOLOGIN") {
        eprintln!("Error: Select a model before sending a message");
        std::process::exit(1);
    }
    let session = resume.unwrap_or_else(|| format!("sess-{}-{}", std::process::id(), prompt.len()));
    let response = format!(
        "echo:{}|resumed:{}|mode:{}|agent:{}",
        prompt.trim(),
        args.after("--resume").unwrap_or_else(|| "none".into()),
        args.after("--mode").unwrap_or_else(|| "-".into()),
        std::env::var("SWARM_AGENT_NAME").unwrap_or_default(),
    );
    let summary = json!({
        "sessionId": session,
        "traceId": "trace-fake",
        "turnId": "turn-fake",
        "response": response,
        "model": args.after("--model").unwrap_or_else(|| "zai_glm-5.3-flash".into()),
        "usage": { "inputTokens": prompt.len(), "outputTokens": response.len() },
        "eventCount": 3,
        "projection": { "cwd": args.after("--cwd").unwrap_or_default() },
    });
    println!("{}", serde_json::to_string_pretty(&summary).unwrap());
}
