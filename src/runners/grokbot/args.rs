//! Arguments de la ligne de commande `grokbot`, selon l'interface du CLI ([`Dialect`]).

use super::dialect::Dialect;
use crate::runners::RunRequest;

#[derive(Default)]
pub struct ExtraArgs<'a> {
    pub skill: Option<&'a str>,
    pub mode: Option<&'a str>,
    pub mcp_config: Option<&'a str>,
    pub json_schema: Option<&'a str>,
}

/// Arguments passés à `grokbot` en mode headless JSON.
pub fn build(
    dialect: Dialect,
    req: &RunRequest,
    persona: Option<&str>,
    model: Option<&str>,
    resume: Option<&str>,
    extra: &ExtraArgs<'_>,
) -> Vec<String> {
    if dialect == Dialect::Ask {
        // Tours indépendants : la persona accompagne chaque prompt. L'espace de tête évite
        // qu'un prompt commençant par `-` soit lu comme une option (le CLI le retire).
        let prompt = with_persona_and_skill(persona, extra.skill, &req.prompt, None);
        let mut args = vec!["ask".into(), format!(" {prompt}"), "--json".into()];
        push_pair(&mut args, "--model", model);
        return args;
    }
    let prompt = with_persona_and_skill(persona, extra.skill, &req.prompt, resume);
    let mut args = vec!["-p".into(), prompt, "--output-format".into(), "json".into()];
    push_pair(&mut args, "--resume", resume);
    push_pair(&mut args, "--model", model);
    push_pair(&mut args, "--mode", extra.mode);
    push_pair(&mut args, "--mcp-config", extra.mcp_config);
    push_pair(&mut args, "--json-schema", extra.json_schema);
    args
}

fn push_pair(args: &mut Vec<String>, flag: &str, value: Option<&str>) {
    if let Some(v) = value {
        args.push(flag.into());
        args.push(v.into());
    }
}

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
    use super::{Dialect, ExtraArgs, build, with_persona_and_skill};
    use crate::agents::Runner;
    use crate::runners::RunRequest;
    use std::path::PathBuf;

    fn req(prompt: &str) -> RunRequest {
        RunRequest {
            runner: Runner::Grokbot,
            generic: None,
            prompt: prompt.into(),
            agent: Some("grok1".into()),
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
            with_persona_and_skill(Some("Tu es Grok"), Some("Règle"), "salut", None),
            "Tu es Grok\n\n---\n\n## Skill\n\nRègle\n\n---\n\nsalut"
        );
        assert_eq!(
            with_persona_and_skill(Some("Tu es Grok"), Some("Règle"), "suite", Some("s-1")),
            "suite"
        );
    }

    #[test]
    fn build_wires_prompt_format_resume_model_mode_mcp_and_schema() {
        let extra = ExtraArgs {
            skill: None,
            mode: Some("auto"),
            mcp_config: Some("/ws/.grokbot/.mcp.grok1.json"),
            json_schema: Some("{\"type\":\"object\"}"),
        };
        let args = build(
            Dialect::Headless,
            &req("ping"),
            Some("Persona"),
            Some("grok-4"),
            Some("s-9"),
            &extra,
        );
        assert_eq!(args[0], "-p");
        assert_eq!(args[1], "ping");
        assert!(args.windows(2).any(|w| w == ["--output-format", "json"]));
        assert!(args.windows(2).any(|w| w == ["--resume", "s-9"]));
        assert!(args.windows(2).any(|w| w == ["--model", "grok-4"]));
        assert!(args.windows(2).any(|w| w == ["--mode", "auto"]));
        assert!(args.windows(2).any(|w| w == ["--mcp-config", "/ws/.grokbot/.mcp.grok1.json"]));
        assert!(args.windows(2).any(|w| w == ["--json-schema", "{\"type\":\"object\"}"]));
    }

    #[test]
    fn ask_carries_the_persona_every_turn_and_no_unknown_flag() {
        let extra = ExtraArgs { mode: Some("auto"), mcp_config: Some("x"), ..Default::default() };
        let args = build(
            Dialect::Ask,
            &req("--ping"),
            Some("Persona"),
            Some("grok-4"),
            Some("s-9"),
            &extra,
        );
        assert_eq!(args, ["ask", " Persona\n\n---\n\n--ping", "--json", "--model", "grok-4"]);
        let bare = build(Dialect::Ask, &req("--ping"), None, None, None, &ExtraArgs::default());
        assert_eq!(bare, ["ask", " --ping", "--json"]);
    }

    #[test]
    fn persona_and_skill_handle_partial_and_blank_inputs() {
        assert_eq!(
            with_persona_and_skill(Some("Tu es Grok"), Some("   "), "ping", None),
            "Tu es Grok\n\n---\n\nping"
        );
        assert_eq!(
            with_persona_and_skill(Some("  "), Some("Règle"), "ping", None),
            "## Skill\n\nRègle\n\n---\n\nping"
        );
        assert_eq!(with_persona_and_skill(None, None, "ping", None), "ping");
    }
}
