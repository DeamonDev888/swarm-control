//! Lanceurs `.cmd` créés par npm sous Windows.
//!
//! Un `.cmd` passe par `cmd.exe`, qui n'accepte pas d'argument sur plusieurs lignes :
//! `Command` refuse alors de le lancer (« batch file arguments are invalid »), et la ligne
//! est limitée à 8191 caractères. Or une persona est un argument de plusieurs lignes. Le
//! lanceur ne fait que désigner un programme : on lit lequel pour l'exécuter directement.

use std::path::{Path, PathBuf};

/// Programme et premiers arguments désignés par le lanceur npm `path`. `None` si ce n'est
/// pas un lanceur npm dont chaque ligne est comprise : il est alors exécuté tel quel.
pub fn target(path: &Path) -> Option<(PathBuf, Vec<String>)> {
    let is_cmd = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("cmd"));
    if !is_cmd || !path.is_absolute() {
        return None;
    }
    let dir = path.parent()?;
    let (program, args) = parse(&std::fs::read_to_string(path).ok()?, dir)?;
    if program != "node" {
        let program = PathBuf::from(program);
        return program.is_file().then_some((program, args));
    }
    // Le script doit exister ; `node.exe` voisin d'abord, comme le fait le lanceur.
    if !args.iter().any(|a| Path::new(a).is_absolute() && Path::new(a).is_file()) {
        return None;
    }
    let local = dir.join("node.exe");
    Some((if local.is_file() { local } else { PathBuf::from("node") }, args))
}

fn parse(text: &str, dir: &Path) -> Option<(String, Vec<String>)> {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let (last, head) = lines.split_last()?;
    let known = |line: &&str| {
        let l = line.to_ascii_lowercase();
        [
            "@echo off",
            "goto start",
            ":find_dp0",
            "set dp0=%~dp0",
            "exit /b",
            ":start",
            "setlocal",
            "call :find_dp0",
            r#"if exist "%dp0%\node.exe" ("#,
            r#"set "_prog=%dp0%\node.exe""#,
            ") else (",
            r#"set "_prog=node""#,
            r"set pathext=%pathext:;.js;=;%",
            ")",
        ]
        .contains(&l.as_str())
    };
    // Une ligne inconnue (variable posée, autre outil…) aurait un effet que l'on perdrait.
    if !head.contains(&":find_dp0") || !head.iter().all(known) {
        return None;
    }
    let call = last.strip_suffix("%*")?.trim_end();
    let call = call.rsplit_once(" & ").map_or(call, |(_, c)| c);
    let base = dir.to_str()?.trim_end_matches('\\');
    let mut words = words(call)?.into_iter().map(|w| w.replace("%dp0%", base));
    let program = words.next()?;
    let program = if program == "%_prog%" { "node".to_string() } else { program };
    let args: Vec<String> = words.collect();
    let expanded = !program.contains('%') && args.iter().all(|a| !a.contains('%'));
    expanded.then_some((program, args))
}

/// Mots séparés par des espaces, guillemets retirés.
fn words(line: &str) -> Option<Vec<String>> {
    let (mut out, mut word, mut quoted) = (Vec::new(), String::new(), false);
    for c in line.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !word.is_empty() {
                    out.push(std::mem::take(&mut word));
                }
            }
            c => word.push(c),
        }
    }
    if !word.is_empty() {
        out.push(word);
    }
    (!quoted).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "@ECHO off\r\nGOTO start\r\n:find_dp0\r\nSET dp0=%~dp0\r\nEXIT /b\r\n:start\r\nSETLOCAL\r\nCALL :find_dp0\r\n";
    const NODE: &str = "\r\nIF EXIST \"%dp0%\\node.exe\" (\r\n  SET \"_prog=%dp0%\\node.exe\"\r\n) ELSE (\r\n  SET \"_prog=node\"\r\n  SET PATHEXT=%PATHEXT:;.JS;=;%\r\n)\r\n\r\nendLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & \"%_prog%\" ";

    #[test]
    fn node_script_with_its_options() {
        let text =
            format!("{HEAD}{NODE} --no-warnings=DEP0040 \"%dp0%\\node_modules\\g\\cli.js\" %*\r\n");
        let (program, args) = parse(&text, Path::new(r"C:\Mes outils\npm")).unwrap();
        assert_eq!(program, "node");
        assert_eq!(args, ["--no-warnings=DEP0040", r"C:\Mes outils\npm\node_modules\g\cli.js"]);
    }

    #[test]
    fn native_program() {
        let text = format!("{HEAD}\"%dp0%\\node_modules\\o\\o.exe\"   %*\r\n");
        let (program, args) = parse(&text, Path::new(r"C:\npm")).unwrap();
        assert_eq!((program.as_str(), args.len()), (r"C:\npm\node_modules\o\o.exe", 0));
    }

    #[test]
    fn anything_else_is_run_as_is() {
        let dir = Path::new(r"C:\npm");
        assert!(parse("@echo off\r\nnode x.js %*\r\n", dir).is_none());
        assert!(
            parse(&format!("{HEAD}SET NODE_ENV=production\r\n\"%dp0%\\o.exe\" %*"), dir).is_none()
        );
        assert!(parse(&format!("{HEAD}\"%AILLEURS%\\o.exe\" %*"), dir).is_none());
        assert!(target(Path::new("npm.cmd")).is_none());
        assert!(target(Path::new(r"C:\nulle\part.cmd")).is_none());
    }

    /// Bout en bout : un argument de plusieurs lignes arrive intact au programme.
    #[cfg(windows)]
    #[test]
    fn multi_line_argument_reaches_the_program() {
        let dir = std::env::temp_dir().join(format!("swarm-shim-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let shim = dir.join("outil.cmd");
        std::fs::copy(std::env::current_exe().unwrap(), dir.join("outil.exe")).unwrap();
        std::fs::write(&shim, format!("{HEAD}\"%dp0%\\outil.exe\"   %*\r\n")).unwrap();
        // Le binaire de test filtre sur l'argument reçu : aucun test ne porte ce nom.
        let out = crate::process::command(&shim).args(["un\ndeux", "--list"]).output();
        let _ = std::fs::remove_dir_all(&dir);
        let out = out.expect("lancement refusé");
        assert!(out.status.success());
        assert!(String::from_utf8_lossy(&out.stdout).contains("0 tests"));
    }
}
