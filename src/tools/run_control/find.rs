//! Recherche du run ciblé.

use super::args::ControlArgs;
use crate::agents::{Runner, validate_name};
use crate::registry::{self, LiveRun};
use crate::tools::errors::invalid;
use litemcp::prelude::ToolError;
use std::path::Path;
use std::sync::Arc;

fn validate_control_runner(workspace: &Path, r: &str) -> Result<(), ToolError> {
    if Runner::parse(r).is_some()
        || r == "build"
        || crate::runners::generic::resolve(workspace, r).ok().flatten().is_some()
    {
        return Ok(());
    }
    Err(invalid(format!("runner inconnu '{r}'")))
}

/// Run visé par `runId`, sinon par `agentName` (+ `runner`). `None` si inconnu en mémoire.
pub fn find_run(args: &ControlArgs, workspace: &Path) -> Result<Option<Arc<LiveRun>>, ToolError> {
    if let Some(name) = args.agent_name.as_deref() {
        validate_name(name).map_err(invalid)?;
    }
    if let Some(r) = args.runner.as_deref() {
        validate_control_runner(workspace, r)?;
    }
    if let Some(id) = &args.run_id {
        let Some(run) = registry::find_by_run_id(id) else {
            return Ok(None);
        };
        let snap = run.snapshot();
        if args.agent_name.as_deref().is_some_and(|a| snap.agent.as_deref() != Some(a))
            || args.runner.as_deref().is_some_and(|r| snap.runner != r)
        {
            return Ok(None);
        }
        return Ok(Some(run));
    }
    let name = args.agent_name.as_deref().ok_or_else(|| invalid("agentName ou runId requis"))?;
    Ok(registry::find(name, args.runner.as_deref()))
}
