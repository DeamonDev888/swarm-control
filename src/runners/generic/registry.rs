//! Registre des runners génériques : 7 spécifications intégrées + surcharges workspace.
//!
//! - Intégrées (`assets/runners/*.json`, embarquées par `include_str!`) :
//!   `opencode`, `kilo`, `gemini`, `qwen`, `cline`, `openclaw`, `grokbot`.
//! - Workspace (`<workspace>/runners/<nom>.json`) : ajout d'un nouveau runner ou surcharge
//!   d'un runner intégré, sans recompiler `swarm-control`.

use super::spec::{self, RunnerSpec, is_valid_name};
#[cfg(test)]
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Spécifications intégrées, embarquées dans le binaire.
const BUILT_INS: [(&str, &str); 7] = [
    ("opencode", include_str!("../../../assets/runners/opencode.json")),
    ("kilo", include_str!("../../../assets/runners/kilo.json")),
    ("gemini", include_str!("../../../assets/runners/gemini.json")),
    ("qwen", include_str!("../../../assets/runners/qwen.json")),
    ("cline", include_str!("../../../assets/runners/cline.json")),
    ("openclaw", include_str!("../../../assets/runners/openclaw.json")),
    ("grokbot", include_str!("../../../assets/runners/grokbot.json")),
];

/// Dossier des spécifications utilisateur dans le workspace.
pub fn workspace_dir(workspace: &Path) -> PathBuf {
    workspace.join("runners")
}

/// Toutes les spécifications intégrées, validées.
#[cfg(test)]
pub fn builtins() -> Vec<RunnerSpec> {
    BUILT_INS
        .iter()
        .map(|(name, raw)| {
            spec::parse_str(raw).unwrap_or_else(|e| panic!("spec intégrée '{name}' invalide : {e}"))
        })
        .collect()
}

/// Résout `name` : surcharge/ajout `<workspace>/runners/<name>.json` d'abord, puis intégrés.
///
/// - `Ok(Some(spec))` si trouvé et valide ;
/// - `Ok(None)` si inconnu (ou nom invalide côté fichier) ;
/// - `Err(msg)` si `<workspace>/runners/<name>.json` existe mais est invalide.
pub fn resolve(workspace: &Path, name: &str) -> Result<Option<RunnerSpec>, String> {
    if !is_valid_name(name) {
        return Ok(None);
    }
    let override_path = workspace_dir(workspace).join(format!("{name}.json"));
    if override_path.is_file() {
        let loaded = spec::load(&override_path)?;
        if loaded.name != name {
            return Err(format!(
                "runner invalide ({}): le champ `name` vaut '{}', attendu '{name}'",
                override_path.display(),
                loaded.name
            ));
        }
        return Ok(Some(loaded));
    }
    for (builtin_name, raw) in BUILT_INS {
        if builtin_name == name {
            return spec::parse_str(raw)
                .map(Some)
                .map_err(|e| format!("runner intégré '{name}' invalide : {e}"));
        }
    }
    Ok(None)
}

/// Liste tous les runners génériques disponibles pour `workspace` (triés par nom).
/// Les surcharges invalides du workspace sont ignorées ici (signalées à la résolution).
#[cfg(test)]
pub fn list(workspace: &Path) -> Vec<RunnerSpec> {
    let mut by_name: BTreeMap<String, RunnerSpec> =
        builtins().into_iter().map(|s| (s.name.clone(), s)).collect();
    let dir = workspace_dir(workspace);
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "json") && path.is_file() {
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    if let Ok(loaded) = spec::load(&path) {
                        if loaded.name == stem {
                            by_name.insert(loaded.name.clone(), loaded);
                        }
                    }
                }
            }
        }
    }
    by_name.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    static SEQ: AtomicU32 = AtomicU32::new(0);

    struct TempWs(PathBuf);

    impl TempWs {
        fn new(tag: &str) -> Self {
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let dir =
                std::env::temp_dir().join(format!("swarm-reg-{tag}-{}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("runners")).unwrap();
            TempWs(dir)
        }
    }

    impl Drop for TempWs {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn les_sept_runners_integres_se_chargent_et_sont_valides() {
        let all = builtins();
        assert_eq!(all.len(), 7);
        let names: Vec<&str> = all.iter().map(|s| s.name.as_str()).collect();
        for expected in ["opencode", "kilo", "gemini", "qwen", "cline", "openclaw", "grokbot"] {
            assert!(names.contains(&expected), "runner manquant : {expected}");
            let spec = resolve(Path::new("."), expected).unwrap().expect("trouvé");
            assert_eq!(spec.name, expected);
            assert!(spec.command_env.is_some(), "{expected} doit définir commandEnv");
        }
    }

    #[test]
    fn le_workspace_ajoute_et_surcharge_un_runner_sans_recompiler() {
        let ws = TempWs::new("override");
        std::fs::write(
            ws.0.join("runners/custom-bot.json"),
            r#"{
                "name": "custom-bot",
                "description": "Bot workspace",
                "command": "bot-cli",
                "prompt": { "mode": "arg" },
                "response": { "mode": "text" }
            }"#,
        )
        .unwrap();
        std::fs::write(
            ws.0.join("runners/gemini.json"),
            r#"{
                "name": "gemini",
                "description": "Gemini surchargé",
                "command": "gemini-custom",
                "commandEnv": "GEMINI_BIN",
                "prompt": { "mode": "stdin" },
                "response": { "mode": "text" }
            }"#,
        )
        .unwrap();

        let custom = resolve(&ws.0, "custom-bot").unwrap().expect("custom-bot trouvé");
        assert_eq!(custom.command, "bot-cli");
        let gem = resolve(&ws.0, "gemini").unwrap().expect("gemini surchargé");
        assert_eq!(gem.command, "gemini-custom");
        assert_eq!(list(&ws.0).len(), 8);
    }

    #[test]
    fn une_surcharge_invalide_ou_incoherente_renvoie_une_erreur_explicite() {
        let ws = TempWs::new("invalid");
        std::fs::write(ws.0.join("runners/gemini.json"), "{invalide").unwrap();
        let err = resolve(&ws.0, "gemini").unwrap_err();
        assert!(err.contains("runner invalide") && err.contains("gemini.json"), "{err}");

        std::fs::write(
            ws.0.join("runners/autre.json"),
            r#"{
                "name": "pas-autre",
                "description": "Mismatch",
                "command": "x",
                "prompt": { "mode": "stdin" },
                "response": { "mode": "text" }
            }"#,
        )
        .unwrap();
        let err = resolve(&ws.0, "autre").unwrap_err();
        assert!(err.contains("attendu 'autre'"), "{err}");
    }

    #[test]
    fn un_nom_inconnu_ou_traversant_retourne_none() {
        let ws = TempWs::new("unknown");
        assert!(resolve(&ws.0, "inconnu").unwrap().is_none());
        assert!(resolve(&ws.0, "../evasion").unwrap().is_none());
    }
}
