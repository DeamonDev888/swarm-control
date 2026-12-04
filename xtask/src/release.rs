//! Prépare une release LOCALE : bump → CHANGELOG daté → verify → commit → tag.
//! Ne pousse RIEN : tu relis, puis tu pousses toi-même (le tag déclenche release.yml).

use crate::release_check;
use crate::util::{is_valid_semver, repo_root, run_output, run_status, today_ymd};
use crate::verify;
use std::fs;
use std::process::{Command, Stdio};

pub fn run(args: &[String]) -> Result<(), String> {
    let raw = args.first().ok_or_else(|| "usage : cargo xtask release X.Y.Z".to_string())?;
    if raw == "-h" || raw == "--help" {
        println!("Usage : cargo xtask release X.Y.Z   (depuis un arbre propre, sur `main`)");
        return Ok(());
    }
    let version = raw.strip_prefix('v').unwrap_or(raw);
    if !is_valid_semver(version) {
        return Err(format!("version invalide : {version}"));
    }

    let root = repo_root();

    let porcelain = run_output(
        Command::new("git").args(["status", "--porcelain"]).current_dir(&root),
        "git status",
    )?;
    if !porcelain.trim().is_empty() {
        return Err("arbre de travail non propre".to_string());
    }

    let branch = run_output(
        Command::new("git").args(["rev-parse", "--abbrev-ref", "HEAD"]).current_dir(&root),
        "git rev-parse",
    )?;
    if branch.trim() != "main" {
        return Err("release depuis main uniquement".to_string());
    }

    let tag_ref = format!("refs/tags/v{version}");
    let tag_exists = Command::new("git")
        .args(["rev-parse", "-q", "--verify", &tag_ref])
        .current_dir(&root)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if tag_exists {
        return Err(format!("le tag v{version} existe déjà"));
    }

    let changelog_path = root.join("CHANGELOG.md");
    let changelog =
        fs::read_to_string(&changelog_path).map_err(|e| format!("lecture CHANGELOG.md : {e}"))?;
    if !changelog.lines().any(|l| l.starts_with("## [Unreleased]")) {
        return Err("CHANGELOG.md sans section [Unreleased]".to_string());
    }

    // 1. Version dans Cargo.toml (section [package] uniquement) puis Cargo.lock.
    let manifest_path = root.join("Cargo.toml");
    let manifest =
        fs::read_to_string(&manifest_path).map_err(|e| format!("lecture Cargo.toml : {e}"))?;
    let updated_manifest = bump_package_version(&manifest, version)?;
    fs::write(&manifest_path, updated_manifest)
        .map_err(|e| format!("écriture Cargo.toml : {e}"))?;

    run_status(
        Command::new("cargo").args(["update", "--workspace"]).current_dir(&root),
        "cargo update --workspace",
    )?;

    // 2. [Unreleased] devient la nouvelle version, datée d'aujourd'hui.
    let today = today_ymd();
    let updated_changelog = changelog.replacen(
        "## [Unreleased]",
        &format!("## [Unreleased]\n\n## [{version}] - {today}"),
        1,
    );
    fs::write(&changelog_path, updated_changelog)
        .map_err(|e| format!("écriture CHANGELOG.md : {e}"))?;

    // 3. Cohérence + gate qualité complet.
    release_check::check(Some(version))?;
    verify::run_with_options(true)?;

    // 4. Commit + tag annoté (aucun trailer d'attribution : la CI le refuse).
    run_status(
        Command::new("git")
            .args(["add", "Cargo.toml", "Cargo.lock", "CHANGELOG.md"])
            .current_dir(&root),
        "git add",
    )?;
    run_status(
        Command::new("git")
            .args(["commit", "-q", "-m", &format!("release: v{version}")])
            .current_dir(&root),
        "git commit",
    )?;
    run_status(
        Command::new("git")
            .args(["tag", "-a", &format!("v{version}"), "-m", &format!("swarm-control {version}")])
            .current_dir(&root),
        "git tag",
    )?;

    println!(
        "\nRelease v{version} prête en local. Relis puis pousse :\n\n  \
         git push origin main\n  \
         git push origin v{version}     # déclenche .github/workflows/release.yml\n\n\
         Après publication : soumettre l'empreinte SHA-256 de swarm-control-windows-x86_64.exe à Microsoft\n\
         (Software developer → incorrectly detected) — https://www.microsoft.com/en-us/wdsi/filesubmission\n\
         Voir docs/RELEASE.md, section Windows."
    );
    Ok(())
}

fn bump_package_version(cargo_toml: &str, new_version: &str) -> Result<String, String> {
    let mut in_package = false;
    let mut replaced = false;
    let mut out = String::with_capacity(cargo_toml.len() + 16);
    for line in cargo_toml.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_package = trimmed == "[package]";
            out.push_str(line);
            continue;
        }
        if in_package && !replaced && trimmed.starts_with("version") {
            if let Some(rest) = trimmed.strip_prefix("version") {
                if rest.trim_start().starts_with('=') {
                    let ending = if line.ends_with("\r\n") {
                        "\r\n"
                    } else if line.ends_with('\n') {
                        "\n"
                    } else {
                        ""
                    };
                    out.push_str(&format!("version = \"{new_version}\"{ending}"));
                    replaced = true;
                    continue;
                }
            }
        }
        out.push_str(line);
    }
    if !replaced {
        return Err("champ `version` introuvable dans [package] de Cargo.toml".to_string());
    }
    Ok(out)
}
