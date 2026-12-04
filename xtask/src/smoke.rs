//! Smoke release automatisé (44 contrôles) :
//!   1. lance une instance `--headless --port 0` (`SWARM_SKIP_AGENT_BUILD=1`) ;
//!   2. crée les 12 modèles intégrés, vérifie `list_agents {details:true}`, exécute 12 tours
//!      `run_agent` puis un lot parallèle de 10 tâches ;
//!   3. compile réellement 2 agents persistants (`discord` et `whatsapp`) ;
//!   4. vérifie chaque binaire compilé (`--version`, `ask`, et `--headless --port 0 --bridge 0`
//!      avec `/health`, `/status`, `/send`, `/reset`).

use crate::util::{
    ChildGuard, EXE_EXT, TempDir, extract_local_url, http_request, mcp_call, repo_root, run_output,
    run_status, step, wait_banner,
};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::env;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

const EXPECTED: usize = 44;

const TEMPLATES: &[&str] = &[
    "discord",
    "whatsapp",
    "x",
    "google",
    "trading",
    "custom",
    "coordinator",
    "coder",
    "explorer",
    "browser",
    "monitor",
    "verifier",
];

fn usage() {
    println!(
        "Usage : cargo xtask smoke [--no-build] [-h|--help]\n  \
         --no-build   réutilise les binaires release déjà compilés (échec s'ils manquent)\n  \
         -h, --help   affiche cette aide"
    );
}

