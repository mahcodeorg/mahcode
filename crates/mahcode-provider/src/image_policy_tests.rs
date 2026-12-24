use mahcode_core::model::{ImageAttachment, Message, SessionId};

use crate::image_policy::{MAX_HISTORY_IMAGES, image_message_indices};

fn tool_with_image(session: SessionId) -> Message {
    let mut message = Message::tool(session, "call", "shot", false);
    message.tool_results[0].images.push(ImageAttachment {
        media_type: "image/png".into(),
        data: "AAAA".into(),
    });
    message
}

#[test]
fn keeps_only_the_newest_image_messages() {
    let session = SessionId::new();
    let mut messages = vec![Message::user(session, "go")];
    for _ in 0..5 {
        messages.push(tool_with_image(session));
        messages.push(Message::tool(session, "c", "text only", false));
    }
    let kept = image_message_indices(&messages);
    assert_eq!(kept.len(), MAX_HISTORY_IMAGES);
    assert!(kept.contains(&9));
    assert!(kept.contains(&7));
    assert!(kept.contains(&5));
    assert!(!kept.contains(&3));
}

#[test]
fn ignores_messages_without_images() {
    let session = SessionId::new();
    let messages = vec![
        Message::user(session, "hi"),
        Message::tool(session, "c", "plain", false),
    ];
    assert!(image_message_indices(&messages).is_empty());
}

#[test]
fn text_only_messages_replace_images_with_a_note() {
    let session = SessionId::new();
    let messages = vec![Message::user(session, "go"), tool_with_image(session)];
    let stripped = crate::image_policy::text_only_messages(&messages, "glm-5");
    let note = crate::image_policy::omitted_images_note(1, "glm-5");
    assert_eq!(stripped[0].content, "go");
    assert!(stripped[1].tool_results[0].images.is_empty());
    assert_eq!(stripped[1].tool_results[0].output, format!("shot\n{note}"));
    assert_eq!(stripped[1].content, format!("shot\n{note}"));
    assert_eq!(
        note,
        "[1 image(s) omitted: model glm-5 has no image input. Rely on the text of this result; inspect a web page with browser_read_page / browser_find / browser_get_page_text.]"
    );
}
