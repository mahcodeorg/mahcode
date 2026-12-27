use super::*;

fn split_up(markdown: &str) -> Vec<String> {
    blocks(None, markdown)
        .unwrap()
        .into_iter()
        .map(|block| match block {
            Block::Text(part) => part.html,
            Block::Image(image) => format!("[{}|{}]", image.alt, image.url),
        })
        .collect()
}

#[test]
fn text_and_images_keep_their_order_and_formatting() {
    assert_eq!(
        split_up(
            "**Before ![one](/a.png) after**\n\n![`two` words](<https://x.test/b c.png>)\nend"
        ),
        [
            "<b>Before</b>",
            "[one|/a.png]",
            "<b>after</b>",
            "[two words|https://x.test/b c.png]",
            "end"
        ]
    );
    // Only images, in a list and a linked badge: no empty messages.
    assert_eq!(
        split_up("- ![a](/a.png)\n- ![b](/b.png)\n\n1. [![c](/c.png)](https://x.test)"),
        ["[a|/a.png]", "[b|/b.png]", "[c|/c.png]"]
    );
}

#[test]
fn code_holds_no_images() {
    let code = "`![a](/a.png)`\n\n```\n![b](/b.png)\n```\n\n    ![c](/c.png)";
    assert!(blocks(None, code).is_none());
    assert!(blocks(None, "[a link](/a.png) and \\![no](/b.png)").is_none());
    let mixed = split_up(&format!("{code}\n\n![real](/r.png)"));
    assert_eq!(mixed.len(), 2);
    assert!(mixed[0].contains("![b](/b.png)"), "{mixed:?}");
    assert_eq!(mixed[1], "[real|/r.png]");
}

#[test]
fn long_text_is_split_around_images_and_cut_once() {
    let long = "word ".repeat(1500);
    let parts = split_up(&format!("{long}\n\n![a](/a.png)\n\n{long}"));
    assert_eq!(parts.len(), 5);
    assert_eq!(parts[2], "[a|/a.png]");

    let huge = "word ".repeat(10_000);
    let parts = blocks(Some(("x", "Fox")), &format!("{huge}![a](/a.png) tail")).unwrap();
    assert_eq!(parts.len(), MAX_PARTS);
    let Some(Block::Text(last)) = parts.last() else {
        panic!("text last")
    };
    assert!(last.plain.ends_with("the rest is in mahcode."));
    assert!(last.plain.starts_with("x Fox\n") && utf16_len(&last.plain) <= LIMIT);
}

#[test]
fn a_windows_image_path_keeps_its_separators() {
    let markdown = r"![a](C:\me\.cache\_out\a.png) ![b](<C:\my files\.x\b.png>)";
    for (read, written) in [
        (r"C:\me.cache_out\a.png", r"C:\me\.cache\_out\a.png"),
        (r"C:\my files.x\b.png", r"C:\my files\.x\b.png"),
    ] {
        assert_eq!(super::drive_path_as_written(markdown, read).as_deref(), Some(written));
    }
    assert_eq!(super::drive_path_as_written(markdown, "/me.cache/a.png"), None);
}
