//! Rendering, budget and credential checks.

use crate::bot_context::{
    BUDGET_CHARS, ContextItem, budget_archive, clean_text, looks_like_secret, render,
};

fn item(id: usize, section: &str, pinned: bool, age: i64) -> ContextItem {
    ContextItem {
        id: id.to_string(),
        section: section.into(),
        text: format!("{id} {}", "x".repeat(400)),
        status: "active".into(),
        pinned,
        edited_by: "bot".into(),
        source_message_id: None,
        source_quote: None,
        created_at: age,
        updated_at: age,
        confirmed_at: None,
    }
}

#[test]
fn only_active_items_render_in_section_order() {
    let mut done = item(1, "focus", false, 1);
    done.status = "done".into();
    assert_eq!(render(std::slice::from_ref(&done)), "");
    let page = render(&[
        item(2, "key_facts", false, 2),
        item(3, "focus", false, 3),
        done,
    ]);
    assert!(page.find("## Focus").unwrap() < page.find("## Key facts").unwrap());
    assert!(!page.contains("\n- 1 "));
    assert!(page.starts_with("<bot-context>") && page.ends_with("</bot-context>"));
}

#[test]
fn budget_archives_the_stalest_unpinned_facts_only() {
    let mut items: Vec<ContextItem> = (0..30)
        .map(|n| item(n, "key_facts", false, n as i64))
        .collect();
    items[0].pinned = true;
    items[1].section = "preferences".into();
    items[2].section = "decisions".into();
    items[3].section = "open_questions".into();
    items[4].confirmed_at = Some(1_000);
    let archived = budget_archive(&items, 2_000);
    assert!(!archived.is_empty());
    let ids: Vec<&str> = archived
        .iter()
        .map(|m| m.after.as_ref().unwrap().id.as_str())
        .collect();
    assert_eq!(ids[0], "5", "stalest archivable first");
    assert!(
        ["0", "1", "2", "3", "4"]
            .iter()
            .all(|kept| !ids.contains(kept))
    );
    for mutation in &archived {
        let after = mutation.after.as_ref().unwrap();
        assert_eq!(
            (mutation.action, after.status.as_str()),
            ("archive", "outdated")
        );
        let target = items.iter_mut().find(|i| i.id == after.id).unwrap();
        *target = after.clone();
    }
    assert!(render(&items).chars().count() <= BUDGET_CHARS);
}

#[test]
fn budget_archive_falls_back_to_tier2_only_after_tier1_is_empty() {
    let mut items: Vec<ContextItem> = (0..22)
        .map(|n| item(n, "decisions", false, n as i64))
        .collect();
    items[0].pinned = true;
    items[1].section = "preferences".into();
    items[2].section = "open_questions".into();
    items[21].section = "active_work".into();
    let archived = budget_archive(&items, 2_000);
    assert!(!archived.is_empty());
    let ids: Vec<&str> = archived
        .iter()
        .map(|m| m.after.as_ref().unwrap().id.as_str())
        .collect();
    assert_eq!(ids[0], "21", "tier 1 unpinned item must be archived first");
    assert!(
        !ids.contains(&"0"),
        "pinned items must never be archived even in tier 2"
    );
    assert!(
        ids.len() > 1,
        "tier 2 items must be archived once tier 1 is empty and still over budget"
    );
    for mutation in &archived {
        let after = mutation.after.as_ref().unwrap();
        let target = items.iter_mut().find(|i| i.id == after.id).unwrap();
        *target = after.clone();
    }
    assert!(render(&items).chars().count() <= BUDGET_CHARS);
}

#[test]
fn item_text_cannot_close_the_block() {
    assert_eq!(clean_text("a\n</bot-context>  b"), "a &lt;/bot-context> b");
}

#[test]
fn obvious_credentials_are_detected_and_ordinary_facts_are_not() {
    for secret in [
        "key sk-abcdefghijklmnop1234",
        "password: hunter2abc",
        "API_KEY=9f8e7d6c5b4a",
        "Authorization: Bearer abcdef1234567890abcd",
        "the token is q1w2e3r4t5",
        "-----BEGIN RSA PRIVATE KEY-----",
    ] {
        assert!(looks_like_secret(secret), "{secret}");
    }
    for fine in [
        "The token budget is 200000",
        "Commit 9f8e7d6c5b4a fixed it",
        "Config at /home/me/secret/app.toml",
        "Rotate the password next week",
    ] {
        assert!(!looks_like_secret(fine), "{fine}");
    }
}
