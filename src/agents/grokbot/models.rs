//! Catalogue des modèles Grokbot : interrogation CLI (`grokbot models`) avec repli intégré xAI.

use crate::{binaries, config, process};
use serde_json::{Value, json};

/// Un modèle utilisable avec Grokbot / xAI.
#[derive(Debug, Clone, PartialEq)]
pub struct GrokbotModel {
    pub id: String,
    pub provider: String,
    pub name: String,
    pub free: bool,
    pub context_limit: Option<u64>,
    pub output_limit: Option<u64>,
    pub reasoning: bool,
    pub vision: bool,
    pub toolcall: bool,
}

impl GrokbotModel {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "provider": self.provider,
            "name": self.name,
            "free": self.free,
            "contextLimit": self.context_limit,
            "outputLimit": self.output_limit,
            "reasoning": self.reasoning,
            "vision": self.vision,
            "toolcall": self.toolcall,
        })
    }
}

/// Options d'interrogation du catalogue Grokbot.
#[derive(Debug, Default, Clone)]
pub struct ModelsQuery {
    pub free_only: bool,
    pub refresh: bool,
}

/// Résultat d'interrogation du catalogue (source CLI ou catalogue intégré xAI).
pub struct Catalog {
    pub source: &'static str,
    pub models: Vec<GrokbotModel>,
}

/// Interroge `grokbot models --json` si le binaire existe, sinon retourne le catalogue xAI intégré.
pub fn list(query: &ModelsQuery) -> Result<Catalog, String> {
    let mut catalog = try_cli_models(query)
        .unwrap_or_else(|| Catalog { source: "builtin", models: builtin_models() });
    if query.free_only {
        catalog.models.retain(|m| m.free);
    }
    Ok(catalog)
}

/// Formate la réponse JSON standard utilisée par la CLI (`--json`) et le MCP (`list_agents`).
pub fn list_json(query: &ModelsQuery) -> Result<Value, String> {
    let catalog = list(query)?;
    let items: Vec<Value> = catalog.models.iter().map(GrokbotModel::to_json).collect();
    Ok(json!({
        "runner": "grokbot",
        "source": catalog.source,
        "count": items.len(),
        "freeOnly": query.free_only,
        "models": items,
    }))
}

fn try_cli_models(query: &ModelsQuery) -> Option<Catalog> {
    let bin = binaries::grokbot_binary();
    if !bin.is_file() {
        return None;
    }
    let mut cmd = process::command(&bin);
    cmd.arg("models").arg("--json");
    if query.refresh {
        cmd.arg("--refresh");
    }
    for (k, v) in &config::get().dotenv() {
        cmd.env(k, v);
    }
    cmd.env("SWARM_RUNNER", "grokbot");

    let output = cmd.output().ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed = parse_models_output(&stdout);
    if parsed.is_empty() { None } else { Some(Catalog { source: "cli", models: parsed }) }
}

/// Parse la sortie de `grokbot models --json` (tableau JSON, objet `{models|data}`, ou lignes texte).
pub fn parse_models_output(raw: &str) -> Vec<GrokbotModel> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
        let items = val
            .as_array()
            .or_else(|| val.get("models").and_then(Value::as_array))
            .or_else(|| val.get("data").and_then(Value::as_array));
        if let Some(arr) = items {
            let parsed: Vec<GrokbotModel> = arr.iter().filter_map(from_json).collect();
            if !parsed.is_empty() {
                return parsed;
            }
        }
    }
    // Repli : une ligne = un identifiant de modèle (ignore les en-têtes/commentaires).
    let mut out = Vec::new();
    for line in trimmed.lines() {
        let token = line.split_whitespace().next().unwrap_or("").trim();
        if token.is_empty()
            || token.starts_with('#')
            || token.starts_with('-')
            || token.contains('{')
            || token.contains('[')
            || token.eq_ignore_ascii_case("id")
            || token.eq_ignore_ascii_case("model")
        {
            continue;
        }
        if !out.iter().any(|m: &GrokbotModel| m.id == token) {
            out.push(from_id(token));
        }
    }
    out
}

