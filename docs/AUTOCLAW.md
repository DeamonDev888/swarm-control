# AutoClaw — harnais multi-profils et runner `autoclaw`

AutoClaw est l'application desktop de Z.AI. Le « harnais » (kit de lancement multi-profils :
`SKILL.md`, `lancer-profil.ps1`, `lancer-profil.sh`, `nouvelle-fenetre.cmd`) repose sur une
convention simple : **un profil = un dossier de données = un compte**. swarm-control en fait un
runner natif : un agent `autoclaw` = un profil AutoClaw.

| Concept | Emplacement |
|---|---|
| Racine des profils | `AUTOCLAW_PROFILES_ROOT`, sinon `~/AutoClaw-profils` (un profil créé à la main sous `~/AutoClaw-<nom>` est réutilisé) |
| Profil | `<racine>/<nom>` — dossier de données de la fenêtre (`--user-data-dir` / `ZWORK_USER_DATA`) |
| Compte d'un profil | `<profil>/accounts/<clé>/account-profile.json` (fiche publique, aucun secret) |
| Modèles d'un compte | `<profil>/accounts/<clé>/runtime/model-catalog/remote-snapshot.json` |
| Binaire | `AUTOCLAW_BIN`, sinon `%LOCALAPPDATA%\Programs\AutoClaw2\AutoClaw2.exe`, `Program Files`, home, macOS, `PATH` |
| Moteur headless | `AUTOCLAW_ENGINE`, sinon `<binaire>\resources\vendor\zcode\zcode.cjs` |
| Définition d'agent | `<workspace>/agents/<nom>/.autoclaw/{prompt.md, settings.json}` |
| Données du moteur | `<workspace>/agents/<nom>/.autoclaw/zcode` (`ZCODE_DATA_BASE_DIR`) et `credential-secret` |

## Les deux vies d'un profil

1. **La fenêtre** — l'application elle-même, lancée par `autoclaw_profile {action:"launch"}`
   (`ZWORK_USER_DATA` pointé sur le dossier du profil). Le compte s'y connecte dans l'interface ;
   swarm-control n'y touche pas.
2. **Le tour headless** — le moteur `zcode.cjs` embarqué dans l'application, exécuté en mode Node
   (`ELECTRON_RUN_AS_NODE=1`, aucune fenêtre, aucun verrou d'instance) :

   ```text
   AutoClaw2.exe zcode.cjs -p "<prompt>" --cwd <répertoire> --mode <mode> [--resume <session>] --json
   ```

   Chaque agent a **son propre** dossier de données (`ZCODE_DATA_BASE_DIR`) et **son propre** secret
   de magasin d'identifiants (`ZCODE_CREDENTIAL_SECRET_FILE`) : identifiants, sessions et réglages ne
   sont partagés ni entre agents, ni avec les fenêtres de l'application.

> **Jetons jamais extraits.** swarm-control ne déchiffre jamais `account-credentials.enc` (DPAPI) ni
> le trousseau de l'application. Les tours headless utilisent la connexion faite par
> `swarm-control auth login --runner autoclaw --agent <nom>` (`zcode login zai|bigmodel --no-browser`,
> URL d'autorisation affichée dans le terminal). `auth status` lit seulement l'**existence** de
> `credentials.json` et la sélection de modèle de `provider_config.json`.

## Modes et modèles

- Modes de permission d'un tour : `yolo` (défaut), `build`, `edit`, `plan`, `guarded` — réglés par
  `settings.json` du profil de l'agent (`agent_config {set}`).
- Le champ `model` attend un **identifiant du catalogue zcode** (ex. `GLM-5.3-Flash`,
  `zai_glm-5.3-flash`…), pas un nom libre : `autoclaw models` (ou `autoclaw_profile {models}`)
  liste ceux des comptes connectés. `provider` : `zai` ou `bigmodel`.
- Un prompt de plus de 6 000 caractères est écrit dans un fichier du profil de l'agent et remplacé
  par une consigne de lecture (limite de longueur de ligne de commande Windows).

## CLI

```text
swarm-control autoclaw profiles [--json]          profils, comptes, instances, modèles
swarm-control autoclaw inspect <profil>
swarm-control autoclaw launch <profil>            ouvre la fenêtre (déjà ouverte → PID rendu)
swarm-control autoclaw stop <profil> [--force]    ferme l'instance du profil
swarm-control autoclaw adopt <profil>             crée l'agent lié au profil
swarm-control autoclaw purge <profil>             supprime le dossier du profil (destructif, gardé-fous)
swarm-control autoclaw models [<profil>]
swarm-control autoclaw doctor
swarm-control autoclaw login|status|logout [agent] [--provider zai|bigmodel]
```

`--agent NAME` cible un agent précis (défaut : `autoclaw`, l'agent du même nom).

## Outil MCP `autoclaw_profile`

Actions `list` · `inspect` · `launch` · `stop` · `adopt` · `purge` · `models` · `doctor`, argument
`profile` (nom du profil), `force` (pour `stop`). Mêmes gardes-fous que la CLI :

- `purge` ne vise que les dossiers du harnais (sous la racine, ou `~/AutoClaw-<nom>`), refuse si la
  fenêtre tourne (`stop` d'abord) ou si un agent du workspace y est lié (`delete_agent` d'abord).
- `delete_agent` supprime l'agent **et conserve le profil AutoClaw** : le compte et les données de la
  fenêtre survivent ; `purge` est l'action explicite qui efface tout.

## Détection des instances (sans unsafe)

Sous Windows : `Get-CimInstance Win32_Process -Filter "Name='AutoClaw2.exe'"`, les enfants portent
`--user-data-dir="<dossier du profil>"`, le PID utile est le parent. Sous Unix : `ps -axo pid=,ppid=,command=`.
Un seul relevé par dossier, comparaison de chemins insensible à la casse et aux séparateurs.

## Variables d'environnement

| Variable | Rôle |
|---|---|
| `AUTOCLAW_BIN` | chemin du binaire AutoClaw |
| `AUTOCLAW_ENGINE` | chemin du moteur `zcode.cjs` |
| `AUTOCLAW_PROFILES_ROOT` | racine des profils (défaut `~/AutoClaw-profils`) |
| `AUTOCLAW_TURN_TIMEOUT_SECS` | plafond d'un tour headless (défaut 1800 s) |

`ZCODE_DATA_BASE_DIR`, `ZCODE_CREDENTIAL_SECRET_FILE`, `ZCODE_ENV`, `ELECTRON_RUN_AS_NODE` et
`ZWORK_USER_DATA` sont **posés** par swarm-control pour le processus du moteur ou de la fenêtre —
à ne pas régler à la main.
