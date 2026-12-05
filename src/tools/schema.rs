//! Briques de schéma d'entrée partagées entre les outils.

use litemcp::zod::{self, Obj, Schema};

pub const RUNNERS: &[&str] = &["claude", "hermes", "antigravity", "arena", "autoclaw"];

pub fn name_schema(desc: &str) -> impl Schema + 'static {
    zod::describe(desc, zod::string().min(1).max(128))
}

pub fn runner_opt() -> impl Schema + 'static {
    zod::describe("Runner (si l'agent existe sur plusieurs runners)", zod::enumeration(RUNNERS))
}

pub fn config_opt() -> impl Schema + 'static {
    zod::describe("Racine du workspace (défaut: workspace global)", zod::string().min(1))
}

pub fn str_array(desc: &str) -> impl Schema + 'static {
    zod::describe(desc, zod::array(zod::string().min(1)))
}

/// Champs d'un run (`run_agent` seul, ou chaque entrée de `run_agent {tasks}`).
/// `required` : `runner` et `prompt` obligatoires (une tâche) ou facultatifs (appel de tête,
/// où `tasks` les remplace).
pub fn run_object(required: bool) -> Obj {
    let runner = zod::describe(
        "Runner : claude | hermes | antigravity | arena | autoclaw (natifs), opencode | kilo | gemini | qwen | cline | \
         openclaw | grokbot (génériques intégrés), ou nom défini dans <workspace>/runners/<nom>.json",
        zod::string().min(1),
    );
    let prompt = zod::describe("Instruction envoyée à l'agent", zod::string().min(1));
    let head = if required {
        zod::object().field("runner", runner).field("prompt", prompt)
    } else {
        zod::object().opt("runner", runner).opt("prompt", prompt)
    };
    head.opt(
        "agentName",
        name_schema(
            "Agent persistant (créé par create_agent). Sa session est reprise automatiquement. \
                 Sans agentName : agent éphémère — un tour, rien de sauvegardé.",
        ),
    )
    .opt("sessionId", zod::describe("Force la reprise d'une session précise", zod::string().min(1)))
    .opt(
        "autoResume",
        zod::describe("Reprendre la dernière session de l'agent (défaut: true)", zod::boolean()),
    )
    .opt("model", zod::describe("Modèle (override du modèle de l'agent)", zod::string().min(1)))
    .opt("provider", zod::describe("Provider Hermes (override)", zod::string().min(1)))
    .opt(
        "path",
        zod::describe("Répertoire de travail du run (défaut: workspace)", zod::string().min(1)),
    )
    .opt("config", config_opt())
}

#[cfg(test)]
mod tests {
    use super::{RUNNERS, config_opt, name_schema, run_object, runner_opt, str_array};
    use crate::peers::{self, CallError};
    use litemcp::prelude::ServerBuilder;
    use litemcp::zod::{self, Schema};
    use serde_json::{Value, json};
    use std::time::Duration;

    fn inspecter_schema<S: Schema + 'static>(schema: S, appels: &[Value]) -> (Value, Vec<bool>) {
        let token = crate::server::token();
        let builder =
            crate::server::guard(ServerBuilder::new("test-schema", "0.1.0"), token.as_deref())
                .tool_parse("probe", "probe", schema, |v: Value| Ok(v));
        let bound = builder.bind("127.0.0.1:0").unwrap();
        let addr = bound.local_addr().unwrap();
        let handle = bound.handle();
        let thread = std::thread::spawn(move || {
            let _ = bound.serve();
        });

        let url = format!("http://{addr}/mcp");
        let list = peers::list_tools(&url, Duration::from_secs(5)).unwrap();
        let input_schema = list["tools"][0]["inputSchema"].clone();
        let verdicts = appels
            .iter()
            .map(|arg| match peers::call_tool(&url, "probe", arg.clone(), Duration::from_secs(5)) {
                Ok(_) => true,
                Err(CallError::Tool(_)) => false,
                Err(autre) => panic!("erreur inattendue: {autre:?}"),
            })
            .collect();

