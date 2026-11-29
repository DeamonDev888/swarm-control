# TODO — swarm-control

*État vérifié le 2026-11-28 sur `main` (version 0.4.0). Mêmes numéros de section que
[PLAN.md](PLAN.md). Légende : `[x]` fait et vérifié ; `[ ]` reste à faire.*

## 0. Vérification

| Contrôle | Résultat |
|---|---|
| `cargo fmt --check` | ✅ |
| `cargo clippy --all-targets --all-features -- -D warnings` | ✅ |
| `cargo test --all-features` | ✅ 687 tests de lib + 121 e2e, 0 échec (aucun test `#[ignore]` : la vraie compilation a été validée à la main, voir §4.8) |
| `cargo deny check` | ✅ (`paste` ignoré, RUSTSEC-2024-0436) |
| `cargo build --release --no-default-features` | ✅ |
| CI (`main`, 3 systèmes + Rust 1.85) | ✅ |

**La 0.2.0 livre** : modèles et classes (§4.1), mémoire native, essaim (archétypes, `verify`),
dialectes du pont, tâches planifiées, compilation native, retrait d'OverMind (K9), refus des
binaires renommés. **Elle ne livre pas** (restent ouverts ci-dessous) : le regroupement des outils
11 → 7 (§4.7), le runner générique JSON (§4.5), le panneau mémoire de la TUI, le branchement du
garde-fou de publication x/google, la migration Discord du serveur (§6).

**Outils : 11 → 7 faits le 2026-11-28** (non publié, rupture assumée, **sans alias**) : l'instance
expose `create_agent`, `delete_agent`, `list_agents`, `agent_config`, `agent_resident`, `run_agent`
(`tasks`) et `run_control` (liste figée dans `tests/golden/tools-instance.json`, tests dans
`tests/e2e/tools_merge.rs`). Restent : MCP Control (dépôt à part) et les trous de `kill` (§4.7).

**Livré depuis la 0.2.1, non publié** (CHANGELOG « Unreleased ») : outils regroupés 11 → 7 ; modèle Claude par
défaut `claude-sonnet-5-5` ; `.env` du workspace relu à chaud par `create_agent`,
`update_agent_config` et chaque tour ; tours `run_agent` / `run_agents_parallel` journalisés ;
colonne `CLASSE` de `swarm-control agents` ; `peek_runner` refuse un nom invalide ; fichiers
témoins de la 0.1.2 relus par les tests.

**Création d'un agent, validée de bout en bout le 2026-11-28** (binaire release, workspace isolé,
faux runner) : `create_agent` (modèle `discord` et agent libre avec classe), `list_agents`,
`get_agent_configs` (jeton masqué), `run_agent` (reprise de session, archétype, arrière-plan),
résident (`ask`, `status`, mémoire, `history`, arrêt), CLI (`agents`, `history`, `status`, `runs`,
`doctor`), compilation réelle de `discord.exe` (1 min 44), refus de `--agent` et d'une copie
renommée (code 2), pont HTTP (`/health`, `/send`, `/status`, `/reset`). **Non vérifié : un vrai
tour Claude avec un vrai jeton.**

## 2. État vérifié

Résumé (détail : PLAN §2) : **§4.1-4.3 faits** ; **§4.4 et §4.6 partiels** (tâches planifiées sans
test e2e, mémoire sans panneau TUI) ; **§4.8 fait** (reste un test automatisé de vraie compilation) ;
**§4.5 (runner générique) et §4.7 (outils 11 → 7) : rien de fait** ; §5 en cours ; §6 rien.
687 tests de lib et 121 e2e verts.

## 4.1 Modèles d'agents

### Agents préconfigurés et logos

- [x] 11 modèles intégrés (22 fichiers `assets/templates/*.json|*.md`) : `discord`, `whatsapp`,
      `x`, `google`, `custom`, `coder`, `browser`, `explorer`, `coordinator`, `monitor`, `verifier`.
