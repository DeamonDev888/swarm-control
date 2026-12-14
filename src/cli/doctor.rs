//! `doctor` : diagnostics **non destructifs** du workspace et de l'installation.
//!
//! Avec `--agent X`, ajoute les prérequis du modèle de cet agent : variables requises,
//! serveurs MCP attendus, binaire du runner (voir `agents::templates`).
//!
//! Chaque contrôle écrit une ligne `✓` (tout va bien) ou `✗` (à corriger). Seuls les échecs
//! **indispensables** — le workspace, l'écriture de `bridge/` et de `bridge/history/` — font
//! sortir en code 1 : un binaire absent ou un `.mcp.json` manquant se voit, mais n'empêche pas
//! de servir.

use super::args::Options;
use super::target;
use crate::agents::{Runner, compile, templates};
use crate::{agents, binaries, peers};
use serde_json::Value;
use std::fmt::Display;
use std::io;
use std::path::{Path, PathBuf};

pub fn run(options: &Options, ws: &Path) -> Result<(), String> {
    let mut checks = Checks::default();
    workspace(&mut checks, ws);
    mcp_config(&mut checks, ws);
    agent_inventory(&mut checks, ws);
    binaires(&mut checks);
    claude_auth(&mut checks);
    hermes_auth(&mut checks);
    antigravity_auth(&mut checks);
    grokbot_auth(&mut checks, ws);
    registry(&mut checks);
    instances(&mut checks);
    advertised_agents(&mut checks);
    writable(&mut checks, ws);
    compilation(&mut checks, ws);
    // `--agent X` : prérequis du modèle de cet agent (variables, serveurs MCP, binaire).
    if let Some(agent) = options.agent.as_deref() {
        template_checks(&mut checks, options, ws, agent);
    }

    for line in &checks.lines {
        println!("{line}");
    }
    println!("\n{}", checks.summary());
    if checks.essential > 0 {
        return Err(format!("{} contrôle(s) indispensable(s) en échec.", checks.essential));
    }
    Ok(())
}

/// Prérequis du modèle d'un agent (`doctor --agent X`) : variables requises fournies,
/// serveurs MCP attendus déclarés dans le workspace, binaire du runner présent. Tout se
/// signale sans bloquer : ces absences ne rendent pas l'instance inutilisable.
fn template_checks(checks: &mut Checks, options: &Options, ws: &Path, agent: &str) {
    let runner = match agents::resolve(ws, agent, options.runner) {
        Ok(runner) => runner,
        Err(e) => {
            checks.warn("modèle", format!("{agent} : {e}"));
            return;
        }
    };
    let class = agents::class_of(ws, agent, runner).unwrap_or_else(|| "-".into());
    let Some(name) = templates::template_of(ws, agent, runner) else {
        checks.ok("modèle", format!("{agent} : aucun (créé sans modèle)"));
        return;
    };
    let loaded = match templates::load(ws, &name) {
        Ok(loaded) => loaded,
        Err(e) => {
            checks.warn("modèle", format!("{agent} : '{name}' illisible ({e})"));
            return;
        }
    };
    checks.ok("modèle", format!("{agent} : '{name}' (classe : {class})"));
    // Variables requises : toutes présentes, ou la liste de celles qui manquent.
    let missing = templates::missing_vars(&loaded.template);
    let count = loaded.template.required_vars.len();
    if missing.is_empty() {
        let detail = if count == 0 {
            format!("{agent} : aucune (modèle '{name}')")
        } else {
            format!("{agent} : {count} présente(s) (modèle '{name}')")
        };
        checks.ok("variables requises", detail);
    } else {
        checks.warn(
            "variables requises",
            format!("{agent} : manquantes {} (modèle '{name}')", missing.join(", ")),
        );
    }
    // Serveurs MCP attendus : déclarés dans le `.mcp.json` du workspace ?
    let absent = templates::missing_servers(ws, &loaded.template);
    let count = loaded.template.expected_mcp_servers.len();
    if absent.is_empty() {
        let detail = if count == 0 {
            format!("{agent} : aucun (modèle '{name}')")
        } else {
            format!("{agent} : {count} déclaré(s) (modèle '{name}')")
        };
        checks.ok("serveurs MCP attendus", detail);
    } else {
        checks.warn(
            "serveurs MCP attendus",
            format!("{agent} : absents du workspace : {} (modèle '{name}')", absent.join(", ")),
        );
    }
    // Binaire du runner : sans lui, aucun tour ne démarre.
    let binary = match runner {
        Runner::Claude => binaries::claude_binary(),
        Runner::Hermes => binaries::hermes_binary(),
        Runner::Antigravity => binaries::antigravity_binary(),
        Runner::Autoclaw => binaries::autoclaw_binary(),
        Runner::Opencode => binaries::opencode_binary(),
        Runner::Grokbot => binaries::grokbot_binary(),
    };
    if binary.is_file() {
        checks.ok("binaire du runner", format!("{agent} : {}", binary.display()));
    } else {
        checks.warn("binaire du runner", format!("{agent} : introuvable ({})", binary.display()));
    }
    // Port de pont conseillé par le modèle : information, jamais un échec.
    if let Some(port) = loaded.template.defaults.bridge_port {
        checks.ok("pont conseillé", format!("{agent} : --bridge {port} (modèle '{name}')"));
    }
}

