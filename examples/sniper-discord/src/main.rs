mod banner;
mod chunk;
mod config;
mod discord;
mod swarm;

use std::io::IsTerminal;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serenity::all::{Client, GatewayIntents};
use tracing::{error, info, warn};
use tracing_subscriber::EnvFilter;

use crate::config::AppConfig;
use crate::discord::DiscordHandler;
use crate::swarm::SwarmClient;

#[derive(Debug, PartialEq, Eq)]
enum CliAction {
    Run(CliArgs),
    Help,
    Version,
}

#[derive(Debug, PartialEq, Eq)]
struct CliArgs {
    config_path: PathBuf,
    env_path: Option<PathBuf>,
    check_only: bool,
    no_banner: bool,
}

fn parse_args_from<I>(args: I) -> Result<CliAction>
where
    I: IntoIterator<Item = String>,
{
    let mut iter = args.into_iter();
    let mut config_path = PathBuf::from("sniper.toml");
    let mut env_path = None;
    let mut check_only = false;
    let mut no_banner = false;

    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(CliAction::Help),
            "-V" | "--version" => return Ok(CliAction::Version),
            "--check" => check_only = true,
            "--no-banner" => no_banner = true,
            "--config" | "-c" => {
                let val = iter
                    .next()
                    .context("option --config attend un chemin de fichier")?;
                config_path = PathBuf::from(val);
            }
            "--env" | "-e" => {
                let val = iter
                    .next()
                    .context("option --env attend un chemin de fichier")?;
                env_path = Some(PathBuf::from(val));
            }
            unknown => bail!("option inconnue : {unknown} (utilise --help)"),
        }
    }

    Ok(CliAction::Run(CliArgs {
        config_path,
        env_path,
        check_only,
        no_banner,
    }))
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = match parse_args_from(std::env::args().skip(1))? {
        CliAction::Help => {
            let color = std::env::var_os("NO_COLOR").is_none() && std::io::stdout().is_terminal();
            print!("{}", banner::render_help(color));
            return Ok(());
        }
        CliAction::Version => {
            println!("sniper-discord {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        CliAction::Run(cli) => cli,
    };

    if let Some(env_file) = &cli.env_path {
        let _ = dotenvy::from_path(env_file);
    } else {
        let _ = dotenvy::dotenv();
    }

    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("sniper_discord=info,warn"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(true)
        .compact()
        .init();

    let cfg = Arc::new(AppConfig::load(&cli.config_path)?);
    if !cli.no_banner {
        banner::print_startup(&cfg, &cli.config_path);
    }

    let secrets = cfg.resolve_secrets()?;

    let swarm = Arc::new(
        SwarmClient::new(
            &cfg.swarm.url,
            secrets.swarm_token.clone(),
            Duration::from_secs(cfg.swarm.turn_timeout_secs),
        )
        .context("impossible d'initialiser SwarmClient")?,
    );

    if cli.check_only {
        return run_check(&cfg, &swarm).await;
    }

    info!(
        config = %cli.config_path.display(),
        swarm_url = %cfg.swarm.url,
        routes = cfg.routes.len(),
        "sniper-discord starting"
    );

    // Startup resident watchdog check.
    match swarm.ensure_residents_ready(&cfg.routes).await {
        Ok(restarted) => {
            info!(restarted, "vérification initiale des résidents terminée");
        }
        Err(err) => {
            warn!(error = %err, "watchdog initial impossible (swarm-control indisponible ?)");
        }
    }

    // Periodic resident watchdog task.
    if cfg.swarm.watchdog_interval_secs > 0 {
        let wd_swarm = Arc::clone(&swarm);
        let wd_routes = cfg.routes.clone();
        let interval_secs = cfg.swarm.watchdog_interval_secs;
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(interval_secs));
            ticker.tick().await;
            loop {
                ticker.tick().await;
                if let Err(err) = wd_swarm.ensure_residents_ready(&wd_routes).await {
                    warn!(error = %err, "échec du watchdog résident périodique");
                }
            }
        });
    }

    let intents = GatewayIntents::GUILDS
        | GatewayIntents::GUILD_MESSAGES
        | GatewayIntents::DIRECT_MESSAGES
        | GatewayIntents::MESSAGE_CONTENT;

    let handler = DiscordHandler::new(Arc::clone(&cfg), Arc::clone(&swarm));
    let mut client = Client::builder(&secrets.discord_token, intents)
        .event_handler(handler)
        .await
        .context("impossible de créer le client Discord Serenity")?;

    let shard_manager = Arc::clone(&client.shard_manager);
    tokio::spawn(async move {
        wait_for_shutdown_signal().await;
        info!("signal d'arrêt reçu — fermeture propre du client Discord");
        shard_manager.shutdown_all().await;
    });

    if let Err(err) = client.start().await {
        error!(error = %err, "client Discord arrêté sur erreur");
        return Err(err.into());
    }

    Ok(())
}

async fn run_check(cfg: &AppConfig, swarm: &SwarmClient) -> Result<()> {
    let agents = swarm.list_agents().await?;
    for route in &cfg.routes {
        match agents.iter().find(|a| a.name == route.agent_name) {
            Some(a) => {
                let res = a
                    .resident
                    .as_ref()
                    .and_then(|r| r.url.as_deref())
                    .unwrap_or("OFF");
                println!(
                    "OK  {} -> {} (runner={}, model={}, resident={})",
                    route.prefix,
                    a.name,
                    a.runner,
                    a.model.as_deref().unwrap_or("unknown"),
                    res
                );
            }
            None => bail!(
                "agent '{}' introuvable dans swarm-control ({})",
                route.agent_name,
                cfg.swarm.url
            ),
        }
    }
    println!("Vérification réussie : configuration, token Discord et swarm-control prêts.");
    Ok(())
}

async fn wait_for_shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut sigterm =
            signal(SignalKind::terminate()).expect("failed to install SIGTERM handler");
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = sigterm.recv() => {}
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cli_flags() {
        assert_eq!(
            parse_args_from(["--help".to_owned()]).unwrap(),
            CliAction::Help
        );
        assert_eq!(
            parse_args_from(["-V".to_owned()]).unwrap(),
            CliAction::Version
        );
        let run = parse_args_from([
            "-c".to_owned(),
            "custom.toml".to_owned(),
            "--check".to_owned(),
            "--no-banner".to_owned(),
        ])
        .unwrap();
        assert_eq!(
            run,
            CliAction::Run(CliArgs {
                config_path: PathBuf::from("custom.toml"),
                env_path: None,
                check_only: true,
                no_banner: true,
            })
        );
        assert!(parse_args_from(["--bogus".to_owned()]).is_err());
    }
}
