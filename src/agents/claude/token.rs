//! Jeton Anthropic et détection d'identifiants Claude.

use crate::config;

/// `ANTHROPIC_AUTH_TOKEN`, sinon le premier `ANTHROPIC_AUTH_TOKEN_<N>`.
pub fn anthropic_token() -> Option<String> {
    anthropic_token_pair().map(|(_, val)| val)
}

/// `ANTHROPIC_API_KEY` non vide, si posée.
pub fn anthropic_api_key() -> Option<String> {
    non_empty_var("ANTHROPIC_API_KEY")
}

/// `CLAUDE_CODE_OAUTH_TOKEN` non vide, si posé.
pub fn claude_oauth_token() -> Option<String> {
    non_empty_var("CLAUDE_CODE_OAUTH_TOKEN")
}

/// Nom de la première variable d'identifiant Claude non vide présente, sans exposer sa valeur.
pub fn detected_token_var() -> Option<String> {
    if let Some((name, _)) = anthropic_token_pair() {
        return Some(name);
    }
    for key in ["ANTHROPIC_API_KEY", "CLAUDE_CODE_OAUTH_TOKEN"] {
        if non_empty_var(key).is_some() {
            return Some(key.into());
        }
    }
    None
}

fn non_empty_var(name: &str) -> Option<String> {
    config::var(name).filter(|s| !s.trim().is_empty())
}

fn anthropic_token_pair() -> Option<(String, String)> {
    if let Some(t) = non_empty_var("ANTHROPIC_AUTH_TOKEN") {
        return Some(("ANTHROPIC_AUTH_TOKEN".into(), t));
    }
    let mut keys: Vec<String> = std::env::vars()
        .map(|(k, _)| k)
        .chain(config::dotenv_keys())
        .filter(|k| is_numbered_token(k))
        .collect();
    keys.sort();
    keys.dedup();
    keys.into_iter().find_map(|k| non_empty_var(&k).map(|val| (k, val)))
}

fn is_numbered_token(key: &str) -> bool {
    key.strip_prefix("ANTHROPIC_AUTH_TOKEN_")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::is_numbered_token;

    #[test]
    fn numbered_tokens() {
        assert!(is_numbered_token("ANTHROPIC_AUTH_TOKEN_2"));
        assert!(!is_numbered_token("ANTHROPIC_AUTH_TOKEN_"));
        assert!(!is_numbered_token("ANTHROPIC_AUTH_TOKEN_FALLBACK"));
    }
}
