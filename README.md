<div align="center">

<img src="https://raw.githubusercontent.com/DeamonDev888/swarm-control/main/assets/pixel/hornet-pixel-banner.svg" alt="swarm-control — Agents IA persistants, orchestrés par MCP natif" width="760" />

<br />

[![CI](https://github.com/DeamonDev888/swarm-control/actions/workflows/ci.yml/badge.svg)](https://github.com/DeamonDev888/swarm-control/actions/workflows/ci.yml)
[![Crates.io](https://img.shields.io/crates/v/swarm-control.svg?color=F97316)](https://crates.io/crates/swarm-control)
[![docs.rs](https://img.shields.io/docsrs/swarm-control?color=22D3EE)](https://docs.rs/swarm-control)
[![LiteMCP](https://img.shields.io/crates/v/litemcp.svg?label=LiteMCP&color=8B5CF6)](https://github.com/DeamonDev888/litemcp)
[![Rust 1.85+](https://img.shields.io/badge/rust-1.85%2B-F97316.svg?logo=rust&logoColor=white)](https://www.rust-lang.org)
[![Binaire](https://img.shields.io/badge/binaire-~3%20Mio-06B6D4.svg)](#léger-mesuré)
[![Licence](https://img.shields.io/badge/licence-MIT%20%2F%20Apache--2.0-64748B.svg)](LICENSE-MIT)

<br />

**Des agents IA qui se souviennent, tournent en continu et se parlent entre eux.**
Un seul exécutable d'environ 3 Mio, rien d'autre à installer — propulsé par [LiteMCP](https://github.com/DeamonDev888/litemcp).

[Installer](#1-installer) · [Premiers pas](#2-premiers-pas) · [Interface graphique](#interface-graphique--mcp-control) · [Un agent = un exécutable](#3-un-agent--un-exécutable) · [Commandes](#commandes) · [Outils MCP](#les-8-outils-mcp) · [Dépannage](#dépannage) · [Architecture](docs/ARCHITECTURE.md)

</div>

---

Runners pris en charge : **Claude Code** (`claude`), **Hermes** (`hermes`), **Antigravity** (`agy`), **AutoClaw** (`autoclaw`) et **AgentArena** (`arena`), plus sept CLI décrits en JSON (`opencode`, `kilo`, `gemini`, `qwen`, `cline`, `openclaw`, `grokbot`) et les vôtres, sans recompiler : voir [docs/RUNNERS.md](docs/RUNNERS.md).

<div align="center">
  <img src="https://raw.githubusercontent.com/DeamonDev888/swarm-control/main/assets/pixel/swarm-live-strip.svg" alt="swarm-control — agents de l'essaim : coordinator, coder, explorer, browser, monitor, verifier" width="740" />
  <img src="https://raw.githubusercontent.com/DeamonDev888/swarm-control/main/assets/pixel/swarm-persistent-bridges.svg" alt="swarm-control — agents persistants Discord, WhatsApp, X, Google, Trading et Custom" width="740" />
</div>

---

## 1. Installer

### Avec Rust (`cargo` / `cargo-binstall`)

```bash
# Compilation depuis crates.io
cargo install swarm-control

# Ou binaire précompilé (sans compiler) via cargo-binstall
cargo binstall swarm-control
```

### Téléchargement direct (sans Rust)

Prenez l'exécutable prêt à l'emploi de votre système sur la [page des releases](https://github.com/DeamonDev888/swarm-control/releases/latest) :

| Système | Fichier |
|---|---|
| Windows 64 bits | [`swarm-control-windows-x86_64.exe`](https://github.com/DeamonDev888/swarm-control/releases/latest/download/swarm-control-windows-x86_64.exe) |
| Linux x86_64 | [`swarm-control-linux-x86_64`](https://github.com/DeamonDev888/swarm-control/releases/latest/download/swarm-control-linux-x86_64) |
| Linux ARM (Raspberry Pi, VPS ARM) | [`swarm-control-linux-aarch64`](https://github.com/DeamonDev888/swarm-control/releases/latest/download/swarm-control-linux-aarch64) |
| macOS Apple Silicon (M1, M2…) | [`swarm-control-macos-aarch64`](https://github.com/DeamonDev888/swarm-control/releases/latest/download/swarm-control-macos-aarch64) |
| macOS Intel | [`swarm-control-macos-x86_64`](https://github.com/DeamonDev888/swarm-control/releases/latest/download/swarm-control-macos-x86_64) |

Puis renommez-le `swarm-control` (`swarm-control.exe` sous Windows) et, sous Linux/macOS, rendez-le exécutable :

```bash
chmod +x swarm-control
./swarm-control --version
```

Chaque version publie aussi des archives `.zip` / `.tar.gz` avec leur somme SHA-256.

### Vérifier que tout est prêt

```bash
swarm-control --version
swarm-control doctor
```

`doctor` passe tout en revue et affiche `✓` ou `✗` pour chaque point : le workspace, les droits d'écriture,
**quels runners sont installés** (`claude`, `hermes`, `agy`, `autoclaw`) et l'état d'authentification Claude, Hermes et AutoClaw. Il vous en faut **au moins un**.

> **Compte Claude (Pro / Max / Team)** : connectez votre compte Claude une fois avec `swarm-control auth login` (lance l'OAuth officiel `claude auth login`) ; vous n'avez pas besoin de clé `ANTHROPIC_AUTH_TOKEN` / `ANTHROPIC_API_KEY`. Vérifiez à tout moment avec `swarm-control auth status`.
>
> **Hermes Agent (`NousResearch/hermes-agent`)** : connectez et pilotez Hermes intégralement depuis `swarm-control` — `swarm-control auth login --runner hermes [--provider <P>]`, `swarm-control hermes status`, ou toute commande native Hermes (`swarm-control hermes model`, `skills list`, `mcp list`, `fallback list`, `profile list`, `portal`, `gateway`, `sessions`, `config`…). Utilisez `--agent <profil>` pour cibler un profil spécifique.

> Pas encore de runner ? Installez par exemple [Claude Code](https://docs.claude.com/fr/docs/claude-code) puis relancez `swarm-control doctor`.

---

## 2. Premiers pas

### Étape 1 — Démarrer le serveur

```bash
swarm-control
```

Il affiche son adresse, par exemple `http://127.0.0.1:23080/mcp`. Laissez cette fenêtre ouverte.
(Le port est le premier libre entre 23080 et 23099 ; `--port 23085` pour en imposer un.)

### Étape 2 — Le brancher à Claude Code (ou tout client MCP)

```bash
claude mcp add --transport http swarm http://127.0.0.1:23080/mcp
```

Autres clients (Cursor, Claude Desktop, …) : ajoutez ceci à leur configuration MCP :

```json
{ "mcpServers": { "swarm": { "type": "http", "url": "http://127.0.0.1:23080/mcp" } } }
```

### Étape 3 — Parler à vos agents

Dans Claude Code, demandez simplement en français :

> *« Crée un agent `architecte` avec le runner claude, c'est un architecte logiciel. Puis demande-lui un plan d'API. »*

Claude utilisera tout seul les outils de `swarm-control` :

```text
create_agent(name:"architecte", runner:"claude", prompt:"Tu es un architecte logiciel…")
run_agent(runner:"claude", agentName:"architecte", prompt:"Propose un plan d'API")   ← session créée
run_agent(runner:"claude", agentName:"architecte", prompt:"Détaille l'étape 2")      ← il se souvient
```

Vous pouvez aussi tout faire **depuis le terminal**, sans client MCP :

```bash
swarm-control agents                                  # liste vos agents
swarm-control run architecte "Détaille l'étape 3"      # un tour, avec sa mémoire
swarm-control runs                                    # ce qui tourne / a tourné
```

---

## Interface graphique : MCP Control

Si vous préférez piloter votre essaim visuellement, [**MCP Control**](https://github.com/DeamonDev888/mcp-control) détecte automatiquement vos instances `swarm-control` (`23080–23099`) et vos agents résidents, et offre un tableau de bord dédié **Essaim Swarm** :

![MCP Control — vue Essaim Swarm : topologie en direct, indicateurs KPI, orchestrateurs et agents résidents](https://raw.githubusercontent.com/DeamonDev888/swarm-control/main/assets/readme-mcp-control.png)

- **Topologie en direct (`LIVE`)** : orchestrateurs, agents résidents MCP, compteurs KPI et logos animés par classe d'agent.
- **Studio de création d'agent** : choix guidé de l'archétype/modèle métier, du runner natif (`claude`, `hermes`, `antigravity`, `autoclaw`), de la classe SVG animée et du modèle IA :

![MCP Control — Studio de création d'agent Swarm : archétypes, runners natifs et emblèmes SVG animés](https://raw.githubusercontent.com/DeamonDev888/swarm-control/main/assets/readme-mcp-control-create.png)

- **Pilotage complet** : démarrage/arrêt des résidents (`agent_resident`), runs parallèles natifs et génériques (`run_agent {tasks}`), streaming en direct (`run_control`), édition des configurations avec câblage MCP 1-clic, mémoire sémantique et tiroir Bridge HTTP.
- **Installation 1-clic** : `swarm-control` est également disponible directement dans la Boutique de MCP Control.

---

## 3. Un agent = un exécutable

C'est la façon la plus simple de faire vivre un agent : **compilez-lui son propre exécutable**.
Son nom et sa classe sont gravés dans le binaire ; lancé seul, il ne sert que cet agent.

Depuis votre client MCP, à la création de l'agent :

```text
create_agent(name:"discord", runner:"claude", prompt:"Tu es…", executable:true)
→ {"created":"discord", "executable":"<workspace>/bin/discord", "build":{"status":"building", "log":"<workspace>/logs/build-discord.log", …}}
```

`executable:true` génère un petit crate sous `<workspace>/agents/discord/build/`, puis lance
`cargo build --release` **en arrière-plan** (journal : `<workspace>/logs/build-discord.log`). Le
binaire arrive dans `<workspace>/bin/discord` (`discord.exe` sous Windows) : ajoutez ce dossier au
`PATH`, ou appelez-le par son chemin — les exemples ci-dessous écrivent `discord`.

Il faut `cargo` sur la machine. Sans lui, l'agent est **quand même créé** et utilisable depuis
l'instance (`run_agent` sur l'agent `discord`) ; l'échec, avec le lien d'installation
([rustup](https://rustup.rs)), est écrit dans le journal de compilation. Rust installé, terminez avec
`swarm-control build discord`, qui recompile au premier plan.

Ensuite :

```bash
discord                          # ouvre une interface terminal pour discuter avec l'agent
discord ask "résume le salon"    # pose une question et affiche la réponse
discord status                   # occupé ? libre ? combien de demandes en attente ?
discord history                  # ses derniers échanges
discord reset                    # oublie la conversation : repart à zéro
```

> **Pour développer ou tester, sans binaire** : `swarm-control --agent discord` sert l'agent
> `discord` du workspace ; les mêmes commandes s'écrivent `swarm-control --agent discord ask "…"`.
> Un binaire compilé, lui, **refuse `--agent`** (code 2) : il ne sert que son agent.

> **Mise à jour depuis une version antérieure** : une copie renommée de `swarm-control`
> (`discord.exe` = copie de `swarm-control.exe`) ne sert plus d'agent depuis la 0.2.0 — son
> lancement est refusé, avec un message de migration. Compilez l'agent à la place.

### L'interface terminal

| Touche | Action |
|---|---|
| Tapez + `Entrée` | envoie le message à l'agent |
| `Échap` | efface le message en cours |
| `↑` `↓` `PgUp` `PgDn` / molette | fait défiler la conversation · `Fin` revient en bas |
| `r` | oublie la session (nouvelle conversation) |
| `s` | arrête la réponse en cours |
| `d` | affiche / masque le panneau debug |
| `m` | affiche / masque le **panneau mémoire** (`? <mots>` pour chercher, `?` pour réinitialiser, `+ <texte>` pour ajouter — secrets filtrés) |
| `q` | quitte l'interface (l'agent continue) · `Ctrl-C` quitte **et** arrête l'agent |

Les raccourcis à une lettre ne marchent que quand le champ de message est vide.

### Agent permanent (serveur, bot Discord…)

```bash
discord --headless --bridge 3011
```

- `--headless` : pas d'interface, l'agent attend les demandes (idéal en service ou sur un VPS).
- `--bridge 3011` (ou `--bridge` sans valeur pour utiliser `bridgePort` de la définition de l'agent) : ouvre un petit pont HTTP pour un bot externe, par exemple un routeur Discord (un routeur existant qui poste déjà `/send`, comme l'ancien `overmind-bridge`, n'a qu'à changer de port) :

| Route | Rôle |
|---|---|
| `POST /send` | `{message, userId, username, channelId}` → réponse de l'agent `{result, session_id}` |
| `POST /reset` | oublie la session |
| `GET /status` · `GET /health` | état de l'agent · sonde de vie |

- **Passerelle WhatsApp externe** : `--bridge-dialect whatsapp` active le format `[WHATSAPP CONTEXT]` (`{message, chat, sender, group}`). Pour les passerelles et webhooks qui coupent à 30-60 s, `POST /send` avec `{"async":true}` répond aussitôt `202 {"turnId":…}` et laisse consulter le résultat via `GET /turn/<id>`.
- **Agents `x` et `google`** : s'appuient sur des serveurs MCP externes (`serveur_x`, `serveur_google`) avec jetons et OAuth gérés hors binaire par l'environnement (`.env`), en **brouillon par défaut** tant que `SWARM_ALLOW_PUBLISH=1` n'est pas posé — détails dans [docs/RESIDENT-AGENTS.md](docs/RESIDENT-AGENTS.md#agents-x-google-et-passerelle-whatsapp).

Sous Linux, `create_agent(…, executable:true, unit:true)` écrit en plus un service systemd prêt à l'emploi
(`<workspace>/bridge/units/swarm-<agent>.service`). Il n'est **jamais activé tout seul** : l'outil vous rend la
commande `sudo systemctl enable --now …` à lancer quand vous êtes prêt.

---

## Commandes

```text
swarm-control [COMMANDE] [OPTIONS]        swarm-control --help pour le détail
```

| Commande | À quoi ça sert |
|---|---|
| *(aucune)* ou `serve` | démarre le serveur MCP (ou l'agent seul, en mode agent) |
| `auth <action>` | authentification Claude, Hermes (`--runner hermes`, `--provider P`) ou AutoClaw (`--runner autoclaw`, `--agent NAME`, `--provider zai|bigmodel`) : `login`, `status`, `logout` |
| `autoclaw <cmd>` | pilote le harnais AutoClaw : `profiles`, `inspect`, `launch`, `stop [--force]`, `adopt`, `purge`, `models`, `doctor`, `login`, `status`, `logout` (profils isolés : un profil = un dossier = un compte ; [docs/AUTOCLAW.md](docs/AUTOCLAW.md)) |
| `hermes <cmd> [args…]` | pilote Hermes nativement (`status [--json]`, `login [P]`, `logout [P]`, `auth`, `model`, `fallback`, `profile`, `skills`, `mcp`, `sessions`, `config`, `gateway`, `portal`, `doctor`… ; `--agent P` pour cibler un profil) |
| `doctor` | diagnostic de l'installation : ✓ / ✗ |
| `agents` | liste les agents et où ils tournent |
| `templates` | liste les 12 modèles d'agents intégrés et ceux du workspace |
| `run <agent> "<texte>"` | un tour pour un agent nommé |
| `runs` | dernier run de chaque agent (statut, PID, fin) |
| `build <agent>` | recompile au premier plan le binaire dédié d'un agent ([3. Un agent = un exécutable](#3-un-agent--un-exécutable)) ; `--offline` sans réseau, `--path DIR` pour un crate local |
| `ask "<texte>"` | pose une question à l'agent (`--agent NAME`, ou depuis le binaire compilé de l'agent) |
| `status` | état de l'agent |
| `history [-n N]` | derniers échanges de l'agent |
| `reset` | oublie la session de l'agent |
| `config [--file NOM]` | fichiers de configuration de l'agent (secrets masqués) |
| `schema <outil>` | format attendu par un outil MCP |

Options utiles : `--workspace DIR` (autre dossier de travail), `--port N`, `--resident alice,bob` (démarre des
agents résidents avec le serveur), `--model M`, `--json` (sortie brute pour les scripts), `--debug` (journal détaillé).

Tâches planifiées : un agent résident dont le fichier de définition porte un champ `schedule` reçoit un tour dans sa
file à chaque intervalle — `{"every":"5m","prompt":"Vérifie tes mentions","window":"09:00-18:00"}`, ou la chaîne
`"5m Vérifie tes mentions"` sans fenêtre horaire. Les drapeaux `--every <durée> "<prompt>"` et
`--window HH:MM-HH:MM` font la même chose depuis la ligne de commande (`swarm-control --agent discord --every 5m "Vérifie tes mentions" --window 09:00-18:00`) :
la tâche de la ligne de commande prime sur celle de la définition. Un intervalle et une
fenêtre, pas un cron complet.

---

## Les 8 outils MCP

Ce sont les outils que votre client MCP (Claude Code…) voit quand il est branché sur `swarm-control`.

| Outil | Rôle |
|---|---|
| `create_agent` | Crée un agent : nom, runner, personnalité, modèle, serveurs MCP. Options : `template` (partir d'un modèle), `class`, `authMode` (Claude : `auto`, `account` pour compte connecté, `token`), `provider` (Hermes : provider d'inférence explicite), `resident:true` (l'allume aussitôt), `executable:true` (compile son binaire dédié, voir [3. Un agent = un exécutable](#3-un-agent--un-exécutable)), `unit:true` (service systemd, Linux), `cloneFrom` (Hermes : réutilise les clés d'un profil). |
| `run_agent` | Fait travailler un agent. Avec `agentName` : il reprend sa conversation. Sans : agent **jetable**, un seul tour — `archetype` (`coder`, `explorer`, `verifier`…) lui donne la persona prête à l'emploi de son modèle, et `verify:true` fait relire le résultat par l'archétype `verifier` (permissions restreintes pour `explorer` et `verifier`). `background:true` rend la main tout de suite avec un `runId`. `tasks:[…]` lance **jusqu'à 10 agents en même temps**, runners mélangés (`waitAll:false` : dès le premier succès). |
| `run_control` | Suivre un run : `status`, `stream` (sortie en direct), `wait`, `kill`, `list`. |
| `agent_resident` | Résidence d'un agent : `start` (l'allume), `stop` (l'éteint), `list` (ceux qui sont allumés, avec leur URL). |
| `list_agents` | Tous les agents, leur classe (logo), leur session, leur run en cours, leur adresse s'ils sont résidents ; `details:true` ajoute modèle, serveurs MCP et taille du prompt. `templates:true` liste à la place les modèles : les 12 intégrés et ceux de `<workspace>/templates/` (`create_agent {template}` les instancie ; `swarm-control templates` fait la même chose en CLI). |
| `agent_config` | `get` : fichiers d'un agent, **secrets masqués** (`auth.json` inclus pour Hermes). `set` : change modèle, `provider` (Hermes), classe, serveurs MCP, variables, prompt. |
| `delete_agent` | Supprime l'agent, sa session et son exécutable dédié (refusé s'il est en train de travailler). Pour `autoclaw` : supprime l'agent, **conserve le dossier du profil AutoClaw** (compte et données ; `autoclaw_profile {purge}` le supprime explicitement). |
| `autoclaw_profile` | Harnais AutoClaw : `list` (profils, comptes, instances, modèles), `inspect`, `launch`/`stop` (fenêtre d'un profil), `adopt` (crée l'agent lié au profil), `purge` (supprime dossier du profil — refusé si l'agent existe ou la fenêtre tourne), `models` (catalogue de modèles des comptes), `doctor`. |

Chaque outil publie un JSON Schema : les arguments invalides sont refusés avec la liste des problèmes.

---

## Agents résidents

Un agent **résident** reste allumé : il a son propre petit serveur MCP (`swarm-<agent>`), une **file d'attente**
et traite les demandes une par une, toujours dans la même conversation.

```text
agent_resident(action:"start", name:"alice")
→ {"agent":"alice","url":"http://127.0.0.1:23082/mcp", …}
```

Son serveur expose : `ask` (poser une question), `status`, `stop`, ainsi que `history`, `logs`, `config` et `session`
pour l'inspecter, `reload` pour relire son `.env`, et `memory_store` / `memory_search` / `memory_forget` pour sa mémoire (voir « Mémoire native »).

Bon à savoir :

- **Un agent n'est allumé qu'à un seul endroit**, même avec plusieurs `swarm-control` ouverts : un deuxième `agent_resident(start)` est refusé et indique où il tourne déjà.
- Si vous appelez `run_agent` sur un agent résident, la demande est **transmise automatiquement** là où il tourne.
- Les agents peuvent **s'appeler entre eux** (`ask`) ; les boucles (A → B → A) sont détectées et refusées.
- Plusieurs serveurs sur la même machine ? Chacun prend un numéro (`swarm-control-1`, `-2`…, ou `--instance N`).

Guide détaillé : [docs/RESIDENT-AGENTS.md](docs/RESIDENT-AGENTS.md).

### Agents de l'arène (runner `arena`)

Le runner `arena` héberge les agents de trading d'[AgentArena](https://github.com/DeamonDev888/AgentArena) :
swarm-control les **crée**, les rend **résidents** (visibles dans l'onglet Swarm de MCP Control) et exécute
chacun de leurs tours ; l'identité (clé Ed25519, bloc `[[agents]]` d'`arena.toml`) et la conversation de saison
(Postgres) restent gérées par le binaire `arena`.

```text
create_agent(name:"trade8", runner:"arena", class:"trading", prompt:"Tu es…")   ← arena swarm add (toujours résident)
run_agent(runner:"arena", agentName:"trade8", prompt:"Où en es-tu ?")         ← message d'opérateur hors tick
delete_agent(name:"trade8", runner:"arena")                                   ← arena swarm remove
```

- Un tour lance `arena swarm turn <agent>` (prompt sur stdin) ; le conductor d'AgentArena envoie ses ticks,
  réveils et compactions par `run_agent`, routés dans la file du résident.
- Au démarrage, l'instance rend résidents tous les agents `arena` du workspace.
- Profil : `<workspace>/agents/<nom>/.arena/{prompt.md, settings.json}`, sans aucun secret.

### Agents AutoClaw (runner `autoclaw`)

Le runner `autoclaw` pilote [AutoClaw](https://z.ai) — l'application desktop multi-profils (un profil =
un dossier = un compte Z.AI / BigModel). Un **agent** swarm-control = un **profil** AutoClaw :

```text
create_agent(name:"compte9", runner:"autoclaw", model:"GLM-5.3-Flash")     ← profil dédié + moteur isolé
run_agent(runner:"autoclaw", agentName:"compte9", prompt:"…")              ← tour headless (moteur zcode)
autoclaw_profile(action:"launch", profile:"compte9")                      ← ouvre la fenêtre du profil
```

- **Deux vies par profil** : la fenêtre (application, son compte) et le tour headless (moteur `zcode.cjs`
  embarqué, lancé en mode Node avec son propre dossier de données et sa propre connexion —
  `swarm-control auth login --runner autoclaw --agent <nom>`). Les jetons de l'application ne sont
  jamais extraits : swarm-control ne lit que `account-profile.json` et `remote-snapshot.json`.
- `autoclaw profiles` / `autoclaw_profile {action:"list"}` listent profils, comptes, instances et
  catalogue de modèles (`GLM-5.3-Flash`, `GLM-5.4`…) ; `adopt` crée l'agent d'un profil existant,
  `purge` supprime explicitement le dossier d'un profil (refusé si l'agent existe ou la fenêtre tourne).
- `delete_agent` conserve le dossier du profil ; `stop [--force]` ferme la fenêtre d'un profil.

Guide complet : [docs/AUTOCLAW.md](docs/AUTOCLAW.md).
### Mémoire native

Un agent résident garde des **souvenirs** en dehors de sa conversation — préférences, décisions,
leçons — qu'il écrit et retrouve lui-même, par mots-clés. Rien à installer, pas de base de données :
quand l'agent est résident, ces outils lui sont exposés comme le serveur MCP `memory` de sa configuration.

| Outil | Rôle |
|---|---|
| `memory_store` | Mémorise un fait (texte court, mots-clés facultatifs) et rend son id. |
| `memory_search` | Cherche par mots-clés (casse et accents ignorés), les plus pertinents d'abord : termes trouvés + récence. |
| `memory_forget` | Oublie un souvenir par son id. |

- Un souvenir par ligne JSON dans `<workspace>/bridge/memory/<runner>-<agent>.jsonl` (par exemple `claude-discord.jsonl`) ; le fichier a un plafond de taille, au-delà duquel il est compacté.
- `memory_search {scope:"swarm"}` lit, en lecture seule, la mémoire des autres agents du même workspace.
- Un texte ou un mot-clé qui contient une clé ou un jeton est refusé à l'écriture : aucun secret n'est mémorisé.
- La mémoire ne remplace pas la session : celle-ci garde la conversation (reprise par le runner), la mémoire garde les faits.

---

## Configuration

Tout est optionnel. Les variables peuvent aussi être mises dans un fichier `.env` du workspace.

| Variable | Rôle |
|---|---|
| `SWARM_WORKSPACE` | dossier de travail (sinon `--workspace`, sinon `~/.swarm-control`) |
| `SWARM_TIMEOUT_MS` | durée maximale d'un run (défaut : 15 min) |
| `SWARM_TOKEN` | jeton exigé par les serveurs MCP (`Authorization: Bearer …`) — **obligatoire** pour écouter ailleurs qu'en local |
| `SWARM_DEBUG=1` | journal détaillé, comme `--debug` |
| `SWARM_CLAUDE_PERMISSIONS` | permissions passées à Claude (défaut `--dangerously-skip-permissions`) |
| `CLAUDE_BIN`, `HERMES_BIN`, `AGY_BIN`, `AUTOCLAW_BIN` | chemin des runners s'ils ne sont pas dans le `PATH` (AutoClaw : défaut `%LOCALAPPDATA%\\Programs\\AutoClaw2\\AutoClaw2.exe`) |
| `HERMES_HOME` | dossier des profils Hermes |
| `SWARM_EXTERNAL_ENV_PATH` | fichier `.env` externe lu en plus de ceux du workspace |
| `SWARM_HISTORY_MAX` | taille du journal d'un agent avant rotation, en octets (sinon défaut interne, 5 Mio) |
| `SWARM_ALLOW_PUBLISH=1` | lève le garde-fou de publication des agents `x` et `google` ; absente = brouillon seulement |
| `SWARM_ANTIGRAVITY_PERMISSIONS` | permissions passées au runner Antigravity (défaut `--dangerously-skip-permissions`) |
| `SWARM_AGENT_PORT` | port imposé au serveur d'un agent résident (`0` = port éphémère ; sert surtout au harnais de tests) |
| `SWARM_AGENT_PATH` | chemin local du crate `swarm-control` pour compiler un agent avec des changements non publiés (développement, CI ; sinon version publiée) |
| `SWARM_SKIP_AGENT_BUILD=1` | saute la compilation du binaire dédié d'un agent (tests, CI sans Rust) |
| `AUTOCLAW_ENGINE` | chemin du moteur `zcode.cjs` (défaut : `<binaire AutoClaw>\\resources\\vendor\\zcode\\zcode.cjs`) |
| `AUTOCLAW_PROFILES_ROOT` | racine des profils AutoClaw (défaut : `~/AutoClaw-profils`) |
| `AUTOCLAW_TURN_TIMEOUT_SECS` | durée maximale d'un tour headless autoclaw (défaut 1800 s) |
| `ARENA_BIN` | chemin du binaire `arena` (sinon `/opt/agent-arena/bin/arena` sous Linux, puis le `PATH`) |
| `ARENA_CONFIG`, `ARENA_ENV_FILE` | `arena.toml` et fichier d'environnement d'AgentArena, transmis à `arena swarm …` |
| `ARENA_TURN_TIMEOUT_SECS` | durée maximale d'un tour d'agent arena (défaut 900 s) |
| `SWARM_ARENA_AUTOHOST=0` | ne pas rendre résidents les agents `arena` au démarrage de l'instance |
| `SWARM_AGENT_NAME`, `SWARM_RUNNER` | posées par swarm-control pour le processus du runner (internes, à ne pas régler) |

Alias de modèles : `<workspace>/model-aliases.json` → `{"rapide": "claude-haiku-5-5"}`.

> **OverMind n'est plus supporté** : utilisez uniquement les variables `SWARM_*` ci-dessus et un workspace swarm-control.

### Sécurité — à lire

- Par défaut, le serveur n'écoute **qu'en local** (`127.0.0.1`) : personne d'autre ne peut s'y connecter.
- Les agents tournent **sans demande de permission** (`--dangerously-skip-permissions`) : ils peuvent lire, écrire et exécuter dans leur dossier. Donnez-leur des tâches en conséquence.
- Pour écouter sur le réseau (`--host 0.0.0.0`), un `SWARM_TOKEN` est **exigé** : sans lui, le démarrage est refusé.
- Aucun secret n'est écrit dans les fichiers passés à Claude ; les jetons passent par l'environnement.

---

## Dépannage

<details>
<summary><b>« swarm-control » n'est pas reconnu / command not found</b></summary>

Ouvrez un **nouveau** terminal (le `PATH` n'est relu qu'au démarrage) et vérifiez que le dossier contenant `swarm-control` (ex. `~/.cargo/bin` ou `~/.local/bin`) est bien dans votre `PATH`.
</details>

<details>
<summary><b>Windows affiche « Windows a protégé votre ordinateur » (SmartScreen) ou Defender bloque le binaire</b></summary>

`swarm-control.exe` embarque ses ressources `VERSIONINFO`, son icône et son manifeste Windows, mais les builds communautaires non signés par certificat Authenticode peuvent déclencher SmartScreen ou une heuristique Defender (`!ml`).
Cliquez sur **Informations complémentaires → Exécuter quand même** (ou installez via `cargo install swarm-control`), et si Defender met le fichier en quarantaine : **Sécurité Windows → Protection contre les virus → Historique de protection → Autoriser**.
</details>

<details>
<summary><b>macOS refuse d'ouvrir le fichier</b></summary>

Si vous l'avez téléchargé avec un navigateur : `xattr -d com.apple.quarantine ./swarm-control` (ou installez via `cargo install swarm-control` / `cargo binstall swarm-control`).
</details>

<details>
<summary><b>doctor dit que <code>claude</code> / <code>hermes</code> / <code>agy</code> / <code>autoclaw</code> est introuvable</b></summary>

Le runner n'est pas installé, ou pas dans le `PATH`. Installez-le, ou indiquez son chemin :
`CLAUDE_BIN`, `HERMES_BIN`, `AGY_BIN`, `AUTOCLAW_BIN`.
</details>

<details>
<summary><b>Un agent Hermes neuf ne répond pas (erreur de clé)</b></summary>

Connectez un provider globalement (`swarm-control hermes login <provider>` ou `swarm-control auth login --runner hermes --provider <provider>`, partagé par les profils) ou directement dans le profil (`swarm-control hermes --agent <nom> auth add <provider>`). Vous pouvez aussi créer l'agent avec `cloneFrom:"<profil qui marche>"` pour copier sa config, son `.env` et ses skills.
</details>

<details>
<summary><b>Erreur <code>AGENT_BUSY</code></b></summary>

L'agent est déjà en train de travailler (deux réponses en même temps abîmeraient sa conversation).
Attendez la fin, ou arrêtez le run : `run_control(action:"kill", …)`. Les agents résidents, eux, mettent les
demandes en file d'attente.
</details>

<details>
<summary><b>Le port est déjà pris</b></summary>

`swarm-control` essaie 23080 à 23099 tout seul. Pour en choisir un : `swarm-control --port 24000`.
</details>

Toujours bloqué ? `swarm-control --debug …` affiche tout ce qui se passe, et `swarm-control doctor` résume l'état.

---

## Pour aller plus loin

<details>
<summary><b>Comment un agent garde sa mémoire</b></summary>

1. **Sa définition est sur disque** : un prompt (personnalité) et une config, dans son dossier `<workspace>/agents/<nom>/` (Hermes : ses profils natifs).
2. **Sa session est reprise** : l'identifiant de session est rangé dans `bridge/state/<runner>-<agent>.json` (30 jours) et repassé au runner (`--resume`) à chaque tour. Si la session a disparu, l'agent repart à neuf, une seule fois.
3. **Un seul run à la fois par agent**, même entre plusieurs serveurs : un bail sur disque (`bridge/owners/`) l'empêche de répondre deux fois en parallèle (`AGENT_BUSY`).
4. **Secours** : jetons de repli Claude sur 401 / 429 / 5xx.
5. **Historique** : chaque tour est journalisé dans `bridge/history/` (fichiers JSONL tournants).
</details>

<details>
<summary><b>Utiliser swarm-control comme bibliothèque Rust</b></summary>

```toml
[dependencies]
swarm-control = { version = "0.5", default-features = false }   # sans l'interface terminal
```

```rust
fn main() -> std::process::ExitCode {
    swarm_control::serve_agent("discord")   // un binaire dédié à l'agent « discord »
}
```

Documentation : [docs.rs/swarm-control](https://docs.rs/swarm-control).
</details>

### Léger (mesuré)

Build `--release`, Windows 11, mémoire = *working set* du process (détails dans [docs/BENCHMARKS.md](docs/BENCHMARKS.md)) :

| | |
|---|---|
| Binaire | **≈ 3,6 Mio** avec l'interface terminal, **≈ 2,7 Mio** sans |
| Mémoire au repos | **≈ 6,6 Mio**, 5 threads |
| 24 agents résidents au repos | **≈ 6,4 Mio** au total (≈ 8,7 Mio actifs, 0 fuite après arrêt) |
| 10 tâches parallèles | **10/10** réussies en ≈ 3 s · `kill` propre (**0** processus orphelin) |
| Dépendances directes | [`litemcp`](https://crates.io/crates/litemcp), `serde`, `serde_json` (+ `ratatui` pour l'interface) — aucun runtime async |

### Construit sur LiteMCP

Le serveur MCP, la validation des arguments (JSON Schema) et l'annonce des agents résidents viennent de
[**LiteMCP**](https://github.com/DeamonDev888/litemcp) ([crates.io](https://crates.io/crates/litemcp) · [docs.rs](https://docs.rs/litemcp)),
une bibliothèque Rust MCP légère et synchrone (Streamable HTTP, spec `2026-07-28`). Sa latence est mesurée dans son dépôt.

## Contribuer

```bash
cargo xtask verify          # encodage · fmt · clippy · tests · doc · paquet · cargo-deny
cargo test                  # tests unitaires et de bout en bout
```

Organisation du code : [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) · Publier une version : [docs/RELEASE.md](docs/RELEASE.md) · Historique : [CHANGELOG.md](CHANGELOG.md).

## Licence

MIT ou Apache-2.0, au choix.

<div align="center">
  <br />
  <img src="https://raw.githubusercontent.com/DeamonDev888/swarm-control/main/assets/pixel/hornet-pixel-logo.svg" alt="Logo swarm-control : un frelon cybernétique animé" width="128" />
</div>
