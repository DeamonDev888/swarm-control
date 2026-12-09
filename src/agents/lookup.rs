//! Existence et résolution du runner d'un agent.

use super::name::validate_name;
use super::paths::{
    antigravity_prompt_path, antigravity_settings_path, autoclaw_settings_path, claude_prompt_path,
    claude_settings_path, grokbot_prompt_path, grokbot_settings_path, hermes_profile_dir,
    opencode_prompt_path, opencode_settings_path,
};
use super::runner::Runner;
use std::path::Path;

pub fn hermes_profile_exists(name: &str) -> bool {
    hermes_profile_dir(name).join("config.yaml").is_file()
}

/// L'agent existe-t-il pour **ce** runner ? (Un même nom peut exister sur
/// plusieurs runners : chacun a ses fichiers et sa session.)
pub fn exists_for(ws: &Path, name: &str, runner: Runner) -> bool {
    match runner {
        Runner::Hermes => hermes_profile_exists(name),
        Runner::Claude => claude_settings_path(ws, name).is_file(),
        Runner::Antigravity => antigravity_settings_path(ws, name).is_file(),
        Runner::Autoclaw => autoclaw_settings_path(ws, name).is_file(),
        Runner::Opencode => opencode_settings_path(ws, name).is_file(),
        Runner::Grokbot => grokbot_settings_path(ws, name).is_file(),
    }
}

/// Runner effectif d'un agent : profil Hermes, puis Claude, puis Antigravity.
pub fn peek_runner(ws: &Path, name: &str) -> Option<Runner> {
    // Un nom refusé (vide, `..`, séparateur) n'est jamais un agent : aucun chemin n'est
    // construit avec lui, pas même pour un test d'existence.
    if validate_name(name).is_err() {
        return None;
    }
    if hermes_profile_exists(name) {
        return Some(Runner::Hermes);
    }
    if claude_files_exist(ws, name) {
        return Some(Runner::Claude);
    }
    if antigravity_files_exist(ws, name) {
        return Some(Runner::Antigravity);
    }
    if opencode_files_exist(ws, name) {
        return Some(Runner::Opencode);
    }
    if grokbot_files_exist(ws, name) {
        return Some(Runner::Grokbot);
    }
    autoclaw_settings_path(ws, name).is_file().then_some(Runner::Autoclaw)
}

fn claude_files_exist(ws: &Path, name: &str) -> bool {
    claude_settings_path(ws, name).is_file() || claude_prompt_path(ws, name).is_file()
}

fn antigravity_files_exist(ws: &Path, name: &str) -> bool {
    antigravity_settings_path(ws, name).is_file() || antigravity_prompt_path(ws, name).is_file()
}

fn opencode_files_exist(ws: &Path, name: &str) -> bool {
    opencode_settings_path(ws, name).is_file() || opencode_prompt_path(ws, name).is_file()
}

fn grokbot_files_exist(ws: &Path, name: &str) -> bool {
    grokbot_settings_path(ws, name).is_file() || grokbot_prompt_path(ws, name).is_file()
}

