//! `autoclaw <cmd>` : harnais AutoClaw — profils, fenêtres, modèles, connexion du moteur.
//!
//! profiles · inspect · launch · stop · adopt · purge · models · doctor · login · status ·
//! logout. Mêmes opérations que l'outil MCP `autoclaw_profile` (`agents::autoclaw::harness`).

use super::args::Options;
use super::{auth, output};
use crate::agents::autoclaw::DEFAULT_AGENT;
use crate::agents::autoclaw::harness;
use crate::config;
use serde_json::Value;

const USAGE: &str = "autoclaw attend une sous-commande : autoclaw profiles | inspect <profil> | launch <profil> | \
                     stop <profil> [--force] | adopt <profil> | purge <profil> | models [<profil>] | doctor | \
                     login [agent] [--provider zai|bigmodel] | status [agent] | logout [agent]";

pub fn run(options: &Options, agent: Option<&str>, args: &[String]) -> Result<(), String> {
    let (cmd, rest) = args.split_first().ok_or(USAGE.to_string())?;
    let rest: Vec<&str> = rest.iter().map(String::as_str).collect();
    // Le parseur passe les drapeaux de la sous-commande tels quels (comme `hermes`) :
    // `--json` y vaut l'option globale.
    let options = if rest.contains(&"--json") {
        let mut o = options.clone();
        o.json = true;
        o
    } else {
        options.clone()
    };
    let force = rest.iter().any(|a| *a == "--force" || *a == "-f");
    let positional: Vec<&str> = rest.iter().copied().filter(|a| !a.starts_with('-')).collect();
    let ws = config::init(options.workspace.clone()).workspace.clone();
    match cmd.as_str() {
        "profiles" | "list" => {
            no_extra(&positional, "profiles")?;
            emit(&options, harness::list(), print_profiles)
        }
        "inspect" => {
            let out = harness::inspect(&ws, one(&positional, "inspect <profil>")?)?;
            emit(&options, out, |o| print_profile(o.get("profile").unwrap_or(o)))
        }
        "launch" | "open" => {
            let out = harness::launch_profile(one(&positional, "launch <profil>")?)?;
            emit(&options, out.clone(), |_| {
                if out["alreadyRunning"] == true {
                    println!(
                        "Profil '{}' déjà ouvert (PID {}).",
                        out["profile"].as_str().unwrap_or(""),
                        out["pid"]
                    );
                } else {
                    println!(
                        "Fenêtre du profil '{}' lancée (PID {}). Connecte le compte voulu dans cette fenêtre.",
                        out["profile"].as_str().unwrap_or(""),
                        out["pid"]
                    );
                }
            })
        }
        "stop" | "close" => {
            let out = harness::stop_profile(one(&positional, "stop <profil>")?, force)?;
            emit(&options, out.clone(), |_| match out["mode"].as_str() {
                Some("graceful") => println!("Profil '{}' fermé (PID {}).", name(&out), out["pid"]),
                Some("forced") => {
                    println!("Profil '{}' arrêté de force (PID {}).", name(&out), out["pid"])
                }
                _ if out["running"] == true => println!(
                    "Profil '{}' encore ouvert (fenêtre repliée ?) : --force pour arrêter.",
                    name(&out)
                ),
                _ => println!("Profil '{}' : aucune instance.", name(&out)),
            })
        }
        "adopt" => {
            let out = harness::adopt(&ws, one(&positional, "adopt <profil>")?, None)?;
            emit(&options, out.clone(), |_| {
                let agent_name =
                    out["agent"].as_str().or_else(|| out["profile"].as_str()).unwrap_or("");
                if out["adopted"] == true {
                    println!(
                        "Profil '{agent_name}' adopté : agent autoclaw créé ({}).",
                        out["configPath"].as_str().unwrap_or("")
                    );
                } else {
                    println!("Profil '{agent_name}' : agent déjà existant.");
                }
            })
        }
        "purge" => {
            let out = harness::purge(&ws, one(&positional, "purge <profil>")?)?;
            emit(&options, out.clone(), |_| {
                println!(
                    "Profil '{}' supprimé ({}).",
                    name(&out),
                    out["path"].as_str().unwrap_or("")
                )
            })
        }
        "models" => {
            if positional.len() > 1 {
                return Err("autoclaw models accepte au plus un profil".into());
            }
            let out = harness::models(positional.first().copied().or(agent))?;
            emit(&options, out, print_models)
        }
        "doctor" => {
            no_extra(&positional, "doctor")?;
            let out = harness::doctor(&ws);
            emit(&options, out.clone(), print_doctor)
        }
        "login" | "status" | "logout" => {
            if positional.len() > 1 {
                return Err(format!("autoclaw {cmd} accepte au plus un agent"));
            }
            let target = positional.first().copied().or(agent).unwrap_or(DEFAULT_AGENT);
            auth::run(
                &Options {
                    json: options.json,
                    runner: Some(crate::agents::Runner::Autoclaw),
                    provider: options.provider.clone(),
                    workspace: options.workspace.clone(),
                    agent: options.agent.clone(),
                    ..Default::default()
                },
                Some(target),
                cmd,
                false,
                false,
                false,
                None,
            )
        }
        "--help" | "-h" | "help" => {
            println!(
                "swarm-control autoclaw — harnais AutoClaw (profils isolés, fenêtres, moteur zcode)\n\n{USAGE}\n\n--json   sortie JSON brute\n"
            );
            Ok(())
        }
        other => Err(format!("autoclaw: sous-commande inconnue '{other}'. {USAGE}")),
    }
}

