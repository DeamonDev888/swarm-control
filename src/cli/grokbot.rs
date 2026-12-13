//! `grokbot <cmd>` : pilote le harnais Grokbot (`models [--free] [--refresh]`, `doctor`).

use super::args::Options;
use super::output;
use crate::agents::grokbot_auth;
use crate::agents::grokbot_models::{self, ModelsQuery};
use serde_json::Value;

const USAGE: &str = "usage : swarm-control grokbot models [--free] [--refresh] [--json]\n        \
     swarm-control grokbot doctor [--json]";

pub fn run(options: &Options, args: &[String]) -> Result<(), String> {
    let mut sub: Option<&str> = None;
    let mut free_only = false;
    let mut refresh = false;
    let mut json_flag = options.json;

    for arg in args {
        match arg.as_str() {
            "--free" => free_only = true,
            "--refresh" => refresh = true,
            "--json" => json_flag = true,
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(());
            }
            other if other.starts_with('-') => {
                return Err(format!("grokbot: option inconnue '{other}' ({USAGE})"));
            }
            other => {
                if sub.is_none() {
                    sub = Some(other);
                } else {
                    return Err(format!("grokbot: argument en trop '{other}' ({USAGE})"));
                }
            }
        }
    }

    let Some(cmd) = sub else {
        return Err(USAGE.into());
    };
    crate::config::init(options.workspace.clone());
    match cmd {
        "models" => {
            let query = ModelsQuery { free_only, refresh };
            let out = grokbot_models::list_json(&query)?;
            if json_flag {
                output::json(&out);
            } else {
                print_models(&out);
            }
            Ok(())
        }
        "doctor" => {
            let status = grokbot_auth::account_status();
            let out = status.to_json();
            if json_flag {
                output::json(&out);
            } else {
                if status.installed {
                    println!("grokbot binaire : OK ({})", status.binary.display());
                } else {
                    println!("grokbot binaire : introuvable ({})", status.binary.display());
                }
                if let Some(var) = &status.api_key_var {
                    println!("grokbot auth    : clé API ({var})");
                } else if let Some(cfg) = &status.config_path {
                    println!("grokbot auth    : config CLI ({})", cfg.display());
                } else {
                    println!("grokbot auth    : non authentifié (définis XAI_API_KEY dans .env)");
                }
            }
            Ok(())
        }
        other => Err(format!("grokbot: sous-commande inconnue '{other}' ({USAGE})")),
    }
}

fn print_models(out: &Value) {
    let Some(models) = out["models"].as_array() else {
        return;
    };
    if models.is_empty() {
        println!("aucun modèle Grokbot trouvé.");
        return;
    }
    let rows: Vec<Vec<String>> = models
        .iter()
        .map(|m| {
            let id = m["id"].as_str().unwrap_or("-").to_string();
            let name = m["name"].as_str().unwrap_or("-").to_string();
            let ctx = m["contextLimit"].as_u64().map(fmt_tokens).unwrap_or_else(|| "-".into());
            let out_lim = m["outputLimit"].as_u64().map(fmt_tokens).unwrap_or_else(|| "-".into());
            let reasoning = if m["reasoning"].as_bool().unwrap_or(false) { "oui" } else { "non" };
            let vision = if m["vision"].as_bool().unwrap_or(false) { "oui" } else { "non" };
            vec![id, name, ctx, out_lim, reasoning.into(), vision.into()]
        })
        .collect();
    print!(
        "{}",
        output::table(&["MODÈLE", "NOM", "CONTEXTE", "SORTIE", "RAISONNEMENT", "VISION"], &rows)
    );
}

fn fmt_tokens(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{}M", n / 1_000_000)
    } else if n >= 1_000 {
        format!("{}k", n / 1_000)
    } else {
        n.to_string()
    }
}
