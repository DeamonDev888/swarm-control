//! Outil `list_agents` : liste les agents et leur état.

use super::errors::invalid;
use super::schema::config_opt;
use crate::agents::{self, AgentInfo, templates};
use crate::registry::{self, Status};
use crate::{config, owners, sessions};
use litemcp::prelude::*;
use litemcp::zod;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::Path;

const DESCRIPTION: &str = "Liste les agents (Claude, Hermes et Antigravity) avec leur état de session, leur run en cours, leur classe (logo) et, s'ils sont résidents, l'instance et l'URL qui les héberge. details:true ajoute modèle, MCP, \
    taille du prompt. templates:true liste à la place les modèles d'agents (intégrés et surcharges de <workspace>/templates/) : nom, description, classe, variables requises, serveurs MCP attendus et défauts ; create_agent {template} les instancie.";

#[derive(Deserialize)]
struct Args {
    #[serde(default)]
    details: bool,
    #[serde(default)]
    templates: bool,
    config: Option<String>,
}

pub fn register(builder: ServerBuilder) -> ServerBuilder {
    let schema = zod::object()
        .opt("details", zod::boolean())
        .opt(
            "templates",
            zod::describe("Lister les modèles d'agents au lieu des agents", zod::boolean()),
        )
        .opt("config", config_opt())
        .strict();
    builder
        .tool_parse("list_agents", DESCRIPTION, schema, handle)
        .annotate("list_agents", ToolAnnotations::new().title("Lister les agents").read_only(true))
}

fn handle(a: Args) -> ToolResult {
    let ws = config::workspace_for(a.config.as_deref());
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
