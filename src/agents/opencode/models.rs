//! Catalogue des modèles OpenCode via `opencode models --verbose [provider]`.

use crate::{binaries, config, process};
use serde_json::{Value, json};

/// Un modèle exposé par `opencode models --verbose`.
#[derive(Debug, Clone, PartialEq)]
pub struct OpencodeModel {
    pub id: String,
    pub provider: String,
    pub name: String,
    pub free: bool,
    pub cost_input: Option<f64>,
    pub cost_output: Option<f64>,
    pub context_limit: Option<u64>,
    pub output_limit: Option<u64>,
    pub reasoning: bool,
    pub toolcall: bool,
    pub variants: Vec<String>,
}

impl OpencodeModel {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "provider": self.provider,
            "name": self.name,
            "free": self.free,
            "cost": {
                "input": self.cost_input,
                "output": self.cost_output,
            },
            "contextLimit": self.context_limit,
            "outputLimit": self.output_limit,
            "reasoning": self.reasoning,
            "toolcall": self.toolcall,
            "variants": self.variants,
        })
    }
}

/// Options d'interrogation du catalogue OpenCode.
#[derive(Debug, Default, Clone)]
pub struct ModelsQuery<'a> {
    pub provider: Option<&'a str>,
    pub free_only: bool,
    pub refresh: bool,
}

/// Interroge `opencode models --verbose` et renvoie le catalogue filtré.
pub fn list(query: &ModelsQuery<'_>) -> Result<Vec<OpencodeModel>, String> {
    let bin = binaries::opencode_binary();
    let mut cmd = process::command(&bin);
    cmd.arg("models").arg("--verbose");
    if query.refresh {
        cmd.arg("--refresh");
    }
    if let Some(provider) = query.provider.map(str::trim).filter(|s| !s.is_empty()) {
        cmd.arg(provider);
    }
    for (k, v) in &config::get().dotenv() {
        cmd.env(k, v);
    }
    cmd.env("SWARM_RUNNER", "opencode");

    let output = cmd.output().map_err(|e| {
        format!(
            "impossible d'exécuter `{}` ({e}). Définis OPENCODE_BIN si `opencode` est ailleurs.",
            bin.display()
        )
    })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let detail = if !stderr.trim().is_empty() { stderr.trim() } else { stdout.trim() };
        return Err(format!("opencode models a échoué : {detail}"));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut models = parse_verbose_output(&stdout);
    if query.free_only {
        models.retain(|m| m.free);
    }
    Ok(models)
}

/// Formate la réponse JSON standard utilisée par la CLI (`--json`) et le MCP.
pub fn list_json(query: &ModelsQuery<'_>) -> Result<Value, String> {
    let models = list(query)?;
    let items: Vec<Value> = models.iter().map(OpencodeModel::to_json).collect();
    Ok(json!({
        "runner": "opencode",
        "count": items.len(),
        "freeOnly": query.free_only,
        "provider": query.provider,
        "models": items,
    }))
}

/// Parse la sortie de `opencode models --verbose` :
/// alternance d'une ligne `<provider>/<id>` et d'un bloc JSON multi-lignes `{ ... }`.
pub fn parse_verbose_output(raw: &str) -> Vec<OpencodeModel> {
    let mut out = Vec::new();
    let mut current_header: Option<String> = None;
    let mut buf = String::new();
    let mut depth: i32 = 0;
    let mut in_json = false;

    for line in raw.lines() {
        let trimmed = line.trim();
        if !in_json {
            if trimmed == "{" || trimmed.starts_with('{') {
                buf.clear();
                buf.push_str(line);
                buf.push('\n');
                depth = brace_delta(line);
                if depth <= 0 {
                    if let Ok(val) = serde_json::from_str::<Value>(&buf) {
                        if let Some(m) = from_json(current_header.as_deref(), &val) {
                            out.push(m);
                        }
                    }
                    current_header = None;
                    buf.clear();
                } else {
                    in_json = true;
                }
            } else if !trimmed.is_empty() && trimmed.contains('/') && !trimmed.contains(' ') {
                current_header = Some(trimmed.to_string());
            }
        } else {
            buf.push_str(line);
            buf.push('\n');
            depth += brace_delta(line);
            if depth <= 0 {
                in_json = false;
                if let Ok(val) = serde_json::from_str::<Value>(&buf) {
                    if let Some(m) = from_json(current_header.as_deref(), &val) {
                        out.push(m);
                    }
                }
                current_header = None;
                buf.clear();
            }
        }
    }
    out
}

