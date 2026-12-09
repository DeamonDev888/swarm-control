//! Outil `agent_config` : `get` (lecture, secrets masqués) et `set` (modification) d'un agent.

use super::errors::{invalid, opt_runner};
use super::schema::{config_opt, name_schema, runner_opt, str_array};
use crate::agents::{self, Updates};
use crate::config;
use litemcp::prelude::*;
use litemcp::zod;
use serde::Deserialize;
use serde_json::{Map, Value, json};

const DESCRIPTION: &str = "Configuration d'un agent. get : lit ses fichiers (prompt, settings, MCP, env — secrets \
    masqués). set : modifie model, class, mcpServers, env (clé→valeur), prompt — ou réécrit un fichier \
    entier (file: prompt.md | settings.json | .mcp.json | skill.md, avec content).";

const FILES: &[&str] = &["prompt.md", "settings.json", ".mcp.json", "skill.md"];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Args {
    action: String,
    name: String,
    runner: Option<String>,
    model: Option<String>,
    provider: Option<String>,
    class: Option<String>,
    auth_mode: Option<String>,
    mcp_servers: Option<Vec<String>>,
    env: Option<Map<String, Value>>,
    prompt: Option<String>,
    mode: Option<String>,
    file: Option<String>,
    content: Option<String>,
    config: Option<String>,
}

impl Args {
    /// Premier champ de modification présent (interdit avec `get`).
    fn set_field(&self) -> Option<&'static str> {
        [
            ("model", self.model.is_some()),
            ("provider", self.provider.is_some()),
            ("class", self.class.is_some()),
            ("authMode", self.auth_mode.is_some()),
            ("mcpServers", self.mcp_servers.is_some()),
            ("env", self.env.is_some()),
            ("prompt", self.prompt.is_some()),
            ("mode", self.mode.is_some()),
            ("file", self.file.is_some()),
            ("content", self.content.is_some()),
        ]
        .into_iter()
        .find_map(|(name, present)| present.then_some(name))
    }
}

pub fn register(builder: ServerBuilder) -> ServerBuilder {
    let schema = zod::object()
        .field("action", zod::enumeration(&["get", "set"]))
        .field("name", name_schema("Agent"))
        .opt("runner", runner_opt())
        .opt("model", zod::describe("set : nouveau modèle", zod::string().min(1)))
        .opt(
            "provider",
            zod::describe(
                "Hermes (set) : provider d'inférence (ex. anthropic, openrouter, nous, openai-codex, zai, deepseek)",
                zod::string().min(1),
            ),
        )
        .opt(
            "class",
            zod::describe(
                "set : classe / logo de l'agent (chaîne vide ou \"auto\" pour effacer)",
                zod::string(),
            ),
        )
        .opt(
            "authMode",
            zod::describe(
                "Claude : mode d'authentification (auto, account ou token)",
                zod::enumeration(&["auto", "account", "token"]),
            ),
        )
        .opt("mcpServers", str_array("set : serveurs MCP (noms de .mcp.json)"))
        .opt(
            "env",
            zod::describe("set : variables d'environnement à écrire", zod::record(zod::string())),
        )
        .opt("prompt", zod::describe("set : nouveau prompt système", zod::string().min(1)))
        .opt(
            "mode",
            zod::describe(
                "AutoClaw (yolo, build, edit, plan, guarded), Antigravity (accept-edits, auto, plan) ou OpenCode (nom d'agent OpenCode, ex. build, plan)",
                zod::enumeration(&["yolo", "build", "edit", "plan", "guarded", "accept-edits", "auto"]),
            ),
        )
        .opt(
            "file",
            zod::describe("set : fichier à réécrire (avec content)", zod::enumeration(FILES)),
        )
        .opt(
            "content",
            zod::describe("set : contenu complet du fichier (avec file)", zod::string()),
        )
        .opt("config", config_opt())
        .strict();
    builder
        .tool_parse("agent_config", DESCRIPTION, schema, handle)
        .annotate("agent_config", ToolAnnotations::new().title("Configurer un agent"))
}

