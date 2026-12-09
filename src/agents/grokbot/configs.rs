//! Lecture des fichiers d'un agent Grokbot.

use crate::agents::files::read_or_missing;
use crate::agents::paths::{
    grokbot_mcp_path, grokbot_prompt_path, grokbot_settings_path, grokbot_skill_path,
};
use crate::agents::secrets::mask_settings;
use std::path::Path;

pub fn read(ws: &Path, name: &str) -> Vec<(String, String)> {
    let mut out = vec![
        ("prompt.md".into(), read_or_missing(&grokbot_prompt_path(ws, name))),
        ("settings.json".into(), mask_settings(&read_or_missing(&grokbot_settings_path(ws, name)))),
    ];
    let skill = grokbot_skill_path(ws, name);
    if skill.is_file() {
        out.push(("skill.md".into(), read_or_missing(&skill)));
    }
    let mcp = grokbot_mcp_path(ws, name);
    if mcp.is_file() {
        out.push((".mcp.json".into(), mask_settings(&read_or_missing(&mcp))));
    }
    out
}
