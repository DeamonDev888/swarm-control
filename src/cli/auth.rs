//! `auth` : connexion, statut et déconnexion (Claude ou Hermes via `--runner`).

use super::args::Options;
use super::{hermes, output};
use crate::agents::claude_auth::{self, AuthSource, LoginOptions};
use crate::agents::{Runner, antigravity_auth, auth_session, grokbot_auth, hermes_auth};
use serde_json::json;

pub fn run(
    options: &Options,
    agent: Option<&str>,
    action: &str,
    claudeai: bool,
    console: bool,
    sso: bool,
    email: Option<&str>,
) -> Result<(), String> {
    match options.runner {
        None | Some(Runner::Claude) => run_claude(options, action, claudeai, console, sso, email),
        Some(Runner::Hermes) => run_hermes(options, agent, action),
        Some(Runner::Antigravity) => run_antigravity(options, action),
        Some(Runner::Autoclaw) => run_autoclaw(options, agent, action, options.provider.as_deref()),
        Some(Runner::Opencode) => {
            Err("auth: OpenCode gère ses identifiants via `opencode auth login` ou `.env`.".into())
        }
        Some(Runner::Grokbot) => run_grokbot(options, action),
    }
}

/// Connexion du moteur headless d'un agent autoclaw (`--agent` obligatoire pour login).
fn run_autoclaw(
    options: &Options,
    agent: Option<&str>,
    action: &str,
    provider: Option<&str>,
) -> Result<(), String> {
    use crate::agents::autoclaw::{auth, engine, settings};
    let agent = agent.unwrap_or(crate::agents::autoclaw::DEFAULT_AGENT);
    crate::agents::validate_name(agent)?;
    let ws = crate::config::init(options.workspace.clone()).workspace.clone();
    let files = settings::files(&ws, agent);
    match action {
        "login" => {
            auth::login(
                &engine::engine(),
                &files.data_dir,
                &files.secret,
                provider.unwrap_or("zai"),
            )?;
            let status = auth::status(&files.data_dir);
            if options.json {
                output::json(&json!({ "ok": true, "status": status.to_json() }));
            } else if status.logged_in {
                println!("Moteur autoclaw connecté pour '{agent}'.");
            } else {
                println!(
                    "Autorisation terminée pour '{agent}' ; vérifie : swarm-control auth status --runner autoclaw --agent {agent}."
                );
            }
            Ok(())
        }
        "status" => {
            let status = auth::status(&files.data_dir);
            if options.json {
                output::json(&status.to_json());
            } else {
                println!("agent         : {agent}");
                println!("données       : {}", files.data_dir.display());
                println!("connecté      : {}", if status.logged_in { "oui" } else { "non" });
                println!("fournisseur   : {}", status.provider.as_deref().unwrap_or("-"));
                println!(
                    "modèle        : {}",
                    status.model.as_deref().unwrap_or("choix du moteur")
                );
                println!("binaire       : {}", engine::engine().binary.display());
            }
            if status.logged_in {
                Ok(())
            } else {
                Err(format!(
                    "moteur autoclaw non connecté pour '{agent}' — swarm-control auth login --runner autoclaw --agent {agent} [--provider zai|bigmodel]."
                ))
            }
        }
        "logout" => {
            auth::logout(&engine::engine(), &files.data_dir, &files.secret)?;
            if options.json {
                output::json(&json!({ "ok": true, "loggedIn": false }));
            } else {
                println!("Moteur autoclaw déconnecté pour '{agent}'.");
            }
            Ok(())
        }
        "login-url" => run_login_url(
            options,
            auth_session::LoginTarget::Autoclaw {
                workspace: ws,
                agent: agent.to_string(),
                provider: provider.unwrap_or("zai").to_string(),
            },
        ),
        other => Err(format!(
            "auth: action inconnue '{other}' (attendu : login | login-url | status | logout)"
        )),
    }
}

