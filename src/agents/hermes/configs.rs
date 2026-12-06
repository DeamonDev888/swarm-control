//! Lecture des fichiers d'un profil Hermes.

use crate::agents::files::read_or_missing;
use crate::agents::paths::hermes_profile_dir;
use crate::agents::secrets::{mask_env, mask_settings, mask_yaml};

/// Les secrets du `.env`, `config.yaml`, `mcp.json` et les jetons de `auth.json` sont masqués.
pub fn read(name: &str) -> Vec<(String, String)> {
    let dir = hermes_profile_dir(name);
    let mut files = vec![
        ("settings.json".into(), mask_yaml(&read_or_missing(&dir.join("config.yaml")))),
        ("prompt.md".into(), read_or_missing(&dir.join("SOUL.md"))),
        (".mcp.json".into(), mask_settings(&read_or_missing(&dir.join("mcp.json")))),
        (".env".into(), mask_env(&read_or_missing(&dir.join(".env")))),
    ];
    let auth_path = dir.join("auth.json");
    if auth_path.is_file() {
        files.push(("auth.json".into(), super::auth::mask_auth_json(&read_or_missing(&auth_path))));
    }
    files
}