fn brace_delta(line: &str) -> i32 {
    let mut delta = 0i32;
    let mut in_str = false;
    let mut escaped = false;
    for ch in line.chars() {
        if in_str {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_str = false;
            }
            continue;
        }
        match ch {
            '"' => in_str = true,
            '{' => delta += 1,
            '}' => delta -= 1,
            _ => {}
        }
    }
    delta
}

fn from_json(header: Option<&str>, v: &Value) -> Option<OpencodeModel> {
    let raw_id = v.get("id").and_then(Value::as_str).unwrap_or("");
    let provider = v
        .get("providerID")
        .and_then(Value::as_str)
        .map(String::from)
        .or_else(|| header.and_then(|h| h.split('/').next()).map(String::from))
        .unwrap_or_default();
    let full_id = match header {
        Some(h) if h.contains('/') => h.to_string(),
        _ if !provider.is_empty() && !raw_id.is_empty() => format!("{provider}/{raw_id}"),
        _ if !raw_id.is_empty() => raw_id.to_string(),
        _ => return None,
    };
    let name = v
        .get("name")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or(raw_id)
        .to_string();
    let cost_input = v.pointer("/cost/input").and_then(Value::as_f64);
    let cost_output = v.pointer("/cost/output").and_then(Value::as_f64);
    let free = match (cost_input, cost_output) {
        (Some(i), Some(o)) => i == 0.0 && o == 0.0,
        _ => full_id.ends_with("-free") || full_id.ends_with(":free"),
    };
    let context_limit = v.pointer("/limit/context").and_then(Value::as_u64);
    let output_limit = v.pointer("/limit/output").and_then(Value::as_u64);
    let reasoning = v.pointer("/capabilities/reasoning").and_then(Value::as_bool).unwrap_or(false);
    let toolcall = v.pointer("/capabilities/toolcall").and_then(Value::as_bool).unwrap_or(false);
    let mut variants: Vec<String> = v
        .get("variants")
        .and_then(Value::as_object)
        .map(|obj| obj.keys().cloned().collect())
        .unwrap_or_default();
    variants.sort();

    Some(OpencodeModel {
        id: full_id,
        provider,
        name,
        free,
        cost_input,
        cost_output,
        context_limit,
        output_limit,
        reasoning,
        toolcall,
        variants,
    })
}

#[cfg(test)]
mod tests {
    use super::parse_verbose_output;

    #[test]
    fn parses_free_and_paid_models_from_verbose_output() {
        let sample = r#"opencode/big-pickle
{
  "id": "big-pickle",
  "providerID": "opencode",
  "name": "Big Pickle",
  "cost": { "input": 0, "output": 0 },
  "limit": { "context": 200000, "output": 128000 },
  "capabilities": { "reasoning": true, "toolcall": true },
  "variants": { "high": {}, "low": {} }
}
anthropic/claude-sonnet-4-5
{
  "id": "claude-sonnet-4-5",
  "providerID": "anthropic",
  "name": "Claude Sonnet 4.5",
  "cost": { "input": 3.0, "output": 15.0 },
  "limit": { "context": 200000, "output": 64000 },
  "capabilities": { "reasoning": true, "toolcall": true },
  "variants": {}
}
"#;
        let models = parse_verbose_output(sample);
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].id, "opencode/big-pickle");
        assert!(models[0].free);
        assert_eq!(models[0].variants, vec!["high", "low"]);
        assert_eq!(models[1].id, "anthropic/claude-sonnet-4-5");
        assert!(!models[1].free);
        assert_eq!(models[1].cost_input, Some(3.0));
    }
}
