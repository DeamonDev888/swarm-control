#!/usr/bin/env bash
# Smoke release automatisé :
#   1. lance une instance `--headless --port 0` (avec `SWARM_SKIP_AGENT_BUILD=1`) ;
#   2. via JSON-RPC `tools/call` sur `/mcp`, crée les 12 modèles intégrés, vérifie
#      `list_agents {details:true}`, exécute un tour `run_agent` sur chacun des 12,
#      puis un lot parallèle de 10 tâches (`run_agent {tasks:[10]}`) ;
#   3. compile réellement 2 agents persistants (`discord` et `whatsapp`) avec
#      `SWARM_AGENT_PATH` local et cible partagée `<ws>/build/target` ;
#   4. vérifie chaque binaire compilé (`--version`, `ask`, et `--headless --port 0
#      --bridge 0` avec `/health`, `/status`, `/send`, `/reset`).
#
# Environnement 100 % isolé (dossier temporaire, faux CLI `fake_cli`, ports éphémères).
# Usage : scripts/smoke.sh [--no-build] [-h|--help]
set -euo pipefail
cd "$(dirname "$0")/.."

usage() {
  cat <<'FIN'
Usage : scripts/smoke.sh [--no-build] [-h|--help]
  --no-build   réutilise les binaires release déjà compilés (échec s'ils manquent)
  -h, --help   affiche cette aide
FIN
}

no_build=0
for arg in "$@"; do
  case "$arg" in
    --no-build) no_build=1 ;;
    -h | --help) usage; exit 0 ;;
    *) echo "option inconnue : $arg" >&2; usage >&2; exit 2 ;;
  esac
done

step() { printf '\n==> %s\n' "$*" >&2; }

PASS=0
EXPECTED=44

pass() {
  PASS=$((PASS + 1))
  printf '  [OK %2d/%2d] %s\n' "$PASS" "$EXPECTED" "$*" >&2
}

fail() {
  printf '  [ÉCHEC] %s\n' "$*" >&2
  exit 1
}

is_windows=0
ext=""
case "$(uname -s)" in
  MINGW* | MSYS* | CYGWIN*)
    is_windows=1
    ext=".exe"
    W() { cygpath -w "$1"; }
    ;;
  *)
    W() { printf '%s' "$1"; }
    ;;
esac

target_dir="${CARGO_TARGET_DIR:-target}"
exe="$target_dir/release/swarm-control$ext"
fake_cli="$target_dir/release/examples/fake_cli$ext"

if [ ! -f "$exe" ] || [ ! -f "$fake_cli" ]; then
  if [ "$no_build" = 1 ]; then
    fail "binaire release absent ($exe ou $fake_cli) avec --no-build"
  fi
  step "compilation release (swarm-control + fake_cli)"
  cargo build --release --locked --bin swarm-control --example fake_cli
fi

[ -f "$exe" ] || fail "exécutable introuvable : $exe"
[ -f "$fake_cli" ] || fail "faux CLI introuvable : $fake_cli"

command -v curl >/dev/null 2>&1 || fail "curl est requis"
PY=""
for cand in python3 python; do
  if command -v "$cand" >/dev/null 2>&1 && "$cand" -c 'import json, sys' >/dev/null 2>&1; then
    PY="$cand"
    break
  fi
done
[ -n "$PY" ] || fail "python3 ou python est requis"

fake_cli_abs="$(cd "$(dirname "$fake_cli")" && pwd)/$(basename "$fake_cli")"

root="$(mktemp -d "${TMPDIR:-/tmp}/swarm-smoke.XXXXXX")"
ws_unix="$root/ws"
ws="$(W "$ws_unix")"
mkdir -p "$ws_unix" "$root/hermes/profiles"

export HERMES_HOME="$(W "$root/hermes")"
export TEMP="$(W "$root")" TMP="$(W "$root")" TMPDIR="$(W "$root")"
export HOME="$(W "$root")" USERPROFILE="$(W "$root")"
export SWARM_AGENT_PORT=0
export SWARM_AGENT_PATH="$(W "$PWD")"
export CLAUDE_BIN="$(W "$fake_cli_abs")"
export HERMES_BIN="$CLAUDE_BIN"
export AGY_BIN="$CLAUDE_BIN"
export ANTHROPIC_AUTH_TOKEN="smoke-dummy-token"
export DISCORD_BOT_TOKEN="smoke-dummy-discord-token"
export X_API_TOKEN="smoke-dummy-x-token"
export GOOGLE_CLIENT_ID="smoke-dummy-google-id"
export GOOGLE_CLIENT_SECRET="smoke-dummy-google-secret"
unset SWARM_WORKSPACE OVERMIND_WORKSPACE SWARM_SKIP_AGENT_BUILD SWARM_API_TOKEN 2>/dev/null || true

