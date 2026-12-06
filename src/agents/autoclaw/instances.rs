//! Instances AutoClaw vivantes : un processus principal (fenêtre) par profil.
//!
//! Le dossier de données d'une instance n'apparaît pas sur la ligne de commande de son
//! processus principal, mais Chromium le recopie (`--user-data-dir="…"`) sur celle de ses
//! enfants (renderer, GPU, utilitaires) : un enfant désigne donc son profil, et son parent
//! est le processus principal de l'instance. Sans API système ni `unsafe` : Windows passe
//! par `Get-CimInstance Win32_Process` (PowerShell), Unix par `ps`.

use crate::process;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Une instance AutoClaw en cours d'exécution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Instance {
    /// PID du processus principal (celui qui porte le verrou d'instance unique).
    pub pid: u32,
    /// Dossier de données de l'instance (`ZWORK_USER_DATA` au lancement).
    pub profile_dir: PathBuf,
}

/// Toutes les instances vivantes (une par dossier de données).
pub fn scan() -> Vec<Instance> {
    #[cfg(windows)]
    let text = {
        let bin = crate::binaries::autoclaw_binary();
        let exe = bin
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "AutoClaw2.exe".into());
        windows_listing(&exe)
    };
    #[cfg(not(windows))]
    let text = unix_listing();
    parse_listing(&text)
}

/// Relevé des instances dont le dossier de données est `profile_dir` (au plus une).
pub fn of_profile(profile_dir: &std::path::Path) -> Option<Instance> {
    scan().into_iter().find(|i| super::profile::same_path(&i.profile_dir, profile_dir))
}

#[cfg(windows)]
fn windows_listing(exe: &str) -> String {
    if exe.is_empty() || exe.contains(['\0', '\r', '\n']) {
        return String::new();
    }
    let script = "Get-CimInstance Win32_Process | \
        Where-Object { $_.Name -eq $env:AUTOCLAW_TARGET_EXE } | \
        Select-Object ProcessId,ParentProcessId,CommandLine | ConvertTo-Json -Compress";
    let out = process::command(Path::new("powershell"))
        .env("AUTOCLAW_TARGET_EXE", exe)
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .output();
    match out {
        Ok(o) => String::from_utf8_lossy(&o.stdout).into_owned(),
        Err(_) => String::new(),
    }
}

#[cfg(not(windows))]
fn unix_listing() -> String {
    let out = process::command(Path::new("ps")).args(["-axo", "pid=,ppid=,command="]).output();
    match out {
        Ok(o) => String::from_utf8_lossy(&o.stdout).into_owned(),
        Err(_) => String::new(),
    }
}

/// `--user-data-dir="C:\dossier"` (ou sans guillemets) → `C:\dossier`.
pub fn user_data_dir(command_line: &str) -> Option<String> {
    let rest = command_line.split("--user-data-dir=").nth(1)?;
    if let Some(quoted) = rest.strip_prefix('"') {
        return Some(quoted.split('"').next()?.to_string());
    }
    Some(rest.split_whitespace().next()?.to_string())
}

/// Lit un relevé : JSON (`ConvertTo-Json -Compress`, objet ou tableau) sous Windows,
/// lignes `PID PPID COMMANDE` (`ps`) sous Unix. Les deux formes sont reconnues ici, les
/// tests aussi bien sous Windows que ailleurs.
pub fn parse_listing(text: &str) -> Vec<Instance> {
    let trimmed = text.trim();
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        return parse_windows_json(trimmed);
    }
    parse_ps(text)
}

fn parse_windows_json(text: &str) -> Vec<Instance> {
    let Ok(doc) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    let rows: Vec<&Value> = match &doc {
        Value::Array(items) => items.iter().collect(),
        Value::Object(_) => vec![&doc],
        _ => return Vec::new(),
    };
    dedup(rows.into_iter().filter_map(|row| {
        let command = row.get("CommandLine")?.as_str()?;
        let dir = user_data_dir(command)?;
        Some(Instance {
            pid: row.get("ParentProcessId")?.as_u64()? as u32,
            profile_dir: PathBuf::from(dir),
        })
    }))
}

