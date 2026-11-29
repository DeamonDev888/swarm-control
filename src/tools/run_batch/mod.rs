//! Lot de runs parallèles de `run_agent {tasks}` : jusqu'à 10 agents en même temps.

mod launch;
mod routed;
mod summary;

use super::errors::invalid;
use super::run_args::RunArgs;
use litemcp::prelude::ToolResult;
use serde_json::Value;
use std::sync::mpsc;
use std::time::Instant;

/// Lance `tasks` (1 à 10) en parallèle. `wait_all:false` rend la main dès le premier succès ;
/// les autres continuent et restent suivies par `run_control`.
pub fn run(tasks: Vec<RunArgs>, wait_all: bool) -> ToolResult {
    if tasks.is_empty() || tasks.len() > 10 {
        return Err(invalid("entre 1 et 10 tâches"));
    }
    let total = tasks.len();
    let started = Instant::now();
    let (tx, rx) = mpsc::channel::<launch::Finished>();

    let launched = launch::all(tasks, &tx);
    drop(tx);

    let mut results = launched.immediate;
    let mut received = 0usize;
    for _ in 0..launched.count {
        let Ok(finished) = rx.recv() else { break };
        received += 1;
        let stop_early = finished.ok && !wait_all;
        results.push((finished.index, finished.json));
        if stop_early {
            break;
        }
    }
    Ok(summary::build(total, results, launched.count - received, started.elapsed()))
}

pub(super) type Indexed = (usize, Value);
