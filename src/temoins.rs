//! Fichiers témoins des versions publiées (`tests/fixtures/<version>/`), relus par les tests
//! unitaires des modules qui écrivent ces formats (TODO-TESTS §2) : un format sur disque ne
//! change pas en silence.
//!
//! Un témoin ne se modifie jamais pour faire passer un test. Il est **copié tel quel** dans un
//! dossier temporaire ; seuls les champs que le test veut voir varier (une date, un PID) sont
//! réécrits dans cette copie de travail.

use std::path::{Path, PathBuf};

/// Chemin du témoin `rel` (relatif à `tests/fixtures/0.1.2/`), ancré au manifeste.
pub fn path(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("fixtures").join("0.1.2").join(rel)
}

/// Contenu du témoin `rel` (UTF-8).
pub fn text(rel: &str) -> String {
    std::fs::read_to_string(path(rel)).unwrap_or_else(|e| panic!("témoin {rel} illisible : {e}"))
}

/// Copie le témoin `rel` vers `dest` (dossiers parents créés).
pub fn copy(rel: &str, dest: &Path) {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::copy(path(rel), dest)
        .unwrap_or_else(|e| panic!("copie du témoin {rel} vers {} : {e}", dest.display()));
}

/// Copie tout le dossier témoin `rel` (fichiers et sous-dossiers) sous `dest`.
pub fn copy_tree(rel: &str, dest: &Path) {
    let src = path(rel);
    let mut stack = vec![(src.clone(), dest.to_path_buf())];
    while let Some((from, to)) = stack.pop() {
        std::fs::create_dir_all(&to).unwrap();
        for entry in std::fs::read_dir(&from).unwrap().flatten() {
            let target = to.join(entry.file_name());
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                stack.push((entry.path(), target));
            } else {
                std::fs::copy(entry.path(), &target).unwrap();
            }
        }
    }
}
