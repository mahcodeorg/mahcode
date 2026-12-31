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