PIDS=()
WINPIDS=()

track_pid() {
  local pid="$1"
  PIDS+=("$pid")
  if [ "$is_windows" = 1 ] && [ -r "/proc/$pid/winpid" ]; then
    WINPIDS+=("$(cat "/proc/$pid/winpid" 2>/dev/null || true)")
  else
    WINPIDS+=("")
  fi
}

stop_pid() {
  local pid="$1"
  local winpid="${2:-}"
  [ -n "$pid" ] || return 0
  if kill -0 "$pid" 2>/dev/null; then
    kill -TERM "$pid" 2>/dev/null || true
    for _ in $(seq 1 30); do
      kill -0 "$pid" 2>/dev/null || break
      sleep 0.1
    done
    if kill -0 "$pid" 2>/dev/null; then
      kill -KILL "$pid" 2>/dev/null || true
      if [ "$is_windows" = 1 ] && [[ "$winpid" =~ ^[0-9]+$ ]]; then
        taskkill //F //T //PID "$winpid" >/dev/null 2>&1 || true
      fi
    fi
  fi
  wait "$pid" 2>/dev/null || true
}

cleanup() {
  local i
  for i in "${!PIDS[@]}"; do
    stop_pid "${PIDS[$i]}" "${WINPIDS[$i]:-}"
  done
  if [ -n "${root:-}" ] && [ -d "$root" ]; then
    rm -rf "$root" 2>/dev/null || true
  fi
}
trap cleanup EXIT

wait_banner() {
  local pid="$1"
  local logfile="$2"
  local needle="$3"
  for _ in $(seq 1 150); do
    if grep -q "$needle" "$logfile" 2>/dev/null; then
      return 0
    fi
    kill -0 "$pid" 2>/dev/null || { cat "$logfile" >&2; return 1; }
    sleep 0.1
  done
  cat "$logfile" >&2
  return 1
}

mcp_call() {
  local url="$1"
  local tool="$2"
  local args_json="$3"
  local body
  body="$("$PY" - "$tool" "$args_json" <<'PYEOF'
import json, sys
tool = sys.argv[1]
args = json.loads(sys.argv[2])
payload = {
    "jsonrpc": "2.0",
    "id": 1,
    "method": "tools/call",
    "params": {
        "name": tool,
        "arguments": args,
        "_meta": {
            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientCapabilities": {},
        },
    },
}
print(json.dumps(payload))
PYEOF
)"
  local resp
  resp="$(curl --noproxy '*' -fsS \
    -H "Content-Type: application/json" \
    -H "Accept: application/json" \
    -H "MCP-Protocol-Version: 2026-07-28" \
    -H "Mcp-Method: tools/call" \
    -H "Mcp-Name: $tool" \
    --data "$body" \
    "$url")" || return 1
  "$PY" - "$tool" "$resp" <<'PYEOF'
import json, sys
tool, raw = sys.argv[1], sys.argv[2]
doc = json.loads(raw)
if "error" in doc and doc["error"] is not None:
    sys.stderr.write(f"{tool} JSON-RPC error: {doc['error']}\n")
    sys.exit(1)
res = doc.get("result")
if not isinstance(res, dict):
    sys.stderr.write(f"{tool} sans result: {raw}\n")
    sys.exit(1)
if res.get("isError"):
    sys.stderr.write(f"{tool} isError=true: {raw}\n")
    sys.exit(1)
payload = res.get("structuredContent")
if payload is None:
    content = res.get("content") or []
    payload = content[0].get("text") if content else None
print(json.dumps(payload))
PYEOF
}

http_req() {
  local method="$1"
  local url="$2"
  local body="${3:-}"
  local out_file="$root/http_resp.txt"
  local code
  if [ -n "$body" ]; then
    code="$(curl --noproxy '*' -sS -o "$out_file" -w '%{http_code}' \
      -X "$method" -H "Content-Type: application/json" --data "$body" "$url")"
  else
    code="$(curl --noproxy '*' -sS -o "$out_file" -w '%{http_code}' \
      -X "$method" "$url")"
  fi
  printf '%s\n' "$code"
  cat "$out_file"
}

step "1. démarrage d'une instance headless (SWARM_SKIP_AGENT_BUILD=1)"
SWARM_SKIP_AGENT_BUILD=1 "$exe" --headless --workspace "$ws" --port 0 \
  >/dev/null 2>"$root/instance1.log" &