- [x] Moteur : `create_agent {template}`, persona, serveurs MCP attendus, variables requises,
      défauts `executable` / `unit` / runner ; surcharge `<workspace>/templates/` prioritaire.
- [x] `list_templates` (11e outil) et `swarm-control templates` ; `doctor --agent X` vérifie les
      variables, les serveurs MCP et le binaire du runner.
- [x] Champ **`class`** dans `status`, `list_agents` et `/status` du pont ; jamais déduit du nom.
- [x] Logo par classe (`assets/classes/hornet-pixel-<classe>.svg`) + test qui vérifie les 11
      classes, les 11 slugs de MCP Control et la présence des fichiers.
- [x] Tests e2e `tests/e2e/templates.rs` (9 tests) et unitaires du moteur.

### Reste

- [x] README : « Les 11 outils MCP », `template` et `list_templates` documentés. Le tableau
      modèles → logo a été **retiré volontairement** du README (trop bavard) ; les logos vivent dans
      `assets/classes/` et MCP Control.
- [ ] MCP Control (dépôt à part) : lire `class` dans `status` / `list_agents` en priorité ; la
      regex sur le nom ne sert plus que de repli.
- [x] `RESIDENT-AGENTS.md` : documenter `class` (fait, section « Classe et modèles »), `template` et les 11 modèles.

## 4.2 Agents persistants

- [x] **discord** : modèle (pont `discord`, MCP `serveur_discord`, port 3011).
- [x] **whatsapp** : modèle et dialecte `[WHATSAPP CONTEXT]`.
- [x] **x** : modèle sur serveur MCP X, brouillon par défaut.
- [x] **google** : modèle Gmail & Calendar, OAuth hors binaire.
- [x] **custom** : modèle, dialecte `raw`.
- [x] `--bridge-dialect discord|whatsapp|raw` (défaut `discord`), règle « réponse vide si déjà
      posté » par dialecte.
- [x] `POST /send {async:true}` → `202 {turnId}` puis `GET /turn/<id>` (TTL 1 h).
- [x] Tests unitaires des dialectes et des tours asynchrones.

### Reste

- [x] Passerelle WhatsApp externe documentée (`README.md`, `docs/RESIDENT-AGENTS.md` :
      `webhook → passerelle → POST /send`, `--bridge-dialect whatsapp`, coupure à 30-60 s gérée
      par `POST /send {"async":true}` → `202 {"turnId":…}` puis `GET /turn/<id>`). Preuve :
      `tests/e2e/contracts.rs::environment_variables_are_frozen_and_documented` et
      `scripts/check-encoding.sh`.
- [x] Brancher `config::publish::guard` avant toute publication X ou envoi Gmail : branché dans
      `src/residents/worker.rs` (après `reload_env()` à chaud, suffixe
      `[PUBLICATION] verrouillée` tant que `SWARM_ALLOW_PUBLISH != "1"`) ; preuves :
      `residents/worker.rs` (3 tests) et `tests/e2e/publish_guard.rs` (4 tests, 2026-11-29).
- [x] Docs : `README.md` et `docs/RESIDENT-AGENTS.md` pour x/google (`serveur_x`, `serveur_google`,
      OAuth et jetons hors binaire dans l'environnement / `.env`, mode brouillon par défaut levé
      par `SWARM_ALLOW_PUBLISH=1`). Preuve : `scripts/check-encoding.sh` et `contracts.rs`.
- [ ] Routeur Discord en Rust (crate à part, runtime async) — après §6.

## 4.3 Agents de l'essaim

- [x] 6 modèles : `coder`, `browser`, `explorer`, `coordinator`, `monitor`, `verifier`.
- [x] `run_agent {archetype}` : tour éphémère, persona préfixée, refuse `agentName` / `sessionId`.
- [x] `run_agents_parallel` accepte `archetype` par entrée.
- [x] `verify:true` : un `verifier` relit chaque résultat et remplit `verified` / `verifiedError`.
- [x] Permissions restreintes `explorer` / `verifier` : `--allowedTools`, jamais
      `--dangerously-skip-permissions`.