fn parse_ps(text: &str) -> Vec<Instance> {
    dedup(text.lines().filter_map(|line| {
        let mut it = line.split_whitespace();
        let _pid = it.next()?.parse::<u32>().ok()?;
        let ppid = it.next()?.parse::<u32>().ok()?;
        let dir = user_data_dir(line)?;
        Some(Instance { pid: ppid, profile_dir: PathBuf::from(dir) })
    }))
}

/// Un seul relevé par dossier de données (les enfants sont nombreux).
fn dedup(instances: impl Iterator<Item = Instance>) -> Vec<Instance> {
    let mut out: Vec<Instance> = Vec::new();
    for instance in instances {
        if !out.iter().any(|i| super::profile::same_path(&i.profile_dir, &instance.profile_dir)) {
            out.push(instance);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{parse_listing, user_data_dir};
    use std::path::PathBuf;

    #[test]
    fn le_dossier_de_donnees_est_extrait_avec_ou_sans_guillemets() {
        assert_eq!(
            user_data_dir(
                r#"AutoClaw2.exe --type=renderer --user-data-dir="C:\Users\u\AutoClaw-profils\compte3" --x"#
            ),
            Some(r"C:\Users\u\AutoClaw-profils\compte3".to_string())
        );
        assert_eq!(
            user_data_dir("AutoClaw2 --type=gpu-process --user-data-dir=/home/u/p --lang"),
            Some("/home/u/p".to_string())
        );
        assert_eq!(user_data_dir("AutoClaw2.exe --type=renderer"), None);
        assert_eq!(user_data_dir("--user-data-dir="), None);
    }

    #[test]
    fn un_releve_json_rend_le_parent_comme_processus_principal() {
        let json = r#"[
            {"ProcessId":5988,"ParentProcessId":10236,"CommandLine":"\"C:\\P\\AutoClaw2.exe\" --type=gpu-process --user-data-dir=\"C:\\U\\compte37\""},
            {"ProcessId":7352,"ParentProcessId":10236,"CommandLine":"\"C:\\P\\AutoClaw2.exe\" --type=renderer --user-data-dir=\"C:\\U\\compte37\""},
            {"ProcessId":10236,"ParentProcessId":3264,"CommandLine":"\"C:\\P\\AutoClaw2.exe\""},
            {"ProcessId":2020,"ParentProcessId":20824,"CommandLine":"\"C:\\P\\AutoClaw2.exe\" --type=renderer --user-data-dir=\"C:\\U\\Roaming\\AutoClaw-oversea-official\""}
        ]"#;
        let list = parse_listing(json);
        assert_eq!(list.len(), 2, "les enfants d'un même profil ne comptent qu'une fois");
        assert_eq!(list[0].pid, 10236);
        assert_eq!(list[0].profile_dir, PathBuf::from(r"C:\U\compte37"));
        assert_eq!(list[1].pid, 20824);
        // Un seul résultat : `ConvertTo-Json` rend un objet, pas un tableau.
        let one = r#"{"ProcessId":7,"ParentProcessId":9,"CommandLine":"x --user-data-dir=\"/p\""}"#;
        assert_eq!(parse_listing(one)[0].pid, 9);
        assert!(parse_listing("").is_empty());
        assert!(parse_listing("[]").is_empty());
        assert!(parse_listing("{ cassé").is_empty());
    }

    #[test]
    fn un_releve_ps_est_lu_colonne_par_colonne() {
        let ps = "  101  100 /Applications/AutoClaw2.app/Contents/MacOS/AutoClaw2\n   102   101 /Applications/AutoClaw2.app/Contents/MacOS/AutoClaw2 --type=renderer --user-data-dir=/Users/u/AutoClaw-profils/compte2\n 9999  1 /bin/ps -axo\n";
        let list = parse_listing(ps);
        assert_eq!(list.len(), 1);
        assert_eq!(
            (list[0].pid, list[0].profile_dir.clone()),
            (101, PathBuf::from("/Users/u/AutoClaw-profils/compte2"))
        );
    }
}
