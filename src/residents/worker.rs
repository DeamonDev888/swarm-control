//! Le fil de travail d'un agent résident : un tour à la fois, dans l'ordre d'arrivée.
//!
//! Au démarrage, il lance aussi le planificateur des tâches planifiées (`schedule.rs`) : la
//! tâche de la ligne de commande (`--every`) et, à défaut, celle de la définition de l'agent ;
//! leurs tours arrivent dans la même file.
//!
//! Au début de chaque tour, les `.env` du workspace sont relus s'ils ont changé (PLAN §4.8) :
//! les variables du tour sont celles du moment, pas celles du démarrage.

use super::ctx::Ctx;
use super::schedule::Schedule;
use super::turn::Turn;
use super::{schedule, waiting};
use crate::agents::templates;
use crate::history;
use crate::owners::Lease;
use crate::runners::{self, RunResult};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

/// Battement de cœur du bail d'hébergement.
const HEARTBEAT: Duration = Duration::from_secs(30);

/// Boucle du fil de travail. Détient le bail d'hébergement : il est libéré à la sortie.
/// `cli` : la tâche planifiée de la ligne de commande (`--every`), qui prime sur celle de la
/// définition de l'agent.
pub fn run(ctx: Arc<Ctx>, lease: Arc<Lease>, cli: Option<Schedule>) {
    // Tâche planifiée (PLAN §4.4) : un fil à part qui dépose ses tours dans la même file.
    // Il sonde `stopping` pendant chaque attente ; sa fin est attendue avant de rendre le
    // bail, pour qu'aucun tour ne soit déposé après l'arrêt.
    let scheduler = start_scheduler(&ctx, cli);
    while !ctx.stopping() {
        if let Some(turn) = ctx.inbox.pop(HEARTBEAT) {
            run_turn(&ctx, turn);
        }
        lease.touch();
    }
    // Les demandes arrivées pendant l'arrêt reçoivent une erreur, jamais le silence.
    ctx.clear_queue("STOPPED: l'agent a été arrêté.");
    if let Some(handle) = scheduler {
        let _ = handle.join();
    }
}

/// Lance le planificateur : la tâche de la ligne de commande (`--every`) prime sur celle de
/// la définition de l'agent ; `None` sans tâche (ou schedule illisible : signalé au journal
/// de diagnostic, l'agent démarre quand même).
fn start_scheduler(ctx: &Arc<Ctx>, cli: Option<Schedule>) -> Option<std::thread::JoinHandle<()>> {
    let task = scheduled_task(cli, ctx)?;
    match schedule::spawn(Arc::clone(ctx), task) {
        Ok(handle) => Some(handle),
        Err(e) => {
            crate::debug!("résidence {} : planificateur non démarré · {e}", ctx.agent);
            None
        }
    }
}

/// La tâche qui tourne : celle de la ligne de commande, sinon celle de la définition (PLAN
/// §4.4 : `--every 5m "<prompt>"` prime sur le `schedule` de la définition).
fn scheduled_task(cli: Option<Schedule>, ctx: &Ctx) -> Option<Schedule> {
    cli.or_else(|| schedule::from_definition(&ctx.workspace, ctx.runner, &ctx.agent))
}

fn run_turn(ctx: &Ctx, turn: Turn) {
    // Les `.env` du workspace ont pu changer depuis le tour précédent (PLAN §4.8) : la
    // commande du runner est construite après, avec les variables du moment.
    crate::config::reload_env();
    let queued_ms = turn.queued_ms();
    if turn.cancelled.load(Ordering::SeqCst) {
        let result = RunResult::err("CANCELLED: demande annulée.");
        finish(ctx, &turn, &result, queued_ms, 0);
        return turn.complete(result, queued_ms, 0);
    }
    let mut req = ctx.request_for(&turn);
    apply_publish_guard(ctx, &mut req.prompt, crate::config::publish::guard);
    let live = match waiting::prepare(ctx, &req, &turn.cancelled) {
        Ok(live) => live,
        Err(result) => {
            finish(ctx, &turn, &result, queued_ms, 0);
            return turn.complete(result, queued_ms, 0);
        }
    };
    ctx.begin_turn(turn.from.clone(), &live.run_id);
    let started = Instant::now();
    let result = runners::execute(&req, &live, None);
    ctx.apply_pending_reset();
    let took = started.elapsed();
    ctx.end_turn(&result, took);
    finish(ctx, &turn, &result, queued_ms, took.as_millis() as u64);
    turn.complete(result, queued_ms, took.as_millis() as u64);
}