fn run_claude(
    options: &Options,
    action: &str,
    claudeai: bool,
    console: bool,
    sso: bool,
    email: Option<&str>,
) -> Result<(), String> {
    match action {
        "login" => {
            claude_auth::login(&LoginOptions { claudeai, console, sso, email })?;
            let status = claude_auth::account_status();
            if options.json {
                output::json(&json!({ "ok": true, "status": status.to_json() }));
            } else if let Some(who) = &status.email {
                println!("Compte Claude connecté ({who}).");
            } else {
                println!("Compte Claude connecté.");
            }
            Ok(())
        }
        "status" => {
            let status = claude_auth::account_status();
            if options.json {
                output::json(&status.to_json());
            } else {
                print_status(&status);
            }
            if status.authenticated() {
                Ok(())
            } else {
                Err(
                    "aucune authentification Claude active — lance `swarm-control auth login` ou définis ANTHROPIC_AUTH_TOKEN."
                        .into(),
                )
            }
        }
        "logout" => {
            claude_auth::logout()?;
            if options.json {
                output::json(&json!({ "ok": true, "loggedIn": false }));
            } else {
                println!("Compte Claude déconnecté.");
            }
            Ok(())
        }
        "login-url" => run_login_url(
            options,
            auth_session::LoginTarget::Claude {
                claudeai: claudeai || (!console && !sso),
                console,
                sso,
                email: email.map(String::from),
            },
        ),
        other => Err(format!(
            "auth: action inconnue '{other}' (attendu : login | login-url | status | logout)"
        )),
    }
}

fn run_hermes(options: &Options, agent: Option<&str>, action: &str) -> Result<(), String> {
    if let Some(a) = agent {
        crate::agents::validate_hermes_name(a)?;
    }
    let provider = options.provider.as_deref();
    match action {
        "login" => {
            hermes_auth::login(agent, provider, &[])?;
            let status = hermes_auth::inspect(agent);
            if options.json {
                output::json(&json!({ "ok": true, "status": status.to_json() }));
            } else if let Some(ap) = &status.active_provider {
                println!("Hermes authentifié (provider actif : {ap}).");
            } else {
                println!("Hermes authentifié.");
            }
            Ok(())
        }
        "status" => {
            let status = hermes_auth::inspect(agent);
            if options.json {
                output::json(&status.to_json());
            } else {
                hermes::print_status(&status);
            }
            if status.authenticated {
                Ok(())
            } else {
                Err(
                    "aucune authentification Hermes active — lance `swarm-control auth login --runner hermes` ou `swarm-control hermes login <provider>`."
                        .into(),
                )
            }
        }
        "logout" => {
            hermes_auth::logout(agent, provider)?;
            if options.json {
                output::json(&json!({ "ok": true, "authenticated": false }));
            } else {
                println!("Compte Hermes déconnecté.");
            }
            Ok(())
        }
        other => {
            Err(format!("auth: action inconnue '{other}' (attendu : login | status | logout)"))
        }
    }
}

fn print_status(status: &claude_auth::AccountStatus) {
    let account_line = if status.logged_in {
        let mut parts = Vec::new();
        if let Some(m) = &status.auth_method {
            parts.push(m.as_str());
        }
        if let Some(s) = &status.subscription_type {
            parts.push(s.as_str());
        }
        if let Some(e) = &status.email {
            parts.push(e.as_str());
        }
        if parts.is_empty() {
            "connecté".to_string()
        } else {
            format!("connecté ({})", parts.join(" · "))
        }
    } else {
        "déconnecté".to_string()
    };
    println!("compte claude : {account_line}");
    if let Some(var) = &status.env_token_var {
        println!("jeton env     : {var}");
    } else {
        println!("jeton env     : aucun");
    }
    let active = match status.source {
        AuthSource::Account => "compte Claude",
        AuthSource::EnvToken => "jeton d'environnement",
        AuthSource::None => "aucune",
    };
    println!("source active : {active}");
    println!("binaire       : {}", status.binary.display());
}

