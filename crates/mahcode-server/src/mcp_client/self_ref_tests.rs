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

fn stdio(name: &str, command: &str, args: &[&str], env: &[(&str, &str)]) -> McpServerConfig {
    McpServerConfig {
        transport: ServerTransport::Stdio {
            command: command.into(),
            args: args.iter().map(|a| a.to_string()).collect(),
            env: env.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
            cwd: None,
        },
        ..http(name, "")
    }
}

fn daemon(home: &std::path::Path, port: u16) -> Daemon {
    Daemon {
        port,
        data_dir: home.join(".local/share/mahcode"),
        home: Some(home.to_path_buf()),
        exe: Some("/opt/bin/mahcode".into()),
    }
}

#[test]
fn own_stdio_and_http_entries_are_dropped() {
    let home = tempfile::tempdir().unwrap();
    let daemon = daemon(home.path(), 4040);
    for config in [
        stdio("local-mahcode", "/opt/bin/mahcode", &["mcp", "serve"], &[]),
        stdio("local-mahcode", "mc", &["mcp", "serve", "--port", "4040"], &[]),
        http("local-mahcode", "http://127.0.0.1:4040/api/mcp"),
    ] {
        let mut statuses = Vec::new();
        assert!(drop_self_references(vec![config], &mut statuses, Some(&daemon)).is_empty());
        assert!(statuses.is_empty(), "the built-in row stands for it");
    }
    let mut statuses = Vec::new();
    let other_name = http("mahcode", "http://localhost:4040/api/mcp");
    assert!(drop_self_references(vec![other_name], &mut statuses, Some(&daemon)).is_empty());
    assert_eq!(statuses[0].status, SELF_REFERENCE);
}

#[test]
fn relay_other_daemons_and_other_servers_are_kept() {
    let home = tempfile::tempdir().unwrap();
    let daemon = daemon(home.path(), 4040);
    let configs = vec![
        stdio("relay", "mahcode", &["mcp", "serve", "--relay", "laptop"], &[]),
        stdio("other-port", "mahcode", &["mcp", "serve", "--port=5000"], &[]),
        stdio("other-data", "mahcode", &["mcp", "serve"], &[("MAHCODE_DATA_DIR", "/srv/other")]),
        stdio("not-us", "okx", &["mcp", "serve"], &[]),
        http("remote", "https://mahcode.example.com/api/mcp"),
    ];
    let mut statuses = Vec::new();
    let kept = drop_self_references(configs.clone(), &mut statuses, Some(&daemon));
    assert_eq!(kept.len(), configs.len());
    assert!(statuses.is_empty());
    assert_eq!(
        drop_self_references(configs, &mut statuses, None).len(),
        5,
        "unknown port keeps everything"
    );
}

#[test]
fn the_configured_port_decides_and_a_foreign_local_mahcode_is_renamed() {
    let home = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(home.path().join(".config/mahcode")).unwrap();
    std::fs::write(home.path().join(".config/mahcode/config.toml"), "server_port = 5000\n").unwrap();
    let entry = stdio("local-mahcode", "mahcode", &["mcp", "serve"], &[]);
    assert!(daemon(home.path(), 5000).is_self(&entry.transport));
    let mut statuses = Vec::new();
    let kept = drop_self_references(vec![entry], &mut statuses, Some(&daemon(home.path(), 4040)));
    assert_eq!(kept[0].name, "local-mahcode-external");
}
