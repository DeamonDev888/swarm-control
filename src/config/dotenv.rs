//! Lecture des fichiers `.env`.

use std::collections::HashMap;
use std::path::Path;

/// Charge un `.env` : n'ajoute que les clés absentes de l'env système et de
/// la table (le premier fichier lu gagne, comme `dotenv` sans `override`).
pub fn load_into(path: &Path, into: &mut HashMap<String, String>) {
    let Ok(content) = std::fs::read_to_string(path) else {
        return;
    };
    for (key, value) in parse(&content) {
        if std::env::var_os(&key).is_none() && !into.contains_key(&key) {
            into.insert(key, value);
        }
    }
}

pub fn parse(content: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for raw in content.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line);
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if key.is_empty() || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            continue;
        }
        out.push((key.to_string(), unquote(value.trim()).to_string()));
    }
    out
}

fn unquote(value: &str) -> &str {
    // Valeur entre guillemets, éventuellement suivie d'un commentaire (`"a # b" # note`).
    let quoted = value.chars().next().filter(|c| matches!(c, '"' | '\'')).and_then(|quote| {
        let end = value.rfind(quote).filter(|end| *end > 0)?;
        let close =
            if value[end + 1..].trim().is_empty() { end } else { 1 + value[1..].find(quote)? };
        let rest = value[close + 1..].trim_start();
        (rest.is_empty() || rest.starts_with('#')).then(|| &value[1..close])
    });
    if let Some(inner) = quoted {
        inner
    } else if let Some(idx) = value.find(" #") {
        value[..idx].trim_end()
    } else {
        value
    }
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn parses_comments_quotes_and_export() {
        let parsed = parse(
            "# c\nA=1\nexport B=\"deux mots\"\nC='x' \nD=v # note\nbad line\nE=\"a # b\" # note\nF=\"x\"y\n",
        );
        assert_eq!(
            parsed,
            vec![
                ("A".into(), "1".into()),
                ("B".into(), "deux mots".into()),
                ("C".into(), "x".into()),
                ("D".into(), "v".into()),
                ("E".into(), "a # b".into()),
                ("F".into(), "\"x\"y".into()),
            ]
        );
    }
}
