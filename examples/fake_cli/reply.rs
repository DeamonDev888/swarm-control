//! Réponses du faux CLI, selon les déclencheurs du prompt.

use crate::args::Args;
use crate::mcp;
use std::io::Write;

pub fn answer(args: &Args, prompt: &str) {
    let resume = args
        .after("--resume")
        .or_else(|| args.after("--conversation"))
        .or_else(|| args.after("--session"));
    let token = std::env::var("ANTHROPIC_AUTH_TOKEN").unwrap_or_default();
    let is_hermes = args.is_hermes();
    let is_antigravity = args.is_antigravity();
    let is_opencode = args.is_opencode();
    let is_grokbot = args.is_grokbot();

    if prompt.contains("SLEEP") {
        std::thread::sleep(std::time::Duration::from_secs(60));
    }
    // Tour lent mais fini : pour observer une file d'attente.
    if prompt.contains("SLOW") {
        std::thread::sleep(std::time::Duration::from_millis(1500));
    }
    if let (true, Some(sid)) = (prompt.contains("DEADSESSION"), resume.as_ref()) {
        if is_antigravity {
            eprintln!("Conversation not found: {sid}");
        } else if is_opencode {
            eprintln!("Session not found: {sid}");
        } else {
            eprintln!("No conversation found with session ID: {sid}");
        }
        std::process::exit(1);
    }
    if is_antigravity && prompt.contains("AGYFAIL") {
        println!("{{\"is_error\":true,\"error\":{{\"message\":\"Unknown model\"}}}}");
        std::process::exit(1);
    }
    if is_opencode && prompt.contains("OCFAIL") {
        println!(
            "{{\"type\":\"error\",\"sessionID\":\"ses_fail\",\"error\":{{\"name\":\"ProviderModelNotFoundError\",\"data\":{{\"message\":\"Model not found: bad/model\"}}}}}}"
        );
        std::process::exit(1);
    }
    if is_opencode
        && prompt.contains("OCEXHAUST")
        && args.after("--model").as_deref() == Some("opencode/primary-free")
    {
        println!(
            "{{\"type\":\"error\",\"sessionID\":\"ses_429\",\"error\":{{\"name\":\"RateLimitError\",\"data\":{{\"message\":\"Free usage limit reached (HTTP 429)\"}}}}}}"
        );
        std::process::exit(1);
    }
    if is_grokbot && prompt.contains("GBFAIL") {
        println!("{{\"is_error\":true,\"error\":{{\"message\":\"Invalid XAI_API_KEY\"}}}}");
        std::process::exit(1);
    }
    if is_grokbot
        && prompt.contains("GBEXHAUST")
        && matches!(args.after("--model").as_deref(), Some("grok-primary" | "grok-secondary"))
    {
        println!(
            "{{\"is_error\":true,\"error\":{{\"message\":\"HTTP 429 rate limit exceeded\"}}}}"
        );
        std::process::exit(1);
    }
    // Hermes réel : une erreur de fournisseur sort le message sur stdout ET code 1.
    if is_hermes && prompt.contains("PROVIDERFAIL") {
        print!("Billing or credits exhausted: HTTP 429: Insufficient balance");
        eprintln!("session_id: local-failed-session");
        std::process::exit(1);
    }
    if is_hermes && prompt.contains("NOCRED") {
        eprintln!("No usable credentials found for provider 'deepseek'. Set DEEPSEEK_API_KEY.");
        std::process::exit(1);
    }
    if prompt.contains("FAIL401") && token != "backup-token" {
        println!(
            "{{\"type\":\"result\",\"is_error\":true,\"subtype\":\"error\",\"api_error_status\":401,\"result\":\"unauthorized\",\"session_id\":\"s-fail\"}}"
        );
        std::process::exit(1);
    }

    let session =
        resume.clone().unwrap_or_else(|| format!("sess-{}-{}", std::process::id(), prompt.len()));
    let trimmed = prompt.trim();
    let text = if let Some(mem_text) = trimmed.strip_prefix("MEMSTORE:") {
        match mcp::store(args, mem_text) {
            Ok(confirm) => format!("memstore:{confirm}"),
            Err(err) => {
                eprintln!("{err}");
                std::process::exit(1);
            }
        }
    } else if let Some(query) = trimmed.strip_prefix("MEMSEARCH:") {
        match mcp::search(args, query) {
            Ok(found) => format!("memsearch:{found}"),
            Err(err) => {
                eprintln!("{err}");
                std::process::exit(1);
            }
        }
    } else {
        echo_text(args, prompt, resume.as_deref(), &token)
    };
    if is_hermes {
        print!("{text}");
        eprintln!("session_id: {session}");
    } else if is_antigravity {
        let envelope = serde_json::json!({
            "type": "result", "is_error": false,
            "result": text, "conversation_id": session,
        });
        println!("{envelope}");
    } else if is_opencode {
        let sid = if session.starts_with("ses_") { session } else { format!("ses_{session}") };
        println!(
            "{}",
            serde_json::json!({"type": "step_start", "timestamp": 1, "sessionID": sid, "part": {"type": "step-start"}})
        );
        println!(
            "{}",
            serde_json::json!({"type": "text", "timestamp": 2, "sessionID": sid, "part": {"type": "text", "text": text}})
        );
        println!(
            "{}",
            serde_json::json!({"type": "step_finish", "timestamp": 3, "sessionID": sid, "part": {"type": "step-finish"}})
        );
    } else {
        let envelope = serde_json::json!({
            "type": "result", "subtype": "success", "is_error": false,
            "result": text, "session_id": session,
        });
        println!("{envelope}");
    }
    let _ = std::io::stdout().flush();
}

/// Réponse « écho » : permet aux tests de vérifier ce que le serveur a transmis.
fn echo_text(args: &Args, prompt: &str, resume: Option<&str>, token: &str) -> String {
    let mut base = format!(
        "echo:{}|resumed:{}|model:{}|agent:{}|token:{}",
        prompt.trim(),
        resume.unwrap_or("none"),
        args.after("--model").unwrap_or_else(|| "-".into()),
        std::env::var("SWARM_AGENT_NAME").unwrap_or_default(),
        token
    );
    if args.is_grokbot() {
        if let Some(mode) = args.after("--mode") {
            base.push_str(&format!("|mode:{mode}"));
        }
        if let Some(mcp) = args.after("--mcp-config") {
            base.push_str(&format!("|mcp:{mcp}"));
        }
        if let Some(schema) = args.after("--json-schema") {
            base.push_str(&format!("|schema:{schema}"));
        }
    }
    base
}
