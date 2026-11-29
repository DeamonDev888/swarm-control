//! Tâche dont l'agent est hébergé : confiée à son hôte, sinon lancée à la demande.

use super::launch::Finished;
use crate::routing;
use crate::runners::{self, RunRequest};
use crate::tools::run_args::{annotate_verified, result_json, routed_json, run_verifier};
use litemcp::cancel::CancelToken;
use serde_json::Value;
use std::sync::mpsc::Sender;
use std::time::Instant;

/// `prompt` est la demande d'origine : `verify` enchaîne une relecture locale par
/// l'archétype verifier, même quand le tour lui-même est parti chez son hôte.
pub fn start(
    index: usize,
    req: RunRequest,
    task_id: String,
    tx: Sender<Finished>,
    cancel: Option<CancelToken>,
    verify: bool,
    prompt: String,
) -> Result<(), String> {
    std::thread::Builder::new()
        .name(format!("swarm-par-{index}"))
        .spawn(move || {
            let started = Instant::now();
            let (mut json, ok) = match routing::forward(&req) {
                Some(routed) => {
                    (routed_json(&req, &routed, started.elapsed()), routed.result.error.is_none())
                }
                None => on_demand(&req, cancel.as_ref(), started),
            };
            if verify {
                let text = json["result"].as_str().unwrap_or_default().to_string();
                annotate_verified(&mut json, run_verifier(&req.workspace, &prompt, &text));
            }
            json["taskId"] = Value::from(task_id);
            let _ = tx.send(Finished { index, json, ok });
        })
        .map(|_| ())
        .map_err(|e| format!("thread impossible: {e}"))
}