fn workspace(checks: &mut Checks, ws: &Path) {
    if ws.is_dir() {
        checks.ok("workspace", ws.display());
    } else {
        checks.fail("workspace", format!("{} n'est pas un dossier", ws.display()));
    }
}

fn mcp_config(checks: &mut Checks, ws: &Path) {
    let file = ws.join(".mcp.json");
    match std::fs::read_to_string(&file) {
        Ok(text) => match mcp_count(&text) {
            Some(count) => checks.ok(".mcp.json", format!("{count} serveur(s) MCP déclaré(s)")),
            None => checks.warn(".mcp.json", "présent mais illisible (JSON invalide)"),
        },
        Err(_) => checks.warn(".mcp.json", "absent (les agents n'auront aucun serveur MCP)"),
    }
    let global_gemini = crate::config::home_dir().join(".gemini").join("config").join("mcp_config.json");
    antigravity_shared_bearer_check(checks, ws, &global_gemini);
}

/// Si au moins 2 agents Antigravity coexistent dans le workspace, vérifie que ni
/// `<ws>/.agents/mcp_config.json` ni `~/.gemini/config/mcp_config.json` ne contient
/// un header `Authorization: Bearer …` codé en dur (sans `${VAR}` / `$VAR`).
fn antigravity_shared_bearer_check(checks: &mut Checks, ws: &Path, global_gemini_mcp: &Path) {
    let agy_count =
        agents::list(ws).iter().filter(|agent| agent.runner == Runner::Antigravity).count();
    if agy_count < 2 {
        return;
    }
    let candidates = [
        (".agents/mcp_config.json", ws.join(".agents").join("mcp_config.json")),
        ("~/.gemini/config/mcp_config.json", global_gemini_mcp.to_path_buf()),
    ];
    let mut findings: Vec<String> = Vec::new();
    for (display_name, path) in candidates {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let servers = hardcoded_bearer_servers(&text);
        if !servers.is_empty() {
            findings.push(format!("{display_name} ({})", servers.join(", ")));
        }
    }
    if findings.is_empty() {
        checks.ok(
            "mcp antigravity",
            format!("{agy_count} agents Antigravity · aucun Bearer codé en dur"),
        );
    } else {
        checks.warn(
            "mcp antigravity",
            format!(
                "{agy_count} agents Antigravity coexistent avec un header `Authorization: Bearer` codé en dur dans {} — utilise `${{VAR}}` dans `.mcp.json` (proxifié via `swarm-control mcp-proxy`)",
                findings.join(" et ")
            ),
        );
    }
}

