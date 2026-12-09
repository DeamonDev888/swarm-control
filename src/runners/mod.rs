//! Exécution d'un agent : Claude Code, Hermes ou Antigravity, avec reprise de session.
//!
//! Cycle commun (`prepare` puis `execute`) :
//! 1. résoudre l'agent et réserver le run dans le registre ;
//! 2. reprendre la dernière session de l'agent (`autoResume`) ;
//! 3. lancer le CLI (`claude/`, `hermes/` ou `antigravity/`), enregistrer la session rendue ;
//! 4. session reprise invalide : l'oublier et relancer à neuf, une fois.

mod antigravity;
mod autoclaw;
mod claude;
mod end;
mod execute;
pub mod generic;
mod grokbot;
mod guard;
mod hermes;
mod opencode;
mod prepare;
mod request;
mod result;
mod session;
mod text;

pub use execute::execute;
pub use prepare::prepare;
pub use request::RunRequest;
pub use result::RunResult;