inst1_pid=$!
track_pid "$inst1_pid"
wait_banner "$inst1_pid" "$root/instance1.log" 'MCP sur http://127.0.0.1:' \
  || fail "bannière MCP absente pour l'instance 1"
mcp_url="$(sed -n 's/.*MCP sur \(http:\/\/127\.0\.0\.1:[0-9]*\/mcp\).*/\1/p' "$root/instance1.log" | head -n 1)"
[ -n "$mcp_url" ] || fail "URL MCP introuvable dans la bannière"
pass "instance headless prête ($mcp_url)"

step "2. création des 12 modèles intégrés, list_agents, 12 tours et lot parallèle de 10"
TEMPLATES=(
  discord
  whatsapp
  x
  google
  trading
  custom
  coordinator
  coder
  explorer
  browser
  monitor
  verifier
)

for tpl in "${TEMPLATES[@]}"; do
  out="$(mcp_call "$mcp_url" "create_agent" "{\"name\":\"$tpl\",\"template\":\"$tpl\"}")" \
    || fail "create_agent échoué pour $tpl"
  "$PY" - "$tpl" "$out" <<'PYEOF' || fail "vérification create_agent pour $tpl"
import json, sys
tpl, doc = sys.argv[1], json.loads(sys.argv[2])
assert doc.get("created") == tpl, doc
assert doc.get("template", {}).get("name") == tpl, doc
PYEOF
  pass "create_agent modèle '$tpl'"
done

listed="$(mcp_call "$mcp_url" "list_agents" '{"details":true}')" \
  || fail "list_agents {details:true} échoué"
"$PY" - "$listed" "${TEMPLATES[@]}" <<'PYEOF' || fail "12 agents attendus dans list_agents"
import json, sys
doc = json.loads(sys.argv[1])
expected = set(sys.argv[2:])
agents = doc.get("agents") or []
names = {a.get("name") for a in agents}
assert doc.get("count") == 12, f"count={doc.get('count')} doc={doc}"
assert names == expected, f"attendus={sorted(expected)} obtenus={sorted(names)}"
for a in agents:
    assert "model" in a and "promptBytes" in a, f"details manquants: {a}"
PYEOF
pass "list_agents {details:true} retourne les 12 agents"

for tpl in "${TEMPLATES[@]}"; do
  run_out="$(mcp_call "$mcp_url" "run_agent" "{\"runner\":\"claude\",\"agentName\":\"$tpl\",\"prompt\":\"smoke-$tpl\"}")" \
    || fail "run_agent échoué pour $tpl"
  "$PY" - "$tpl" "$run_out" <<'PYEOF' || fail "résultat inattendu pour run_agent $tpl"
import json, sys
tpl, doc = sys.argv[1], json.loads(sys.argv[2])
res = doc.get("result", "")
assert f"echo:smoke-{tpl}" in res, doc
PYEOF
  pass "tour run_agent sur '$tpl'"
done

batch_json="$("$PY" - "${TEMPLATES[@]:0:10}" <<'PYEOF'
import json, sys
tasks = [
    {"runner": "claude", "agentName": name, "prompt": f"lot-{name}", "taskId": f"t-{name}"}
    for name in sys.argv[1:]
]
print(json.dumps({"tasks": tasks}))
PYEOF
)"
batch_out="$(mcp_call "$mcp_url" "run_agent" "$batch_json")" \
  || fail "lot parallèle run_agent {tasks:[10]} échoué"
"$PY" - "$batch_out" <<'PYEOF' || fail "vérification lot parallèle 10/10"
import json, sys
doc = json.loads(sys.argv[1])
assert doc.get("total") == 10, doc
assert doc.get("failed") == 0, doc
results = doc.get("results") or []
assert len(results) == 10, doc
for r in results:
    assert "error" not in r or r["error"] is None, r
    assert "echo:lot-" in r.get("result", ""), r
PYEOF
pass "lot parallèle de 10 tâches : 10 / 10 succès"

stop_pid "$inst1_pid" "${WINPIDS[0]:-}"
PIDS=()
WINPIDS=()
pass "arrêt propre de l'instance 1"

step "3. compilation réelle de deux agents persistants (discord et whatsapp)"
"$exe" --workspace "$ws" build discord >"$root/build-discord.log" 2>&1 \
  || { cat "$root/build-discord.log" >&2; fail "compilation réelle de discord échouée"; }
bin_discord="$ws_unix/bin/discord$ext"
[ -f "$bin_discord" ] || fail "binaire compilé absent : $bin_discord"
[ -d "$ws_unix/build/target" ] || fail "dossier de cible partagée absent : $ws_unix/build/target"
pass "compilation réelle de discord -> $bin_discord (cible partagée créée)"

