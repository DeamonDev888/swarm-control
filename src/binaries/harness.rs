//! Cycle de vie des harnais natifs : statut, version, installation et mise à jour.
//!
//! Utilisé par `swarm-control harness <status|install|update>` et consommé par MCP Control
//! pour proposer le téléchargement, l'installation et la mise à jour d'un harnais depuis l'UI.

use super::{
    antigravity_binary, autoclaw_binary, claude_binary, grokbot_binary, hermes_binary,
    installed_version, opencode_binary,
};
use crate::agents::Runner;
use crate::process;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// Les 6 harnais natifs gérés par `swarm-control`.
pub const ALL_RUNNERS: [Runner; 6] = [
    Runner::Claude,
    Runner::Hermes,
    Runner::Antigravity,
    Runner::Autoclaw,
    Runner::Opencode,
    Runner::Grokbot,
];

/// Commande shell / exécutable prête à lancer pour installer ou mettre à jour un harnais.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandSpec {
    pub program: String,
    pub args: Vec<String>,
    pub display: String,
}

/// État d'un harnais sur la machine courante + métadonnées d'installation/mise à jour.
#[derive(Debug, Clone)]
pub struct HarnessStatus {
    pub runner: Runner,
    pub label: &'static str,
    pub installed: bool,
    pub binary: PathBuf,
    pub version: Option<String>,
    pub auto_installable: bool,
    pub install_command: Option<String>,
    pub update_command: Option<String>,
    pub docs_url: &'static str,
    pub manual_hint: Option<&'static str>,
}

impl HarnessStatus {
    pub fn to_json(&self) -> Value {
        json!({
            "runner": self.runner.as_str(),
            "label": self.label,
            "installed": self.installed,
            "binary": self.binary.display().to_string(),
            "version": self.version,
            "autoInstallable": self.auto_installable,
            "installCommand": self.install_command,
            "updateCommand": self.update_command,
            "docsUrl": self.docs_url,
            "manualHint": self.manual_hint,
        })
    }
}

/// Résultat d'une opération `install` ou `update` (ou `--dry-run`).
#[derive(Debug, Clone)]
pub struct ActionOutcome {
    pub runner: Runner,
    pub action: &'static str,
    pub dry_run: bool,
    pub command: String,
    pub ok: bool,
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub status: HarnessStatus,
}

impl ActionOutcome {
    pub fn to_json(&self) -> Value {
        json!({
            "runner": self.runner.as_str(),
            "action": self.action,
            "dryRun": self.dry_run,
            "command": self.command,
            "ok": self.ok,
            "exitCode": self.exit_code,
            "stdout": self.stdout,
            "stderr": self.stderr,
            "installed": self.status.installed,
            "binary": self.status.binary.display().to_string(),
            "version": self.status.version,
            "docsUrl": self.status.docs_url,
        })
    }
}

/// Inspecte tous les harnais natifs sur la machine.
pub fn status_all() -> Vec<HarnessStatus> {
    ALL_RUNNERS.into_iter().map(status_of).collect()
}

/// Format JSON complet de `harness status`.
pub fn status_all_json(filter: Option<Runner>) -> Value {
    let items: Vec<Value> = match filter {
        Some(r) => vec![status_of(r).to_json()],
        None => status_all().into_iter().map(|s| s.to_json()).collect(),
    };
    json!({
        "platform": std::env::consts::OS,
        "count": items.len(),
        "harnesses": items,
    })
}

/// Inspecte un harnais précis (binaire, version, commandes install/update, lien docs).
pub fn status_of(runner: Runner) -> HarnessStatus {
    let binary = binary_of(runner);
    let installed = binary.is_file();
    let version = if installed { probe_version(runner, &binary) } else { None };
    let windows = cfg!(windows);
    let install_spec = install_spec(runner, windows);
    let update_spec = update_spec(runner, &binary, installed, windows);
    HarnessStatus {
        runner,
        label: label_of(runner),
        installed,
        binary,
        version,
        auto_installable: install_spec.is_some(),
        install_command: install_spec.map(|s| s.display),
        update_command: update_spec.map(|s| s.display),
        docs_url: docs_url(runner),
        manual_hint: manual_hint(runner),
    }
}

/// Installe un harnais (ou retourne la commande prévue si `dry_run` vaut `true`).
pub fn install(runner: Runner, dry_run: bool) -> Result<ActionOutcome, String> {
    let spec = install_spec(runner, cfg!(windows)).ok_or_else(|| {
        format!(
            "{} s'installe manuellement ({}). Téléchargement : {}",
            label_of(runner),
            manual_hint(runner).unwrap_or("installeur graphique"),
            docs_url(runner)
        )
    })?;
    run_spec(runner, "install", &spec, dry_run)
}

