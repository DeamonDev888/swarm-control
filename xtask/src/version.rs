//! Affiche la version du paquet (section `[package]` de `Cargo.toml`).

use crate::util::repo_root;
use std::fs;
use std::path::Path;

pub fn read_manifest_version(root: &Path) -> Result<String, String> {
    let path = root.join("Cargo.toml");
    let content = fs::read_to_string(&path)
        .map_err(|e| format!("lecture impossible de {} : {e}", path.display()))?;
    parse_package_version(&content)
        .ok_or_else(|| "champ `version` introuvable dans la section [package] de Cargo.toml".into())
}

pub fn parse_package_version(cargo_toml: &str) -> Option<String> {
    let mut in_package = false;
    for line in cargo_toml.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_package = trimmed == "[package]";
            continue;
        }
        if in_package {
            if let Some(rest) = trimmed.strip_prefix("version") {
                let rest = rest.trim_start();
                if let Some(rest) = rest.strip_prefix('=') {
                    let val = rest.trim();
                    if let Some(inner) = val.strip_prefix('"').and_then(|s| s.split('"').next()) {
                        return Some(inner.to_string());
                    }
                }
            }
        }
    }
    None
}

pub fn run() -> Result<(), String> {
    let v = read_manifest_version(&repo_root())?;
    println!("{v}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_version_in_package_section_only() {
        let sample = r#"
[workspace]
members = [".", "xtask"]

[package]
name = "swarm-control"
version = "0.4.2"

[dependencies]
version = "9.9.9"
"#;
        assert_eq!(parse_package_version(sample).as_deref(), Some("0.4.2"));
    }
}
