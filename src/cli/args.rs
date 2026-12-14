//! Analyse des arguments de la ligne de commande.
//!
//! Une commande (facultative : sans commande, c'est `serve`), ses arguments positionnels, et des
//! options qui peuvent précéder ou suivre la commande :
//!
//! ```text
//! swarm-control [--workspace DIR] agents
//! discord ask "état du marché ?" --model sonnet --timeout-ms 600000
//! discord --every 5m "résume la journée" --window 09:00-18:00
//! discord memory search "port" -n 3 --swarm
//! swarm-control run discord "résume la journée"
//! ```
//!
//! Les options propres au serveur restent celles d'avant (`--port`, `--host`, `--resident`…),
//! complétées par `--headless`, `--debug`, `--json` et `--runner`.

use crate::agents::Runner;
use crate::residents::Dialect;
use std::path::PathBuf;

/// Attente par défaut d'un tour (`ask` / `run`) : 1 h.
pub const DEFAULT_TIMEOUT_MS: u64 = 3_600_000;

/// Attente maximale acceptée par l'outil `ask` d'un agent (`timeoutMs`).
pub const ASK_MAX_TIMEOUT_MS: u64 = 3_600_000;

/// Configuration du pont HTTP (`--bridge [N]`, mode agent seulement).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bridge {
    /// `--bridge` sans valeur : lit le `bridgePort` de la définition de l'agent.
    FromDefinition,
    /// `--bridge N` explicite : impose ce port (prioritaire sur la définition).
    Port(u16),
}

/// Options de la ligne de commande, partagées par toutes les commandes.
#[derive(Debug, Clone)]
pub struct Options {
    /// Port d'écoute ; `None` = premier port libre de 23080..=23099 (et, pour `schema`, une
    /// instance vivante).
    pub port: Option<u16>,
    pub host: String,
    pub workspace: Option<PathBuf>,
    /// Agents à rendre résidents au démarrage (`--resident alice,bob`, répétable).
    pub residents: Vec<String>,
    /// Numéro d'instance (`--instance N`) ; `None` = premier libre.
    pub instance: Option<u32>,
    /// Agent visé : mode agent (`--agent NAME`, ou exécutable nommé d'après l'agent) pour
    /// `serve` ; cible des autres commandes.
    pub agent: Option<String>,
    /// Port du pont HTTP parlant le dialecte Discord (`--bridge [N]`, mode agent seulement).
    pub bridge: Option<Bridge>,
    /// Dialecte du pont (`--bridge-dialect discord|whatsapp|raw`, défaut `discord`).
    pub bridge_dialect: Option<Dialect>,
    /// Tâche planifiée : `--every 5m "<prompt>"` (intervalle + prompt positionnel).
    pub every: Option<String>,
    /// Fenêtre horaire de la tâche planifiée (`--window 09:00-18:00`, optionnelle).
    pub window: Option<String>,
    /// Prompt positionnel de `serve`, celui de la tâche planifiée : admis avec `--every`.
    pub prompt: Option<String>,
    /// Mode agent : pas de TUI, bannière puis attente.
    pub headless: bool,
    /// Mode agent : valide la config et les prérequis de l'agent sans démarrer, puis quitte.
    pub check: bool,
    /// Supprime la bannière ASCII et la fiche de démarrage sur stderr.
    pub no_banner: bool,
    /// Journal de diagnostic sur stderr (`SWARM_DEBUG=1` fait de même).
    pub debug: bool,
    /// Sortie JSON brute au lieu du résumé lisible.
    pub json: bool,
    /// Runner visé quand l'agent existe sous plusieurs (`--runner`).
    pub runner: Option<Runner>,
    /// Modèle imposé au tour (`ask` / `run`).
    pub model: Option<String>,
    /// Provider Hermes explicite (`--provider`).
    pub provider: Option<String>,
    /// Attente maximale d'un tour, en ms.
    pub timeout_ms: u64,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            port: None,
            host: "127.0.0.1".into(),
            workspace: None,
            residents: Vec::new(),
            instance: None,
            agent: None,
            bridge: None,
            bridge_dialect: None,
            every: None,
            window: None,
            prompt: None,
            headless: false,
            check: false,
            no_banner: false,
            debug: false,
            json: false,
            runner: None,
            model: None,
            provider: None,
            timeout_ms: DEFAULT_TIMEOUT_MS,
        }
    }
}

/// Commande demandée (`serve` excepté : il a sa variante dans [`Parsed`]).
#[derive(Debug)]
pub enum Command {
    /// `ask "<prompt>"` : un tour pour l'agent, son hôte ou un pair s'il tourne, sinon local.
    Ask { prompt: String },
    /// `status` : état de l'agent (hôte, pair, ou disque).
    Status,
    /// `history` : derniers tours du journal.
    History { limit: usize, before: Option<u64> },
    /// `reset` : oublie la session de l'agent.
    Reset,
    /// `config` : fichiers de configuration de l'agent (secrets masqués).
    Config { file: Option<String> },
    /// `schema <outil>` : schéma d'entrée d'un outil d'un serveur qui tourne.
    Schema { tool: String },
    /// `agents` : agents du workspace et leur résidence.
    Agents,
    /// `templates` : modèles d'agents disponibles (intégrés + surcharges du workspace).
    Templates,
    /// `run <agent> "<prompt>"` : un tour pour un agent nommé.
    Run { agent: String, prompt: String },
    /// `runs` : dernier run de chaque agent.
    Runs,
    /// `build <agent>` : recompile le binaire dédié de l'agent (`--offline` : sans réseau,
    /// `--path DIR` : dépendance `swarm-control` locale).
    Build { agent: String, offline: bool, path: Option<PathBuf> },
    /// `memory <action> [args…]` : la mémoire native de l'agent (`search`, `add`, `forget`).
    Memory { action: String, rest: Vec<String> },
    /// `reload` : relit à chaud les `.env` du workspace de l'agent résident.
    Reload,
    /// `doctor` : diagnostics non destructifs.
    Doctor,
    /// `auth <action>` : connexion, statut et déconnexion (Claude ou Hermes via `--runner`).
    Auth { action: String, claudeai: bool, console: bool, sso: bool, email: Option<String> },
    /// `hermes <cmd> [args…]` : gestion complète et pilotage natif de Hermes Agent.
    Hermes { args: Vec<String> },
    /// `autoclaw <cmd> [args…]` : harnais AutoClaw — profils, fenêtres, modèles, connexion.
    Autoclaw { args: Vec<String> },
    /// `opencode <cmd> [args…]` : harnais OpenCode — `models [--free] [--refresh] [provider]`, `doctor`.
    Opencode { args: Vec<String> },
    /// `grokbot <cmd> [args…]` : harnais Grokbot — `models [--free] [--refresh]`, `doctor`.
    Grokbot { args: Vec<String> },
    /// `harness <cmd> [args…]` : cycle de vie des harnais — `status`, `install`, `update`.
    Harness { args: Vec<String> },
    /// `mcp-proxy <url> [--header "K: V"]…` : pont stdio ↔ MCP HTTP avec expansion `${VAR}`.
    McpProxy { url: String, headers: Vec<String> },
}

