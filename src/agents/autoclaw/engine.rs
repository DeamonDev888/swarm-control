//! Le moteur d'agent `zcode` embarqué dans AutoClaw, lancé en mode headless.
//!
//! L'application sert de runtime Node : `AutoClaw2.exe zcode.cjs …` avec
//! `ELECTRON_RUN_AS_NODE=1` (aucune fenêtre, aucun verrou d'instance). Chaque agent a son
//! dossier de données (`ZCODE_DATA_BASE_DIR`) et son secret de magasin d'identifiants
//! (`ZCODE_CREDENTIAL_SECRET_FILE`) : identifiants, sessions, mémoire et réglages sont
//! propres à l'agent — rien n'est partagé entre agents, ni avec les fenêtres de l'application.

use crate::{binaries, config, process};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Modes de permission d'un tour headless (`--mode`).
pub const MODES: &[&str] = &["yolo", "build", "edit", "plan", "guarded"];

/// Fournisseurs de connexion du moteur (`zcode login <fournisseur>`).
pub const PROVIDERS: &[&str] = &["zai", "bigmodel"];

/// Au-delà, le prompt passe par un fichier (ligne de commande Windows limitée).
const MAX_INLINE_PROMPT: usize = 6_000;

/// Binaire AutoClaw et script `zcode.cjs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Engine {
    pub binary: PathBuf,
    pub script: PathBuf,
}

pub fn engine() -> Engine {
    let binary = binaries::autoclaw_binary();
    let script = binaries::autoclaw_engine();
    Engine { binary, script }
}

impl Engine {
    pub fn missing(&self) -> Option<String> {
        if !self.binary.is_file() {
            return Some(format!(
                "AutoClaw introuvable ({}) — installe AutoClaw ou définis AUTOCLAW_BIN.",
                self.binary.display()
            ));
        }
        if !self.script.is_file() {
            return Some(format!(
                "moteur zcode.cjs introuvable ({}) — définis AUTOCLAW_ENGINE.",
                self.script.display()
            ));
        }
        None
    }

    /// Commande du moteur (`AutoClaw2 zcode.cjs <args>`) avec l'environnement isolé de
    /// l'agent : dossier de données, secret du magasin, variables du `.env` du workspace.
    pub fn command(&self, args: &[&str], data_dir: &Path, secret: &Path) -> Command {
        let mut cmd = process::command(&self.binary);
        cmd.arg(&self.script).args(args);
        cmd.env("ELECTRON_RUN_AS_NODE", "1")
            .env("ZCODE_DATA_BASE_DIR", data_dir)
            .env("ZCODE_CREDENTIAL_SECRET_FILE", secret)
            .env("ZCODE_ENV", "production");
        for (k, v) in &config::get().dotenv() {
            cmd.env(k, v);
        }
        cmd
    }

    /// Prépare le dossier de données et le secret du magasin d'identifiants (créés s'ils
    /// manquent) et rend le secret. Le secret ne quitte jamais ce dossier.
    pub fn prepare_storage(&self, data_dir: &Path, secret: &Path) -> Result<(), String> {
        std::fs::create_dir_all(data_dir).map_err(|e| format!("{}: {e}", data_dir.display()))?;
        ensure_secret(secret)
    }
}

/// Secret de 64 caractères hexadécimaux, écrit une fois (jamais réécrit : les identifiants
/// chiffrés avec lui deviendraient illisibles).
pub fn ensure_secret(secret: &Path) -> Result<(), String> {
    if secret.is_file() && std::fs::metadata(secret).is_ok_and(|m| m.len() >= 32) {
        return Ok(());
    }
    if let Some(parent) = secret.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    std::fs::write(secret, random_secret()).map_err(|e| format!("{}: {e}", secret.display()))
}

/// 64 hexadécimaux : nanosecondes, PID et deux graines aléatoires du process, mélangés.
fn random_secret() -> String {
    use std::hash::BuildHasher;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    let mut out = String::with_capacity(64);
    let state = std::collections::hash_map::RandomState::new();
    for salt in [0u64, 1, 2, 3] {
        out.push_str(&format!("{:016x}", state.hash_one((nanos, std::process::id(), salt))));
    }
    out
}

