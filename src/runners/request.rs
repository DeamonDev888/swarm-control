//! Demande d'exécution d'un agent.

use super::generic::RunnerSpec;
use crate::agents::Runner;
use std::path::PathBuf;

pub struct RunRequest {
    pub runner: Runner,
    /// Spécification d'un runner générique (JSON), s'il ne s'agit pas d'un runner natif.
    pub generic: Option<RunnerSpec>,
    pub prompt: String,
    pub agent: Option<String>,
    pub session_id: Option<String>,
    pub auto_resume: bool,
    pub model: Option<String>,
    pub provider: Option<String>,
    pub cwd: Option<String>,
    pub workspace: PathBuf,
}

impl RunRequest {
    /// Nom effectif du runner (natif ou générique).
    pub fn runner_name(&self) -> &str {
        self.generic.as_ref().map_or_else(|| self.runner.as_str(), |spec| spec.name.as_str())
    }

    /// Répertoire d'exécution : `path` demandé, sinon le workspace.
    pub fn working_dir(&self) -> PathBuf {
        self.cwd.as_deref().map_or_else(|| self.workspace.clone(), PathBuf::from)
    }
}