impl Command {
    /// Nom de la commande, pour les messages.
    pub fn name(&self) -> &'static str {
        match self {
            Command::Ask { .. } => "ask",
            Command::Status => "status",
            Command::History { .. } => "history",
            Command::Reset => "reset",
            Command::Config { .. } => "config",
            Command::Schema { .. } => "schema",
            Command::Agents => "agents",
            Command::Templates => "templates",
            Command::Run { .. } => "run",
            Command::Runs => "runs",
            Command::Build { .. } => "build",
            Command::Memory { .. } => "memory",
            Command::Reload => "reload",
            Command::Doctor => "doctor",
            Command::Auth { .. } => "auth",
            Command::Hermes { .. } => "hermes",
            Command::Autoclaw { .. } => "autoclaw",
            Command::Opencode { .. } => "opencode",
            Command::Grokbot { .. } => "grokbot",
            Command::Harness { .. } => "harness",
            Command::McpProxy { .. } => "mcp-proxy",
        }
    }

    /// Cette commande vise-t-elle un agent unique (dont le nom vient de l'exécutable ou de
    /// `--agent`) ?
    pub fn needs_agent(&self) -> bool {
        matches!(
            self,
            Command::Ask { .. }
                | Command::Status
                | Command::History { .. }
                | Command::Reset
                | Command::Config { .. }
                | Command::Memory { .. }
                | Command::Reload
        )
    }
}

#[derive(Debug)]
pub enum Parsed {
    /// `serve` (ou aucune commande) : l'instance ou l'agent résident, comme avant.
    Serve(Options),
    Command(Options, Command),
    Help,
    Version,
}

/// Choix de commande en cours de lecture, avant ses arguments.
enum Kind {
    Serve,
    Ask,
    Status,
    History,
    Reset,
    Config,
    Schema,
    Agents,
    Templates,
    Run,
    Runs,
    Build,
    Memory,
    Reload,
    Doctor,
    Auth,
    Hermes,
    Autoclaw,
    Opencode,
    Grokbot,
    Harness,
    McpProxy,
}

impl Kind {
    fn of(word: &str) -> Result<Kind, String> {
        Ok(match word {
            "serve" => Kind::Serve,
            "ask" => Kind::Ask,
            "status" => Kind::Status,
            "history" => Kind::History,
            "reset" => Kind::Reset,
            "config" => Kind::Config,
            "schema" => Kind::Schema,
            "agents" => Kind::Agents,
            "templates" => Kind::Templates,
            "run" => Kind::Run,
            "runs" => Kind::Runs,
            "build" => Kind::Build,
            "memory" => Kind::Memory,
            "reload" => Kind::Reload,
            "doctor" => Kind::Doctor,
            "auth" => Kind::Auth,
            "hermes" => Kind::Hermes,
            "autoclaw" => Kind::Autoclaw,
            "opencode" => Kind::Opencode,
            "grokbot" => Kind::Grokbot,
            "harness" => Kind::Harness,
            "mcp-proxy" => Kind::McpProxy,
            other => return Err(format!("commande inconnue: {other} (voir --help)")),
        })
    }
}

/// Options d'une commande, lues au fil de la ligne.
#[derive(Default)]
struct CommandOptions {
    limit: Option<usize>,
    before: Option<u64>,
    file: Option<String>,
    /// `build --offline` : `cargo build --offline`.
    offline: bool,
    /// `build --path DIR` : dépendance locale `swarm-control`.
    path: Option<PathBuf>,
    /// `memory add "<texte>" --tags a,b` : rendu à `memory.rs` comme `--tags a,b`.
    tags: Option<String>,
    /// `memory search "<requête>" --swarm` : rendu à `memory.rs` comme `--swarm`.
    swarm: bool,
    /// `auth login --claudeai` : abonnement Claude.
    claudeai: bool,
    /// `auth login --console` : facturation API Console.
    console: bool,
    /// `auth login --sso` : flux SSO.
    sso: bool,
    /// `auth login --email <EMAIL>` : pré-remplit l'adresse e-mail.
    email: Option<String>,
    /// `autoclaw stop <profil> --force` (aussi accepté avant la sous-commande).
    force: bool,
    /// `mcp-proxy <url> --header "K: V"` (répétable).
    headers: Vec<String>,
}

pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Parsed, String> {
    let mut options = Options::default();
    let mut command_options = CommandOptions::default();
    let mut kind: Option<Kind> = None;
    let mut positional: Vec<String> = Vec::new();
    let mut args = args.into_iter().peekable();
    while let Some(arg) = args.next() {
        if matches!(
            kind,
            Some(Kind::Hermes | Kind::Autoclaw | Kind::Opencode | Kind::Grokbot | Kind::Harness)
        ) && !positional.is_empty()
        {
            positional.push(arg);
            continue;
        }
        match arg.as_str() {
            "--" => {
                positional.extend(args.by_ref());
                break;
            }
            "--port" | "-p" => options.port = Some(parse_port(&value(&mut args, "--port")?)?),
            "--host" => options.host = value(&mut args, "--host")?,
            "--workspace" | "-w" => {
                options.workspace = Some(PathBuf::from(value(&mut args, "--workspace")?));
            }
            "--resident" | "-r" => {
                options.residents.extend(names(&value(&mut args, "--resident")?))
            }
            "--instance" | "-i" => {
                options.instance = Some(parse_instance(&value(&mut args, "--instance")?)?)
            }
            "--agent" | "-a" => options.agent = Some(value(&mut args, "--agent")?),
            "--bridge" | "-b" => {
                let consume = match args.peek() {
                    None => false,
                    Some(next) if next.starts_with('-') => false,
                    Some(next)
                        if kind.is_none()
                            && options.every.is_none()
                            && options.window.is_none()
                            && Kind::of(next).is_ok() =>
                    {
                        false
                    }
                    Some(_) => true,
                };
                options.bridge = Some(if consume {
                    let next = args.next().expect("peeked");
                    Bridge::Port(parse_port(&next)?)
                } else {
                    Bridge::FromDefinition
                });
            }
            "--bridge-dialect" => {
                let raw = value(&mut args, "--bridge-dialect")?;
                options.bridge_dialect = Some(parse_dialect(&raw)?);
            }
            "--every" => options.every = Some(value(&mut args, "--every")?),
            "--window" => options.window = Some(value(&mut args, "--window")?),
            "--headless" => options.headless = true,
            "--check" => options.check = true,
            "--no-banner" => options.no_banner = true,
            "--debug" => options.debug = true,
            "--json" => options.json = true,
            "--offline" => command_options.offline = true,
            "--path" => command_options.path = Some(PathBuf::from(value(&mut args, "--path")?)),
            "--runner" | "-R" => {
                options.runner = Some(parse_runner(&value(&mut args, "--runner")?)?)
            }
            "--model" => options.model = Some(value(&mut args, "--model")?),
            "--provider" => options.provider = Some(value(&mut args, "--provider")?),
            "--timeout-ms" => {
                options.timeout_ms =
                    parse_count(&value(&mut args, "--timeout-ms")?, "--timeout-ms")?;
            }
            "-n" => {
                command_options.limit = Some(parse_count(&value(&mut args, "-n")?, "-n")? as usize)
            }
            "--tags" => command_options.tags = Some(value(&mut args, "--tags")?),
            "--swarm" => command_options.swarm = true,
            "--force" => command_options.force = true,
            "--claudeai" => command_options.claudeai = true,
            "--console" => command_options.console = true,
            "--sso" => command_options.sso = true,
            "--email" => command_options.email = Some(value(&mut args, "--email")?),
            "--before" => {
                command_options.before = Some(parse_before(&value(&mut args, "--before")?)?)
            }
            "--file" | "-f" => command_options.file = Some(value(&mut args, "--file")?),
            "--header" | "-H" => command_options.headers.push(value(&mut args, "--header")?),
            "--help" | "-h" => {
                if matches!(
                    kind,
                    Some(
                        Kind::Hermes
                            | Kind::Autoclaw
                            | Kind::Opencode
                            | Kind::Grokbot
                            | Kind::Harness
                    )
                ) {
                    positional.push(arg);
                } else {
                    return Ok(Parsed::Help);
                }
            }
            "--version" | "-V" => {
                if matches!(
                    kind,
                    Some(
                        Kind::Hermes
                            | Kind::Autoclaw
                            | Kind::Opencode
                            | Kind::Grokbot
                            | Kind::Harness
                    )
                ) {
                    positional.push(arg);
                } else {
                    return Ok(Parsed::Version);
                }
            }
            other if other.starts_with('-') && other.len() > 1 => {
                if matches!(
                    kind,
                    Some(
                        Kind::Hermes
                            | Kind::Autoclaw
                            | Kind::Opencode
                            | Kind::Grokbot
                            | Kind::Harness
                    )
                ) {
                    positional.push(other.to_string());
                } else {
                    return Err(format!("option inconnue: {other} (voir --help)"));
                }
            }
            // `--every` / `--window` n'ont de sens que pour `serve` : leur présence fige la
            // commande, et le positionnel suivant est le prompt de la tâche planifiée.
            other if kind.is_none() && options.every.is_none() && options.window.is_none() => {
                kind = Some(Kind::of(other)?)
            }
            other => positional.push(other.to_string()),
        }
    }
    match kind {
        // `serve` (explicite ou non) ne prend un positionnel que pour une tâche planifiée.
        None | Some(Kind::Serve) => {
            options.prompt = serve_prompt(&options, &positional)?;
            Ok(Parsed::Serve(options))
        }
        Some(kind) => Ok(Parsed::Command(options, build(kind, &positional, command_options)?)),
    }
}

/// Le positionnel de `serve` est le prompt de la tâche planifiée (`--every 5m "<prompt>"`) :
/// admis exactement quand `--every` est posé, et un seul. Sans `--every`, `serve` ne prend aucun
/// positionnel ; `--window` non plus n'a de sens sans tâche à fenêtrer.
fn serve_prompt(options: &Options, positional: &[String]) -> Result<Option<String>, String> {
    if options.every.is_none() {
        if options.window.is_some() {
            return Err("--window s'emploie avec --every : serve --every 5m \"<prompt>\" --window 09:00-18:00".into());
        }
        return match positional.first() {
            Some(extra) => Err(format!(
                "serve: argument inattendu « {extra} » (le prompt d'une tâche planifiée s'emploie avec --every)"
            )),
            None => Ok(None),
        };
    }
    match positional {
        [prompt] => Ok(Some(prompt.clone())),
        [] => Err("serve --every attend un prompt : serve --every 5m \"<prompt>\"".into()),
        [_, extra, ..] => Err(format!("serve: argument inattendu « {extra} »")),
    }
}