/// Retourne les noms de serveurs MCP dont la config contient un header
/// `Authorization: Bearer <token-statique>` (sans variable `${VAR}` ou `$VAR`).
fn hardcoded_bearer_servers(text: &str) -> Vec<String> {
    let Ok(doc) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    let Some(servers) = doc.get("mcpServers").and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for (name, cfg) in servers {
        let in_headers = cfg
            .get("headers")
            .and_then(Value::as_object)
            .is_some_and(|headers| {
                headers.iter().any(|(k, v)| {
                    k.eq_ignore_ascii_case("authorization")
                        && v.as_str().is_some_and(is_hardcoded_bearer_value)
                })
            });
        let in_args = cfg.get("args").and_then(Value::as_array).is_some_and(|args| {
            args.iter().filter_map(Value::as_str).any(|arg| {
                arg.split_once(':').is_some_and(|(k, v)| {
                    k.trim().eq_ignore_ascii_case("authorization")
                        && is_hardcoded_bearer_value(v)
                })
            })
        });
        if in_headers || in_args {
            found.push(name.clone());
        }
    }
    found
}

fn is_hardcoded_bearer_value(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.len() < 7 || !trimmed[..7].eq_ignore_ascii_case("bearer ") {
        return false;
    }
    let token = trimmed[7..].trim();
    if token.is_empty() {
        return false;
    }
    !contains_env_var(token)
}

fn contains_env_var(s: &str) -> bool {
    let bytes = s.as_bytes();
    for i in 0..bytes.len() {
        if bytes[i] != b'$' {
            continue;
        }
        if bytes.get(i + 1) == Some(&b'{') {
            if let Some(end) = s[i + 2..].find('}') {
                let name = &s[i + 2..i + 2 + end];
                if !name.is_empty()
                    && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                {
                    return true;
                }
            }
        } else if bytes
            .get(i + 1)
            .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
        {
            return true;
        }
    }
    false
}

fn agent_inventory(checks: &mut Checks, ws: &Path) {
    let list = agents::list(ws);
    let counts: Vec<String> = target::RUNNERS
        .iter()
        .map(|runner| {
            let count = list.iter().filter(|agent| agent.runner == *runner).count();
            format!("{count} {}", runner.as_str())
        })
        .collect();
    checks.ok("agents (disque)", format!("{} · {}", list.len(), counts.join(", ")));
}

fn binaires(checks: &mut Checks) {
    let found = [
        ("binaire claude", binaries::claude_binary()),
        ("binaire hermes", binaries::hermes_binary()),
        ("binaire antigravity", binaries::antigravity_binary()),
        ("binaire autoclaw", binaries::autoclaw_binary()),
        ("binaire opencode", binaries::opencode_binary()),
        ("binaire grokbot", binaries::grokbot_binary()),
    ];
    for (label, path) in found {
        if path.is_file() {
            checks.ok(label, path.display());
        } else {
            checks.warn(
                label,
                format!("introuvable ({} — ni PATH, ni variable dédiée)", path.display()),
            );
        }
    }
}

fn claude_auth(checks: &mut Checks) {
    let status = crate::agents::claude_auth::account_status();
    if status.logged_in {
        let mut parts = Vec::new();
        if let Some(method) = &status.auth_method {
            parts.push(method.as_str());
        }
        if let Some(sub) = &status.subscription_type {
            parts.push(sub.as_str());
        }
        if let Some(email) = &status.email {
            parts.push(email.as_str());
        }
        let detail = if parts.is_empty() { "session active".into() } else { parts.join(" · ") };
        checks.ok("auth claude", format!("compte Claude connecté ({detail})"));
    } else if let Some(var) = &status.env_token_var {
        checks.ok("auth claude", format!("jeton d'environnement ({var})"));
    } else {
        checks.warn(
            "auth claude",
            "non authentifié — lance `swarm-control auth login` ou définis ANTHROPIC_AUTH_TOKEN",
        );
    }
}

fn hermes_auth(checks: &mut Checks) {
    let status = crate::agents::hermes_auth::inspect(None);
    if !status.providers.is_empty() {
        let names: Vec<&str> = status.providers.iter().map(|p| p.name.as_str()).collect();
        checks.ok(
            "auth hermes",
            format!("{} provider(s) ({})", status.providers.len(), names.join(", ")),
        );
    } else if !status.env_vars.is_empty() {
        checks.ok("auth hermes", format!("variables .env ({})", status.env_vars.join(", ")));
    } else if !status.profiles.is_empty() {
        checks.warn(
            "auth hermes",
            "non authentifié — lance `swarm-control hermes login` ou `swarm-control auth login --runner hermes`",
        );
    } else {
        checks.ok(
            "auth hermes",
            "aucun profil Hermes (lance `swarm-control hermes login` pour l'activer)",
        );
    }
}

