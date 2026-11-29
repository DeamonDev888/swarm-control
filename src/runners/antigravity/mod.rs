//! Runner Antigravity CLI : `agy -p <prompt> --output-format json [--conversation <id>]`.

mod args;
mod envelope;
mod plan;

use super::{RunRequest, RunResult};
use crate::registry::LiveRun;
use crate::{binaries, config, process};
use litemcp::cancel::CancelToken;
use plan::Plan;
use std::process::Command;
use std::sync::Arc;

pub fn run(
    req: &RunRequest,
    live: &Arc<LiveRun>,
    resume: Option<&str>,
    cancel: Option<&CancelToken>,
) -> RunResult {
    let plan = match plan::build(req, resume) {
        Ok(plan) => plan,
        Err(result) => return result,
    };
    // Une ligne par commande lancée, secrets masqués (l'environnement n'est pas imprimé).
    crate::debug!(
        "commande {}",
        crate::debug::command_line(&binaries::antigravity_binary(), &plan.args)
    );
    let output = match process::run(command(req, &plan), None, live, plan.timeout, cancel) {
        Ok(output) => output,
        Err(e) => return spawn_error(&e),
    };
    envelope::parse(&output, plan.timeout, plan.model)
}

fn command(req: &RunRequest, plan: &Plan) -> Command {
    let mut cmd = process::command(&binaries::antigravity_binary());
    cmd.args(&plan.args).current_dir(&plan.cwd);
    for (k, v) in &config::get().dotenv() {
        cmd.env(k, v);
    }
    for (k, v) in &plan.env {
        if let Some(s) = v.as_str() {
            cmd.env(k, s);
        }
    }
    cmd.env("SWARM_RUNNER", "antigravity");
    if let Some(name) = &req.agent {
        cmd.env("SWARM_AGENT_NAME", name);
    }
    cmd
}

fn spawn_error(e: &str) -> RunResult {
    RunResult::err(format!(
        "SPAWN_ERROR: {e} (binaire: {}). Définis AGY_BIN (ou ANTIGRAVITY_BIN) si `agy` est ailleurs.",
        binaries::antigravity_binary().display()
    ))
}

#[cfg(test)]
mod tests {
    use super::{command, plan, run, spawn_error};
    use crate::agents::{Runner, antigravity_settings_path};
    use crate::binaries::antigravity_binary;
    use crate::registry::{self, LiveRun, Outcome, Status};
    use crate::runners::{RunRequest, RunResult};
    use crate::store::write_json_atomic;
    use serde_json::{Value, json};
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU32, Ordering};

    static SEQ: AtomicU32 = AtomicU32::new(0);

    fn nom() -> String {
        format!("agy-ut-{}-{}", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed))
    }

    struct TempWs(PathBuf);

    impl TempWs {
        fn new(tag: &str) -> Self {
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir()
                .join(format!("swarm-agy-mod-{tag}-{}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            TempWs(dir)
        }

        fn requete(&self, agent: Option<&str>) -> RunRequest {
            RunRequest {
                runner: Runner::Antigravity,
                generic: None,
                prompt: "un tour".into(),
                agent: agent.map(String::from),
                session_id: None,
                auto_resume: true,
                model: None,
                provider: None,
                cwd: None,
                workspace: self.0.clone(),
            }
        }
    }

    impl Drop for TempWs {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn settings(ws: &Path, name: &str, value: &Value) {
        write_json_atomic(&antigravity_settings_path(ws, name), value).unwrap();
    }

    fn fermer(live: &LiveRun) {
        live.finish(Status::Done, Some(0), Outcome::default());
    }

    fn envs(cmd: &std::process::Command) -> HashMap<String, String> {
        cmd.get_envs()
            .map(|(k, v)| {
                (
                    k.to_string_lossy().into_owned(),
                    v.map(|v| v.to_string_lossy().into_owned()).unwrap_or_default(),
                )
            })
            .collect()
    }

    #[test]
    fn un_agent_introuvable_est_refuse_avant_toute_commande() {
        let ws = TempWs::new("absent");
        let agent = nom();
        let live = registry::begin("antigravity", Some(&agent), &ws.0).unwrap();
        let req = ws.requete(Some(&agent));

        let erreur = plan::build(&req, None).err().expect("plan refusé").error.expect("raison");
        assert!(erreur.contains(&agent), "{erreur}");
        assert!(erreur.contains("introuvable"), "{erreur}");

        let result = run(&req, &live, None, None);
        assert_eq!(result.error.as_deref(), Some(erreur.as_str()));
        assert!(result.result.is_empty() && result.raw.is_empty() && result.session_id.is_none());
        fermer(&live);
    }

    #[test]
    fn la_commande_porte_arguments_repertoire_et_environnement() {
        let ws = TempWs::new("commande");
        let agent = nom();
        settings(
            &ws.0,
            &agent,
            &json!({
                "model": "gemini-4-neon-medium",
                "env": {
                    "CUSTOM_KEY": "val-1",
                    "NOMBRE": 42,
                    "DRAPEAU": true,
                },
                "agent": agent,
                "runner": "antigravity",
            }),
        );
        crate::config::init(Some(ws.0.clone()));

        let mut req = ws.requete(Some(&agent));
        let ailleurs = ws.0.join("ailleurs");
        req.cwd = Some(ailleurs.display().to_string());
        let built = plan::build(&req, Some("conv-7")).expect("plan");

        let cmd = command(&req, &built);
        assert_eq!(cmd.get_program(), antigravity_binary().as_os_str());
        let args: Vec<String> = cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(args, built.args);
        assert_eq!(cmd.get_current_dir(), Some(ailleurs.as_path()));

        let vars = envs(&cmd);
        assert_eq!(vars.get("SWARM_RUNNER").map(String::as_str), Some("antigravity"));
        assert_eq!(vars.get("SWARM_AGENT_NAME").map(String::as_str), Some(agent.as_str()));
        assert_eq!(vars.get("CUSTOM_KEY").map(String::as_str), Some("val-1"));
        assert!(!vars.contains_key("NOMBRE"), "une valeur numérique ne part pas");
        assert!(!vars.contains_key("DRAPEAU"), "un booléen ne part pas");

        let req_anonyme = ws.requete(None);
        let plan_anonyme = plan::build(&req_anonyme, None).expect("plan anonyme");
        let vars_anonyme = envs(&command(&req_anonyme, &plan_anonyme));
        assert_eq!(vars_anonyme.get("SWARM_RUNNER").map(String::as_str), Some("antigravity"));
        assert!(!vars_anonyme.contains_key("SWARM_AGENT_NAME"));
    }

    #[test]
    fn une_erreur_de_lancement_nomme_les_variables_de_binaire() {
        let result = spawn_error("os error 2");
        let erreur = result.error.expect("erreur");
        assert!(erreur.starts_with("SPAWN_ERROR: os error 2"), "{erreur}");
        assert!(erreur.contains("AGY_BIN"), "{erreur}");
        assert!(erreur.contains("ANTIGRAVITY_BIN"), "{erreur}");
        assert!(erreur.contains(&antigravity_binary().display().to_string()), "{erreur}");
        assert!(result.result.is_empty() && result.session_id.is_none());
        let vide = RunResult::default();
        assert!(vide.error.is_none() && vide.model.is_none());
    }
}
