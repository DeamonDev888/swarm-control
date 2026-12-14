//! Texte d'aide.

pub fn text() -> String {
    format!(
        "swarm-control {} — agents persistants (Claude Code, Hermes, Antigravity, AutoClaw, OpenCode, Grokbot) en MCP\n\n\
         USAGE (instance) : swarm-control [--port N] [--host H] [--workspace DIR] [--instance N] [--resident AGENT[,AGENT…]]\n\
         \x20                  | swarm-control <commande>\n\
         USAGE (agent)    : swarm-control --agent AGENT [--port N] [--bridge [N]] [--host H] [--workspace DIR]\n\
         \x20                  [--every DURÉE \"<prompt>\" [--window HH:MM-HH:MM]]\n\
         \x20                  (développement et tests) ou le binaire compilé de l'agent (`discord`,\n\
         \x20                  `discord.exe` : create_agent {{executable:true}} ou `build <agent>`)\n\
         \x20                  | discord <commande>\n\n\
         Commandes d'agent (binaire compilé ou --agent) :\n\
         \x20 serve                sert l'agent (comportement par défaut sans commande)\n\
         \x20 ask \"<prompt>\"       un tour : via son serveur s'il tourne, sinon exécuté ici\n\
         \x20                      (même bail de run, même session reprise)\n\
         \x20 status               état : hébergé ici, annoncé ailleurs, ou connu du disque\n\
         \x20 history [-n N]       les N derniers tours du journal (défaut 20) ; --before MS\n\
         \x20                      remonte page par page\n\
         \x20 reset                oublie la session (le prochain tour repart à neuf)\n\
         \x20 config [--file NOM]  fichiers de l'agent, secrets masqués (filtre par sous-chaîne)\n\
         \x20 schema <outil>       schéma d'entrée d'un outil servi par un serveur qui tourne\n\
         \x20                      (`--port N`, le serveur de l'agent, ou une instance vivante)\n\
         \x20 memory search \"…\"    mémoire native : search [-n N] [--swarm] · add [--tags a,b] ·\n\
         \x20                      forget <id> (le même fichier que les outils memory_*)\n\
         \x20 reload               relit à chaud les .env du workspace (hébergé ici, ou pair vivant)\n\n\
         Commandes d'instance :\n\
         \x20 agents               agents du workspace et leur résidence\n\
         \x20 templates            modèles d'agents disponibles (intégrés + surcharges du workspace)\n\
         \x20 run <agent> \"<prompt>\"  un tour d'agent (à son hôte s'il est résident ailleurs)\n\
         \x20 runs                 dernier run de chaque agent (fichiers d'état)\n\
         \x20 build <agent>        recompile le binaire dédié de l'agent (compilation cargo en\n\
         \x20                      mode release ; journal dans <workspace>/logs/build-<agent>.log)\n\
         \x20 doctor               diagnostics non destructifs du workspace\n\
         \x20 auth <action>        authentification Claude, Hermes (--runner hermes) ou AutoClaw (--runner autoclaw,\n\
         \x20                      --agent NAME) : login | status | logout\n\
         \x20 hermes <cmd>         pilote Hermes nativement (status, login, logout, auth, model, fallback,\n\
         \x20                      profile, skills, mcp, sessions, config, gateway, portal, doctor…)\n\
         \x20 autoclaw <cmd>       harnais AutoClaw : profiles | inspect | launch | stop [--force] | adopt |\n\
         \x20                      purge | models [<profil>] | doctor | login | status | logout\n\
         \x20                      (profils isolés : un profil = un dossier = un compte ; AUTOCLAW_PROFILES_ROOT)\n\
         \x20 opencode <cmd>       harnais OpenCode : models [provider] [--free] [--refresh] | doctor\n\
         \x20 grokbot <cmd>        harnais Grokbot : models [--free] [--refresh] | doctor\n\
         \x20 harness <cmd>        cycle de vie des harnais : status [runner] | install <runner> [--dry-run] |\n\
         \x20                      update <runner> [--dry-run]\n\
         \x20 mcp-proxy <url>      pont stdio ↔ MCP HTTP avec expansion `${{VAR}}` (--header \"K: V\" répétable)\n\n\
         --port N              port d'écoute (défaut: premier libre de 23080..=23099)\n\
         --host H              adresse d'écoute (défaut 127.0.0.1)\n\
         --workspace DIR       racine du workspace (.claude/, .mcp.json, bridge/)\n\
         --instance N          numéro d'instance → serveur `swarm-control-N` (défaut: premier libre)\n\
         --resident AGENT,…    rend ces agents résidents au démarrage (répétable)\n\
         --agent AGENT         vise cet agent (mode agent pour `serve`, cible des commandes ;\n\
         \x20                     refusé par un binaire compilé, qui ne sert que son agent)\n\
         --bridge [N]          mode agent : pont HTTP parlant le dialecte Discord sur le port N\n\
         \x20                     (sans N, utilise le bridgePort de la définition de l'agent ;\n\
         \x20                     POST /send, POST /reset, GET /status, GET /health)\n\
         --bridge-dialect D    dialecte du pont : discord | whatsapp | raw (défaut discord ; mode agent)\n\
         --runner R            claude | hermes | antigravity | autoclaw | opencode | grokbot (si l'agent existe sous plusieurs)\n\
         --model M             modèle imposé au tour (`ask`, `run`)\n\
         --provider PROVIDER   provider Hermes (auth login, hermes login, ask, run)\n\
         --timeout-ms MS       attente maximale d'un tour (défaut 3600000)\n\
         --every DURÉE        tâche planifiée de l'agent (mode agent) : un tour \"<prompt>\" (positionnel\n\
         \x20                     de serve) toutes les DURÉE (30s, 5m, 1h30), dans la même file que les\n\
         \x20                     demandes ; prime sur le schedule de la définition de l'agent\n\
         --window HH:MM-HH:MM  fenêtre horaire locale de la tâche planifiée (ex. 09:00-18:00)\n\
         --offline             build : `cargo build --offline` (registre local déjà complet)\n\
         --path DIR            build : dépendance swarm-control locale (développement / CI ; idem SWARM_AGENT_PATH)\n\
         --claudeai            auth login : abonnement Claude (défaut)\n\
         --console             auth login : facturation API Console\n\
         --sso                 auth login : flux SSO\n\
         --email EMAIL         auth login : pré-remplit l'adresse e-mail\n\
         --json                sortie JSON brute au lieu du résumé lisible\n\
         --debug               une ligne par requête MCP, commande lancée (secrets masqués),\n\
         \x20                     session reprise ou oubliée, retente, bail pris ou repris —\n\
         \x20                     idem SWARM_DEBUG=1\n\
         --headless            sans terminal (systemd) ; TUI par défaut dans un terminal\n\
         --check               mode agent : valide la config et les prérequis, puis quitte\n\
         --no-banner           n'affiche pas la bannière ASCII au démarrage\n\
         --help, --version",
        env!("CARGO_PKG_VERSION")
    )
}

