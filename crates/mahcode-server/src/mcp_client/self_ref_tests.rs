use std::collections::BTreeMap;

use super::*;

fn http(name: &str, url: &str) -> McpServerConfig {
    McpServerConfig {
        family: "claude".into(),
        name: name.into(),
        source: "claude user".into(),
        project_local: false,
        enabled: true,
        transport: ServerTransport::Http {
            url: url.into(),
            headers: BTreeMap::new(),
        },
    }
}

#[test]
fn loopback_urls_to_our_port_and_path_are_self() {
    for url in [
        "http://127.0.0.1:4040/api/mcp",
        "http://localhost:4040/api/mcp/",
        "http://[::1]:4040/api/mcp",
        "http://127.0.0.2:4040/api/mcp",
    ] {
        assert!(is_self_url(url, 4040), "{url}");
    }
    for url in [
        "http://127.0.0.1:4041/api/mcp",
        "http://127.0.0.1:4040/other",
        "https://mahcode.example.com/api/mcp",
        "http://10.0.0.5:4040/api/mcp",
        "not a url",
    ] {
        assert!(!is_self_url(url, 4040), "{url}");
    }
}

#[test]
fn self_references_become_statuses_and_remote_ones_stay() {
    let configs = vec![
        http("local-mahcode", "http://127.0.0.1:4040/api/mcp"),
        http("remote-mahcode", "https://mahcode.example.com/api/mcp"),
    ];
    let mut statuses = Vec::new();
    let kept = drop_self_references(configs.clone(), &mut statuses, Some(4040));
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].name, "remote-mahcode");
    assert_eq!(statuses.len(), 1);
    assert_eq!(statuses[0].name, "local-mahcode");
    assert_eq!(statuses[0].status, SELF_REFERENCE);

    let mut none = Vec::new();
    assert_eq!(drop_self_references(configs, &mut none, None).len(), 2);
    assert!(none.is_empty(), "unknown port keeps everything");
}
