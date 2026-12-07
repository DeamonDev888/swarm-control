//! Interprétation de la sortie de `hermes chat`.

use super::hints::hint_for;
use super::session_id::{find_session_id, strip_session_line};
use crate::process::ProcOutput;
use crate::runners::end::end_error;
use crate::runners::text::{join_raw, tail};
use crate::runners::{RunRequest, RunResult};
use std::time::Duration;

pub fn from_output(
    req: &RunRequest,
    out: &ProcOutput,
    timeout: Duration,
    resume: Option<&str>,
) -> RunResult {
    let raw = join_raw(out);
    let model = resolved_model(req);
    // L'identifiant de session sort sur stderr (ou, selon la version, stdout).
    let session_id = find_session_id(&out.stderr)
        .or_else(|| find_session_id(&out.stdout))
        .or_else(|| resume.map(String::from));
    if let Some(error) = end_error(out, timeout) {
        return RunResult {
            error: Some(error),
            raw,
            session_id,
            model,
            exit_code: out.code,
            ..Default::default()
        };
    }
    let text = strip_reasoning(&strip_session_line(&out.stdout)).trim().to_string();
    if out.code == Some(0) {
        return RunResult {
            result: text,
            session_id,
            raw,
            model,
            exit_code: out.code,
            ..Default::default()
        };
    }
    RunResult {
        error: Some(failure(req, out, &text)),
        result: text,
        raw,
        session_id,
        model,
        exit_code: out.code,
    }
}

/// Retire les blocs de raisonnement interne émis par certains modèles/runners Hermes
/// (`<think>...</think>` ou cadre `┌─ Reasoning ... └────┘`) de la réponse finale.
/// La sortie complète reste toujours intacte dans `RunResult::raw`.
pub(crate) fn strip_reasoning(text: &str) -> String {
    let without_think = strip_think_tags(text);
    strip_reasoning_boxes(&without_think)
}

fn strip_think_tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("<think>") {
        out.push_str(&rest[..start]);
        if let Some(end_rel) = rest[start + 7..].find("</think>") {
            rest = &rest[start + 7 + end_rel + 8..];
        } else {
            // Balise non fermée : on conserve le reste tel quel pour ne rien perdre.
            out.push_str(&rest[start..]);
            return out;
        }
    }
    out.push_str(rest);
    out
}

fn strip_reasoning_boxes(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut out: Vec<&str> = Vec::with_capacity(lines.len());
    let mut i = 0;
    while i < lines.len() {
        let trimmed = lines[i].trim_start();
        let is_box_start = (trimmed.starts_with("┌─") || trimmed.starts_with("╭─"))
            && trimmed.contains("Reasoning");
        if is_box_start {
            // Cherche la ligne de fermeture correspondante (`└─` ou `╰─`).
            if let Some(close_rel) = lines[i + 1..].iter().position(|l| {
                let t = l.trim_start();
                t.starts_with("└─") || t.starts_with("╰─")
            }) {
                i = i + 1 + close_rel + 1;
                continue;
            }
            // Cadre sans ligne de fermeture : retirer au moins l'en-tête décoratif.
            i += 1;
            continue;
        }
        out.push(lines[i]);
        i += 1;
    }
    out.join("\n")
}

fn resolved_model(req: &RunRequest) -> Option<String> {
    if let Some(m) = req.model.clone().filter(|s| !s.trim().is_empty()) {
        return Some(m);
    }
    let agent = req.agent.as_deref()?;
    let config_path = crate::agents::hermes_profile_dir(agent).join("config.yaml");
    let yaml = std::fs::read_to_string(config_path).ok()?;
    crate::agents::hermes_yaml_model(&yaml)
}

/// Code non nul = échec, même avec du texte sur stdout : Hermes y met alors le
/// message d'erreur du fournisseur (crédits épuisés, 401…).
fn failure(req: &RunRequest, out: &ProcOutput, text: &str) -> String {
    let code = out.code.map_or("?".to_string(), |c| c.to_string());
    let detail = if text.is_empty() { tail(out.stderr.trim(), 800) } else { tail(text, 800) };
    let mut error = format!("EXIT_CODE_{code}: {detail}");
    if let Some(hint) = hint_for(&format!("{text}\n{}", out.stderr), req.agent.as_deref()) {
        error.push_str(&format!("\n→ {hint}"));
    }
    error
}

#[cfg(test)]
mod tests {
    use super::from_output;
    use crate::agents::Runner;
    use crate::process::{End, ProcOutput};
    use crate::runners::RunRequest;
    use std::path::PathBuf;
    use std::time::Duration;

    fn req(agent: Option<&str>) -> RunRequest {
        RunRequest {
            runner: Runner::Hermes,
            generic: None,
            prompt: "bonjour".into(),
            agent: agent.map(String::from),
            session_id: None,
            auto_resume: true,
            model: None,
            provider: None,
            cwd: None,
            workspace: PathBuf::from("."),
        }
    }

    fn out(stdout: &str, stderr: &str, code: Option<i32>, end: End) -> ProcOutput {
        ProcOutput { stdout: stdout.into(), stderr: stderr.into(), code, end }
    }

