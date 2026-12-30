//! Exécution d'un runner générique : résolution du binaire, construction de la
//! commande, exécution bornée via `crate::process`, et extraction texte ou JSON.

use super::spec::{PromptSpec, ResponseSpec, ResumeSpec, RunnerSpec, SessionStream};
use crate::process::{self, End, ProcOutput};
use crate::registry::LiveRun;
use crate::runners::claude::envelope::last_object;
use crate::runners::end::end_error;
use crate::runners::text::{join_raw, tail};
use crate::runners::{RunRequest, RunResult};
use litemcp::cancel::CancelToken;
use serde_json::Value;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

/// Plan d'invocation calculé avant le lancement du processus.
#[derive(Debug)]
struct Invocation {
    binary: PathBuf,
    args: Vec<String>,
    stdin_prompt: Option<String>,
    model: Option<String>,
}

/// Exécute un runner décrit par `spec` pour la demande `req`.
pub fn run(
    spec: &RunnerSpec,
    req: &RunRequest,
    live: &Arc<LiveRun>,
    resume: Option<&str>,
    cancel: Option<&CancelToken>,
) -> RunResult {
    let invocation = match build_invocation(spec, req, resume, &EnvLookup::from_env()) {
        Ok(inv) => inv,
        Err(err) => return RunResult::err(err),
    };
    let timeout = crate::config::default_timeout();
    let cmd = build_command(spec, req, &invocation);
    let output = match process::run(cmd, invocation.stdin_prompt.as_deref(), live, timeout, cancel)
    {
        Ok(out) => out,
        Err(e) => {
            return RunResult::err(format!(
                "Runner non disponible : lancement de '{}' impossible ({e}).",
                invocation.binary.display()
            ));
        }
    };
    parse_output(spec, &output, timeout, resume, invocation.model)
}

/// Source de résolution du binaire (env + PATH), injectable pour les tests unitaires.
struct EnvLookup<'a> {
    var: &'a dyn Fn(&str) -> Option<String>,
    path: Option<OsString>,
    windows: bool,
}

impl EnvLookup<'_> {
    fn from_env() -> EnvLookup<'static> {
        EnvLookup {
            var: &crate::config::var,
            path: std::env::var_os("PATH"),
            windows: cfg!(windows),
        }
    }
}

fn build_invocation(
    spec: &RunnerSpec,
    req: &RunRequest,
    resume: Option<&str>,
    lookup: &EnvLookup<'_>,
) -> Result<Invocation, String> {
    let requested_model =
        req.model.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
    let effective_model = match &spec.model {
        Some(m) => {
            let chosen = requested_model.or_else(|| m.default.clone());
            if m.required && chosen.is_none() {
                return Err(format!(
                    "INVALID_MODEL: le runner '{}' exige un modèle (`model`).",
                    spec.name
                ));
            }
            chosen
        }
        None => requested_model,
    };

    let binary = resolve_binary(spec, lookup)?;

    let mut args = spec.args.clone();
    if let (Some(m_spec), Some(m_val)) = (&spec.model, &effective_model) {
        args.push(m_spec.flag.clone());
        args.push(m_val.clone());
    }
    if let (Some(r_spec), Some(sid)) = (&spec.resume, resume) {
        match r_spec {
            ResumeSpec::Flag { flag } => {
                args.push(flag.clone());
                args.push(sid.to_string());
            }
            ResumeSpec::Args { args: tmpl } => {
                for a in tmpl {
                    args.push(a.replace("{session}", sid));
                }
            }
        }
    }
    let stdin_prompt = match &spec.prompt {
        PromptSpec::Arg => {
            args.push(req.prompt.clone());
            None
        }
        PromptSpec::Flag { flag } => {
            args.push(flag.clone());
            args.push(req.prompt.clone());
            None
        }
        PromptSpec::Stdin => Some(req.prompt.clone()),
    };

    Ok(Invocation { binary, args, stdin_prompt, model: effective_model })
}

