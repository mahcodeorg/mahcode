use super::*;

#[test]
fn session_card_mcp_row_matches_other_rows_in_normal_case() {
    let mut h = Harness::new("card-mcp-row", WIDE);
    h.open("plain");

    assert!(
        h.shows("session-card-mcp"),
        "session card should render session-card-mcp row"
    );
    let label = h.text("session-card-mcp");
    assert!(
        label.contains("MCP servers"),
        "MCP row should use normal-case 'MCP servers', got: {label:?}"
    );

    // Same horizontal columns as the other rows (e.g. session-card-changes).
    let changes = h.rect("session-card-changes").expect("changes row");
    let mcp = h.rect("session-card-mcp").expect("mcp row");
    assert!(
        (changes[0] - mcp[0]).abs() < 1.0 && (changes[2] - mcp[2]).abs() < 1.0,
        "MCP row should align with other rows: changes={changes:?} mcp={mcp:?}"
    );
}

#[test]
fn phone_sheet_rows_are_40px_while_floating_card_stays_32px() {
    let mut phone = Harness::new("card-phone-row-h", PHONE);
    phone.open("plain");
    phone.click("overview-toggle");
    for key in [
        "session-card-changes",
        "session-card-subagents",
        "session-card-mcp",
    ] {
        let r = phone.rect(key).unwrap_or_else(|| panic!("missing {key}"));
        assert!(
            r[3] >= 40.0,
            "phone sheet row {key} should be at least 40 px tall, got {}",
            r[3]
        );
    }

    let mut wide = Harness::new("card-wide-row-h", WIDE);
    wide.open("plain");
    let r = wide.rect("session-card-changes").expect("wide changes row");
    assert!(
        r[3] < 36.0,
        "floating card row should stay 32 px tall, got {}",
        r[3]
    );
}
