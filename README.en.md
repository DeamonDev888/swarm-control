<div align="center">

<img src="https://raw.githubusercontent.com/DeamonDev888/swarm-control/main/assets/pixel/hornet-pixel-banner.svg" alt="swarm-control — Persistent AI agents, orchestrated via native MCP" width="760" />

<br />

[![CI](https://github.com/DeamonDev888/swarm-control/actions/workflows/ci.yml/badge.svg)](https://github.com/DeamonDev888/swarm-control/actions/workflows/ci.yml)
[![Crates.io](https://img.shields.io/crates/v/swarm-control.svg?color=F97316)](https://crates.io/crates/swarm-control)
[![docs.rs](https://img.shields.io/docsrs/swarm-control?color=22D3EE)](https://docs.rs/swarm-control)
[![LiteMCP](https://img.shields.io/crates/v/litemcp.svg?label=LiteMCP&color=8B5CF6)](https://github.com/DeamonDev888/litemcp)
[![Rust 1.88+](https://img.shields.io/badge/rust-1.88%2B-F97316.svg?logo=rust&logoColor=white)](https://www.rust-lang.org)
[![Binary](https://img.shields.io/badge/binary-~5%20MiB-06B6D4.svg)](#lightweight-measured)
[![License](https://img.shields.io/badge/license-MIT%20%2F%20Apache--2.0-64748B.svg)](LICENSE-MIT)

<br />

**AI agents that remember, run continuously, and talk to each other.**
A single ~5 MiB executable, nothing else to install — powered by [LiteMCP](https://github.com/DeamonDev888/litemcp).

[Graphical Interface](#graphical-interface-mcp-control) · [Install](#1-install) · [Getting Started](#2-getting-started) · [One Agent = One Executable](#3-one-agent--one-executable) · [Commands](#commands) · [MCP Tools](#the-8-mcp-tools) · [Troubleshooting](#troubleshooting) · [Architecture](docs/ARCHITECTURE.md)

[🇫🇷 Français](README.md) · 🇬🇧 **English**

</div>

---

Supported runners: **Claude Code** (`claude`), **Hermes** (`hermes`), **Antigravity** (`agy`), **AutoClaw** (`autoclaw`), **OpenCode** (`opencode`), **Grokbot** (`grokbot`), plus five JSON-described CLIs (`kilo`, `gemini`, `qwen`, `cline`, `openclaw`) and your own, without recompiling: see [docs/RUNNERS.md](docs/RUNNERS.md).

---

## Graphical Interface: MCP Control

If you prefer controlling your swarm visually, [**MCP Control**](https://github.com/DeamonDev888/mcp-control) automatically detects your `swarm-control` instances (`23080–23099`) and resident agents, and provides a dedicated **Swarm** dashboard:

![MCP Control — Swarm view: KPI indicators, orchestrators, resident agents, and the AI Engines tab](https://raw.githubusercontent.com/DeamonDev888/swarm-control/main/assets/readme-mcp-control.png)

- **Live topology (`LIVE`)**: orchestrators, resident MCP agents, KPI counters, and animated logos by agent class:

![MCP Control — Swarm topology: online orchestrators and active resident agents](https://raw.githubusercontent.com/DeamonDev888/swarm-control/main/assets/readme-mcp-control-topology.png)

- **Agent creation studio**: guided selection of the archetype/business template, native runner (`claude`, `hermes`, `antigravity`, `autoclaw`, `opencode`, `grokbot`), animated SVG class, and AI model:

![MCP Control — Swarm Agent Creation Studio: archetypes, templates, and native execution engines](https://raw.githubusercontent.com/DeamonDev888/swarm-control/main/assets/readme-mcp-control-create.png)

- **Full control**: start/stop residents (`agent_resident`), native and generic parallel runs (`run_agent {tasks}`), live streaming (`run_control`), config editor with 1-click MCP wiring, semantic memory, and HTTP Bridge drawer.
- **1-click install**: `swarm-control` is also available directly in the MCP Control Store.

---

## 1. Install

### With Rust (`cargo` / `cargo-binstall`)

```bash
# Build from crates.io
cargo install swarm-control

# Or prebuilt binary (no compilation) via cargo-binstall
cargo binstall swarm-control
```

### Direct Download (without Rust)

Grab the ready-to-use executable for your OS from the [releases page](https://github.com/DeamonDev888/swarm-control/releases/latest):

| System | File |
|---|---|
| Windows 64-bit | [`swarm-control-windows-x86_64.exe`](https://github.com/DeamonDev888/swarm-control/releases/latest/download/swarm-control-windows-x86_64.exe) |
| Linux x86_64 | [`swarm-control-linux-x86_64`](https://github.com/DeamonDev888/swarm-control/releases/latest/download/swarm-control-linux-x86_64) |
| Linux ARM (Raspberry Pi, ARM VPS) | [`swarm-control-linux-aarch64`](https://github.com/DeamonDev888/swarm-control/releases/latest/download/swarm-control-linux-aarch64) |
| macOS Apple Silicon (M1, M2…) | [`swarm-control-macos-aarch64`](https://github.com/DeamonDev888/swarm-control/releases/latest/download/swarm-control-macos-aarch64) |
| macOS Intel | [`swarm-control-macos-x86_64`](https://github.com/DeamonDev888/swarm-control/releases/latest/download/swarm-control-macos-x86_64) |

Then rename it to `swarm-control` (`swarm-control.exe` on Windows) and, on Linux/macOS, make it executable:

```bash
chmod +x swarm-control
./swarm-control --version
```

Each release also publishes `.zip` / `.tar.gz` archives along with their SHA-256 checksums.

### Verify Everything Is Ready

```bash
swarm-control --version
swarm-control doctor
```

`doctor` checks everything and prints `✓` or `✗` for each item: the workspace, write permissions,
**which runners are installed** (`claude`, `hermes`, `agy`, `autoclaw`, `opencode`, `grokbot`), and authentication status for Claude, Hermes, Antigravity, and AutoClaw. You need **at least one**.

> **Claude Account (Pro / Max / Team)**: connect your Claude account once with `swarm-control auth login` (runs the official `claude auth login` OAuth flow); no `ANTHROPIC_AUTH_TOKEN` / `ANTHROPIC_API_KEY` key is required. Check status anytime with `swarm-control auth status`.
>
> **Hermes Agent (`NousResearch/hermes-agent`)**: connect and control Hermes entirely from `swarm-control` — `swarm-control auth login --runner hermes [--provider <P>]`, `swarm-control hermes status`, or any native Hermes command (`swarm-control hermes model`, `skills list`, `mcp list`, `fallback list`, `profile list`, `portal`, `gateway`, `sessions`, `config`…). Use `--agent <profile>` to target a specific profile.

> No runner yet? Install [Claude Code](https://docs.claude.com/en/docs/claude-code) for example, then re-run `swarm-control doctor`.

---

## 2. Getting Started

### Step 1 — Start the Server

```bash
swarm-control
```

It prints its address, for example `http://127.0.0.1:23080/mcp`. Keep this window open.
(The port is the first free one between 23080 and 23099; use `--port 23085` to pick a specific one.)

### Step 2 — Connect It to Claude Code (or Any MCP Client)

```bash
claude mcp add --transport http swarm http://127.0.0.1:23080/mcp
```

Other clients (Cursor, Claude Desktop, …): add this to their MCP configuration:

```json
{ "mcpServers": { "swarm": { "type": "http", "url": "http://127.0.0.1:23080/mcp" } } }
```

### Step 3 — Talk to Your Agents

In Claude Code, simply ask in natural language:

> *"Create an agent named `architect` using the claude runner, it's a software architect. Then ask it for an API plan."*

Claude will automatically call the `swarm-control` tools:

```text
create_agent(name:"architect", runner:"claude", prompt:"You are a software architect…")
run_agent(runner:"claude", agentName:"architect", prompt:"Propose an API plan")   ← session created
run_agent(runner:"claude", agentName:"architect", prompt:"Detail step 2")        ← it remembers
```

You can also do everything **from the terminal**, without an MCP client:

```bash
swarm-control agents                                  # list your agents
swarm-control run architect "Detail step 3"           # one turn, with its memory
swarm-control runs                                    # what is running / has run
```

---

## 3. One Agent = One Executable

This is the simplest way to give an agent a life of its own: **compile its own dedicated executable**.
Its name and class are baked into the binary; launched directly, it serves only that agent.

From your MCP client, when creating the agent:

```text
create_agent(name:"discord", runner:"claude", prompt:"You are…", executable:true)
→ {"created":"discord", "executable":"<workspace>/bin/discord", "build":{"status":"building", "log":"<workspace>/logs/build-discord.log", …}}
```

`executable:true` generates a small crate under `<workspace>/agents/discord/build/`, then runs
`cargo build --release` **in the background** (log: `<workspace>/logs/build-discord.log`). The
binary lands in `<workspace>/bin/discord` (`discord.exe` on Windows): add this folder to your
`PATH`, or call it by its full path — the examples below just write `discord`.

`cargo` must be installed on the machine. Without it, the agent is **still created** and usable from
the instance (`run_agent` on the `discord` agent); the failure, along with the installation link
([rustup](https://rustup.rs)), is written to the build log. Once Rust is installed, finish with
`swarm-control build discord`, which rebuilds in the foreground.

Then:

```bash
discord                          # opens a terminal UI to chat with the agent
discord ask "summarize channel"  # asks a question and prints the answer
discord status                   # busy? idle? how many queued requests?
discord history                  # its recent exchanges
discord reset                    # forgets the conversation: starts fresh
```

> **For developing or testing without a binary**: `swarm-control --agent discord` serves the
> `discord` agent from the workspace; the same commands are written `swarm-control --agent discord ask "…"`.
> A compiled binary, on the other hand, **rejects `--agent`** (exit code 2): it only serves its own agent.

> **Upgrading from an older version**: a renamed copy of `swarm-control`
> (`discord.exe` = copy of `swarm-control.exe`) no longer serves an agent since 0.2.0 — launching it
> is refused with a migration message. Compile the agent instead.

### Terminal UI

| Key | Action |
|---|---|
| Type + `Enter` | sends the message to the agent |
| `Esc` | clears the current input |
| `↑` `↓` `PgUp` `PgDn` / scroll wheel | scrolls the conversation · `End` jumps back to bottom |
| `r` | resets the session (new conversation) |
| `s` | stops the current response |
| `d` | shows / hides the debug panel |
| `m` | shows / hides the **memory panel** (`? <words>` to search, `?` to reset, `+ <text>` to add — secrets filtered) |
| `q` | quits the UI (the agent keeps running) · `Ctrl-C` quits **and** stops the agent |

Single-letter shortcuts only work when the message input box is empty.

### Permanent Agent (Server, Discord Bot…)

```bash
discord --headless --bridge 3011
```

- `--headless`: no terminal UI, the agent waits for requests (ideal as a service or on a VPS).
- `--bridge 3011` (or `--bridge` without a value to use `bridgePort` from the agent definition): opens a small HTTP bridge for an external bot, such as a Discord router (an existing router that already posts `/send`, like the legacy `overmind-bridge`, only needs its port changed):

| Route | Role |
|---|---|
| `POST /send` | `{message, userId, username, channelId}` → agent response `{result, session_id}` |
| `POST /reset` | forgets the session |
| `GET /status` · `GET /health` | agent status · liveness probe |

- **External WhatsApp gateway**: `--bridge-dialect whatsapp` enables the `[WHATSAPP CONTEXT]` format (`{message, chat, sender, group}`). For gateways and webhooks that time out at 30–60 s, `POST /send` with `{"async":true}` immediately replies `202 {"turnId":…}` and lets you poll the result via `GET /turn/<id>`.
- **`x` and `google` agents**: rely on external MCP servers (`serveur_x`, `serveur_google`) with tokens and OAuth managed outside the binary via environment (`.env`), in **draft mode by default** unless `SWARM_ALLOW_PUBLISH=1` is set — details in [docs/RESIDENT-AGENTS.md](docs/RESIDENT-AGENTS.md#agents-x-google-et-passerelle-whatsapp).

On Linux, `create_agent(…, executable:true, unit:true)` also writes a ready-to-use systemd service
(`<workspace>/bridge/units/swarm-<agent>.service`). It is **never enabled automatically**: the tool returns the
`sudo systemctl enable --now …` command for you to run when ready.

---

## Commands

```text
swarm-control [COMMAND] [OPTIONS]         swarm-control --help for details
```

| Command | What it does |
|---|---|
| *(none)* or `serve` | starts the MCP server (or the single agent, in agent mode) |
| `auth <action>` | authentication for Claude, Hermes (`--runner hermes`, `--provider P`) or AutoClaw (`--runner autoclaw`, `--agent NAME`, `--provider zai|bigmodel`): `login`, `status`, `logout` |
| `autoclaw <cmd>` | controls the AutoClaw harness: `profiles`, `inspect`, `launch`, `stop [--force]`, `adopt`, `purge`, `models`, `doctor`, `login`, `status`, `logout` (isolated profiles: one profile = one folder = one account; [docs/AUTOCLAW.md](docs/AUTOCLAW.md)) |
| `hermes <cmd> [args…]` | controls Hermes natively (`status [--json]`, `login [P]`, `logout [P]`, `auth`, `model`, `fallback`, `profile`, `skills`, `mcp`, `sessions`, `config`, `gateway`, `portal`, `doctor`…; `--agent P` to target a profile) |
| `doctor` | installation diagnostics: ✓ / ✗ |
| `agents` | lists agents and where they are running |
| `templates` | lists the 12 built-in agent templates and workspace templates |
| `run <agent> "<text>"` | one turn for a named agent |
| `runs` | last run of each agent (status, PID, end time) |
| `build <agent>` | rebuilds an agent's dedicated binary in the foreground ([3. One Agent = One Executable](#3-one-agent--one-executable)); `--offline` without network, `--path DIR` for a local crate |
| `ask "<text>"` | asks a question to the agent (`--agent NAME`, or from the agent's compiled binary) |
| `status` | agent status |
| `history [-n N]` | recent agent exchanges |
| `reset` | resets the agent's session |
| `config [--file NAME]` | agent configuration files (secrets masked) |
| `schema <tool>` | expected schema for an MCP tool |

Useful options: `--workspace DIR` (custom working directory), `--port N`, `--resident alice,bob` (starts
resident agents alongside the server), `--model M`, `--json` (raw output for scripts), `--debug` (verbose logging).

Scheduled tasks: a resident agent whose definition file includes a `schedule` field receives a turn in its
queue at every interval — `{"every":"5m","prompt":"Check your mentions","window":"09:00-18:00"}`, or the string
`"5m Check your mentions"` without a time window. The `--every <duration> "<prompt>"` and
`--window HH:MM-HH:MM` flags do the same from the command line (`swarm-control --agent discord --every 5m "Check your mentions" --window 09:00-18:00`):
the CLI schedule overrides the one in the definition. One interval and one time window, not a full cron.

---

## The 8 MCP Tools

These are the tools your MCP client (Claude Code…) sees when connected to `swarm-control`.

| Tool | Role |
|---|---|
| `create_agent` | Creates an agent: name, runner, persona, model, MCP servers. Options: `template` (start from a template), `class`, `authMode` (Claude: `auto`, `account` for logged-in account, `token`), `provider` (Hermes: explicit inference provider), `resident:true` (starts it immediately), `executable:true` (compiles its dedicated binary, see [3. One Agent = One Executable](#3-one-agent--one-executable)), `unit:true` (systemd service, Linux), `cloneFrom` (Hermes: reuses a profile's keys). |
| `run_agent` | Runs an agent. With `agentName`: resumes its conversation. Without: **ephemeral** single-turn agent — `archetype` (`coder`, `explorer`, `verifier`…) gives it its template's ready-made persona, and `verify:true` has the `verifier` archetype review the result (restricted permissions for `explorer` and `verifier`). `background:true` returns immediately with a `runId`. `tasks:[…]` runs **up to 10 agents in parallel**, mixed runners (`waitAll:false`: returns on first success). |
| `run_control` | Monitor a run: `status`, `stream` (live output), `wait`, `kill`, `list`. |
| `agent_resident` | Resident lifecycle: `start` (starts it), `stop` (stops it), `list` (running residents with their URLs). |
| `list_agents` | All agents, their class (logo), session, active run, URL if resident; `details:true` adds model, MCP servers, and prompt size. `templates:true` lists templates instead: the 12 built-in ones and those in `<workspace>/templates/` (`create_agent {template}` instantiates them; `swarm-control templates` does the same in CLI). |
| `agent_config` | `get`: an agent's files, **secrets masked** (including `auth.json` for Hermes). `set`: updates model, `provider` (Hermes), class, MCP servers, env vars, prompt. |
| `delete_agent` | Deletes the agent, its session, and its dedicated executable (refused if currently running). For `autoclaw`: deletes the agent, **preserves the AutoClaw profile folder** (account and data; `autoclaw_profile {purge}` deletes it explicitly). |
| `autoclaw_profile` | AutoClaw harness: `list` (profiles, accounts, instances, models), `inspect`, `launch`/`stop` (a profile's window), `adopt` (creates the agent linked to the profile), `purge` (deletes the profile folder — refused if the agent exists or window is running), `models` (model catalog from accounts), `doctor`. |

Every tool publishes a JSON Schema: invalid arguments are rejected with the list of issues.

---

## Agents & Residents

A **resident** agent stays alive: it runs its own lightweight MCP server (`swarm-<agent>`), maintains a **queue**,
and processes requests one by one, always in the same conversation.

```text
agent_resident(action:"start", name:"alice")
→ {"agent":"alice","url":"http://127.0.0.1:23082/mcp", …}
```

Its server exposes: `ask` (send a message), `status`, `stop`, plus `history`, `logs`, `config`, and `session`
to inspect it, `reload` to re-read its `.env`, and `memory_store` / `memory_search` / `memory_forget` for its memory (see "Native Memory").

Good to know:

- **An agent is only running in one place at a time**, even across multiple `swarm-control` instances: a second `agent_resident(start)` is refused and reports where it is already running.
- Calling `run_agent` on a resident agent **automatically forwards** the request to where it is running.
- Agents can **call each other** (`ask`); loops (A → B → A) are detected and rejected.
- Multiple servers on the same machine? Each takes a number (`swarm-control-1`, `-2`…, or `--instance N`).

Detailed guide: [docs/RESIDENT-AGENTS.md](docs/RESIDENT-AGENTS.md).

<div align="center">
  <br />
  <img src="https://raw.githubusercontent.com/DeamonDev888/swarm-control/main/assets/pixel/swarm-live-strip.svg" alt="swarm-control — swarm agents: coordinator, coder, explorer, browser, monitor, verifier" width="540" />
  <br /><br />
  <img src="https://raw.githubusercontent.com/DeamonDev888/swarm-control/main/assets/pixel/swarm-persistent-bridges.svg" alt="swarm-control — persistent agents: Discord, WhatsApp, X, Google, Trading, and Custom" width="540" />
  <br />
</div>

### AutoClaw Agents (`autoclaw` runner)

The `autoclaw` runner drives [AutoClaw](https://z.ai) — the multi-profile desktop application (one profile =
one folder = one Z.AI / BigModel account). One swarm-control **agent** = one AutoClaw **profile**:

```text
create_agent(name:"account9", runner:"autoclaw", model:"GLM-5.3-Flash")    ← dedicated profile + isolated engine
run_agent(runner:"autoclaw", agentName:"account9", prompt:"…")             ← headless turn (zcode engine)
autoclaw_profile(action:"launch", profile:"account9")                      ← opens the profile's window
```

- **Two lives per profile**: the window (desktop app, its account) and the headless turn (embedded `zcode.cjs`
  engine, launched in Node mode with its own data folder and its own login —
  `swarm-control auth login --runner autoclaw --agent <name>`). Desktop app tokens are never
  extracted: swarm-control only reads `account-profile.json` and `remote-snapshot.json`.
- `autoclaw profiles` / `autoclaw_profile {action:"list"}` list profiles, accounts, instances, and
  the model catalog (`GLM-5.3-Flash`, `GLM-5.4`…); `adopt` creates an agent for an existing profile,
  `purge` explicitly removes a profile folder (refused if the agent exists or the window is open).
- `delete_agent` preserves the profile folder; `stop [--force]` closes a profile's window.

Full guide: [docs/AUTOCLAW.md](docs/AUTOCLAW.md).

### Native Memory

A resident agent keeps **memories** outside its conversation — preferences, decisions,
lessons — that it writes and retrieves itself by keywords. Nothing to install, no database:
when the agent is resident, these tools are exposed to it as the `memory` MCP server in its configuration.

| Tool | Role |
|---|---|
| `memory_store` | Stores a fact (short text, optional keywords) and returns its id. |
| `memory_search` | Searches by keywords (case- and accent-insensitive), most relevant first: matched terms + recency. |
| `memory_forget` | Deletes a memory by its id. |

- One memory per JSON line in `<workspace>/bridge/memory/<runner>-<agent>.jsonl` (e.g. `claude-discord.jsonl`); the file has a size cap beyond which it is compacted.
- `memory_search {scope:"swarm"}` reads, read-only, the memory of other agents in the same workspace.
- Any text or keyword containing a key or token is refused on write: no secret is ever memorized.
- Memory does not replace the session: the session keeps the conversation (resumed by the runner), memory keeps facts.

---

## Configuration

Everything is optional. Variables can also be placed in a `.env` file in the workspace.

| Variable | Role |
|---|---|
| `SWARM_WORKSPACE` | working directory (otherwise `--workspace`, otherwise `~/.swarm-control`) |
| `SWARM_TIMEOUT_MS` | maximum run duration (default: 15 min) |
| `SWARM_TOKEN` | token required by MCP servers (`Authorization: Bearer …`) — **mandatory** when listening on non-local interfaces |
| `SWARM_DEBUG=1` | verbose logging, same as `--debug` |
| `SWARM_CLAUDE_PERMISSIONS` | permissions passed to Claude (default `--dangerously-skip-permissions`) |
| `CLAUDE_BIN`, `HERMES_BIN`, `AGY_BIN`, `AUTOCLAW_BIN`, `OPENCODE_BIN`, `GROKBOT_BIN` | runner paths if not in `PATH` (AutoClaw default: `%LOCALAPPDATA%\\Programs\\AutoClaw2\\AutoClaw2.exe`) |
| `HERMES_HOME` | Hermes profiles directory |
| `SWARM_EXTERNAL_ENV_PATH` | external `.env` file loaded in addition to workspace `.env` files |
| `SWARM_HISTORY_MAX` | agent log size before rotation, in bytes (otherwise internal default, 5 MiB) |
| `SWARM_ALLOW_PUBLISH=1` | lifts the publish safeguard on `x` and `google` agents; unset = draft only |
| `SWARM_ANTIGRAVITY_PERMISSIONS` | permissions passed to the Antigravity runner (default `--dangerously-skip-permissions`) |
| `SWARM_AGENT_PORT` | forced port for a resident agent server (`0` = ephemeral port; mainly for the test harness) |
| `SWARM_AGENT_PATH` | local path to the `swarm-control` crate to compile an agent with unpublished changes (dev, CI; otherwise published version) |
| `SWARM_SKIP_AGENT_BUILD=1` | skips building an agent's dedicated binary (tests, CI without Rust) |
| `AUTOCLAW_ENGINE` | path to the `zcode.cjs` engine (default: `<AutoClaw binary>\\resources\\vendor\\zcode\\zcode.cjs`) |
| `AUTOCLAW_PROFILES_ROOT` | root directory for AutoClaw profiles (default: `~/AutoClaw-profils`) |
| `AUTOCLAW_TURN_TIMEOUT_SECS` | maximum duration of an autoclaw headless turn (default 1800 s) |
| `ARENA_BIN` | path to the `arena` binary (otherwise `/opt/agent-arena/bin/arena` on Linux, then `PATH`) |
| `ARENA_CONFIG`, `ARENA_ENV_FILE` | AgentArena `arena.toml` and env file, forwarded to `arena swarm …` |
| `ARENA_TURN_TIMEOUT_SECS` | maximum duration of an arena agent turn (default 900 s) |
| `SWARM_ARENA_AUTOHOST=0` | do not auto-host `arena` agents as residents on instance startup |
| `SWARM_AGENT_NAME`, `SWARM_RUNNER` | set by swarm-control for the runner process (internal, do not set manually) |

Model aliases: `<workspace>/model-aliases.json` → `{"fast": "claude-haiku-5-5"}`.

> **OverMind is no longer supported**: use only the `SWARM_*` variables above and a swarm-control workspace.

### Security — Please Read

- By default, the server listens **locally only** (`127.0.0.1`): nobody else can connect.
- Agents run **without permission prompts** (`--dangerously-skip-permissions`): they can read, write, and execute inside their directory. Assign tasks accordingly.
- To listen on the network (`--host 0.0.0.0`), `SWARM_TOKEN` is **required**: startup is refused without it.
- No secret is written to files passed to Claude; tokens are passed through the environment.

---

## Troubleshooting

<details>
<summary><b>"swarm-control" is not recognized / command not found</b></summary>

Open a **new** terminal (`PATH` is only read on startup) and verify that the folder containing `swarm-control` (e.g. `~/.cargo/bin` or `~/.local/bin`) is in your `PATH`.
</details>

<details>
<summary><b>Windows shows "Windows protected your PC" (SmartScreen) or Defender blocks the binary</b></summary>

`swarm-control.exe` embeds its `VERSIONINFO` resources, icon, and Windows manifest, but community builds not signed with an Authenticode certificate can trigger SmartScreen or a Defender heuristic (`!ml`).
Click **More info → Run anyway** (or install via `cargo install swarm-control`), and if Defender quarantines the file: **Windows Security → Virus & threat protection → Protection history → Allow**.
</details>

<details>
<summary><b>macOS refuses to open the file</b></summary>

If you downloaded it via a browser: `xattr -d com.apple.quarantine ./swarm-control` (or install via `cargo install swarm-control` / `cargo binstall swarm-control`).
</details>

<details>
<summary><b>doctor says <code>claude</code> / <code>hermes</code> / <code>agy</code> / <code>autoclaw</code> / <code>opencode</code> / <code>grokbot</code> is not found</b></summary>

The runner is not installed, or not in `PATH`. Install it, or set its path via:
`CLAUDE_BIN`, `HERMES_BIN`, `AGY_BIN`, `AUTOCLAW_BIN`, `OPENCODE_BIN`, `GROKBOT_BIN`.
</details>

<details>
<summary><b>A brand-new Hermes agent doesn't respond (key error)</b></summary>

Connect a provider globally (`swarm-control hermes login <provider>` or `swarm-control auth login --runner hermes --provider <provider>`, shared across profiles) or directly inside the profile (`swarm-control hermes --agent <name> auth add <provider>`). You can also create the agent with `cloneFrom:"<working profile>"` to copy its config, `.env`, and skills.
</details>

<details>
<summary><b><code>AGENT_BUSY</code> error</b></summary>

The agent is already working (two simultaneous responses would corrupt its conversation).
Wait for it to finish, or stop the run: `run_control(action:"kill", …)`. Resident agents queue incoming
requests automatically.
</details>

<details>
<summary><b>Port already in use</b></summary>

`swarm-control` automatically tries ports 23080 through 23099. To pick one explicitly: `swarm-control --port 24000`.
</details>

Still stuck? `swarm-control --debug …` logs everything happening, and `swarm-control doctor` summarizes the setup.

---

## Going Further

<details>
<summary><b>How an agent keeps its memory</b></summary>

1. **Its definition is on disk**: a prompt (persona) and a config, inside `<workspace>/agents/<name>/` (Hermes: its native profiles).
2. **Its session is resumed**: the session ID is stored in `bridge/state/<runner>-<agent>.json` (30 days) and passed back to the runner (`--resume`) on each turn. If the session is gone, the agent starts fresh, once.
3. **One run at a time per agent**, even across multiple servers: an on-disk lease (`bridge/owners/`) prevents parallel responses (`AGENT_BUSY`).
4. **Failover**: fallback Claude tokens on 401 / 429 / 5xx.
5. **History**: every turn is logged in `bridge/history/` (rotating JSONL files).
</details>

<details>
<summary><b>Using swarm-control as a Rust library</b></summary>

```toml
[dependencies]
swarm-control = { version = "0.7", default-features = false }   # without the terminal UI
```

```rust
fn main() -> std::process::ExitCode {
    swarm_control::serve_agent("discord")   // a dedicated binary for the "discord" agent
}
```

Documentation: [docs.rs/swarm-control](https://docs.rs/swarm-control).
</details>

### Lightweight (measured)

Memory and task figures measured with 0.3.0 on Windows 11, memory = process *working set* (details in [docs/BENCHMARKS.md](docs/BENCHMARKS.md)):

| | |
|---|---|
| Published binary (0.7.20) | **≈ 5.2 MiB** on Windows, **≈ 4.1 MiB** on Linux |
| Idle memory | **≈ 6.6 MiB**, 5 threads |
| 24 idle resident agents | **≈ 6.4 MiB** total (≈ 8.7 MiB active, 0 leaks after stop) |
| 10 parallel tasks | **10/10** succeeded in ≈ 3 s · clean `kill` (**0** orphan processes) |
| Direct dependencies | [`litemcp`](https://crates.io/crates/litemcp), `serde`, `serde_json` (+ `ratatui` for TUI, `winsafe` on Windows or `rustix` on Unix for process state) — no async runtime |

### Built on LiteMCP

The MCP server, argument validation (JSON Schema), and resident agent discovery come from
[**LiteMCP**](https://github.com/DeamonDev888/litemcp) ([crates.io](https://crates.io/crates/litemcp) · [docs.rs](https://docs.rs/litemcp)),
a lightweight synchronous Rust MCP library (Streamable HTTP, `2026-07-28` spec). Its latency is benchmarked in its own repository.

## Contributing

```bash
cargo xtask verify          # encoding · fmt · clippy · tests · doc · package · cargo-deny
cargo test                  # unit and end-to-end tests
```

Code organization: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) · Publishing a release: [docs/RELEASE.md](docs/RELEASE.md) · Changelog: [CHANGELOG.md](CHANGELOG.md).

## License

MIT or Apache-2.0, at your option.

<div align="center">
  <br />
  <img src="https://raw.githubusercontent.com/DeamonDev888/swarm-control/main/assets/pixel/hornet-pixel-logo.svg" alt="swarm-control logo: animated cybernetic hornet" width="128" />
</div>