fn build(
    kind: Kind,
    positional: &[String],
    command_options: CommandOptions,
) -> Result<Command, String> {
    let CommandOptions {
        limit,
        before,
        file,
        offline,
        path,
        tags,
        swarm,
        claudeai,
        console,
        sso,
        email,
        force,
        headers,
    } = command_options;
    Ok(match kind {
        Kind::Serve => unreachable!("serve est traité avant build"),
        Kind::Ask => Command::Ask { prompt: one(positional, "ask", "un prompt : ask \"…\"")? },
        Kind::Status => {
            no_more(positional, "status")?;
            Command::Status
        }
        Kind::History => {
            no_more(positional, "history")?;
            Command::History { limit: limit.unwrap_or(20).max(1), before }
        }
        Kind::Reset => {
            no_more(positional, "reset")?;
            Command::Reset
        }
        Kind::Config => {
            no_more(positional, "config")?;
            Command::Config { file }
        }
        Kind::Schema => {
            Command::Schema { tool: one(positional, "schema", "un nom d'outil : schema ask")? }
        }
        Kind::Agents => {
            no_more(positional, "agents")?;
            Command::Agents
        }
        Kind::Templates => {
            no_more(positional, "templates")?;
            Command::Templates
        }
        Kind::Run => match positional {
            [agent, prompt] => Command::Run { agent: agent.clone(), prompt: prompt.clone() },
            [] | [_] => return Err("run attend un agent et un prompt : run AGENT \"…\"".into()),
            [_, extra, ..] => return Err(format!("run: argument inattendu « {extra} »")),
        },
        Kind::Runs => {
            no_more(positional, "runs")?;
            Command::Runs
        }
        Kind::Build => Command::Build {
            agent: one(positional, "build", "un agent : build AGENT")?,
            offline,
            path,
        },
        Kind::Memory => {
            // L'action d'abord, le reste (positionnels, puis options rendues sous leur forme
            // d'option) à `memory.rs`, qui les accepte où qu'elles soient.
            let [action, rest @ ..] = positional else {
                return Err(
                    "memory attend une action : memory search \"<requête>\" | add \"<texte>\" | forget <id>"
                        .into(),
                );
            };
            Command::Memory { action: action.clone(), rest: memory_rest(rest, limit, tags, swarm) }
        }
        Kind::Reload => {
            no_more(positional, "reload")?;
            Command::Reload
        }
        Kind::Doctor => {
            no_more(positional, "doctor")?;
            Command::Doctor
        }
        Kind::Auth => {
            if claudeai && console {
                return Err("auth: --claudeai et --console s'excluent".into());
            }
            Command::Auth {
                action: one(positional, "auth", "une action : auth login | status | logout")?,
                claudeai,
                console,
                sso,
                email,
            }
        }
        Kind::Hermes => {
            if positional.is_empty() {
                return Err(
                    "hermes attend une sous-commande : hermes status | login | logout | auth | model | fallback | profile | skills | mcp | sessions | config | gateway | portal | doctor | …"
                        .into(),
                );
            }
            Command::Hermes { args: positional.to_vec() }
        }
        Kind::Autoclaw => {
            let positional: Vec<String> = if force {
                let mut with = vec!["--force".to_string()];
                with.extend(positional.iter().cloned());
                with
            } else {
                positional.to_vec()
            };
            let positional = positional.as_slice();
            if positional.is_empty() {
                return Err(
                    "autoclaw attend une sous-commande : autoclaw profiles | inspect | launch | stop | adopt | purge | models | doctor | login | status | logout"
                        .into(),
                );
            }
            Command::Autoclaw { args: positional.to_vec() }
        }
        Kind::Opencode => {
            if positional.is_empty() {
                return Err(
                    "opencode attend une sous-commande : opencode models [provider] [--free] [--refresh] | doctor"
                        .into(),
                );
            }
            Command::Opencode { args: positional.to_vec() }
        }
        Kind::Grokbot => {
            if positional.is_empty() {
                return Err(
                    "grokbot attend une sous-commande : grokbot models [--free] [--refresh] | doctor"
                        .into(),
                );
            }
            Command::Grokbot { args: positional.to_vec() }
        }
        Kind::Harness => {
            if positional.is_empty() {
                return Err(
                    "harness attend une sous-commande : harness status | install <runner> [--dry-run] | update <runner> [--dry-run]"
                        .into(),
                );
            }
            Command::Harness { args: positional.to_vec() }
        }
        Kind::McpProxy => Command::McpProxy {
            url: one(
                positional,
                "mcp-proxy",
                "une URL : mcp-proxy <url> [--header \"Authorization: Bearer ${VAR}\"]",
            )?,
            headers,
        },
    })
}

fn value(args: &mut impl Iterator<Item = String>, flag: &str) -> Result<String, String> {
    args.next().ok_or_else(|| format!("{flag} attend une valeur"))
}

fn parse_port(raw: &str) -> Result<u16, String> {
    raw.parse().map_err(|_| format!("port: nombre 0-65535 attendu (reçu « {raw} »)"))
}

fn parse_instance(raw: &str) -> Result<u32, String> {
    raw.parse::<u32>()
        .ok()
        .filter(|n| *n > 0)
        .ok_or_else(|| "--instance: entier ≥ 1 attendu".into())
}

fn parse_runner(raw: &str) -> Result<Runner, String> {
    Runner::parse(raw).ok_or_else(|| {
        format!(
            "runner: claude, hermes, antigravity, autoclaw, opencode ou grokbot attendu (reçu « {raw} »)"
        )
    })
}

fn parse_dialect(raw: &str) -> Result<Dialect, String> {
    Dialect::parse(raw)
        .map_err(|_| format!("--bridge-dialect: discord, whatsapp ou raw attendu (reçu « {raw} »)"))
}

fn parse_count(raw: &str, flag: &str) -> Result<u64, String> {
    raw.parse::<u64>()
        .ok()
        .filter(|n| *n >= 1)
        .ok_or_else(|| format!("{flag}: entier ≥ 1 attendu (reçu « {raw} »)"))
}

fn parse_before(raw: &str) -> Result<u64, String> {
    raw.parse::<u64>().map_err(|_| format!("--before: horodatage en ms attendu (reçu « {raw} »)"))
}

/// `alice,bob` → `["alice", "bob"]` (vides ignorés).
fn names(raw: &str) -> Vec<String> {
    raw.split(',').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect()
}

fn no_more(positional: &[String], command: &str) -> Result<(), String> {
    match positional.first() {
        Some(extra) => Err(format!("{command}: argument inattendu « {extra} »")),
        None => Ok(()),
    }
}

fn one(positional: &[String], command: &str, what: &str) -> Result<String, String> {
    match positional {
        [only] => Ok(only.clone()),
        [] => Err(format!("{command} attend {what}")),
        [_, extra, ..] => Err(format!("{command}: argument inattendu « {extra} »")),
    }
}

/// Les arguments de `memory` après l'action : ses positionnels, puis les options reconnues
/// par la ligne de commande globale (`-n N`, `--tags a,b`, `--swarm`), rendues à `memory.rs`
/// sous leur forme d'option.
fn memory_rest(
    positional: &[String],
    limit: Option<usize>,
    tags: Option<String>,
    swarm: bool,
) -> Vec<String> {
    let mut rest: Vec<String> = positional.to_vec();
    if let Some(limit) = limit {
        rest.extend(["-n".into(), limit.to_string()]);
    }
    if let Some(tags) = tags {
        rest.extend(["--tags".into(), tags]);
    }
    if swarm {
        rest.push("--swarm".into());
    }
    rest
}

#[cfg(test)]
mod tests {
    use super::{Bridge, Command, DEFAULT_TIMEOUT_MS, Options, Parsed, parse};
    use crate::agents::Runner;
    use crate::residents::Dialect;

    fn run(args: &[&str]) -> Result<Parsed, String> {
        parse(args.iter().map(|s| s.to_string()))
    }

    fn serve(args: &[&str]) -> Options {
        match run(args) {
            Ok(Parsed::Serve(options)) => options,
            Ok(_) => panic!("serve attendu"),
            Err(e) => panic!("parse: {e}"),
        }
    }

