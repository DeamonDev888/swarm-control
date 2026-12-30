//! Contrat avec LiteMCP, vu d'un autre programme (MCP Control, un harnais) : une instance
//! se trouve par le registre d'annonces et répond aux deux générations de clients.

use crate::harness::start;
use litemcp::client::Client;
use litemcp::registry::announcements_in;
use std::collections::BTreeSet;
use std::time::Duration;

#[test]
fn une_instance_se_decouvre_et_parle_aux_deux_generations_de_clients() {
    let h = start(&[]);
    let found = announcements_in(&h.root().join("litemcp-registry"));
    let [instance] = found.as_slice() else { panic!("une annonce attendue : {found:?}") };
    assert_eq!(instance.name, "swarm-control-1");
    assert_eq!(instance.addr.port(), h.port);
    assert_eq!(instance.version.as_deref(), Some(env!("CARGO_PKG_VERSION")));

    let client =
        || Client::new(instance.url()).total_timeout(Duration::from_secs(30)).keep_alive(true);
    let tools = |client: &Client| -> BTreeSet<String> {
        client.list_tools().unwrap()["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|tool| tool["name"].as_str().unwrap().to_string())
            .collect()
    };
    let (modern, legacy) = (client(), client().legacy(true));
    let seen = tools(&modern);
    assert!(seen.contains("list_agents"), "{seen:?}");
    assert_eq!(seen, tools(&legacy), "mêmes outils pour les deux générations");
    for client in [&modern, &legacy] {
        let agents = client.call_tool("list_agents", serde_json::json!({})).unwrap();
        assert!(agents.is_object(), "{agents}");
    }
}