/// Aide dédiée à un **binaire compilé** d'agent (`serve_compiled`), avec bannière ASCII
/// `SWARM-CONTROL`, identité gravée (`agent`, `class`), commandes d'agent uniquement et
/// options pertinentes (sans `--agent`, qui est refusé par un binaire compilé).
pub fn compiled_text(agent: &str, class: &str, color: bool) -> String {
    let (c, b, d, r) =
        if color { ("\x1b[36m", "\x1b[1m", "\x1b[90m", "\x1b[0m") } else { ("", "", "", "") };
    format!(
        "{c}{}{r}\n\
         {b}{agent} v{}{r} {d}(classe {class}){r} — Agent persistant {c}swarm-control{r}\n\n\
         {b}USAGE :{r}\n\
         \x20\x20{agent} [OPTIONS]\n\
         \x20\x20{agent} <commande> [OPTIONS]\n\n\
         {b}COMMANDES :{r}\n\
         \x20\x20serve                sert l'agent résident {d}(comportement par défaut){r}\n\
         \x20\x20ask \"<prompt>\"       envoie un tour unique (via son serveur ou en local)\n\
         \x20\x20status               état de l'agent (hébergé ici, pair vivant ou disque)\n\
         \x20\x20history [-n N]       derniers tours du journal {d}(défaut 20, --before MS){r}\n\
         \x20\x20reset                oublie la session en cours (le prochain tour repart à neuf)\n\
         \x20\x20config [--file NOM]  fichiers de configuration de l'agent (secrets masqués)\n\
         \x20\x20schema <outil>       schéma d'entrée d'un outil MCP servi par l'agent\n\
         \x20\x20memory <action>      mémoire native : search [-n N] [--swarm] · add [--tags a,b] · forget <id>\n\
         \x20\x20reload               relit à chaud les fichiers .env du workspace\n\n\
         {b}OPTIONS :{r}\n\
         \x20\x20-p, --port N              port d'écoute MCP {d}(défaut: premier libre 23080..=23099){r}\n\
         \x20\x20    --host H              adresse d'écoute {d}(défaut: 127.0.0.1){r}\n\
         \x20\x20-w, --workspace DIR       racine du workspace (.claude/, .mcp.json, bridge/)\n\
         \x20\x20    --bridge [N]          ouvre le pont HTTP (sans N : utilise bridgePort de la définition)\n\
         \x20\x20    --bridge-dialect D    dialecte du pont : discord | whatsapp | raw {d}(défaut: discord){r}\n\
         \x20\x20    --every DURÉE \"…\"     tâche planifiée (ex. 5m, 1h30) + prompt positionnel\n\
         \x20\x20    --window HH:MM-HH:MM  fenêtre horaire locale de la tâche planifiée\n\
         \x20\x20    --model M             modèle imposé pour `ask`\n\
         \x20\x20    --provider PROVIDER   provider Hermes explicite pour `ask`\n\
         \x20\x20    --timeout-ms MS       attente maximale d'un tour {d}(défaut: 3600000){r}\n\
         \x20\x20    --headless            sans interface TUI (service / systemd)\n\
         \x20\x20    --check               valide la config, le runner et les prérequis, puis quitte\n\
         \x20\x20    --no-banner           n'affiche pas la bannière ASCII au démarrage\n\
         \x20\x20    --debug               journal de diagnostic sur stderr {d}(idem SWARM_DEBUG=1){r}\n\
         \x20\x20    --json                sortie JSON brute pour les commandes\n\
         \x20\x20-V, --version             affiche la version et l'identité gravée, puis quitte\n\
         \x20\x20-h, --help                affiche cette aide et quitte\n\n\
         {b}EXEMPLES :{r}\n\
         \x20\x20{agent}                               lance la TUI interactive de l'agent\n\
         \x20\x20{agent} --headless --bridge           lance en mode service avec pont HTTP\n\
         \x20\x20{agent} --check                       valide les prérequis avant lancement\n\
         \x20\x20{agent} ask \"état actuel ?\"           envoie un tour unique\n\
         \x20\x20{agent} status --json                 affiche l'état en JSON\n",
        crate::server::ASCII_BANNER,
        env!("CARGO_PKG_VERSION"),
    )
}

#[cfg(test)]
mod tests {
    use super::compiled_text;

    #[test]
    fn compiled_help_shows_agent_identity_ascii_banner_and_omits_agent_flag() {
        let plain = compiled_text("sniper", "discord", false);
        assert!(plain.contains("███████╗"));
        assert!(plain.contains("sniper v"));
        assert!(plain.contains("(classe discord)"));
        assert!(plain.contains("--no-banner"));
        assert!(plain.contains("--check"));
        assert!(plain.contains("--headless"));
        assert!(plain.contains("--bridge"));
        assert!(!plain.contains("--agent "), "un binaire compilé refuse --agent :\n{plain}");
        assert!(!plain.contains("\x1b["));

        let colored = compiled_text("sniper", "discord", true);
        assert!(colored.contains("\x1b[36m"));
    }
}
