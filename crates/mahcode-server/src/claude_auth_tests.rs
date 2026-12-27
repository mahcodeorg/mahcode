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

#[test]
fn extract_setup_token_strips_ansi_and_finds_token() {
    let raw = "Opening browser...\n\x1b[32msk-ant-oat01-AbCdEf1234567890_xyz-9876543210\x1b[0m\r\nDone!\n";
    assert_eq!(
        extract_setup_token(raw).as_deref(),
        Some("sk-ant-oat01-AbCdEf1234567890_xyz-9876543210")
    );
    assert_eq!(extract_setup_token("no token here"), None);
    assert_eq!(extract_setup_token("sk-ant-oat01-short"), None);
    // Streaming waits for a delimiter when eof=false so partial chunks aren't truncated.
    assert_eq!(
        extract_setup_token_streaming("sk-ant-oat01-AbCdEf1234567890_xyz-9876543210", false),
        None
    );
    assert_eq!(
        extract_setup_token_streaming("sk-ant-oat01-AbCdEf1234567890_xyz-9876543210\n", false).as_deref(),
        Some("sk-ant-oat01-AbCdEf1234567890_xyz-9876543210")
    );
}
