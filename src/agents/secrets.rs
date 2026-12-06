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
    raw.lines()
        .map(|line| {
            let trimmed = line.trim_start();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                return line.to_string();
            }
            let Some((left, right)) = line.split_once(':') else {
                return line.to_string();
            };
            let key =
                left.trim().trim_start_matches('-').trim().trim_matches(|c| c == '"' || c == '\'');
            if !is_secret_name(key) {
                return line.to_string();
            }
            let val_trimmed = right.trim();
            if val_trimmed.is_empty()
                || val_trimmed.starts_with('#')
                || val_trimmed.starts_with('|')
                || val_trimmed.starts_with('>')
            {
                return line.to_string();
            }
            let unquoted = val_trimmed.trim_matches(|c| c == '"' || c == '\'');
            if unquoted.is_empty() || unquoted.starts_with('$') {
                return line.to_string();
            }
            format!("{left}: ***")
        })
        .collect::<Vec<_>>()
        .join("\n")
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
    fn env_values_are_masked() {
        assert_eq!(mask_env("A=secret\n# c\nB="), "A=***\n# c\nB=");
    }
}
