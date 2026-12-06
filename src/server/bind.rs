//! Ouverture du socket d'écoute.

use litemcp::http::BoundServer;
use litemcp::prelude::ServerBuilder;

/// Écoute sur `host:port`, ou sur le premier port libre de 23080..=23099 sur `host`.
pub fn bind(builder: ServerBuilder, host: &str, port: Option<u16>) -> std::io::Result<BoundServer> {
    match port {
        Some(port) => builder.bind(&format!("{host}:{port}")),
        None => {
            if host == "127.0.0.1" || host.is_empty() {
                return builder.bind_default();
            }
            for p in 23080u16..=23099 {
                if let Ok(listener) = std::net::TcpListener::bind((host, p)) {
                    drop(listener);
                    return builder.bind(&format!("{host}:{p}"));
                }
            }
            builder.bind_default()
        }
    }
}
