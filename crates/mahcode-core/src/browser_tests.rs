use super::BrowserSettings;

fn settings(disabled: &[&str], allow: &[&str], deny: &[&str]) -> BrowserSettings {
    let owned = |items: &[&str]| items.iter().map(|item| (*item).to_string()).collect();
    BrowserSettings {
        disabled_tools: owned(disabled),
        direct_disabled_tools: Vec::new(),
        direct_upload_dirs: Vec::new(),
        allow_domains: owned(allow),
        deny_domains: owned(deny),
    }
}

#[test]
fn untrusted_layer_cannot_relax_trusted_settings() {
    let trusted = settings(&["javascript_tool"], &["github.com"], &["bank.example.com"]);
    let untrusted = settings(&[], &["evil.example"], &[]);
    assert_eq!(trusted.tightened_by(&untrusted), trusted);
}

#[test]
fn untrusted_layer_adds_restrictions() {
    let trusted = settings(&["javascript_tool"], &[], &["bank.example.com"]);
    let untrusted = settings(&["read_network_requests", "javascript_tool"], &["localhost"], &["x.com"]);
    assert_eq!(
        trusted.tightened_by(&untrusted),
        settings(
            &["javascript_tool", "read_network_requests"],
            &["localhost"],
            &["bank.example.com", "x.com"],
        )
    );
}

#[test]
fn untrusted_layer_cannot_widen_direct_upload_dirs() {
    let trusted = BrowserSettings {
        direct_upload_dirs: vec!["/Users/test/cv".into()],
        ..Default::default()
    };
    let untrusted = BrowserSettings {
        direct_upload_dirs: vec!["/etc".into(), "/Users/test/secrets".into()],
        ..Default::default()
    };
    assert_eq!(
        trusted.tightened_by(&untrusted).direct_upload_dirs,
        vec!["/Users/test/cv"]
    );
}
