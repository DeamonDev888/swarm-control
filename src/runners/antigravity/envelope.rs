//! Enveloppe JSON de `agy -p <prompt> --output-format json`.

use crate::process::ProcOutput;
use crate::runners::RunResult;
use crate::runners::claude::envelope::last_object;
use crate::runners::end::end_error;
use crate::runners::text::{join_raw, tail};
use serde_json::Value;
use std::time::Duration;

/// Transforme la sortie d'`agy` en résultat de run.
pub fn parse(out: &ProcOutput, timeout: Duration, model: Option<String>) -> RunResult {
    let raw = join_raw(out);
    let envelope = last_object(&out.stdout);
    let session_id = envelope.as_ref().and_then(conversation_id);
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
    match envelope {
        Some(v) => from_envelope(&v, out, raw, session_id, model),
        None => from_plain_output(out, raw, model),
    }
}

fn from_envelope(
    v: &Value,
    out: &ProcOutput,
    raw: String,
    session_id: Option<String>,
    model: Option<String>,
) -> RunResult {
    let text = v
        .get("result")
        .or_else(|| v.get("response"))
        .or_else(|| v.get("text"))
        .or_else(|| v.get("reply"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let is_error = v.get("is_error").and_then(Value::as_bool).unwrap_or(false)
        || v.get("status").and_then(Value::as_str) == Some("ERROR")
        || v.get("error").is_some_and(|e| !e.is_null() && e != &Value::Bool(false) && e != "");
    if !is_error && out.code.is_none_or(|c| c == 0) {
        return RunResult {
            result: text,
            session_id,
            raw,
            model,
            error: None,
            exit_code: out.code,
        };
    }
    let detail = with_actionable_hint(error_detail(v, &text, &out.stderr));
    RunResult {
        error: Some(format!("ANTIGRAVITY_ERROR: {detail}")),
        result: text,
        raw,
        session_id,
        model,
        exit_code: out.code,
    }
}

fn error_detail(v: &Value, text: &str, stderr: &str) -> String {
    if let Some(msg) = v
        .get("error")
        .and_then(|e| e.as_str().or_else(|| e.get("message").and_then(Value::as_str)))
        .filter(|s| !s.trim().is_empty())
    {
        return tail(msg, 800);
    }
    if let Some(agy_err) = parse_stderr_agy_error(stderr) {
        return tail(&agy_err, 800);
    }
    if !text.is_empty() {
        return tail(text, 800);
    }
    tail(stderr.trim(), 800)
}

fn parse_stderr_agy_error(stderr: &str) -> Option<String> {
    for line in stderr.lines().rev() {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix("AGY_ERROR:") else {
            continue;
        };
        let Ok(v) = serde_json::from_str::<Value>(rest.trim()) else {
            continue;
        };
        let msg =
            v.get("short_error").or_else(|| v.get("message")).and_then(Value::as_str).unwrap_or("");
        let status = v.get("status").and_then(Value::as_str).unwrap_or("");
        let reason = v.get("reason").and_then(Value::as_str).unwrap_or("");
        let mut parts = Vec::new();
        if !msg.is_empty() {
            parts.push(msg.to_string());
        }
        if !status.is_empty() || !reason.is_empty() {
            parts.push(format!(
                "[{status}{}{reason}]",
                if !status.is_empty() && !reason.is_empty() { "/" } else { "" }
            ));
        }
        if !parts.is_empty() {
            return Some(parts.join(" "));
        }
    }
    None
}

fn with_actionable_hint(detail: String) -> String {
    let low = detail.to_ascii_lowercase();
    let hint = if low.contains("resource_exhausted")
        || low.contains("quota")
        || low.contains("credit")
    {
        Some(
            "crédits ou quota épuisés — vérifiez `/credits` dans agy ou passez sur un modèle éco (ex. `gemini-4-carbon-low`).",
        )
    } else if low.contains("unauthenticated")
        || low.contains("not logged in")
        || low.contains("please login")
    {
        Some("compte Google Antigravity non connecté — lancez `agy` pour authentifier le profil.")
    } else if low.contains("unknown model") || low.contains("invalid model") {
        Some("modèle inconnu — exécutez `agy models` pour voir les identifiants valides.")
    } else if low.contains("print_timeout")
        || low.contains("print timeout")
        || low.contains("deadline_exceeded")
    {
        Some(
            "délai d'exécution agy dépassé — augmentez `AGENT_TIMEOUT_MS` ou choisissez un modèle plus rapide.",
        )
    } else {
        None
    };
    match hint {
        Some(h) if !detail.contains(h) => {
            if detail.is_empty() {
                h.to_string()
            } else {
                format!("{detail} ({h})")
            }
        }
        _ => detail,
    }
}

fn from_plain_output(out: &ProcOutput, raw: String, model: Option<String>) -> RunResult {
    if out.code == Some(0) && !out.stdout.trim().is_empty() {
        return RunResult {
            result: out.stdout.trim().to_string(),
            raw,
            model,
            exit_code: out.code,
            ..Default::default()
        };
    }
    let code = out.code.map_or("?".to_string(), |c| c.to_string());
    let base = parse_stderr_agy_error(&out.stderr).unwrap_or_else(|| tail(out.stderr.trim(), 800));
    let hint = with_actionable_hint(base);
    RunResult {
        error: Some(format!("EXIT_CODE_{code}: {hint}")),
        raw,
        model,
        exit_code: out.code,
        ..Default::default()
    }
}

fn conversation_id(v: &Value) -> Option<String> {
    ["conversation_id", "conversationId", "session_id", "sessionId"]
        .iter()
        .find_map(|k| v.get(*k).and_then(Value::as_str))
        .filter(|s| !s.is_empty())
        .map(String::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::process::End;

    fn out(stdout: &str, stderr: &str, code: i32) -> ProcOutput {
        ProcOutput {
            stdout: stdout.into(),
            stderr: stderr.into(),
            code: Some(code),
            end: End::Exited,
        }
    }

    #[test]
    fn parses_conversation_id_and_result() {
        let o = out(
            r#"{"type":"result","is_error":false,"result":"salut","conversation_id":"conv-42"}"#,
            "",
            0,
        );
        let r = parse(&o, Duration::from_secs(1), Some("gemini-pro".into()));
        assert_eq!(r.result, "salut");
        assert_eq!(r.session_id.as_deref(), Some("conv-42"));
        assert_eq!(r.model.as_deref(), Some("gemini-pro"));
        assert!(r.error.is_none());
    }

    #[test]
    fn parses_error_envelope() {
        let o = out(r#"{"is_error":true,"error":{"message":"Unknown model"}}"#, "", 1);
        let r = parse(&o, Duration::from_secs(1), None);
        let err = r.error.unwrap();
        assert!(err.contains("Unknown model") && err.contains("agy models"), "{err}");
    }

    #[test]
    fn missing_envelope_reports_exit_code() {
        let r = parse(&out("", "Conversation not found", 1), Duration::from_secs(1), None);
        assert!(r.error.unwrap().starts_with("EXIT_CODE_1"));
    }

    #[test]
    fn parses_real_agy_response_and_status_error() {
        let ok_out = out(
            r#"{"conversation_id":"c-1","status":"OK","response":"bonjour","error":""}"#,
            "",
            0,
        );
        let r = parse(&ok_out, Duration::from_secs(1), None);
        assert_eq!(r.result, "bonjour");
        assert_eq!(r.session_id.as_deref(), Some("c-1"));
        assert!(r.error.is_none());

        let err_out = out(
            r#"{"conversation_id":"c-2","status":"ERROR","response":"","error":"print timeout"}"#,
            "",
            0,
        );
        let r_err = parse(&err_out, Duration::from_secs(1), None);
        let err = r_err.error.unwrap();
        assert!(err.contains("print timeout") && err.contains("AGENT_TIMEOUT_MS"), "{err}");
        assert_eq!(r_err.session_id.as_deref(), Some("c-2"));
    }

    #[test]
    fn enriches_agy_error_for_credits_and_auth() {
        let quota_out = out(
            "",
            r#"AGY_ERROR: {"short_error":"Insufficient AI credits","status":"RESOURCE_EXHAUSTED","reason":"quota"}"#,
            1,
        );
        let r_quota = parse(&quota_out, Duration::from_secs(1), None);
        let err_q = r_quota.error.unwrap();
        assert!(err_q.contains("Insufficient AI credits") && err_q.contains("/credits"), "{err_q}");

        let auth_out = out(
            r#"{"conversation_id":"c-3","status":"ERROR","response":"","error":""}"#,
            r#"AGY_ERROR: {"short_error":"User not logged in","status":"UNAUTHENTICATED","reason":"auth"}"#,
            1,
        );
        let r_auth = parse(&auth_out, Duration::from_secs(1), None);
        let err_a = r_auth.error.unwrap();
        assert!(err_a.contains("User not logged in") && err_a.contains("Google"), "{err_a}");
    }
}
