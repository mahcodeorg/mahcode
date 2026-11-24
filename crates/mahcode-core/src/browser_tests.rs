use super::BrowserSettings;

fn settings(disabled: &[&str], allow: &[&str], deny: &[&str]) -> BrowserSettings {
    let owned = |items: &[&str]| items.iter().map(|item| (*item).to_string()).collect();
    BrowserSettings {
        disabled_tools: owned(disabled),
        direct_disabled_tools: Vec::new(),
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
