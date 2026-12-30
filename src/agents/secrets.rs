//! Masquage des secrets avant affichage.

use serde_json::{Value, json};

/// Masque les valeurs d'un `.env` ; les noms de variables restent visibles.
pub fn mask_env(content: &str) -> String {
    content
        .lines()
        .map(|l| match l.split_once('=') {
            Some((k, v)) if !k.trim_start().starts_with('#') && !v.trim().is_empty() => {
                format!("{k}=***")
            }
            _ => l.to_string(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Masque jetons et clés d'un JSON (`settings.json`, `.mcp.json`) ; les références `$VAR` restent lisibles.
pub fn mask_settings(raw: &str) -> String {
    let Ok(mut v) = serde_json::from_str::<Value>(raw) else {
        return raw.to_string();
    };
    mask_json_value(&mut v, false);
    serde_json::to_string_pretty(&v).unwrap_or_else(|_| raw.to_string())
}

fn mask_json_value(v: &mut Value, force_mask: bool) {
    match v {
        Value::Object(map) => {
            for (k, val) in map.iter_mut() {
                let secret_key = force_mask || is_secret_name(k);
                if secret_key && is_literal(val) {
                    *val = json!("***");
                } else {
                    mask_json_value(val, secret_key);
                }
            }
        }
        Value::Array(items) => {
            for item in items.iter_mut() {
                if force_mask && is_literal(item) {
                    *item = json!("***");
                } else {
                    mask_json_value(item, force_mask);
                }
            }
        }
        _ => {}
    }
}

/// Masque les valeurs secrètes d'un fichier YAML (`config.yaml` Hermes) ; les références `$VAR` restent lisibles.
pub fn mask_yaml(raw: &str) -> String {
    // Retrait de la clé secrète dont la valeur tient sur les lignes suivantes, plus en
    // retrait qu'elle : bloc `|` / `>`, ou liste et table imbriquées.
    let mut hidden: Option<usize> = None;
    let mut out: Vec<String> = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim_start();
        let indent = line.len() - trimmed.len();
        if let Some(parent) = hidden {
            if trimmed.is_empty() {
                out.push(line.to_string());
                continue;
            }
            // YAML admet une liste au même retrait que sa clé.
            if indent > parent || (indent == parent && trimmed.starts_with("- ")) {
                out.push(mask_nested(line, indent));
                continue;
            }
            hidden = None;
        }
        let Some((left, right)) =
            (!trimmed.starts_with('#')).then(|| line.split_once(':')).flatten()
        else {
            out.push(line.to_string());
            continue;
        };
        let key =
            left.trim().trim_start_matches('-').trim().trim_matches(|c| c == '"' || c == '\'');
        if !is_secret_name(key) {
            out.push(line.to_string());
            continue;
        }
        let value = right.trim();
        if value.is_empty() || value.starts_with(['#', '|', '>']) {
            hidden = Some(indent);
            out.push(line.to_string());
            continue;
        }
        let unquoted = value.trim_matches(|c| c == '"' || c == '\'');
        if unquoted.is_empty() || unquoted.starts_with('$') {
            out.push(line.to_string());
        } else {
            out.push(format!("{left}: ***"));
        }
    }
    out.join("\n")
}

/// Une ligne sous une clé secrète : seule une référence `$VAR` reste lisible.
fn mask_nested(line: &str, indent: usize) -> String {
    let body = line[indent..].trim();
    let value = body.trim_start_matches("- ").trim_matches(|c| c == '"' || c == '\'');
    if value.starts_with('$') { line.to_string() } else { format!("{}***", &line[..indent]) }
}

fn is_secret_name(name: &str) -> bool {
    let upper = name.to_uppercase();
    [
        "TOKEN",
        "KEY",
        "SECRET",
        "PASSWORD",
        "PASSWD",
        "BEARER",
        "CREDENTIAL",
        "PRIVATE",
        "AUTHORIZATION",
    ]
    .iter()
    .any(|w| upper.contains(w))
        || upper == "AUTH"
        || upper.ends_with("_AUTH")
        || upper.ends_with("-AUTH")
}

fn is_literal(value: &Value) -> bool {
    value.as_str().is_some_and(|s| !s.is_empty() && !s.starts_with('$'))
}

#[cfg(test)]
mod tests {
    use super::{mask_env, mask_settings, mask_yaml};

    #[test]
    fn settings_secrets_are_masked_but_references_kept() {
        let masked = mask_settings(
            r#"{"env":{"ANTHROPIC_AUTH_TOKEN":"sk-real","ANTHROPIC_BASE_URL":"x","K":"$REF","SOME_KEY":"$REF"},"authMode":"account","mcpServers":{"s":{"headers":{"Authorization":"Bearer xyz","X-Ref":"${TOKEN}"}}}}"#,
        );
        assert!(!masked.contains("sk-real"));
        assert!(!masked.contains("Bearer xyz"));
        assert!(masked.contains("$REF"));
        assert!(masked.contains("${TOKEN}"));
        assert!(masked.contains("account"));
    }

    #[test]
    fn yaml_secrets_are_masked_preserving_refs() {
        let masked = mask_yaml("model: MiniMax-M4\napi_key: \"sk-secret\"\ntoken: ${MY_TOK}\n");
        assert!(masked.contains("model: MiniMax-M4"));
        assert!(masked.contains("api_key: ***"));
        assert!(!masked.contains("sk-secret"));
        assert!(masked.contains("token: ${MY_TOK}"));
    }

    #[test]
    fn yaml_secrets_on_several_lines_are_masked() {
        let masked = mask_yaml(
            "private_key: |\n  -----BEGIN\n\n  abcdef\nmodel: x\napi_keys:\n- sk-1\n- ${REF}\nnom: y\n",
        );
        for secret in ["BEGIN", "abcdef", "sk-1"] {
            assert!(!masked.contains(secret), "{masked}");
        }
        for clair in ["model: x", "${REF}", "nom: y"] {
            assert!(masked.contains(clair), "{masked}");
        }
    }

    #[test]
    fn env_values_are_masked() {
        assert_eq!(mask_env("A=secret\n# c\nB="), "A=***\n# c\nB=");
    }
}
