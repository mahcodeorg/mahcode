use super::*;

#[test]
fn removes_the_data_url_line_and_keeps_the_rest() {
    let text = "[Image: /a.png (image/png, 3 bytes)]\n\n[Data URL: data:image/png;base64,iVBORw0KGgo=]\n";
    assert_eq!(
        strip_image_data_urls(text),
        format!("[Image: /a.png (image/png, 3 bytes)]\n\n{REMOVED_IMAGE_DATA_NOTE}\n")
    );
}

#[test]
fn removes_several_and_a_cut_off_one() {
    let text = "[Data URL: data:image/png;base64,AAAA]\nmiddle\n[Data URL: data:image/jpeg;base64,BBBB";
    assert_eq!(
        strip_image_data_urls(text),
        format!("{REMOVED_IMAGE_DATA_NOTE}\nmiddle\n{REMOVED_IMAGE_DATA_NOTE}")
    );
}

#[test]
fn leaves_source_code_and_inline_mentions_alone() {
    for text in [
        "out.push_str(\"[Data URL: data:{};base64,{}]\")",
        "12: [Data URL: data:image/png;base64,AAAA]",
        "[Data URL: data:{};base64,{}]",
        "[Data URL: data:image/png;base64,AAAA and more",
        "plain output",
    ] {
        assert!(matches!(strip_image_data_urls(text), Cow::Borrowed(_)), "{text}");
    }
}