/// Arguments d'un tour : `-p <prompt> --cwd <répertoire> --mode <mode> [--resume <session>] --json`.
/// Un prompt long est écrit dans `prompt_dir` et remplacé par une consigne de lecture.
pub fn turn_args(
    prompt: &str,
    cwd: &Path,
    mode: &str,
    resume: Option<&str>,
    prompt_dir: Option<&Path>,
) -> Vec<String> {
    let inline = prompt.trim_end().to_string();
    let text = if inline.len() > MAX_INLINE_PROMPT {
        match prompt_dir.and_then(|dir| write_prompt_file(dir, prompt).ok()) {
            Some(path) => format!(
                "Le prompt complet de cette demande est dans le fichier {} : lis-le en entier, \
                 puis exécute exactement ce qu'il demande.",
                path.display()
            ),
            None => inline,
        }
    } else {
        inline
    };
    let mut args: Vec<String> = vec![
        "-p".into(),
        text,
        "--cwd".into(),
        cwd.display().to_string(),
        "--mode".into(),
        mode.into(),
    ];
    if let Some(session) = resume.filter(|s| !s.is_empty()) {
        args.extend(["--resume".into(), session.to_string()]);
    }
    args.extend(["--json".into(), "--no-color".into()]);
    args
}

fn write_prompt_file(dir: &Path, prompt: &str) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let stamp = crate::store::now_ms();
    let path = dir.join(format!("prompt-{stamp}-{}.md", std::process::id()));
    std::fs::write(&path, prompt).map_err(|e| e.to_string())?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::{Engine, ensure_secret, random_secret, turn_args};
    use std::path::{Path, PathBuf};

    fn ws(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir()
            .join(format!("swarm-autoclaw-moteur-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn un_tour_passe_par_m_prompt_cwd_mode_resume_et_json() {
        let args = turn_args("Salut\n", Path::new("/w"), "yolo", Some("sess_1"), None);
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        assert_eq!(
            refs,
            [
                "-p",
                "Salut",
                "--cwd",
                "/w",
                "--mode",
                "yolo",
                "--resume",
                "sess_1",
                "--json",
                "--no-color"
            ]
        );
        // Sans session : pas de --resume.
        assert!(
            !turn_args("x", Path::new("/w"), "plan", None, None).contains(&"--resume".to_string())
        );
        assert!(
            !turn_args("x", Path::new("/w"), "plan", Some(""), None)
                .contains(&"--resume".to_string())
        );
    }

    #[test]
    fn un_prompt_long_passe_par_un_fichier() {
        let dir = ws("long");
        let long = "é".repeat(4_000);
        let args = turn_args(&long, Path::new("/w"), "yolo", None, Some(&dir));
        let text = args[1].as_str();
        assert!(text.contains("lis-le en entier"), "{text}");
        let file = dir.join(std::fs::read_dir(&dir).unwrap().next().unwrap().unwrap().file_name());
        assert_eq!(std::fs::read_to_string(file).unwrap(), long);
        // Sans dossier : le prompt reste en ligne.
        assert_eq!(turn_args(&long, Path::new("/w"), "yolo", None, None)[1], long);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn le_secret_est_cree_une_fois_et_jamais_reecrit() {
        let dir = ws("secret");
        let secret = dir.join("credential-secret");
        ensure_secret(&secret).unwrap();
        let first = std::fs::read_to_string(&secret).unwrap();
        assert_eq!(first.len(), 64, "{first}");
        std::fs::write(&secret, "court").unwrap();
        ensure_secret(&secret).unwrap();
        assert_eq!(
            std::fs::read_to_string(&secret).unwrap().len(),
            64,
            "un secret trop court est régénéré"
        );
        std::fs::write(&secret, "x".repeat(40)).unwrap();
        ensure_secret(&secret).unwrap();
        assert_eq!(
            std::fs::read_to_string(&secret).unwrap(),
            "x".repeat(40),
            "un secret valide est conservé"
        );
        assert_ne!(random_secret(), random_secret());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn un_moteur_absent_est_signale() {
        let e = Engine {
            binary: PathBuf::from("/nulle-part/AutoClaw2.exe"),
            script: PathBuf::from("/nulle-part/zcode.cjs"),
        };
        assert!(e.missing().unwrap().contains("AUTOCLAW_BIN"));
        let e = Engine {
            binary: Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"),
            script: PathBuf::from("/nulle-part/zcode.cjs"),
        };
        assert!(e.missing().unwrap().contains("AUTOCLAW_ENGINE"));
    }
}
