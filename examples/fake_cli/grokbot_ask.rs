//! Paquet npm `grokbot` 1.3 (`FAKE_GROKBOT=ask`) : `ask <prompt> --json`, options
//! inconnues ignorées, aide et code 0 quand aucune commande n'est donnée.

use crate::args::Args;

const HELP: &str = "grokbot 1.3.3\n\nCore Commands:\n  ask <prompt>             Query Grok";

pub fn handle(args: &Args) -> bool {
    if !args.is_grokbot() || std::env::var("FAKE_GROKBOT").as_deref() != Ok("ask") {
        return false;
    }
    if args.list.first().map(String::as_str) != Some("ask") {
        println!("{HELP}");
        return true;
    }
    let prompt = args.list.get(1).filter(|p| !p.starts_with('-')).map_or("", |p| p.trim());
    if prompt.contains("GBFAIL") {
        eprintln!("Fatal Error: No accounts available in pool.");
        std::process::exit(1);
    }
    let answer = serde_json::json!({
        "success": true,
        "text": format!("echo:{prompt}|args:{}", args.list[2..].join(" ")),
        "conversation_id": "conv-1",
    });
    println!("{answer:#}");
    true
}