    #[test]
    fn succes_extrait_session_sur_stderr_et_nettoie_stdout() {
        let o = out(
            "\n  réponse utile  \nsession_id: sur_stdout\n",
            "log\nsession_id: 20260628_114351_3fa469\n",
            Some(0),
            End::Exited,
        );
        let res = from_output(&req(Some("atlas")), &o, Duration::from_secs(30), None);
        assert!(res.error.is_none());
        assert_eq!(res.result, "réponse utile");
        assert_eq!(res.session_id.as_deref(), Some("20260628_114351_3fa469"));
        assert!(res.raw.contains("réponse utile"));
        assert!(res.raw.contains("--- STDERR ---"));

        let mut with_model = req(None);
        with_model.model = Some("claude-opus-4-7".into());
        let res_m = from_output(&with_model, &o, Duration::from_secs(30), None);
        assert_eq!(res_m.model.as_deref(), Some("claude-opus-4-7"));
    }

    #[test]
    fn succes_replie_sur_session_stdout_puis_resume() {
        let depuis_stdout = out("bonjour\nsession_id: local-18e0ab\n", "   ", Some(0), End::Exited);
        let r1 = from_output(&req(None), &depuis_stdout, Duration::from_secs(10), Some("ancien"));
        assert!(r1.error.is_none());
        assert_eq!(r1.result, "bonjour");
        assert_eq!(r1.session_id.as_deref(), Some("local-18e0ab"));
        assert!(!r1.raw.contains("--- STDERR ---"));

        let sans_marqueur = out("suite", "", Some(0), End::Exited);
        let r2 =
            from_output(&req(None), &sans_marqueur, Duration::from_secs(10), Some("reprise-99"));
        assert_eq!(r2.session_id.as_deref(), Some("reprise-99"));

        let r3 = from_output(&req(None), &sans_marqueur, Duration::from_secs(10), None);
        assert_eq!(r3.session_id, None);
    }

    #[test]
    fn fin_anormale_propage_erreur_et_session() {
        let timed_out = out("partiel", "session_id: sess-timeout\n", None, End::TimedOut);
        let r_to = from_output(&req(Some("a")), &timed_out, Duration::from_secs(45), None);
        assert_eq!(r_to.error.as_deref(), Some("TIMEOUT: arrêté après 45s."));
        assert!(r_to.result.is_empty());
        assert_eq!(r_to.session_id.as_deref(), Some("sess-timeout"));
        assert!(r_to.raw.contains("partiel"));

        let killed = out("", "", None, End::Killed);
        let r_kill = from_output(&req(None), &killed, Duration::from_secs(10), Some("sess-k"));
        assert_eq!(r_kill.error.as_deref(), Some("KILLED: arrêté par run_control."));
        assert_eq!(r_kill.session_id.as_deref(), Some("sess-k"));

        let cancelled = out("", "", None, End::Cancelled);
        let r_can = from_output(&req(None), &cancelled, Duration::from_secs(10), None);
        assert_eq!(r_can.error.as_deref(), Some("CANCELLED: requête annulée par le client."));
    }

    #[test]
    fn echec_code_non_nul_privilegie_stdout_puis_stderr_et_ajoute_indice() {
        let err_stdout =
            out("HTTP 401 No usable credentials found\n", "bruit", Some(1), End::Exited);
        let r1 = from_output(&req(Some("mon_bot")), &err_stdout, Duration::from_secs(10), None);
        let err1 = r1.error.as_deref().unwrap();
        assert!(err1.starts_with("EXIT_CODE_1: HTTP 401 No usable credentials found"), "{err1}");
        assert!(err1.contains("\n→ les credentials Hermes sont par profil"), "{err1}");
        assert!(err1.contains("hermes -p mon_bot auth add"), "{err1}");
        assert_eq!(r1.result, "HTTP 401 No usable credentials found");

        let err_stderr = out(
            "session_id: sess-err\n",
            "Billing or credits exhausted sur le fournisseur",
            Some(2),
            End::Exited,
        );
        let r2 = from_output(&req(None), &err_stderr, Duration::from_secs(10), None);
        let err2 = r2.error.as_deref().unwrap();
        assert!(err2.starts_with("EXIT_CODE_2: Billing or credits exhausted"), "{err2}");
        assert!(err2.contains("\n→ crédits du fournisseur épuisés"), "{err2}");
        assert_eq!(r2.session_id.as_deref(), Some("sess-err"));
        assert!(r2.result.is_empty());

        let sans_code = out("panne", "", None, End::Exited);
        let r3 = from_output(&req(None), &sans_code, Duration::from_secs(10), None);
        assert_eq!(r3.error.as_deref(), Some("EXIT_CODE_?: panne"));
    }

    #[test]
    fn echec_tronque_le_detail_a_huit_cents_octets() {
        let long = "a".repeat(1200);
        let o = out(&long, "", Some(1), End::Exited);
        let res = from_output(&req(None), &o, Duration::from_secs(10), None);
        let err = res.error.unwrap();
        let detail = err.strip_prefix("EXIT_CODE_1: ").unwrap();
        assert!(detail.starts_with('…'), "{detail}");
        assert_eq!(detail.len(), '…'.len_utf8() + 800);
    }

    #[test]
    fn succes_nettoie_les_blocs_reasoning_et_think_tout_en_gardant_raw() {
        let with_box = "\
┌─ Reasoning ───────────────────┐
│ Réflexion interne secrète     │
└───────────────────────────────┘

Réponse finale propre.";
        let o = out(with_box, "", Some(0), End::Exited);
        let res = from_output(&req(None), &o, Duration::from_secs(10), None);
        assert_eq!(res.result, "Réponse finale propre.");
        assert!(res.raw.contains("Réflexion interne secrète"));

        let with_think = "<think>calcul interne</think>\nVerdict: LONG";
        let o2 = out(with_think, "", Some(0), End::Exited);
        let res2 = from_output(&req(None), &o2, Duration::from_secs(10), None);
        assert_eq!(res2.result, "Verdict: LONG");
    }
}
