//! Agents **autoclaw** (AutoClaw, Z.AI) : un agent = un **profil AutoClaw** (dossier de
//! données = un compte), que swarm-control crée, adopte, lance, surveille et arrête comme
//! les lanceurs du harnais multi-profils ; ses tours tournent sur le moteur `zcode` embarqué,
//! en mode headless et isolé par agent.
//!
//! - Profil : `<ws>/agents/<nom>/.autoclaw/{prompt.md, settings.json, zcode/, credential-secret}`
//!   (aucun secret en clair : les identifiants du moteur sont chiffrés avec `credential-secret`).
//! - Fenêtre du profil : `~/AutoClaw-profils/<nom>` (ou `AUTOCLAW_PROFILES_ROOT`), lancée avec
//!   `ZWORK_USER_DATA` (`launch`), repérée parmi les processus vivants (`instances`).
//! - Tour : `AutoClaw2 zcode.cjs -p <prompt> --cwd … --mode … --resume <session> --json`
//!   (`runners::autoclaw`).
//! - Connexion du moteur : `auth login --runner autoclaw --agent <nom>` (`auth`).

pub mod auth;
pub mod configs;
pub mod create;
pub mod delete;
pub mod engine;
pub mod harness;
pub mod instances;
pub mod launch;
pub mod profile;
pub mod settings;
pub mod update;

/// Insigne public du harnais (MCP Control : carte du runner).
pub const LABEL: &str = "AutoClaw (Z.AI)";

/// Agent autoclaw par défaut quand aucun n'est nommé (`auth login --runner autoclaw`).
pub const DEFAULT_AGENT: &str = "autoclaw";