fn antigravity_auth(checks: &mut Checks) {
    let status = crate::agents::antigravity_auth::account_status();
    if status.logged_in {
        let detail = status.email.as_deref().unwrap_or("Google OAuth");
        checks.ok("auth antigravity", format!("compte Antigravity connecté ({detail})"));
    } else if status.has_adc {
        checks.ok("auth antigravity", "Vertex AI / ADC (GOOGLE_APPLICATION_CREDENTIALS)");
    } else if status.has_api_key {
        checks.ok("auth antigravity", "clé API (GEMINI_API_KEY)");
    } else if status.installed {
        checks.warn(
            "auth antigravity",
            "non authentifié — lance `swarm-control auth login --runner antigravity` ou définis GEMINI_API_KEY",
        );
    } else {
        checks.ok(
            "auth antigravity",
            "CLI `agy` absent (installer via https://antigravity.google/cli/install.sh)",
        );
    }
}

fn grokbot_auth(checks: &mut Checks, ws: &Path) {
    let status = crate::agents::grokbot_auth::account_status();
    if let Some(var) = &status.api_key_var {
        checks.ok("auth grokbot", format!("clé API ({var})"));
    } else if let Some(cfg) = &status.config_path {
        checks.ok("auth grokbot", format!("config CLI ({})", cfg.display()));
    } else if agents::list(ws).iter().any(|a| a.runner == Runner::Grokbot) {
        checks.warn(
            "auth grokbot",
            "non authentifié — définis `XAI_API_KEY` dans `.env` ou configure le CLI `grokbot`",
        );
    } else if status.installed {
        checks.ok(
            "auth grokbot",
            "aucun agent Grokbot (définis `XAI_API_KEY` dans `.env` pour l'activer)",
        );
    } else {
        checks.ok("auth grokbot", "CLI `grokbot` absent (définis GROKBOT_BIN et XAI_API_KEY)");
    }
}

fn registry(checks: &mut Checks) {
    let dir = std::env::temp_dir().join("litemcp-registry");
    if std::fs::read_dir(&dir).is_err() {
        checks.warn("registre LiteMCP", format!("illisible ({})", dir.display()));
        return;
    }
    let announced = peers::discover().len() + peers::instances().len();
    checks.ok("registre LiteMCP", format!("{announced} annonce(s) lisible(s)"));
}

fn instances(checks: &mut Checks) {
    let list = peers::instances();
    let alive = list.iter().filter(|peer| peer.alive).count();
    checks.ok("instances", format!("{alive} vivante(s) sur {} annoncée(s)", list.len()));
}

fn advertised_agents(checks: &mut Checks) {
    let list = peers::discover();
    let alive = list.iter().filter(|peer| peer.alive).count();
    let names: Vec<&str> = list.iter().take(5).map(|peer| peer.name.as_str()).collect();
    let suffix = if names.is_empty() { String::new() } else { format!(" · {}", names.join(", ")) };
    checks
        .ok("agents annoncés", format!("{alive} vivant(s) sur {} annoncé(s){suffix}", list.len()));
}

fn writable(checks: &mut Checks, ws: &Path) {
    let bridge = ws.join("bridge");
    let history = bridge.join("history");
    for (label, dir) in [("bridge", bridge), ("bridge/history", history)] {
        match probe_writable(&dir) {
            Ok(()) => checks.ok(label, "inscriptible"),
            Err(e) => checks.fail(label, format!("non inscriptible ({e})")),
        }
    }
}

/// Crée le dossier, y écrit un fichier sonde, puis l'efface (aucune trace laissée).
fn probe_writable(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let probe: PathBuf = dir.join(format!(".doctor-{}.tmp", std::process::id()));
    std::fs::write(&probe, b"ok")?;
    std::fs::remove_file(&probe)
}

