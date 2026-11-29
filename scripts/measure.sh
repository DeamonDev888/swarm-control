#!/usr/bin/env bash
# Mesures de taille, mémoire et charge de swarm-control (PLAN §5 « Optimisations ») :
#   1. taille du binaire release (octets et Mio) ;
#   2. mémoire au repos d'un agent headless (WorkingSet64 sous Windows, RSS sous Linux/macOS) ;
#   3. (--load) campagnes de charge sur une instance isolée (--headless --port 0, fake_cli) :
#      - 24 résidents au repos (démarrage, list=24, arrêt), mémoire + fils ;
#      - 10 tâches parallèles de runners mélangés (claude, hermes, antigravity) ;
#      - kill pendant un lot SLEEP (temps d'arrêt, 0 processus fake_cli orphelin, mémoire + fils).
#
# Usage : scripts/measure.sh [--json] [--load]
#   (sans option)    deux lignes prêtes à coller dans le CHANGELOG, sur stdout.
#   --json           sortie structurée en un seul objet JSON sur stdout.
#   --load           exécute les 3 campagnes de charge sur l'instance (--headless --port 0).
#   --load --json    sortie JSON des campagnes de charge.
#   -h, --help       cette aide.
# La progression (« ==> … ») va toujours sur stderr : stdout ne porte que le résultat.
#
# Ne construit pas : exige target/release/swarm-control[.exe] et (avec --load)
# target/release/examples/fake_cli[.exe] ; échoue avec code 1 si un binaire manque.
# Une mesure impossible (binaire absent, agent/instance sans bannière, mémoire illisible,
# orphelin après kill) est un échec explicite, jamais un 0 silencieux.
set -euo pipefail
cd "$(dirname "$0")/.."

usage() {
  cat <<'FIN'
Usage : scripts/measure.sh [--json] [--load]
  (sans option)    taille du binaire release + mémoire au repos d'un agent headless,
                   deux lignes prêtes à coller dans le CHANGELOG (stdout)
  --json           les mêmes mesures en un objet JSON (stdout), pour jq / ConvertFrom-Json
  --load           campagnes de charge (24 résidents, 10 tâches parallèles, kill pendant un lot)
  --load --json    résultats des campagnes de charge en un objet JSON (stdout)
  -h, --help       cette aide
Ne construit pas : lance `cargo build --release --bin swarm-control --example fake_cli` d'abord.
FIN
}

json=0
load=0
for arg in "$@"; do
  case "$arg" in
    --json) json=1 ;;
    --load) load=1 ;;
    -h | --help) usage; exit 0 ;;
    *) echo "option inconnue : $arg" >&2; usage >&2; exit 2 ;;
  esac
done

step() { printf '\n==> %s\n' "$*" >&2; }

exe="target/release/swarm-control"
[ -f "$exe.exe" ] && exe="$exe.exe"
if [ ! -f "$exe" ]; then
  echo "pas de build release ($exe) : le script ne construit pas, lance \`cargo build --release --bin swarm-control --example fake_cli\` d'abord." >&2
  exit 1
fi

fake_cli="target/release/examples/fake_cli"
[ -f "$fake_cli.exe" ] && fake_cli="$fake_cli.exe"
if [ "$load" = 1 ] && [ ! -f "$fake_cli" ]; then
  echo "pas de faux CLI release ($fake_cli) : le script ne construit pas, lance \`cargo build --release --bin swarm-control --example fake_cli\` d'abord." >&2
  exit 1
fi

version="$("$exe" --version)"

# Chemin Windows pour l'exécutable natif sous Git Bash (les variables d'environnement
# ne sont pas converties automatiquement, contrairement aux arguments).
uname_s="$(uname -s)"
case "$uname_s" in
  MINGW* | MSYS* | CYGWIN*)
    is_windows=1
    platform="windows"
    W() { cygpath -w "$1"; }
    ;;
  Darwin*)
    is_windows=0
    platform="macos"
    W() { printf '%s' "$1"; }
    ;;
  Linux*)
    is_windows=0
    platform="linux"
    W() { printf '%s' "$1"; }
    ;;
  *)
    is_windows=0
    platform="$uname_s"
    W() { printf '%s' "$1"; }
    ;;
esac

