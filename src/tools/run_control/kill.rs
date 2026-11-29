//! Action `kill` : arrêt d'un run vivant (et vidage de la file si c'est le tour d'un résident).

use super::snapshot::to_json;
use crate::agents::Runner;
use crate::registry::{LiveRun, Status};
use crate::residents;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const GRACE: Duration = Duration::from_secs(10);

pub fn kill(run: &LiveRun) -> Value {
    if run.snapshot().status != Status::Running {
        return json!({ "killed": false, "reason": "le run n'est pas en cours", "run": to_json(&run.snapshot()) });
    }
    // Vider la file avant de demander l'arrêt pour éviter que le worker ne dépile le tour suivant.
    let cleared = clear_resident_queue(run);
    run.request_kill();
    let deadline = Instant::now() + GRACE;
    while run.snapshot().status == Status::Running && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
    }
    let snap = run.snapshot();
    let mut out = json!({ "killed": snap.status != Status::Running, "run": to_json(&snap) });
    if let Some(n) = cleared {
        out["cleared"] = json!(n);
    }
    out
}

fn clear_resident_queue(run: &LiveRun) -> Option<usize> {
    let agent = run.agent.as_deref()?;
    let runner = Runner::parse(&run.runner)?;
    let ctx = residents::ctx_of(agent, runner)?;
    if ctx.current_run_id().as_deref() != Some(run.run_id.as_str()) {
        return None;
    }
    Some(ctx.clear_queue("CANCELLED: file vidée par stop."))
}
