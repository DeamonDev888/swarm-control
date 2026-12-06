//! Création d'un profil Hermes (via le CLI) et de son `SOUL.md`.

use super::cli;
use super::credentials::has_credentials_with_shared;
use super::mcp::set_hermes_mcp;
use super::provider::detect_provider;
use crate::agents::files::io;
use crate::agents::lookup::hermes_profile_exists;
use crate::agents::mcp::mcp_server_names;
use crate::agents::name::validate_hermes_name;
use crate::agents::paths::hermes_profile_dir;
use crate::agents::{CreateArgs, Created};
use std::path::Path;

const DEFAULT_MODEL: &str = "MiniMax-M4";

pub fn create(ws: &Path, args: &CreateArgs) -> Result<Created, String> {
    validate_hermes_name(args.name)?;
    check_clone_source(args.clone_from)?;

    create_profile(args)?;
    let dir = hermes_profile_dir(args.name);
    if !dir.is_dir() {
        return Err(format!(
            "Profil Hermes introuvable après création ({}). HERMES_HOME pointe-t-il au bon endroit ?",
            dir.display()
        ));
    }

    // Sans cloneFrom, pose les défauts (MiniMax-M4). Avec cloneFrom, ne réécrit model.default /
    // model.provider que s'ils sont explicitement demandés (préserve la config du profil cloné).
    let effective_provider: String = if args.clone_from.is_some() {
        if let Some(m) = args.model {
            cli::run(&["-p", args.name, "config", "set", "model.default", m])?;
        }
        let explicit_or_derived = args
            .provider
            .map(str::to_string)
            .or_else(|| args.model.map(|m| detect_provider(m).to_string()));
        if let Some(p) = &explicit_or_derived {
            cli::run(&["-p", args.name, "config", "set", "model.provider", p])?;
            p.clone()
        } else {
            let yaml = std::fs::read_to_string(dir.join("config.yaml")).unwrap_or_default();
            super::yaml::yaml_provider(&yaml)
                .or_else(|| super::yaml::yaml_model(&yaml).map(|m| detect_provider(&m).to_string()))
                .unwrap_or_else(|| detect_provider(DEFAULT_MODEL).to_string())
        }
    } else {
        let model = args.model.unwrap_or(DEFAULT_MODEL);
        let provider = args.provider.unwrap_or_else(|| detect_provider(model));
        // Ordre important : `model.default` puis `model.provider` (provider en dernier).
        cli::run(&["-p", args.name, "config", "set", "model.default", model])?;
        cli::run(&["-p", args.name, "config", "set", "model.provider", provider])?;
        provider.to_string()
    };

    let soul = dir.join("SOUL.md");
    std::fs::write(&soul, args.prompt).map_err(io)?;
    let servers = mcp_server_names(ws);
    if !servers.is_empty() {
        let _ = set_hermes_mcp(ws, &dir, &servers);
    }
    Ok(Created {
        prompt_path: soul,
        config_path: dir.join("config.yaml"),
        warnings: credential_warnings(
            &dir,
            &crate::config::native_hermes_home(),
            &effective_provider,
            args.name,
        ),
    })
}

fn check_clone_source(clone_from: Option<&str>) -> Result<(), String> {
    let Some(src) = clone_from else { return Ok(()) };
    validate_hermes_name(src)?;
    if hermes_profile_exists(src) {
        Ok(())
    } else {
        Err(format!("cloneFrom: le profil Hermes '{src}' n'existe pas."))
    }
}

/// `hermes profile create`, avec `--clone-from` si demandé ; « déjà existant » toléré.
fn create_profile(args: &CreateArgs) -> Result<(), String> {
    let description = format!("swarm-control agent: {}", args.name);
    let mut cmd: Vec<&str> =
        vec!["profile", "create", args.name, "--no-alias", "--description", &description];
    if let Some(src) = args.clone_from {
        cmd.extend(["--clone-from", src]);
    }
    match cli::run(&cmd) {
        Err(e) if !e.contains("already exists") => {
            Err(format!("hermes profile create a échoué: {e}"))
        }
        _ => Ok(()),
    }
}

fn credential_warnings(dir: &Path, hermes_home: &Path, provider: &str, name: &str) -> Vec<String> {
    if has_credentials_with_shared(dir, hermes_home, provider) {
        return Vec::new();
    }
    vec![format!(
        "Aucune credential détectée pour le provider '{provider}' dans ce profil ni dans le home \
         Hermes (les credentials Hermes peuvent être PAR PROFIL ou partagées depuis le profil \
         par défaut) : les runs échoueront avec « No usable credentials found ». Ajoute-en une : \
         `swarm-control hermes --agent {name} login {provider}` (ou `hermes -p {name} auth add {provider}` \
         / `swarm-control auth login --runner hermes --provider {provider}`), ou recrée l'agent avec \
         cloneFrom:<profil qui a déjà ses clés>."
    )]
}