- [x] Tests unitaires et e2e (`tests/e2e/archetype.rs`).

### Reste

- [x] README : section archétypes (`run_agent {archetype}`, `verify:true`, permissions).
- [x] `RESIDENT-AGENTS.md` : quand préférer un archétype à un agent nommé.

## 4.4 Tâches planifiées

- [x] `schedule` dans la définition (`{every, prompt, window?}` ou chaîne `<durée> <prompt>`).
- [x] Tours déposés dans la **même file** que les demandes, marqués `from: "schedule"`.
- [x] Fenêtre horaire, pas de rafale après une veille, un tour manqué n'est pas rejoué deux fois.
- [x] Planificateur arrêté avec l'agent ; 18 tests unitaires dans `src/residents/schedule.rs`.

### Reste

- [x] **`--every` et `--window` sont des drapeaux morts** : parsés dans `cli/args.rs`, jamais lus
      par `cli/serve.rs` ni `cli/agent.rs`. Les transmettre à `residents::start` (ou poser le
      schedule process-wide comme le dialecte) et couvrir par un test.
- [x] Modèles `x`, `google`, `monitor` : aucun `schedule` par défaut dans leur JSON ; en poser un
      (sondage des mentions, agenda du jour, surveillance) ou le documenter comme à créer
      (`assets/templates/{x,google,monitor}.json`, `agents/templates.rs`, `tools/create_agent.rs`,
      `tests/e2e/templates.rs`, 2026-11-29).
- [x] Test e2e : un tour planifié arrive marqué `from: "schedule"`, avec le prompt demandé et sans
      rafale (`all_tools::a_scheduled_turn_arrives_marked_schedule_without_a_burst`, 2026-11-28).
- [x] README : `--every 5m "<prompt>"`, fenêtre, limite « pas de cron complet ».

## 4.5 Runner générique

- [x] Runner décrit en JSON (commande, livraison du prompt, reprise, modèle, extraction de la
      session) : `src/runners/generic/`, doc `docs/RUNNERS.md` (0.4.0).
- [x] opencode, kilo, gemini, qwen, cline, openclaw, grokbot : définitions intégrées
      (`assets/runners/*.json`).
- [x] Tests : faux CLI décrit en JSON, reprise de session, session morte, mode texte, erreur de
      commande, modèle requis, lot mixte (`tests/e2e/generic_runner.rs`, unitaires de `generic/`).
- [ ] **Confronter les 7 définitions aux vrais CLI** (drapeaux, reprise, chemins JSON de la
      réponse) : testées avec un faux CLI seulement ; corriger `assets/runners/*.json` selon les
      versions réellement installées, un runner à la fois.
- [ ] `list_agents` / MCP Control : afficher les runners génériques disponibles (aujourd'hui seul le
      champ `runner` de `run_agent` les accepte, sans liste à découvrir).

## 4.6 Mémoire native

- [x] Outils du résident `memory_store {text, tags?}`, `memory_search {query, limit?}`,
      `memory_forget {id}` — mêmes noms que ceux des personas existantes.
- [x] Stockage `bridge/memory/<runner>-<agent>.jsonl`, recherche par mots-clés sans accents,
      score termes + récence, plafond et compaction, ligne corrompue ignorée.
- [x] Jetons filtrés à l'écriture (même filtre que `config`).
- [x] Portée `swarm` en lecture seule sur la mémoire des pairs.
- [x] Injectée comme serveur MCP `memory` de chaque agent (Claude, Hermes, Antigravity) ; un
      serveur `memory` déclaré par l'utilisateur n'est jamais écrasé.
- [x] 36 tests dans `src/memory/`, 5 dans `residents/mcp/memory.rs`, 6 dans `cli/memory.rs`.

### Reste

- [x] **`src/cli/memory.rs` n'est pas compilé** : `mod memory;` absent de `src/cli/mod.rs`, donc
      `memory search|add|forget` n'existe pas dans le binaire. Déclarer le module, la commande
      (`args.rs`), l'aide (`help.rs`) et les tests CLI.
