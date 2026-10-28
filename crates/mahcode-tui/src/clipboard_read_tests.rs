use super::read_via_command;

#[test]
fn read_via_command_returns_clipboard_text() {
    assert_eq!(
        read_via_command("printf", &["clipboard text"]).expect("printf succeeds"),
        "clipboard text"
    );
}