        handle.shutdown();
        let _ = thread.join();
        (input_schema, verdicts)
    }

    #[test]
    fn runners_contient_les_cinq_runners_attendus() {
        assert_eq!(RUNNERS, ["claude", "hermes", "antigravity", "arena", "autoclaw"]);
    }

    #[test]
    fn briques_elementaires_exposent_contraintes_et_valident_les_entrees() {
        let obj = zod::object()
            .field("name", name_schema("Nom agent"))
            .opt("runner", runner_opt())
            .opt("config", config_opt())
            .opt("items", str_array("Liste"))
            .strict();

        let trop_long = "a".repeat(129);
        let appels = [
            json!({ "name": "alice" }),
            json!({ "name": "" }),
            json!({ "name": trop_long }),
            json!({ "name": "alice", "runner": "claude", "config": "/ws", "items": ["x"] }),
            json!({ "name": "alice", "runner": "inconnu" }),
            json!({ "name": "alice", "config": "" }),
            json!({ "name": "alice", "items": [""] }),
        ];
        let (schema, verdicts) = inspecter_schema(obj, &appels);
        assert_eq!(verdicts, [true, false, false, true, false, false, false]);

        let props = &schema["properties"];
        assert_eq!(props["name"]["description"], "Nom agent");
        assert_eq!(props["name"]["minLength"], 1);
        assert_eq!(props["name"]["maxLength"], 128);
        assert_eq!(
            props["runner"]["enum"],
            json!(["claude", "hermes", "antigravity", "arena", "autoclaw"])
        );
        assert_eq!(props["config"]["minLength"], 1);
        assert_eq!(props["items"]["type"], json!(["array", "null"]));
        assert_eq!(props["items"]["items"]["minLength"], 1);
    }

    #[test]
    fn run_object_required_exige_runner_et_prompt_et_rejette_tout_champ_inconnu() {
        let appels = [
            json!({ "runner": "claude", "prompt": "bonjour" }),
            json!({ "runner": "gemini", "prompt": "bonjour" }),
            json!({ "runner": "", "prompt": "bonjour" }),
            json!({ "runner": "claude" }),
            json!({ "prompt": "bonjour" }),
            json!({ "runner": "claude", "prompt": "bonjour", "extra": 1 }),
            json!({
                "runner": "hermes",
                "prompt": "go",
                "agentName": "bob",
                "sessionId": "s1",
                "autoResume": false,
                "model": "m",
                "provider": "p",
                "path": "/tmp",
                "config": "/ws"
            }),
        ];
        let (schema, verdicts) = inspecter_schema(run_object(true).strict(), &appels);
        assert_eq!(verdicts, [true, true, false, false, false, false, true]);

        let required: Vec<&str> =
            schema["required"].as_array().unwrap().iter().filter_map(|v| v.as_str()).collect();
        assert_eq!(required, ["runner", "prompt"]);
        for champ in [
            "runner",
            "prompt",
            "agentName",
            "sessionId",
            "autoResume",
            "model",
            "provider",
            "path",
            "config",
        ] {
            assert!(schema["properties"].get(champ).is_some(), "champ absent: {champ}");
        }
    }

    #[test]
    fn run_object_facultatif_accepte_un_objet_vide_et_type_les_options() {
        let appels = [
            json!({}),
            json!({ "autoResume": true, "model": "opus" }),
            json!({ "autoResume": "oui" }),
            json!({ "prompt": "" }),
        ];
        let (schema, verdicts) = inspecter_schema(run_object(false).strict(), &appels);
        assert_eq!(verdicts, [true, true, false, false]);
        let required_len = schema.get("required").and_then(|v| v.as_array()).map_or(0, Vec::len);
        assert_eq!(required_len, 0);
    }
}
