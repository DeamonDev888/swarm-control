//! Outil `list_agents` : liste les agents et leur état.

use super::errors::invalid;
use super::schema::{config_opt, runner_opt};
use crate::agents::{self, AgentInfo, grokbot_models, opencode_models, templates};
use crate::registry::{self, Status};
use crate::{config, owners, sessions};
use litemcp::prelude::*;
use litemcp::zod;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::Path;

const DESCRIPTION: &str = "Liste les agents (Claude, Hermes, Antigravity, AutoClaw, OpenCode et Grokbot) avec leur état de session, leur run en cours, leur classe (logo) et, s'ils sont résidents, l'instance et l'URL qui les héberge. details:true ajoute modèle, MCP, \
    taille du prompt. templates:true liste à la place les modèles d'agents (intégrés et surcharges de <workspace>/templates/) : nom, description, classe, variables requises, serveurs MCP attendus et défauts ; create_agent {template} les instancie. \
    models:true liste le catalogue des modèles LLM d'un harnais (ex. runner:\"opencode\" ou \"grokbot\", free:true pour les modèles gratuits).";

#[derive(Deserialize)]
struct Args {
    #[serde(default)]
    details: bool,
    #[serde(default)]
    templates: bool,
    #[serde(default)]
    models: bool,
    runner: Option<String>,
    provider: Option<String>,
    #[serde(default)]
    free: bool,
    #[serde(default)]
    refresh: bool,
    config: Option<String>,
}

pub fn register(builder: ServerBuilder) -> ServerBuilder {
    let schema = zod::object()
        .opt("details", zod::boolean())
        .opt(
            "templates",
            zod::describe("Lister les modèles d'agents au lieu des agents", zod::boolean()),
        )
        .opt(
            "models",
            zod::describe(
                "Lister les modèles LLM disponibles (ex. runner:\"opencode\" ou \"grokbot\")",
                zod::boolean(),
            ),
        )
        .opt("runner", runner_opt())
        .opt(
            "provider",
            zod::describe("Filtre provider pour models:true (ex. opencode)", zod::string().min(1)),
        )
        .opt(
            "free",
            zod::describe(
                "Avec models:true : ne garder que les modèles gratuits (coût 0)",
                zod::boolean(),
            ),
        )
        .opt(
            "refresh",
            zod::describe("Avec models:true : rafraîchir le cache des modèles", zod::boolean()),
        )
        .opt("config", config_opt())
        .strict();
    builder
        .tool_parse("list_agents", DESCRIPTION, schema, handle)
        .annotate("list_agents", ToolAnnotations::new().title("Lister les agents").read_only(true))
}

fn handle(a: Args) -> ToolResult {
    let ws = config::workspace_for(a.config.as_deref());
    if a.models {
        if a.templates || a.details {
            return Err(invalid("models ne se combine pas avec templates ni details"));
        }
        let target = a.runner.as_deref().unwrap_or("opencode");
        return match target {
            "opencode" => {
                let query = opencode_models::ModelsQuery {
                    provider: a.provider.as_deref(),
                    free_only: a.free,
                    refresh: a.refresh,
                };
                opencode_models::list_json(&query).map_err(invalid)
            }
            "grokbot" => {
                let query = grokbot_models::ModelsQuery { free_only: a.free, refresh: a.refresh };
                grokbot_models::list_json(&query).map_err(invalid)
            }
            "autoclaw" => crate::agents::autoclaw::harness::models(None).map_err(invalid),
            other => Err(invalid(format!(
                "models:true n'est supporté que pour runner:\"opencode\", \"grokbot\" ou \"autoclaw\" (reçu '{other}')"
            ))),
        };
    }
    if a.templates {
        if a.details {
            return Err(invalid("templates et details s'excluent : details décrit des agents"));
        }
        let items: Vec<Value> =
            templates::list(&ws).iter().map(templates::TemplateInfo::to_json).collect();
        return Ok(json!({ "count": items.len(), "templates": items }));
    }
    let items: Vec<Value> = agents::list(&ws).iter().map(|i| describe(&ws, i, a.details)).collect();
    Ok(json!({ "count": items.len(), "agents": items }))
}

