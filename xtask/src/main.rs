mod check_encoding;
mod measure;
mod publish;
mod release;
mod release_check;
mod smoke;
mod util;
mod verify;
mod version;

use std::env;
use std::process::ExitCode;

fn print_help() {
    println!(
        "Outillage 100 % Rust de swarm-control (cargo xtask <commande>)\n\n\
         Commandes :\n  \
           check-encoding [fichiers...]   Vérifie l'absence de double encodage UTF-8\n  \
           version                        Affiche la version de Cargo.toml\n  \
           release-check [X.Y.Z]          Vérifie Cargo.toml ↔ Cargo.lock ↔ CHANGELOG.md\n  \
           verify [--allow-dirty]         Gate qualité complet (encodage, fmt, clippy, tests, doc, package, deny)\n  \
           release X.Y.Z                  Prépare une release locale (bump, CHANGELOG, verify, commit, tag)\n  \
           publish X.Y.Z [--dry-run]      Publication crates.io idempotente\n  \
           smoke [--no-build]             Smoke release automatisé (44 contrôles)\n  \
           measure [--json] [--load]      Mesures taille, mémoire et charge"
    );
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some(cmd) = args.first().map(String::as_str) else {
        print_help();
        return ExitCode::SUCCESS;
    };
    let rest = &args[1..];

    let result = match cmd {
        "check-encoding" => check_encoding::run(rest),
        "version" => version::run(),
        "release-check" => release_check::run(rest),
        "verify" => verify::run(rest),
        "release" => release::run(rest),
        "publish" => publish::run(rest),
        "smoke" => smoke::run(rest),
        "measure" => measure::run(rest),
        "-h" | "--help" | "help" => {
            print_help();
            Ok(())
        }
        other => {
            eprintln!("ERREUR: commande xtask inconnue : {other}");
            print_help();
            return ExitCode::from(2);
        }
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("ERREUR: {err}");
            ExitCode::FAILURE
        }
    }
}
