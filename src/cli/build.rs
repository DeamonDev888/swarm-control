//! `swarm-control build <agent>` : régénère le crate depuis son `agent.json` (classe, version
//! de cette instance), puis recompile au premier plan le binaire dédié d'un agent (PLAN §4.8)
//! — à lancer pour changer de nom, de classe ou de version de swarm-control.
//!
//! Le journal de `cargo` s'affiche et reste dans `<ws>/logs/build-<agent>.log`. Sans
//! `cargo` : erreur claire avec le lien rustup, code 1.

use super::args::Options;
use crate::agents::{self, compile};
use std::path::Path;
use std::process::ExitCode;

/// Code de sortie quand `cargo` est absent (l'agent reste utilisable via l'instance).
pub const NO_CARGO: u8 = 1;

pub fn run(
    options: &Options,
    ws: &Path,
    agent: &str,
    offline: bool,
    path: Option<&Path>,
) -> Result<(), String> {
    let _ = options;
    agents::validate_name(agent).map_err(|e| format!("build {agent}: {e}"))?;
    let Some(cargo) = compile::cargo_path() else {
        return Err(compile::no_cargo_message());
    };
    eprintln!("compilation de '{agent}' avec {} (workspace {})", cargo.display(), ws.display());
    // Le crate d'abord : nom, classe et version sont gravés dans le binaire.
    let effective =
        compile::effective_agent_path(path, crate::config::var(compile::AGENT_PATH_VAR).as_deref())
            .map(compile::absolutize);
    if let Err(regen_err) = compile::regenerate_with_path(ws, agent, effective.as_deref()) {
        // Si le profil existe déjà dans le workspace mais n'a jamais été généré (`agent.json`
        // absent), on initialise automatiquement son crate (sans aucun secret) avant de compiler.
        if !init_from_existing_profile(ws, agent, effective.as_deref())? {
            return Err(regen_err);
        }
    }
    let outcome = compile::build(ws, agent, &compile::BuildOptions { offline })?;
    println!(
        "binaire : {} ({} ms) — journal : {}",
        outcome.binary.display(),
        outcome.elapsed_ms,
        outcome.log.display()
    );
    Ok(())
}

/// Si l'agent existe déjà dans le workspace (profil Claude, Hermes ou Antigravity) mais que
/// son dossier de compilation `build/agent.json` n'a jamais été généré, crée le crate depuis
/// le profil sur disque (sans jamais copier de secret). Rend `Ok(false)` si l'agent n'existe
/// pas dans le workspace.
fn init_from_existing_profile(
    ws: &Path,
    agent: &str,
    path_dependency: Option<&Path>,
) -> Result<bool, String> {
    if compile::build_dir(ws, agent).join("agent.json").is_file() {
        return Ok(false);
    }
    let Some(runner) = agents::peek_runner(ws, agent) else {
        return Ok(false);
    };
    let prompt_path = match runner {
        agents::Runner::Claude => agents::claude_prompt_path(ws, agent),
        agents::Runner::Hermes => agents::hermes_profile_dir(agent).join("SOUL.md"),
        agents::Runner::Antigravity => agents::antigravity_prompt_path(ws, agent),
        agents::Runner::Opencode => agents::opencode_prompt_path(ws, agent),
        agents::Runner::Grokbot => agents::grokbot_prompt_path(ws, agent),
        agents::Runner::Autoclaw => {
            return Err(format!(
                "compilation de '{agent}' impossible : le runner autoclaw ne supporte pas executable"
            ));
        }
    };
    let prompt = std::fs::read_to_string(&prompt_path)
        .unwrap_or_else(|_| format!("Tu es l'agent '{agent}' ({}).", runner.as_str()));
    let class = agents::class_of(ws, agent, runner).unwrap_or_else(|| "custom".into());
    let mut doc = serde_json::Map::new();
    doc.insert("name".into(), serde_json::Value::String(agent.into()));
    doc.insert("class".into(), serde_json::Value::String(class.clone()));
    doc.insert("runner".into(), serde_json::Value::String(runner.as_str().into()));
    doc.insert("prompt".into(), serde_json::Value::String(prompt));
    if runner == agents::Runner::Hermes {
        let cfg_yaml =
            std::fs::read_to_string(agents::hermes_profile_dir(agent).join("config.yaml"))
                .unwrap_or_default();
        if let Some(model) = agents::hermes_yaml_model(&cfg_yaml) {
            doc.insert("model".into(), serde_json::Value::String(model));
        }
    }
    compile::generate_with_path(
        ws,
        agent,
        &class,
        env!("CARGO_PKG_VERSION"),
        &serde_json::Value::Object(doc),
        path_dependency,
    )?;
    Ok(true)
}

