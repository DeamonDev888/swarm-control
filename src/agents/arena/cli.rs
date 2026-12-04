//! Appels courts au binaire `arena` (`swarm add` / `swarm remove`).

use crate::{binaries, config, process};
use serde_json::Value;
use std::process::Command;

/// Commande `arena swarm …` avec l'environnement du workspace (`.env` : `ARENA_CONFIG`,
/// `ARENA_ENV_FILE`, identifiants de la base…).
pub fn command(args: &[&str]) -> Command {
    let mut cmd = process::command(&binaries::arena_binary());
    cmd.arg("swarm").args(args);
    for (k, v) in &config::get().dotenv() {
        cmd.env(k, v);
    }
    if let Some(cfg) = config::var("ARENA_CONFIG") {
        cmd.env("ARENA_CONFIG", cfg);
    }
    if let Some(env_file) = config::var("ARENA_ENV_FILE") {
        cmd.env("ARENA_ENV_FILE", env_file);
    }
    cmd
}

/// Lance `arena swarm <args>` et renvoie le JSON de sa dernière ligne de sortie.
pub fn run_json(args: &[&str]) -> Result<Value, String> {
    let bin = binaries::arena_binary();
    let out = command(args).output().map_err(|e| {
        format!(
            "SPAWN_ERROR: {e} (binaire: {}). Définis ARENA_BIN si `arena` est ailleurs.",
            bin.display()
        )
    })?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let tail: String = stderr
            .trim()
            .lines()
            .rev()
            .take(6)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join("\n");
        return Err(format!("arena swarm {} a échoué ({}): {tail}", args.join(" "), out.status));
    }
    last_json_line(&stdout)
        .ok_or_else(|| format!("arena swarm {} : sortie JSON absente", args.first().unwrap_or(&"")))
}

/// Dernière ligne JSON (objet) d'une sortie ; les journaux éventuels la précèdent.
pub fn last_json_line(text: &str) -> Option<Value> {
    text.lines()
        .rev()
        .map(str::trim)
        .filter(|l| l.starts_with('{'))
        .find_map(|l| serde_json::from_str::<Value>(l).ok())
}

#[cfg(test)]
mod tests {
    use super::last_json_line;
    use serde_json::json;

    #[test]
    fn la_derniere_ligne_json_gagne_sur_les_journaux() {
        let out = "INFO x\n{\"a\":1}\nWARN y\n{\"result\":\"ok\"}\n\n";
        assert_eq!(last_json_line(out), Some(json!({"result": "ok"})));
        assert_eq!(last_json_line("rien"), None);
    }
}