fn handle(a: Args) -> ToolResult {
    // `.env` du workspace relu à chaud (simple comparaison de dates) : un identifiant
    // ajouté pendant que l'instance tourne est vu sans redémarrage.
    config::reload_env();
    match a.action.as_str() {
        "get" => get(a),
        "set" => set(a),
        other => Err(invalid(format!("action inconnue '{other}' (get | set)"))),
    }
}

fn get(a: Args) -> ToolResult {
    if let Some(field) = a.set_field() {
        return Err(invalid(format!("get ne modifie rien : `{field}` n'a de sens qu'avec set")));
    }
    let ws = config::workspace_for(a.config.as_deref());
    let files = agents::get_configs(&ws, &a.name, opt_runner(&a.runner)?)
        .map_err(ToolError::invalid_input)?;
    let map: Map<String, Value> = files.into_iter().map(|(k, v)| (k, json!(v))).collect();
    Ok(json!({ "name": a.name, "files": map }))
}

fn set(a: Args) -> ToolResult {
    let ws = config::workspace_for(a.config.as_deref());
    let file = match (a.file, a.content) {
        (Some(f), Some(c)) => Some((f, c)),
        (None, None) => None,
        _ => return Err(invalid("file et content vont ensemble")),
    };
    let up = Updates {
        model: a.model,
        mcp_servers: a.mcp_servers,
        env: a.env,
        prompt: a.prompt,
        mode: a.mode,
        class: a.class,
        auth_mode: a.auth_mode,
        provider: a.provider,
        file,
    };
    let changes = agents::update(&ws, &a.name, opt_runner(&a.runner)?, &up)
        .map_err(ToolError::invalid_input)?;
    Ok(json!({ "agent": a.name, "changes": changes }))
}

#[cfg(test)]
mod tests {
    use super::{Args, handle};
    use serde_json::{Value, json};

    fn args(extra: Value) -> Args {
        let mut base = json!({"action": "get", "name": "alice"});
        for (k, v) in extra.as_object().unwrap() {
            base[k] = v.clone();
        }
        serde_json::from_value(base).unwrap()
    }

    #[test]
    fn set_field_repere_chaque_champ_de_modification() {
        assert_eq!(args(json!({})).set_field(), None);
        for (champ, valeur) in [
            ("model", json!("m")),
            ("provider", json!("openrouter")),
            ("class", json!("coder")),
            ("authMode", json!("account")),
            ("mcpServers", json!(["a"])),
            ("env", json!({"K": "v"})),
            ("prompt", json!("p")),
            ("file", json!("prompt.md")),
            ("content", json!("c")),
        ] {
            assert_eq!(args(json!({ champ: valeur })).set_field(), Some(champ), "{champ}");
        }
    }

    #[test]
    fn get_refuse_un_champ_de_modification_en_le_nommant() {
        let err = handle(args(json!({"model": "x"}))).unwrap_err().message;
        assert!(err.contains("get ne modifie rien") && err.contains("model"), "{err}");
    }

    #[test]
    fn une_action_inconnue_est_refusee() {
        let err = handle(args(json!({"action": "delete"}))).unwrap_err().message;
        assert!(err.contains("action inconnue 'delete'") && err.contains("get | set"), "{err}");
    }

    #[test]
    fn set_exige_file_et_content_ensemble() {
        let dir = std::env::temp_dir().join(format!("swarm-agentcfg-{}", std::process::id()));
        let config = dir.display().to_string();
        for extra in [json!({"file": "prompt.md"}), json!({"content": "x"})] {
            let mut a = args(extra);
            a.action = "set".into();
            a.config = Some(config.clone());
            let err = handle(a).unwrap_err().message;
            assert!(err.contains("file et content vont ensemble"), "{err}");
        }
    }

    #[test]
    fn get_d_un_agent_inconnu_est_une_erreur_claire() {
        let dir =
            std::env::temp_dir().join(format!("swarm-agentcfg-inconnu-{}", std::process::id()));
        let mut a = args(json!({"name": "ut-fantome-config"}));
        a.config = Some(dir.display().to_string());
        let err = handle(a).unwrap_err().message;
        assert!(err.contains("introuvable"), "{err}");
    }
}
