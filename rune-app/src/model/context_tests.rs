use super::context::{
    BotContext, BotContextProgress, PatchContextItem, history_text, parse_change_page,
    progress_fraction, progress_text,
};

#[test]
fn progress_fraction_and_text_match_web() {
    assert_eq!(progress_fraction(None), 0.0);
    let p = BotContextProgress {
        stage: "extracting".into(),
        chunk: 2,
        chunks: 5,
        retry: None,
        queued: false,
    };
    let frac = progress_fraction(Some(&p));
    assert!((frac - 0.26).abs() < 1e-4, "{frac}");
    assert_eq!(progress_text(Some(&p)), "Extracting facts · part 2 of 5");

    let mut queued = p.clone();
    queued.queued = true;
    assert_eq!(
        progress_text(Some(&queued)),
        "Extracting facts · part 2 of 5 · Waiting for a free slot"
    );
}

#[test]
fn history_text_handles_empty_and_partial() {
    assert_eq!(history_text(None, Some(10)), None);
    assert_eq!(history_text(Some(0), Some(0)), None);
    assert_eq!(
        history_text(Some(40), Some(120)).as_deref(),
        Some("Read 40 of 120 messages (33%)")
    );
    assert_eq!(
        history_text(Some(1), Some(1)).as_deref(),
        Some("Read 1 of 1 message (100%)")
    );
}

#[test]
fn bot_context_parses_nullable_fields_and_pages() {
    let raw = r#"{
        "enabled": true,
        "building": false,
        "version": 4,
        "updated_at": null,
        "last_error": null,
        "updating": false,
        "pending_messages": 2,
        "rendered": "Focus: ship",
        "rendered_chars": 11,
        "budget_chars": 4000,
        "items": [{
            "id": "i1",
            "section": "focus",
            "text": "Ship release",
            "status": "active",
            "pinned": true,
            "edited_by": "user",
            "source_message_id": null,
            "source_quote": null,
            "created_at": 1000,
            "updated_at": 2000,
            "confirmed_at": null
        }]
    }"#;
    let ctx: BotContext = serde_json::from_str(raw).unwrap();
    assert!(ctx.enabled);
    assert_eq!(ctx.version, 4);
    assert_eq!(ctx.items.len(), 1);
    assert!(ctx.items[0].pinned);
    assert_eq!(ctx.items[0].edited_by, "user");

    let page_unpaged = parse_change_page(r#"{"changes":[]}"#).unwrap();
    assert!(!page_unpaged.paged);
    let page_paged = parse_change_page(r#"{"changes":[],"next_cursor":"c1"}"#).unwrap();
    assert!(page_paged.paged);
    assert_eq!(page_paged.next_cursor.as_deref(), Some("c1"));
}

#[test]
fn patch_empty_check() {
    assert!(PatchContextItem::default().is_empty());
    let p = PatchContextItem {
        pinned: Some(true),
        ..Default::default()
    };
    assert!(!p.is_empty());
}