    fn command(args: &[&str]) -> Command {
        match run(args) {
            Ok(Parsed::Command(_, command)) => command,
            Ok(_) => panic!("commande attendue"),
            Err(e) => panic!("parse: {e}"),
        }
    }

    #[test]
    fn defaults_to_loopback_without_port() {
        let o = serve(&[]);
        assert_eq!((o.host.as_str(), o.port), ("127.0.0.1", None));
        assert!(o.residents.is_empty());
        assert!(!o.headless);
        assert!(!o.debug);
        assert!(!o.json);
        assert_eq!(o.timeout_ms, DEFAULT_TIMEOUT_MS);
        // `serve` explicite : même chose.
        assert_eq!(serve(&["serve"]).host, "127.0.0.1");
    }

    #[test]
    fn reads_port_host_and_workspace() {
        let o = serve(&["-p", "0", "--host", "0.0.0.0", "-w", "ws"]);
        assert_eq!((o.port, o.host.as_str()), (Some(0), "0.0.0.0"));
        assert_eq!(o.workspace.unwrap().to_str(), Some("ws"));
    }

    #[test]
    fn resident_accepts_commas_and_repetition() {
        let o = serve(&["--resident", "alice, bob", "-r", "carol,,"]);
        assert_eq!(o.residents, ["alice", "bob", "carol"]);
    }

    #[test]
    fn reads_agent_mode_and_bridge() {
        let o = serve(&["--agent", "discord", "-b", "3001"]);
        assert_eq!((o.agent.as_deref(), o.bridge), (Some("discord"), Some(Bridge::Port(3001))));
        let o = serve(&["--agent", "discord", "--bridge"]);
        assert_eq!((o.agent.as_deref(), o.bridge), (Some("discord"), Some(Bridge::FromDefinition)));
        let o = serve(&["--bridge", "--headless"]);
        assert_eq!(o.bridge, Some(Bridge::FromDefinition));
        assert!(o.headless);
        let o = serve(&["--bridge", "serve"]);
        assert_eq!(o.bridge, Some(Bridge::FromDefinition));
        assert_eq!(serve(&["-b", "3011"]).bridge, Some(Bridge::Port(3011)));
        assert_eq!(serve(&["-b"]).bridge, Some(Bridge::FromDefinition));
        assert_eq!(serve(&["--bridge", "0"]).bridge, Some(Bridge::Port(0)));
        assert!(run(&["--bridge", "x"]).is_err());
        assert!(run(&["--agent"]).is_err());
    }

    #[test]
    fn reads_headless_and_debug() {
        let o = serve(&["--headless", "--debug", "--no-banner", "--check"]);
        assert!(o.headless && o.debug && o.no_banner && o.check);
        let o = serve(&["--debug", "--headless"]);
        assert!(o.headless && o.debug && !o.no_banner && !o.check);
        // Une commande les porte aussi (le mode est global).
        match run(&["--debug", "doctor"]) {
            Ok(Parsed::Command(o, Command::Doctor)) => assert!(o.debug),
            _ => panic!("doctor attendu"),
        }
    }

    #[test]
    fn ask_carries_the_prompt_and_its_options() {
        match command(&["ask", "tu es là ?"]) {
            Command::Ask { prompt } => assert_eq!(prompt, "tu es là ?"),
            _ => panic!("ask attendu"),
        }
        match run(&["ask", "salut", "--runner", "hermes", "--model", "m", "--timeout-ms", "600000"])
        {
            Ok(Parsed::Command(o, Command::Ask { prompt })) => {
                assert_eq!(prompt, "salut");
                assert_eq!(
                    (o.runner, o.model.as_deref(), o.timeout_ms),
                    (Some(Runner::Hermes), Some("m"), 600_000)
                );
            }
            _ => panic!("ask attendu"),
        }
        // L'agent visé vient de l'exécutable (rempli plus tard) ; `--agent` le force.
        match run(&["ask", "salut", "--agent", "bob", "--json"]) {
            Ok(Parsed::Command(o, Command::Ask { .. })) => {
                assert_eq!(o.agent.as_deref(), Some("bob"));
                assert!(o.json);
            }
            _ => panic!("ask attendu"),
        }
        assert!(run(&["ask"]).is_err());
        assert!(run(&["ask", "a", "b"]).is_err());
    }

    #[test]
    fn status_history_reset_and_config() {
        assert!(matches!(command(&["status"]), Command::Status));
        match command(&["history", "-n", "5", "--before", "1700000000000", "--json"]) {
            Command::History { limit, before } => {
                assert_eq!((limit, before), (5, Some(1_700_000_000_000)));
            }
            _ => panic!("history attendu"),
        }
        assert!(matches!(command(&["history"]), Command::History { limit: 20, before: None }));
        assert!(matches!(command(&["reset"]), Command::Reset));
        match command(&["config", "--file", "settings"]) {
            Command::Config { file } => assert_eq!(file.as_deref(), Some("settings")),
            _ => panic!("config attendu"),
        }
        assert!(matches!(command(&["config"]), Command::Config { file: None }));
        assert!(run(&["history", "-n", "0"]).is_err());
        assert!(run(&["history", "--before", "hier"]).is_err());
        assert!(run(&["reset", "x"]).is_err());
    }

    #[test]
    fn run_takes_an_agent_and_a_prompt() {
        match command(&["run", "discord", "résume"]) {
            Command::Run { agent, prompt } => {
                assert_eq!((agent.as_str(), prompt.as_str()), ("discord", "résume"));
            }
            _ => panic!("run attendu"),
        }
        assert!(run(&["run"]).is_err());
        assert!(run(&["run", "discord"]).is_err());
        assert!(run(&["run", "discord", "a", "b"]).is_err());
    }

    #[test]
    fn instance_commands_and_schema() {
        assert!(matches!(command(&["agents"]), Command::Agents));
        assert!(matches!(command(&["templates"]), Command::Templates));
        assert!(matches!(command(&["runs"]), Command::Runs));
        assert!(matches!(command(&["doctor"]), Command::Doctor));
        match command(&["schema", "run_agent", "--port", "23080"]) {
            Command::Schema { tool } => assert_eq!(tool, "run_agent"),
            _ => panic!("schema attendu"),
        }
        assert!(run(&["schema"]).is_err());
        assert!(run(&["agents", "x"]).is_err());
        assert!(run(&["templates", "x"]).is_err());
        assert!(run(&["schema", "a", "--agent", "bob"]).is_ok());
    }

