# Runners génériques décrits en JSON

Au-delà des runners natifs (`claude`, `hermes`, `antigravity`, `autoclaw`, `opencode`, `grokbot`, qui ont des profils d'agents),
swarm-control lance **n'importe quel CLI d'IA** décrit par un petit fichier JSON, sans recompiler.
Le nom du runner se passe dans le champ `runner` de `run_agent` (et de chaque tâche de
`run_agent {tasks}`).

```text
run_agent(runner:"gemini", agentName:"veille", prompt:"résume ce dépôt", model:"gemini-2.5-pro")
```

- Avec `agentName`, la **session est gardée** d'un tour à l'autre (reprise automatique, comme pour
  les runners natifs) ; une session morte est oubliée et le tour repart à neuf, une seule fois.
- Sans `agentName`, le tour est jetable.
- Un runner générique **n'a pas de profil** : pas de `create_agent`, pas de pairs injectés, pas de
  résidence. C'est un exécuteur de tours, pas un agent persistant.
- Un tour peut être mélangé à des tours natifs dans un même lot `run_agent {tasks}`.

## Les 5 runners intégrés

`kilo`, `gemini`, `qwen`, `cline`, `openclaw` — définitions dans
`assets/runners/*.json`, embarquées dans le binaire. Chacun a une variable qui désigne l'exécutable
s'il n'est pas dans le `PATH` (`GEMINI_BIN`, `CLINE_BIN`…). (`opencode` et `grokbot` sont désormais
des runners natifs complets avec profils dédiés, MCP et pairs.)

> **Non validés sur les vrais CLI.** Ces sept définitions ont été écrites d'après la documentation
> publique de chaque outil et testées avec un faux CLI (reprise de session, erreurs, modèle requis,
> lot mixte). Aucune n'a été confrontée au vrai programme : les drapeaux et les chemins JSON de la
> réponse peuvent différer selon la version installée. En cas d'écart, **surchargez** la définition
> dans le workspace (ci-dessous) au lieu d'attendre une nouvelle version.

## Ajouter ou surcharger un runner

Un fichier `<workspace>/runners/<nom>.json` ajoute un runner ou remplace un runner intégré du même
nom. Le nom suit `[a-z0-9][a-z0-9_-]*` ; `claude`, `hermes`, `antigravity`, `autoclaw`, `opencode` et `grokbot` sont réservés. Les champs
inconnus sont **refusés** au chargement, avec un message qui nomme le fichier.

```json
{
  "name": "gemini",
  "description": "Gemini CLI en mode headless JSON",
  "command": "gemini",
  "commandEnv": "GEMINI_BIN",
  "args": ["--output-format", "json"],
  "prompt":  { "mode": "flag", "flag": "-p" },
  "resume":  { "flag": "--resume" },
  "model":   { "flag": "--model" },
  "response": {
    "mode": "json",
    "resultPath": "/response",
    "sessionPath": "/session_id",
    "errorPath": "/error"
  }
}
```

| Champ | Rôle |
|---|---|
| `command`, `commandEnv` | exécutable (nom du `PATH` ou chemin) ; variable d'environnement qui le remplace |
| `args` | arguments fixes, avant les drapeaux dynamiques |
| `prompt` | livraison du prompt : `{"mode":"arg"}` (positionnel), `{"mode":"flag","flag":"-p"}` ou `{"mode":"stdin"}` |
| `resume` | reprise : `{"flag":"--resume"}` (paire `<flag> <session>`) **ou** `{"args":["--resume","{session}"]}` (gabarit) |
| `model` | `{"flag":"--model","default":"…","required":false}` ; `required:true` refuse le tour avant tout lancement sans modèle |
| `response` | `{"mode":"text","sessionPrefix":"…","sessionStream":"stdout\|stderr\|any"}` ou `{"mode":"json","resultPath":"/…","sessionPath":"/…","errorPath":"/…"}` (pointeurs RFC 6901, objet unique ou JSONL) |
| `env` | variables d'environnement **non secrètes** ajoutées au processus |

Les identifiants (clés d'API, jetons) ne vont **jamais** dans ce fichier : ils restent dans
l'environnement ou dans le `.env` du workspace, comme pour les autres runners.
