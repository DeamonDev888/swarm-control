//! Anti double-encodage UTF-8 sur tous les `*.md` suivis par git,
//! ou sur les fichiers passés en argument.

use crate::util::repo_root;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

/// Séquences d'octets caractéristiques d'un texte UTF-8 relu en CP1252/Latin-1 puis réécrit en UTF-8 :
/// - `Ã`  (`C3 83`)       : `é/è/à/ç…` doublement encodés (`é` → `C3 A9` → `C3 83 C2 A9`)
/// - `â€` (`C3 A2 E2 82 AC`) : guillemets/apostrophes détruits (`“ ” ’` → `â€œ â€<9d> â€<99>`)
/// - `Â`  (`C3 82`)       : espace insécable doublement encodée (`C2 A0` → `C3 82 C2 A0`)
const PATTERNS: &[&[u8]] = &[b"\xc3\x83", b"\xc3\xa2\xe2\x82\xac", b"\xc3\x82"];

pub fn run(args: &[String]) -> Result<(), String> {
    let (files, cible) = if args.is_empty() {
        let root = repo_root();
        let out = Command::new("git")
            .args(["ls-files", "-z", "--", "*.md"])
            .current_dir(&root)
            .output()
            .map_err(|e| format!("impossible de lancer git ls-files : {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "git ls-files a échoué : {}",
                String::from_utf8_lossy(&out.stderr)
            ));
        }
        let list: Vec<PathBuf> = out
            .stdout
            .split(|&b| b == 0)
            .filter(|s| !s.is_empty())
            .map(|s| root.join(String::from_utf8_lossy(s).as_ref()))
            .collect();
        (list, "fichier(s) *.md")
    } else {
        let list: Vec<PathBuf> = args.iter().map(PathBuf::from).collect();
        (list, "fichier(s)")
    };

    let mut dirty = false;
    let mut count = 0usize;

    for path in &files {
        if !path.is_file() {
            eprintln!("ERREUR fichier introuvable : {}", path.display());
            dirty = true;
            continue;
        }
        count += 1;
        let bytes = fs::read(path)
            .map_err(|e| format!("lecture impossible de {} : {e}", path.display()))?;
        let hits = find_double_encoding(&bytes);
        if !hits.is_empty() {
            dirty = true;
            println!("DOUBLE-ENCODAGE {}", path.display());
            for (line_no, line) in hits {
                println!("{line_no}:{line}");
            }
        }
    }

    if dirty {
        return Err("artefacts de double encodage UTF-8 détectés".to_string());
    }
    println!("encodage OK : {count} {cible} contrôlé(s), aucun artefact de double encodage");
    Ok(())
}

pub fn find_double_encoding(bytes: &[u8]) -> Vec<(usize, String)> {
    let mut hits = Vec::new();
    for (idx, line) in bytes.split(|&b| b == b'\n').enumerate() {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if PATTERNS.iter().any(|pat| contains_subslice(line, pat)) {
            hits.push((idx + 1, String::from_utf8_lossy(line).into_owned()));
        }
    }
    hits
}

fn contains_subslice(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::TempDir;

    #[test]
    fn accepts_clean_utf8_and_rejects_double_encoded() {
        let tmp = TempDir::new("xtask-enc").unwrap();
        let clean = tmp.path().join("propre.md");
        let dirty = tmp.path().join("sale.md");

        fs::write(&clean, "Texte UTF-8 propre : café, œuvre.\n").unwrap();
        // Double encodage de « café » : é (C3 A9) → C3 83 C2 A9
        let mut bad = b"Double encodage : caf".to_vec();
        bad.extend_from_slice(&[0xc3, 0x83, 0xc2, 0xa9]);
        bad.extend_from_slice(b".\n");
        fs::write(&dirty, bad).unwrap();

        assert!(run(&[clean.display().to_string()]).is_ok());
        assert!(run(&[dirty.display().to_string()]).is_err());
    }
}
