//! Serveur MCP LiteMCP : construction, écoute, annonce.

mod auth;
mod banner;
mod bind;
mod builder;

pub(crate) use auth::{authorized, check_exposure, guard, token};
pub(crate) use banner::{ASCII_BANNER, AgentBanner, announce_agent_startup};

use std::path::Path;

/// Construit le serveur, l'annonce sur stderr, puis sert jusqu'à l'arrêt.
pub fn serve(
    name: &str,
    host: &str,
    port: Option<u16>,
    workspace: &Path,
    no_banner: bool,
) -> std::io::Result<()> {
    let token = auth::token();
    auth::check_exposure(host, token.as_deref()).map_err(std::io::Error::other)?;
    let builder = auth::guard(builder::build(name), token.as_deref());
    let bound = bind::bind(builder, host, port)?;
    banner::announce_with_options(name, &bound.local_addr()?.to_string(), workspace, no_banner);
    bound.serve()
}
