use super::mask::mask_secrets;

#[test]
fn masking_table() {
    let jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0In0.dBjftJeZ4CVPmB92K27uhbUJU1p1r_wW1gFWFOEjXk";
    let cases: Vec<(String, &str)> = vec![
        (format!("token {jwt} end"), "token ••••[jwt] end"),
        ("sha 0123456789abcdef0123456789abcdef ok".into(), "sha ••••[hex] ok"),
        ("card 4111111111111111.".into(), "card ••••[num]."),
        ("key sk-ant-api03-abcdefghijklmnopqrstuv".into(), "key ••••[key]"),
        ("sk_live_abcdefghijklmnopqrstuv".into(), "••••[key]"),
        ("gh ghp_abcdefghijklmnopqrstuvwxyz0123".into(), "gh ••••[key]"),
        ("aws AKIAIOSFODNN7EXAMPLE".into(), "aws ••••[key]"),
        ("slack xoxb-1234-abcdefghij".into(), "slack ••••[key]"),
        ("Authorization: Bearer abc.def-ghi_jkl".into(), "Authorization: ••••[sensitive] ••••[redacted]"),
        ("password=hunter22&user=bob".into(), "password=••••[sensitive]&user=bob"),
        (r#"{"access_token": "abc123", "n": 1}"#.into(), r#"{"access_token": "••••[sensitive]", "n": 1}"#),
        ("api_key: 'xyz'".into(), "api_key: '••••[sensitive]'"),
        ("https://x.com/cb?session_id=s3cr3t#top".into(), "https://x.com/cb?session_id=••••[sensitive]#top"),
    ];
    for (input, expected) in cases {
        assert_eq!(mask_secrets(&input), expected, "{input}");
    }
}

#[test]
fn ordinary_text_is_untouched_and_borrowed() {
    for text in ["Tab 12: GitHub — https://github.com/rust-lang", "ref_12345678901234 button \"Save\"", "123456 short id", "The token was revoked."] {
        let out = mask_secrets(text);
        assert!(matches!(out, std::borrow::Cow::Borrowed(_)), "{text} -> {out}");
    }
}