    #[test]
    fn options_may_precede_the_command() {
        match run(&["--workspace", "ws", "--json", "runs"]) {
            Ok(Parsed::Command(o, Command::Runs)) => {
                assert_eq!(o.workspace.unwrap().to_str(), Some("ws"));
                assert!(o.json);
            }
            _ => panic!("runs attendu"),
        }
    }

    #[test]
    fn reads_the_bridge_dialect_and_the_schedule() {
        let o = serve(&["-b", "3011", "--bridge-dialect", "whatsapp"]);
        assert_eq!(o.bridge, Some(Bridge::Port(3011)));
        assert_eq!(o.bridge_dialect, Some(Dialect::Whatsapp));
        let o = serve(&["--every", "5m", "--window", "09:00-18:00", "résumé"]);
        assert_eq!(o.every.as_deref(), Some("5m"));
        assert_eq!(o.window.as_deref(), Some("09:00-18:00"));
        assert_eq!(o.prompt.as_deref(), Some("résumé"));
        assert!(run(&["--bridge-dialect", "telegram"]).is_err());
        assert!(run(&["--bridge-dialect"]).is_err());
        assert!(run(&["--every"]).is_err());
        assert!(run(&["--window"]).is_err());
    }

    /// `serve --every 5m "<prompt>"` : le prompt positionnel est lu (avec `serve`, sans
    /// commande — binaire compilé —, et après `--` quand il commence par un tiret).
    #[test]
    fn serve_every_prend_exactement_un_prompt_positionnel() {
        let o = serve(&["serve", "--every", "5m", "résume la journée", "--window", "09:00-18:00"]);
        assert_eq!(
            (o.every.as_deref(), o.prompt.as_deref(), o.window.as_deref()),
            (Some("5m"), Some("résume la journée"), Some("09:00-18:00"))
        );
        // Sans `serve` explicite, options avant ou après le prompt.
        let o = serve(&["--agent", "discord", "--every", "1h30", "-w", "ws", "le point"]);
        assert_eq!((o.prompt.as_deref(), o.every.as_deref()), (Some("le point"), Some("1h30")));
        assert_eq!(o.workspace.unwrap().to_str(), Some("ws"));
        let o = serve(&["serve", "--every", "30s", "--", "-prompt"]);
        assert_eq!(o.prompt.as_deref(), Some("-prompt"));
        // Rien non plus sans `--every` : `serve` seul n'a pas de prompt.
        assert_eq!(serve(&["serve"]).prompt, None);
    }

    /// `--every` sans prompt, ou avec deux positionnels : refusés.
    #[test]
    fn serve_every_sans_prompt_est_refuse() {
        let err = run(&["serve", "--every", "5m"]).unwrap_err();
        assert!(err.contains("--every attend un prompt"), "{err}");
        assert!(
            run(&["--every", "5m", "--window", "09:00-18:00"]).is_err(),
            "la fenêtre ne remplace pas le prompt"
        );
        let err = run(&["serve", "--every", "5m", "un", "deux"]).unwrap_err();
        assert!(err.contains("argument inattendu « deux »"), "{err}");
    }

    /// Un prompt sans `--every` : refusé (il n'a nulle part où aller) ; `--window` sans
    /// `--every` aussi.
    #[test]
    fn un_prompt_sans_every_est_refuse() {
        let err = run(&["serve", "résume"]).unwrap_err();
        assert!(err.contains("argument inattendu « résume »"), "{err}");
        assert!(err.contains("--every"), "{err}");
        assert!(run(&["--agent", "discord", "résume"]).is_err());
        let err = run(&["serve", "--window", "09:00-18:00"]).unwrap_err();
        assert!(err.contains("--window s'emploie avec --every"), "{err}");
    }

    /// `memory <action> [args…]` : l'action, puis un `rest` où `-n N`, `--tags a,b` et
    /// `--swarm` arrivent sous leur forme d'option, où qu'ils soient sur la ligne.
    #[test]
    fn memory_prend_une_action_et_rend_ses_options_a_memory_rs() {
        match command(&["memory", "search", "x", "-n", "3", "--swarm"]) {
            Command::Memory { action, rest } => {
                assert_eq!(action, "search");
                assert_eq!(rest, ["x", "-n", "3", "--swarm"]);
            }
            _ => panic!("memory attendu"),
        }
        match command(&["memory", "add", "texte", "--tags", "a,b"]) {
            Command::Memory { action, rest } => {
                assert_eq!(action, "add");
                assert_eq!(rest, ["texte", "--tags", "a,b"]);
            }
            _ => panic!("memory attendu"),
        }
        match command(&["memory", "forget", "id"]) {
            Command::Memory { action, rest } => {
                assert_eq!(action, "forget");
                assert_eq!(rest, ["id"]);
            }
            _ => panic!("memory attendu"),
        }
        // Options globales et de mémoire avant l'action, positionnels en plusieurs mots.
        match run(&["--json", "memory", "-n", "2", "--tags", "c", "search", "un mot", "--swarm"]) {
            Ok(Parsed::Command(o, Command::Memory { action, rest })) => {
                assert!(o.json);
                assert_eq!(action, "search");
                assert_eq!(rest, ["un mot", "-n", "2", "--tags", "c", "--swarm"]);
            }
            _ => panic!("memory attendu"),
        }
        assert!(run(&["memory"]).is_err(), "une action est requise");
        assert!(run(&["memory", "--swarm"]).is_err(), "une option ne fait pas une action");
        assert!(run(&["memory", "search", "x", "-n", "0"]).is_err(), "-n : entier ≥ 1");
        assert!(run(&["memory", "search", "x", "--tags"]).is_err(), "--tags attend une valeur");
    }

    /// `memory` et `reload` visent un agent : sans `--agent` (ni binaire nommé), refusés.
    #[test]
    fn memory_et_reload_exigent_un_agent() {
        assert!(Command::Memory { action: "search".into(), rest: Vec::new() }.needs_agent());
        assert!(Command::Reload.needs_agent());
    }

    /// `reload` ne prend aucun positionnel ; les options globales restent admises.
    #[test]
    fn reload_ne_prend_aucun_argument() {
        assert!(matches!(command(&["reload"]), Command::Reload));
        assert!(matches!(
            run(&["reload", "--json", "--agent", "bob"]),
            Ok(Parsed::Command(_, Command::Reload))
        ));
        let err = run(&["reload", "x"]).unwrap_err();
        assert!(err.contains("reload: argument inattendu « x »"), "{err}");
    }