"$exe" --workspace "$ws" build whatsapp >"$root/build-whatsapp.log" 2>&1 \
  || { cat "$root/build-whatsapp.log" >&2; fail "compilation réelle de whatsapp échouée"; }
bin_whatsapp="$ws_unix/bin/whatsapp$ext"
[ -f "$bin_whatsapp" ] || fail "binaire compilé absent : $bin_whatsapp"
pass "compilation réelle de whatsapp -> $bin_whatsapp"

step "4. vérification directe des binaires compilés (CLI + pont HTTP)"
expected_version="$("$exe" --version | awk '{print $2}')"

for agent in discord whatsapp; do
  bin="$ws_unix/bin/$agent$ext"

  ver_out="$("$bin" --version)" || fail "$agent --version a échoué"
  printf '%s' "$ver_out" | grep -q "$agent" || fail "$agent --version sans nom d'agent : $ver_out"
  printf '%s' "$ver_out" | grep -q "$expected_version" || fail "$agent --version sans version $expected_version : $ver_out"
  pass "$agent --version ($ver_out)"

  ask_out="$("$bin" ask --workspace "$ws" "ping smoke")" || fail "$agent ask a échoué"
  printf '%s' "$ask_out" | grep -q "echo:ping smoke" || fail "$agent ask sortie inattendue : $ask_out"
  pass "$agent ask --workspace ... \"ping smoke\""

  "$bin" --workspace "$ws" --headless --port 0 --bridge 0 \
    >/dev/null 2>"$root/agent-$agent.log" &
  apid=$!
  track_pid "$apid"
  wait_banner "$apid" "$root/agent-$agent.log" 'pont HTTP sur http://127\.0\.0\.1:' \
    || fail "bannière MCP + pont absente pour $agent"
  bridge_url="$(sed -n 's/.*pont HTTP sur \(http:\/\/127\.0\.0\.1:[0-9]*\).*/\1/p' "$root/agent-$agent.log" | head -n 1)"
  [ -n "$bridge_url" ] || fail "URL pont introuvable pour $agent"
  pass "$agent --headless --port 0 --bridge 0 ($bridge_url)"

  health_raw="$(http_req GET "$bridge_url/health")"
  "$PY" - "$agent" "$health_raw" <<'PYEOF' || fail "$agent GET /health"
import json, sys
agent = sys.argv[1]
code, body = sys.argv[2].split("\n", 1)
assert code == "200", f"code={code} body={body}"
doc = json.loads(body)
assert doc.get("status") == "ok" and doc.get("agent") == agent, doc
PYEOF
  pass "$agent GET /health -> 200"

  status_raw="$(http_req GET "$bridge_url/status")"
  "$PY" - "$agent" "$status_raw" <<'PYEOF' || fail "$agent GET /status"
import json, sys
agent = sys.argv[1]
code, body = sys.argv[2].split("\n", 1)
assert code == "200", f"code={code} body={body}"
doc = json.loads(body)
assert doc.get("agent") == agent, doc
PYEOF
  pass "$agent GET /status -> 200"

  send_raw="$(http_req POST "$bridge_url/send" '{"message":"ping pont smoke","userId":"42","username":"smoke","channelId":"100"}')"
  "$PY" - "$send_raw" <<'PYEOF' || fail "$agent POST /send"
import json, sys
code, body = sys.argv[1].split("\n", 1)
assert code == "200", f"code={code} body={body}"
doc = json.loads(body)
res = doc.get("result", "")
assert "echo:" in res and "ping pont smoke" in res, doc
PYEOF
  pass "$agent POST /send -> 200"

  reset_raw="$(http_req POST "$bridge_url/reset")"
  "$PY" - "$agent" "$reset_raw" <<'PYEOF' || fail "$agent POST /reset"
import json, sys
agent = sys.argv[1]
code, body = sys.argv[2].split("\n", 1)
assert code == "200", f"code={code} body={body}"
doc = json.loads(body)
assert doc.get("ok") is True and doc.get("agent") == agent and doc.get("hadSession") is True, doc
PYEOF
  pass "$agent POST /reset -> 200"

  stop_pid "$apid" "${WINPIDS[-1]:-}"
  PIDS=()
  WINPIDS=()
done

[ "$PASS" -eq "$EXPECTED" ] || fail "compteur inattendu : $PASS / $EXPECTED"
printf '\nsmoke.sh : %d / %d contrôles OK\n' "$PASS" "$EXPECTED"