/// Repli : l'hôte a disparu entre-temps, l'agent tourne comme sans résident.
fn on_demand(req: &RunRequest, cancel: Option<&CancelToken>, started: Instant) -> (Value, bool) {
    match runners::prepare(req) {
        Ok(live) => {
            let result = runners::execute(req, &live, cancel);
            crate::tools::journal::record(req, &result, started.elapsed());
            (result_json(req, &result, started.elapsed()), result.error.is_none())
        }
        Err(refused) => {
            let error = refused.error.unwrap_or_default();
            let result = runners::RunResult::err(error);
            (result_json(req, &result, started.elapsed()), false)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{on_demand, start};
    use crate::agents::{Runner, claude_settings_path};
    use crate::history;
    use crate::owners::{self, Lease};
    use crate::runners::RunRequest;
    use crate::tools::run_batch::launch::Finished;
    use serde_json::Value;
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpListener, TcpStream};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::{Duration, Instant};

    static SEQ: AtomicU32 = AtomicU32::new(0);

    struct TempWs(PathBuf);

    impl TempWs {
        fn new(tag: &str) -> Self {
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let dir =
                std::env::temp_dir().join(format!("swarm-routed-{tag}-{}-{n}", std::process::id()));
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
        requetes: Arc<Mutex<Vec<Value>>>,
        arret: Arc<AtomicBool>,
    }

    impl HoteFictif {
        fn nouveau(reponse: &'static str) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").expect("écoute locale");
            let addr = listener.local_addr().expect("adresse locale");
            let requetes = Arc::new(Mutex::new(Vec::new()));
            let arret = Arc::new(AtomicBool::new(false));
            let (vues, stop) = (Arc::clone(&requetes), Arc::clone(&arret));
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
                                if let Ok(v) = serde_json::from_str::<Value>(&corps[..taille]) {
                                    vues.lock().unwrap_or_else(|e| e.into_inner()).push(v);
                                }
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
            HoteFictif { addr, url: format!("http://{addr}/mcp"), requetes, arret }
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

    fn requete(ws: &Path, agent: &str) -> RunRequest {
        RunRequest {
            runner: Runner::Claude,
            generic: None,
            prompt: "salut".into(),
            agent: Some(agent.to_string()),
            session_id: None,
            auto_resume: true,
            model: None,
            provider: None,
            cwd: None,
            workspace: ws.to_path_buf(),
        }
    }

    fn heberger(ws: &Path, agent: &str, url: &str) -> Lease {
        let bail = owners::acquire_host(ws, "claude", agent, "host-routed").unwrap();
        bail.edit(|h| h.url = Some(url.to_string()));
        bail
    }

    #[test]
    fn une_tache_routee_reussie_envoie_finished_ok_avec_routed_to() {
        let ws = TempWs::new("ok");
        let agent = nom("ok");
        let hote = HoteFictif::nouveau(
            r#"{"jsonrpc":"2.0","id":1,"result":{"structuredContent":{"reply":"echo:salut","sessionId":"s-1"}}}"#,
        );
        let _bail = heberger(&ws.0, &agent, &hote.url);
        let (tx, rx) = mpsc::channel::<Finished>();

        start(2, requete(&ws.0, &agent), "t-2".into(), tx, None, false, "salut".into()).unwrap();

        let finished = rx.recv_timeout(Duration::from_secs(5)).expect("résultat reçu");
        assert_eq!(finished.index, 2);
        assert!(finished.ok);
        assert_eq!(finished.json["taskId"], "t-2");
        assert_eq!(finished.json["result"], "echo:salut");
        assert_eq!(finished.json["sessionId"], "s-1");
        assert_eq!(finished.json["routedTo"]["url"], hote.url);
        assert_eq!(finished.json["routedTo"]["instance"], owners::instance_name());
        assert_eq!(hote.requetes.lock().unwrap_or_else(|e| e.into_inner()).len(), 1);
    }

    #[test]
    fn une_erreur_de_l_hote_reste_une_erreur_routee_sans_repli() {
        let ws = TempWs::new("err-hote");
        let agent = nom("err");
        let hote = HoteFictif::nouveau(
            r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32000,"message":"AGENT_BUSY: occupé"}}"#,
        );
        let _bail = heberger(&ws.0, &agent, &hote.url);
        let (tx, rx) = mpsc::channel::<Finished>();

        start(0, requete(&ws.0, &agent), "t-err".into(), tx, None, false, "salut".into()).unwrap();

        let finished = rx.recv_timeout(Duration::from_secs(5)).expect("erreur reçue");
        assert!(!finished.ok);
        assert_eq!(finished.json["taskId"], "t-err");
        assert_eq!(finished.json["error"], "AGENT_BUSY: occupé");
        assert_eq!(finished.json["routedTo"]["url"], hote.url);
        assert_eq!(hote.requetes.lock().unwrap_or_else(|e| e.into_inner()).len(), 1);
    }

    #[test]
    fn verify_sur_une_tache_routee_conserve_le_resultat_et_annote_l_erreur() {
        let ws = TempWs::new("verify");
        let agent = nom("verify");
        let hote = HoteFictif::nouveau(
            r#"{"jsonrpc":"2.0","id":1,"result":{"structuredContent":{"reply":"réponse brute"}}}"#,
        );
        let _bail = heberger(&ws.0, &agent, &hote.url);
        std::fs::create_dir_all(ws.0.join("templates")).unwrap();
        std::fs::write(ws.0.join("templates").join("verifier.json"), "{invalide").unwrap();
        let (tx, rx) = mpsc::channel::<Finished>();

        start(1, requete(&ws.0, &agent), "t-verif".into(), tx, None, true, "salut".into()).unwrap();

        let finished = rx.recv_timeout(Duration::from_secs(5)).expect("résultat vérifié reçu");
        assert!(finished.ok);
        assert_eq!(finished.json["result"], "réponse brute");
        assert!(finished.json["verified"].is_null());
        assert!(
            finished.json["verifiedError"].as_str().unwrap().contains("vérification impossible")
        );
    }

    #[test]
    fn un_hote_injoignable_bascule_en_on_demand_et_refuse_un_agent_absent() {
        let ws = TempWs::new("injoignable");
        let agent = nom("absent");
        let _bail = heberger(&ws.0, &agent, "http://127.0.0.1:1/mcp");
        let (tx, rx) = mpsc::channel::<Finished>();

        start(0, requete(&ws.0, &agent), "t-repli".into(), tx, None, false, "salut".into())
            .unwrap();

        let finished = rx.recv_timeout(Duration::from_secs(5)).expect("repli reçu");
        assert!(!finished.ok);
        assert_eq!(finished.json["taskId"], "t-repli");
        assert!(finished.json["error"].as_str().unwrap().contains("INVALID_AGENT"));
        assert!(finished.json.get("routedTo").is_none());
    }

    #[test]
    fn on_demand_execute_journalise_et_libere_le_bail_quand_le_plan_echoue() {
        let ws = TempWs::new("ondemand");
        let agent = nom("ondemand");
        let settings = claude_settings_path(&ws.0, &agent);
        std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
        std::fs::write(&settings, "{invalide").unwrap();

        let req = requete(&ws.0, &agent);
        let (json, ok) = on_demand(&req, None, Instant::now());

        assert!(!ok);
        assert!(json["error"].as_str().unwrap().contains("INVALID_AGENT"));
        assert_eq!(owners::holder_of(&ws.0, "claude", &agent), None, "bail libéré");
        let entries = history::read(&ws.0, "claude", &agent, 5, None).unwrap();
        assert_eq!(entries.len(), 1);
        assert!(!entries[0].ok());
    }
}