fn describe(ws: &Path, info: &AgentInfo, details: bool) -> Value {
    let runner = info.runner.as_str();
    let session = sessions::get(ws, runner, &info.name);
    let running = registry::find(&info.name, Some(runner))
        .is_some_and(|r| r.snapshot().status == Status::Running);
    let mut v = json!({
        "name": info.name,
        "runner": runner,
        // Classe affichable posée par le modèle à la création (MCP Control : logo) —
        // lue dans la définition, jamais déduite du nom (TODO §4.1).
        "class": agents::class_of(ws, &info.name, info.runner),
        "hasSession": session.is_some(),
        "running": running,
    });
    if let Some(host) = owners::host_of(ws, runner, &info.name) {
        v["resident"] = json!({ "instance": host.instance, "url": host.url });
    }
    let exe = agents::executable::path(ws, &info.name);
    if exe.is_file() {
        v["compiled"] = json!(true);
        v["executable"] = json!(exe.display().to_string());
    }
    if details {
        v["model"] = json!(info.model);
        v["mcpServers"] = json!(info.mcp_servers);
        v["promptBytes"] = json!(info.prompt_bytes);
        v["sessionId"] = json!(session);
        if info.missing_config {
            v["warning"] = json!("configuration incomplète");
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::{Args, handle};

    fn ws(tag: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("swarm-listagents-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn args(details: bool, templates: bool, ws: &std::path::Path) -> Args {
        Args {
            details,
            templates,
            models: false,
            runner: None,
            provider: None,
            free: false,
            refresh: false,
            config: Some(ws.display().to_string()),
        }
    }

    #[test]
    fn un_workspace_vide_ne_liste_aucun_agent_claude_ni_antigravity() {
        let ws = ws("vide");
        let out = handle(args(false, false, &ws)).unwrap();
        // Les profils Hermes vivent hors du workspace (`HERMES_HOME`) : on ne les compte pas.
        let du_workspace =
            out["agents"].as_array().unwrap().iter().filter(|a| a["runner"] != "hermes").count();
        assert_eq!(du_workspace, 0, "{out}");
        assert_eq!(out["count"], out["agents"].as_array().unwrap().len());
        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn templates_rend_les_douze_modeles_integres_et_non_les_agents() {
        let ws = ws("modeles");
        let out = handle(args(false, true, &ws)).unwrap();
        assert!(out.get("agents").is_none(), "{out}");
        let noms: Vec<&str> = out["templates"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        for attendu in [
            "browser",
            "coder",
            "coordinator",
            "custom",
            "discord",
            "explorer",
            "google",
            "monitor",
            "trading",
            "verifier",
            "whatsapp",
            "x",
        ] {
            assert!(noms.contains(&attendu), "{attendu} absent de {noms:?}");
        }
        assert_eq!(out["count"], noms.len());
        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn un_modele_du_workspace_apparait_avec_les_modeles_integres() {
        let ws = ws("surcharge");
        let dir = ws.join("templates");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("maison.json"),
            r#"{"name":"maison","class":"custom","description":"modèle maison","persona":"Tu es maison."}"#,
        )
        .unwrap();
        let out = handle(args(false, true, &ws)).unwrap();
        let noms: Vec<&str> = out["templates"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert!(noms.contains(&"maison") && noms.contains(&"discord"), "{noms:?}");
        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn templates_et_details_s_excluent() {
        let ws = ws("exclusion");
        let err = handle(args(true, true, &ws)).unwrap_err().message;
        assert!(err.contains("templates et details s'excluent"), "{err}");
        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn agent_compile_expose_compiled_et_executable() {
        let ws = ws("compiled");
        let prompt = crate::agents::claude_prompt_path(&ws, "alpha");
        let settings = crate::agents::claude_settings_path(&ws, "alpha");
        std::fs::create_dir_all(prompt.parent().unwrap()).unwrap();
        std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
        std::fs::write(&prompt, "Tu es alpha.").unwrap();
        std::fs::write(&settings, r#"{"model":"sonnet"}"#).unwrap();
        let exe = crate::agents::executable::path(&ws, "alpha");
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, b"bin").unwrap();

        let out = handle(args(false, false, &ws)).unwrap();
        let alpha = out["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["name"] == "alpha")
            .expect("agent alpha listé");
        assert_eq!(alpha["compiled"], true);
        assert_eq!(alpha["executable"].as_str().unwrap(), exe.display().to_string());
        let _ = std::fs::remove_dir_all(&ws);
    }
}
