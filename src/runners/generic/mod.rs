//! Runner générique décrit en JSON (PLAN §4.5) : commande, livraison du prompt, reprise
//! de session, modèle, extraction de la session — pour opencode, kilo, gemini, qwen, puis
//! cline, openclaw, grokbot, sans recompiler swarm-control.

pub mod exec;
pub mod registry;
pub mod spec;

pub use exec::run;
pub use registry::resolve;
pub use spec::RunnerSpec;
