//! Configuration globale : workspace, variables d'environnement, chemins.
//!
//! Résolution du workspace : `--workspace` → `SWARM_WORKSPACE` → dossier contenant
//! `.mcp.json` en remontant → `~/.swarm-control`.

mod dotenv;
mod env;
mod hermes_home;
mod interpolate;
mod paths;
/// Garde-fou de publication des agents x et google (PLAN §5 « Robustesse »), branché dans
/// le fil de travail des résidents.
pub(crate) mod publish;
mod state;
mod timeouts;
mod workspace;

pub use env::{app_var, var};
pub use hermes_home::native_hermes_home;
pub use interpolate::{interpolate, interpolate_json};
pub use paths::home_dir;
pub use state::{dotenv_keys, get, init, reload_env, workspace_for};
pub use timeouts::default_timeout;
