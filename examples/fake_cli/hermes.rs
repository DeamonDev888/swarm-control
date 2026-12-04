//! Commandes natives factices pour Hermes Agent v0.23.4 (`--version`, `auth`, `model`, `portal`, …).

use crate::args::Args;
use serde_json::json;
use std::path::{Path, PathBuf};

/// Traite les invocations Hermes non-`chat` quand `SWARM_RUNNER=hermes` est posé.
pub fn handle(args: &Args) -> bool {
    if !args.is_hermes_cli() || args.has("chat") {
        return false;
    }
    let (profile, rest) = strip_profile_flag(&args.list);
    let target_dir = target_dir(&args.hermes_home, profile.as_deref());
    let Some(first) = rest.first().map(String::as_str) else {
        return false;
    };
    match first {
        "--version" | "-V" | "version" => {
            println!("Hermes Agent v0.23.4 (fake-cli)");
            true
        }
        "--help" | "-h" => {
            println!(
                "usage: hermes [-p PROFILE] {{chat,auth,model,fallback,profile,skills,mcp,sessions,config,gateway,portal,doctor,logout}}"
            );
            true
        }
        "auth" => handle_auth(&target_dir, &rest[1..]),
        "model" => {
            let provider = rest
                .iter()
                .find(|a| !a.starts_with('-'))
                .map(String::as_str)
                .unwrap_or("openrouter");
            write_provider_auth(&target_dir, provider, "oauth");
            println!("Configured Hermes model/provider: {provider}");
            true
        }
        "portal" => {
            write_provider_auth(&target_dir, "nous", "oauth");
            println!("Logged in to Nous Portal");
            true
        }
        "logout" => {
            let _ = std::fs::remove_file(target_dir.join("auth.json"));
            println!("Logged out from Hermes");
            true
        }
        "skills" | "mcp" | "fallback" | "sessions" | "config" | "gateway" | "plugins" | "cron"
        | "doctor" | "status" | "logs" | "dashboard" | "usage" | "insights" | "setup"
        | "update" => {
            let label = profile.as_deref().unwrap_or("default");
            println!("hermes {first} ok (profile={label})");
            true
        }
        other => {
            eprintln!("hermes: unknown command '{other}'");
            std::process::exit(1);
        }
    }
}

fn strip_profile_flag(list: &[String]) -> (Option<String>, &[String]) {
    if list.len() >= 2 && (list[0] == "-p" || list[0] == "--profile") {
        (Some(list[1].clone()), &list[2..])
    } else {
        (None, list)
    }
}

fn target_dir(hermes_home: &str, profile: Option<&str>) -> PathBuf {
    let base = PathBuf::from(hermes_home);
    match profile {
        Some(p) if !p.is_empty() => base.join("profiles").join(p),
        _ => base,
    }
}

fn handle_auth(dir: &Path, args: &[String]) -> bool {
    let sub = args.first().map(String::as_str).unwrap_or("list");
    match sub {
        "add" => {
            let provider = args
                .get(1)
                .filter(|s| !s.starts_with('-'))
                .map(String::as_str)
                .unwrap_or("openrouter");
            let auth_type = args
                .windows(2)
                .find(|w| w[0] == "--type")
                .map(|w| w[1].as_str())
                .unwrap_or("oauth");
            write_provider_auth(dir, provider, auth_type);
            println!("Authenticated provider '{provider}' ({auth_type})");
            true
        }
        "list" | "status" => {
            let path = dir.join("auth.json");
            if let Ok(raw) = std::fs::read_to_string(&path) {
                println!("{raw}");
                true
            } else {
                eprintln!("No Hermes credentials configured");
                std::process::exit(1);
            }
        }
        "logout" | "remove" => {
            let provider = args.get(1).map(String::as_str);
            remove_provider_auth(dir, provider);
            println!("Removed Hermes credentials");
            true
        }
        "refresh" => {
            println!("Refreshed credentials");
            true
        }
        other => {
            eprintln!("unknown hermes auth subcommand: {other}");
            std::process::exit(2);
        }
    }
}

fn write_provider_auth(dir: &Path, provider: &str, auth_type: &str) {
    let path = dir.join("auth.json");
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    let mut doc: serde_json::Value = std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| json!({"version": 1, "providers": {}, "credential_pool": {}}));
    doc["active_provider"] = json!(provider);
    if doc.get("providers").and_then(|v| v.as_object()).is_none() {
        doc["providers"] = json!({});
    }
    doc["providers"][provider] = json!({"enabled": true, "auth_type": auth_type});
    if doc.get("credential_pool").and_then(|v| v.as_object()).is_none() {
        doc["credential_pool"] = json!({});
    }
    doc["credential_pool"][provider] = json!([{
        "id": format!("cred-{provider}"),
        "label": "default",
        "auth_type": auth_type,
        "access_token": "fake-hermes-secret-token",
        "status": "active",
    }]);
    std::fs::write(path, doc.to_string()).unwrap();
}

fn remove_provider_auth(dir: &Path, provider: Option<&str>) {
    let path = dir.join("auth.json");
    let Some(provider) = provider else {
        let _ = std::fs::remove_file(path);
        return;
    };
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return;
    };
    let Ok(mut doc) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return;
    };
    if let Some(map) = doc.get_mut("providers").and_then(|v| v.as_object_mut()) {
        map.remove(provider);
    }
    if let Some(map) = doc.get_mut("credential_pool").and_then(|v| v.as_object_mut()) {
        map.remove(provider);
    }
    let empty = doc.get("providers").and_then(|v| v.as_object()).is_some_and(|m| m.is_empty());
    if empty {
        let _ = std::fs::remove_file(path);
    } else {
        std::fs::write(path, doc.to_string()).unwrap();
    }
}