if [ "$load" = 0 ]; then
  step "taille du binaire release ($exe)"
  bytes="$(wc -c < "$exe" | tr -d '[:space:]')"
  mib="$(awk -v b="$bytes" 'BEGIN { printf "%.2f", b / 1048576 }')"

  step "mémoire au repos d'un agent headless (workspace temporaire)"
  root="$(mktemp -d "${TMPDIR:-/tmp}/swarm-measure.XXXXXX")"
  ws="$(W "$root")/ws"
  mkdir -p "$root/ws" "$root/hermes/profiles/mesure"
  # Un profil Hermes factice suffit pour que l'agent résolve au démarrage (aucun tour lancé).
  printf 'model:\n  default: mesure\n  provider: hermes\n' \
    > "$root/hermes/profiles/mesure/config.yaml"

  # Environnement isolé, comme les tests e2e : registre LiteMCP et HOME sous $root, ports
  # éphémères (0) pour ne pas toucher à la tranche 23080..=23099 ni aux instances réelles.
  export HERMES_HOME="$(W "$root/hermes")"
  export TEMP="$(W "$root")" TMP="$(W "$root")" TMPDIR="$(W "$root")"
  export HOME="$(W "$root")" USERPROFILE="$(W "$root")"
  export SWARM_AGENT_PORT=0
  unset SWARM_WORKSPACE OVERMIND_WORKSPACE 2>/dev/null || true

  pid=""
  arrete() {
    [ -n "$pid" ] || return 0
    kill -TERM "$pid" 2>/dev/null || true
    for _ in $(seq 1 30); do
      kill -0 "$pid" 2>/dev/null || break
      sleep 0.1
    done
    kill -KILL "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
    rm -rf "$root"
  }
  trap arrete EXIT

  "$exe" --agent mesure --headless --workspace "$ws" --port 0 \
    >/dev/null 2>"$root/banniere.log" &
  pid=$!

  # La bannière « … MCP sur http://127.0.0.1:PORT/mcp … » annonce le démarrage effectif.
  for _ in $(seq 1 100); do
    grep -q 'MCP sur http://127.0.0.1:' "$root/banniere.log" 2>/dev/null && break
    kill -0 "$pid" 2>/dev/null || { cat "$root/banniere.log" >&2; exit 1; }
    sleep 0.1
  done
  grep -q 'MCP sur http://127.0.0.1:' "$root/banniere.log" || {
    cat "$root/banniere.log" >&2
    exit 1
  }
  sleep 3 # laisser le démarrage retomber au repos

  octets=""
  wpid=""
  if [ "$is_windows" = 1 ]; then
    # PID Windows retrouvé par la ligne de commande (le workspace jetable est unique),
    # mémoire = WorkingSet64 lu par PowerShell (pas d'outil Unix fiable sous Git Bash).
    wpid="$(powershell.exe -NoProfile -Command \
      "(Get-CimInstance Win32_Process -Filter \"Name='swarm-control.exe'\" | \
        Where-Object { \$_.CommandLine -like '*$ws*' } | Select-Object -First 1).ProcessId" \
      | tr -d '\r')"
    [[ "$wpid" =~ ^[0-9]+$ ]] && \
      octets="$(powershell.exe -NoProfile -Command "(Get-Process -Id $wpid).WorkingSet64" | tr -d '\r')"
  else
    # `ps -o rss` rend des kioctets.
    octets="$(ps -o rss= -p "$pid" | tr -d '[:space:]' | awk '{ printf "%d", $1 * 1024 }')"
  fi
  if ! [[ "$octets" =~ ^[0-9]+$ ]] || [ "$octets" = "0" ]; then
    echo "mémoire au repos illisible (pid « $wpid », valeur « $octets ») : mesure annulée." >&2
    exit 1
  fi
  mem_mib="$(awk -v o="$octets" 'BEGIN { printf "%.2f", o / 1048576 }')"

  step "arrêt de l'agent (TERM, puis KILL, puis nettoyage du workspace temporaire)"
  if [ "$json" = 1 ]; then
    printf '{"version":"%s","binary":"%s","bytes":%s,"mib":%s,"memory_idle_bytes":%s,"memory_idle_mib":%s,"measured_at":"%s"}\n' \
      "$version" "$exe" "$bytes" "$mib" "$octets" "$mem_mib" "$(date -u +%Y-%m-%dT%H:%M:%SZ)"
  else
    printf '\nÀ coller dans le CHANGELOG :\n- Binaire release (%s) : %s Mio (%s octets)\n- Mémoire au repos d\x27un agent headless (%s) : %s Mio\n' \
      "$version" "$mib" "$bytes" "$version" "$mem_mib"
  fi
  exit 0
