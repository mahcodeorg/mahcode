//! Regression tests for transcript mouse routing.

use super::*;

fn theme() -> TuiTheme {
    TuiTheme::dark()
}

fn renderer() -> MarkdownRenderer {
    MarkdownRenderer::new()
}

#[test]
fn clicking_subagent_card_returns_its_persisted_child_session_id() {
    let child_session_id = mahcode_core::SessionId::new();
    let mut card = ToolCardState::subagent("typescript-coder", "Update the UI");
    card.subagent_session_id = Some(child_session_id);
    let mut state = TranscriptState::new();
    state.push(TranscriptItem::Assistant {
        content: String::new(),
        thinking: None,
        tools: vec![card],
        duration: None,
    });

    let mut widget = TranscriptWidget {
        state: &mut state,
        theme: &theme(),
        renderer: &renderer(),
        width: 80,
        agent_label: "Code",
        model_label: "WireLLM: Main",
    };
    assert!(matches!(
        widget.handle_click_action(3, 0),
        Some(TranscriptClick::SubagentClicked {
            child_session_id: Some(id),
            ..
        }) if id == child_session_id
    ));
}

#[test]
fn clicking_unlinked_subagent_card_does_not_invent_a_child_session_id() {
    let mut state = TranscriptState::new();
    state.push(TranscriptItem::Assistant {
        content: String::new(),
        thinking: None,
        tools: vec![ToolCardState::subagent("typescript-coder", "Update the UI")],
        duration: None,
    });
    let mut widget = TranscriptWidget {
        state: &mut state,
        theme: &theme(),
        renderer: &renderer(),
        width: 80,
        agent_label: "Code",
        model_label: "WireLLM: Main",
    };
    assert!(matches!(
        widget.handle_click_action(3, 0),
        Some(TranscriptClick::SubagentClicked {
            child_session_id: None,
            ..
        })
    ));
}

#[test]
fn clicking_image_only_browser_card_toggles_expansion() {
    let card = ToolCardState {
        tool_name: "browser_computer".into(),
        arguments: serde_json::json!({ "action": "screenshot" }),
        completed: true,
        images: vec![mahcode_core::ImageAttachment {
            media_type: "image/png".into(),
            data: "invalid-still-clickable".into(),
        }],
        ..Default::default()
    };
    let mut state = TranscriptState::new();
    state.push(TranscriptItem::Assistant {
        content: String::new(),
        thinking: None,
        tools: vec![card],
        duration: None,
    });
    let mut widget = TranscriptWidget {
        state: &mut state,
        theme: &theme(),
        renderer: &renderer(),
        width: 80,
        agent_label: "Code",
        model_label: "WireLLM: Main",
    };

    assert!(matches!(
        widget.handle_click_action(3, 0),
        Some(TranscriptClick::ToolToggled {
            item_index: 0,
            tool_index: 0
        })
    ));
    let TranscriptItem::Assistant { tools, .. } = &state.items()[0] else {
        panic!("expected assistant item");
    };
    assert!(tools[0].is_expanded);
}