fn one<'a>(positional: &[&'a str], usage: &str) -> Result<&'a str, String> {
    positional.first().copied().ok_or_else(|| format!("autoclaw {usage}"))
}

fn no_extra(positional: &[&str], cmd: &str) -> Result<(), String> {
    if positional.is_empty() {
        Ok(())
    } else {
        Err(format!("autoclaw {cmd} ne prend pas d'argument"))
    }
}

fn name(out: &Value) -> String {
    out["profile"].as_str().unwrap_or("").to_string()
}

fn emit(options: &Options, out: Value, print: impl FnOnce(&Value)) -> Result<(), String> {
    if options.json {
        output::json(&out);
    } else {
        print(&out);
    }
    Ok(())
}

fn print_profiles(out: &Value) {
    println!(
        "AutoClaw {} · {} profil(s), {} instance(s), {} compte(s) connecté(s)",
        out["version"].as_str().unwrap_or("?"),
        out["count"],
        out["running"],
        out["connected"]
    );
    println!("Racine : {}", out["profilesRoot"].as_str().unwrap_or(""));
    let rows: Vec<Vec<String>> = out["profiles"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|p| {
                    let models = p["models"].as_array().map(Vec::len).unwrap_or(0);
                    vec![
                        p["name"].as_str().unwrap_or("").to_string(),
                        p["account"].as_str().unwrap_or("-").to_string(),
                        if p["running"] == true { "ouverte".into() } else { "-".into() },
                        models.to_string(),
                        if p["legacy"] == true { "historique".into() } else { String::new() },
                    ]
                })
                .collect()
        })
        .unwrap_or_default();
    print!("{}", output::table(&["PROFIL", "COMPTE", "FENÊTRE", "MODÈLES", "REMARQUE"], &rows));
}

fn print_profile(p: &Value) {
    println!("Profil    : {}", p["name"].as_str().unwrap_or(""));
    println!("Dossier   : {}", p["path"].as_str().unwrap_or(""));
    println!(
        "Existe    : {}",
        if p["exists"] == true { "oui" } else { "non (créé au premier lancement)" }
    );
    println!("Fenêtre   : {}", if p["running"] == true { "ouverte" } else { "fermée" });
    if let Some(agent) = p["agent"].as_str() {
        println!("Agent     : {agent}");
    }
    if let Some(size) = p["sizeBytes"].as_u64() {
        println!("Taille    : {} Mo", size / 1_048_576);
    }
    for account in p["accounts"].as_array().into_iter().flatten() {
        println!(
            "Compte    : {} <{}> ({})",
            account["displayName"].as_str().unwrap_or(""),
            account["email"].as_str().unwrap_or(""),
            account["provider"].as_str().unwrap_or("-")
        );
    }
    print_models(p);
}

fn print_models(out: &Value) {
    let Some(models) = out["models"].as_array() else { return };
    if models.is_empty() {
        println!("Modèles   : aucun catalogue (compte non connecté)");
        return;
    }
    let rows: Vec<Vec<String>> = models
        .iter()
        .map(|m| {
            vec![
                m["id"].as_str().unwrap_or("").to_string(),
                m["name"].as_str().unwrap_or("").to_string(),
                m["contextWindow"].as_u64().map(|w| format!("{} K", w / 1024)).unwrap_or_default(),
                m["creditConsumptionLevel"].as_str().unwrap_or("-").to_string(),
            ]
        })
        .collect();
    println!("Modèles   :");
    print!("{}", output::table(&["ID", "NOM", "CONTEXTE", "COÛT"], &rows));
}

fn print_doctor(out: &Value) {
    println!("AutoClaw  : {}", out["binary"].as_str().unwrap_or(""));
    println!("Installé  : {}", if out["installed"] == true { "oui" } else { "NON (AUTOCLAW_BIN)" });
    println!("Version   : {}", out["version"].as_str().unwrap_or("?"));
    println!(
        "Moteur    : {} ({})",
        out["engine"].as_str().unwrap_or(""),
        if out["engineInstalled"] == true { "présent" } else { "ABSENT (AUTOCLAW_ENGINE)" }
    );
    if let Some(v) = out["engineVersion"].as_str() {
        println!("zcode     : {v}");
    }
    if let Some(e) = out["error"].as_str() {
        println!("Erreur    : {e}");
    }
    println!(
        "Profils   : {} (racine {})",
        out["count"],
        out["profilesRoot"].as_str().unwrap_or("")
    );
    println!("Instances : {}", out["running"]);
    println!("Agents    : {}", out["agents"].as_array().map(|a| a.len()).unwrap_or(0));
    let auth = &out["auth"];
    println!(
        "Moteur par défaut : {}",
        if auth["loggedIn"] == true { "connecté" } else { "non connecté (autoclaw login)" }
    );
}

#[cfg(test)]
mod tests {
    use super::run;

    fn opts(json: bool) -> super::Options {
        super::Options { json, ..Default::default() }
    }

    #[test]
    fn une_sous_commande_inconnue_ou_incomplete_est_une_erreur_claire() {
        let err = run(&opts(true), None, &["voler".into()]).unwrap_err();
        assert!(err.contains("sous-commande inconnue") && err.contains("profiles"), "{err}");
        assert!(
            run(&opts(true), None, &["launch".into()]).unwrap_err().contains("launch <profil>")
        );
        assert!(
            run(&opts(true), None, &["models".into(), "x".into(), "y".into()]).is_err(),
            "un seul profil"
        );
        assert!(run(&opts(true), None, &["profiles".into()]).is_ok());
        let out = run(&opts(false), None, &["--help".into()]);
        assert!(out.is_ok());
    }
}