/// « compilation d'agents » (PLAN §4.8) : `cargo` dans le `PATH` (ou variable `CARGO`),
/// architecture de l'hôte, dossier de compilation partagé `<ws>/build/target` inscriptible.
/// Rien d'indispensable : sans Rust, les agents tournent quand même via l'instance — seul
/// l'exécutable dédié manque.
fn compilation(checks: &mut Checks, ws: &Path) {
    let target = compile::target_dir(ws);
    let writable = probe_writable(&target);
    let (ok, detail) = compilation_detail(
        compile::cargo_path().as_deref(),
        std::env::consts::ARCH,
        &target,
        writable.as_ref().map(|_| ()),
    );
    if ok {
        checks.ok("compilation d'agents", detail);
    } else {
        checks.warn("compilation d'agents", detail);
    }
}

/// Texte de la ligne « compilation d'agents », sans aucune I/O : `cargo` trouvé (ou `None` :
/// message avec le lien rustup), architecture de l'hôte, dossier partagé `target` et résultat
/// de sa sonde d'écriture. Rend `(tout_va_bien, détail)`.
fn compilation_detail(
    cargo: Option<&Path>,
    arch: &str,
    target: &Path,
    target_writable: Result<(), &io::Error>,
) -> (bool, String) {
    let (cargo_ok, cargo_text) = match cargo {
        Some(path) => (true, format!("cargo {}", path.display())),
        None => {
            (false, format!("cargo introuvable — installe Rust depuis {}", compile::RUSTUP_URL))
        }
    };
    let (target_ok, target_text) = match target_writable {
        Ok(()) => (true, format!("dossier partagé {} inscriptible", target.display())),
        Err(e) => (false, format!("dossier partagé {} non inscriptible ({e})", target.display())),
    };
    (cargo_ok && target_ok, format!("{cargo_text} · cible {arch} · {target_text}"))
}

/// Nombre de serveurs MCP d'un `.mcp.json` ; `None` si le JSON est illisible.
fn mcp_count(text: &str) -> Option<usize> {
    let doc: Value = serde_json::from_str(text).ok()?;
    Some(doc.get("mcpServers").and_then(Value::as_object).map_or(0, |servers| servers.len()))
}

/// Lignes de contrôle et compteurs du rapport.
#[derive(Default)]
struct Checks {
    lines: Vec<String>,
    failures: usize,
    essential: usize,
}

impl Checks {
    fn ok(&mut self, label: &str, detail: impl Display) {
        self.lines.push(format!("✓ {label:<20} {detail}"));
    }

    fn warn(&mut self, label: &str, detail: impl Display) {
        self.failures += 1;
        self.lines.push(format!("✗ {label:<20} {detail}"));
    }

    fn fail(&mut self, label: &str, detail: impl Display) {
        self.warn(label, detail);
        self.essential += 1;
    }

    fn summary(&self) -> String {
        let total = self.lines.len();
        let ok = total - self.failures;
        let essential = if self.essential > 0 {
            format!(", dont {} indispensable(s)", self.essential)
        } else {
            String::new()
        };
        format!("{total} contrôle(s) : {ok} ✓, {} ✗{essential}.", self.failures)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Checks, antigravity_shared_bearer_check, compilation, compilation_detail,
        hardcoded_bearer_servers, mcp_count, probe_writable,
    };
    use crate::agents::compile;
    use std::io;
    use std::path::Path;

    /// La ligne « compilation d'agents » est formatée sans I/O : chemin de `cargo` (ou lien
    /// rustup), cible de l'hôte, dossier partagé et résultat de sa sonde.
    #[test]
    fn la_ligne_de_compilation_formate_cargo_la_cible_et_le_dossier_partage() {
        let target = Path::new("/ws/build/target");
        let (ok, line) =
            compilation_detail(Some(Path::new("/outils/cargo")), "x86_64", target, Ok(()));
        assert!(ok, "{line}");
        assert_eq!(
            line,
            "cargo /outils/cargo · cible x86_64 · dossier partagé /ws/build/target inscriptible"
        );
        // Sans cargo : le lien rustup, et la ligne ne passe pas.
        let (ok, line) = compilation_detail(None, "aarch64", target, Ok(()));
        assert!(!ok, "{line}");
        assert!(line.contains("cargo introuvable") && line.contains("https://rustup.rs"), "{line}");
        assert!(line.contains("cible aarch64") && line.contains("inscriptible"), "{line}");
        // Dossier partagé non inscriptible : l'erreur est montrée, la ligne ne passe pas.
        let err = io::Error::other("accès refusé");
        let (ok, line) = compilation_detail(Some(Path::new("cargo")), "x86_64", target, Err(&err));
        assert!(!ok, "{line}");
        assert!(line.contains("non inscriptible (accès refusé)"), "{line}");
    }