/// Un agent issu du modèle ou de la classe `x` ou `google` est soumis au garde-fou de
/// publication (PLAN §4.2 et §5).
fn is_publish_guarded(ctx: &Ctx) -> bool {
    let matches_target = |s: &str| matches!(s, "x" | "google");
    templates::template_of(&ctx.workspace, &ctx.agent, ctx.runner)
        .as_deref()
        .is_some_and(matches_target)
        || templates::class_of(&ctx.workspace, &ctx.agent, ctx.runner)
            .as_deref()
            .is_some_and(matches_target)
}

/// Suffixe le prompt du tour avec le verrouillage de publication lorsque l'agent est `x` ou
/// `google` et que le garde-fou refuse (jamais préfixé pour préserver les en-têtes).
fn apply_publish_guard(
    ctx: &Ctx,
    prompt: &mut String,
    guard: impl FnOnce(&str) -> Result<(), String>,
) {
    if !is_publish_guarded(ctx) {
        return;
    }
    if let Err(motif) = guard("publication") {
        prompt.push_str("\n\n[PUBLICATION] verrouillée (mode brouillon uniquement) : ");
        prompt.push_str(&motif);
    }
}

/// Consigne le tour dans le journal et garde sa sortie pour `logs` / la TUI.
fn finish(ctx: &Ctx, turn: &Turn, result: &RunResult, queued_ms: u64, duration_ms: u64) {
    ctx.set_output(tail(result));
    history::record(
        &ctx.workspace,
        ctx.runner.as_str(),
        &ctx.agent,
        history::Entry {
            from: turn.from.clone(),
            via: turn.via.clone(),
            prompt: turn.prompt.clone(),
            reply: result.result.clone(),
            error: result.error.clone(),
            session_id: result.session_id.clone(),
            duration_ms,
            queued_ms,
            ..Default::default()
        },
    );
}

