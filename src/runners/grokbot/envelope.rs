//! Enveloppe JSON de `grokbot -p <prompt> --output-format json`.

use crate::process::ProcOutput;
use crate::runners::RunResult;
use crate::runners::claude::envelope::last_object;
use crate::runners::end::end_error;
use crate::runners::text::{join_raw, tail};
use serde_json::Value;
use std::time::Duration;

const EXHAUST_PHRASES: &[&str] = &[
    "rate limit",
    "rate_limit",
    "ratelimit",
    "too many requests",
    "http 429",
    "status 429",
    "429 ",
    "resource_exhausted",
    "quota exceeded",
    "quota_exceeded",
    "insufficient credits",
    "credits exhausted",
    "service unavailable",
    "http 503",
    "status 503",
    "overloaded",
];

pub fn is_exhausted(result: &RunResult) -> bool {
    let Some(err) = result.error.as_deref() else {
        return false;
    };
    contains_exhaust_phrase(err) || contains_exhaust_phrase(&result.raw)
}

fn contains_exhaust_phrase(text: &str) -> bool {
    if text.is_empty() {
        return false;
    }
    let low = text.to_ascii_lowercase();
    EXHAUST_PHRASES.iter().any(|p| low.contains(p))
}

pub fn parse(out: &ProcOutput, timeout: Duration, model: Option<String>) -> RunResult {
    let raw = join_raw(out);
    let envelope = last_object(&out.stdout);
    let session_id = envelope.as_ref().and_then(extract_session_id);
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
    let text = ["result", "response", "text", "reply", "output", "content", "message"]
        .iter()
        .find_map(|k| v.get(*k).and_then(Value::as_str))
        .unwrap_or("")
        .to_string();
    let is_error = v.get("is_error").and_then(Value::as_bool).unwrap_or(false)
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
        error: Some(format!("GROKBOT_ERROR: {detail}")),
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
    if !text.is_empty() {
        return tail(text, 800);
    }
    tail(stderr.trim(), 800)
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
    let base = if !out.stderr.trim().is_empty() {
        tail(out.stderr.trim(), 800)
    } else {
        tail(out.stdout.trim(), 800)
    };
    let hint = with_actionable_hint(base);
    RunResult {
        error: Some(format!("EXIT_CODE_{code}: {hint}")),
        raw,
        model,
        exit_code: out.code,
        ..Default::default()
    }
}

fn extract_session_id(v: &Value) -> Option<String> {
    ["session_id", "sessionId", "sessionID", "conversation_id"]
        .iter()
        .find_map(|k| v.get(*k).and_then(Value::as_str))
        .filter(|s| !s.is_empty())
        .map(String::from)
}

fn with_actionable_hint(detail: String) -> String {
    let low = detail.to_ascii_lowercase();
    let hint = if EXHAUST_PHRASES.iter().any(|p| low.contains(p)) {
        Some(
            "limite de débit ou quota Grokbot atteinte — configurez `fallbackModels` ou réessayez plus tard.",
        )
    } else if low.contains("api key")
        || low.contains("unauthorized")
        || low.contains("unauthenticated")
        || low.contains("xai_api_key")
        || low.contains("grok_api_key")
    {
        Some(
            "clé xAI manquante ou invalide — renseignez `XAI_API_KEY` dans `.env` ou l'environnement de l'agent.",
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
    fn parses_result_session_and_rate_limit() {
        let r = parse(
            &out(r#"{"result":"salut","session_id":"gb-42"}"#, "", 0),
            Duration::from_secs(5),
            Some("grok-4".into()),
        );
        assert_eq!(r.result, "salut");
        assert_eq!(r.session_id.as_deref(), Some("gb-42"));
        assert!(r.error.is_none());

        let r429 = parse(
            &out(r#"{"is_error":true,"error":{"message":"HTTP 429 rate limit exceeded"}}"#, "", 1),
            Duration::from_secs(5),
            None,
        );
        assert!(is_exhausted(&r429));
        assert!(r429.error.unwrap().contains("fallbackModels"));
    }

    #[test]
    fn parses_alternative_text_and_session_fields() {
        let r = parse(
            &out(r#"{"response":"ok","conversation_id":"conv-7"}"#, "", 0),
            Duration::from_secs(5),
            None,
        );
        assert_eq!(r.result, "ok");
        assert_eq!(r.session_id.as_deref(), Some("conv-7"));
        assert!(r.error.is_none());

        let r2 = parse(
            &out(r#"{"reply":"yo","sessionID":"sid-9"}"#, "", 0),
            Duration::from_secs(5),
            None,
        );
        assert_eq!(r2.result, "yo");
        assert_eq!(r2.session_id.as_deref(), Some("sid-9"));
    }

    #[test]
    fn handles_plain_stdout_and_api_key_error_hint() {
        let ok_plain = parse(&out("réponse brute\n", "", 0), Duration::from_secs(5), None);
        assert_eq!(ok_plain.result, "réponse brute");
        assert!(ok_plain.error.is_none());

        let err_plain = parse(
            &out("", "401 Unauthorized: invalid XAI_API_KEY", 1),
            Duration::from_secs(5),
            None,
        );
        let msg = err_plain.error.as_deref().unwrap();
        assert!(msg.contains("EXIT_CODE_1"), "{msg}");
        assert!(msg.contains("XAI_API_KEY"), "{msg}");
        assert!(!is_exhausted(&err_plain));
    }

    #[test]
    fn handles_timeout_without_marking_exhausted() {
        let timed_out = ProcOutput {
            stdout: String::new(),
            stderr: String::new(),
            code: None,
            end: End::TimedOut,
        };
        let r = parse(&timed_out, Duration::from_secs(30), Some("grok-4".into()));
        assert!(r.error.as_deref().is_some_and(|e| e.contains("TIMEOUT")));
        assert!(!is_exhausted(&r));
    }
}
