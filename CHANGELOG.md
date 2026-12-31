# Changelog

Format : [Keep a Changelog](https://keepachangelog.com/fr/1.1.0/) · versionnage [SemVer](https://semver.org/lang/fr/).

Le workflow de release extrait la section `## [X.Y.Z]` correspondant au tag pour
écrire les notes de la release GitHub : **chaque version publiée doit avoir sa section**.

## [0.7.23] - 2026-12-31

### Ajouté

- **Agent `x` réveillé par les mentions** : pont HTTP sur le port 3014, nouveau dialecte `x` (auteur, URL du tweet, texte du tiers cité et signalé comme donnée), alimenté par x-mcp (`X_WATCH_URL`).
- Un modèle peut déclarer des serveurs MCP par défaut (`defaultMcpServers`), ajoutés au `.mcp.json` du workspace à la création sans écraser ceux déjà définis.

### Modifié

- Le modèle `x` utilise x-mcp installé depuis la Boutique de MCP Control : plus de `X_API_TOKEN`, plus de sondage planifié toutes les 15 minutes, plus de messages privés.

## [0.7.22] - 2026-12-30

### Corrigé

- **Grokbot (paquet npm)** : un agent rendait la page d'aide du programme comme réponse, en succès. swarm-control reconnaît maintenant l'interface installée et appelle `grokbot ask … --json` quand c'est ce paquet. Il ne sait pas reprendre une conversation : la persona est renvoyée à chaque tour et aucune session n'est annoncée.
- **Agents installés par npm sous Windows** (OpenCode, Grokbot, Gemini, Kilo, Qwen) : un prompt ou une persona de plusieurs lignes échouait avec « batch file arguments are invalid ». Le programme est maintenant lancé directement, sans passer par son lanceur `.cmd`.
- **Kilo** : une erreur du fournisseur (compte, quota) est affichée par son message, plus par un bloc JSON.
- **Plusieurs instances** : un run qui vient de démarrer est écrit sur disque avant d'annoncer son PID. Une autre instance pouvait répondre « run introuvable » pendant quelques millisecondes.

### Modifié

- **Documentation des runners** : l'état de chaque CLI face au vrai programme remplace l'avertissement général.

## [0.7.21] - 2026-12-30

### Corrigé

- **« Inconnu » n'est plus confondu avec « mort » ni avec « vivant »** : quand le système ne permet pas de connaître l'état d'un process, son bail n'est pas repris, son run n'est pas classé orphelin et rien n'est tué. `run_control` rend alors `alive: null`, et `kill` répond `killed: false` en le disant.
- **PID recyclé** : l'heure de démarrage du process est écrite à côté de son PID, dans les baux (`pid_start`) et dans le dernier run d'un agent (`pidStart`). Un autre process qui reprend le numéro ne fait plus passer un bail ou un run pour vivant, et `run_control kill` ne le tue plus. Les fichiers des versions antérieures, sans cette heure, sont lus comme avant, sur le PID seul.
- **Arrêt d'une fenêtre AutoClaw et d'un arbre de process (Unix)** : le process suivi pendant le délai de grâce est identifié par son heure de démarrage, pas seulement par son PID.
- **Process d'un autre utilisateur (Unix)** : il n'est plus jugé mort.

### Modifié

- **Détection des process** : appels système directs (`winsafe` sous Windows, `rustix` sous Unix) à la place de `tasklist` (50 à 100 ms par appel) et de `kill -0`. Le cache d'une seconde disparaît : la fin d'un process se voit aussitôt.

## [0.7.20] - 2026-12-29

### Modifié

- **LiteMCP 0.13** : les agents et les instances annoncés sont lus avec le lecteur de la bibliothèque (bornes de taille, liens refusés, fichiers d'un autre utilisateur ignorés).

### Corrigé

- **Agent sur une adresse précise** : un pair annoncé sur une adresse du réseau est joint à cette adresse, et non à `127.0.0.1`.

## [0.7.19] - 2026-12-29

### Sécurité

- **Pont HTTP d'un agent (`--bridge`)** : les requêtes venues d'une page web sont refusées (`403`) — présence d'`Origin`, `Sec-Fetch-Site` étranger, ou, sans `SWARM_TOKEN`, `Host` qui ne désigne pas la machine locale. Un site ouvert dans le navigateur pouvait envoyer un message à un agent servi sans jeton.
- **`SWARM_TOKEN`** : le jeton n'est plus envoyé qu'à une adresse locale ou de réseau privé, jamais vers une adresse publique.
- **Fichiers JSON (réglages, configurations MCP)** : créés en `0600` sous Unix ; un fichier existant garde ses droits.
- **Affichage des secrets** : les valeurs YAML sur plusieurs lignes sont masquées.

### Corrigé

- **Configuration MCP mal formée** : elle n'est plus réécrite sans les serveurs de l'utilisateur ; le fichier est laissé tel quel et l'erreur le nomme.
- **Clients MCP classiques** : l'instance et les agents acceptent `initialize` en plus de la révision `2026-07-28`. Les harnais (Hermes, Claude Code) recevaient un `400` et ne voyaient pas les outils de leurs pairs.
- **Pairs et `SWARM_TOKEN`** : les pairs injectés dans la configuration d'un agent portent la référence `${SWARM_TOKEN}` ; ils répondaient `401` dès qu'un jeton était posé.
- **Process jugés morts à tort** : un `tasklist` en échec ne fait plus reprendre le bail d'un agent vivant.
- **Client HTTP des pairs et `mcp-proxy`** : délai total et réponse bornée à 64 Mio.
- **`.env`** : `CLE="valeur" # note` est lu sans les guillemets ni la note.
- **Exemple `sniper-discord`** : l'erreur affichée sur Discord ne contient plus de détail interne ; un échec transitoire est relancé une fois.

### Modifié

- LiteMCP 0.12.8 et dépendances à jour.

## [0.7.18] - 2026-12-26

### Sécurité

- **`mcp-proxy` en HTTPS (`src/cli/mcp_proxy.rs`)** : le fichier temporaire `curl -K`, qui porte les en-têtes dont `Authorization`, est créé neuf (`create_new`), sous un nom moins prévisible et en `0600` sous Unix.
- **`ratatui` 0.30** : retire les avis RustSec sur `lru` et `paste`.

### Modifié

- **Version minimale de Rust : 1.88** (au lieu de 1.85), exigée par `ratatui` 0.30.

### Corrigé

- **Pont résident au plafond de connexions** : le `503` est suivi d'une fermeture propre ; test stabilisé sous macOS.

## [0.7.17] - 2026-12-14

### Modifié

- **Alignement `litemcp` `0.12.7` (`Cargo.toml`, `Cargo.lock`)** : mise à jour vers `litemcp = "0.12.7"` (TLS 1.3 client/gateway optionnel en 0.12.6, correctifs rustdoc/fmt en 0.12.7).

## [0.7.16] - 2026-12-14

### Corrigé

- **Gate CI / Release (`cargo fmt`, `tests/golden/help.txt`)** : formatage `rustfmt` des fichiers ajoutés/modifiés en `0.7.15` et mise à jour de la référence golden `--help` (`mcp-proxy`).

## [0.7.15] - 2026-12-14

### Ajouté

- **Sous-commande native `swarm-control mcp-proxy <url> [--header "K: V"]…` (`src/cli/mcp_proxy.rs`)** : pont stdio ↔ MCP Streamable HTTP avec expansion dynamique des `${VAR}` / `$VAR` depuis l'environnement du process, propagation de `Mcp-Session-Id`, support `application/json`, `text/event-stream` (SSE), `Transfer-Encoding: chunked` et repli `https://` via `curl -K` (sans secret dans `argv`).
- **Proxification automatique pour Antigravity (`src/agents/peers.rs`)** : `peers::antigravity()` génère automatiquement dans `.agents/mcp_config.json` l'entrée stdio `swarm-control mcp-proxy …` pour tout serveur HTTP du `.mcp.json` dont `headers` contient un `${VAR}`, sans écraser les entrées manuelles de l'utilisateur et en nettoyant les proxys obsolètes au rafraîchissement suivant.
- **Contrôle `doctor` sur les Bearer partagés Antigravity (`src/cli/doctor.rs`)** : `mcp_config` remonte un `✗ mcp antigravity` si au moins 2 agents Antigravity coexistent dans le workspace et qu'un header `Authorization: Bearer …` codé en dur est détecté dans `.agents/mcp_config.json` ou `~/.gemini/config/mcp_config.json`.

### Modifié

- **Alignement `litemcp` `0.12.5` (`Cargo.toml`, `src/server/auth.rs`)** : mise à jour vers `litemcp = "0.12.5"` (Bearer RFC 6750), schéma `Bearer ` insensible à la casse dans `server::auth` et `.allow_preflight_header("Authorization")` dans `guard()`.

## [0.7.14] - 2026-12-13

### Ajouté

- **Grokbot — parité native complète (`src/agents/grokbot/{auth,models}.rs`, `src/cli/grokbot.rs`)** :
  - Détection d'authentification (`XAI_API_KEY` / `GROK_API_KEY` et config CLI `~/.grokbot/`), support de `swarm-control auth status --runner grokbot [--json]` et contrôle `auth grokbot` dans `doctor`.
  - Catalogue des modèles via `grokbot models --json` avec repli intégré xAI (`grok-4`, `grok-4-fast-*`, `grok-code-fast-1`, `grok-3*`), exposé par `swarm-control grokbot models [--free] [--refresh] [--json]`, `swarm-control grokbot doctor [--json]` et `list_agents { models: true, runner: "grokbot" }`.
  - Logo vectoriel xAI Grok optimisé dans `assets/runners/grokbot.svg`.
- **Cycle de vie des harnais (`src/binaries/harness.rs`, `src/cli/harness.rs`)** :
  - Nouvelle commande `swarm-control harness status [runner] [--json]`, `install <runner> [--dry-run] [--json]` et `update <runner> [--dry-run] [--json]` pour les 6 harnais natifs (`claude`, `hermes`, `antigravity`, `autoclaw`, `opencode`, `grokbot`), avec plans d'installation/MAJ par OS et métadonnées prêtes pour l'UI (MCP Control).
- **Tests E2E et unitaires (`tests/e2e/grokbot.rs`, `src/binaries/harness.rs`)** : couverture de `--mode` / `--mcp-config` / `--json-schema`, `grokbot models|doctor`, `auth status --runner grokbot`, `list_agents { models: true, runner: "grokbot" }` et `harness status|install|update --dry-run`.

### Modifié

- **Runner Grokbot (`src/runners/grokbot/envelope.rs`, `src/binaries/grokbot.rs`)** : `is_exhausted` sans allocation superflue, détection élargie des épuisements/503 (`insufficient credits`, `credits exhausted`, `service unavailable`, `503`), lecture des champs `output`/`content`/`message`, indice `GROK_API_KEY` et recherche de binaire étendue à `~/.cargo/bin` et `%LOCALAPPDATA%\Programs\grokbot`.
- **Outils MCP (`src/tools/list_agents.rs`, `src/tools/agent_config.rs`)** : descriptions mises à jour pour mentionner Grokbot.

## [0.7.13] - 2026-12-12

### Modifié

- **Logos animés des agents (`assets/classes/`, `assets/pixel/`)** :
  - Battement des ailes ralenti et fluidifié (`0.16s` → `0.55s` avec courbe asymétrique, traînée fantôme en léger retrait et phases décalées dans les bandeaux multi-agents).
  - Chorégraphies propres par classe (13 variantes distinctes) pour les antennes, mandibules/crocs et bras/mains de chaque agent.
  - Flux lumineux d'abdomen et scan holographique adoucis (opacité et épaisseur réduites, rythme plus calme).
  - Optimisation SVG sans perte : contours orthogonaux fusionnés, fond nid d'abeille en `<pattern>` vectoriel, nettoyage CSS/`<defs>` inutilisés (**11,02 Mo → 6,73 Mo**, `-38,9 %`).

### Corrigé

- **File des résidents (`src/residents/inbox.rs`)** : `Inbox::pop` n'abandonne plus l'attente sur un réveil intempestif de la `Condvar` (fréquent sous Windows) ; seuls un tour, `wake_all` (arrêt) ou la fin du délai y mettent fin. Corrige l'échec intermittent de `spawn_depose_un_tour_puis_s_arrete_avec_l_agent` sur Windows.
- **Test E2E multi-instance (`tests/e2e/multi_instance.rs`)** : `kill` par `agentName` attend que le run distant soit inscrit sur disque avant de tuer (échec intermittent du Nightly).
- **CI, garde-fou d'attribution (`.github/workflows/ci.yml`)** : seuls les nouveaux commits sont inspectés (`git log --no-walk`) ; auparavant tout l'historique était relu et un ancien trailer faisait échouer chaque push et chaque PR.

## [0.7.12] - 2026-12-12

### Ajouté

- **Grokbot (`src/runners/grokbot/`)** : le harnais transmet `--mode` (`mode` / `GROKBOT_MODE`) et `--mcp-config` (`.mcp.<nom>.json` du profil, s'il existe) ; l'enveloppe lit aussi les champs `response` / `reply` et `conversation_id` / `sessionID`, et la sortie texte brute.
- **Logos animés des agents (`assets/classes/`, `assets/pixel/`)** : chaque frelon a ses animations propres : clignement d'yeux, reflet et lueur de l'œil, voyant d'antenne, bulle d'émote avec l'icône de la classe, mouvement signature toutes les ~9 s, abdomen qui respire avec le dard, balayage holographique, énergie qui coule vers le dard, antennes, mandibules et bras articulés, respiration de tout le corps.
- **Tests (`tests/e2e/grokbot.rs`, `src/runners/grokbot/`)** : cycle de vie et sessions, reprise après session morte, rotation sur plusieurs `fallbackModels`, enveloppe d'erreur, tâches anonymes et parallèles, champs alternatifs, délai dépassé et indice `XAI_API_KEY`.

### Corrigé

- **Ailes des frelons animés** : le pivot est placé à la racine réelle de chaque aile (elle ne se décolle plus de l'épaule) et le battement devient un battement d'insecte rapide avec flou de mouvement.

### Documentation

- **README** : OpenCode et Grokbot listés comme runners natifs (`OPENCODE_BIN`, `GROKBOT_BIN`, `doctor`), nouvelle capture de la topologie MCP Control.

## [0.7.11] - 2026-12-12

### Corrigé

- **Release (`src/cli/args.rs`)** : le test de cohérence aide ↔ parseur traite `--free` et `--refresh` comme des options relayées à `opencode models` (vérifiées via cette sous-commande) au lieu de les attendre au premier niveau. Ce test bloquait la publication des binaires depuis la v0.7.8 : cette version publie enfin les changements des v0.7.8 à v0.7.10 (harnais OpenCode et Grokbot, OAuth interactif).
- **Tests E2E (`tests/e2e/agent_cli.rs`)** : le faux CLI est aussi fourni pour OpenCode et Grokbot (`OPENCODE_BIN`, `GROKBOT_BIN`), sans quoi `doctor` signalait `✗ binaire grokbot` sur toute machine sans Grokbot.
- **Tests E2E (`tests/e2e/hermes_auth.rs`)** : `auth status --runner antigravity` est attendu en succès (statut lu via `agy usage`, ajouté en 0.7.10) au lieu de l'ancienne erreur « gère son authentification via `agy` ».

## [0.7.10] - 2026-12-10

### Ajouté

- **Authentification OAuth interactive (`auth_session`)** : gestion des sessions de connexion/déconnexion (URL OAuth + saisie de code) pour Antigravity, Claude et AutoClaw.

### Corrigé

- **Tests CLI (`src/cli/args.rs`)** : ajout de la commande `opencode` dans le test de cohérence aide ↔ parseur.
- **Sécurité (`Cargo.lock`)** : mise à jour de `serde`, `serde_core` et `serde_derive` `1.0.229` → `1.0.230` (remplacement des versions yanked).

## [0.7.9] - 2026-12-08

### Ajouté

- **Harnais natif Grokbot (`Runner::Grokbot`, `"grokbot"`)** : promotion de Grokbot en harnais natif complet avec profils dédiés `<ws>/agents/<nom>/.grokbot/` (`agents/<nom>.md`, `settings_<nom>.json`, `agents/<nom>_skill.md`, `.mcp.<nom>.json`), détection du binaire (`GROKBOT_BIN`, `~/.grokbot/bin`, npm global, `PATH` `grokbot`/`grok`), reprise `--resume`, MCP/pairs et rotation automatique `fallbackModels` / `GROKBOT_FALLBACK_MODELS` sur erreurs 429/rate-limit.
- **Tests anti-régression (`tests/e2e/grokbot.rs`, `tests/e2e/all_tools.rs`)** : couverture du cycle de vie Grokbot, sessions, MCP/secrets, bascule automatique sur exhaust 429 et enveloppe d'erreur.

## [0.7.8] - 2026-12-08

### Ajouté

- **Harnais natif OpenCode (`Runner::Opencode`, `"opencode"`)** : promotion d'OpenCode en harnais natif complet avec profils dédiés `<ws>/agents/<nom>/.opencode/` (`agents/<nom>.md`, `settings_<nom>.json`, `agents/<nom>_skill.md`, `.mcp.<nom>.json`), détection du binaire (`OPENCODE_BIN`, `~/.opencode/bin`, npm global, `PATH`), conversion automatique des serveurs MCP et pairs vers `OPENCODE_CONFIG_CONTENT`, parseur de flux JSONL (`step_start`, `text`, `tool_use`, `step_finish`, `error`) et reprise de session `ses_…`.
- **Catalogue des modèles OpenCode CLI & MCP** : ajout de `swarm-control opencode models [provider] [--free] [--refresh] [--json]`, `swarm-control opencode doctor [--json]`, et support de `list_agents({ models: true, runner: "opencode", free: true })` pour lister les modèles gratuits (coût 0) avec contexte, sortie max et variantes.
- **Détection d'exhaust / 429 & rotation `fallbackModels`** : détection explicite des erreurs de quota / rate limit (`Free usage limit`, `429`, `rate limit`, `quota exceeded`, `endpoint unavailable`, `overloaded`) et bascule automatique vers `fallbackModels` / `OPENCODE_FALLBACK_MODELS` sans perdre la session.
- **Tests anti-régression (`tests/e2e/opencode.rs`, `tests/e2e/all_tools.rs`)** : couverture complète du cycle de vie OpenCode, sessions, MCP/secrets, retry sur session morte, bascule automatique sur exhaust 429 et filtrage des modèles gratuits CLI & MCP.

## [0.7.7] - 2026-12-07

### Corrigé

- **Tests E2E (`tests/e2e/control.rs`)** : attente de l'écriture disque de `lastRun` via `eventually` dans `background_run_can_be_listed_and_killed` afin d'éviter la race condition entre la mise à jour du PID en mémoire et la persistance disque sur les runners CI chargés (notamment macOS arm64).
- **Contrat des variables d'environnement (`src/server/banner.rs`)** : renommage de la constante interne `SWARM_ASCII` en `ASCII_BANNER` pour ne plus être détectée à tort comme variable d'environnement `SWARM_*` par le test de contrat `contracts::environment_variables_are_frozen_and_documented`.
- **Sécurité (`Cargo.lock`)** : mise à jour de `serde_json` `1.0.154` → `1.0.157` (correctifs `RUSTSEC-2026-0649` et `RUSTSEC-2026-0650`).

## [0.7.6] - 2026-12-06

### Ajouté

- **Auto-reset de session sur dépassement de contexte (`src/runners/session.rs`)** : `is_dead` détecte désormais `context length exceeded`, `context_length_exceeded`, `maximum context length`, `prompt is too long` et `input is too long` pour oublier la session saturée et relancer le tour à neuf une fois automatiquement (sans reset sur `TIMEOUT` ou `401`).
- **Exemple `sniper-discord` (`examples/sniper-discord/`)** : ajout du contexte du message cité (`[REPLIED MESSAGE]`), de l'aperçu inline des petites pièces jointes texte/code (`<= 16 Ko`, max 2 fichiers), de la commande `!sniper stop` (`run_control kill`) et du `SOUL.md` recentré sur l'analyse technique et la comparaison de codebases.

### Modifié

- **Dépendances (`Cargo.toml`, `Cargo.lock`)** : mise à jour de `litemcp` vers `0.12.4`.

## [0.7.5] - 2026-12-06

### Ajouté

- **Modèle d'agent `discord` par défaut (`assets/templates/discord.{json,md}`)** : contrat IN/OUT explicite (`[DISCORD CONTEXT]` en entrée, sortie exclusive via MCP `serveur_discord` avec `channelId` en chaîne JSON), interdiction stricte des scripts de contournement, zéro secret ni chemin absolu.
- **Bannière ASCII `SWARM-CONTROL` (`src/server/banner.rs`, `src/cli/agent.rs`)** : affichage automatique en terminal interactif (respecte `NO_COLOR`, silencieux hors TTY pour préserver les journaux et tests).
- **Auto-initialisation de `swarm-control build <agent>` (`src/cli/build.rs`)** : génère automatiquement `build/agent.json` (sans secret) depuis un profil existant (Claude, Hermes, Antigravity) si le crate n'avait pas encore été généré.
- **Isolation optionnelle des pairs MCP (`src/agents/peers.rs`)** : support de `exposePeers: false` (Claude) et `expose_peers: false` / `peers: none` (Hermes) pour éviter d'exposer les autres agents résidents à un agent de façade.
- **Exemple modèle Rust (`examples/sniper-discord/`)** : routeur Discord léger (`serenity` + `tokio` + `reqwest`) pilotant un agent résident `swarm-control` en MCP `2026-07-28` sans OverMind.

### Modifié

- **Runner Hermes (`src/runners/hermes/outcome.rs`)** : nettoyage des blocs de raisonnement interne (`<think>...</think>` et cadres `┌─ Reasoning … └─…─┘`) dans `RunResult::result` tout en préservant `RunResult::raw`.
- **Dépendances (`Cargo.toml`, `Cargo.lock`)** : mise à jour de `litemcp` vers `0.12.3`.

## [0.7.4] - 2026-12-06

### Modifié

- **Agents résidents & configuration MCP (`src/residents/mcp/`, `src/agents/peers.rs`)** : suppression des outils `memory_store` / `memory_search` / `memory_forget` exposés par défaut sur les serveurs MCP résidents ainsi que de l'injection automatique du serveur MCP `memory` (Claude / Hermes / Antigravity) ; les serveurs `memory` explicitement déclarés par l'utilisateur restent inchangés et les anciens `memory` injectés sont nettoyés automatiquement au rafraîchissement.
- **Dépendances (`Cargo.toml`, `Cargo.lock`)** : mise à jour de `litemcp` vers `0.12.2` et de ses dépendances.

### Ajouté

- **`list_agents` (`src/tools/list_agents.rs`)** : exposition de `compiled: true` et `executable` lorsque le binaire autonome compilé de l'agent existe dans `<workspace>/bin/`.

## [0.7.3] - 2026-12-06

### Corrigé

- **Hermes (`src/agents/hermes/auth.rs`)** : délai de sonde `hermes --version` étendu à `15 s` (`VERSION_PROBE_TIMEOUT`) avec repli rapide sur disque (`install-stamp.json` puis tag git `hermes-agent`) lorsque le démarrage Python + vérification réseau dépasse l'ancien seuil de `2 s` sous Windows.

### Tests

- **E2E AutoClaw & `doctor` (`tests/e2e/agent_cli.rs`, `tests/e2e/tools_merge.rs`)** : injection systématique de `AUTOCLAW_BIN` dans `agent_cli::command`, test anti-régression vérifiant que `doctor` signale explicitement `✗ binaire autoclaw` quand le binaire est absent du `PATH`, et verrouillage du schéma JSON `tools/list` des `8` actions de `autoclaw_profile` (`config`, `force`).

## [0.7.2] - 2026-12-05

### Sécurité

- **Confinement des chemins (`templates`, `copyEnvFrom`, noms d'agents/profils)** : validation stricte du nom de modèle et d'un segment unique pour `promptFile` avec vérification canonique dans `<ws>/templates` (`src/agents/templates.rs`) ; rejet des chemins absolus, préfixes et `..` dans `copyEnvFrom` avec résolution par nom d'agent et contrôle canonique (`src/agents/claude/env.rs`, `src/agents/antigravity/create.rs`) ; validation systématique des identifiants avant tout accès disque dans `cli/auth.rs` et `agents/hermes/auth.rs`.
- **Masquage des secrets & isolation d'environnement** : masquage JSON récursif dans `mask_settings` (y compris `.mcp.json` et en-têtes `Authorization`) et `mask_yaml` pour Hermes (`src/agents/secrets.rs`, `src/agents/{claude,hermes}/configs.rs`) ; suppression de l'interpolation WMI via `$env:AUTOCLAW_TARGET_EXE` (`src/agents/autoclaw/instances.rs`) ; génération CSPRNG via `getrandom` (32 octets) + permissions `0o600` sur les secrets AutoClaw et `.env` Hermes et chargement de `dotenv()` avant `ELECTRON_RUN_AS_NODE` / `ZCODE_*` (`src/agents/autoclaw/engine.rs`, `src/agents/hermes/env_edit.rs`).
- **Durcissement HTTP & exécution** : vérification de statut `2xx`, timeouts connexion/écriture/lecture et déchunking sur octets bruts dans `peers/http.rs`, rejet des caractères de contrôle/espaces dans `peers/url.rs`, recherche insensible à la casse sans panique UTF-8 (`runners/generic/exec.rs`, `runners/hermes/session_id.rs`), et nettoyage `compile.rs` (pas de `print!` vers stdout MCP, journal append-only, `process::kill_tree` et clôture `LiveRun`).

### Corrigé

- **Cycle de vie des agents résidents** : battement de cœur des baux (`AgentHost::touch_lease`, `table::heartbeat_all`, `residents::heartbeat`) depuis `src/registry/sweeper.rs` pour empêcher l'expiration d'un bail pendant un tour long.
- **Runners AutoClaw, Hermes, Claude & Antigravity** : dossier parent pour les prompts longs AutoClaw + nommage atomique + garde RAII `PromptGuard` (`autoclaw.rs`/`engine.rs`) ; préservation de `model.default`/`model.provider` lors d'un `cloneFrom` Hermes sans surcharge explicite (`hermes/create.rs`) ; exclusion de `CLAUDE_CODE_OAUTH_TOKEN` en mode `account` (`claude/{create,settings_edit}.rs`, `runners/claude/mod.rs`) ; propagation de `exit_code` sur tous les runners, skip persona sur reprise AutoClaw et horloge locale Windows corrigée (`residents/schedule.rs`).
- **CLI, outils MCP & réseau** : alignement de `force` sur `Option<bool>` dans `autoclaw_profile`, contrôle `agentName`/`runner` dans `run_control/find.rs`, relecture `verify:true` dans `run_agent.rs`, garde RAII `CURRENT_ARCHETYPE`, respect de `--host` sans `--port` (`server/{mod,bind}.rs`), décodage streaming `take_utf8`, échappement YAML (`hermes/yaml.rs`) et JSON Pointer (`hermes/credentials.rs`).

### Modifié

- **Centralisation `Runner::ALL` & nettoyage dépôt** : liste unique des runners natifs (`src/agents/runner.rs`), suppression du fichier mort `src/residents/bridge/turns.rs`, règles `.gitignore` / `Cargo.toml` `exclude` et `build.rs` sans `expect` avec garde `CARGO_CFG_WINDOWS`.

## [0.7.1] - 2026-12-05

### Retiré

- **Runner natif `arena`** (introduit en 0.6.0) : les agents d'AgentArena sont désormais opérés par les harness fournis (Hermes, AutoClaw…), sans runner dédié. `arena` n'est plus un runner valide.

### Modifié

- **Hermes** : modèle par défaut des nouveaux profils `MiniMax-M4` (plus récent modèle MiniMax servi par l'API ; `MiniMax-M3.1` seul n'existe pas, seulement `MiniMax-M3.1-Flash`).

### Corrigé

- **Hermes : en-têtes MCP HTTP** (`Authorization`…) rendus dans `config.yaml` des profils, avec interpolation `${VAR}` depuis le `.env` du profil.
- **Hermes ≤ 0.19** : repli sur `chat -q` quand l'aide ne liste pas `--query-file` (prompt limité à la taille d'un argument, erreur `PROMPT_TOO_LONG` au-delà).

## [0.7.0] - 2026-12-04

### Ajouté

- **Runner natif `autoclaw` (AutoClaw de Z.AI)** : un agent = un profil du harnais multi-profils (un profil = un dossier = un compte). Guide : [docs/AUTOCLAW.md](docs/AUTOCLAW.md).
  - **Tour headless par le moteur `zcode.cjs` embarqué** (`AutoClaw2 zcode.cjs -p … --cwd … --mode … --resume … --json`, `ELECTRON_RUN_AS_NODE=1`), avec dossier de données et secret de magasin d'identifiants propres à chaque agent : identifiants, sessions et réglages ne sortent jamais du profil de l'agent. `swarm-control auth login|status|logout --runner autoclaw [--agent N] [--provider zai|bigmodel]` gère cette connexion ; **aucun jeton de l'application n'est extrait** (jamais de déchiffrement de `account-credentials.enc`).
  - **Commande `swarm-control autoclaw <cmd>`** et **outil MCP `autoclaw_profile`** (8ᵉ outil) : `list`/`profiles` (profils, comptes publics, instances, catalogue de modèles), `inspect`, `launch`/`stop [--force]` (fenêtre d'un profil, détection d'instance par `Get-CimInstance`/`ps` sans unsafe), `adopt` (agent lié à un profil existant), `purge` (suppression explicite et gardée du dossier d'un profil), `models`, `doctor`.
  - `create_agent {runner:"autoclaw", model, provider}` adopte le profil du même nom (compte et données conservés) et prépare le moteur ; `run_agent` reprend la session `sess_…` rendue par le moteur (relance à neuf une fois si la session est morte) ; `agent_config` expose `prompt.md`, `settings.json` et l'état de connexion du moteur (`engine.json`), secrets masqués.
  - `delete_agent` supprime l'agent mais **conserve le dossier du profil AutoClaw** ; `purge` est l'action destructrice explicite.
  - `list_agents`, `templates`, `memory`, `run_control`, `peers`, `registry`, `schema`, `doctor`, errors : le runner `autoclaw` est câblé partout comme les autres natifs.
  - Nouvelles variables : `AUTOCLAW_BIN`, `AUTOCLAW_ENGINE`, `AUTOCLAW_PROFILES_ROOT`, `AUTOCLAW_TURN_TIMEOUT_SECS`.
- **Intégration complète d'Antigravity CLI (`agy` 1.5+)** :
  - Prise en charge complète des options CLI par agent (`settings_<nom>.json` et variables `AGY_*`) : `--effort` (`low|medium|high|xhigh|max`), `--mode` (`accept-edits|auto|plan`), `--sandbox`, `--dangerously-skip-permissions` (`skipPermissions`), `--disable-slash-commands`, `--agent` (`agyAgent`), `--project`, `--remote-agent`, `--remote-control`, `--print-timeout`, `--json-schema`, `--add-dir` (`addDirs` répétable) et `--settings`.
  - `agent_config(set)` accepte désormais `mode` (`accept-edits | auto | plan`) pour Antigravity et synchronise les clés racine de `settings_<nom>.json` avec les variables `AGY_*`.

## [0.5.0] - 2026-12-04

### Ajouté

- **Claude Code — authentification par compte OAuth (`auth`, `authMode`)** :
  - Commandes `swarm-control auth login|status|logout` avec options `--claudeai`, `--console`, `--sso`, `--email` et détection de session OAuth (`claude auth status --json` / `.credentials.json`) ou jeton (`ANTHROPIC_AUTH_TOKEN`, `ANTHROPIC_API_KEY`, `CLAUDE_CODE_OAUTH_TOKEN`).
  - Champ `authMode` (`auto` | `account` | `token`) sur `create_agent` et `agent_config`, isolation des jetons d'environnement en mode `account`, repli binaire `~/.local/bin/claude` et contrôle `auth claude` dans `swarm-control doctor`.
- **Hermes Agent — gestion complète & authentification native (`hermes`, `auth --runner hermes`)** :
  - Nouvelle commande `swarm-control hermes <cmd> [args…]` : `status [--json]` structuré sans fuite de secret, `login [provider]`, `logout [provider]`, et passe-plat interactif transparent vers toutes les commandes Hermes (`auth`, `model`, `fallback`, `profile`, `skills`, `mcp`, `sessions`, `config`, `gateway`, `portal`, `doctor`, …) avec ciblage de profil via `--agent <nom>`.
  - Support unifié dans `swarm-control auth login|status|logout --runner hermes [--provider <P>]` et contrôle `auth hermes` dans `swarm-control doctor`.
  - Option `--provider` en CLI (`ask`, `run`, `auth`, `hermes`) et champ `provider` explicite sur `create_agent` et `agent_config(set)` ; visibilité de `auth.json` avec secrets masqués dans `agent_config(get)` et `swarm-control config`.
  - Prise en charge du partage des credentials depuis `<HERMES_HOME>/auth.json` / `.env`, replis d'installation natifs (`%LOCALAPPDATA%\hermes\bin\hermes.exe`, `.venv`, `~/.local/bin/hermes`, `~/.hermes/...`), `HERMES_ACCEPT_HOOKS=1`, `--no-restore-cwd` à la reprise avec `cwd`, renseignement de `RunResult.model`, `detect_provider` étendu (`openrouter`, `nous`, `openai-codex`, `kimi`, `mistral`) et conseils OAuth expiré / HTTP 401.
- **Antigravity (`agy`) — skills natifs et options avancées** :
  - Synchronisation automatique de `skill.md` vers `.agents/skills/<slug>/SKILL.md` avec frontmatter YAML et nettoyage à la suppression.
  - Options `effort`, `mode` et `account`, résolution `copyEnvFrom` par nom d'agent et messages d'erreur enrichis.

### Tests & Contrats

- Nouvelles suites e2e `tests/e2e/claude_auth.rs` et `tests/e2e/hermes_auth.rs`, faux CLI étendu (`examples/fake_cli/{auth,hermes}.rs`) et contrats gelés mis à jour (`tests/golden/help.txt`, `tests/golden/tools-instance.json`, 17 commandes CLI vérifiées en codes `0`/`1`/`2`).

## [0.4.4] - 2026-12-03

### Modifié

- **Documentation & visuels MCP Control (`README.md`, `assets/`)** : ajout de la capture HD du **Studio de création d'agent** (`assets/readme-mcp-control-create.png`) dans la section *Interface graphique : MCP Control* et nettoyage de `assets/readme-mcp-control.png` (sans annonce locale `swarm-control-1` non suivie).

## [0.4.3] - 2026-12-03

### Modifié

- **Dépôt 100 % Rust (`xtask/`, `.cargo/config.toml`)** : remplacement intégral des 8 scripts shell (`scripts/*.sh`) par le crate interne `xtask` (`cargo xtask check-encoding`, `version`, `release-check`, `verify`, `release`, `publish`, `smoke`, `measure`), natif sur Windows, Linux et macOS sans dépendance externe supplémentaire.
- **Suppression de `install.sh` et `install.ps1`** : l'installation passe désormais par `cargo install swarm-control`, `cargo binstall swarm-control` ou le téléchargement direct depuis GitHub Releases (`README.md`, `docs/RELEASE.md`, `docs/BENCHMARKS.md`).
- **CI / Release (`.github/workflows/ci.yml`, `.github/workflows/release.yml`)** : migration de toutes les étapes vers `cargo xtask` et ajout des tests unitaires `xtask` dans la CI.

## [0.4.2] - 2026-12-03

### Ajouté

- **Documentation & visuel MCP Control (`README.md`, `assets/readme-mcp-control.png`)** : ajout de la section *Interface graphique : MCP Control* avec capture haute définition de la vue Essaim Swarm, documentation du panneau mémoire TUI (`m`), de la commande `templates`, des options `build --path` / `--bridge` sans valeur, mise à jour de la version bibliothèque (`0.4`), des mesures de charge (`docs/BENCHMARKS.md`) et du dépannage Windows SmartScreen/Defender.
- **Windows : ressources de version et signature dans le pipeline** (`build.rs`, `Cargo.toml`, `.github/workflows/release.yml`, `docs/RELEASE.md`) : `swarm-control.exe` embarque désormais `VERSIONINFO` (`ProductName`, `CompanyName`, `FileVersion`/`ProductVersion`, `OriginalFilename`, description, copyright), l'icône `assets/windows/swarm-control.ico` et un manifeste (`asInvoker`, DPI par moniteur) via la dépendance de build `winresource`, réservée à la cible Windows. Le job `binaries` échoue si ces ressources manquent et signe l'exécutable avec Azure Trusted Signing lorsque la variable de dépôt `WINDOWS_CODE_SIGNING=azure-trusted-signing` est posée (mise en place décrite dans `docs/RELEASE.md`, section Windows). Réponse au faux positif `Trojan:Win32/Bearfoos.A!ml` sur la 0.4.0 : un exécutable qui dit qui il est, et signé, est bien plus rarement classé malveillant par les heuristiques de Defender ; la soumission de l'empreinte à Microsoft après chaque release reste la règle (`scripts/release.sh` le rappelle).

## [0.4.1] - 2026-11-29

Aucun changement fonctionnel : cette version existe pour produire un nouvel exécutable Windows.
Depuis la 0.4.0, seuls une correction de test (`run_control/disk` : PID impossible au lieu de 4242,
qui peut être vivant sur un runner) et `docs/TODO.md` ont changé.

### Corrigé

- **Windows** : l'exécutable de la 0.4.0 (`swarm-control-windows-x86_64.exe`, SHA-256
  `8d371539c80db0ea2941f3e3ce06932013cc645a686af9b29930898131783975`) est classé
  `Trojan:Win32/Bearfoos.A!ml` par Microsoft Defender après sa première exécution (mis en quarantaine
  40 minutes plus tard au relancement, puis à chaque réinstallation) : heuristique `!ml` par
  apprentissage automatique, faux positif sur un binaire non signé. MCP Control ne pouvait plus
  démarrer l'instance. Révision demandée à Microsoft (soumission « Software developer »).

## [0.4.0] - 2026-11-29

Aucune rupture : tout est additif. (Une `0.3.1` avait été préparée sans jamais être publiée ; ses
entrées sont reprises ici.) Le champ `runner` de `run_agent` n'est plus une énumération fermée mais
une chaîne : un client qui validait les trois valeurs natives doit accepter les noms génériques.

### Ajouté

- **Runners génériques décrits en JSON** (`src/runners/generic/`, `assets/runners/`) : `run_agent
  {runner:"gemini"}` lance `opencode`, `kilo`, `gemini`, `qwen`, `cline`, `openclaw` ou `grokbot`, et
  tout CLI décrit dans `<workspace>/runners/<nom>.json` (commande, livraison du prompt, reprise de
  session, modèle, extraction de la réponse en texte ou JSON), sans recompiler. Session gardée avec
  `agentName`, session morte oubliée une seule fois, mélange natif + générique dans un lot
  `tasks`. Les sept définitions intégrées sont testées avec un faux CLI mais **pas encore validées
  sur les vrais programmes** (voir `docs/RUNNERS.md`).
- Panneau mémoire dans la TUI (`src/tui/` : raccourci `m` sur ligne vide, lecture et suivi d'empreinte sur disque, recherche `? <mots>` / réinitialisation `?`, ajout `+ <texte>` avec filtrage des secrets).

- Compilation d'agent local (K12) : `SWARM_AGENT_PATH=<dossier>` et `swarm-control build <agent> --path <dossier>` font pointer la dépendance `swarm-control` du crate généré vers un dossier local (jamais par défaut ; sans eux, la version publiée reste épinglée).
- Pont HTTP par défaut (K13) : `--bridge` sans valeur et les units systemd générées (`unit:true`) lisent `bridgePort` depuis la définition de l'agent (`--bridge N` garde la priorité).
- Tâches planifiées par défaut des modèles : `x` (`15m`, `08:00-22:00`), `google` (`30m`, `08:00-20:00`) et `monitor` (`5m`) exposent `defaults.schedule` et l'estampillent à la création (`create_agent`) si aucun `schedule` explicite n'est déjà posé.
- Garde-fou de publication (`config::publish::guard`) branché dans le fil de travail des résidents (`src/residents/worker.rs` après `reload_env()`) : les tours des agents `x` et `google` reçoivent le marqueur `[PUBLICATION] verrouillée (mode brouillon uniquement)` tant que `SWARM_ALLOW_PUBLISH=1` n'est pas posé (y compris à chaud dans `.env`).
- Durcissement CI : workflow nocturne `.github/workflows/nightly.yml` (matrice 3 OS × 3 passages + `--no-default-features` + couverture `cargo-llvm-cov`), étape `clippy --no-default-features`, job `coverage` et auto-test de `scripts/check-encoding.sh` dans `.github/workflows/ci.yml`.
- Smoke release automatisé (`scripts/smoke.sh`, `44 / 44` contrôles) et job CI `smoke-release` dans `.github/workflows/release.yml` (bloquant `publish`) : création des 12 modèles, `list_agents {details:true}`, 12 tours `run_agent`, lot de 10 tâches parallèles, compilation réelle de `discord` et `whatsapp`, vérifications CLI et pont HTTP.
- Mesures de charge (`scripts/measure.sh --load [--json]` et `docs/BENCHMARKS.md`, mesurés sous Windows 11 le 2026-11-29 sur `swarm-control 0.3.0` release) :
  - Binaire release : `3.61 Mio` (`3 785 216` octets) ; agent headless au repos : `6.61 Mio` (`6 926 336` octets).
  - 24 résidents au repos : `6.42 Mio` (`6` fils) → `8.74 Mio` (`54` fils) actifs → `7.56 Mio` (`4` fils) après arrêt.
  - 10 tâches parallèles (`claude`/`hermes`/`antigravity`) : `10/10` réussies (`3048 ms` interne, `3281 ms` murale HTTP, `7.56 → 8.34 Mio`, `5` fils).
  - `kill` pendant un lot `SLEEP` (4 tâches) : `4/4` tués (`0` processus `fake_cli` orphelin, `8.46 → 8.88 → 8.59 Mio`, `5` fils).

### Corrigé

- Commentaire en double encodage dans `src/cli/args.rs` corrigé en UTF-8 propre.
- `run_control {action:"kill"}` complet (§4.7) : arrêt du tour et vidage de la file sur une autre instance (`stop {clearQueue:true}`), prise en compte d'un run actif ailleurs même lorsqu'un run terminé depuis moins d'une heure reste en mémoire, et repli disque par `runId` seul (`disk_entry_by_run_id`) ; vidage de la file avant d'interrompre le tour actif côté résident (`begin_stop` et MCP `stop`).

### Tests

- Tests TUI du panneau mémoire (`src/tui/{input,state,ui,mod}.rs`, dont `TestBackend`) et relecture sous `--no-default-features`.
- `tests/e2e/generic_runner.rs` (3 tests e2e) et tests unitaires de `src/runners/generic/` : spécification
  stricte, session sur 2 tours, session morte, mode texte, modèle requis, erreurs, lot mixte natif +
  générique, runner du workspace.
- 65 tests unitaires ajoutés dans les 15 modules jusque-là sans `#[cfg(test)]` (`tools/run_batch/{launch,routed}`, `tools/run_control/mod`, `tools/{schema,delete_agent}`, `registry/lifecycle`, `residents/{mod,host,server}`, `runners/antigravity/mod`, `runners/hermes/outcome`, `agents/update`, `agents/claude/create`, `agents/hermes/{create,exec}`).
- `tests/e2e/compiled.rs` : 3 tests e2e couvrant `SWARM_AGENT_PATH` et `swarm-control build --path`.
- `tests/e2e/agent_mode.rs` et tests unitaires `cli/args`, `cli/agent`, `agents/executable` : couverture de `--bridge` sans valeur, priorité explicite et unit systemd `--bridge`.
- `tests/e2e/multi_instance.rs` et unitaires (`registry/disk`, `residents/control`, `tools/run_control/{disk,mod}`) : 3 tests e2e à deux instances pour `run_control {action:"kill"}` (autre instance + file, run terminé < 1 h en mémoire, repli disque par `runId`).
- `tests/e2e/templates.rs` et unitaires (`agents/templates`) : validation, exposition dans `list_agents {templates:true}` et estampillage à la création des `schedule` par défaut (`x`, `google`, `monitor`).
- `tests/e2e/all_agents.rs` : couverture étendue aux 12 modèles sur `hermes` et `antigravity` (36 tests nominaux).
- `src/agents/list/hermes.rs` et `tests/e2e/hermes_profiles.rs` : relecture du profil témoin Hermes 0.1.2 (`tests/fixtures/0.1.2/hermes-home/profiles/bob`).
- `tests/e2e/publish_guard.rs` et `src/residents/worker.rs` (3 unitaires + 4 e2e) : verrouillage brouillon des résidents `x` et `google`, rechargement à chaud via `.env` et exclusion des autres modèles.
- `tests/e2e/resident.rs` et `examples/fake_cli/mcp.rs` : test e2e d'écriture d'un souvenir par `memory_store` sur le serveur MCP du résident, réinitialisation de session, puis relecture par `memory_search` au tour suivant.
- `tests/e2e/agent_mode.rs` : 4 tests e2e de robustesse du pont HTTP (JSON invalide, `Content-Length` menteur, deux `/reset` consécutifs, déconnexion client en plein tour).
- `tests/e2e/compiled.rs` : test `#[ignore]` `real_compilation_builds_and_serves_a_compiled_agent` (vraie compilation `--release` via `SWARM_AGENT_PATH`, `--version`, refus `--agent` et `GET /health` sur le binaire compilé).

### Documentation

- `README.md` et `docs/RESIDENT-AGENTS.md` : passerelle WhatsApp externe (webhook → `POST /send`, coupure à 30-60 s, mode asynchrone `202 {turnId}` / `GET /turn/<id>`) et agents `x` / `google` (serveurs MCP externes, OAuth et jetons hors binaire, mode brouillon par défaut et `SWARM_ALLOW_PUBLISH=1`).

## [0.3.0] - 2026-11-28

Version à **rupture** : les 7 outils MCP remplacent les 11 (voir « Modifié »). Un client MCP
(MCP Control, scripts) qui appelait les anciens noms doit être adapté ; rien d'autre ne casse.

### Modifié

- ⚠ **Rupture : 11 outils MCP → 7**, sans alias (les anciens noms n'existent plus ; un appel
  renvoie une erreur de protocole) :

  | Avant | Maintenant |
  |---|---|
  | `run_agents_parallel` | `run_agent {tasks:[…], waitAll}` (1 à 10 tâches ; `runner` et `prompt` dans chaque tâche) |
  | `agent_control` | `run_control` (même schéma : il agit sur les **runs**) |
  | `agent_start`, `agent_stop` | `agent_resident {action: start \| stop \| list}` |
  | `get_agent_configs`, `update_agent_config` | `agent_config {action: get \| set}` |
  | `list_templates` | `list_agents {templates:true}` |

  Inchangés : `create_agent`, `delete_agent`, `list_agents`, `run_agent` (un run seul).
  `agent_resident {action:"list"}` est nouveau : les agents actuellement résidents, avec leur URL.
  Les outils d'un agent résident (`ask`, `status`, `stop`…) ne changent pas.

- Modèle par défaut d'un agent Claude créé sans modèle : `claude-sonnet-5-5` (au lieu de
  `claude-sonnet-4-6`). `ANTHROPIC_MODEL` et `model` gardent la priorité.
- `swarm-control agents` affiche la **classe** de chaque agent (colonne `CLASSE`, `custom` si
  aucune n'est posée) ; `--json` ajoute le champ `class`.

### Corrigé

- Les tours `run_agent` et `run_agents_parallel` d'un agent nommé, exécutés par l'instance
  (attendus ou en arrière-plan), sont journalisés dans `bridge/history/` comme ceux d'un
  résident. Un tour jetable n'a toujours pas de journal.
- Le `.env` du workspace est relu à chaud par `create_agent`, `update_agent_config` et avant chaque
  tour : un identifiant ajouté pendant que l'instance tourne est vu sans la redémarrer.
- Résolution du runner d'un agent : un nom refusé (vide, `..`, séparateur) n'est plus jamais pris
  pour un agent, aucun chemin n'est construit avec lui (il pouvait viser le dossier des profils
  Hermes lui-même).

### Tests

- Fichiers témoins de la 0.1.2 relus (état, baux, historique, annonces LiteMCP, profils Claude et
  Antigravity) ; tests unitaires pour `agents::list`, `agents::lookup`, `sessions`, `owners`,
  `history` et `peers::discover`.

## [0.2.1] - 2026-11-28

### Ajouté

- **Modèle `trading`** (analyse de marchés et TradingView) et sa classe `trading` : 12 modèles
  intégrés, 12 classes (logo `hornet-pixel-trading.svg`).
- `class` dans `create_agent` (énumération des classes, défaut : celle du modèle) et dans
  `update_agent_config` (chaîne vide ou `"auto"` pour effacer) ; la classe se pose, se modifie ou
  se retire sans perdre `template`, `bridgePort` ni les variables d'environnement.
- Contrats publics étendus : l'aide et le parseur s'accordent dans les deux sens, un cas
  `0` / `1` / `2` par commande (les 15, `serve` compris), « agent occupé » (`AGENT_BUSY`) figé
  dans `mcp-errors.json`.

### Corrigé

- **Pairs Claude** : les serveurs MCP câblés directement dans `.mcp.<agent>.json` survivent au
  `refresh` — les pairs injectés sont suivis à part (`.swarm-peers.<agent>.json`) et seuls les
  pairs obsolètes sont retirés ; `list_agents {details:true}` remonte aussi ces serveurs directs.
- `--help` documente `templates` et `--bridge-dialect`, que le parseur acceptait sans les
  annoncer ; la ligne `build` ne montre plus `--release` (option de cargo, pas de swarm-control).
- `--instance N` : un numéro demandé mais en cours de réservation par une autre instance est
  refusé en le nommant, au lieu de « aucun numéro d'instance libre (1..=999) ».

## [0.2.0] - 2026-11-28

Version à **ruptures** : lire « Modifié » et « Retiré » avant de mettre à jour.

### Ajouté

- **Modèles d'agents** intégrés (`assets/templates/`) : `create_agent {template}` pour les 11
  agents du README, `swarm-control templates` en CLI, `list_templates` en MCP — l'instance passe
  de 10 à **11 outils** ; champ `class` publié par `status`, `list_agents` et `/status` du pont
  (le logo ne se devine plus sur le nom).
- **Mémoire native** par agent résident, sans base de données : outils MCP `memory_store` /
  `memory_search` / `memory_forget` (un souvenir par ligne dans
  `bridge/memory/<runner>-<agent>.jsonl`), portée `swarm` en lecture seule, filtrage des jetons à
  l'écriture.
- **Archétypes de l'essaim** : `run_agent {archetype}` (persona prête à l'emploi), permissions
  restreintes pour `explorer` et `verifier` ; `verify:true` fait relire le résultat par
  l'archétype `verifier` (champ `verified` ; sans `background:true`).
- **Dialectes du pont** : `--bridge-dialect discord|whatsapp|raw` ; `POST /send {async:true}` →
  `202 {turnId}` puis `GET /turn/<id>`.
- **Tâches planifiées** : `schedule` dans la définition d'un résident (même file que les
  demandes, `from: "schedule"`, pas de rafale après une veille) ; `--every <durée> "<prompt>"`
  et `--window HH:MM-HH:MM` font de même depuis la ligne de commande (mode agent), en prime
  sur la tâche de la définition — un intervalle et une fenêtre, pas un cron complet.
- **Compilation native des agents persistants** : `create_agent {executable:true}` génère le
  crate de l'agent sous `agents/<nom>/build/` et lance `cargo build --release` en arrière-plan
  (journal `logs/build-<nom>.log`), binaire dans `bin/<nom>` ; `swarm-control build <agent>`
  recompile au premier plan ; entrée de lib `serve_compiled`, crate généré sans secret. Sans
  `cargo` : erreur claire avec le lien rustup, l'agent est créé et reste utilisable depuis
  l'instance.
- **Mémoire et rechargement en CLI** : `swarm-control memory search|add|forget` (même fichier
  que les outils `memory_*`), et `swarm-control reload <agent>` / outil MCP `reload` du
  résident : le `.env` du workspace et `SWARM_EXTERNAL_ENV_PATH` sont relus à chaud dès que
  leur date de modification change, l'environnement système gardant la priorité.
- **Suivi de la compilation** : `create_agent {executable:true}` rend `build.runId` ; le build
  est un run `build:<agent>` visible par `agent_control status|list|kill`, sans bail sur
  l'agent ; `status` publie `rebuildNeeded` (binaire compilé avec une autre version) ;
  `swarm-control build` régénère le crate avant de compiler ; icône Windows de la classe
  (`resources/icon.ico`, 16/32/48 px) posée dans les ressources du binaire ; `doctor` rend
  une ligne « compilation d'agents » (cargo, cible de l'hôte, dossier partagé).
- **Anti-régression** : contrats publics figés dans `tests/golden/` (outils, aide, bannière,
  clés, erreurs MCP, variables d'environnement), fichiers témoins de la 0.1.2 dans
  `tests/fixtures/`, garde-fou de publication écrit (`SWARM_ALLOW_PUBLISH`, agents x / google —
  branchement du marqueur de tour à venir).

### Modifié

- ⚠ **Rupture** : un binaire `swarm-control` copié ou renommé sous un nom d'agent n'est plus
  servi ni démarré (code 2, message de migration) — un agent persistant se lance par son binaire
  **compilé** (voir « Compilation native des agents persistants »). `--agent NAME` reste
  disponible pour le développement et les tests ; un binaire compilé le **refuse** (code 2), il ne
  sert que son agent.

### Retiré

- ⚠ **Rupture** : compatibilité OverMind supprimée (variables `OVERMIND_*`, `~/.overmind`,
  `bridge/agents.json`) ; le dialecte « overmind-bridge » s'appelle dialecte Discord.

### Corrigé

- Test instable `resident_hosting::agent_stop_closes_the_server_and_frees_everything` (condition
  « le serveur ne sert plus cet agent » au lieu de « port fermé »).
- Import `std::time` confiné sous Windows (`owners/tests.rs`) ; `paste` (RUSTSEC-2024-0436,
  transitif de `ratatui`) ignoré dans `deny.toml` ; README ré-encodé ; lints clippy réglés
  (`cargo clippy -D warnings` vert).

## [0.1.2] - 2026-11-27

### Ajouté
- **Un exécutable par agent** : le binaire copié sous le nom d'un agent (`sniper`, `sniper.exe`),
  ou lancé avec `--agent NAME`, ne sert que cet agent (serveur MCP `swarm-<agent>`, file,
  session), sans serveur d'administration. `--port` fixe le port de son serveur MCP.
  `swarm_control::serve_agent("nom")` sert de `main` à un crate d'agent, et `create_agent`
  peut matérialiser l'exécutable dédié.
- **Pont HTTP compatible `overmind-bridge`** (`--bridge N`, mode agent) : `POST /send`
  (contexte `[DISCORD CONTEXT]`, réponse `{result, session_id}`, vide si l'agent a posté via
  MCP), `POST /reset`, `GET /status`, `GET /health` — un routeur Discord Node existant n'a qu'à
  changer de port. Les demandes passent par la file de l'agent.
- **Runner Antigravity (`agy`)** : création, configuration, liste et exécution d'agents via le
  CLI Antigravity en complément de Claude Code et Hermes.
- **CLI complète & TUI (`ratatui`)** : sous-commandes `serve`, `ask`, `status`, `history`,
  `reset`, `config`, `schema`, `agents`, `run`, `runs`, `doctor`, mode `--debug`, et interface
  terminal interactive (feature `tui` activée par défaut, désactivable en bibliothèque via
  `default-features = false`).
- **Agents résidents enrichis, historique & découverte de pairs** : journal rotatif des tours
  (`bridge/history/…jsonl`), outils MCP d'inspection (`history`, `logs`, `config`, `session`),
  découverte des pairs `swarm-*` et authentification serveur optionnelle.
- **Identité visuelle SVG animée** : bannière frelon cybernétique animée, console MCP
  multi-agents en direct, 6 classes d'agents (`Coordinator`, `Coder`, `Explorer`, `Verifier`,
  `Browser`, `Monitor`) et classe d'agents persistants (`Hornet Discord`, `Hornet WhatsApp`,
  `Hornet Customisable`), compatibles GitHub, crates.io et docs.rs.
