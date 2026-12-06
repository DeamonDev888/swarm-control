//! Outil `run_agent` : lance un agent, en direct ou en arrière-plan.

use super::errors::invalid;
use super::run_args::{
    RunArgs, annotate_verified, result_json, routed_json, run_verifier, with_archetype,
};
use super::run_batch;
use super::schema::run_object;
use crate::registry::{LiveRun, Outcome, Status};
use crate::routing;
use crate::runners::{self, RunRequest};
use litemcp::prelude::*;
use litemcp::zod;
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Instant;

const DESCRIPTION: &str = "Lance un agent persistant (Claude Code, Hermes ou Antigravity). Avec agentName, la session \
    précédente est reprise automatiquement (autoResume) et la nouvelle est sauvegardée : l'agent garde sa \
    mémoire de conversation d'un appel à l'autre. SANS agentName, l'agent est éphémère : un tour, aucune \
    session gardée. archetype lance un tour éphémère avec la persona d'un modèle (ex. coder) : sans \
    agentName ni sessionId, rien de gardé ; explorer et verifier tournent en lecture seule. verify:true \
    fait relire le résultat par l'archétype verifier (champ verified). background:true rend la main tout \
    de suite avec un runId à suivre via run_control (verify indisponible). Un agent résident \
    (agent_resident) est servi par son hôte, quelle que soit l'instance : la demande entre dans sa file \
    (champ routedTo). tasks:[…] lance jusqu'à 10 runs en parallèle (runners mélangeables, runner et \
    prompt dans chaque tâche, taskId facultatif) ; waitAll:false rend la main dès le premier succès, \
    les autres continuent et restent suivis par run_control.";

/// Champs de tête d'un appel `tasks` : ils décrivent un run seul et n'ont pas de sens ici.
const SINGLE_ONLY: &[&str] = &[
    "runner",
    "prompt",
    "agentName",
    "sessionId",
    "autoResume",
    "model",
    "provider",
    "path",
    "config",
    "archetype",
    "verify",
    "background",
];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Batch {
    tasks: Vec<RunArgs>,
    wait_all: Option<bool>,
}

fn run_extras(obj: zod::Obj) -> zod::Obj {
    obj.opt(
        "archetype",
        zod::describe(
            "Persona d'un modèle (ex. coder) pour un tour éphémère, sans état ni agentName",
            zod::string().min(1),
        ),
    )
    .opt(
        "verify",
        zod::describe(
            "Fait relire le résultat par l'archétype verifier (champ verified)",
            zod::boolean(),
        ),
    )
}

pub fn register(builder: ServerBuilder) -> ServerBuilder {
    let task = run_extras(run_object(true)).opt("taskId", zod::string().min(1)).strict();
    let schema = run_extras(run_object(false))
        .opt("background", zod::describe("Ne pas attendre : renvoie un runId", zod::boolean()))
        .opt(
            "tasks",
            zod::describe(
                "Lot de runs parallèles (1 à 10) à la place d'un run seul",
                zod::array(task).min(1).max(10),
            ),
        )
        .opt(
            "waitAll",
            zod::describe("Avec tasks : attendre toutes les tâches (défaut: true)", zod::boolean()),
        )
        .strict();
    builder.tool_parse("run_agent", DESCRIPTION, schema, handle)
}

/// Un run seul, ou un lot (`tasks`) : le schéma accepte les deux formes, le handler tranche.
fn handle(call: Value) -> ToolResult {
    if call.get("tasks").is_some() {
        if let Some(field) = SINGLE_ONLY.iter().find(|f| call.get(**f).is_some()) {
            return Err(invalid(format!(
                "tasks exclut `{field}` au niveau de l'appel : mets-le dans chaque tâche"
            )));
        }
        let batch: Batch = serde_json::from_value(call)
            .map_err(|e| invalid(format!("arguments invalides : {e}")))?;
        return run_batch::run(batch.tasks, batch.wait_all.unwrap_or(true));
    }
    if call.get("waitAll").is_some() {
        return Err(invalid("waitAll n'a de sens qu'avec tasks"));
    }
    let args: RunArgs =
        serde_json::from_value(call).map_err(|e| invalid(format!("arguments invalides : {e}")))?;
    run_one(args)
}

