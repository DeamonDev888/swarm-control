//! Gestion factice de `claude auth login | status | logout` pour les tests e2e.

use crate::args::Args;
use std::path::PathBuf;

/// Traite `auth login | status | logout` ; `true` si la commande est finie.
pub fn handle(args: &Args) -> bool {
    if args.list.first().map(String::as_str) != Some("auth") {
        return false;
    }
    let sub = args.list.get(1).map(String::as_str).unwrap_or("");
    let path = creds_path();
    match sub {
        "login" => {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            let email = args.after("--email").unwrap_or_else(|| "user@example.test".into());
            let doc = serde_json::json!({
                "claudeAiOauth": {
                    "accessToken": "fake-oauth-token",
                    "subscriptionType": "max",
                    "email": email,
                }
            });
            std::fs::write(&path, doc.to_string()).unwrap();
            println!("Logged in as {email}");
            true
        }
        "status" => {
            if path.is_file() {
                let raw = std::fs::read_to_string(&path).unwrap_or_default();
                let parsed: serde_json::Value =
                    serde_json::from_str(&raw).unwrap_or(serde_json::Value::Null);
                let email = parsed
                    .pointer("/claudeAiOauth/email")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("user@example.test");
                println!(
                    "{}",
                    serde_json::json!({
                        "loggedIn": true,
                        "authMethod": "claude.ai",
                        "subscriptionType": "max",
                        "email": email,
                        "apiProvider": "firstParty",
                    })
                );
                true
            } else {
                println!(
                    "{}",
                    serde_json::json!({
                        "loggedIn": false,
                        "authMethod": "none",
                        "apiProvider": "firstParty",
                    })
                );
                std::process::exit(1);
            }
        }
        "logout" => {
            let _ = std::fs::remove_file(&path);
            println!("Logged out");
            true
        }
        other => {
            eprintln!("unknown auth subcommand: {other}");
            std::process::exit(2);
        }
    }
}

fn creds_path() -> PathBuf {
    if let Some(dir) = std::env::var_os("CLAUDE_CONFIG_DIR").filter(|s| !s.is_empty()) {
        return PathBuf::from(dir).join(".credentials.json");
    }
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".claude").join(".credentials.json")
}
