//! Analyse du flux JSONL de `opencode run --format json`.
//!
//! Chaque ligne JSON émise par OpenCode contient `type`, `sessionID` (ex. `ses_…`) et `part` :
//! - `{"type":"step_start","sessionID":"ses_…","part":{…}}`
//! - `{"type":"text","sessionID":"ses_…","part":{"type":"text","text":"…"}}`
//! - `{"type":"tool_use","sessionID":"ses_…","part":{…}}`
//! - `{"type":"step_finish","sessionID":"ses_…","part":{…}}`
//! - `{"type":"error","sessionID":"ses_…","error":{…}}`

use crate::process::ProcOutput;
use crate::runners::RunResult;
use crate::runners::end::end_error;
use crate::runners::text::{join_raw, tail};
use serde_json::Value;
use std::time::Duration;

/// Transforme la sortie d'`opencode run --format json` en résultat de run.
pub fn parse(out: &ProcOutput, timeout: Duration, model: Option<String>) -> RunResult {
    let raw = join_raw(out);
    let parsed = parse_stream(&out.stdout);
    if let Some(error) = end_error(out, timeout) {
        return RunResult {
            error: Some(error),
            raw,
            session_id: parsed.session_id,
            model,
            exit_code: out.code,
            ..Default::default()
        };
    }

    if !parsed.saw_json {
        return from_plain_output(out, raw, model);
    }

    let is_error = parsed.error.is_some() || !out.code.is_none_or(|c| c == 0);
    if !is_error {
        return RunResult {
            result: parsed.text,
            session_id: parsed.session_id,
            raw,
            model,
            error: None,
            exit_code: out.code,
        };
    }

    let base = parsed
        .error
        .filter(|s| !s.trim().is_empty())
        .or_else(|| (!out.stderr.trim().is_empty()).then(|| tail(out.stderr.trim(), 800)))
        .or_else(|| (!parsed.text.trim().is_empty()).then(|| tail(&parsed.text, 800)))
        .unwrap_or_else(|| {
            let code = out.code.map_or("?".to_string(), |c| c.to_string());
            format!("code de sortie {code}")
        });
    let detail = with_actionable_hint(tail(&base, 800));
    RunResult {
        error: Some(format!("OPENCODE_ERROR: {detail}")),
        result: parsed.text,
        raw,
        session_id: parsed.session_id,
        model,
        exit_code: out.code,
    }
}

#[derive(Default)]
struct StreamSummary {
    saw_json: bool,
    session_id: Option<String>,
    text: String,
    error: Option<String>,
}

fn parse_stream(stdout: &str) -> StreamSummary {
    let mut sum = StreamSummary::default();
    let mut texts: Vec<String> = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('{') {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        if !v.is_object() {
            continue;
        }
        sum.saw_json = true;
        if let Some(sid) = extract_session_id(&v) {
            sum.session_id = Some(sid);
        }
        if let Some(err) = extract_error(&v) {
            sum.error = Some(err);
        }
        if let Some(chunk) = extract_text(&v) {
            texts.push(chunk);
        }
    }
    sum.text = texts.join("");
    sum
}

fn extract_session_id(v: &Value) -> Option<String> {
    for ptr in ["/sessionID", "/part/sessionID", "/session_id", "/sessionId"] {
        if let Some(s) = v.pointer(ptr).and_then(Value::as_str).filter(|s| !s.is_empty()) {
            return Some(s.to_string());
        }
    }
    None
}

fn extract_text(v: &Value) -> Option<String> {
    let event_type = v.get("type").and_then(Value::as_str);
    if event_type == Some("text") {
        if let Some(t) = v.pointer("/part/text").and_then(Value::as_str) {
            return Some(t.to_string());
        }
    }
    // Repli : événement sans `type: "text"` mais portant `part.text` (type `part.type == "text"`),
    // ou enveloppe JSON unique (`result` / `text`).
    if v.pointer("/part/type").and_then(Value::as_str) == Some("text") {
        if let Some(t) = v.pointer("/part/text").and_then(Value::as_str) {
            return Some(t.to_string());
        }
    }
    if event_type.is_none() || event_type == Some("result") {
        if let Some(t) = v
            .get("result")
            .or_else(|| v.get("text"))
            .or_else(|| v.pointer("/part/text"))
            .and_then(Value::as_str)
        {
            return Some(t.to_string());
        }
    }
    None
}

fn extract_error(v: &Value) -> Option<String> {
    let is_err_event = v.get("type").and_then(Value::as_str) == Some("error")
        || v.get("is_error").and_then(Value::as_bool).unwrap_or(false);
    if let Some(err) =
        v.get("error").filter(|e| !e.is_null() && **e != Value::Bool(false) && **e != "")
    {
        return Some(format_error_value(err));
    }
    if is_err_event {
        if let Some(msg) = v
            .pointer("/part/message")
            .or_else(|| v.get("message"))
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
        {
            return Some(msg.to_string());
        }
        return Some("erreur retournée par OpenCode".into());
    }
    None
}