fn run_antigravity(options: &Options, action: &str) -> Result<(), String> {
    match action {
        "login" => {
            let account = std::env::var("AGY_ACCOUNT").ok();
            antigravity_auth::login(account.as_deref())?;
            let status = antigravity_auth::account_status();
            if options.json {
                output::json(&json!({ "ok": true, "status": status.to_json() }));
            } else if let Some(email) = &status.email {
                println!("Compte Antigravity connecté ({email}).");
            } else if status.authenticated() {
                println!("Antigravity authentifié.");
            } else {
                println!(
                    "Session `agy` terminée ; vérifie : swarm-control auth status --runner antigravity."
                );
            }
            Ok(())
        }
        "status" => {
            let status = antigravity_auth::account_status();
            if options.json {
                output::json(&status.to_json());
            } else {
                print_antigravity_status(&status);
            }
            if status.authenticated() {
                Ok(())
            } else {
                Err(
                    "aucune authentification Antigravity active — lance `swarm-control auth login --runner antigravity` ou définis GEMINI_API_KEY."
                        .into(),
                )
            }
        }
        "logout" => {
            let removed = antigravity_auth::logout()?;
            if options.json {
                output::json(&json!({
                    "ok": true,
                    "removedFiles": removed.iter().map(|p| p.display().to_string()).collect::<Vec<_>>(),
                    "note": "Si tu utilises le trousseau système (Windows/macOS), lance aussi `/logout` dans `agy`.",
                }));
            } else if removed.is_empty() {
                println!(
                    "Aucun fichier de jeton local supprimé. Pour déconnecter le trousseau système, lance `/logout` dans `agy`."
                );
            } else {
                println!("Jetons locaux Antigravity supprimés ({} fichier(s)).", removed.len());
            }
            Ok(())
        }
        "login-url" => run_login_url(
            options,
            auth_session::LoginTarget::Antigravity { account: std::env::var("AGY_ACCOUNT").ok() },
        ),
        other => Err(format!(
            "auth: action inconnue '{other}' (attendu : login | login-url | status | logout)"
        )),
    }
}

fn run_login_url(options: &Options, target: auth_session::LoginTarget) -> Result<(), String> {
    let snap = auth_session::start_login(target, 6_000)?;
    if options.json {
        output::json(&snap.to_json());
        return Ok(());
    }
    if let Some(url) = &snap.login_url {
        println!("URL de connexion ({}) :", snap.runner);
        println!("{url}");
    } else {
        println!("Aucune URL détectée automatiquement pour '{}'.", snap.runner);
        println!("Commande interactive : {}", snap.command);
        if !snap.output.trim().is_empty() {
            println!("{}", snap.output.trim());
        }
    }
    let _ = auth_session::cancel_login(&snap.session_id);
    Ok(())
}

fn print_antigravity_status(status: &antigravity_auth::AccountStatus) {
    let account_line = if status.logged_in {
        match &status.email {
            Some(email) => format!("connecté ({email})"),
            None => "connecté (Google OAuth)".into(),
        }
    } else {
        "déconnecté".into()
    };
    println!("compte agy    : {account_line}");
    if let Some(acc) = &status.account {
        println!("AGY_ACCOUNT   : {acc}");
    }
    println!("GEMINI_API_KEY: {}", if status.has_api_key { "définie (***)" } else { "absente" });
    println!("ADC Vertex AI : {}", if status.has_adc { "défini" } else { "absent" });
    let active = match status.source {
        antigravity_auth::AuthSource::Adc => "Vertex AI / ADC",
        antigravity_auth::AuthSource::ApiKey => "clé API (GEMINI_API_KEY)",
        antigravity_auth::AuthSource::GoogleAccount => "compte Google (agy)",
        antigravity_auth::AuthSource::None => "aucune",
    };
    println!("source active : {active}");
    println!("binaire       : {}", status.binary.display());
    if !status.usage.is_empty() {
        println!("quotas        :");
        for u in &status.usage {
            let reset = u.reset_at.as_deref().map(|r| format!(" (reset {r})")).unwrap_or_default();
            println!("  - {} · {} : {}{reset}", u.group, u.metric, u.remaining);
        }
    }
}

fn run_grokbot(options: &Options, action: &str) -> Result<(), String> {
    match action {
        "status" => {
            let status = grokbot_auth::account_status();
            if options.json {
                output::json(&status.to_json());
            } else {
                println!(
                    "binaire       : {} ({})",
                    status.binary.display(),
                    if status.installed { "OK" } else { "absent" }
                );
                println!(
                    "clé API       : {}",
                    status.api_key_var.as_deref().unwrap_or("absente")
                );
                println!(
                    "config CLI    : {}",
                    status
                        .config_path
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| "absente".into())
                );
                println!("source active : {}", status.source.as_str());
            }
            if status.authenticated() {
                Ok(())
            } else {
                Err(
                    "aucune authentification Grokbot active — définis `XAI_API_KEY` (ou `GROK_API_KEY`) dans `.env` ou configure le CLI `grokbot`."
                        .into(),
                )
            }
        }
        "login" | "logout" => Err(
            "auth: Grokbot s'authentifie via `XAI_API_KEY` dans `.env` ou la config du CLI `grokbot` (`grokbot auth`)."
                .into(),
        ),
        other => {
            Err(format!("auth: action inconnue '{other}' (attendu : login | status | logout)"))
        }
    }
}
