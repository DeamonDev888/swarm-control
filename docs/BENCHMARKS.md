# Benchmarks — swarm-control

Mesures réelles relevées avec [`scripts/measure.sh`](../scripts/measure.sh) sur le binaire `release` et le faux runner `fake_cli` (`SWARM_SKIP_AGENT_BUILD=1`, port éphémère `--port 0`, workspace temporaire isolé). Aucune valeur estimée ni extrapolée.

## Environnement de mesure

| Élément | Valeur relevée |
|---|---|
| Version | `swarm-control 0.3.0` |
| Chaîne Rust | `rustc 1.99.1 (58cf8f9c3 2026-10-13)` / `cargo 1.99.1 (5f94df478 2026-08-27)` |
| Système | Microsoft Windows 11 Professionnel pour les Stations de travail, version `10.0.26100` (build `26100`, 64 bits) |
| Shell d'exécution | Git Bash (`MINGW64_NT-10.0-26100 3.6.4-b9f03e96.x86_64 x86_64`) |
| Processeur | `Intel(R) Core(TM) i7-7700 CPU @ 3.60GHz` (4 cœurs, 8 processeurs logiques) |
| Mémoire physique (`TotalVisibleMemorySize`) | `16 731 164` Kio |
| Métrique mémoire / fils | Windows `WorkingSet64` et `Threads.Count` |
| Date UTC (base `--json`) | `2026-11-29T15:06:30Z` |
| Date UTC (charge `--load --json`) | `2026-11-29T15:08:02Z` |

## 1. Binaire release et agent headless au repos

Mesurés via `scripts/measure.sh --json` (`2026-11-29T15:06:30Z`) :

| Mesure | Valeur |
|---|---|
| Taille de `target/release/swarm-control.exe` | `3.61 Mio` (`3 785 216` octets) |
| Mémoire au repos d'un agent headless (`--agent mesure --headless --port 0`) | `6.62 Mio` (`6 946 816` octets) |

*(Lors d'un passage texte `scripts/measure.sh` juste avant, la mémoire au repos relevée pour cet agent headless était de `9.32 Mio`.)*

## 2. Campagnes de charge (`scripts/measure.sh --load --json`)

Mesures relevées le `2026-11-29T15:08:02Z` sur une instance `--headless --port 0` :

- **Repos initial (`baseline`)** : `6.41 Mio` (`6 721 536` octets), `6` fils.

### 2.1. 24 résidents au repos (`residents_24`)

Création de 24 agents (`claude`), démarrage de chacun via `agent_resident {action:"start"}`, vérification de `agent_resident {action:"list"}` (`count == 24`), puis arrêt des 24 via `agent_resident {action:"stop"}` (`count == 0`).

| Phase | Mémoire (`WorkingSet64`) | Octets | Fils (`Threads.Count`) |
|---|---:|---:|---:|
| Avant démarrage | `6.41 Mio` | `6 721 536` | `6` |
| 24 résidents actifs au repos | `8.76 Mio` | `9 183 232` | `54` |
| Après arrêt des 24 résidents | `7.55 Mio` | `7 921 664` | `7` |

### 2.2. 10 tâches parallèles de runners mélangés (`parallel_10`)

Exécution d'un lot `run_agent {tasks:[…]}` de 10 tâches éphémères mêlant `claude` (4), `hermes` (3) et `antigravity` (3).

| Indicateur | Valeur |
|---|---|
| Tâches réussies / totales | `10 / 10` (`failed: 0`) |
| Durée interne du lot (`duration_ms`) | `903 ms` |
| Durée murale HTTP (`wall_ms`) | `1126 ms` |
| Mémoire / fils avant | `7.55 Mio` (`7 921 664` octets), `7` fils |
| Mémoire / fils après | `8.74 Mio` (`9 166 848` octets), `7` fils |

### 2.3. `kill` pendant un lot `SLEEP` (`kill_during_batch`)

Lancement en tâche de fond d'un lot `run_agent {tasks:[…]}` de 4 agents nommés (`claude`, `hermes`, `antigravity`, `claude`) avec `"prompt": "SLEEP"`, attente des 4 PIDs dans `run_control {action:"list"}`, puis arrêt via `run_control {action:"kill"}` sur chaque `runId`.

| Indicateur | Valeur |
|---|---|
| Runs tués | `4 / 4` |
| Durée d'arrêt (`kill_duration_ms`) | `6170 ms` |
| Processus `fake_cli.exe` fils pendant le lot | `4` |
| Processus `fake_cli.exe` orphelins après `kill` | `0` |
| Mémoire / fils avant | `8.80 Mio` (`9 228 288` octets), `7` fils |
| Mémoire / fils pendant le lot actif | `9.13 Mio` (`9 572 352` octets), `18` fils |
| Mémoire / fils après `kill` | `8.86 Mio` (`9 285 632` octets), `5` fils |

*(Un second passage en mode texte `scripts/measure.sh --load` le `2026-11-29T15:09:49Z` a relevé : `baseline` `6.38 Mio` / `5` fils ; 24 résidents actifs `8.73 Mio` / `51` fils puis arrêtés `7.66 Mio` / `4` fils ; 10 tâches parallèles `10/10` en `163 ms` interne / `375 ms` murale ; `kill` `4/4` en `17118 ms` avec `0` orphelin et retour à `8.59 Mio` / `5` fils.)*

## Reproduire les mesures

Le script ne compile pas : construire d'abord les binaires `release` :

```bash
cargo build --release --bin swarm-control --example fake_cli
```

### Windows (PowerShell + Git Bash)

```powershell
& "C:\Program Files\Git\bin\bash.exe" scripts/measure.sh
& "C:\Program Files\Git\bin\bash.exe" scripts/measure.sh --json
& "C:\Program Files\Git\bin\bash.exe" scripts/measure.sh --load
& "C:\Program Files\Git\bin\bash.exe" scripts/measure.sh --load --json
```

### Linux et macOS

Prérequis : `bash`, `curl`, `awk`, `ps` (et `python3` pour `--load`).

```bash
./scripts/measure.sh
./scripts/measure.sh --json
./scripts/measure.sh --load
./scripts/measure.sh --load --json
```