/// Runner visé : celui demandé (s'il existe pour cet agent), sinon l'unique
/// runner possible ; ambigu → erreur explicite.
pub fn resolve(ws: &Path, name: &str, wanted: Option<Runner>) -> Result<Runner, String> {
    validate_name(name)?;
    match wanted {
        Some(r) if exists_for(ws, name, r) => Ok(r),
        Some(r) => Err(format!("Agent '{name}' introuvable pour le runner {}.", r.as_str())),
        None => {
            let mut found = Vec::new();
            if claude_files_exist(ws, name) {
                found.push(Runner::Claude);
            }
            if hermes_profile_exists(name) {
                found.push(Runner::Hermes);
            }
            if antigravity_files_exist(ws, name) {
                found.push(Runner::Antigravity);
            }
            if autoclaw_settings_path(ws, name).is_file() {
                found.push(Runner::Autoclaw);
            }
            if opencode_files_exist(ws, name) {
                found.push(Runner::Opencode);
            }
            if grokbot_files_exist(ws, name) {
                found.push(Runner::Grokbot);
            }
            match found.as_slice() {
                [only] => Ok(*only),
                [] => Err(format!("Agent '{name}' introuvable.")),
                many => {
                    let names: Vec<&str> = many.iter().map(|r| r.as_str()).collect();
                    Err(format!(
                        "Agent '{name}' existe côté {} : précise runner.",
                        names.join(" ET ")
                    ))
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{exists_for, hermes_profile_exists, peek_runner, resolve};
    use crate::agents::Runner;
    use crate::temoins;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    static SEQ: AtomicU32 = AtomicU32::new(0);

    /// Workspace temporaire unique, supprimé à la fin.
    fn ws(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "swarm-lookup-{tag}-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    /// Workspace portant les profils témoins de la 0.1.2 : `alice` (Claude), `trade`
    /// (Antigravity), sur l'emplacement historique partagé (pas de profil dédié).
    fn ws_temoins(tag: &str) -> PathBuf {
        let dir = ws(tag);
        temoins::copy_tree(".claude", &dir.join(".claude"));
        temoins::copy_tree(".antigravity", &dir.join(".antigravity"));
        dir
    }

    /// Résolution implicite attendue pour un agent qui n'existe que sur `disque` : ce
    /// runner — sauf si la machine porte aussi un profil Hermes natif de ce nom (le home
    /// Hermes n'est pas isolé par les tests unitaires) : l'ambiguïté est alors signalée.
    fn attendu(name: &str, disque: Runner) -> Result<Runner, String> {
        if hermes_profile_exists(name) {
            let mut cotes = [disque.as_str(), "hermes"];
            cotes.sort();
            Err(format!("Agent '{name}' existe côté {} : précise runner.", cotes.join(" ET ")))
        } else {
            Ok(disque)
        }
    }

    /// Les profils écrits par la 0.1.2 (répertoire partagé `.claude/`, `.antigravity/`) sont
    /// reconnus pour leur runner, et la résolution implicite les trouve seuls.
    #[test]
    fn les_profils_de_la_0_1_2_sont_reconnus_pour_leur_runner() {
        let ws = ws_temoins("temoins");
        assert!(exists_for(&ws, "alice", Runner::Claude));
        assert!(exists_for(&ws, "trade", Runner::Antigravity));
        assert!(!exists_for(&ws, "alice", Runner::Antigravity));
        assert!(!exists_for(&ws, "trade", Runner::Claude));
        assert_eq!(resolve(&ws, "alice", Some(Runner::Claude)), Ok(Runner::Claude));
        assert_eq!(resolve(&ws, "trade", Some(Runner::Antigravity)), Ok(Runner::Antigravity));
        let err = resolve(&ws, "alice", Some(Runner::Hermes)).unwrap_err();
        assert!(err.contains("Agent 'alice' introuvable pour le runner hermes"), "{err}");
        assert_eq!(resolve(&ws, "alice", None), attendu("alice", Runner::Claude));
        assert_eq!(resolve(&ws, "trade", None), attendu("trade", Runner::Antigravity));
        if !hermes_profile_exists("alice") {
            assert_eq!(peek_runner(&ws, "alice"), Some(Runner::Claude));
        }
        let _ = std::fs::remove_dir_all(&ws);
    }

    /// Un agent inconnu, un nom refusé, un agent sans runner demandé : erreurs claires.
    #[test]
    fn un_agent_inconnu_ou_refuse_est_une_erreur_claire() {
        let ws = ws("erreurs");
        let inconnu = format!("ut-personne-{}", std::process::id());
        assert_eq!(resolve(&ws, &inconnu, None), Err(format!("Agent '{inconnu}' introuvable.")));
        assert_eq!(peek_runner(&ws, &inconnu), None);
        assert_eq!(
            resolve(&ws, &inconnu, Some(Runner::Claude)),
            Err(format!("Agent '{inconnu}' introuvable pour le runner claude."))
        );
        for refuse in ["", "..", "../alice", "a/b", "a\\b", "é"] {
            let err = resolve(&ws, refuse, None).unwrap_err();
            assert!(err.starts_with("Nom d'agent invalide"), "{refuse:?} : {err}");
            assert!(peek_runner(&ws, refuse).is_none());
        }
        let _ = std::fs::remove_dir_all(&ws);
    }

    /// Un même nom sous deux runners : ambiguïté signalée, levée par le runner demandé.
    #[test]
    fn un_nom_commun_a_deux_runners_est_ambigu() {
        let ws = ws("ambigu");
        let claude = crate::agents::claude_settings_path(&ws, "deux");
        let agy = crate::agents::antigravity_settings_path(&ws, "deux");
        for file in [&claude, &agy] {
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, "{}").unwrap();
        }
        let err = resolve(&ws, "deux", None).unwrap_err();
        if hermes_profile_exists("deux") {
            assert!(err.contains("claude ET hermes ET antigravity"), "{err}");
        } else {
            assert_eq!(err, "Agent 'deux' existe côté claude ET antigravity : précise runner.");
        }
        assert_eq!(resolve(&ws, "deux", Some(Runner::Claude)), Ok(Runner::Claude));
        assert_eq!(resolve(&ws, "deux", Some(Runner::Antigravity)), Ok(Runner::Antigravity));
        let _ = std::fs::remove_dir_all(&ws);
    }
}