fi

# ---- Mode --load -----------------------------------------------------------------------

step "préparation du workspace isolé (--load)"
root="$(mktemp -d "${TMPDIR:-/tmp}/swarm-load.XXXXXX")"
ws="$(W "$root")/ws"
mkdir -p "$root/ws" "$root/hermes/profiles"

export HERMES_HOME="$(W "$root/hermes")"
export TEMP="$(W "$root")" TMP="$(W "$root")" TMPDIR="$(W "$root")"
export HOME="$(W "$root")" USERPROFILE="$(W "$root")"
export SWARM_AGENT_PORT=0
export SWARM_SKIP_AGENT_BUILD=1
export CLAUDE_BIN="$(W "$fake_cli")"
export HERMES_BIN="$(W "$fake_cli")"
export AGY_BIN="$(W "$fake_cli")"
export ANTHROPIC_AUTH_TOKEN="measure-token"
unset SWARM_WORKSPACE OVERMIND_WORKSPACE 2>/dev/null || true

pid=""
wpid=""
batch_pid=""
arrete_load() {
  if [ -n "$batch_pid" ]; then
    kill -KILL "$batch_pid" 2>/dev/null || true
    wait "$batch_pid" 2>/dev/null || true
  fi
  if [ "$is_windows" = 1 ] && [[ "$wpid" =~ ^[0-9]+$ ]]; then
    powershell.exe -NoProfile -Command \
      "Get-CimInstance Win32_Process -Filter \"Name='fake_cli.exe'\" | Where-Object { \$_.ParentProcessId -eq $wpid } | ForEach-Object { Stop-Process -Id \$_.ProcessId -Force -ErrorAction SilentlyContinue }; Stop-Process -Id $wpid -Force -ErrorAction SilentlyContinue" \
      >/dev/null 2>&1 || true
  fi
  if [ -n "$pid" ]; then
    kill -TERM "$pid" 2>/dev/null || true
    for _ in $(seq 1 30); do
      kill -0 "$pid" 2>/dev/null || break
      sleep 0.1
    done
    kill -KILL "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
  fi
  rm -rf "$root"
}
trap arrete_load EXIT

now_ms() {
  local probe
  probe="$(date +%s%3N 2>/dev/null || true)"
  case "$probe" in
    '' | *[!0-9]*)
      if command -v python3 >/dev/null 2>&1; then
        python3 -c 'import time; print(int(time.time()*1000))'
      elif command -v perl >/dev/null 2>&1; then
        perl -MTime::HiRes=time -e 'printf "%d\n", time()*1000'
      else
        printf '%s000\n' "$(date +%s)"
      fi
      ;;
    *) printf '%s\n' "$probe" ;;
  esac
}

to_mib() {
  awk -v b="$1" 'BEGIN { printf "%.2f", b / 1048576 }'
}

# Lit "<bytes> <threads>" pour l'instance swarm-control courante.
proc_stats() {
  local out="" b="" t=""
  if [ "$is_windows" = 1 ]; then
    out="$(powershell.exe -NoProfile -Command \
      "\$p = Get-Process -Id $wpid -ErrorAction Stop; Write-Output (\"\$(\$p.WorkingSet64) \$(\$p.Threads.Count)\")" \
      | tr -d '\r')"
  elif [ "$platform" = "linux" ]; then
    out="$(ps -o rss=,nlwp= -p "$pid" | awk '{ printf "%d %d\n", $1 * 1024, $2 }')"
  else
    local rss_kib thr
    rss_kib="$(ps -o rss= -p "$pid" | tr -d '[:space:]')"
    thr="$(ps -M -p "$pid" | awk 'NR>1 {c++} END {print c+0}')"
    out="$(awk -v r="$rss_kib" -v t="$thr" 'BEGIN { printf "%d %d\n", r * 1024, t }')"
  fi
  read -r b t <<< "$out"
  if ! [[ "$b" =~ ^[0-9]+$ ]] || [ "$b" = "0" ] || ! [[ "$t" =~ ^[0-9]+$ ]] || [ "$t" = "0" ]; then
    echo "mesure mémoire/fils illisible (pid=${wpid:-$pid}, sortie='$out')" >&2
    exit 1
  fi
  printf '%s %s\n' "$b" "$t"
}

