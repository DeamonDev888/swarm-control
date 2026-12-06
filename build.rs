//! Ressources Windows embarquées dans `swarm-control.exe` (cible Windows uniquement).
//!
//! Un exécutable sans ressource de version, sans icône et non signé est, pour les
//! heuristiques d'apprentissage de Microsoft Defender, un fichier « anonyme » : la 0.4.0
//! a été classée `Trojan:Win32/Bearfoos.A!ml` 40 minutes après sa première exécution
//! (CHANGELOG 0.4.1). Ce script embarque donc, dans chaque build Windows :
//!
//! - `VERSIONINFO` : `ProductName`, `CompanyName`, `FileDescription`, `OriginalFilename`,
//!   `LegalCopyright`, et `FileVersion` / `ProductVersion` issus de `CARGO_PKG_VERSION` ;
//! - l'icône `assets/windows/swarm-control.ico` (16 à 256 px) ;
//! - le manifeste par défaut de `winresource` (`asInvoker`, niveaux de DPI par moniteur).
//!
//! La signature Authenticode, elle, se fait après compilation dans
//! `.github/workflows/release.yml` (voir docs/RELEASE.md, section Windows).

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/windows/swarm-control.ico");
    #[cfg(windows)]
    embed_windows_resources();
}

#[cfg(windows)]
fn embed_windows_resources() {
    if std::env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/windows/swarm-control.ico");
    res.set_language(0x040c); // Français (France)
    res.set("ProductName", "swarm-control");
    res.set("CompanyName", "DeamonDev888");
    res.set(
        "FileDescription",
        "swarm-control — orchestrateur multi-agents MCP (agents IA persistants via LiteMCP)",
    );
    res.set("OriginalFilename", "swarm-control.exe");
    res.set("LegalCopyright", "Copyright (c) 2026 DeamonDev888 — licence MIT OR Apache-2.0");
    res.set("Comments", "https://github.com/DeamonDev888/swarm-control");
    if let Err(e) = res.compile() {
        // En CI (SDK Windows présent sur les runners), un échec doit arrêter le build ; en
        // local sans rc.exe, le binaire reste fonctionnel, simplement sans ressources.
        if std::env::var_os("CI").is_some() {
            panic!("compilation des ressources Windows impossible : {e}");
        }
        println!("cargo:warning=ressources Windows non embarquées (rc.exe introuvable ?) : {e}");
    }
}
