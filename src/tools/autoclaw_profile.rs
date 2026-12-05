//! Outil `autoclaw_profile` : le harnais AutoClaw — profils, fenêtres, modèles, adoption.
//!
//! Un profil AutoClaw = un dossier de données = un compte ; un agent du runner `autoclaw`
//! est lié à un profil (même nom). `launch` ouvre la fenêtre du profil (`ZWORK_USER_DATA`),
//! `stop` la referme, `list`/`inspect` décrivent chaque profil (compte connecté, catalogue
//! de modèles de la fenêtre, instance), `adopt` crée l'agent d'un profil existant, `purge`
//! supprime définitivement un dossier de profil.

use super::errors::invalid;
use super::schema::config_opt;
use crate::agents::autoclaw::harness;
use crate::config;
use litemcp::prelude::*;
use litemcp::zod;
use serde::Deserialize;

const ACTIONS: &[&str] =
    &["list", "inspect", "launch", "stop", "adopt", "purge", "models", "doctor"];

const DESCRIPTION: &str = "Harnais AutoClaw : profils isolés (un profil = un dossier de données = un compte). list : \
    tous les profils avec compte connecté, catalogue de modèles de la fenêtre et instance (PID). inspect : un \
    profil en détail (taille, agent lié). launch : ouvre la fenêtre du profil (déjà ouverte → rien). stop : la \
    referme (force:true après la fermeture gracieuse). adopt : crée l'agent autoclaw lié à un profil existant \
    (run_agent {runner:\"autoclaw\"}). purge : supprime DÉFINITIVEMENT le dossier du profil (compte et données ; \
    refusé si ouvert ou lié). models : catalogue d'un profil, sinon de tous. doctor : installation, moteur zcode, \
    connexion du moteur.";

#[derive(Deserialize)]
struct Args {
    action: String,
    profile: Option<String>,
    #[serde(default)]
    force: bool,
    config: Option<String>,
}

pub fn register(builder: ServerBuilder) -> ServerBuilder {
    let schema = zod::object()
        .field("action", zod::describe("Action du harnais", zod::enumeration(ACTIONS)))
        .opt(
            "profile",
            zod::describe(
                "Nom du profil AutoClaw (obligatoire sauf list, models et doctor)",
                zod::string().min(2).max(40),
            ),
        )
        .opt(
            "force",
            zod::describe(
                "stop : arrêt forcé si la fenêtre ne se ferme pas (défaut: true)",
                zod::boolean(),
            ),
        )
        .opt("config", config_opt())
        .strict();
    builder.tool_parse("autoclaw_profile", DESCRIPTION, schema, handle).annotate(
        "autoclaw_profile",
        ToolAnnotations::new().title("Harnais AutoClaw : profils et fenêtres"),
    )
}

fn handle(a: Args) -> ToolResult {
    config::reload_env();
    let ws = config::workspace_for(a.config.as_deref());
    let name = a.profile.as_deref();
    let force = a.force || a.action != "stop";
    let out = match a.action.as_str() {
        "list" => harness::list(),
        "doctor" => harness::doctor(&ws),
        "models" => harness::models(name).map_err(ToolError::invalid_input)?,
        "inspect" => harness::inspect(&ws, required(name)?).map_err(ToolError::invalid_input)?,
        "launch" => harness::launch_profile(required(name)?).map_err(ToolError::invalid_input)?,
        "stop" => {
            harness::stop_profile(required(name)?, force).map_err(ToolError::invalid_input)?
        }
        "adopt" => harness::adopt(&ws, required(name)?, None).map_err(ToolError::invalid_input)?,
        "purge" => harness::purge(&ws, required(name)?).map_err(ToolError::invalid_input)?,
        other => {
            return Err(invalid(format!("action inconnue '{other}' ({})", ACTIONS.join(" | "))));
        }
    };
    Ok(out)
}

fn required(name: Option<&str>) -> Result<&str, ToolError> {
    name.ok_or_else(|| invalid("profile: nom du profil AutoClaw requis pour cette action"))
}

#[cfg(test)]
mod tests {
    use super::{Args, handle, register};
    use crate::peers;
    use litemcp::ToolError;
    use litemcp::prelude::{ErrorCode, ServerBuilder};
    use serde_json::json;
    use std::time::Duration;

    fn args(v: serde_json::Value) -> Args {
        let mut base = json!({ "action": "list" });
        for (k, val) in v.as_object().unwrap() {
            base[k] = val.clone();
        }
        serde_json::from_value(base).unwrap()
    }

    #[test]
    fn list_models_et_doctor_repondent_sans_profil() {
        for action in ["list", "models", "doctor"] {
            let out = handle(args(json!({ "action": action }))).unwrap();
            assert!(out["profilesRoot"].as_str().is_some(), "{action}: {out}");
            assert!(out.get("models").is_some(), "{action}: {out}");
        }
    }

    #[test]
    fn les_autres_actions_exigent_un_nom_de_profil_valide() {
        for action in ["inspect", "launch", "stop", "adopt", "purge"] {
            let err: ToolError = handle(args(json!({ "action": action }))).unwrap_err();
            assert_eq!(err.code, ErrorCode::InvalidInput);
            assert!(err.message.contains("profile:"), "{action}: {}", err.message);
            let err = handle(args(json!({ "action": action, "profile": "x y" }))).unwrap_err();
            assert!(
                err.message.contains("Nom de profil AutoClaw invalide"),
                "{action}: {}",
                err.message
            );
        }
        let err = handle(args(json!({ "action": "voler" }))).unwrap_err();
        assert!(err.message.contains("action inconnue"), "{}", err.message);
    }

    #[test]
    fn register_declare_le_harnais() {
        let token = crate::server::token();
        let builder =
            crate::server::guard(ServerBuilder::new("test-harnais", "0.1.0"), token.as_deref());
        let bound = register(builder).bind("127.0.0.1:0").unwrap();
        let addr = bound.local_addr().unwrap();
        let handle = bound.handle();
        let thread = std::thread::spawn(move || {
            let _ = bound.serve();
        });
        let list =
            peers::list_tools(&format!("http://{addr}/mcp"), Duration::from_secs(5)).unwrap();
        handle.shutdown();
        let _ = thread.join();
        let tool = &list["tools"][0];
        assert_eq!(tool["name"], "autoclaw_profile");
        assert_eq!(tool["inputSchema"]["required"], json!(["action"]));
        assert_eq!(tool["annotations"]["title"], "Harnais AutoClaw : profils et fenêtres");
    }
}