count_fake_cli() {
  local c=""
  if [ "$is_windows" = 1 ]; then
    c="$(powershell.exe -NoProfile -Command \
      "@(Get-CimInstance Win32_Process -Filter \"Name='fake_cli.exe'\" | Where-Object { \$_.ParentProcessId -eq $wpid }).Count" \
      | tr -d '\r')"
  else
    c="$(ps -eo ppid=,args= | awk -v p="$pid" '$1 == p && $0 ~ /fake_cli/ { c++ } END { print c+0 }')"
  fi
  if ! [[ "$c" =~ ^[0-9]+$ ]]; then
    echo "comptage fake_cli impossible (sortie='$c')" >&2
    exit 1
  fi
  printf '%s\n' "$c"
}

port=""
mcp_post() {
  local tool="$1" args_json="$2" out_file="$3"
  local payload
  payload="$(printf '{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"%s","arguments":%s,"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}' "$tool" "$args_json")"
  printf '%s' "$payload" | curl -sS --max-time 120 -X POST "http://127.0.0.1:$port/mcp" \
    -H "Content-Type: application/json" \
    -H "Accept: application/json" \
    -H "MCP-Protocol-Version: 2026-07-28" \
    -H "Mcp-Method: tools/call" \
    -H "Mcp-Name: $tool" \
    --data-binary @- > "$out_file"
}

mcp_ok() {
  local tool="$1" args_json="$2" out_file="$3"
  mcp_post "$tool" "$args_json" "$out_file"
  if ! grep -q '"result"' "$out_file" || grep -q '"isError":true' "$out_file"; then
    echo "échec appel MCP $tool ($args_json) :" >&2
    cat "$out_file" >&2
    exit 1
  fi
}

if [ "$is_windows" = 1 ]; then
  cat <<'PS1' > "$root/extract.ps1"
param([string]$path, [string]$mode)
$doc = Get-Content -Raw -Encoding UTF8 $path | ConvertFrom-Json
if ($null -ne $doc.error) { throw ("JSON-RPC error: " + ($doc.error | ConvertTo-Json -Compress)) }
$res = $doc.result
if ($res.isError -eq $true) { throw ("Tool error: " + ($res.content[0].text)) }
$sc = $res.structuredContent
switch ($mode) {
  "count" { Write-Output $sc.count }
  "parallel" { Write-Output "$($sc.total) $($sc.completed) $($sc.failed) $($sc.durationMs)" }
  "running_pids" {
    $ids = @($sc.runs | Where-Object { $_.status -eq 'running' -and $null -ne $_.pid } | ForEach-Object { $_.runId })
    Write-Output ($ids -join ' ')
  }
  "running_count" {
    $n = @($sc.runs | Where-Object { $_.status -eq 'running' }).Count
    Write-Output $n
  }
  "killed" { Write-Output $sc.killed }
}
PS1
  extract_ps1="$(W "$root/extract.ps1")"
fi

# Exécute une extraction JSON portable sur un fichier réponse MCP (`structuredContent`).
json_extract() {
  local file="$1" mode="$2"
  if [ "$is_windows" = 1 ]; then
    local wfile
    wfile="$(W "$file")"
    powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$extract_ps1" "$wfile" "$mode" | tr -d '\r'
  else
    python3 - "$file" "$mode" <<'PY'
import json, sys
path, mode = sys.argv[1], sys.argv[2]
with open(path, encoding="utf-8") as f:
    doc = json.load(f)
if doc.get("error"):
    raise SystemExit(f"JSON-RPC error: {doc['error']}")
res = doc["result"]
if res.get("isError"):
    raise SystemExit(f"Tool error: {res}")
sc = res["structuredContent"]
if mode == "count":
    print(sc["count"])
elif mode == "parallel":
    print(f"{sc['total']} {sc['completed']} {sc['failed']} {sc['durationMs']}")
elif mode == "running_pids":
    ids = [r["runId"] for r in sc.get("runs", []) if r.get("status") == "running" and r.get("pid") is not None]
    print(" ".join(ids))
elif mode == "running_count":
    print(sum(1 for r in sc.get("runs", []) if r.get("status") == "running"))
elif mode == "killed":
    print(str(sc.get("killed")).lower())
PY
  fi
}

