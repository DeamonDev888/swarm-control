//! Arguments de la ligne de commande `opencode run`.

use crate::runners::RunRequest;
use std::path::PathBuf;

/// Options avancées transmises à `opencode run` quand l'agent les configure.
#[derive(Default)]
pub struct ExtraArgs<'a> {
    pub skill: Option<&'a str>,
    pub variant: Option<&'a str>,
    pub opencode_agent: Option<&'a str>,
    pub attach: Option<&'a str>,
    pub port: Option<u16>,
    pub share: bool,
    pub title: Option<&'a str>,
    pub files: &'a [PathBuf],
}

/// Arguments passés à `opencode` en mode headless (`opencode run --format json … <prompt>`).
pub fn build(
    req: &RunRequest,
    persona: Option<&str>,
    model: Option<&str>,
    resume: Option<&str>,
    extra: &ExtraArgs<'_>,
) -> Vec<String> {
    let prompt = with_persona_and_skill(persona, extra.skill, &req.prompt, resume);
    let mut args = vec!["run".into(), "--format".into(), "json".into()];
    push_pair(&mut args, "--session", resume);
    push_pair(&mut args, "--model", model);
    push_pair(&mut args, "--agent", extra.opencode_agent);
    push_pair(&mut args, "--variant", extra.variant);
    push_pair(&mut args, "--title", extra.title);
    push_pair(&mut args, "--attach", extra.attach);
    if let Some(port) = extra.port {
        args.push("--port".into());
        args.push(port.to_string());
    }
    if extra.share {
        args.push("--share".into());
    }
    for file in extra.files {
        args.push("--file".into());
        args.push(file.display().to_string());
    }
    args.push(prompt);
    args
}

fn push_pair(args: &mut Vec<String>, flag: &str, value: Option<&str>) {
    if let Some(v) = value {
        args.push(flag.into());
        args.push(v.into());
    }
}

/// Préfixe la persona et le skill uniquement à la première session : une session reprise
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
            runner: Runner::Opencode,
            generic: None,
            prompt: prompt.into(),
            agent: Some("forge".into()),
            session_id: None,
            auto_resume: true,
            model: None,
            provider: None,
            cwd: None,
            workspace: PathBuf::from("."),
        }
    }

    #[test]
    fn persona_and_skill_prefix_only_fresh_sessions() {
        assert_eq!(
            with_persona_and_skill(Some("Tu es Forge"), None, "bonjour", None),
            "Tu es Forge\n\n---\n\nbonjour"
        );
        assert_eq!(
            with_persona_and_skill(Some("Tu es Forge"), Some("Règle X"), "bonjour", None),
            "Tu es Forge\n\n---\n\n## Skill\n\nRègle X\n\n---\n\nbonjour"
        );
        assert_eq!(
            with_persona_and_skill(Some("Tu es Forge"), Some("Règle X"), "encore", Some("ses_1")),
            "encore"
        );
    }

    #[test]
    fn build_wires_all_opencode_run_flags() {
        let files = vec![PathBuf::from("README.md")];
        let extra = ExtraArgs {
            skill: Some("Skill local"),
            variant: Some("high"),
            opencode_agent: Some("build"),
            attach: Some("http://127.0.0.1:4096"),
            port: Some(4097),
            share: true,
            title: Some("Revue PR"),
            files: &files,
        };
        let args = build(
            &req("analyse"),
            Some("Persona"),
            Some("anthropic/claude-sonnet-4-5"),
            Some("ses_9"),
            &extra,
        );
        assert_eq!(args[0], "run");
        assert!(args.windows(2).any(|w| w == ["--format", "json"]));
        assert!(args.windows(2).any(|w| w == ["--session", "ses_9"]));
        assert!(args.windows(2).any(|w| w == ["--model", "anthropic/claude-sonnet-4-5"]));
        assert!(args.windows(2).any(|w| w == ["--agent", "build"]));
        assert!(args.windows(2).any(|w| w == ["--variant", "high"]));
        assert!(args.windows(2).any(|w| w == ["--title", "Revue PR"]));
        assert!(args.windows(2).any(|w| w == ["--attach", "http://127.0.0.1:4096"]));
        assert!(args.windows(2).any(|w| w == ["--port", "4097"]));
        assert!(args.iter().any(|a| a == "--share"));
        assert!(args.windows(2).any(|w| w == ["--file", "README.md"]));
        assert_eq!(args.last().map(String::as_str), Some("analyse"));
    }
}
