//! Gate qualité : le même que la CI.
//!   encodage → fmt → clippy (-D warnings) → tests → doc stricte → paquet crates.io → cargo-deny

use crate::check_encoding;
use crate::util::{repo_root, run_status, step};
use std::env;
use std::path::PathBuf;
use std::process::{Command, Stdio};

pub fn run(args: &[String]) -> Result<(), String> {
    let mut allow_dirty = env::var("ALLOW_DIRTY").ok().is_some_and(|v| !v.is_empty());
    for arg in args {
        match arg.as_str() {
            "--allow-dirty" => allow_dirty = true,
            "-h" | "--help" => {
                println!("Usage : cargo xtask verify [--allow-dirty]");
                return Ok(());
            }
            other => return Err(format!("option inconnue pour verify : {other}")),
        }
    }
    run_with_options(allow_dirty)
}

pub fn run_with_options(allow_dirty: bool) -> Result<(), String> {
    let root = repo_root();

    step("encodage markdown (anti double-encodage UTF-8)");
    check_encoding::run(&[])?;

    step("format");
    run_status(
        Command::new("cargo").args(["fmt", "--all", "--", "--check"]).current_dir(&root),
        "cargo fmt",
    )?;

    step("clippy (avertissements = erreurs)");
    run_status(
        Command::new("cargo")
            .args(["clippy", "--workspace", "--all-targets", "--locked", "--", "-D", "warnings"])
            .current_dir(&root),
        "cargo clippy",
    )?;

    step("tests");
    run_status(
        Command::new("cargo").args(["test", "--workspace", "--locked"]).current_dir(&root),
        "cargo test",
    )?;

    step("documentation (rustdoc strict)");
    run_status(
        Command::new("cargo")
            .args(["doc", "--no-deps", "--locked"])
            .env("RUSTDOCFLAGS", "-D warnings")
            .current_dir(&root),
        "cargo doc",
    )?;

    step("paquet crates.io (contenu + compilation depuis l'archive)");
    // Dossier de build PROPRE à cette étape pour éviter de polluer target/debug.
    let base_target =
        env::var("CARGO_TARGET_DIR").map(PathBuf::from).unwrap_or_else(|_| root.join("target"));
    let pkg_target = base_target.join("package-check");
    let mut pkg_cmd = Command::new("cargo");
    pkg_cmd.args(["package", "--locked"]).env("CARGO_TARGET_DIR", &pkg_target).current_dir(&root);
    if allow_dirty {
        pkg_cmd.arg("--allow-dirty");
    }
    run_status(&mut pkg_cmd, "cargo package")?;

    step("cargo-deny (advisories, licences, sources)");
    let has_deny = Command::new("cargo-deny")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if has_deny {
        run_status(
            Command::new("cargo").args(["deny", "check"]).current_dir(&root),
            "cargo deny check",
        )?;
    } else {
        println!("cargo-deny absent : ignoré en local (la CI l'exécute)");
    }

    println!("\nverify OK");
    Ok(())
}
