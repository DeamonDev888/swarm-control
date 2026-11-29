//! Outil `delete_agent` : supprime un agent et sa session.

use super::errors::opt_runner;
use super::schema::{config_opt, name_schema, runner_opt};
use crate::agents;
use crate::config;
use litemcp::prelude::*;
use litemcp::zod;
use serde::Deserialize;
use serde_json::json;

const DESCRIPTION: &str = "Supprime un agent (fichiers, profil Hermes) et sa session sauvegardée. Refusé s'il \
    a un run en cours.";

#[derive(Deserialize)]
struct Args {
    name: String,
    runner: Option<String>,
    config: Option<String>,
}

pub fn register(builder: ServerBuilder) -> ServerBuilder {
    let schema = zod::object()
        .field("name", name_schema("Agent"))
        .opt("runner", runner_opt())
        .opt("config", config_opt())
        .strict();
    builder.tool_parse("delete_agent", DESCRIPTION, schema, handle).annotate(
        "delete_agent",
        ToolAnnotations::new().title("Supprimer un agent").destructive(true),
    )
}

fn handle(a: Args) -> ToolResult {
    let ws = config::workspace_for(a.config.as_deref());
    let deleted =
        agents::delete(&ws, &a.name, opt_runner(&a.runner)?).map_err(ToolError::invalid_input)?;
    let mut out = json!({ "deleted": a.name, "files": deleted.files });
    if !deleted.errors.is_empty() {
        out["errors"] = json!(deleted.errors);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::{Args, handle, register};
    use crate::agents::{claude_prompt_path, claude_settings_path, executable};
    use crate::{peers, registry, sessions};
    use litemcp::prelude::{ErrorCode, ServerBuilder};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::Duration;

    static SEQ: AtomicU32 = AtomicU32::new(0);

    struct TempWs(PathBuf);

    impl TempWs {
        fn new(tag: &str) -> Self {
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir()
                .join(format!("swarm-deltool-{tag}-{}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            TempWs(dir)
        }
    }

    impl Drop for TempWs {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn nom(prefix: &str) -> String {
        format!("ut-del-{prefix}-{}-{}", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed))
    }

    fn creer_agent_claude(ws: &Path, name: &str) {
        for path in [claude_settings_path(ws, name), claude_prompt_path(ws, name)] {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "{}").unwrap();
        }
    }

    fn args(name: &str, runner: Option<&str>, ws: &Path) -> Args {
        Args {
            name: name.into(),
            runner: runner.map(String::from),
            config: Some(ws.display().to_string()),
        }
    }

    #[test]
    fn register_declare_delete_agent_comme_outil_destructif() {
        let token = crate::server::token();
        let builder =
            crate::server::guard(ServerBuilder::new("test-del", "0.1.0"), token.as_deref());
        let bound = register(builder).bind("127.0.0.1:0").unwrap();
        let addr = bound.local_addr().unwrap();
        let srv_handle = bound.handle();
        let thread = std::thread::spawn(move || {
            let _ = bound.serve();
        });

        let list =
            peers::list_tools(&format!("http://{addr}/mcp"), Duration::from_secs(5)).unwrap();
        srv_handle.shutdown();
        let _ = thread.join();

        let outil = list["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == "delete_agent")
            .expect("delete_agent enregistré");
        assert_eq!(outil["inputSchema"]["required"], serde_json::json!(["name"]));
        assert_eq!(outil["annotations"]["destructiveHint"], true);
    }

    #[test]
    fn supprimer_un_agent_inconnu_ou_un_runner_inconnu_echoue_proprement() {
        let ws = TempWs::new("inconnu");
        let err = handle(args(&nom("absent"), None, &ws.0)).unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidInput);
        assert!(err.message.contains("introuvable"), "{}", err.message);

        let err_runner = handle(args("alice", Some("gpt"), &ws.0)).unwrap_err();
        assert_eq!(err_runner.code, ErrorCode::InvalidInput);
        assert!(err_runner.message.contains("runner inconnu"), "{}", err_runner.message);
    }

    #[test]
    fn la_suppression_reussie_retourne_files_sans_champ_errors() {
        let ws = TempWs::new("ok");
        let name = nom("ok");
        creer_agent_claude(&ws.0, &name);
        sessions::save(&ws.0, "claude", &name, "sess-del").unwrap();
        let exe = executable::path(&ws.0, &name);
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, b"exe").unwrap();

        let out = handle(args(&name, Some("claude"), &ws.0)).unwrap();
        assert_eq!(out["deleted"], name);
        assert!(out.get("errors").is_none(), "aucune erreur attendue: {out}");
        let files = out["files"].as_array().unwrap();
        assert!(!files.is_empty());
        assert!(!claude_settings_path(&ws.0, &name).exists());
        assert!(!exe.exists());
        assert_eq!(sessions::get(&ws.0, "claude", &name), None);
    }

    #[test]
    fn un_agent_avec_un_run_actif_est_refuse() {
        let ws = TempWs::new("busy");
        let name = nom("busy");
        creer_agent_claude(&ws.0, &name);
        let run = registry::begin("claude", Some(&name), &ws.0).unwrap();

        let err = handle(args(&name, Some("claude"), &ws.0)).unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidInput);
        assert!(err.message.contains("run en cours"), "{}", err.message);
        assert!(claude_settings_path(&ws.0, &name).exists());

        run.finish(registry::Status::Done, Some(0), registry::Outcome::default());
    }

    #[test]
    fn une_erreur_partielle_de_suppression_remonte_dans_errors() {
        let ws = TempWs::new("partiel");
        let name = nom("partiel");
        creer_agent_claude(&ws.0, &name);
        // Un dossier à la place du fichier unit fait échouer `remove_file`.
        let unit = executable::service_path(&ws.0, &name);
        std::fs::create_dir_all(&unit).unwrap();

        let out = handle(args(&name, Some("claude"), &ws.0)).unwrap();
        assert_eq!(out["deleted"], name);
        let errors = out["errors"].as_array().expect("errors renseigné");
        assert!(!errors.is_empty());
        assert!(errors[0].as_str().unwrap().contains(&name));
    }
}