- **Installation en une ligne** depuis l'exécutable publié : `install.ps1` (Windows, sans droits
  administrateur, ajout au PATH utilisateur) et `install.sh` (Linux / macOS, `~/.local/bin`).
- README réécrit pour les débutants : installation, premiers pas, glossaire, interface terminal,
  dépannage.

### Corrigé
- Message d'erreur de `serve --bridge` sans agent : espaces parasites retirés.
- Test `control` instable : l'état disque d'un run tué est attendu au lieu d'être lu aussitôt.
- Durcissement de la gestion des baux (`owners`) et de la détection de processus vivants.

## [0.1.1] - 2026-11-27

### Ajouté
- Logo en pied du README (visible sur crates.io), logo et icône d'onglet sur docs.rs,
  bannière en tête de la documentation.

### Corrigé
- Unix : un PID hors bornes (0 ou au-delà de `i32::MAX`, relu par `kill` comme `-1`) était vu
  vivant par `pid_alive` et pouvait être visé par `kill_tree` ; il est désormais ignoré.

## [0.1.0] - 2026-11-26

Première version.

### Ajouté
- Serveur MCP natif (LiteMCP, Streamable HTTP stateless) avec 10 outils : `run_agent`,
  `run_agents_parallel`, `agent_control`, `agent_start`, `agent_stop`, `create_agent`,
  `list_agents`, `get_agent_configs`, `update_agent_config`, `delete_agent`.