- [x] Panneau mémoire dans la TUI (lecture, recherche `?`, ajout `+`, raccourci `m`, refus des
      secrets ; `src/tui/{input,state,mod,ui}.rs`, tests `TestBackend`, 2026-11-29).
- [x] README : `memory_store` / `memory_search` / `memory_forget`, portée `swarm`, filtre des
      jetons, différence avec la session (`--resume`).
- [x] Test e2e : un tour écrit un souvenir via `memory_store` MCP, le tour suivant (après
      réinitialisation de session) le retrouve via `memory_search`
      (`examples/fake_cli/mcp.rs`, `tests/e2e/resident.rs`, 2026-11-29).

## 4.7 Outils MCP de l'instance : de 11 à 7

*État 2026-11-28 : regroupement fait, sans alias (l'interface peut casser). Reste MCP Control et les trous de `kill`.*

- [x] Question tranchée : `agent_control kill` atteint le tour du résident **dans le même
      process** ; depuis une autre instance il ne tue que le CLI (pas la file) ; un run fini gardé
      1 h n'est plus « en cours » et n'a pas de repli disque. À corriger avant de fusionner les
      arrêts.
- [x] `run_agent` accepte `tasks:[…]` (10 max) et `waitAll` → absorbe `run_agents_parallel`.
- [x] `agent_control` renommé `run_control` (`status | stream | wait | kill | list`).
- [x] `agent_start` + `agent_stop` → `agent_resident {start | stop | list}`.
- [x] `get_agent_configs` + `update_agent_config` → `agent_config {get | set}`.
- [x] `list_templates` → `list_agents {templates:true}`.
- [x] ~~Anciens noms gardés comme alias~~ : **abandonné** (décision du 2026-11-28, l'interface peut
      casser) ; les anciens noms répondent une erreur de protocole (test `the_old_tool_names_are_gone`).
- [x] Corriger les trous de `kill` trouvés ci-dessus (autre instance, run fini < 1 h, repli disque)
      (`registry/disk.rs`, `tools/run_control/{mod,disk,kill}.rs`, `residents/control.rs`,
      `tests/e2e/multi_instance.rs`, 2026-11-29).
- [x] Adapter la CLI, `tests/e2e/tools_list.rs` (7 outils), `README`, `RESIDENT-AGENTS.md`,
      `ARCHITECTURE.md`, golden.
- [ ] MCP Control (dépôt à part) : passer aux 7 noms (`run_control`, `agent_resident`, `agent_config`,
      `run_agent {tasks}`, `list_agents {templates}`) ; plus aucun ancien nom n'est servi.
- [x] Tests `tests/e2e/tools_merge.rs` (10) : lot de 1 et de 10 tâches, bornes, `waitAll:false`,
      exclusions, `agent_resident` start/list/stop, `agent_config` get/set, `list_agents {templates}`,
      anciens noms disparus.

## 4.8 Compilation native des agents persistants

- [x] Génération de `<workspace>/agents/<nom>/build/` : `Cargo.toml` (swarm-control épinglé à la
      version courante), `src/main.rs`, `agent.json` (définition par défaut, **sans secret** :
      génération refusée sinon), `build.rs`.
- [x] `serve_compiled(agent, class, definition)` : nom et classe gravés, `--agent` refusé (code 2),
      `--version` imprimé ; la définition du workspace fait foi, l'embarquée ne sert qu'à recréer
      un dossier manquant.
- [x] `spawn_build` en arrière-plan, dossier partagé `<workspace>/build/target`, binaire dans
      `<workspace>/bin/<agent>(.exe)`, journal `<workspace>/logs/build-<agent>.log`.
- [x] Signature ad hoc macOS (`codesign -s -`) si disponible.
- [x] Sans `cargo` : erreur claire avec `https://rustup.rs`, agent créé quand même.
- [x] Définition, settings Claude, `.env` du profil et `env` des serveurs MCP relus à chaque tour.
- [x] `delete_agent` supprime le binaire et `build/` ; le profil de l'agent reste.
- [x] Tests unitaires : 12 dans `agents/compile.rs`, 2 dans `cli/build.rs`, 5 dans `cli/compiled.rs`.

### Reste

- [x] Le build n'est **pas suivi par `agent_control`** : `create_agent` rend `{status:"building"}`
      sans `runId` ; `spawn_build` est un fil nommé, pas un run. Enregistrer un run (ou un suivi
      dédié) pour `status` / `stream` / `kill`.
- [x] `swarm-control build <agent>` ne régénère pas le crate avant de compiler : un changement de
      nom, de classe ou de version n'est pas pris en compte. Appeler `compile::generate` d'abord.
- [x] Icône Windows : aucun `.ico` n'est produit ; `build.rs` ne pose l'icône et la version que si
      `resources/icon.ico` existe. Convertir `assets/classes/hornet-pixel-<classe>.svg` en `.ico`
      à la génération, puis vérifier les ressources du binaire.
- [x] Ligne « compilation d'agents » dans `doctor` (cargo présent, cible de l'hôte, cache partagé).
- [x] `<workspace>/.env` relu à chaud quand sa date de modification change ; outil MCP `reload` du
      résident et commande `swarm-control reload <agent>` (les variables système gardent la
      priorité) — `config/state.rs` ne le lit qu'une fois.
