//! Registre des agents sur disque.
//!
//! - `claude/` : `.claude/agents/<n>.md`, `settings_<n>.json`, `.mcp.<n>.json`
//! - `hermes/` : profils natifs `…/hermes/profiles/<n>/` pilotés par le CLI
//! - `antigravity/` : `.antigravity/agents/<n>.md`, `settings_<n>.json`
//! - `autoclaw/` : `.autoclaw/{prompt.md, settings.json}` d'un agent lié à un profil AutoClaw
//!
//! Les fichiers de ce niveau sont communs aux runners ; les opérations
//! (`create`, `update`, `delete`, `configs`) y aiguillent vers le bon runner.

mod antigravity;
pub mod auth_session;
pub(crate) mod autoclaw;
mod claude;
pub mod compile;
mod configs;
mod create;
mod delete;
pub mod executable;
mod files;
mod grokbot;
mod hermes;
mod list;
pub mod logo;
mod lookup;
mod mcp;
mod name;
mod opencode;
mod paths;
pub(crate) mod peers;
mod runner;
mod secrets;
pub mod templates;
mod update;

pub use antigravity::auth as antigravity_auth;
pub use antigravity::skill::sync_native_skill as sync_antigravity_native_skill;
pub use claude::auth as claude_auth;
pub use configs::get_configs;
pub use create::{CreateArgs, Created, create};
pub use delete::{Deleted, delete};
pub use grokbot::auth as grokbot_auth;
pub use grokbot::models as grokbot_models;
pub use hermes::auth as hermes_auth;
pub(crate) use hermes::yaml_model as hermes_yaml_model;
pub use list::{AgentInfo, list};
pub use lookup::{exists_for, peek_runner, resolve};
pub use name::{validate_hermes_name, validate_name};
pub use opencode::mcp::to_opencode_mcp_map as opencode_to_mcp_map;
pub use opencode::models as opencode_models;
pub use paths::{
    antigravity_prompt_path, antigravity_settings_path, antigravity_skill_path, autoclaw_data_dir,
    autoclaw_prompt_path, autoclaw_secret_path, autoclaw_settings_path, claude_mcp_path,
    claude_prompt_path, claude_settings_path, global_mcp_path, grokbot_mcp_path,
    grokbot_prompt_path, grokbot_settings_path, grokbot_skill_path, hermes_profile_dir,
    opencode_mcp_path, opencode_prompt_path, opencode_settings_path, opencode_skill_path,
    profile_dir,
};
pub use runner::Runner;
pub use templates::class_of;
pub use update::{Updates, update};