#[cfg(test)]
mod tests {
    use super::{check_clone_source, create, credential_warnings};
    use crate::agents::lookup::hermes_profile_exists;
    use crate::agents::{CreateArgs, Runner};
    use crate::store::write_json_atomic;
    use serde_json::json;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    static SEQ: AtomicU32 = AtomicU32::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir()
                .join(format!("swarm-hermes-create-{tag}-{}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn credential_warnings_detecte_absence_et_reconnait_auth_ou_env() {
        let dir = TempDir::new("creds");
        let home = TempDir::new("creds-home");

        // Dossier vide : avertissement actionnable.
        let warn = credential_warnings(&dir.0, &home.0, "anthropic", "alice");
        assert_eq!(warn.len(), 1);
        assert!(warn[0].contains("anthropic"), "{}", warn[0]);
        assert!(warn[0].contains("hermes -p alice auth add anthropic"), "{}", warn[0]);
        assert!(
            warn[0].contains("swarm-control hermes --agent alice login anthropic"),
            "{}",
            warn[0]
        );
        assert!(warn[0].contains("cloneFrom"), "{}", warn[0]);

        // Pool vide ou autre provider : toujours un avertissement.
        write_json_atomic(
            &dir.0.join("auth.json"),
            &json!({
                "credential_pool": {"anthropic": []},
                "providers": {"openai-api": {"mode": "api_key"}},
            }),
        )
        .unwrap();
        assert_eq!(credential_warnings(&dir.0, &home.0, "anthropic", "alice").len(), 1);

        // Pool non vide pour le provider attendu : aucun avertissement.
        write_json_atomic(
            &dir.0.join("auth.json"),
            &json!({"credential_pool": {"anthropic": [{"label": "p1"}]}}),
        )
        .unwrap();
        assert!(credential_warnings(&dir.0, &home.0, "anthropic", "alice").is_empty());

        // Entrée `providers.<provider>` seule : aucun avertissement.
        write_json_atomic(
            &dir.0.join("auth.json"),
            &json!({"providers": {"zai": {"mode": "api_key"}}}),
        )
        .unwrap();
        assert!(credential_warnings(&dir.0, &home.0, "zai", "alice").is_empty());

        // `.env` commenté seul ne compte pas ; une entrée active valide le profil.
        let _ = std::fs::remove_file(dir.0.join("auth.json"));
        std::fs::write(dir.0.join(".env"), "# commentaire\n\n").unwrap();
        assert_eq!(credential_warnings(&dir.0, &home.0, "zai", "alice").len(), 1);
        std::fs::write(dir.0.join(".env"), "# commentaire\nZAI_KEY=valeur\n").unwrap();
        assert!(credential_warnings(&dir.0, &home.0, "zai", "alice").is_empty());

        // Credential partagée dans le home par défaut : lève l'avertissement du profil vide.
        let _ = std::fs::remove_file(dir.0.join(".env"));
        assert_eq!(credential_warnings(&dir.0, &home.0, "anthropic", "alice").len(), 1);
        write_json_atomic(
            &home.0.join("auth.json"),
            &json!({"credential_pool": {"anthropic": [{"label": "shared"}]}}),
        )
        .unwrap();
        assert!(credential_warnings(&dir.0, &home.0, "anthropic", "alice").is_empty());
    }

    #[test]
    fn check_clone_source_valide_le_nom_et_l_existence() {
        assert!(check_clone_source(None).is_ok());

        for invalide in ["Hera", "_bot", "-bot", "../x", ""] {
            let err = check_clone_source(Some(invalide)).unwrap_err();
            assert!(err.starts_with("Nom de profil Hermes invalide"), "{invalide} : {err}");
        }

        let absent = format!("ut-hermes-absent-{}", std::process::id());
        if !hermes_profile_exists(&absent) {
            let err = check_clone_source(Some(&absent)).unwrap_err();
            assert!(err.contains("cloneFrom") && err.contains(&absent), "{err}");
            assert!(err.contains("n'existe pas"), "{err}");
        }
    }

    #[test]
    fn create_valide_nom_et_clone_from_avant_le_cli() {
        let ws = TempDir::new("create");
        let err_nom = create(
            &ws.0,
            &CreateArgs {
                name: "Majuscule",
                prompt: "p",
                runner: Runner::Hermes,
                model: None,
                copy_env_from: None,
                auth_mode: None,
                clone_from: None,
                provider: None,
            },
        )
        .err()
        .expect("nom refusé");
        assert!(err_nom.starts_with("Nom de profil Hermes invalide"), "{err_nom}");

        let err_clone = create(
            &ws.0,
            &CreateArgs {
                name: "valide",
                prompt: "p",
                runner: Runner::Hermes,
                model: None,
                copy_env_from: None,
                auth_mode: None,
                clone_from: Some("_invalide"),
                provider: None,
            },
        )
        .err()
        .expect("cloneFrom refusé");
        assert!(err_clone.starts_with("Nom de profil Hermes invalide"), "{err_clone}");

        if !crate::binaries::hermes_binary().is_file() {
            let err_cli = create(
                &ws.0,
                &CreateArgs {
                    name: "valide",
                    prompt: "p",
                    runner: Runner::Hermes,
                    model: None,
                    copy_env_from: None,
                    auth_mode: None,
                    clone_from: None,
                    provider: None,
                },
            )
            .err()
            .expect("sans CLI hermes, échec de lancement attendu");
            assert!(err_cli.contains("hermes profile create a échoué:"), "{err_cli}");
        }
    }
}