- [x] `rebuildNeeded` dans `status` (binaire compilé avec une autre version que l'instance) —
      `compile::rebuild_needed` existe mais n'est appelé nulle part.
- [x] Docs : README §3 (« Un agent = un exécutable » décrit encore la copie), `RESIDENT-AGENTS.md`,
      CHANGELOG (note de migration : les copies renommées ne servent plus leur agent) ; la
      description de l'outil `create_agent` dit encore « copie le binaire courant ».
- [x] `tests/e2e/compiled.rs` (aujourd'hui 3 lignes) : crate généré, `agent.json` avec un jeton
      refusé, refus de `--agent`, définition du workspace prioritaire, `.env` modifié relu,
      `rebuildNeeded`, erreur sans `cargo` (faux PATH).
- [ ] Un test de **vraie compilation**, marqué `#[ignore]` (lent, réseau), lancé en CI une fois par
      release. (Validée à la main le 2026-11-28 : `discord.exe` compilé en 1 min 44, lancé, pont
      HTTP servi ; aucun test automatisé n'existe encore.)
- [x] Retirer l'alias `agent_name` de `cli/exe.rs` quand `cli/mod.rs` est commité (ce commit ne le
      peut pas).

## 5. Corrections

- [x] **K1** README ré-encodé ; `scripts/check-encoding.sh` en place (verify.sh + job release).
- [x] **K2** `origin/main` fusionné dans `main` (`ac15042`).
- [x] **K3** `v0.1.2` est sur `main` ; le README n'épingle plus de tag (liens `/main/`).
- [x] **K4** Plus aucun exemple `sniper` dans le code ; `discord` partout (`--bridge 3011`).
- [x] **K5** README : badge ~3 Mio, pairs injectés décrits comme faits.
- [x] **K6** Fichiers de travail de la racine rangés ou supprimés.
- [x] **K8** `resident_hosting` vérifie que le port ne sert plus **cet** agent (`initialize` →
      `swarm-alice`), plus « port fermé » ; la suite complète est verte.
- [x] **K9** Plus aucune compatibilité OverMind dans `src/` (variables, `~/.overmind`,
      `sessions/legacy.rs`, `OVERMIND_AGENT_NAME`) ; dialecte renommé « Discord ».
- [ ] **K7** Règle GitHub sur les tags `v*` (création réservée, ni déplacement ni suppression) —
      aucune preuve locale, à poser dans les réglages du dépôt.
- [x] **K10** (fait : ARCHITECTURE et RESIDENT-AGENTS disent « non lu ») Deux docs annoncent encore la lecture de `bridge/agents.json` :
      `docs/ARCHITECTURE.md` (l. 89) et `docs/RESIDENT-AGENTS.md` (l. 72). Retirer ces phrases.
- [x] **K11** `main` locale en retard de 5 commits sur `origin/main` (README, visuels) ; l'arbre
      modifie les mêmes fichiers. Fast-forward/merge avant le commit, sans écraser les visuels
      distants.

- [x] **K12** `SWARM_AGENT_PATH=<dossier>` et `swarm-control build <agent> --path <dossier>` activent
      `path_dependency` de `compile::generate_with_path` / `compile::regenerate_with_path` (jamais
      par défaut ; sans la variable, le `Cargo.toml` généré épingle la version publiée). Preuve :
      `src/agents/compile.rs`, `src/cli/build.rs`, `tests/e2e/compiled.rs`.
- [x] **K13** `--bridge` sans valeur (et le service systemd `unit:true`) lit `bridgePort` dans la
      définition via `templates::bridge_port_of` (l'argument explicite `--bridge N` garde la
      priorité ; refus explicite si aucun `bridgePort` n'est défini). Preuve : `src/cli/args.rs`,
      `src/cli/agent.rs`, `src/agents/executable.rs`, `tests/e2e/agent_mode.rs`.

## 5. Optimisations

- [x] `pids_alive` (Windows) : cache servi d'abord, `tasklist` seulement pour les PID manquants
      (`src/process/alive.rs`), test unitaire vert.
- [x] Pont : plafond de file par agent (`429`) en plus des 64 connexions.
- [x] Sonde MCP de la TUI en parallèle bornée (`src/tui/probe.rs`).
- [x] `scripts/measure.sh` : option `--load` ajoutée et résultats réels consignés au
      `CHANGELOG.md` et dans [BENCHMARKS.md](BENCHMARKS.md) (2026-11-29).
- [ ] Latence Hermes (10-18 s au démarrage Python) : mode serveur Hermes s'il existe — à vérifier
      avant d'investir.

## 5. Tests

- [x] Suite verte : 700 unitaires + 159 e2e (Windows, 2026-11-29) ; CI verte sur les 3 systèmes et Rust 1.85.
- [x] Références golden générées et lues (`tests/golden/`) ; `tests/e2e/contracts.rs` vert.
- [x] Modules longtemps sans test : `binaries/` (33), `store/` (11), `state/` (6), `routing/` (11),
      `instance/claim.rs` (8), `process/` (alive, readers, wait), `registry/`, `owners/`, TUI
      (`TestBackend`).
- [x] `tests/e2e/publish_guard.rs` : 4 tests couvrant le garde-fou de publication (`x` / `google`
      en brouillon par défaut, déverrouillage/reverrouillage à chaud via `.env`, autres modèles
      épargnés, 2026-11-29). (`tools_merge.rs` : fait, 10 tests.) (`compiled.rs` : 5 tests.)
- [x] Création d'un agent validée à la main de bout en bout (voir §0) ; tours d'instance
      journalisés, `.env` relu à chaud, classe dans `agents` : tests unitaires et e2e ajoutés.
- [x] Automatiser ce smoke (création → tour → résident → compilation → pont HTTP) dans
      `scripts/smoke.sh`, avec le faux runner du harnais, lancé avant chaque release
      (`scripts/smoke.sh`, 44 / 44 contrôles OK, 2026-11-29).
- [x] Profil Hermes témoin (`tests/fixtures/0.1.2/hermes-home/`) relu par les tests
      (`src/agents/list/hermes.rs`, `tests/e2e/hermes_profiles.rs`, 2026-11-29).
- [x] `docs/TODO-TESTS.md` §2 : fichiers témoins `tests/fixtures/0.1.2/` relus par les tests
      (`src/temoins.rs`), `owners/`, `history/*.jsonl` et profil Hermes `hermes-home/` compris.
- [ ] `docs/TODO-TESTS.md` §3 : tests fonctionnels listés (sessions, résidents, pont, CLI, TUI,
      sécurité).
- [x] CI : `cargo clippy -- -D warnings` (clippy et deny verts au 2026-11-28) et
      `cargo deny check`.
- [x] Réactualiser l'en-tête de `docs/TODO-TESTS.md` : il annonce encore que « l'arbre ne compile
      pas » alors que la suite est verte ; le reste du plan de tests reste valable.
- [x] Job nocturne 3 OS × 3 passages, couverture (`cargo llvm-cov`), MSRV 1.85,
      `--no-default-features` (`.github/workflows/ci.yml`, `.github/workflows/nightly.yml`,
      `scripts/check-encoding.sh`, 2026-11-29).
- [x] Avant release : `scripts/verify.sh` + `scripts/smoke.sh` + vraie compilation d'agent
      (`tests/e2e/compiled.rs::real_compilation_builds_and_serves_a_compiled_agent`) +
      relecture des fichiers témoins `tests/fixtures/0.1.2/` (job `smoke-release` dans
      `.github/workflows/release.yml`, 2026-11-29).

## 5. Qualité : tout tester, agent par agent et outil par outil *(ajouté le 2026-11-28)*

**Fait le 2026-11-28** : `tests/e2e/all_agents.rs` (13 tests : les **12 agents modèles** de bout en
bout — création depuis le modèle, crate et icône des persistants, persona et secrets masqués, deux
tours avec reprise de session, résident avec ses 11 outils, mémoire, mode agent avec pont HTTP,
suppression — plus un garde qui échoue si un modèle est ajouté sans test) ;
`tests/e2e/all_tools.rs` (10 tests : `run_control` complet, les 3 runners avec un même modèle,
`copyEnvFrom`, `unit`, dialectes `whatsapp` / `raw` / asynchrone, dialecte inconnu refusé, tâche
planifiée) ; tests unitaires de `settings_edit`, `prepare`, `delete`, `run_agent`, `agent_config`,
`agent_resident`, `list_agents`. **Smoke manuel sur le binaire release** : 57 contrôles sur 57
(12 agents, lot de 10 tâches, compilation réelle des 5 exécutables persistants, chacun lancé :
`--version`, `ask`, pont `/health` `/status` `/send`).

- [x] Tests unitaires ajoutés (65 tests dans les 15 fichiers visés) :
      `tools/run_batch/{launch,routed}.rs` (5 + 5), `tools/run_control/mod.rs` (7),
      `registry/lifecycle.rs` (5), `runners/antigravity/mod.rs` (3), `runners/hermes/outcome.rs` (5),
      `residents/{mod,host,server}.rs` (2 + 3 + 5), `agents/update.rs` (5),
      `agents/claude/create.rs` (4), `agents/hermes/{create,exec}.rs` (3 + 4),
      `tools/{schema,delete_agent}.rs` (4 + 5).
- [x] Automatiser le smoke release (12 agents + lot parallèle de 10 + compilation réelle de 2
      persistants) : `scripts/smoke.sh` (44 / 44 contrôles OK) et job CI Linux `smoke-release`
      (`.github/workflows/release.yml`, 2026-11-29).
- [x] Test e2e : un tour **écrit** un souvenir (l'agent appelle `memory_store` par son MCP), le tour
      suivant après reset le retrouve (`examples/fake_cli/mcp.rs`, `tests/e2e/resident.rs`,
      2026-11-29).
- [ ] Un vrai tour **Claude**, **Hermes** et **Antigravity** avec de vrais jetons (jamais en CI,
      jamais dans un dépôt) : le faux runner ne prouve ni les arguments réels ni l'enveloppe réelle.
- [x] Charge : 24 résidents au repos, 10 tâches parallèles de runners mélangés, `kill` pendant un
      lot (`scripts/measure.sh --load`), mémoire et fils mesurés avant / après dans
      [BENCHMARKS.md](BENCHMARKS.md) (2026-11-29).
- [x] Robustesse du pont : corps JSON invalide, `Content-Length` menteur, deux `/reset` de suite,
      client qui part en plein tour — un test par cas, sans panique
      (`tests/e2e/agent_mode.rs`, 4 tests, 2026-11-29).
- [x] Hermes et Antigravity : les 12 modèles sur chaque runner (`tests/e2e/all_agents.rs`,
      36 tests nominaux, 2026-11-29).
- [x] Publier la **0.3.0** (rupture : 7 outils) : bump, date du CHANGELOG, tag (2026-11-28).
- [ ] **MCP Control (dépôt à part)** — constat du 2026-11-29 : l'adaptation aux 7 outils est faite
      dans MCP Control 0.8.19 (résolveur `src/swarm/tools.rs`, qui choisit les noms d'après les
      outils annoncés : famille 0.3.0 *et* 0.2.x ; +782 lignes de scénarios e2e) mais reste **locale**
      (3 commits non poussés, pas de tag) et mêlée à 28 fichiers modifiés non commités qui touchent
      les mêmes modules. À faire : trier et commiter ce travail, pousser, publier ; puis (a) laisser
      saisir un runner **générique** (0.4.0 : `opencode`, `gemini`… — la liste d'options de l'UI est
      figée sur `claude` · `hermes` · `antigravity`) ; (b) lire `agent_resident {action:"list"}` si
      on veut un inventaire sans recoupement ; (c) retirer le repli 0.2.x quand plus aucune instance
      0.2.x ne tourne.
- [ ] Vérifier `cargo install swarm-control` sur Windows, Linux et macOS après la 0.4.0.
- [ ] Test instable sous Linux : `control::background_run_can_be_listed_and_killed` a échoué une fois en
      CI (2026-11-29, `status` du run revenu `null` à `tests/e2e/control.rs:38`), vert au second passage et
      sur 40 passages locaux. Faire afficher la réponse complète dans l'assertion et attendre
      `status == "running"` en plus du PID, puis chercher la cause si elle revient.

## 5. Robustesse, sécurité, distribution

- [ ] Signature LiteMCP (`auth-sign`) / TLS avant toute écoute hors loopback.
- [ ] Smoke réel Claude avec un vrai jeton (bloqué : jeton requis).
- [x] Garde-fou de publication x/google : branché dans `residents/worker.rs` et couvert par
      `tests/e2e/publish_guard.rs` (2026-11-29).
- [ ] Logo docs.rs figé sur le tag de la version (réglage docs.rs).
- [ ] Homebrew / Scoop si la demande existe.
- [x] **0.2.0** : `Cargo.toml` en 0.2.0, note de migration au CHANGELOG (binaire compilé, OverMind
      retiré ; les outils regroupés sont reportés), publication crates.io et binaires par le workflow
      de release (tag `v0.2.0`).
- [x] **0.4.0** publiée le 2026-11-29 : runner générique (§4.5), panneau mémoire TUI, lots L1-L13 (K12, K13,
      `kill` complet, garde-fou de publication, smoke release, mesures de charge, CI nocturne).

## 6. Agent Discord — serveur 192.168.40.9

*(aucune modification du serveur sans validation préalable)*

- [ ] Agent créé dans un workspace swarm-control propre (pas celui d'OverMind), modèle et classe
      `discord`, persona reprise du SOUL actuel, MCP sans `overmind-mcp` : `serveur_discord` +
      mémoire native (§4.6).
- [ ] Binaire de l'agent compilé pour Linux (Rust sur le serveur à valider, ou compilation
      ailleurs puis dépôt), lancé `--headless --port 23090 --bridge 3011`.
- [ ] Tests au `curl` : `/health`, `/send` vers un salon de test, `/reset` ; `memory_store` /
      `memory_search` servis par swarm-control.
- [ ] Basculer le préfixe de `discord-master` vers :3011, observer, arrêter
      `discord-llm.service` et `overmind-mcp`.
- [ ] Puis `trade2`…`trade7` ; plus tard, routeur Discord en Rust (crate à part).

## 7. Limites assumées

Rien à faire : le CLI du modèle est relancé à chaque tour, la mémoire native est un journal JSONL
sans recherche vectorielle, et les agents tournent avec les droits du compte qui les lance.
