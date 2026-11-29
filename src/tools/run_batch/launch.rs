//! Lancement d'un fil par tâche.

use super::Indexed;
use crate::registry::{Outcome, Status};
use crate::routing;
use crate::runners;
use crate::tools::run_args::{
    RunArgs, annotate_verified, result_json, run_verifier, with_archetype,
};
use litemcp::cancel::CancelToken;
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::Instant;

/// Une tâche terminée.
pub struct Finished {
    pub index: usize,
    pub json: Value,
    pub ok: bool,
}

pub struct Launched {
    /// Tâches refusées avant lancement (nom invalide, agent occupé…).
    pub immediate: Vec<Indexed>,
    /// Nombre de fils démarrés.
    pub count: usize,
}

pub fn all(tasks: Vec<RunArgs>, tx: &Sender<Finished>) -> Launched {
    let cancel = litemcp::cancel::token();
    let mut launched = Launched { immediate: Vec::new(), count: 0 };
    for (index, args) in tasks.into_iter().enumerate() {
        let task_id = args.task_id.clone().unwrap_or_else(|| format!("task_{}", index + 1));
        match start_one(index, &task_id, &args, tx, cancel.clone()) {
            Ok(()) => launched.count += 1,
            Err(message) => {
                launched.immediate.push((index, json!({ "taskId": task_id, "error": message })));
            }
        }
    }
    launched
}

fn start_one(
    index: usize,
    task_id: &str,
    args: &RunArgs,
    tx: &Sender<Finished>,
    cancel: Option<CancelToken>,
) -> Result<(), String> {
    let req = args.request().map_err(|e| e.message)?;
    let (tx, task_id) = (tx.clone(), task_id.to_string());
    if routing::host_of(&req).is_some() {
        // Agent hébergé : pas d'archétype possible (tour éphémère sans agentName),
        // mais verify s'applique : la relecture reste locale à cette instance.
        return super::routed::start(
            index,
            req,
            task_id,
            tx,
            cancel,
            args.verify,
            args.prompt_text().to_string(),
        );
    }
    let live = runners::prepare(&req).map_err(|r| r.error.unwrap_or_default())?;
    let archetype = args.archetype.clone();
    let verify = args.verify;
    let prompt = args.prompt_text().to_string();
    let ws = req.workspace.clone();
    let for_thread = Arc::clone(&live);
    std::thread::Builder::new()
        .name(format!("swarm-par-{index}"))
        .spawn(move || {
            let started = Instant::now();
            let result = with_archetype(archetype.as_deref(), || {
                runners::execute(&req, &for_thread, cancel.as_ref())
            });
            crate::tools::journal::record(&req, &result, started.elapsed());
            let mut json = result_json(&req, &result, started.elapsed());
            if verify {
                annotate_verified(&mut json, run_verifier(&ws, &prompt, &result.result));
            }
            json["taskId"] = Value::from(task_id);
            let _ = tx.send(Finished { index, json, ok: result.error.is_none() });
        })
        .map(|_| ())
        .map_err(|e| {
            // Sans cela le run resterait « running » à jamais, et son bail avec lui.
            let error = format!("thread impossible: {e}");
            live.finish(
                Status::Failed,
                None,
                Outcome { result: String::new(), error: Some(error.clone()) },
            );
            error
        })
}

