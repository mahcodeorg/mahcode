use super::{LIMIT, escape, render, utf16_len};

fn body(markdown: &str) -> String {
    let parts = render("🦊", "Fox", markdown);
    assert_eq!(parts.len(), 1);
    parts[0]
        .html
        .strip_prefix("🦊 <b>Fox</b>\n")
        .expect("header")
        .to_string()
}

#[test]
fn markdown_becomes_telegram_formatting() {
    assert_eq!(
        body("**bold** _it_ ~~no~~ `a<b` [site](https://x.y/?a=1&b=2)"),
        "<b>bold</b> <i>it</i> <s>no</s> <code>a&lt;b</code> <a href=\"https://x.y/?a=1&amp;b=2\">site</a>"
    );
    assert_eq!(body("# Title\n\ntext"), "<b>Title</b>\n\ntext");
    assert_eq!(
        body("```rust\nif a < b {}\n```"),
        "<pre>if a &lt; b {}</pre>"
    );
    assert_eq!(body("- one\n- two\n\nend"), "• one\n• two\n\nend");
    assert_eq!(body("1. one\n2. two"), "1. one\n2. two");
}

#[test]
fn tables_and_unsafe_links_degrade_to_text() {
    assert_eq!(body("| a | b |\n|---|---|\n| 1 | 2 |"), "a | b\n1 | 2");
    assert_eq!(body("[f](src/main.rs)"), "f (src/main.rs)");
    assert_eq!(body("<script>x</script>"), "&lt;script&gt;x&lt;/script&gt;");
}

#[test]
fn name_and_emoji_are_escaped() {
    let parts = render("🦊", "<b>&\"", "hi");
    assert!(
        parts[0]
            .html
            .starts_with("🦊 <b>&lt;b&gt;&amp;&quot;</b>\n")
    );
    assert_eq!(parts[0].plain, "🦊 <b>&\"\nhi");
    assert_eq!(escape("a>b"), "a&gt;b");
}

#[test]
fn long_text_splits_with_a_header_and_balanced_tags_in_each_part() {
    // Astral characters count as two, like Telegram counts them.
    let markdown = format!(
        "**{}**\n\n```\n{}```",
        "😀 ".repeat(3000),
        "line\n".repeat(900)
    );
    let parts = render("🦊", "Fox", &markdown);
    assert!(parts.len() >= 3, "{}", parts.len());
    let mut text = String::new();
    for part in &parts {
        assert!(utf16_len(&part.plain) <= LIMIT);
        assert!(part.html.starts_with("🦊 <b>Fox</b>\n"));
        for tag in ["b", "pre"] {
            assert_eq!(
                part.html.matches(&format!("<{tag}>")).count(),
                part.html.matches(&format!("</{tag}>")).count()
            );
        }
        text.push_str(part.plain.strip_prefix("🦊 Fox\n").unwrap());
    }
    assert_eq!(text.matches('😀').count(), 3000);
    assert_eq!(text.matches("line").count(), 900);
}

#[test]
fn endless_answers_are_cut_with_a_notice() {
    let parts = render("🦊", "Fox", &"word ".repeat(20_000));
    assert_eq!(parts.len(), 10);
    assert!(parts[9].plain.ends_with("the rest is in mahcode."));
    assert!(parts.iter().all(|p| utf16_len(&p.plain) <= LIMIT));
}
