//! Création d'un agent autoclaw : définition + persona + moteur isolé (dossier de données
//! et secret), puis **adoption** du profil AutoClaw du même nom — existant, son compte et
//! ses données sont conservés tels quels ; absent, le dossier est créé, prêt pour le
//! premier lancement de sa fenêtre.

use super::{engine, profile, settings};
use crate::agents::paths::autoclaw_profile_dir;
use crate::agents::{CreateArgs, Created};
use crate::config;
use std::path::Path;

pub fn create(ws: &Path, args: &CreateArgs) -> Result<Created, String> {
    profile::validate_profile_name(args.name)?;
    let files = settings::files(ws, args.name);
    std::fs::create_dir_all(autoclaw_profile_dir(ws, args.name)).map_err(|e| e.to_string())?;
    std::fs::write(&files.prompt, args.prompt).map_err(|e| e.to_string())?;
    let definition =
        settings::definition(ws, args.name, args.model, args.provider, settings::DEFAULT_MODE);
    crate::store::write_json_atomic(&files.settings, &definition).map_err(|e| e.to_string())?;
    engine::engine().prepare_storage(&files.data_dir, &files.secret)?;
    settings::apply_model(ws, args.name, args.model, args.provider)?;

    let dir = profile::dir(&profile::root(), &config::home_dir(), args.name);
    let adopted = dir.is_dir();
    if !adopted {
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let mut warnings = Vec::new();
    warnings.push(if adopted {
        format!("Profil AutoClaw '{}' adopté ({}).", args.name, dir.display())
    } else {
        format!(
            "Profil AutoClaw '{}' créé ({}). Connecte-toi dans sa fenêtre : autoclaw_profile {{action:\"launch\"}}.",
            args.name,
            dir.display()
        )
    });
    if args.model.is_some() {
        warnings.push(
            "Modèle noté pour le moteur headless (identifiant du catalogue zcode, ex. GLM-5.3) ; la fenêtre \
             AutoClaw garde son propre choix de modèle."
                .into(),
        );
    }
    warnings.push(format!(
        "Tours headless : auth login --runner autoclaw --agent {} (connexion zai ou bigmodel, propre à l'agent).",
        args.name
    ));
    if args.copy_env_from.is_some() || args.clone_from.is_some() || args.auth_mode.is_some() {
        warnings.push(
            "copyEnvFrom, cloneFrom et authMode ne s'appliquent pas à un agent autoclaw.".into(),
        );
    }
    Ok(Created { prompt_path: files.prompt, config_path: files.settings, warnings })
}

#[cfg(test)]
mod tests {
    use super::create;
    use crate::agents::autoclaw::{auth, settings};
    use crate::agents::{CreateArgs, Runner, autoclaw_prompt_path, autoclaw_settings_path};
    use std::path::PathBuf;

    fn ws() -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("swarm-autoclaw-create-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn args<'a>(name: &'a str, model: Option<&'a str>) -> CreateArgs<'a> {
        CreateArgs {
            name,
            prompt: "Tu esveille.",
            runner: Runner::Autoclaw,
            model,
            copy_env_from: None,
            auth_mode: None,
            clone_from: None,
            provider: None,
        }
    }

    #[test]
    fn un_agent_cree_porte_sa_definition_son_moteur_et_sa_selection() {
        let ws = ws();
        // Un nom de moins de 2 caractères n'est pas un nom de profil AutoClaw.
        assert!(create(&ws, &args("x", None)).is_err());
        let created = create(&ws, &args("veille", Some("GLM-5.3"))).unwrap();
        assert_eq!(created.prompt_path, autoclaw_prompt_path(&ws, "veille"));
        assert_eq!(created.config_path, autoclaw_settings_path(&ws, "veille"));
        assert!(
            created.warnings.iter().any(|w| w.contains("Profil AutoClaw 'veille'")),
            "{:?}",
            created.warnings
        );
        let doc = crate::store::read_json(&autoclaw_settings_path(&ws, "veille")).unwrap();
        assert_eq!(
            (doc["runner"].as_str(), doc["profile"].as_str(), doc["model"].as_str()),
            (Some("autoclaw"), Some("veille"), Some("GLM-5.3"))
        );
        let files = settings::files(&ws, "veille");
        assert!(files.secret.is_file(), "secret du magasin créé");
        assert_eq!(
            settings::read_selection(&files.data_dir).map(|s| s.model_id),
            Some("GLM-5.3".into())
        );
        assert!(
            !auth::status(&files.data_dir).logged_in,
            "aucune connexion tant que login n'a pas été fait"
        );
        let _ = std::fs::remove_dir_all(&ws);
    }
}
