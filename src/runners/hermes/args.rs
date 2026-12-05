//! Arguments de la ligne de commande `hermes`.

use crate::runners::RunRequest;

/// Options de `chat` communes, après la façon de passer le prompt.
const CHAT_TAIL: [&str; 5] = ["-Q", "--yolo", "--pass-session-id", "--source", "tool"];

/// Taille maximale d'un prompt passé en argument (`-q`) : `MAX_ARG_STRLEN` de Linux est 128 Kio.
pub const MAX_ARG_PROMPT: usize = 120_000;

/// `query_file` : le Hermes installé sait lire le prompt sur stdin (`--query-file -`). Sinon
/// (Hermes plus ancien) le prompt passe en argument `-q`.
pub fn build(req: &RunRequest, resume: Option<&str>, query_file: bool) -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    push_pair(&mut args, "-p", req.agent.as_deref());
    args.push("chat".into());
    if query_file {
        args.extend(["--query-file".into(), "-".into()]);
    } else {
        args.extend(["-q".into(), req.prompt.clone()]);
    }
    args.extend(CHAT_TAIL.map(String::from));
    push_pair(&mut args, "--model", req.model.as_deref());
    push_pair(&mut args, "--provider", req.provider.as_deref());
    if req.cwd.is_some() && resume.is_some() {
        args.push("--no-restore-cwd".into());
    }
    push_pair(&mut args, "--resume", resume);
    args
}

fn push_pair(args: &mut Vec<String>, flag: &str, value: Option<&str>) {
    if let Some(v) = value {
        args.push(flag.into());
        args.push(v.into());
    }
}

#[cfg(test)]
mod tests {
    use super::build;
    use crate::agents::Runner;
    use crate::runners::RunRequest;

    fn request(agent: Option<&str>) -> RunRequest {
        RunRequest {
            runner: Runner::Hermes,
            generic: None,
            prompt: "p".into(),
            agent: agent.map(String::from),
            session_id: None,
            auto_resume: false,
            model: Some("glm-5.3-flash".into()),
            provider: None,
            cwd: None,
            workspace: ".".into(),
        }
    }

    #[test]
    fn profile_comes_before_chat_and_resume_last() {
        let args = build(&request(Some("hera")), Some("local-abc"), true);
        assert_eq!(&args[..3], ["-p", "hera", "chat"]);
        assert!(args.windows(2).any(|w| w == ["--model", "glm-5.3-flash"]));
        assert_eq!(&args[args.len() - 2..], ["--resume", "local-abc"]);
    }

    #[test]
    fn old_hermes_gets_the_prompt_as_an_argument() {
        let args = build(&request(Some("hera")), None, false);
        assert!(!args.iter().any(|a| a == "--query-file"));
        assert!(args.windows(2).any(|w| w == ["-q", "p"]), "{args:?}");
        let args = build(&request(Some("hera")), None, true);
        assert!(args.windows(2).any(|w| w == ["--query-file", "-"]));
        assert!(!args.iter().any(|a| a == "-q"));
    }

    #[test]
    fn anonymous_run_has_no_profile() {
        assert_eq!(build(&request(None), None, true)[0], "chat");
    }

    #[test]
    fn explicit_cwd_on_resume_passes_no_restore_cwd() {
        let mut req = request(Some("hera"));
        req.cwd = Some("/tmp/other".into());
        let args = build(&req, Some("sess-1"), true);
        assert!(args.iter().any(|a| a == "--no-restore-cwd"), "{args:?}");
        assert!(!build(&req, None, true).iter().any(|a| a == "--no-restore-cwd"));
    }
}