- **Agents résidents** : `agent_start` / `create_agent resident:true` / `--resident` chargent un
  agent en mémoire avec son propre serveur MCP (`swarm-<agent>`, annoncé dans le registre
  LiteMCP), une file de demandes et un fil de travail. Outils de l'agent : `ask` (file FIFO, même
  session, refus des cycles via `via`), `status`, `stop`. Un seul hôte par agent entre instances
  (bail d'hébergement).
- **Instances numérotées** : `swarm-control-N` (premier numéro libre ou `--instance N`, réservé par
  un bail), annoncée dans le registre LiteMCP avec balayage des annonces mortes.
- **Routage** : `run_agent` / `run_agents_parallel` d'un agent résident sont transmis à son hôte
  (`routedTo` dans la réponse) ; repli à la demande sans hôte ou si l'hôte est injoignable.
- Garde anti-panique d'un run : un run qui panique se termine en échec et libère son bail.
- Agents persistants Claude Code et Hermes : reprise automatique de session
  (`bridge/state/<runner>-<agent>.json`, un fichier par agent ; l'ancien `bridge/agents.json`
  reste lu), retente à neuf si la session est périmée.
- Bail inter-process par agent (`bridge/owners/`, création exclusive, battement de cœur,
  reprise sérialisée d'un bail périmé) : plusieurs instances `swarm-control` peuvent partager
  un workspace sans jamais lancer le même agent en même temps.
- Registre de processus (mémoire + dernier run dans l'état de l'agent) : statut, PID, sortie
  en direct, `wait`, `kill` de l'arbre de processus, balayeur d'orphelins.
- Runs en arrière-plan (`background:true`) et en parallèle (`run_agents_parallel`).
- Jetons de secours Claude sur 401/429/5xx, alias de modèles, `cloneFrom` pour Hermes.
- Agents Claude (`.claude/`) et Hermes (profils) compatibles avec l'OverMind TS.
