use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::widgets::Widget;
use serde_json::json;

use super::super::{ToolCardState, ToolCardWidget};
use crate::theme::TuiTheme;
use crate::MarkdownRenderer;

fn render_line(state: &ToolCardState, width: u16) -> Buffer {
    let theme = TuiTheme::dark();
    let renderer = MarkdownRenderer::new();
    let widget = ToolCardWidget {
        state,
        theme: &theme,
        renderer: &renderer,
    };
    let area = Rect::new(0, 0, width, 3);
    let mut buf = Buffer::empty(area);
    widget.render(area, &mut buf);
    buf
}

fn buffer_text(buf: &Buffer) -> String {
    let mut out = String::new();
    for y in 0..buf.area.height {
        for x in 0..buf.area.width {
            out.push_str(buf.cell((x, y)).unwrap().symbol());
        }
        out.push('\n');
    }
    out
}

#[test]
fn tool_card_renders_mcp_and_schedule_summaries_dimmed_on_one_line() {
    let mcp = ToolCardState {
        tool_name: "call_mcp_tool".to_string(),
        arguments: json!({
            "ServerName": "remote_okxbot",
            "ToolName": "okx_list_positions",
            "Arguments": { "symbol": "BTC-USDT" }
        }),
        completed: true,
        ..Default::default()
    };
    let mcp_buf = render_line(&mcp, 80);
    let mcp_text = buffer_text(&mcp_buf);
    assert!(mcp_text.contains("call_mcp_tool remote_okxbot/okx_list_positions · BTC-USDT"));

    let theme = TuiTheme::dark();
    let renderer = MarkdownRenderer::new();
    let mcp_widget = ToolCardWidget {
        state: &mcp,
        theme: &theme,
        renderer: &renderer,
    };
    let mcp_line = mcp_widget.render_lines(80).remove(0);
    assert_eq!(mcp_line.spans[2].content, "call_mcp_tool");
    assert!(!mcp_line.spans[2].style.add_modifier.contains(Modifier::DIM));
    assert_eq!(
        mcp_line.spans[3].content,
        " remote_okxbot/okx_list_positions · BTC-USDT"
    );
    assert!(mcp_line.spans[3].style.add_modifier.contains(Modifier::DIM));

    let sched = ToolCardState {
        tool_name: "schedule".to_string(),
        arguments: json!({
            "DurationSeconds": 300,
            "Prompt": "Check orb5-premarket-research automation session and PostgreSQL logs"
        }),
        completed: true,
        ..Default::default()
    };
    let sched_buf = render_line(&sched, 50);
    let sched_text = buffer_text(&sched_buf);
    assert!(sched_text.contains("schedule Check orb5-premarket-research"));
    assert!(sched_text.contains('…'));
}