#[cfg(test)]
mod tests {
    use super::{Finished, all};
    use crate::agents::claude_settings_path;
    use crate::owners::{self, Lease};
    use crate::registry::{self, Outcome, Status};
    use crate::tools::run_args::RunArgs;
    use serde_json::{Value, json};
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpListener, TcpStream};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::sync::{Arc, mpsc};
    use std::time::Duration;

    static SEQ: AtomicU32 = AtomicU32::new(0);

    struct TempWs(PathBuf);

    impl TempWs {
        fn new(tag: &str) -> Self {
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let dir =
                std::env::temp_dir().join(format!("swarm-launch-{tag}-{}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            TempWs(dir)
        }
    }

    impl Drop for TempWs {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    struct HoteFictif {
        addr: SocketAddr,
        url: String,
        arret: Arc<AtomicBool>,
    }

    impl HoteFictif {
        fn nouveau(reponse: &'static str) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").expect("écoute locale");
            let addr = listener.local_addr().expect("adresse locale");
            let arret = Arc::new(AtomicBool::new(false));
            let stop = Arc::clone(&arret);
            std::thread::spawn(move || {
                for flux in listener.incoming() {
                    let Ok(mut flux) = flux else { break };
                    if stop.load(Ordering::SeqCst) {
                        break;
                    }
                    let _ = flux.set_read_timeout(Some(Duration::from_secs(5)));
                    let mut brut = Vec::new();
                    let mut tampon = [0u8; 4096];
                    while let Ok(n) = flux.read(&mut tampon) {
                        if n == 0 {
                            break;
                        }
                        brut.extend_from_slice(&tampon[..n]);
                        let texte = String::from_utf8_lossy(&brut);
                        if let Some((tete, corps)) = texte.split_once("\r\n\r\n") {
                            let taille: usize = tete
                                .lines()
                                .find_map(|l| {
                                    l.to_ascii_lowercase()
                                        .strip_prefix("content-length:")?
                                        .trim()
                                        .parse()
                                        .ok()
                                })
                                .unwrap_or(0);
                            if corps.len() >= taille {
                                let http = format!(
                                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reponse}",
                                    reponse.len()
                                );
                                let _ = flux.write_all(http.as_bytes());
                                break;
                            }
                        }
                    }
                }
            });
            HoteFictif { addr, url: format!("http://{addr}/mcp"), arret }
        }
    }

    impl Drop for HoteFictif {
        fn drop(&mut self) {
            self.arret.store(true, Ordering::SeqCst);
            let _ = TcpStream::connect(self.addr);
        }
    }

    fn nom(prefix: &str) -> String {
        format!("ut-{prefix}-{}-{}", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed))
    }

    fn run_args(ws: &Path, extra: Value) -> RunArgs {
        let mut base = json!({
            "runner": "claude",
            "prompt": "bonjour",
            "config": ws.display().to_string(),
        });
        for (k, v) in extra.as_object().unwrap() {
            base[k] = v.clone();
        }
        serde_json::from_value(base).unwrap()
    }

    fn heberger(ws: &Path, agent: &str, url: &str) -> Lease {
        let bail = owners::acquire_host(ws, "claude", agent, "host-test").unwrap();
        bail.edit(|h| h.url = Some(url.to_string()));
        bail
    }

    #[test]
    fn un_lot_vide_ne_lance_aucun_fil() {
        let (tx, _rx) = mpsc::channel::<Finished>();
        let launched = all(Vec::new(), &tx);
        assert_eq!(launched.count, 0);
        assert!(launched.immediate.is_empty());
    }

    #[test]
    fn les_taches_invalides_sont_refusees_immediatement_avec_leur_task_id() {
        let ws = TempWs::new("invalides");
        let inconnu = nom("fantome");
        let tasks = vec![
            run_args(&ws.0, json!({ "runner": "gpt" })),
            run_args(&ws.0, json!({ "taskId": "custom-id", "prompt": "   " })),
            run_args(
                &ws.0,
                json!({ "archetype": "coder", "agentName": "bob", "taskId": "arch-nomme" }),
            ),
            run_args(&ws.0, json!({ "agentName": inconnu })),
        ];
        let (tx, _rx) = mpsc::channel::<Finished>();
        let launched = all(tasks, &tx);

        assert_eq!(launched.count, 0);
        assert_eq!(launched.immediate.len(), 4);
        assert_eq!(launched.immediate[0].0, 0);
        assert_eq!(launched.immediate[0].1["taskId"], "task_1");
        assert!(launched.immediate[0].1["error"].as_str().unwrap().contains("runner inconnu"));
        assert_eq!(launched.immediate[1].0, 1);
        assert_eq!(launched.immediate[1].1["taskId"], "custom-id");
        assert!(launched.immediate[1].1["error"].as_str().unwrap().contains("INVALID_PROMPT"));
        assert_eq!(launched.immediate[2].0, 2);
        assert_eq!(launched.immediate[2].1["taskId"], "arch-nomme");
        assert!(launched.immediate[2].1["error"].as_str().unwrap().contains("archétype"));
        assert_eq!(launched.immediate[3].0, 3);
        assert_eq!(launched.immediate[3].1["taskId"], "task_4");
        assert!(launched.immediate[3].1["error"].as_str().unwrap().contains("INVALID_AGENT"));
    }

    #[test]
    fn un_lot_mixte_refuse_l_agent_occupe_et_lance_la_tache_routee() {
        let ws = TempWs::new("mixte");
        let occupe = nom("occupe");
        let route = nom("route");
        std::fs::create_dir_all(claude_settings_path(&ws.0, &occupe).parent().unwrap()).unwrap();
        std::fs::write(claude_settings_path(&ws.0, &occupe), "{}").unwrap();
        let live = registry::begin("claude", Some(&occupe), &ws.0).unwrap();

        let hote = HoteFictif::nouveau(
            r#"{"jsonrpc":"2.0","id":1,"result":{"structuredContent":{"reply":"ok-route","sessionId":"s-r"}}}"#,
        );
        let _bail = heberger(&ws.0, &route, &hote.url);

        let tasks = vec![
            run_args(&ws.0, json!({ "agentName": occupe, "taskId": "t-occupe" })),
            run_args(&ws.0, json!({ "agentName": route, "taskId": "t-route" })),
        ];
        let (tx, rx) = mpsc::channel::<Finished>();
        let launched = all(tasks, &tx);
        drop(tx);

        assert_eq!(launched.count, 1);
        assert_eq!(launched.immediate.len(), 1);
        assert_eq!(launched.immediate[0].0, 0);
        assert_eq!(launched.immediate[0].1["taskId"], "t-occupe");
        assert!(launched.immediate[0].1["error"].as_str().unwrap().contains("AGENT_BUSY"));

        let finished = rx.recv_timeout(Duration::from_secs(5)).expect("tâche routée terminée");
        assert_eq!(finished.index, 1);
        assert!(finished.ok);
        assert_eq!(finished.json["taskId"], "t-route");
        assert_eq!(finished.json["result"], "ok-route");
        assert_eq!(finished.json["sessionId"], "s-r");
        assert_eq!(finished.json["routedTo"]["url"], hote.url);
        assert!(rx.recv_timeout(Duration::from_millis(50)).is_err());

        live.finish(Status::Done, Some(0), Outcome::default());
    }

    #[test]
    fn une_tache_locale_echouant_au_plan_envoie_finished_et_libere_le_bail() {
        let ws = TempWs::new("local-echec");
        let agent = nom("local");
        let settings = claude_settings_path(&ws.0, &agent);
        std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
        // Le fichier existe (`prepare` réussit) mais son JSON est invalide (`plan::build` échoue
        // sans lancer aucun binaire externe).
        std::fs::write(&settings, "{invalide").unwrap();

        let (tx, rx) = mpsc::channel::<Finished>();
        let launched =
            all(vec![run_args(&ws.0, json!({ "agentName": agent, "taskId": "t-local" }))], &tx);
        drop(tx);

        assert_eq!(launched.count, 1);
        assert!(launched.immediate.is_empty());

        let finished = rx.recv_timeout(Duration::from_secs(5)).expect("tâche terminée");
        assert_eq!(finished.index, 0);
        assert!(!finished.ok);
        assert_eq!(finished.json["taskId"], "t-local");
        assert!(finished.json["error"].as_str().unwrap().contains("INVALID_AGENT"));
        assert_eq!(owners::holder_of(&ws.0, "claude", &agent), None, "bail libéré après la fin");
    }

    #[test]
    fn verify_annote_le_resultat_quand_le_modele_verifier_est_indisponible() {
        let ws = TempWs::new("verify");
        let agent = nom("verify");
        let settings = claude_settings_path(&ws.0, &agent);
        std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
        std::fs::write(&settings, "{invalide").unwrap();
        std::fs::create_dir_all(ws.0.join("templates")).unwrap();
        std::fs::write(ws.0.join("templates").join("verifier.json"), "{invalide").unwrap();

        let (tx, rx) = mpsc::channel::<Finished>();
        let launched = all(
            vec![run_args(&ws.0, json!({ "agentName": agent, "verify": true, "taskId": "t-v" }))],
            &tx,
        );
        drop(tx);

        assert_eq!(launched.count, 1);
        let finished = rx.recv_timeout(Duration::from_secs(5)).expect("tâche vérifiée terminée");
        assert_eq!(finished.json["taskId"], "t-v");
        assert!(finished.json["verified"].is_null());
        assert!(
            finished.json["verifiedError"].as_str().unwrap().contains("vérification impossible")
        );
    }
}