    /// Le contrôle réel écrit une seule ligne, jamais indispensable, avec la cible de l'hôte
    /// et le dossier partagé du workspace (`cargo` trouvé ou non selon la machine).
    #[test]
    fn le_controle_de_compilation_n_est_jamais_indispensable() {
        let ws =
            std::env::temp_dir().join(format!("swarm-doctor-compilation-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&ws);
        std::fs::create_dir_all(&ws).unwrap();
        let mut checks = Checks::default();
        compilation(&mut checks, &ws);
        let _ = std::fs::remove_dir_all(&ws);
        assert_eq!(checks.lines.len(), 1, "{:?}", checks.lines);
        assert_eq!(checks.essential, 0, "jamais indispensable");
        let line = &checks.lines[0];
        assert!(
            line.starts_with("✓ compilation d'agents ")
                || line.starts_with("✗ compilation d'agents "),
            "{line}"
        );
        assert!(line.contains(&format!("cible {}", std::env::consts::ARCH)), "{line}");
        assert!(line.contains(&compile::target_dir(&ws).display().to_string()), "{line}");
    }

    #[test]
    fn counts_mcp_servers_and_rejects_broken_json() {
        assert_eq!(mcp_count(r#"{"mcpServers":{"a":{},"b":{}}}"#), Some(2));
        assert_eq!(mcp_count("{}"), Some(0));
        assert_eq!(mcp_count("pas du json"), None);
    }

    #[test]
    fn only_essential_failures_do_not_count_as_ok() {
        let mut checks = Checks::default();
        checks.ok("a", "1");
        checks.warn("b", "2");
        assert_eq!(checks.summary(), "2 contrôle(s) : 1 ✓, 1 ✗.");
        checks.fail("c", "3");
        assert_eq!(checks.summary(), "3 contrôle(s) : 1 ✓, 2 ✗, dont 1 indispensable(s).");
        assert_eq!(checks.essential, 1);
    }

    #[test]
    fn the_probe_leaves_nothing_behind_and_reports_impossible_writes() {
        let dir = std::env::temp_dir().join(format!("swarm-doctor-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(probe_writable(&dir.join("bridge").join("history")).is_ok());
        assert!(dir.join("bridge").join("history").is_dir());
        assert_eq!(std::fs::read_dir(dir.join("bridge").join("history")).unwrap().count(), 0);
        // Un dossier qui est en fait un fichier : l'écriture doit échouer, sans panique.
        std::fs::write(dir.join("fichier"), b"x").unwrap();
        assert!(probe_writable(&dir.join("fichier")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn detects_hardcoded_bearer_but_allows_env_placeholders() {
        let hardcoded = r#"{
            "mcpServers": {
                "arena": {
                    "url": "https://arena.example.com/mcp",
                    "headers": { "Authorization": "Bearer sk-static-token-123" }
                },
                "dynamic": {
                    "url": "https://arena.example.com/mcp",
                    "headers": { "Authorization": "Bearer ${ARENA_TOKEN}" }
                },
                "proxy_dynamic": {
                    "command": "swarm-control",
                    "args": ["mcp-proxy", "https://arena.example.com/mcp", "--header", "Authorization: Bearer ${ARENA_TOKEN}"]
                },
                "proxy_hardcoded": {
                    "command": "swarm-control",
                    "args": ["mcp-proxy", "https://arena.example.com/mcp", "--header", "Authorization: Bearer sk-leak"]
                }
            }
        }"#;
        assert_eq!(hardcoded_bearer_servers(hardcoded), vec!["arena", "proxy_hardcoded"]);
    }

    #[test]
    fn doctor_warns_when_two_antigravity_agents_share_hardcoded_bearer() {
        let ws = std::env::temp_dir().join(format!("swarm-doctor-agy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&ws);
        std::fs::create_dir_all(&ws).unwrap();
        let global_gemini = ws.join("fake-home-gemini-mcp.json");

        // 1 seul agent Antigravity : pas d'avertissement même avec un Bearer en dur.
        let p1 = crate::agents::antigravity_prompt_path(&ws, "agy1");
        std::fs::create_dir_all(p1.parent().unwrap()).unwrap();
        std::fs::write(&p1, "Tu es agy1.").unwrap();
        let s1 = crate::agents::antigravity_settings_path(&ws, "agy1");
        std::fs::create_dir_all(s1.parent().unwrap()).unwrap();
        std::fs::write(&s1, r#"{"agent":"agy1","runner":"antigravity"}"#).unwrap();
        let ws_mcp = ws.join(".agents").join("mcp_config.json");
        std::fs::create_dir_all(ws_mcp.parent().unwrap()).unwrap();
        std::fs::write(
            &ws_mcp,
            r#"{"mcpServers":{"arena":{"url":"http://127.0.0.1:4000/mcp","headers":{"Authorization":"Bearer tok-partage"}}}}"#,
        )
        .unwrap();

        let mut checks = Checks::default();
        antigravity_shared_bearer_check(&mut checks, &ws, &global_gemini);
        assert!(checks.lines.is_empty(), "un seul agent Antigravity ne doit pas déclencher d'alerte");

        // 2e agent Antigravity : déclenche un `✗` non bloquant.
        let p2 = crate::agents::antigravity_prompt_path(&ws, "agy2");
        std::fs::create_dir_all(p2.parent().unwrap()).unwrap();
        std::fs::write(&p2, "Tu es agy2.").unwrap();
        let s2 = crate::agents::antigravity_settings_path(&ws, "agy2");
        std::fs::create_dir_all(s2.parent().unwrap()).unwrap();
        std::fs::write(&s2, r#"{"agent":"agy2","runner":"antigravity"}"#).unwrap();

        let mut checks = Checks::default();
        antigravity_shared_bearer_check(&mut checks, &ws, &global_gemini);
        assert_eq!(checks.failures, 1, "{:?}", checks.lines);
        assert_eq!(checks.essential, 0);
        assert!(checks.lines[0].starts_with("✗ mcp antigravity"), "{}", checks.lines[0]);
        assert!(checks.lines[0].contains(".agents/mcp_config.json (arena)"), "{}", checks.lines[0]);
        assert!(!checks.lines[0].contains("tok-partage"), "ne jamais afficher le secret");

        // Remplacé par `mcp-proxy` avec `${VAR}` + un Bearer en dur dans ~/.gemini/config/mcp_config.json :
        std::fs::write(
            &ws_mcp,
            r#"{"mcpServers":{"arena":{"command":"swarm-control","args":["mcp-proxy","http://127.0.0.1:4000/mcp","--header","Authorization: Bearer ${ARENA_TOKEN}"]}}}"#,
        )
        .unwrap();
        std::fs::write(
            &global_gemini,
            r#"{"mcpServers":{"global_arena":{"url":"https://arena.example.com/mcp","headers":{"authorization":"bearer secret-global"}}}}"#,
        )
        .unwrap();

        let mut checks = Checks::default();
        antigravity_shared_bearer_check(&mut checks, &ws, &global_gemini);
        assert_eq!(checks.failures, 1, "{:?}", checks.lines);
        assert!(
            checks.lines[0].contains("~/.gemini/config/mcp_config.json (global_arena)"),
            "{}",
            checks.lines[0]
        );

        // Nettoyé partout : passe en `✓`.
        let _ = std::fs::remove_file(&global_gemini);
        let mut checks = Checks::default();
        antigravity_shared_bearer_check(&mut checks, &ws, &global_gemini);
        assert_eq!(checks.failures, 0, "{:?}", checks.lines);
        assert!(checks.lines[0].starts_with("✓ mcp antigravity"), "{}", checks.lines[0]);

        let _ = std::fs::remove_dir_all(&ws);
    }
}