    #[test]
    fn build_prend_un_agent_et_offline() {
        use std::path::PathBuf;
        match command(&["build", "discord"]) {
            Command::Build { agent, offline, path } => {
                assert_eq!((agent.as_str(), offline, path), ("discord", false, None))
            }
            _ => panic!("build attendu"),
        }
        match command(&["build", "--offline", "discord"]) {
            Command::Build { agent, offline, path } => {
                assert_eq!((agent.as_str(), offline, path), ("discord", true, None))
            }
            _ => panic!("build attendu"),
        }
        match run(&["--offline", "build", "discord"]) {
            Ok(Parsed::Command(_, Command::Build { offline, path, .. })) => {
                assert!(offline);
                assert_eq!(path, None);
            }
            _ => panic!("build attendu"),
        }
        match command(&["build", "discord", "--path", "/chemin"]) {
            Command::Build { agent, offline, path } => {
                assert_eq!(agent, "discord");
                assert!(!offline);
                assert_eq!(path, Some(PathBuf::from("/chemin")));
            }
            _ => panic!("build attendu"),
        }
        match command(&["--path", "/chemin", "build", "discord"]) {
            Command::Build { agent, path, .. } => {
                assert_eq!(agent, "discord");
                assert_eq!(path, Some(PathBuf::from("/chemin")));
            }
            _ => panic!("build attendu"),
        }
        let err = run(&["build", "discord", "--path"]).unwrap_err();
        assert!(err.contains("--path attend une valeur"), "{err}");
        assert!(run(&["build"]).is_err(), "un agent est requis");
        assert!(run(&["build", "a", "b"]).is_err(), "un seul agent");
    }

    #[test]
    fn rejects_bad_input() {
        assert!(run(&["--port"]).is_err());
        assert!(run(&["--port", "abc"]).is_err());
        assert!(run(&["--resident"]).is_err());
        assert!(run(&["--nope"]).is_err());
        assert!(run(&["--instance", "0"]).is_err());
        assert!(run(&["--instance", "x"]).is_err());
        assert_eq!(serve(&["-i", "3"]).instance, Some(3));
        assert!(run(&["--timeout-ms", "0"]).is_err());
        assert!(run(&["--timeout-ms", "abc"]).is_err());
        assert!(run(&["--runner", "gpt"]).is_err());
        assert!(run(&["--model"]).is_err());
        assert!(run(&["bidon"]).is_err());
        assert!(run(&["serve", "x"]).is_err());
        assert!(matches!(run(&["-V"]), Ok(Parsed::Version)));
        assert!(matches!(run(&["--help"]), Ok(Parsed::Help)));
    }

    #[test]
    fn double_dash_ends_the_options() {
        match run(&["ask", "--", "-un prompt qui commence par un tiret"]) {
            Ok(Parsed::Command(_, Command::Ask { prompt })) => {
                assert_eq!(prompt, "-un prompt qui commence par un tiret");
            }
            _ => panic!("ask attendu"),
        }
    }

    /// Les commandes et les options longues de `--help` sont exactement celles du parseur,
    /// dans les deux sens (TODO-TESTS §1) : rien d'annoncé que la ligne de commande refuse,
    /// rien d'accepté que l'aide tait. Les formes courtes ne sont vérifiées que dans le sens
    /// « documenté ⇒ accepté » : seules quelques-unes (`-n`) sont documentées.
    #[test]
    fn l_aide_et_le_parseur_annoncent_les_memes_commandes_et_les_memes_options_longues() {
        let help = crate::cli::help::text();

        // Les lignes «   <commande>  description » des deux sections : la commande est le
        // premier mot d'une ligne commençant par exactement deux espaces (une suite de
        // description commence plus loin).
        let mut dans_les_commandes = false;
        let mut documentees: Vec<String> = Vec::new();
        for ligne in help.lines() {
            if ligne.starts_with("Commandes d'") {
                dans_les_commandes = true;
                continue;
            }
            if !dans_les_commandes {
                continue;
            }
            if ligne.trim().is_empty() {
                dans_les_commandes = false;
                continue;
            }
            let Some(reste) = ligne.strip_prefix("  ") else { continue };
            if reste.starts_with(' ') {
                continue;
            }
            documentees.push(reste.split_whitespace().next().unwrap().to_string());
        }
        let commandes = [
            "serve",
            "ask",
            "status",
            "history",
            "reset",
            "config",
            "schema",
            "memory",
            "reload",
            "agents",
            "templates",
            "run",
            "runs",
            "build",
            "doctor",
            "auth",
            "hermes",
            "autoclaw",
            "opencode",
            "grokbot",
            "harness",
            "mcp-proxy",
        ];
        let mut triees = documentees.clone();
        triees.sort();
        let mut attendues: Vec<&str> = commandes.to_vec();
        attendues.sort();
        assert_eq!(triees, attendues, "commandes de l'aide ≠ commandes du parseur");
        // Chaque commande documentée est lue par le parseur (un mot inconnu ne l'est pas) :
        // selon la commande, un positionnel est accepté (`ask`, `schema`, `build`, `memory`)
        // ou refuse (« argument inattendu ») — jamais « commande inconnue ».
        assert!(run(&["voler"]).unwrap_err().contains("commande inconnue"));
        for commande in &documentees {
            let inconnue = match run(&[commande.as_str(), "inattendu"]) {
                Ok(_) => false,
                Err(erreur) => erreur.contains("commande inconnue"),
            };
            assert!(!inconnue, "{commande} : commande de l'aide non lue par le parseur");
        }

        // Options longues : tout `--nom` écrit dans l'aide (ligne d'option ou description).
        let mut options: Vec<String> = Vec::new();
        let mut reste = help.as_str();
        while let Some((_, apres)) = reste.split_once("--") {
            let nom: String =
                apres.chars().take_while(|c| c.is_ascii_lowercase() || *c == '-').collect();
            let nom = nom.trim_end_matches('-').to_string();
            if !nom.is_empty() && !options.contains(&nom) {
                options.push(nom.clone());
            }
            reste = &apres[nom.len().max(1)..];
        }
        options.sort();
        // Options des sous-commandes de harnais (`opencode models [--free] [--refresh]`,
        // `harness install|update [--dry-run]`) : relayées telles quelles au parseur du harnais.
        let relayees = ["free", "refresh", "dry-run"];
        for nom in relayees {
            assert!(options.iter().any(|o| o == nom), "--{nom} n'est plus documentée");
            let long = format!("--{nom}");
            if nom == "dry-run" {
                match command(&["harness", "install", "grokbot", long.as_str()]) {
                    Command::Harness { args } => {
                        assert!(args.contains(&long), "{long} non relayée")
                    }
                    autre => panic!("harness install grokbot {long} : {autre:?}"),
                }
            } else {
                match command(&["opencode", "models", long.as_str()]) {
                    Command::Opencode { args } => {
                        assert!(args.contains(&long), "{long} non relayée")
                    }
                    autre => panic!("opencode models {long} : {autre:?}"),
                }
            }
        }
        options.retain(|o| !relayees.contains(&o.as_str()));
        // Options longues lues par `parse` (les formes courtes `-p`, `-w`… sont leurs alias).
        let mut attendues: Vec<&str> = vec![
            "agent",
            "before",
            "bridge",
            "bridge-dialect",
            "check",
            "claudeai",
            "console",
            "debug",
            "email",
            "every",
            "file",
            "force",
            "header",
            "headless",
            "help",
            "host",
            "instance",
            "json",
            "model",
            "no-banner",
            "offline",
            "path",
            "port",
            "provider",
            "resident",
            "runner",
            "sso",
            "swarm",
            "tags",
            "timeout-ms",
            "version",
            "window",
            "workspace",
        ];
        attendues.sort();
        assert_eq!(options, attendues, "options de l'aide ≠ options longues du parseur");
        // Chacune est acceptée (un drapeau seul rend `Parsed`, une option à valeur réclame
        // sa valeur) ; une option inconnue, jamais.
        for nom in &options {
            let long = format!("--{nom}");
            match run(&[long.as_str()]) {
                Ok(_) => {}
                Err(erreur) => assert!(!erreur.contains("option inconnue"), "{long} : {erreur}"),
            }
        }

        // Formes courtes documentées (`history [-n N]`, `memory search … [-n N]`) : acceptées.
        let lettres: Vec<char> = help.chars().collect();
        let mut courtes: Vec<String> = Vec::new();
        for i in 1..lettres.len().saturating_sub(1) {
            let (avant, c, apres) = (lettres[i - 1], lettres[i], lettres[i + 1]);
            if c == '-'
                && apres.is_ascii_alphabetic()
                && matches!(avant, ' ' | '[')
                && !lettres.get(i + 2).is_some_and(|s| s.is_ascii_alphanumeric() || *s == '-')
                && !courtes.iter().any(|t| t.ends_with(apres))
            {
                courtes.push(format!("-{apres}"));
            }
        }
        assert_eq!(courtes, ["-n"], "formes courtes documentées");
        for courte in &courtes {
            let Err(erreur) = run(&[courte.as_str()]) else {
                continue;
            };
            assert!(!erreur.contains("option inconnue"), "{courte} : {erreur}");
        }
    }

