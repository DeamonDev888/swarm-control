//! `opencode <cmd>` : pilote le harnais OpenCode (`models [--free] [--refresh] [provider]`, `doctor`).

use super::args::Options;
use super::output;
use crate::agents::opencode_models::{self, ModelsQuery};
use crate::binaries;
use serde_json::{Value, json};

const USAGE: &str = "usage : swarm-control opencode models [provider] [--free] [--refresh] [--json]\n        \
     swarm-control opencode doctor [--json]";

pub fn run(options: &Options, args: &[String]) -> Result<(), String> {
    let mut sub: Option<&str> = None;
    let mut provider: Option<String> = options.provider.clone();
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
                return Err(format!("opencode: option inconnue '{other}' ({USAGE})"));
            }
            other => {
                if sub.is_none() {
                    sub = Some(other);
                } else if provider.is_none() {
                    provider = Some(other.to_string());
                } else {
                    return Err(format!("opencode: argument en trop '{other}' ({USAGE})"));
                }
            }
        }
    }

    let Some(cmd) = sub else {
        return Err(USAGE.into());
    };
    match cmd {
        "models" => {
            crate::config::init(options.workspace.clone());
            let query = ModelsQuery { provider: provider.as_deref(), free_only, refresh };
            let out = opencode_models::list_json(&query)?;
            if json_flag {
                output::json(&out);
            } else {
                print_models(&out);
            }
            Ok(())
        }
        "doctor" => {
            let bin = binaries::opencode_binary();
            let exists = bin.is_file();
            let out = json!({
                "runner": "opencode",
                "binary": bin.display().to_string(),
                "found": exists,
            });
            if json_flag {
                output::json(&out);
            } else if exists {
                println!("opencode: OK ({})", bin.display());
            } else {
                println!("opencode: introuvable ({})", bin.display());
            }
            Ok(())
        }
        other => Err(format!("opencode: sous-commande inconnue '{other}' ({USAGE})")),
    }
}

fn print_models(out: &Value) {
    let Some(models) = out["models"].as_array() else {
        return;
    };
    if models.is_empty() {
        println!("aucun modèle OpenCode trouvé.");
        return;
    }
    let rows: Vec<Vec<String>> = models
        .iter()
        .map(|m| {
            let id = m["id"].as_str().unwrap_or("-").to_string();
            let name = m["name"].as_str().unwrap_or("-").to_string();
            let free = if m["free"].as_bool().unwrap_or(false) { "oui" } else { "non" }.to_string();
            let ctx = m["contextLimit"].as_u64().map(fmt_tokens).unwrap_or_else(|| "-".into());
            let out_lim = m["outputLimit"].as_u64().map(fmt_tokens).unwrap_or_else(|| "-".into());
            let variants = m["variants"]
                .as_array()
                .map(|arr| {
                    let v: Vec<&str> = arr.iter().filter_map(Value::as_str).collect();
                    if v.is_empty() { "-".into() } else { v.join(", ") }
                })
                .unwrap_or_else(|| "-".into());
            vec![id, name, free, ctx, out_lim, variants]
        })
        .collect();
    print!(
        "{}",
        output::table(&["MODÈLE", "NOM", "GRATUIT", "CONTEXTE", "SORTIE", "VARIANTES"], &rows)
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