fn run_one(args: RunArgs) -> ToolResult {
    if args.verify && args.background {
        return Err(invalid(
            "verify:true exige un tour attendu (sans background:true) : la relecture doit annoter la réponse.",
        ));
    }
    let req = args.request()?;
    let archetype = args.archetype.clone();
    let verify = args.verify;
    if !args.background {
        let started = Instant::now();
        if let Some(routed) = routing::forward(&req) {
            let mut out = routed_json(&req, &routed, started.elapsed());
            if verify {
                annotate_verified(
                    &mut out,
                    run_verifier(&req.workspace, args.prompt_text(), &routed.result.result),
                );
            }
            return match &routed.result.error {
                Some(e) => Err(ToolError::upstream(format!("{e}\n{out}"))),
                None => Ok(out),
            };
        }
        let live = runners::prepare(&req)
            .map_err(|r| ToolError::new(ErrorCode::InvalidInput, r.error.unwrap_or_default()))?;
        let cancel = litemcp::cancel::token();
        let result =
            with_archetype(archetype.as_deref(), || runners::execute(&req, &live, cancel.as_ref()));
        super::journal::record(&req, &result, started.elapsed());
        let mut out = result_json(&req, &result, started.elapsed());
        if verify {
            annotate_verified(
                &mut out,
                run_verifier(&req.workspace, args.prompt_text(), &result.result),
            );
        }
        return match &result.error {
            Some(e) => Err(ToolError::upstream(format!("{e}\n{out}"))),
            None => Ok(out),
        };
    }
    let live = runners::prepare(&req)
        .map_err(|r| ToolError::new(ErrorCode::InvalidInput, r.error.unwrap_or_default()))?;
    spawn_background(req, live, archetype)
}

/// Lance le run dans un fil et rend un `runId` immédiatement.
fn spawn_background(req: RunRequest, live: Arc<LiveRun>, archetype: Option<String>) -> ToolResult {
    let summary = json!({
        "runId": live.run_id,
        "agentName": req.agent,
        "runner": req.runner_name(),
        "status": "running",
        "hint": "suivre avec run_control (status | stream | wait | kill)",
    });
    let for_thread = Arc::clone(&live);
    let spawned =
        std::thread::Builder::new().name(format!("swarm-run-{}", live.run_id)).spawn(move || {
            let started = Instant::now();
            let result =
                with_archetype(archetype.as_deref(), || runners::execute(&req, &for_thread, None));
            super::journal::record(&req, &result, started.elapsed());
        });
    if let Err(e) = spawned {
        // Sans cela le run resterait « running » à jamais, et son bail avec lui.
        let error = format!("thread de run impossible: {e}");
        live.finish(
            Status::Failed,
            None,
            Outcome { result: String::new(), error: Some(error.clone()) },
        );
        return Err(ToolError::internal(error));
    }
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::{SINGLE_ONLY, handle};
    use serde_json::{Value, json};

    fn erreur(call: Value) -> String {
        match handle(call) {
            Ok(v) => panic!("l'appel aurait dû être refusé : {v}"),
            Err(e) => e.message,
        }
    }

    fn tache() -> Value {
        json!({"runner": "claude", "prompt": "x"})
    }

    #[test]
    fn tasks_exclut_chaque_champ_d_un_run_seul_en_tete_d_appel() {
        for champ in SINGLE_ONLY {
            let valeur = match *champ {
                "verify" | "background" | "autoResume" => json!(true),
                _ => json!("x"),
            };
            let mut call = json!({"tasks": [tache()]});
            call[*champ] = valeur;
            let err = erreur(call);
            assert!(err.contains("tasks exclut") && err.contains(champ), "{champ} : {err}");
        }
    }

    #[test]
    fn wait_all_sans_tasks_est_refuse() {
        let err = erreur(json!({"runner": "claude", "prompt": "x", "waitAll": false}));
        assert!(err.contains("waitAll") && err.contains("tasks"), "{err}");
    }

    #[test]
    fn un_run_seul_sans_runner_ni_prompt_est_refuse_avec_le_champ_manquant() {
        let err = erreur(json!({}));
        assert!(err.contains("arguments invalides") && err.contains("runner"), "{err}");
        let err = erreur(json!({"runner": "claude"}));
        assert!(err.contains("prompt"), "{err}");
    }

    #[test]
    fn verify_et_background_s_excluent() {
        let err =
            erreur(json!({"runner": "claude", "prompt": "x", "verify": true, "background": true}));
        assert!(err.contains("verify:true exige un tour attendu"), "{err}");
    }

    #[test]
    fn un_runner_inconnu_est_refuse_avant_tout_lancement() {
        let dir = std::env::temp_dir().display().to_string();
        let err = erreur(json!({"runner": "gpt", "prompt": "x", "config": dir}));
        assert!(err.contains("runner inconnu 'gpt'"), "{err}");
    }

    #[test]
    fn une_tache_mal_formee_refuse_tout_le_lot() {
        let err = erreur(json!({"tasks": [tache(), {"runner": "claude"}]}));
        assert!(err.contains("arguments invalides") && err.contains("prompt"), "{err}");
    }
}