    #[test]
    fn auth_parse_login_status_logout_et_refuse_les_erreurs() {
        assert!(matches!(
            command(&["auth", "login"]),
            Command::Auth { ref action, claudeai: false, console: false, sso: false, email: None }
            if action == "login"
        ));
        match command(&["auth", "login", "--sso", "--email", "a@b.c", "--claudeai"]) {
            Command::Auth { action, claudeai, console, sso, email } => {
                assert_eq!(action, "login");
                assert!(claudeai && !console && sso);
                assert_eq!(email.as_deref(), Some("a@b.c"));
            }
            _ => panic!("auth attendu"),
        }
        match run(&["auth", "status", "--json"]) {
            Ok(Parsed::Command(o, Command::Auth { action, .. })) => {
                assert!(o.json);
                assert_eq!(action, "status");
            }
            _ => panic!("auth status attendu"),
        }
        assert!(
            matches!(command(&["auth", "logout"]), Command::Auth { ref action, .. } if action == "logout")
        );
        assert!(run(&["auth"]).is_err());
        assert!(run(&["auth", "a", "b"]).is_err());
        let err = run(&["auth", "login", "--claudeai", "--console"]).unwrap_err();
        assert!(err.contains("--claudeai et --console s'excluent"), "{err}");

        match run(&["auth", "login", "--runner", "hermes", "--provider", "zai"]) {
            Ok(Parsed::Command(o, Command::Auth { action, .. })) => {
                assert_eq!(o.runner, Some(Runner::Hermes));
                assert_eq!(o.provider.as_deref(), Some("zai"));
                assert_eq!(action, "login");
            }
            _ => panic!("auth hermes attendu"),
        }
    }

    #[test]
    fn hermes_parse_sous_commandes_et_options_passe_plat() {
        match run(&["hermes", "status", "--json"]) {
            Ok(Parsed::Command(_, Command::Hermes { args })) => {
                assert_eq!(args, ["status", "--json"]);
            }
            _ => panic!("hermes status attendu"),
        }
        match run(&[
            "hermes",
            "--agent",
            "alice",
            "auth",
            "add",
            "anthropic",
            "--type",
            "oauth",
            "--no-browser",
        ]) {
            Ok(Parsed::Command(o, Command::Hermes { args })) => {
                assert_eq!(o.agent.as_deref(), Some("alice"));
                assert_eq!(args, ["auth", "add", "anthropic", "--type", "oauth", "--no-browser"]);
            }
            _ => panic!("hermes auth add attendu"),
        }
        match run(&["hermes", "--help"]) {
            Ok(Parsed::Command(_, Command::Hermes { args })) => {
                assert_eq!(args, ["--help"]);
            }
            _ => panic!("hermes --help doit passer à Hermes"),
        }
        let err = run(&["hermes"]).unwrap_err();
        assert!(err.contains("hermes attend une sous-commande"), "{err}");
    }

    #[test]
    fn mcp_proxy_parses_url_and_repeatable_headers() {
        match command(&[
            "mcp-proxy",
            "http://127.0.0.1:4000/mcp",
            "--header",
            "Authorization: Bearer ${ARENA_TOKEN}",
            "-H",
            "X-Tenant: ${TENANT}",
        ]) {
            Command::McpProxy { url, headers } => {
                assert_eq!(url, "http://127.0.0.1:4000/mcp");
                assert_eq!(
                    headers,
                    vec![
                        "Authorization: Bearer ${ARENA_TOKEN}".to_string(),
                        "X-Tenant: ${TENANT}".to_string(),
                    ]
                );
            }
            _ => panic!("mcp-proxy attendu"),
        }
        assert!(run(&["mcp-proxy"]).is_err());
        assert!(run(&["mcp-proxy", "http://a", "http://b"]).is_err());
    }
}