/// Code de sortie de la commande : 1 sans `cargo` (erreur annoncée, pas un plantage),
/// code général sinon.
pub fn exit_code(error: &str) -> ExitCode {
    if error == compile::no_cargo_message() {
        return ExitCode::from(NO_CARGO);
    }
    ExitCode::FAILURE
}

#[cfg(test)]
mod tests {
    use super::{NO_CARGO, exit_code, run};
    use crate::agents::compile;
    use crate::cli::args::Options;
    use std::path::Path;
    use std::process::ExitCode;

    #[test]
    fn un_nom_invalide_est_refuse_avant_toute_compilation() {
        let err = run(&Options::default(), Path::new("ws"), "../x", false, None).unwrap_err();
        assert!(err.contains("Nom d'agent invalide"), "{err}");
    }

    #[test]
    fn sans_cargo_le_code_est_1_et_le_message_porte_rustup() {
        let message = crate::agents::compile::no_cargo_message();
        assert_eq!(exit_code(&message), ExitCode::from(NO_CARGO));
        assert_eq!(exit_code("autre erreur"), ExitCode::FAILURE);
        assert_eq!(NO_CARGO, 1);
        assert!(message.contains("https://rustup.rs"), "{message}");
    }

    /// Sans crate, `build` s'arrête à la régénération (`agent.json` absent) avant toute
    /// compilation : `cargo` est trouvé ici (`cargo test` pose `CARGO`), il n'est pas lancé.
    #[test]
    fn sans_crate_le_build_s_arrete_a_la_regeneration_avant_cargo() {
        let ws = std::env::temp_dir().join(format!("swarm-build-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&ws);
        std::fs::create_dir_all(&ws).unwrap();
        let err = run(&Options::default(), &ws, "alice", false, None).unwrap_err();
        assert!(
            err == compile::no_cargo_message()
                || (err.contains("'alice'") && err.contains("agent.json")),
            "{err}"
        );
        assert!(!ws.join("logs").exists(), "aucune compilation lancée");
        let _ = std::fs::remove_dir_all(&ws);
    }

    /// Avec `--path`, `build` régénère `Cargo.toml` en pointant sur le chemin absolu avant
    /// de passer la main à `cargo`.
    #[test]
    fn build_avec_path_regenere_cargo_toml_avec_dependance_locale() {
        let ws = std::env::temp_dir().join(format!("swarm-build-path-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&ws);
        let dir = compile::build_dir(&ws, "alice");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("agent.json"),
            r#"{"name":"alice","class":"custom","prompt":"Tu es Alice."}"#,
        )
        .unwrap();
        let rel = Path::new("local-swarm-inexistant");
        let err = run(&Options::default(), &ws, "alice", true, Some(rel)).unwrap_err();
        if compile::cargo_path().is_some() {
            let manifest = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
            let expected =
                compile::absolutize(rel.to_path_buf()).display().to_string().replace('\\', "\\\\");
            assert!(manifest.contains(&format!("path = \"{expected}\"")), "{manifest}");
            assert!(
                manifest.contains(&format!("version = \"={}\"", env!("CARGO_PKG_VERSION"))),
                "{manifest}"
            );
        } else {
            assert_eq!(err, compile::no_cargo_message());
        }
        let _ = std::fs::remove_dir_all(&ws);
    }
}
