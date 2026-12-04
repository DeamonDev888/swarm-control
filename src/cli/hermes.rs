//! `hermes` : pilotage complet et natif de Hermes Agent depuis `swarm-control`.
//!
//! - `swarm-control hermes status [--json]` : inspection structurée locale (sans secret) ;
//! - `swarm-control hermes login [provider] [args…]` : `hermes auth add <P>` / `portal` / `model` ;
//! - `swarm-control hermes logout [provider]` : déconnexion ;
//! - toute autre sous-commande (`auth`, `model`, `fallback`, `profile`, `skills`, `mcp`,
//!   `sessions`, `config`, `gateway`, `portal`, `plugins`, `cron`, `doctor`, `setup`,
//!   `update`, `chat`, `logs`, `dashboard`, `usage`, `insights`, `--help`, …) : relais
//!   interactif transparent vers `hermes` (avec `-p <agent>` si `--agent` est posé).

use super::args::Options;
use super::output;
use crate::agents::hermes_auth::{self, HermesAuthStatus};

pub fn run(options: &Options, agent: Option<&str>, args: &[String]) -> Result<(), String> {
    let [sub, rest @ ..] = args else {
        return Err("hermes attend une sous-commande (voir --help).".into());
    };
    match sub.as_str() {
        "status" if rest.is_empty() || rest == ["--json"] => {
            let want_json = options.json || rest.iter().any(|a| a == "--json");
            let status = hermes_auth::inspect(agent);
            if want_json {
                output::json(&status.to_json());
            } else {
                print_status(&status);
            }
            Ok(())
        }
        "login" => {
            let (provider, extra) = split_optional_provider(rest);
            let target = provider.or(options.provider.as_deref());
            hermes_auth::login(agent, target, &extra)
        }
        "logout" => {
            let (provider, _) = split_optional_provider(rest);
            let target = provider.or(options.provider.as_deref());
            hermes_auth::logout(agent, target)
        }
        _ => hermes_auth::run_interactive(agent, args),
    }
}

fn split_optional_provider(rest: &[String]) -> (Option<&str>, Vec<String>) {
    if let Some(idx) = rest.iter().position(|a| !a.starts_with('-')) {
        let provider = Some(rest[idx].as_str());
        let mut extra = Vec::with_capacity(rest.len().saturating_sub(1));
        for (i, item) in rest.iter().enumerate() {
            if i != idx {
                extra.push(item.clone());
            }
        }
        (provider, extra)
    } else {
        (None, rest.to_vec())
    }
}

/// Affiche un résumé lisible de l'installation et de l'authentification Hermes.
pub fn print_status(status: &HermesAuthStatus) {
    let version = status.version.as_deref().unwrap_or(if status.binary_found {
        "détecté"
    } else {
        "introuvable"
    });
    println!("binaire       : {} ({version})", status.binary.display());
    println!("HERMES_HOME   : {}", status.hermes_home.display());
    if let Some(p) = &status.profile {
        println!("profil ciblé  : {p}");
    }
    if let Some(ap) = &status.active_provider {
        println!("provider actif: {ap}");
    }
    if status.providers.is_empty() {
        println!("providers auth: aucun");
    } else {
        println!("providers auth:");
        for prov in &status.providers {
            let types =
                if prov.auth_types.is_empty() { "-".into() } else { prov.auth_types.join(", ") };
            let labels = if prov.labels.is_empty() {
                String::new()
            } else {
                format!(" · labels: {}", prov.labels.join(", "))
            };
            let pool = if prov.pool_count > 0 {
                format!(" · pool: {}/{} actif(s)", prov.active_count, prov.pool_count)
            } else {
                String::new()
            };
            println!("  - {} [{}] ({types}{pool}{labels})", prov.name, prov.source);
        }
    }
    if status.env_vars.is_empty() {
        println!("clés .env     : aucune");
    } else {
        println!("clés .env     : {}", status.env_vars.join(", "));
    }
    if status.profiles.is_empty() {
        println!("profils       : aucun");
    } else {
        let rows: Vec<Vec<String>> = status
            .profiles
            .iter()
            .map(|p| {
                vec![
                    p.name.clone(),
                    p.model.clone().unwrap_or_else(|| "-".into()),
                    p.provider.clone().unwrap_or_else(|| "-".into()),
                    p.mcp_count.to_string(),
                    p.skills_count.to_string(),
                    if p.has_credentials { "ok".into() } else { "absent".into() },
                ]
            })
            .collect();
        println!();
        print!(
            "{}",
            output::table(&["PROFIL", "MODÈLE", "PROVIDER", "MCP", "SKILLS", "AUTH"], &rows)
        );
    }
}
