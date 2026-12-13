//! `harness <status|install|update>` : statut, installation et mise à jour des harnais natifs.

use super::args::Options;
use super::output;
use crate::agents::Runner;
use crate::binaries::harness::{self, ActionOutcome};
use serde_json::Value;

const USAGE: &str = "usage : swarm-control harness status [runner] [--json]\n        \
     swarm-control harness install <runner> [--dry-run] [--json]\n        \
     swarm-control harness update <runner> [--dry-run] [--json]";

pub fn run(options: &Options, args: &[String]) -> Result<(), String> {
    let mut sub: Option<&str> = None;
    let mut target: Option<&str> = None;
    let mut dry_run = false;
    let mut json_flag = options.json;

    for arg in args {
        match arg.as_str() {
            "--dry-run" => dry_run = true,
            "--json" => json_flag = true,
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(());
            }
            other if other.starts_with('-') => {
                return Err(format!("harness: option inconnue '{other}' ({USAGE})"));
            }
            other => {
                if sub.is_none() {
                    sub = Some(other);
                } else if target.is_none() {
                    target = Some(other);
                } else {
                    return Err(format!("harness: argument en trop '{other}' ({USAGE})"));
                }
            }
        }
    }

    let Some(cmd) = sub else {
        return Err(USAGE.into());
    };
    crate::config::init(options.workspace.clone());

    match cmd {
        "status" => {
            let filter = match target {
                Some(raw) => Some(parse_runner(raw)?),
                None => options.runner,
            };
            let doc = harness::status_all_json(filter);
            if json_flag {
                output::json(&doc);
            } else {
                print_status(&doc);
            }
            Ok(())
        }
        "install" => {
            let runner = resolve_target(target, options.runner, "install")?;
            let outcome = harness::install(runner, dry_run)?;
            emit_outcome(&outcome, json_flag)
        }
        "update" => {
            let runner = resolve_target(target, options.runner, "update")?;
            let outcome = harness::update(runner, dry_run)?;
            emit_outcome(&outcome, json_flag)
        }
        other => Err(format!("harness: sous-commande inconnue '{other}' ({USAGE})")),
    }
}

fn resolve_target(
    positional: Option<&str>,
    opt: Option<Runner>,
    action: &str,
) -> Result<Runner, String> {
    if let Some(raw) = positional {
        parse_runner(raw)
    } else if let Some(r) = opt {
        Ok(r)
    } else {
        Err(format!("harness {action} attend un runner ({USAGE})"))
    }
}

fn parse_runner(raw: &str) -> Result<Runner, String> {
    Runner::parse(raw).ok_or_else(|| {
        format!(
            "harness: runner inconnu '{raw}' (attendu : claude | hermes | antigravity | autoclaw | opencode | grokbot)"
        )
    })
}

fn emit_outcome(outcome: &ActionOutcome, json_flag: bool) -> Result<(), String> {
    if json_flag {
        output::json(&outcome.to_json());
    } else {
        let mode = if outcome.dry_run { " (dry-run)" } else { "" };
        println!("{} {} {}{mode}", outcome.runner.as_str(), outcome.action, outcome.command);
        if !outcome.stdout.is_empty() {
            println!("{}", outcome.stdout);
        }
        if !outcome.stderr.is_empty() {
            eprintln!("{}", outcome.stderr);
        }
        if outcome.ok {
            let state = if outcome.status.installed { "installé" } else { "absent" };
            println!("statut : {state} ({})", outcome.status.binary.display());
        }
    }
    if outcome.ok {
        Ok(())
    } else {
        Err(format!(
            "harness {} '{}' a échoué (code {})",
            outcome.action,
            outcome.runner.as_str(),
            outcome.exit_code.map_or("?".into(), |c| c.to_string())
        ))
    }
}

fn print_status(doc: &Value) {
    let Some(list) = doc["harnesses"].as_array() else {
        return;
    };
    let rows: Vec<Vec<String>> = list
        .iter()
        .map(|h| {
            let runner = h["runner"].as_str().unwrap_or("-").to_string();
            let state = if h["installed"].as_bool().unwrap_or(false) { "OK" } else { "absent" };
            let version = h["version"].as_str().unwrap_or("-").to_string();
            let cmd = h["installCommand"]
                .as_str()
                .or_else(|| h["docsUrl"].as_str())
                .unwrap_or("-")
                .to_string();
            vec![runner, state.into(), version, output::clip(&cmd, 56)]
        })
        .collect();
    print!("{}", output::table(&["HARNAIS", "ÉTAT", "VERSION", "INSTALLATION / DOCS"], &rows));
}