/// Met à jour un harnais (ou l'installe s'il est absent).
pub fn update(runner: Runner, dry_run: bool) -> Result<ActionOutcome, String> {
    let binary = binary_of(runner);
    let installed = binary.is_file();
    let spec = update_spec(runner, &binary, installed, cfg!(windows)).ok_or_else(|| {
        format!(
            "{} se met à jour manuellement ({}). Téléchargement : {}",
            label_of(runner),
            manual_hint(runner).unwrap_or("installeur graphique"),
            docs_url(runner)
        )
    })?;
    run_spec(runner, "update", &spec, dry_run)
}

fn run_spec(
    runner: Runner,
    action: &'static str,
    spec: &CommandSpec,
    dry_run: bool,
) -> Result<ActionOutcome, String> {
    if dry_run {
        return Ok(ActionOutcome {
            runner,
            action,
            dry_run: true,
            command: spec.display.clone(),
            ok: true,
            exit_code: Some(0),
            stdout: String::new(),
            stderr: String::new(),
            status: status_of(runner),
        });
    }
    let mut cmd = process::command(Path::new(&spec.program));
    cmd.args(&spec.args);
    let output =
        cmd.output().map_err(|e| format!("impossible de lancer `{}` : {e}", spec.display))?;
    let stdout = trim_tail(&String::from_utf8_lossy(&output.stdout), 4000);
    let stderr = trim_tail(&String::from_utf8_lossy(&output.stderr), 4000);
    let ok = output.status.success();
    let exit_code = output.status.code();
    let status = status_of(runner);
    Ok(ActionOutcome {
        runner,
        action,
        dry_run: false,
        command: spec.display.clone(),
        ok,
        exit_code,
        stdout,
        stderr,
        status,
    })
}

fn binary_of(runner: Runner) -> PathBuf {
    match runner {
        Runner::Claude => claude_binary(),
        Runner::Hermes => hermes_binary(),
        Runner::Antigravity => antigravity_binary(),
        Runner::Autoclaw => autoclaw_binary(),
        Runner::Opencode => opencode_binary(),
        Runner::Grokbot => grokbot_binary(),
    }
}

fn label_of(runner: Runner) -> &'static str {
    match runner {
        Runner::Claude => "Claude Code",
        Runner::Hermes => "Hermes",
        Runner::Antigravity => "Antigravity",
        Runner::Autoclaw => "AutoClaw",
        Runner::Opencode => "OpenCode",
        Runner::Grokbot => "Grokbot",
    }
}

fn docs_url(runner: Runner) -> &'static str {
    match runner {
        Runner::Claude => "https://docs.anthropic.com/en/docs/claude-code/setup",
        Runner::Hermes => "https://github.com/NousResearch/hermes-agent",
        Runner::Antigravity => "https://antigravity.google/cli",
        Runner::Autoclaw => "https://autoclaw.z.ai",
        Runner::Opencode => "https://opencode.ai",
        Runner::Grokbot => "https://x.ai",
    }
}

fn manual_hint(runner: Runner) -> Option<&'static str> {
    match runner {
        Runner::Autoclaw => Some("application desktop AutoClaw2 (installeur officiel)"),
        _ => None,
    }
}

/// Plan d'installation par harnais et par OS (Windows vs Unix).
pub fn install_spec(runner: Runner, windows: bool) -> Option<CommandSpec> {
    match runner {
        Runner::Claude => Some(if windows {
            ps_script("irm https://claude.ai/install.ps1 | iex")
        } else {
            sh_script("curl -fsSL https://claude.ai/install.sh | bash")
        }),
        Runner::Hermes => Some(if windows {
            ps_script(
                "irm https://raw.githubusercontent.com/NousResearch/hermes-agent/main/scripts/install.ps1 | iex",
            )
        } else {
            sh_script(
                "curl -fsSL https://raw.githubusercontent.com/NousResearch/hermes-agent/main/scripts/install.sh | bash",
            )
        }),
        Runner::Antigravity => Some(if windows {
            ps_script("irm https://antigravity.google/cli/install.ps1 | iex")
        } else {
            sh_script("curl -fsSL https://antigravity.google/cli/install.sh | bash")
        }),
        Runner::Autoclaw => None,
        Runner::Opencode => Some(if windows {
            npm_global("opencode-ai@latest", true)
        } else {
            sh_script("curl -fsSL https://opencode.ai/install | bash")
        }),
        Runner::Grokbot => Some(npm_global("grokbot@latest", windows)),
    }
}