fn format_error_value(err: &Value) -> String {
    if let Some(s) = err.as_str() {
        return s.to_string();
    }
    let name = err.get("name").and_then(Value::as_str).unwrap_or("");
    let msg = err
        .pointer("/data/message")
        .or_else(|| err.get("message"))
        .and_then(Value::as_str)
        .unwrap_or("");
    match (name.is_empty(), msg.is_empty()) {
        (false, false) => format!("{name}: {msg}"),
        (true, false) => msg.to_string(),
        (false, true) => name.to_string(),
        (true, true) => err.to_string(),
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

const EXHAUST_PHRASES: &[&str] = &[
    "free usage limit",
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
    "endpoint unavailable",
    "overloaded",
];

/// Vrai si le résultat échoue à cause d'un épuisement de quota, d'un 429 ou d'un endpoint saturé.
pub fn is_exhausted(result: &RunResult) -> bool {
    let Some(err) = result.error.as_deref() else {
        return false;
    };
    let hay = format!("{err}\n{}", result.raw).to_ascii_lowercase();
    EXHAUST_PHRASES.iter().any(|p| hay.contains(p))
}

fn with_actionable_hint(detail: String) -> String {
    let low = detail.to_ascii_lowercase();
    let hint = if EXHAUST_PHRASES.iter().any(|p| low.contains(p)) {
        Some(
            "quota ou limite de débit OpenCode atteinte — attendez le reset, configurez `fallbackModels` ou basculez vers un autre provider.",
        )
    } else if low.contains("api key")
        || low.contains("unauthorized")
        || low.contains("unauthenticated")
        || low.contains("not logged in")
        || low.contains("providerautherror")
    {
        Some(
            "identifiants fournisseur manquants — lancez `opencode auth login` ou renseignez la clé API dans `.env`.",
        )
    } else if low.contains("model not found")
        || low.contains("unknown model")
        || low.contains("invalid model")
        || low.contains("providermodelnotfounderror")
    {
        Some(
            "modèle inconnu — exécutez `opencode models` pour lister les identifiants `provider/model` valides.",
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
    fn parses_jsonl_stream_text_and_session_id() {
        let stream = concat!(
            r#"{"type":"step_start","timestamp":1,"sessionID":"ses_abc123","part":{"type":"step-start"}}"#,
            "\n",
            r#"{"type":"text","timestamp":2,"sessionID":"ses_abc123","part":{"type":"text","text":"Bonjour "}}"#,
            "\n",
            r#"{"type":"text","timestamp":3,"sessionID":"ses_abc123","part":{"type":"text","text":"le monde"}}"#,
            "\n",
            r#"{"type":"step_finish","timestamp":4,"sessionID":"ses_abc123","part":{"type":"step-finish"}}"#,
            "\n"
        );
        let r = parse(&out(stream, "", 0), Duration::from_secs(10), Some("openai/gpt-5".into()));
        assert_eq!(r.result, "Bonjour le monde");
        assert_eq!(r.session_id.as_deref(), Some("ses_abc123"));
        assert_eq!(r.model.as_deref(), Some("openai/gpt-5"));
        assert!(r.error.is_none());
    }

    #[test]
    fn parses_error_event_with_actionable_hint() {
        let stream = r#"{"type":"error","sessionID":"ses_err","error":{"name":"ProviderModelNotFoundError","data":{"message":"Model not found: foo/bar"}}}"#;
        let r = parse(&out(stream, "", 1), Duration::from_secs(10), None);
        let err = r.error.unwrap();
        assert!(err.starts_with("OPENCODE_ERROR:"), "{err}");
        assert!(err.contains("foo/bar") && err.contains("opencode models"), "{err}");
        assert_eq!(r.session_id.as_deref(), Some("ses_err"));
    }

    #[test]
    fn plain_stderr_on_nonzero_exit_reports_exit_code() {
        let r = parse(&out("", "Session not found: ses_old", 1), Duration::from_secs(10), None);
        let err = r.error.unwrap();
        assert!(err.starts_with("EXIT_CODE_1:"), "{err}");
        assert!(err.contains("Session not found"), "{err}");
    }

    #[test]
    fn detects_rate_limit_and_exhaustion_with_hint() {
        let stream = r#"{"type":"error","sessionID":"ses_429","error":{"name":"RateLimitError","data":{"message":"Free usage limit reached (HTTP 429)"}}}"#;
        let r =
            parse(&out(stream, "", 1), Duration::from_secs(10), Some("opencode/big-pickle".into()));
        assert!(is_exhausted(&r));
        let err = r.error.unwrap();
        assert!(err.contains("fallbackModels"), "{err}");

        let ok = parse(
            &out(
                r#"{"type":"text","sessionID":"ses_1","part":{"type":"text","text":"ok"}}"#,
                "",
                0,
            ),
            Duration::from_secs(10),
            None,
        );
        assert!(!is_exhausted(&ok));
    }
}
