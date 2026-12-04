use super::*;

#[test]
fn clean_token_trims_and_rejects_blank_or_spaced() {
    assert_eq!(clean_token("  sk-ant-oat01-abc\n").as_deref(), Some("sk-ant-oat01-abc"));
    assert_eq!(clean_token("   "), None);
    assert_eq!(clean_token("two words"), None);
}

#[test]
fn pick_token_prefers_cli_variable_then_alias() {
    assert_eq!(pick_token(Some("a"), Some("b")).as_deref(), Some("a"));
    assert_eq!(pick_token(Some(""), Some("b")).as_deref(), Some("b"));
    assert_eq!(pick_token(None, None), None);
}

#[test]
fn parse_shell_output_ignores_profile_noise() {
    let out = format!("welcome banner\n{BEGIN}\n\nsk-alias\n{END}trailing");
    assert_eq!(parse_shell_output(&out).as_deref(), Some("sk-alias"));
    let out = format!("{BEGIN}\nsk-cli\nsk-alias\n{END}");
    assert_eq!(parse_shell_output(&out).as_deref(), Some("sk-cli"));
    let out = format!("{BEGIN}\n\n\n{END}");
    assert_eq!(parse_shell_output(&out), None);
    assert_eq!(parse_shell_output("no markers"), None);
}
