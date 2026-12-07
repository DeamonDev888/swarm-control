# `sniper-discord` — Modèle d'agent Discord en Rust pour `swarm-control`

Service Rust léger (< 20 Mo RAM) qui relie Discord à un ou plusieurs agents résidents orchestrés par **`swarm-control`** (protocole MCP strict `2026-07-28`, **zéro OverMind**).

## Architecture

- **Routeur Discord (`serenity` + `tokio`)** : écoute des préfixes configurables dans `sniper.toml` (ex. `!sniper`), gère l'indicateur de frappe (`typing`), un embed de progression optionnel, un verrou par `(agent, canal)` et les commandes d'admin (`!sniper status`, `!sniper reset`).
- **Client `swarm-control` (`reqwest` + `serde_json`)** : appelle `http://127.0.0.1:23081/mcp` avec les en-têtes `MCP-Protocol-Version: 2026-07-28`, `Mcp-Method: tools/call`, `Mcp-Name: <tool>` et `_meta`.
- **Watchdog résident** : vérifie au démarrage puis toutes les `watchdog_interval_secs` secondes que chaque agent `resident = true` est actif et le relance via `agent_resident { action: "start" }` s'il est dormant.
- **Modes de sortie par route (`output_mode`)** :
  - `mcp_only` *(défaut pour `!sniper`)* : l'agent répond exclusivement via son serveur MCP `serveur_discord` (`:3141`).
  - `hybrid` : si l'agent a déjà posté via MCP Discord, ne duplique pas ; sinon poste le texte découpé (<= 2000 chars).
  - `direct` : poste toujours la réponse texte découpée proprement (respect des blocs de code).

## Utilisation rapide

```bash
cp .env.example .env
# Renseigner DISCORD_BOT_TOKEN dans .env
cargo test
cargo clippy -- -D warnings
cargo build --release
./target/release/sniper-discord --config sniper.toml --env .env
```

## Déploiement systemd

Voir `deploy/sniper-discord.service` (mémoire plafonnée à `128M`, aucune dépendance à `overmind-mcp.service`).