step "démarrage de l'instance (--headless --port 0)"
"$exe" --headless --workspace "$ws" --port 0 >/dev/null 2>"$root/banniere.log" &
pid=$!

for _ in $(seq 1 100); do
  grep -q 'MCP sur http://127.0.0.1:' "$root/banniere.log" 2>/dev/null && break
  kill -0 "$pid" 2>/dev/null || { cat "$root/banniere.log" >&2; exit 1; }
  sleep 0.1
done
grep -q 'MCP sur http://127.0.0.1:' "$root/banniere.log" || {
  cat "$root/banniere.log" >&2
  exit 1
}

port="$(grep -m1 'MCP sur http://127\.0\.0\.1:' "$root/banniere.log" | sed -n 's|.*http://127\.0\.0\.1:\([0-9][0-9]*\)/mcp.*|\1|p')"
if ! [[ "$port" =~ ^[0-9]+$ ]]; then
  echo "port MCP introuvable dans la bannière :" >&2
  cat "$root/banniere.log" >&2
  exit 1
fi

if [ "$is_windows" = 1 ]; then
  wpid="$(powershell.exe -NoProfile -Command \
    "(Get-CimInstance Win32_Process -Filter \"Name='swarm-control.exe'\" | \
      Where-Object { \$_.CommandLine -like '*$ws*' } | Select-Object -First 1).ProcessId" \
    | tr -d '\r')"
  if ! [[ "$wpid" =~ ^[0-9]+$ ]]; then
    echo "PID Windows de l'instance introuvable (workspace=$ws)" >&2
    exit 1
  fi
fi

sleep 2
read -r base_bytes base_threads <<< "$(proc_stats)"
base_mib="$(to_mib "$base_bytes")"

# ---- Campagne 1 : 24 résidents au repos -------------------------------------------------
step "campagne 1 : 24 résidents au repos"
r24_before_bytes="$base_bytes"
r24_before_mib="$base_mib"
r24_before_threads="$base_threads"

for i in $(seq 1 24); do
  name="$(printf 'res-%02d' "$i")"
  mcp_ok create_agent "{\"name\":\"$name\",\"runner\":\"claude\",\"prompt\":\"résident $name\"}" "$root/rpc.json"
  mcp_ok agent_resident "{\"action\":\"start\",\"name\":\"$name\"}" "$root/rpc.json"
done

mcp_ok agent_resident '{"action":"list"}' "$root/res_list.json"
res_count="$(json_extract "$root/res_list.json" count)"
if [ "$res_count" != "24" ]; then
  echo "attendu 24 résidents actifs, obtenu : $res_count" >&2
  exit 1
fi

sleep 1
read -r r24_active_bytes r24_active_threads <<< "$(proc_stats)"
r24_active_mib="$(to_mib "$r24_active_bytes")"

for i in $(seq 1 24); do
  name="$(printf 'res-%02d' "$i")"
  mcp_ok agent_resident "{\"action\":\"stop\",\"name\":\"$name\"}" "$root/rpc.json"
done

mcp_ok agent_resident '{"action":"list"}' "$root/res_list_after.json"
res_after="$(json_extract "$root/res_list_after.json" count)"
if [ "$res_after" != "0" ]; then
  echo "attendu 0 résident après arrêt, obtenu : $res_after" >&2
  exit 1
fi

sleep 1
read -r r24_stopped_bytes r24_stopped_threads <<< "$(proc_stats)"
r24_stopped_mib="$(to_mib "$r24_stopped_bytes")"

# ---- Campagne 2 : 10 tâches parallèles de runners mélangés -----------------------------
step "campagne 2 : 10 tâches parallèles (claude, hermes, antigravity)"
read -r p10_before_bytes p10_before_threads <<< "$(proc_stats)"
p10_before_mib="$(to_mib "$p10_before_bytes")"

tasks_10='{"tasks":[
  {"runner":"claude","prompt":"charge t1","taskId":"t1"},
  {"runner":"hermes","prompt":"charge t2","taskId":"t2"},
  {"runner":"antigravity","prompt":"charge t3","taskId":"t3"},
  {"runner":"claude","prompt":"charge t4","taskId":"t4"},
  {"runner":"hermes","prompt":"charge t5","taskId":"t5"},
  {"runner":"antigravity","prompt":"charge t6","taskId":"t6"},
  {"runner":"claude","prompt":"charge t7","taskId":"t7"},
  {"runner":"hermes","prompt":"charge t8","taskId":"t8"},
  {"runner":"antigravity","prompt":"charge t9","taskId":"t9"},
  {"runner":"claude","prompt":"charge t10","taskId":"t10"}
]}'

