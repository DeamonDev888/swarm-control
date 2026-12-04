//! Création d'un agent arena : profil swarm-control, puis identité AgentArena
//! (`arena swarm add`). Un échec côté arena annule le profil : rien n'est à moitié créé.

use super::cli;
use crate::agents::files::io;
use crate::agents::paths::{arena_profile_dir, arena_prompt_path, arena_settings_path};
use crate::agents::{CreateArgs, Created};
use crate::store::write_json_atomic;
use serde_json::{Value, json};
use std::path::Path;

pub fn create(ws: &Path, args: &CreateArgs) -> Result<Created, String> {
    let prompt_path = arena_prompt_path(ws, args.name);
    let config_path = arena_settings_path(ws, args.name);
    std::fs::create_dir_all(arena_profile_dir(ws, args.name)).map_err(io)?;
    std::fs::write(&prompt_path, args.prompt).map_err(io)?;

    let persona = prompt_path.display().to_string();
    let mut cli_args = vec!["add", args.name, "--persona-file", persona.as_str()];
    if let Some(m) = args.model {
        cli_args.extend(["--model", m]);
    }
    if let Some(p) = args.provider {
        cli_args.extend(["--provider", p]);
    }
    let added = match cli::run_json(&cli_args) {
        Ok(v) => v,
        Err(e) => {
            let _ = std::fs::remove_dir_all(arena_profile_dir(ws, args.name));
            return Err(e);
        }
    };

    let mut settings = json!({
        "agent": args.name,
        "runner": "arena",
        "class": "trading",
        "arena": {
            "publicKeyHex": added.get("publicKeyHex"),
            "privateKeyEnv": added.get("privateKeyEnv"),
            "config": added.get("config"),
            "persona": added.get("persona"),
        },
    });
    if let Some(m) = args.model {
        settings["model"] = json!(m);
    }
    if let Some(p) = args.provider {
        settings["provider"] = json!(p);
    }
    write_json_atomic(&config_path, &settings).map_err(io)?;

    let mut warnings = Vec::new();
    if let Some(note) = added.get("note").and_then(Value::as_str) {
        if added.get("created").and_then(Value::as_bool) == Some(true) {
            warnings.push(note.to_string());
        }
    }
    Ok(Created { prompt_path, config_path, warnings })
}