pub fn run(args: &[String]) -> Result<(), String> {
    let mut no_build = false;
    for arg in args {
        match arg.as_str() {
            "--no-build" => no_build = true,
            "-h" | "--help" => {
                usage();
                return Ok(());
            }
            other => {
                usage();
                return Err(format!("option inconnue : {other}"));
            }
        }
    }

    let root_repo = repo_root();
    let target_dir = env::var("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| root_repo.join("target"));
    let exe = target_dir.join("release").join(format!("swarm-control{EXE_EXT}"));
    let fake_cli = target_dir.join("release").join("examples").join(format!("fake_cli{EXE_EXT}"));

    if !exe.is_file() || !fake_cli.is_file() {
        if no_build {
            return Err(format!(
                "binaire release absent ({} ou {}) avec --no-build",
                exe.display(),
                fake_cli.display()
            ));
        }
        step("compilation release (swarm-control + fake_cli)");
        run_status(
            Command::new("cargo")
                .args([
                    "build",
                    "--release",
                    "--locked",
                    "--bin",
                    "swarm-control",
                    "--example",
                    "fake_cli",
                ])
                .current_dir(&root_repo),
            "cargo build --release",
        )?;
    }

    if !exe.is_file() {
        return Err(format!("exécutable introuvable : {}", exe.display()));
    }
    if !fake_cli.is_file() {
        return Err(format!("faux CLI introuvable : {}", fake_cli.display()));
    }
    let fake_cli_abs = fs::canonicalize(&fake_cli).unwrap_or(fake_cli);

    let tmp = TempDir::new("swarm-smoke")?;
    let ws = tmp.path().join("ws");
    let hermes_home = tmp.path().join("hermes");
    fs::create_dir_all(&ws).map_err(|e| format!("création ws : {e}"))?;
    fs::create_dir_all(hermes_home.join("profiles"))
        .map_err(|e| format!("création hermes/profiles : {e}"))?;

    let mut pass_count = 0usize;
    let mut pass = |msg: &str| {
        pass_count += 1;
        eprintln!("  [OK {pass_count:2}/{EXPECTED:2}] {msg}");
    };

    let apply_env = |cmd: &mut Command| {
        cmd.env("HERMES_HOME", &hermes_home)
            .env("TEMP", tmp.path())
            .env("TMP", tmp.path())
            .env("TMPDIR", tmp.path())
            .env("HOME", tmp.path())
            .env("USERPROFILE", tmp.path())
            .env("SWARM_AGENT_PORT", "0")
            .env("SWARM_AGENT_PATH", &root_repo)
            .env("CLAUDE_BIN", &fake_cli_abs)
            .env("HERMES_BIN", &fake_cli_abs)
            .env("AGY_BIN", &fake_cli_abs)
            .env("ANTHROPIC_AUTH_TOKEN", "smoke-dummy-token")
            .env("DISCORD_BOT_TOKEN", "smoke-dummy-discord-token")
            .env("X_API_TOKEN", "smoke-dummy-x-token")
            .env("GOOGLE_CLIENT_ID", "smoke-dummy-google-id")
            .env("GOOGLE_CLIENT_SECRET", "smoke-dummy-google-secret")
            .env_remove("SWARM_WORKSPACE")
            .env_remove("OVERMIND_WORKSPACE")
            .env_remove("SWARM_SKIP_AGENT_BUILD")
            .env_remove("SWARM_API_TOKEN");
    };

    // 1. Démarrage instance headless
    step("1. démarrage d'une instance headless (SWARM_SKIP_AGENT_BUILD=1)");
    let log1 = tmp.path().join("instance1.log");
    let log1_file = File::create(&log1).map_err(|e| format!("création log instance1 : {e}"))?;
    let mut cmd1 = Command::new(&exe);
    cmd1.args(["--headless", "--workspace"])
        .arg(&ws)
        .args(["--port", "0"])
        .stdout(Stdio::null())
        .stderr(Stdio::from(log1_file));
    apply_env(&mut cmd1);
    cmd1.env("SWARM_SKIP_AGENT_BUILD", "1");

    let mut inst1 =
        ChildGuard::new(cmd1.spawn().map_err(|e| format!("démarrage instance1 : {e}"))?);
    let banner1 =
        wait_banner(&mut inst1, &log1, "MCP sur http://127.0.0.1:", Duration::from_secs(15))?;
    let mcp_url = extract_local_url(&banner1, "MCP sur ")
        .ok_or_else(|| "URL MCP introuvable dans la bannière".to_string())?;
    pass(&format!("instance headless prête ({mcp_url})"));

    // 2. 12 modèles, list_agents, 12 tours, lot parallèle de 10
    step("2. création des 12 modèles intégrés, list_agents, 12 tours et lot parallèle de 10");
    for &tpl in TEMPLATES {
        let out = mcp_call(&mcp_url, "create_agent", &json!({ "name": tpl, "template": tpl }))?;
        let created = out.get("created").and_then(Value::as_str);
        let tpl_name = out.get("template").and_then(|t| t.get("name")).and_then(Value::as_str);
        if created != Some(tpl) || tpl_name != Some(tpl) {
            return Err(format!("vérification create_agent échouée pour {tpl} : {out}"));
        }
        pass(&format!("create_agent modèle '{tpl}'"));
    }

    let listed = mcp_call(&mcp_url, "list_agents", &json!({ "details": true }))?;
    let count = listed.get("count").and_then(Value::as_u64);
    let agents = listed
        .get("agents")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("agents manquants dans list_agents : {listed}"))?;
    let names: BTreeSet<&str> =
        agents.iter().filter_map(|a| a.get("name").and_then(Value::as_str)).collect();
    let expected_names: BTreeSet<&str> = TEMPLATES.iter().copied().collect();
    if count != Some(12) || names != expected_names {
        return Err(format!("list_agents inattendu : count={count:?}, names={names:?}"));
    }
    for a in agents {
        if a.get("model").is_none() || a.get("promptBytes").is_none() {
            return Err(format!("details manquants dans list_agents : {a}"));
        }
    }
    pass("list_agents {details:true} retourne les 12 agents");

    for &tpl in TEMPLATES {
        let out = mcp_call(
            &mcp_url,
            "run_agent",
            &json!({
                "runner": "claude",
                "agentName": tpl,
                "prompt": format!("smoke-{tpl}"),
            }),
        )?;
        let res = out.get("result").and_then(Value::as_str).unwrap_or("");
        if !res.contains(&format!("echo:smoke-{tpl}")) {
            return Err(format!("résultat inattendu pour run_agent {tpl} : {out}"));
        }
        pass(&format!("tour run_agent sur '{tpl}'"));
    }

    let tasks: Vec<Value> = TEMPLATES[..10]
        .iter()
        .map(|&name| {
            json!({
                "runner": "claude",
                "agentName": name,
                "prompt": format!("lot-{name}"),
                "taskId": format!("t-{name}"),
            })
        })
        .collect();
    let batch_out = mcp_call(&mcp_url, "run_agent", &json!({ "tasks": tasks }))?;
    let total = batch_out.get("total").and_then(Value::as_u64);
    let failed = batch_out.get("failed").and_then(Value::as_u64);
    let results = batch_out
        .get("results")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("results manquants dans lot parallèle : {batch_out}"))?;
    if total != Some(10) || failed != Some(0) || results.len() != 10 {
        return Err(format!("lot parallèle invalide : {batch_out}"));
    }
    for r in results {
        let has_err = r.get("error").is_some_and(|e| !e.is_null());
        let res = r.get("result").and_then(Value::as_str).unwrap_or("");
        if has_err || !res.contains("echo:lot-") {
            return Err(format!("tâche parallèle invalide : {r}"));
        }
    }
    pass("lot parallèle de 10 tâches : 10 / 10 succès");

    inst1.stop();
    pass("arrêt propre de l'instance 1");

    // 3. Compilation réelle de deux agents persistants
    step("3. compilation réelle de deux agents persistants (discord et whatsapp)");
    build_agent(&exe, &ws, "discord", &apply_env)?;
    let bin_discord = ws.join("bin").join(format!("discord{EXE_EXT}"));
    if !bin_discord.is_file() {
        return Err(format!("binaire compilé absent : {}", bin_discord.display()));
    }
    if !ws.join("build").join("target").is_dir() {
        return Err("dossier de cible partagée absent".to_string());
    }
    pass(&format!(
        "compilation réelle de discord -> {} (cible partagée créée)",
        bin_discord.display()
    ));

    build_agent(&exe, &ws, "whatsapp", &apply_env)?;
    let bin_whatsapp = ws.join("bin").join(format!("whatsapp{EXE_EXT}"));
    if !bin_whatsapp.is_file() {
        return Err(format!("binaire compilé absent : {}", bin_whatsapp.display()));
    }
    pass(&format!("compilation réelle de whatsapp -> {}", bin_whatsapp.display()));

    // 4. Vérification directe des binaires compilés
    step("4. vérification directe des binaires compilés (CLI + pont HTTP)");
    let ver_line = run_output(Command::new(&exe).arg("--version"), "swarm-control --version")?;
    let expected_version = ver_line
        .split_whitespace()
        .nth(1)
        .ok_or_else(|| format!("version illisible : {ver_line}"))?
        .to_string();

    for agent in ["discord", "whatsapp"] {
        let bin = ws.join("bin").join(format!("{agent}{EXE_EXT}"));

        let ver_out = run_output(Command::new(&bin).arg("--version"), "--version")?;
        let ver_out = ver_out.trim();
        if !ver_out.contains(agent) || !ver_out.contains(&expected_version) {
            return Err(format!(
                "{agent} --version invalide : '{ver_out}' (attendu {agent} + {expected_version})"
            ));
        }
        pass(&format!("{agent} --version ({ver_out})"));

        let mut ask_cmd = Command::new(&bin);
        ask_cmd.args(["ask", "--workspace"]).arg(&ws).arg("ping smoke");
        apply_env(&mut ask_cmd);
        let ask_out = run_output(&mut ask_cmd, "agent ask")?;
        if !ask_out.contains("echo:ping smoke") {
            return Err(format!("{agent} ask sortie inattendue : {ask_out}"));
        }
        pass(&format!("{agent} ask --workspace ... \"ping smoke\""));

        let agent_log = tmp.path().join(format!("agent-{agent}.log"));
        let agent_log_file =
            File::create(&agent_log).map_err(|e| format!("création log agent-{agent} : {e}"))?;
        let mut srv_cmd = Command::new(&bin);
        srv_cmd
            .arg("--workspace")
            .arg(&ws)
            .args(["--headless", "--port", "0", "--bridge", "0"])
            .stdout(Stdio::null())
            .stderr(Stdio::from(agent_log_file));
        apply_env(&mut srv_cmd);

        let mut guard =
            ChildGuard::new(srv_cmd.spawn().map_err(|e| format!("démarrage agent {agent} : {e}"))?);
        let banner = wait_banner(
            &mut guard,
            &agent_log,
            "pont HTTP sur http://127.0.0.1:",
            Duration::from_secs(15),
        )?;
        let bridge_url = extract_local_url(&banner, "pont HTTP sur ")
            .ok_or_else(|| format!("URL pont introuvable pour {agent}"))?;
        pass(&format!("{agent} --headless --port 0 --bridge 0 ({bridge_url})"));

        let (code, body) = http_request(
            "GET",
            &format!("{bridge_url}/health"),
            &[],
            None,
            Duration::from_secs(15),
        )?;
        let doc: Value = serde_json::from_str(&body)
            .map_err(|e| format!("{agent} /health JSON invalide ({e}) : {body}"))?;
        if code != 200
            || doc.get("status").and_then(Value::as_str) != Some("ok")
            || doc.get("agent").and_then(Value::as_str) != Some(agent)
        {
            return Err(format!("{agent} GET /health échoué : code={code} body={body}"));
        }
        pass(&format!("{agent} GET /health -> 200"));

        let (code, body) = http_request(
            "GET",
            &format!("{bridge_url}/status"),
            &[],
            None,
            Duration::from_secs(15),
        )?;
        let doc: Value = serde_json::from_str(&body)
            .map_err(|e| format!("{agent} /status JSON invalide ({e}) : {body}"))?;
        if code != 200 || doc.get("agent").and_then(Value::as_str) != Some(agent) {
            return Err(format!("{agent} GET /status échoué : code={code} body={body}"));
        }
        pass(&format!("{agent} GET /status -> 200"));

        let send_body =
            r#"{"message":"ping pont smoke","userId":"42","username":"smoke","channelId":"100"}"#;
        let (code, body) = http_request(
            "POST",
            &format!("{bridge_url}/send"),
            &[("Content-Type", "application/json")],
            Some(send_body),
            Duration::from_secs(30),
        )?;
        let doc: Value = serde_json::from_str(&body)
            .map_err(|e| format!("{agent} /send JSON invalide ({e}) : {body}"))?;
        let res = doc.get("result").and_then(Value::as_str).unwrap_or("");
        if code != 200 || !res.contains("echo:") || !res.contains("ping pont smoke") {
            return Err(format!("{agent} POST /send échoué : code={code} body={body}"));
        }
        pass(&format!("{agent} POST /send -> 200"));

        let (code, body) = http_request(
            "POST",
            &format!("{bridge_url}/reset"),
            &[],
            None,
            Duration::from_secs(15),
        )?;
        let doc: Value = serde_json::from_str(&body)
            .map_err(|e| format!("{agent} /reset JSON invalide ({e}) : {body}"))?;
        if code != 200
            || doc.get("ok").and_then(Value::as_bool) != Some(true)
            || doc.get("agent").and_then(Value::as_str) != Some(agent)
            || doc.get("hadSession").and_then(Value::as_bool) != Some(true)
        {
            return Err(format!("{agent} POST /reset échoué : code={code} body={body}"));
        }
        pass(&format!("{agent} POST /reset -> 200"));

        guard.stop();
    }

    if pass_count != EXPECTED {
        return Err(format!("compteur inattendu : {pass_count} / {EXPECTED}"));
    }
    println!("\nsmoke : {pass_count} / {EXPECTED} contrôles OK");
    Ok(())
}

fn build_agent(
    exe: &Path,
    ws: &Path,
    agent: &str,
    apply_env: &impl Fn(&mut Command),
) -> Result<(), String> {
    let mut cmd = Command::new(exe);
    cmd.arg("--workspace").arg(ws).args(["build", agent]);
    apply_env(&mut cmd);
    let out = cmd.output().map_err(|e| format!("compilation de {agent} : {e}"))?;
    if !out.status.success() {
        eprintln!("{}", String::from_utf8_lossy(&out.stdout));
        eprintln!("{}", String::from_utf8_lossy(&out.stderr));
        return Err(format!("compilation réelle de {agent} échouée"));
    }
    Ok(())
}
