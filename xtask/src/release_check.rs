//! Cohérence d'une version avant publication :
//!   tag / argument  ↔  Cargo.toml  ↔  Cargo.lock  ↔  section du CHANGELOG.

use crate::util::{is_valid_semver, repo_root};
use crate::version::read_manifest_version;
use std::env;
use std::fs;
use std::path::Path;

pub fn check(wanted_arg: Option<&str>) -> Result<String, String> {
    let root = repo_root();
    let manifest = read_manifest_version(&root)?;

    let mut wanted = wanted_arg.unwrap_or("").trim().to_string();
    if wanted.is_empty() && env::var("GITHUB_REF_TYPE").ok().as_deref() == Some("tag") {
        wanted = env::var("GITHUB_REF_NAME").unwrap_or_default();
    }
    let wanted = wanted.strip_prefix('v').unwrap_or(&wanted).to_string();
    let wanted = if wanted.is_empty() { manifest.clone() } else { wanted };

    if !is_valid_semver(&wanted) {
        return Err(format!("version '{wanted}' invalide (attendu X.Y.Z)"));
    }
    if wanted != manifest {
        return Err(format!("version demandée ({wanted}) ≠ Cargo.toml ({manifest})"));
    }

    let lock = read_lock_version(&root, "swarm-control")?;
    if lock != manifest {
        return Err(format!(
            "Cargo.lock ({lock}) ≠ Cargo.toml ({manifest}) — lance « cargo update --workspace »"
        ));
    }

    let changelog = fs::read_to_string(root.join("CHANGELOG.md"))
        .map_err(|e| format!("lecture impossible de CHANGELOG.md : {e}"))?;
    let header = format!("## [{wanted}]");
    if !changelog.lines().any(|l| l.starts_with(&header)) {
        return Err(format!("section « {header} » absente de CHANGELOG.md"));
    }

    Ok(wanted)
}

fn read_lock_version(root: &Path, pkg_name: &str) -> Result<String, String> {
    let content = fs::read_to_string(root.join("Cargo.lock"))
        .map_err(|e| format!("lecture impossible de Cargo.lock : {e}"))?;
    let target = format!("name = \"{pkg_name}\"");
    let mut found = false;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed == target {
            found = true;
            continue;
        }
        if found {
            if let Some(rest) = trimmed.strip_prefix("version = \"") {
                if let Some(v) = rest.strip_suffix('"') {
                    return Ok(v.to_string());
                }
            }
            if trimmed.starts_with("[[package]]") {
                found = false;
            }
        }
    }
    Err(format!("paquet {pkg_name} introuvable dans Cargo.lock"))
}

pub fn run(args: &[String]) -> Result<(), String> {
    let arg = args.first().map(String::as_str);
    let wanted = check(arg)?;
    eprintln!("cohérence OK pour {wanted}");
    println!("version={wanted}");
    Ok(())
}
