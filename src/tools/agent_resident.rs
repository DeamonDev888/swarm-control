//! Outil `agent_resident` : `start` / `stop` / `list` de la résidence des agents.
//!
//! Un agent résident est chargé dans une instance avec son propre serveur MCP (annoncé sous
//! `swarm-<agent>`), une file de demandes et un fil de travail ; un seul process héberge un
//! agent à la fois.

use super::errors::{invalid, opt_runner};
use super::schema::{config_opt, name_schema, runner_opt};
use crate::{agents, config, owners, residents};
use litemcp::prelude::*;
use litemcp::zod;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::Path;

const DESCRIPTION: &str = "Résidence des agents. start : rend l'agent RÉSIDENT (chargé en mémoire, serveur MCP \
    propre annoncé sous swarm-<agent>, file de demandes, fil de travail) et rend son URL ; ses outils \
    sont ask, status, stop, history, logs, config, session, reload et memory_*. stop : arrête l'agent \
    (tour en cours tué, file vidée, serveur fermé) ; il reste défini sur disque et sa session est \
    conservée. list : les agents actuellement résidents (instance et URL). Un seul process héberge \
    un agent à la fois.";

#[derive(Deserialize)]
struct Args {
    action: String,
    name: Option<String>,
    runner: Option<String>,
    config: Option<String>,
}

pub fn register(builder: ServerBuilder) -> ServerBuilder {
    let schema = zod::object()
        .field("action", zod::enumeration(&["start", "stop", "list"]))
        .opt("name", name_schema("Agent (obligatoire pour start et stop)"))
        .opt("runner", runner_opt())
        .opt("config", config_opt())
        .strict();
    builder
        .tool_parse("agent_resident", DESCRIPTION, schema, handle)
        .annotate("agent_resident", ToolAnnotations::new().title("Résidence des agents"))
}

fn handle(a: Args) -> ToolResult {
    let ws = config::workspace_for(a.config.as_deref());
    let runner = opt_runner(&a.runner)?;
    match a.action.as_str() {
        "list" => Ok(list(&ws)),
        "start" => {
            let name = required(&a, "start")?;
            let runner = agents::resolve(&ws, name, runner).map_err(ToolError::invalid_input)?;
            let info =
                residents::start(&ws, runner, name, None).map_err(ToolError::invalid_input)?;
            Ok(info.to_json())
        }
        "stop" => {
            let name = required(&a, "stop")?;
            let info = residents::stop(&ws, name, runner).map_err(ToolError::invalid_input)?;
            Ok(json!({ "stopped": info.to_json() }))
        }
        other => Err(invalid(format!("action inconnue '{other}' (start | stop | list)"))),
    }
}

/// `name` est obligatoire pour `start` et `stop`.
fn required<'a>(a: &'a Args, action: &str) -> Result<&'a str, ToolError> {
    a.name.as_deref().ok_or_else(|| invalid(format!("{action} exige name")))
}

/// Agents du workspace hébergés par une instance vivante.
fn list(ws: &Path) -> Value {
    let residents: Vec<Value> = agents::list(ws)
        .iter()
        .filter_map(|info| {
            let host = owners::host_of(ws, info.runner.as_str(), &info.name)?;
            Some(json!({
                "name": info.name,
                "runner": info.runner.as_str(),
                "class": agents::class_of(ws, &info.name, info.runner),
                "instance": host.instance,
                "url": host.url,
            }))
        })
        .collect();
    json!({ "count": residents.len(), "residents": residents })
}
