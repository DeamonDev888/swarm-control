use crate::harness::start;
use crate::rpc::rpc;
use serde_json::json;

#[test]
fn exposes_the_eight_tools() {
    let h = start(&[]);
    let resp = rpc(&h, "tools/list", None, json!({}));
    let mut names: Vec<String> = resp["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "agent_config",
            "agent_resident",
            "autoclaw_profile",
            "create_agent",
            "delete_agent",
            "list_agents",
            "run_agent",
            "run_control"
        ]
    );
}
