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

### État face aux vrais CLI

Un tour minimal lancé sur chaque programme installé, le 30 décembre 2026 :

| CLI | Version | Constat |
|---|---|---|
| `opencode` | 1.19.6 | conforme : réponse et session lues |
| `kilo` | 7.5.6 | drapeaux acceptés, erreur de compte lue ; réponse réussie non vérifiée |
| `gemini` | 0.65.0 | drapeaux acceptés ; réponse réussie non vérifiée (compte non éligible) |
| `qwen` | 0.0.10 | **trop ancien** : `--output-format` et `--resume` inconnus, mettre à jour |
| `grokbot` | 1.3.3 (npm) | appelé avec `ask … --json` ; réponse réussie non vérifiée (aucun compte) |
| `cline`, `openclaw` | – | non testés : écrits d'après leur documentation |

Le paquet npm `grokbot` n'a ni reprise de session, ni serveurs MCP, ni mode, ni schéma de sortie :
ces réglages d'un agent n'ont pas d'effet avec lui, et sa persona est renvoyée à chaque tour.

Si votre version diffère, **surchargez** la définition dans le workspace (ci-dessous).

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
