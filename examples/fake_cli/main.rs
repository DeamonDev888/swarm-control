//! Faux CLI pour les tests d'intégration : imite `claude -p` et `hermes`.
//!
//! - Claude (`-p`) : prompt sur stdin, enveloppe JSON `{result, session_id, is_error}` ;
//!   `--resume X` conserve la session.
//! - Hermes (`chat`) : prompt sur stdin (`--query-file -`), réponse sur stdout,
//!   `session_id: …` sur stderr ; gère aussi `profile create|delete` et `config set`.
//! - AutoClaw (`zcode.cjs`) : moteur headless factice, `-p <prompt> --json` (résumé JSON),
//!   `login` / `logout` / `version`.
//!
//! Déclencheurs dans le prompt : `SLEEP` (dort 60 s), `DEADSESSION` (échoue si
//! une session est reprise), `FAIL401` (401 tant que le jeton n'est pas celui
//! de secours), `PROVIDERFAIL` / `NOCRED` (erreurs fournisseur Hermes),
//! `MEMSTORE:<texte>` / `MEMSEARCH:<requête>` (appels MCP sur le serveur `memory`).

mod args;
mod auth;
mod autoclaw;
mod grokbot_ask;
mod hermes;
mod mcp;
mod profile;
mod reply;

use std::io::Read;

fn main() {
    let args = args::Args::from_env();
    if autoclaw::handle(&args)
        || grokbot_ask::handle(&args)
        || profile::handle(&args)
        || hermes::handle(&args)
        || auth::handle(&args)
    {
        return;
    }
    if args.is_opencode() && args.list.first().map(String::as_str) == Some("models") {
        println!(
            "opencode/big-pickle\n{{\"id\":\"big-pickle\",\"providerID\":\"opencode\",\"name\":\"Big Pickle\",\"cost\":{{\"input\":0,\"output\":0}},\"limit\":{{\"context\":200000,\"output\":32000}},\"capabilities\":{{\"reasoning\":true,\"toolcall\":true}},\"variants\":{{\"high\":{{}},\"low\":{{}}}}}}\nanthropic/claude-sonnet-4-5\n{{\"id\":\"claude-sonnet-4-5\",\"providerID\":\"anthropic\",\"name\":\"Claude Sonnet 4.5\",\"cost\":{{\"input\":3,\"output\":15}},\"limit\":{{\"context\":200000,\"output\":64000}},\"capabilities\":{{\"reasoning\":true,\"toolcall\":true}},\"variants\":{{}}}}"
        );
        return;
    }
    if args.is_grokbot() && args.list.first().map(String::as_str) == Some("models") {
        println!(
            "{{\"models\":[{{\"id\":\"grok-4\",\"name\":\"Grok 4\",\"provider\":\"xai\",\"contextLimit\":256000,\"outputLimit\":64000,\"reasoning\":true,\"vision\":true,\"toolcall\":true}},{{\"id\":\"grok-4-free\",\"name\":\"Grok 4 Free\",\"provider\":\"xai\",\"free\":true,\"contextLimit\":128000,\"outputLimit\":32000,\"reasoning\":true,\"vision\":false,\"toolcall\":true}}]}}"
        );
        return;
    }
    let prompt = if args.is_antigravity() || args.is_grokbot() {
        args.after("-p").unwrap_or_default()
    } else if args.is_opencode() {
        args.list.last().cloned().unwrap_or_default()
    } else {
        let mut buf = String::new();
        let _ = std::io::stdin().read_to_string(&mut buf);
        buf
    };
    reply::answer(&args, &prompt);
}