fn from_json(v: &Value) -> Option<GrokbotModel> {
    if let Some(id) = v.as_str().map(str::trim).filter(|s| !s.is_empty()) {
        return Some(from_id(id));
    }
    let id = v
        .get("id")
        .or_else(|| v.get("model"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_string();
    let provider = v
        .get("provider")
        .or_else(|| v.get("owned_by"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("xai")
        .to_string();
    let name =
        v.get("name").and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or(&id).to_string();
    let cost_in = v.pointer("/cost/input").and_then(Value::as_f64);
    let cost_out = v.pointer("/cost/output").and_then(Value::as_f64);
    let free =
        v.get("free").and_then(Value::as_bool).unwrap_or_else(|| match (cost_in, cost_out) {
            (Some(i), Some(o)) => i == 0.0 && o == 0.0,
            _ => id.ends_with("-free") || id.ends_with(":free"),
        });
    let context_limit = v
        .get("contextLimit")
        .or_else(|| v.get("context_window"))
        .or_else(|| v.pointer("/limit/context"))
        .and_then(Value::as_u64);
    let output_limit = v
        .get("outputLimit")
        .or_else(|| v.get("max_output_tokens"))
        .or_else(|| v.pointer("/limit/output"))
        .and_then(Value::as_u64);
    let reasoning = v
        .get("reasoning")
        .or_else(|| v.pointer("/capabilities/reasoning"))
        .and_then(Value::as_bool)
        .unwrap_or_else(|| {
            id.contains("reasoning") || id.starts_with("grok-4") || id.contains("mini")
        });
    let vision = v
        .get("vision")
        .or_else(|| v.pointer("/capabilities/vision"))
        .and_then(Value::as_bool)
        .unwrap_or_else(|| id.contains("vision") || id.starts_with("grok-4"));
    let toolcall = v
        .get("toolcall")
        .or_else(|| v.pointer("/capabilities/toolcall"))
        .and_then(Value::as_bool)
        .unwrap_or(true);
    Some(GrokbotModel {
        id,
        provider,
        name,
        free,
        context_limit,
        output_limit,
        reasoning,
        vision,
        toolcall,
    })
}

fn from_id(id: &str) -> GrokbotModel {
    GrokbotModel {
        id: id.to_string(),
        provider: "xai".into(),
        name: id.to_string(),
        free: id.ends_with("-free") || id.ends_with(":free"),
        context_limit: None,
        output_limit: None,
        reasoning: id.contains("reasoning") || id.starts_with("grok-4") || id.contains("mini"),
        vision: id.contains("vision") || id.starts_with("grok-4"),
        toolcall: true,
    }
}

/// Catalogue intégré des modèles xAI Grok (utilisé quand `grokbot models` n'est pas disponible).
pub fn builtin_models() -> Vec<GrokbotModel> {
    vec![
        GrokbotModel {
            id: "grok-4".into(),
            provider: "xai".into(),
            name: "Grok 4".into(),
            free: false,
            context_limit: Some(256_000),
            output_limit: Some(64_000),
            reasoning: true,
            vision: true,
            toolcall: true,
        },
        GrokbotModel {
            id: "grok-4-fast-reasoning".into(),
            provider: "xai".into(),
            name: "Grok 4 Fast (Reasoning)".into(),
            free: false,
            context_limit: Some(2_000_000),
            output_limit: Some(64_000),
            reasoning: true,
            vision: true,
            toolcall: true,
        },
        GrokbotModel {
            id: "grok-4-fast-non-reasoning".into(),
            provider: "xai".into(),
            name: "Grok 4 Fast".into(),
            free: false,
            context_limit: Some(2_000_000),
            output_limit: Some(64_000),
            reasoning: false,
            vision: true,
            toolcall: true,
        },
        GrokbotModel {
            id: "grok-code-fast-1".into(),
            provider: "xai".into(),
            name: "Grok Code Fast 1".into(),
            free: false,
            context_limit: Some(256_000),
            output_limit: Some(64_000),
            reasoning: true,
            vision: false,
            toolcall: true,
        },
        GrokbotModel {
            id: "grok-3".into(),
            provider: "xai".into(),
            name: "Grok 3".into(),
            free: false,
            context_limit: Some(131_072),
            output_limit: Some(32_768),
            reasoning: false,
            vision: false,
            toolcall: true,
        },
        GrokbotModel {
            id: "grok-3-mini".into(),
            provider: "xai".into(),
            name: "Grok 3 Mini".into(),
            free: false,
            context_limit: Some(131_072),
            output_limit: Some(32_768),
            reasoning: true,
            vision: false,
            toolcall: true,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::{builtin_models, parse_models_output};

    #[test]
    fn parses_json_object_array_and_plain_lines() {
        let obj = r#"{"models":[
            {"id":"grok-4","name":"Grok 4","contextLimit":256000,"outputLimit":64000,"reasoning":true},
            {"id":"grok-4-free","cost":{"input":0,"output":0}}
        ]}"#;
        let models = parse_models_output(obj);
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].id, "grok-4");
        assert_eq!(models[0].context_limit, Some(256_000));
        assert!(!models[0].free);
        assert_eq!(models[1].id, "grok-4-free");
        assert!(models[1].free);

        let arr = r#"["grok-4","grok-3-mini"]"#;
        let ids: Vec<String> = parse_models_output(arr).into_iter().map(|m| m.id).collect();
        assert_eq!(ids, vec!["grok-4", "grok-3-mini"]);

        let plain = "# modèles\ngrok-4\ngrok-code-fast-1  (fast)\n";
        let plain_ids: Vec<String> = parse_models_output(plain).into_iter().map(|m| m.id).collect();
        assert_eq!(plain_ids, vec!["grok-4", "grok-code-fast-1"]);
    }

    #[test]
    fn builtin_catalog_is_non_empty_and_unique() {
        let list = builtin_models();
        assert!(list.len() >= 5);
        assert!(list.iter().any(|m| m.id == "grok-4"));
        assert!(list.iter().any(|m| m.id == "grok-code-fast-1"));
    }
}
