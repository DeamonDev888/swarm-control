use crate::agents::autoclaw::auth;
use crate::agents::autoclaw::settings;
use crate::agents::files::read_or_missing;
use crate::agents::paths::{autoclaw_prompt_path, autoclaw_settings_path};
use crate::agents::secrets::mask_settings;
use std::path::Path;

/// Fichiers de l'agent : persona, définition, et état de connexion du moteur (aucun secret).
pub fn read(ws: &Path, name: &str) -> Vec<(String, String)> {
    let files = settings::files(ws, name);
    vec![
        ("prompt.md".into(), read_or_missing(&autoclaw_prompt_path(ws, name))),
        (
            "settings.json".into(),
            mask_settings(&read_or_missing(&autoclaw_settings_path(ws, name))),
        ),
        ("engine.json".into(), auth::status(&files.data_dir).to_json().to_string()),
    ]
}
