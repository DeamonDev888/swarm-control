//! Publication crates.io IDEMPOTENTE.
//!   200 → déjà publié (rien à faire) ; 404 → à publier ; autre → échec franc
//!   (une erreur réseau n'est JAMAIS une preuve d'absence).

use crate::util::{repo_root, run_status};
use std::env;
use std::process::Command;

pub fn run(args: &[String]) -> Result<(), String> {
    let mut dry_run = env::var("DRY_RUN").ok().is_some_and(|v| !v.is_empty());
    let mut version: Option<&str> = None;
    for arg in args {
        match arg.as_str() {
            "--dry-run" => dry_run = true,
            "-h" | "--help" => {
                println!("Usage : cargo xtask publish X.Y.Z [--dry-run]");
                return Ok(());
            }
            v if version.is_none() => version = Some(v),
            other => return Err(format!("argument inattendu pour publish : {other}")),
        }
    }
    let version = version.ok_or_else(|| "usage : cargo xtask publish X.Y.Z".to_string())?;
    let name = "swarm-control";
    let url = format!("https://crates.io/api/v1/crates/{name}/{version}");

    let out = Command::new("curl")
        .args([
            "-s",
            "-o",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
            "-w",
            "%{http_code}",
            "-A",
            "swarm-control-release-xtask",
            &url,
        ])
        .output()
        .map_err(|e| format!("impossible de lancer curl : {e}"))?;
    let code = String::from_utf8_lossy(&out.stdout).trim().to_string();

    match code.as_str() {
        "200" => {
            println!("{name} {version} est déjà publié : rien à faire.");
            return Ok(());
        }
        "404" => {
            println!("{name} {version} absent de crates.io : publication.");
        }
        other => {
            let shown = if other.is_empty() { "aucune" } else { other };
            return Err(format!("réponse inattendue de crates.io (HTTP {shown}) — abandon."));
        }
    }

    let root = repo_root();
    let mut cmd = Command::new("cargo");
    cmd.current_dir(&root);
    if dry_run {
        cmd.args(["publish", "--dry-run", "--locked", "--allow-dirty"]);
    } else {
        cmd.args(["publish", "--locked"]);
    }
    run_status(&mut cmd, "cargo publish")
}