/// Derniers 8 Kio de la sortie brute (ou de la réponse), sur une frontière de caractère.
fn tail(result: &RunResult) -> String {
    const MAX: usize = 8 * 1024;
    let source = if result.raw.is_empty() { &result.result } else { &result.raw };
    if source.len() <= MAX {
        return source.clone();
    }
    let mut start = source.len() - MAX;
    while !source.is_char_boundary(start) {
        start += 1;
    }
    source[start..].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::Runner;
    use crate::history;

    fn ctx(name: &str) -> Arc<Ctx> {
        let ws = std::env::temp_dir().join(format!("swarm-worker-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&ws);
        Arc::new(Ctx::new("alice", Runner::Claude, ws, "test".into()))
    }

    /// Un tour annulé avant démarrage est quand même journalisé (avec son erreur), et son
    /// appelant reçoit le résultat au lieu d'attendre le silence.
    #[test]
    fn a_cancelled_turn_is_journaled_with_its_error() {
        let ctx = ctx("annulé");
        let (turn, outcome) = Turn::with_via(
            "la demande".into(),
            Some("discord:bob".into()),
            None,
            vec!["bob".into()],
        );
        turn.cancelled.store(true, Ordering::SeqCst);
        run_turn(&ctx, turn);

        let entries = history::read(&ctx.workspace, "claude", "alice", 10, None).unwrap();
        assert_eq!(entries.len(), 1);
        let entry = &entries[0];
        assert!(!entry.ok());
        assert!(entry.error.as_deref().unwrap().starts_with("CANCELLED"), "{:?}", entry.error);
        assert_eq!(entry.prompt, "la demande");
        assert_eq!(entry.from.as_deref(), Some("discord:bob"));
        assert_eq!(entry.via, ["bob".to_string()]);
        assert_eq!(entry.runner, "claude");
        assert_eq!(entry.agent, "alice");

        let done = outcome.recv().expect("l'appelant est notifié");
        assert!(done.result.error.as_deref().unwrap().starts_with("CANCELLED"));
        let _ = std::fs::remove_dir_all(&ctx.workspace);
    }

    /// Un `schedule` dans la définition lance le planificateur au démarrage du fil de
    /// travail : son tour arrive dans la même file, marqué `from: "schedule"` ; sans
    /// `schedule`, rien n'est lancé.
    #[test]
    fn un_schedule_de_la_definition_lance_le_planificateur() {
        let ctx = ctx("planifie");
        assert!(start_scheduler(&ctx, None).is_none(), "sans définition ni --every : rien");
        let path = crate::agents::claude_settings_path(&ctx.workspace, "alice");
        crate::store::write_json_atomic(&path, &serde_json::json!({ "schedule": "1s résume" }))
            .unwrap();
        let scheduler = start_scheduler(&ctx, None).expect("planificateur lancé");
        let turn = ctx.inbox.pop(Duration::from_secs(5)).expect("tour planifié déposé");
        assert_eq!((turn.from.as_deref(), turn.prompt.as_str()), (Some("schedule"), "résume"));
        let queued = turn.queued_ms();
        turn.complete(RunResult::default(), queued, 0);
        ctx.stopping.store(true, Ordering::SeqCst);
        let deadline = Instant::now() + Duration::from_secs(5);
        while !scheduler.is_finished() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(scheduler.is_finished(), "le planificateur s'arrête avec l'agent");
        scheduler.join().unwrap();
        let _ = std::fs::remove_dir_all(&ctx.workspace);
    }

    /// Le `schedule` de la ligne de commande (`--every`) prime sur celui de la définition :
    /// c'est son prompt qui tourne ; sans ligne de commande, la définition fait foi.
    #[test]
    fn le_schedule_de_la_ligne_de_commande_prime_sur_celui_de_la_definition() {
        let ctx = ctx("priorite");
        let path = crate::agents::claude_settings_path(&ctx.workspace, "alice");
        crate::store::write_json_atomic(
            &path,
            &serde_json::json!({ "schedule": "1s résumé de la définition" }),
        )
        .unwrap();
        let cli = Schedule {
            every: Duration::from_millis(600),
            prompt: "résumé de la ligne de commande".into(),
            window: None,
        };
        // Choix pur : la ligne de commande d'abord, la définition à défaut.
        assert_eq!(scheduled_task(Some(cli.clone()), &ctx), Some(cli.clone()));
        let definition = scheduled_task(None, &ctx).expect("sans --every : la définition fait foi");
        assert_eq!(
            (definition.every, definition.prompt.as_str()),
            (Duration::from_secs(1), "résumé de la définition")
        );
        // Sur le vrai fil : le tour déposé est celui de la ligne de commande (600 ms, son
        // prompt) — pas celui de la définition (1 s, l'autre prompt).
        let scheduler = start_scheduler(&ctx, Some(cli)).expect("planificateur lancé");
        let turn = ctx.inbox.pop(Duration::from_secs(5)).expect("tour planifié déposé");
        assert_eq!(
            (turn.from.as_deref(), turn.prompt.as_str()),
            (Some("schedule"), "résumé de la ligne de commande")
        );
        let queued = turn.queued_ms();
        turn.complete(RunResult::default(), queued, 0);
        ctx.stopping.store(true, Ordering::SeqCst);
        let deadline = Instant::now() + Duration::from_secs(5);
        while !scheduler.is_finished() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(scheduler.is_finished(), "le planificateur s'arrête avec l'agent");
        scheduler.join().unwrap();
        let _ = std::fs::remove_dir_all(&ctx.workspace);
    }

    /// La sortie gardée pour `logs` est plafonnée à 8 Kio, sur une frontière de caractère.
    #[test]
    fn the_kept_output_is_bounded_on_a_char_boundary() {
        let big = "é".repeat(10_000); // 20 000 octets
        let result = RunResult { raw: big.clone(), ..Default::default() };
        let kept = tail(&result);
        assert!(kept.len() <= 8 * 1024 + 1, "taille {}", kept.len());
        assert!(std::str::from_utf8(kept.as_bytes()).is_ok());
        assert!(big.ends_with(&kept), "ce doit être la FIN de la sortie");
        // Une réponse sans sortie brute est gardée telle quelle.
        let small = RunResult { result: "courte".into(), ..Default::default() };
        assert_eq!(tail(&small), "courte");
    }

    fn stamp_agent(ctx: &Ctx, template: &str, class: Option<&str>) {
        let path = crate::agents::claude_settings_path(&ctx.workspace, &ctx.agent);
        crate::store::write_json_atomic(&path, &serde_json::json!({})).unwrap();
        templates::stamp(&ctx.workspace, &ctx.agent, ctx.runner, template, class).unwrap();
    }

    #[test]
    fn le_garde_fou_de_publication_suffixe_le_prompt_pour_x_et_google_quand_refuse() {
        for (tag, template, class) in [
            ("x-modele", "x", Some("x")),
            ("google-modele", "google", Some("google")),
            ("classe-x", "custom", Some("x")),
            ("sans-classe-google", "google", None),
        ] {
            let ctx = ctx(tag);
            stamp_agent(&ctx, template, class);
            let mut prompt = "[DISCORD CONTEXT]\n\nMESSAGE: publie ce message".to_string();
            apply_publish_guard(&ctx, &mut prompt, |what| {
                Err(format!("refus de « {what} » : mode brouillon"))
            });
            assert!(
                prompt.starts_with("[DISCORD CONTEXT]\n\nMESSAGE: publie ce message"),
                "{tag} : le préfixe doit rester intact : {prompt}"
            );
            assert!(
                prompt.contains("\n\n[PUBLICATION] verrouillée (mode brouillon uniquement) : "),
                "{tag} : marqueur attendu : {prompt}"
            );
            assert!(prompt.contains("refus de « publication »"), "{tag} : {prompt}");
            let _ = std::fs::remove_dir_all(&ctx.workspace);
        }
    }

    #[test]
    fn le_garde_fou_de_publication_laisse_le_prompt_intact_quand_autorise() {
        for (tag, template) in [("x-ok", "x"), ("google-ok", "google")] {
            let ctx = ctx(tag);
            stamp_agent(&ctx, template, Some(template));
            let mut prompt = "publie ce message".to_string();
            apply_publish_guard(&ctx, &mut prompt, |_| Ok(()));
            assert_eq!(prompt, "publie ce message", "{tag}");
            let _ = std::fs::remove_dir_all(&ctx.workspace);
        }
    }

    #[test]
    fn le_garde_fou_de_publication_ignore_les_autres_agents() {
        for (tag, template) in
            [("coder", Some("coder")), ("discord", Some("discord")), ("brut", None)]
        {
            let ctx = ctx(tag);
            if let Some(tpl) = template {
                stamp_agent(&ctx, tpl, Some(tpl));
            }
            let mut prompt = "message normal".to_string();
            apply_publish_guard(&ctx, &mut prompt, |_| {
                panic!("le garde-fou ne doit pas être appelé pour {tag}")
            });
            assert_eq!(prompt, "message normal", "{tag}");
            let _ = std::fs::remove_dir_all(&ctx.workspace);
        }
    }
}