p10_t0="$(now_ms)"
mcp_ok run_agent "$tasks_10" "$root/p10.json"
p10_t1="$(now_ms)"
p10_wall_ms=$((p10_t1 - p10_t0))

read -r p10_total p10_completed p10_failed p10_duration_ms <<< "$(json_extract "$root/p10.json" parallel)"
if [ "$p10_total" != "10" ] || [ "$p10_completed" != "10" ] || [ "$p10_failed" != "0" ]; then
  echo "lot parallèle invalide : total=$p10_total completed=$p10_completed failed=$p10_failed" >&2
  cat "$root/p10.json" >&2
  exit 1
fi

read -r p10_after_bytes p10_after_threads <<< "$(proc_stats)"
p10_after_mib="$(to_mib "$p10_after_bytes")"

# ---- Campagne 3 : kill pendant un lot SLEEP --------------------------------------------
step "campagne 3 : kill pendant un lot SLEEP"
mcp_ok create_agent '{"name":"kill-1","runner":"claude","prompt":"agent kill 1"}' "$root/rpc.json"
mcp_ok create_agent '{"name":"kill-2","runner":"hermes","prompt":"agent kill 2"}' "$root/rpc.json"
mcp_ok create_agent '{"name":"kill-3","runner":"antigravity","prompt":"agent kill 3"}' "$root/rpc.json"
mcp_ok create_agent '{"name":"kill-4","runner":"claude","prompt":"agent kill 4"}' "$root/rpc.json"

read -r k_before_bytes k_before_threads <<< "$(proc_stats)"
k_before_mib="$(to_mib "$k_before_bytes")"

tasks_sleep='{"tasks":[
  {"runner":"claude","agentName":"kill-1","prompt":"SLEEP","taskId":"k1"},
  {"runner":"hermes","agentName":"kill-2","prompt":"SLEEP","taskId":"k2"},
  {"runner":"antigravity","agentName":"kill-3","prompt":"SLEEP","taskId":"k3"},
  {"runner":"claude","agentName":"kill-4","prompt":"SLEEP","taskId":"k4"}
]}'

mcp_post run_agent "$tasks_sleep" "$root/kill_batch.json" &
batch_pid=$!

running_ids=""
for _ in $(seq 1 100); do
  mcp_ok run_control '{"action":"list"}' "$root/run_list.json"
  running_ids="$(json_extract "$root/run_list.json" running_pids)"
  set -- $running_ids
  if [ "$#" -eq 4 ]; then
    break
  fi
  sleep 0.1
done
set -- $running_ids
if [ "$#" -ne 4 ]; then
  echo "attendu 4 runs actifs avec PID avant kill, obtenu $# ($running_ids)" >&2
  cat "$root/run_list.json" >&2
  exit 1
fi

read -r k_during_bytes k_during_threads <<< "$(proc_stats)"
k_during_mib="$(to_mib "$k_during_bytes")"
fake_cli_during="$(count_fake_cli)"

k_t0="$(now_ms)"
killed_count=0
for rid in $running_ids; do
  mcp_ok run_control "{\"action\":\"kill\",\"runId\":\"$rid\"}" "$root/kill_one.json"
  is_killed="$(json_extract "$root/kill_one.json" killed)"
  if [ "$is_killed" = "true" ] || [ "$is_killed" = "True" ]; then
    killed_count=$((killed_count + 1))
  fi
done

wait "$batch_pid" 2>/dev/null || true
batch_pid=""

for _ in $(seq 1 50); do
  mcp_ok run_control '{"action":"list"}' "$root/run_list_after.json"
  rem_running="$(json_extract "$root/run_list_after.json" running_count)"
  rem_fake="$(count_fake_cli)"
  if [ "$rem_running" = "0" ] && [ "$rem_fake" = "0" ]; then
    break
  fi
  sleep 0.1
done
k_t1="$(now_ms)"
kill_duration_ms=$((k_t1 - k_t0))