/// Plan de mise à jour par harnais (utilise la commande native d'upgrade quand le CLI est présent).
pub fn update_spec(
    runner: Runner,
    binary: &Path,
    installed: bool,
    windows: bool,
) -> Option<CommandSpec> {
    if !installed {
        return install_spec(runner, windows);
    }
    match runner {
        Runner::Claude => Some(direct_subcommand(binary, &["update"])),
        Runner::Hermes => Some(direct_subcommand(binary, &["update"])),
        Runner::Antigravity => install_spec(runner, windows),
        Runner::Autoclaw => None,
        Runner::Opencode => Some(direct_subcommand(binary, &["upgrade"])),
        Runner::Grokbot => Some(npm_global("grokbot@latest", windows)),
    }
}

fn direct_subcommand(binary: &Path, args: &[&str]) -> CommandSpec {
    let program = binary.display().to_string();
    let display = format!("{} {}", program, args.join(" "));
    CommandSpec { program, args: args.iter().map(|a| (*a).to_string()).collect(), display }
}

fn npm_global(pkg: &str, windows: bool) -> CommandSpec {
    let program = if windows { "npm.cmd" } else { "npm" }.to_string();
    let args = vec!["install".into(), "-g".into(), pkg.into()];
    CommandSpec { program, args, display: format!("npm install -g {pkg}") }
}

fn ps_script(script: &str) -> CommandSpec {
    CommandSpec {
        program: "powershell".into(),
        args: vec![
            "-NoProfile".into(),
            "-ExecutionPolicy".into(),
            "Bypass".into(),
            "-Command".into(),
            script.into(),
        ],
        display: format!("powershell -Command \"{script}\""),
    }
}

fn sh_script(script: &str) -> CommandSpec {
    CommandSpec {
        program: "sh".into(),
        args: vec!["-c".into(), script.into()],
        display: script.into(),
    }
}

fn probe_version(runner: Runner, binary: &Path) -> Option<String> {
    if runner == Runner::Autoclaw {
        return installed_version(binary);
    }
    let out = process::command(binary).arg("--version").output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().map(str::trim).find(|l| !l.is_empty())?;
    Some(line.chars().take(80).collect())
}

fn trim_tail(raw: &str, max_chars: usize) -> String {
    let trimmed = raw.trim();
    let count = trimmed.chars().count();
    if count <= max_chars {
        return trimmed.to_string();
    }
    trimmed.chars().skip(count - max_chars).collect()
}

#[cfg(test)]
mod tests {
    use super::{ALL_RUNNERS, install, install_spec, status_all_json, update_spec};
    use crate::agents::Runner;
    use std::path::Path;

    #[test]
    fn install_and_update_specs_cover_all_runners_per_os() {
        for r in ALL_RUNNERS {
            let win = install_spec(r, true);
            let unix = install_spec(r, false);
            if r == Runner::Autoclaw {
                assert!(win.is_none() && unix.is_none());
            } else {
                assert!(win.is_some(), "{r:?} windows");
                assert!(unix.is_some(), "{r:?} unix");
            }
        }
        let claude_up = update_spec(Runner::Claude, Path::new("/bin/claude"), true, false).unwrap();
        assert_eq!(claude_up.args, vec!["update"]);
        let oc_up = update_spec(Runner::Opencode, Path::new("/bin/opencode"), true, false).unwrap();
        assert_eq!(oc_up.args, vec!["upgrade"]);
        let gb_up = update_spec(Runner::Grokbot, Path::new("grokbot"), true, true).unwrap();
        assert_eq!(gb_up.display, "npm install -g grokbot@latest");
    }

    #[test]
    fn dry_run_install_returns_command_without_spawning() {
        let out = install(Runner::Grokbot, true).expect("dry-run grokbot");
        assert!(out.dry_run && out.ok);
        assert!(out.command.contains("grokbot@latest"), "{}", out.command);
        let err = install(Runner::Autoclaw, true).unwrap_err();
        assert!(err.contains("manuellement") && err.contains("autoclaw.z.ai"), "{err}");
    }

    #[test]
    fn status_all_json_lists_six_harnesses_with_metadata() {
        let doc = status_all_json(None);
        assert_eq!(doc["count"], 6);
        let list = doc["harnesses"].as_array().unwrap();
        assert!(list.iter().any(|h| h["runner"] == "grokbot" && h["autoInstallable"] == true));
        assert!(list.iter().any(|h| h["runner"] == "autoclaw" && h["autoInstallable"] == false));
    }
}
