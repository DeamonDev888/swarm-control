//! Arguments de la ligne de commande `agy`.

use crate::config;
use crate::runners::RunRequest;
use std::path::PathBuf;

const DEFAULT_PERMISSIONS: &str = "--dangerously-skip-permissions";

/// Options avancées transmises à `agy` quand l'agent les configure.
#[derive(Default)]
pub struct ExtraArgs<'a> {
    pub skill: Option<&'a str>,
    pub effort: Option<&'a str>,
    pub mode: Option<&'a str>,
    pub agy_settings: Option<&'a str>,
    pub add_dirs: &'a [PathBuf],
}

/// Arguments passés à `agy` en mode headless (`-p <prompt> --output-format json`).
pub fn build(
    req: &RunRequest,
    persona: Option<&str>,
    model: Option<&str>,
    resume: Option<&str>,
    extra: &ExtraArgs<'_>,
) -> Vec<String> {
    let prompt = with_persona_and_skill(persona, extra.skill, &req.prompt, resume);
    let mut args = vec!["-p".into(), prompt, "--output-format".into(), "json".into()];
    let permissions =
        config::app_var("ANTIGRAVITY_PERMISSIONS").unwrap_or_else(|| DEFAULT_PERMISSIONS.into());
    args.extend(permissions.split_whitespace().map(String::from));
    push_pair(&mut args, "--conversation", resume);
    push_pair(&mut args, "--model", model);
    push_pair(&mut args, "--effort", extra.effort);
    push_pair(&mut args, "--mode", extra.mode);
    push_pair(&mut args, "--settings", extra.agy_settings);
    for dir in extra.add_dirs {
        args.push("--add-dir".into());
        args.push(dir.display().to_string());
    }
    args
}

fn push_pair(args: &mut Vec<String>, flag: &str, value: Option<&str>) {
    if let Some(v) = value {
        args.push(flag.into());
        args.push(v.into());
    }
}

/// Préfixe la persona et le skill uniquement à la première session : une conversation reprise
/// les possède déjà dans son historique.
fn with_persona_and_skill(
    persona: Option<&str>,
    skill: Option<&str>,
    prompt: &str,
    resume: Option<&str>,
) -> String {
    if resume.is_some() {
        return prompt.to_string();
    }
    match (persona.filter(|p| !p.trim().is_empty()), skill.filter(|s| !s.trim().is_empty())) {
        (Some(p), Some(s)) => format!("{p}\n\n---\n\n## Skill\n\n{s}\n\n---\n\n{prompt}"),
        (Some(p), None) => format!("{p}\n\n---\n\n{prompt}"),
        (None, Some(s)) => format!("## Skill\n\n{s}\n\n---\n\n{prompt}"),
        (None, None) => prompt.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::{ExtraArgs, build, with_persona_and_skill};
    use crate::agents::Runner;
    use crate::runners::RunRequest;
    use std::path::PathBuf;

    fn req(prompt: &str) -> RunRequest {
        RunRequest {
            runner: Runner::Antigravity,
            generic: None,
            prompt: prompt.into(),
            agent: Some("nova".into()),
            session_id: None,
            auto_resume: true,
            model: None,
            provider: None,
            cwd: None,
            workspace: PathBuf::from("."),
        }
    }

    #[test]
    fn persona_and_skill_prefix_only_fresh_conversations() {
        assert_eq!(
            with_persona_and_skill(Some("Tu es Nova"), None, "bonjour", None),
            "Tu es Nova\n\n---\n\nbonjour"
        );
        assert_eq!(
            with_persona_and_skill(Some("Tu es Nova"), Some("Règle X"), "bonjour", None),
            "Tu es Nova\n\n---\n\n## Skill\n\nRègle X\n\n---\n\nbonjour"
        );
        assert_eq!(
            with_persona_and_skill(None, Some("Règle X"), "bonjour", None),
            "## Skill\n\nRègle X\n\n---\n\nbonjour"
        );
        assert_eq!(
            with_persona_and_skill(Some("Tu es Nova"), Some("Règle X"), "encore", Some("conv-1")),
            "encore"
        );
        assert_eq!(with_persona_and_skill(None, None, "bonjour", None), "bonjour");
    }

    #[test]
    fn build_includes_conversation_model_effort_mode_and_add_dir_when_set() {
        let dirs = vec![PathBuf::from("agents/nova")];
        let extra = ExtraArgs {
            skill: Some("Skill local"),
            effort: Some("low"),
            mode: Some("accept-edits"),
            agy_settings: Some("{\"telemetry\":false}"),
            add_dirs: &dirs,
        };
        let args = build(
            &req("salut"),
            Some("Persona"),
            Some("gemini-4-neon-medium"),
            Some("c-9"),
            &extra,
        );
        assert_eq!(args[0], "-p");
        assert_eq!(args[1], "salut");
        assert!(args.windows(2).any(|w| w == ["--output-format", "json"]));
        assert!(args.windows(2).any(|w| w == ["--conversation", "c-9"]));
        assert!(args.windows(2).any(|w| w == ["--model", "gemini-4-neon-medium"]));
        assert!(args.windows(2).any(|w| w == ["--effort", "low"]));
        assert!(args.windows(2).any(|w| w == ["--mode", "accept-edits"]));
        assert!(args.windows(2).any(|w| w == ["--settings", "{\"telemetry\":false}"]));
        assert!(args.windows(2).any(|w| w == ["--add-dir", "agents/nova"]));
    }
}