/// Résout le binaire via `commandEnv` puis `command` (chemin direct ou `PATH`).
fn resolve_binary(spec: &RunnerSpec, lookup: &EnvLookup<'_>) -> Result<PathBuf, String> {
    if let Some(env_name) = &spec.command_env
        && let Some(val) =
            (lookup.var)(env_name).map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
    {
        return verify_or_find(&val, lookup).ok_or_else(|| {
            format!("Runner non disponible : binaire '{val}' introuvable (variable {env_name}).")
        });
    }
    verify_or_find(&spec.command, lookup).ok_or_else(|| {
        let hint =
            spec.command_env.as_deref().map(|v| format!(" (ou définis {v})")).unwrap_or_default();
        format!(
            "Runner non disponible : commande '{}' introuvable dans le PATH{hint}.",
            spec.command
        )
    })
}

fn verify_or_find(cmd: &str, lookup: &EnvLookup<'_>) -> Option<PathBuf> {
    let p = Path::new(cmd);
    if p.is_absolute() || p.components().count() > 1 {
        return p.is_file().then(|| p.to_path_buf());
    }
    let path_os = lookup.path.as_deref()?;
    let candidates: Vec<String> = if lookup.windows && p.extension().is_none() {
        vec![format!("{cmd}.exe"), format!("{cmd}.cmd"), format!("{cmd}.bat"), cmd.to_string()]
    } else {
        vec![cmd.to_string()]
    };
    for dir in std::env::split_paths(path_os) {
        for name in &candidates {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn build_command(spec: &RunnerSpec, req: &RunRequest, inv: &Invocation) -> Command {
    let mut cmd = process::command(&inv.binary);
    cmd.args(&inv.args).current_dir(req.working_dir());
    for (k, v) in &crate::config::get().dotenv() {
        cmd.env(k, v);
    }
    for (k, v) in &spec.env {
        cmd.env(k, v);
    }
    if let Some(name) = &req.agent {
        cmd.env("SWARM_AGENT_NAME", name);
    }
    cmd
}

/// Interprète la sortie du processus selon `spec.response`.
pub(super) fn parse_output(
    spec: &RunnerSpec,
    out: &ProcOutput,
    timeout: Duration,
    resume: Option<&str>,
    model: Option<String>,
) -> RunResult {
    let raw = join_raw(out);
    match &spec.response {
        ResponseSpec::Text { session_prefix, session_stream } => {
            parse_text(out, timeout, resume, model, raw, session_prefix.as_deref(), *session_stream)
        }
        ResponseSpec::Json { result_path, session_path, error_path } => parse_json(
            spec,
            out,
            timeout,
            resume,
            model,
            raw,
            result_path,
            session_path.as_deref(),
            error_path.as_deref(),
        ),
    }
}

fn parse_text(
    out: &ProcOutput,
    timeout: Duration,
    resume: Option<&str>,
    model: Option<String>,
    raw: String,
    session_prefix: Option<&str>,
    session_stream: SessionStream,
) -> RunResult {
    let extracted =
        session_prefix.and_then(|p| extract_session_from_streams(out, p, session_stream));
    if let Some(error) = end_error(out, timeout) {
        return RunResult {
            error: Some(error),
            raw,
            session_id: extracted.or_else(|| resume.map(String::from)),
            model,
            exit_code: out.code,
            ..Default::default()
        };
    }
    let text = match session_prefix {
        Some(p) => strip_prefix_lines(&out.stdout, p).trim().to_string(),
        None => out.stdout.trim().to_string(),
    };
    if out.end == End::Exited && out.code == Some(0) {
        return RunResult {
            result: text,
            session_id: extracted.or_else(|| resume.map(String::from)),
            error: None,
            raw,
            model,
            exit_code: out.code,
        };
    }
    let code = out.code.map_or("?".to_string(), |c| c.to_string());
    let detail = if text.is_empty() { tail(out.stderr.trim(), 800) } else { tail(&text, 800) };
    RunResult {
        error: Some(format!("EXIT_CODE_{code}: {detail}")),
        result: text,
        session_id: extracted,
        raw,
        model,
        exit_code: out.code,
    }
}

#[allow(clippy::too_many_arguments)]
fn parse_json(
    spec: &RunnerSpec,
    out: &ProcOutput,
    timeout: Duration,
    resume: Option<&str>,
    model: Option<String>,
    raw: String,
    result_path: &str,
    session_path: Option<&str>,
    error_path: Option<&str>,
) -> RunResult {
    let envelope = find_json_envelope(&out.stdout, result_path, error_path);
    let extracted = envelope.as_ref().and_then(|v| session_path.and_then(|p| pointer_string(v, p)));
    if let Some(error) = end_error(out, timeout) {
        return RunResult {
            error: Some(error),
            raw,
            session_id: extracted.or_else(|| resume.map(String::from)),
            model,
            exit_code: out.code,
            ..Default::default()
        };
    }
    let Some(v) = envelope else {
        if out.code == Some(0) {
            return RunResult {
                error: Some(format!(
                    "INVALID_JSON: sortie JSON attendue du runner '{}' invalide ou absente.",
                    spec.name
                )),
                raw,
                model,
                exit_code: out.code,
                ..Default::default()
            };
        }
        let code = out.code.map_or("?".to_string(), |c| c.to_string());
        let detail = if out.stderr.trim().is_empty() {
            tail(out.stdout.trim(), 800)
        } else {
            tail(out.stderr.trim(), 800)
        };
        return RunResult {
            error: Some(format!("EXIT_CODE_{code}: {detail}")),
            raw,
            model,
            exit_code: out.code,
            ..Default::default()
        };
    };

    let text = pointer_string(&v, result_path).unwrap_or_default();
    let err_value = error_path.and_then(|ep| extract_error_value(&v, ep));
    let is_error_flag = v.get("is_error").and_then(Value::as_bool).unwrap_or(false);
    if err_value.is_none() && !is_error_flag && out.code == Some(0) {
        return RunResult {
            result: text,
            session_id: extracted.or_else(|| resume.map(String::from)),
            error: None,
            raw,
            model,
            exit_code: out.code,
        };
    }
    let detail = err_value
        .map(|s| tail(&s, 800))
        .or_else(|| (!text.is_empty()).then(|| tail(&text, 800)))
        .unwrap_or_else(|| tail(out.stderr.trim(), 800));
    let prefix = match out.code {
        Some(c) if c != 0 => format!("EXIT_CODE_{c}"),
        _ => format!("RUNNER_ERROR[{}]", spec.name),
    };
    RunResult {
        error: Some(format!("{prefix}: {detail}")),
        result: text,
        session_id: extracted,
        raw,
        model,
        exit_code: out.code,
    }
}

/// Cherche le dernier objet JSON valide, avec repli JSONL si une ligne antérieure
/// porte `result_path` ou `error_path`.
fn find_json_envelope(stdout: &str, result_path: &str, error_path: Option<&str>) -> Option<Value> {
    let last = last_object(stdout)?;
    let has_target = |v: &Value| {
        v.pointer(result_path).is_some()
            || error_path.is_some_and(|ep| extract_error_value(v, ep).is_some())
    };
    if has_target(&last) {
        return Some(last);
    }
    for line in stdout.lines().rev() {
        if let Ok(v) = serde_json::from_str::<Value>(line.trim())
            && v.is_object()
            && has_target(&v)
        {
            return Some(v);
        }
    }
    Some(last)
}

fn pointer_string(v: &Value, ptr: &str) -> Option<String> {
    let val = v.pointer(ptr)?;
    match val {
        Value::String(s) => (!s.is_empty()).then(|| s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn extract_error_value(v: &Value, ptr: &str) -> Option<String> {
    let val = v.pointer(ptr)?;
    match val {
        Value::Null | Value::Bool(false) => None,
        Value::String(s) if s.trim().is_empty() => None,
        Value::String(s) => Some(s.clone()),
        // `{message}` ou, comme Kilo, `{name, data: {message}}`.
        Value::Object(map) => map
            .get("message")
            .or_else(|| val.pointer("/data/message"))
            .and_then(Value::as_str)
            .map(String::from)
            .or_else(|| Some(val.to_string())),
        other => Some(other.to_string()),
    }
}

fn extract_session_from_streams(
    out: &ProcOutput,
    prefix: &str,
    stream: SessionStream,
) -> Option<String> {
    match stream {
        SessionStream::Stdout => find_prefixed_session(&out.stdout, prefix),
        SessionStream::Stderr => find_prefixed_session(&out.stderr, prefix),
        SessionStream::Any => find_prefixed_session(&out.stderr, prefix)
            .or_else(|| find_prefixed_session(&out.stdout, prefix)),
    }
}

fn find_ci(haystack: &str, needle: &str) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    if needle.is_ascii() {
        return haystack
            .as_bytes()
            .windows(needle.len())
            .position(|w| w.eq_ignore_ascii_case(needle.as_bytes()));
    }
    let needle_lower: Vec<char> = needle.chars().flat_map(char::to_lowercase).collect();
    for (idx, _) in haystack.char_indices() {
        let mut h = haystack[idx..].chars().flat_map(char::to_lowercase);
        let mut matched = true;
        for &nc in &needle_lower {
            if h.next() != Some(nc) {
                matched = false;
                break;
            }
        }
        if matched {
            return Some(idx);
        }
    }
    None
}

fn find_prefixed_session(text: &str, prefix: &str) -> Option<String> {
    text.lines().rev().find_map(|line| {
        let idx = find_ci(line, prefix)?;
        let rest = line.get(idx + prefix.len()..)?.trim();
        let id: String = rest.chars().take_while(|c| !c.is_whitespace()).collect();
        (!id.is_empty()).then_some(id)
    })
}

fn strip_prefix_lines(stdout: &str, prefix: &str) -> String {
    stdout.lines().filter(|l| find_ci(l.trim(), prefix) != Some(0)).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::Runner;
    use crate::runners::generic::spec;
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicU32, Ordering};

    static SEQ: AtomicU32 = AtomicU32::new(0);

    fn temp_dir(tag: &str) -> PathBuf {
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("swarm-exec-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn req(ws: &Path, prompt: &str, model: Option<&str>) -> RunRequest {
        RunRequest {
            runner: Runner::Claude,
            generic: None,
            prompt: prompt.into(),
            agent: None,
            session_id: None,
            auto_resume: false,
            model: model.map(String::from),
            provider: None,
            cwd: None,
            workspace: ws.to_path_buf(),
        }
    }

    fn text_spec(prompt: PromptSpec, resume: Option<ResumeSpec>) -> RunnerSpec {
        RunnerSpec {
            name: "test-text".into(),
            description: "Test texte".into(),
            command: "mon-binaire".into(),
            command_env: Some("MON_BIN_TEST".into()),
            args: vec!["run".into()],
            prompt,
            resume,
            model: Some(super::super::spec::ModelSpec {
                flag: "--model".into(),
                default: None,
                required: false,
            }),
            response: ResponseSpec::Text {
                session_prefix: Some("session_id:".into()),
                session_stream: SessionStream::Any,
            },
            env: HashMap::new(),
        }
    }

    #[test]
    fn construit_les_arguments_pour_arg_flag_stdin_et_reprise() {
        let dir = temp_dir("args");
        let exe = dir.join(if cfg!(windows) { "mon-binaire.exe" } else { "mon-binaire" });
        std::fs::write(&exe, b"").unwrap();
        let lookup = EnvLookup {
            var: &|_| None,
            path: Some(std::env::join_paths([&dir]).unwrap()),
            windows: cfg!(windows),
        };

        let s_arg = text_spec(PromptSpec::Arg, Some(ResumeSpec::Flag { flag: "--resume".into() }));
        let inv = build_invocation(&s_arg, &req(&dir, "salut", Some("m1")), Some("s-1"), &lookup)
            .unwrap();
        assert_eq!(inv.args, ["run", "--model", "m1", "--resume", "s-1", "salut"]);
        assert_eq!(inv.stdin_prompt, None);

        let s_flag = text_spec(
            PromptSpec::Flag { flag: "-p".into() },
            Some(ResumeSpec::Args { args: vec!["--session".into(), "{session}".into()] }),
        );
        let inv =
            build_invocation(&s_flag, &req(&dir, "salut", None), Some("s-2"), &lookup).unwrap();
        assert_eq!(inv.args, ["run", "--session", "s-2", "-p", "salut"]);
        assert_eq!(inv.stdin_prompt, None);

        let s_stdin = text_spec(PromptSpec::Stdin, None);
        let inv = build_invocation(&s_stdin, &req(&dir, "sur stdin", None), None, &lookup).unwrap();
        assert_eq!(inv.args, ["run"]);
        assert_eq!(inv.stdin_prompt.as_deref(), Some("sur stdin"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn modele_requis_refuse_avant_lancement_si_absent() {
        let dir = temp_dir("model-req");
        let mut s = text_spec(PromptSpec::Stdin, None);
        s.model.as_mut().unwrap().required = true;
        let lookup = EnvLookup { var: &|_| None, path: None, windows: cfg!(windows) };
        let err = build_invocation(&s, &req(&dir, "bonjour", None), None, &lookup).unwrap_err();
        assert!(err.starts_with("INVALID_MODEL"), "{err}");

        // Avec un défaut dans le spec, le lancement est accepté même sans `req.model`.
        let exe = dir.join(if cfg!(windows) { "mon-binaire.exe" } else { "mon-binaire" });
        std::fs::write(&exe, b"").unwrap();
        s.model.as_mut().unwrap().default = Some("defaut-1".into());
        let lookup_ok = EnvLookup {
            var: &|_| None,
            path: Some(std::env::join_paths([&dir]).unwrap()),
            windows: cfg!(windows),
        };
        let inv = build_invocation(&s, &req(&dir, "bonjour", None), None, &lookup_ok).unwrap();
        assert_eq!(inv.args, ["run", "--model", "defaut-1"]);
        assert_eq!(inv.model.as_deref(), Some("defaut-1"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn binaire_absent_et_surcharge_command_env_donnent_des_erreurs_claires() {
        let dir = temp_dir("bin");
        let s = text_spec(PromptSpec::Stdin, None);
        let missing =
            EnvLookup { var: &|_| None, path: Some(OsString::new()), windows: cfg!(windows) };
        let err = resolve_binary(&s, &missing).unwrap_err();
        assert!(err.contains("Runner non disponible") && err.contains("MON_BIN_TEST"), "{err}");

        let override_exe = dir.join("autre.exe");
        std::fs::write(&override_exe, b"").unwrap();
        let val = override_exe.display().to_string();
        let vars = |k: &str| (k == "MON_BIN_TEST").then(|| val.clone());
        let with_env = EnvLookup { var: &vars, path: None, windows: cfg!(windows) };
        assert_eq!(resolve_binary(&s, &with_env).unwrap(), override_exe);

        let vars_bad = |k: &str| (k == "MON_BIN_TEST").then(|| "/introuvable/cli".into());
        let bad_env = EnvLookup { var: &vars_bad, path: None, windows: cfg!(windows) };
        let err = resolve_binary(&s, &bad_env).unwrap_err();
        assert!(err.contains("Runner non disponible") && err.contains("MON_BIN_TEST"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn extraction_texte_stdout_et_stderr_et_code_non_nul() {
        let s_stderr = RunnerSpec {
            response: ResponseSpec::Text {
                session_prefix: Some("session_id:".into()),
                session_stream: SessionStream::Stderr,
            },
            ..text_spec(PromptSpec::Stdin, None)
        };
        let out_ok = ProcOutput {
            stdout: "réponse finale\nsession_id: ignore\n".into(),
            stderr: "session_id: sid-stderr\n".into(),
            code: Some(0),
            end: End::Exited,
        };
        let res = parse_output(&s_stderr, &out_ok, Duration::from_secs(5), None, None);
        assert!(res.error.is_none());
        assert_eq!(res.result, "réponse finale");
        assert_eq!(res.session_id.as_deref(), Some("sid-stderr"));

        let s_stdout = RunnerSpec {
            response: ResponseSpec::Text {
                session_prefix: Some("SID=".into()),
                session_stream: SessionStream::Stdout,
            },
            ..text_spec(PromptSpec::Stdin, None)
        };
        let out_stdout = ProcOutput {
            stdout: "SID=s-42\ncontenu utile\n".into(),
            stderr: "SID=pas-lui\n".into(),
            code: Some(0),
            end: End::Exited,
        };
        let res = parse_output(&s_stdout, &out_stdout, Duration::from_secs(5), None, None);
        assert_eq!(res.result, "contenu utile");
        assert_eq!(res.session_id.as_deref(), Some("s-42"));

        let out_err = ProcOutput {
            stdout: String::new(),
            stderr: "erreur fatale".into(),
            code: Some(2),
            end: End::Exited,
        };
        let res = parse_output(&s_stderr, &out_err, Duration::from_secs(5), None, None);
        assert!(res.error.unwrap().starts_with("EXIT_CODE_2: erreur fatale"));
    }

    #[test]
    fn extraction_json_pointeurs_erreurs_et_json_invalide() {
        let s = spec::parse_str(
            r#"{
                "name": "j",
                "description": "JSON",
                "command": "j",
                "prompt": { "mode": "stdin" },
                "response": {
                    "mode": "json",
                    "resultPath": "/response",
                    "sessionPath": "/meta/session_id",
                    "errorPath": "/error"
                }
            }"#,
        )
        .unwrap();

        let ok = ProcOutput {
            stdout: r#"{"response":"ok","meta":{"session_id":"s-9"},"error":null}"#.into(),
            stderr: String::new(),
            code: Some(0),
            end: End::Exited,
        };
        let r = parse_output(&s, &ok, Duration::from_secs(5), None, Some("m1".into()));
        assert!(r.error.is_none());
        assert_eq!(r.result, "ok");
        assert_eq!(r.session_id.as_deref(), Some("s-9"));
        assert_eq!(r.model.as_deref(), Some("m1"));

        // errorPath présent même si code 0 -> erreur.
        let err_payload = ProcOutput {
            stdout: r#"{"response":"","error":{"message":"quota atteint"}}"#.into(),
            stderr: String::new(),
            code: Some(0),
            end: End::Exited,
        };
        let r = parse_output(&s, &err_payload, Duration::from_secs(5), None, None);
        assert!(r.error.unwrap().contains("quota atteint"));

        // Forme de Kilo : le message est sous `data`.
        let kilo = ProcOutput {
            stdout: r#"{"error":{"name":"APIError","data":{"message":"jeton invalide"}}}"#.into(),
            stderr: String::new(),
            code: Some(1),
            end: End::Exited,
        };
        let error = parse_output(&s, &kilo, Duration::from_secs(5), None, None).error.unwrap();
        assert!(error.contains("jeton invalide") && !error.contains("APIError"), "{error}");

        // JSON attendu invalide avec code 0 -> erreur explicite.
        let bad_json = ProcOutput {
            stdout: "texte brut non json".into(),
            stderr: String::new(),
            code: Some(0),
            end: End::Exited,
        };
        let r = parse_output(&s, &bad_json, Duration::from_secs(5), None, None);
        assert!(r.error.unwrap().starts_with("INVALID_JSON:"));

        // JSONL (comme opencode) : dernier événement portant le résultat.
        let s_jsonl = spec::parse_str(
            r#"{
                "name": "oc",
                "description": "JSONL",
                "command": "oc",
                "prompt": { "mode": "arg" },
                "response": {
                    "mode": "json",
                    "resultPath": "/part/text",
                    "sessionPath": "/sessionID"
                }
            }"#,
        )
        .unwrap();
        let jsonl = ProcOutput {
            stdout: "{\"type\":\"text\",\"sessionID\":\"ses_1\",\"part\":{\"text\":\"bonjour\"}}\n{\"type\":\"step_finish\",\"sessionID\":\"ses_1\"}\n".into(),
            stderr: String::new(),
            code: Some(0),
            end: End::Exited,
        };
        let r = parse_output(&s_jsonl, &jsonl, Duration::from_secs(5), None, None);
        assert!(r.error.is_none());
        assert_eq!(r.result, "bonjour");
        assert_eq!(r.session_id.as_deref(), Some("ses_1"));
    }
}