fake_cli_orphans="$(count_fake_cli)"
if [ "$fake_cli_orphans" != "0" ]; then
  echo "processus fake_cli orphelin(s) détecté(s) après kill : $fake_cli_orphans" >&2
  exit 1
fi
if [ "$killed_count" != "4" ]; then
  echo "attendu 4 runs tués, obtenu : $killed_count" >&2
  exit 1
fi

sleep 1
read -r k_after_bytes k_after_threads <<< "$(proc_stats)"
k_after_mib="$(to_mib "$k_after_bytes")"

step "arrêt de l'instance et nettoyage"
measured_at="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
os_info="$(uname -srm)"

if [ "$json" = 1 ]; then
  printf '{"version":"%s","platform":"%s","os":"%s","measured_at":"%s","baseline":{"memory_bytes":%s,"memory_mib":%s,"threads":%s},"residents_24":{"count":24,"before":{"memory_bytes":%s,"memory_mib":%s,"threads":%s},"active":{"memory_bytes":%s,"memory_mib":%s,"threads":%s},"after_stop":{"memory_bytes":%s,"memory_mib":%s,"threads":%s}},"parallel_10":{"tasks":%s,"runners":["claude","hermes","antigravity"],"completed":%s,"failed":%s,"duration_ms":%s,"wall_ms":%s,"before":{"memory_bytes":%s,"memory_mib":%s,"threads":%s},"after":{"memory_bytes":%s,"memory_mib":%s,"threads":%s}},"kill_during_batch":{"tasks":4,"killed":%s,"kill_duration_ms":%s,"fake_cli_during":%s,"fake_cli_orphans":%s,"before":{"memory_bytes":%s,"memory_mib":%s,"threads":%s},"during":{"memory_bytes":%s,"memory_mib":%s,"threads":%s},"after":{"memory_bytes":%s,"memory_mib":%s,"threads":%s}}}\n' \
    "$version" "$platform" "$os_info" "$measured_at" \
    "$base_bytes" "$base_mib" "$base_threads" \
    "$r24_before_bytes" "$r24_before_mib" "$r24_before_threads" \
    "$r24_active_bytes" "$r24_active_mib" "$r24_active_threads" \
    "$r24_stopped_bytes" "$r24_stopped_mib" "$r24_stopped_threads" \
    "$p10_total" "$p10_completed" "$p10_failed" "$p10_duration_ms" "$p10_wall_ms" \
    "$p10_before_bytes" "$p10_before_mib" "$p10_before_threads" \
    "$p10_after_bytes" "$p10_after_mib" "$p10_after_threads" \
    "$killed_count" "$kill_duration_ms" "$fake_cli_during" "$fake_cli_orphans" \
    "$k_before_bytes" "$k_before_mib" "$k_before_threads" \
    "$k_during_bytes" "$k_during_mib" "$k_during_threads" \
    "$k_after_bytes" "$k_after_mib" "$k_after_threads"
else
  cat <<FIN

Mesures de charge ($version — $platform, $os_info — $measured_at) :
- Repos initial (baseline) : ${base_mib} Mio (${base_bytes} octets), ${base_threads} fils
- 24 résidents au repos :
  - Avant   : ${r24_before_mib} Mio, ${r24_before_threads} fils
  - Actifs  : ${r24_active_mib} Mio, ${r24_active_threads} fils (24/24 vérifiés)
  - Arrêtés : ${r24_stopped_mib} Mio, ${r24_stopped_threads} fils
- 10 tâches parallèles (claude + hermes + antigravity) :
  - Succès  : ${p10_completed}/${p10_total} (échecs : ${p10_failed})
  - Durée   : ${p10_duration_ms} ms (murale HTTP : ${p10_wall_ms} ms)
  - Avant   : ${p10_before_mib} Mio, ${p10_before_threads} fils
  - Après   : ${p10_after_mib} Mio, ${p10_after_threads} fils
- Kill pendant un lot SLEEP (4 tâches) :
  - Tués    : ${killed_count}/4 en ${kill_duration_ms} ms (fake_cli pendant : ${fake_cli_during}, orphelins : ${fake_cli_orphans})
  - Avant   : ${k_before_mib} Mio, ${k_before_threads} fils
  - Pendant : ${k_during_mib} Mio, ${k_during_threads} fils
  - Après   : ${k_after_mib} Mio, ${k_after_threads} fils
FIN
fi
