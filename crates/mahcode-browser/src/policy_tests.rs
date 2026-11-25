use mahcode_core::BrowserSettings;

use super::policy::{BrowserPolicy, DomainPolicy, blocked};

fn policy(allow: &[&str], deny: &[&str]) -> DomainPolicy {
    let own = |l: &[&str]| l.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    DomainPolicy::new(&own(allow), &own(deny))
}

#[test]
fn empty_policy_allows_everything_and_is_inactive() {
    let p = policy(&[], &[]);
    assert!(!p.is_active());
    for url in ["https://bank.example.com", "file:///etc/passwd", "javascript:alert(1)", "example.com"] {
        assert_eq!(p.check(url), Ok(()), "{url}");
    }
}

#[test]
fn domain_rule_table() {
    let p = policy(&["github.com", "*.example.org", "Docs.RS"], &[]);
    let cases = [
        ("https://github.com/x", true),
        ("https://api.github.com/x", true),
        ("https://GITHUB.com:443/", true),
        ("http://user:pw@github.com/", true),
        ("github.com/rust-lang", true),
        ("https://notgithub.com/", false),
        ("https://github.com.evil.net/", false),
        ("https://example.org/", false),
        ("https://a.example.org/", true),
        ("https://a.b.example.org/", true),
        ("https://docs.rs./crate", true),
        ("https://evil.net/?u=github.com", false),
        ("localhost:3000", false),
        ("about:blank", true),
        ("", true),
    ];
    for (url, allowed) in cases {
        assert_eq!(p.check(url).is_ok(), allowed, "{url}");
    }
}

#[test]
fn deny_wins_over_allow_and_names_the_host() {
    let p = policy(&["example.com"], &["bank.example.com"]);
    assert_eq!(p.check("https://www.example.com"), Ok(()));
    assert_eq!(p.check("https://bank.example.com/login"), Err(blocked("bank.example.com")));
    assert_eq!(p.check("https://x.bank.example.com"), Err(blocked("x.bank.example.com")));
    assert_eq!(
        p.check("https://bank.example.com/login").unwrap_err(),
        "blocked by browser.deny_domains/allow_domains: bank.example.com"
    );
}

#[test]
fn deny_only_list_leaves_other_hosts_and_schemes_alone() {
    let p = policy(&[], &["bank.example.com"]);
    assert!(p.is_active());
    assert_eq!(p.check("https://example.com"), Ok(()));
    assert_eq!(p.check("file:///tmp/x.html"), Ok(()));
    assert!(p.check("view-source:https://bank.example.com/").is_err());
    assert!(p.check("blob:https://bank.example.com/uuid").is_err());
}

#[test]
fn non_http_schemes_are_denied_under_an_allow_list() {
    let p = policy(&["example.com"], &[]);
    for url in ["file:///etc/passwd", "javascript:alert(1)", "data:text/html,hi", "chrome://settings"] {
        assert!(p.check(url).is_err(), "{url}");
    }
    assert_eq!(p.check("http://example.com:8080/x"), Ok(()));
}

#[test]
fn ipv6_and_idn_hosts_match_as_written() {
    let p = policy(&["[::1]", "xn--e1afmkfd.xn--p1ai"], &[]);
    assert_eq!(p.check("http://[::1]:8080/"), Ok(()));
    assert_eq!(p.check("https://xn--e1afmkfd.xn--p1ai/"), Ok(()));
    assert!(p.check("https://пример.рф/").is_err());
}

#[test]
fn disabled_tools_accept_claude_and_mahcode_names() {
    let settings = BrowserSettings {
        disabled_tools: vec!["javascript_tool".into(), "browser_network".into(), "console".into(), "nope".into()],
        ..Default::default()
    };
    let p = BrowserPolicy::from_settings(&settings);
    assert!(p.is_disabled("javascript_tool"));
    assert!(p.is_disabled("read_network_requests"));
    assert!(p.is_disabled("read_console_messages"));
    assert!(!p.is_disabled("navigate"));
    assert!(!p.domains.is_active());
}

#[test]
fn backslash_userinfo_trick_does_not_spoof_the_host() {
    let p = DomainPolicy::new(&["bank.com".into()], &[]);
    assert!(p.check(r"https://evil.com\@bank.com/").is_err());
    assert!(p.check(r"https://bank.com\path").is_ok());
    let deny = DomainPolicy::new(&[], &["evil.com".into()]);
    assert!(deny.check(r"https://evil.com\@bank.com/").is_err());
}

#[test]
fn direct_client_policy_keeps_domains_but_separates_disabled_tools() {
    let settings = BrowserSettings {
        disabled_tools: vec!["javascript_tool".into()],
        direct_disabled_tools: vec!["file_upload".into()],
        direct_upload_dirs: Vec::new(),
        allow_domains: vec!["jobs.example.com".into()],
        deny_domains: vec!["bank.example.com".into()],
    };
    let model_policy = BrowserPolicy::from_settings(&settings);
    assert!(model_policy.is_disabled("javascript_tool"));
    assert!(!model_policy.is_disabled("file_upload"));

    let direct_policy = model_policy.for_direct_client();
    assert!(!direct_policy.is_disabled("javascript_tool"));
    assert!(direct_policy.is_disabled("file_upload"));
    assert!(direct_policy.domains.check("https://jobs.example.com/apply").is_ok());
    assert!(direct_policy.domains.check("https://bank.example.com/").is_err());
}

#[test]
fn direct_upload_dirs_allowlist_and_fail_closed() {
    let root = tempfile::tempdir().unwrap();
    let allowed_dir = root.path().join("cv");
    let outside_dir = root.path().join("secrets");
    std::fs::create_dir(&allowed_dir).unwrap();
    std::fs::create_dir(&outside_dir).unwrap();
    let cv = allowed_dir.join("resume.pdf");
    let secret = outside_dir.join("id_rsa");
    std::fs::write(&cv, b"pdf").unwrap();
    std::fs::write(&secret, b"key").unwrap();

    // Empty allowlist fails closed.
    let empty_policy = BrowserPolicy::from_settings(&BrowserSettings::default());
    assert!(empty_policy.check_direct_upload_paths(&[cv.to_string_lossy().into()]).is_err());

    let policy = BrowserPolicy::from_settings(&BrowserSettings {
        direct_upload_dirs: vec![allowed_dir.to_string_lossy().into()],
        ..Default::default()
    })
    .for_direct_client();

    // Allowed regular file returns canonical path.
    let ok = policy.check_direct_upload_paths(&[cv.to_string_lossy().into()]).unwrap();
    assert_eq!(ok, vec![std::fs::canonicalize(&cv).unwrap().to_string_lossy().into_owned()]);

    // Outside file, directory, and relative path are all denied.
    assert!(policy.check_direct_upload_paths(&[secret.to_string_lossy().into()]).is_err());
    assert!(policy.check_direct_upload_paths(&[allowed_dir.to_string_lossy().into()]).is_err());
    assert!(policy.check_direct_upload_paths(&["resume.pdf".into()]).is_err());

    // Symlink inside allowlisted dir pointing outside is denied after canonicalization.
    #[cfg(unix)]
    {
        let escape = allowed_dir.join("escape.pdf");
        std::os::unix::fs::symlink(&secret, &escape).unwrap();
        assert!(policy.check_direct_upload_paths(&[escape.to_string_lossy().into()]).is_err());
    }
}
