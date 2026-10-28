use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::widgets::Widget;

use super::{SkillSuggestion, SkillSuggestionState, SkillSuggestionsWidget, filter_skills};
use crate::theme::TuiTheme;

#[test]
fn filters_skill_names_by_case_insensitive_prefix() {
    let catalog = vec![
        SkillSuggestion {
            name: "review".into(),
            description: String::new(),
            source_dir: "a".into(),
        },
        SkillSuggestion {
            name: "write".into(),
            description: String::new(),
            source_dir: "b".into(),
        },
    ];
    assert_eq!(filter_skills(&catalog, "RE")[0].name, "review");
}

#[test]
fn popup_displays_skill_name_description_and_full_source_path() {
    let theme = TuiTheme::dark();
    let area = Rect::new(0, 0, 90, 6);
    let mut buffer = Buffer::empty(area);
    let state = SkillSuggestionState {
        active: true,
        matches: vec![SkillSuggestion {
            name: "review".into(),
            description: "Review code".into(),
            source_dir: "/work/.mc/skills/review".into(),
        }],
        selected: 0,
        mention_start: 0,
        mention_end: 7,
    };
    SkillSuggestionsWidget {
        state: &state,
        theme: &theme,
    }
    .render(area, &mut buffer);
    let text: String = (0..area.height)
        .map(|y| {
            (0..area.width)
                .filter_map(|x| buffer.cell((x, y)).map(|cell| cell.symbol()))
                .collect::<String>()
        })
        .collect();
    assert!(text.contains("@review"));
    assert!(text.contains("Review code"));
    assert!(text.contains("Found at: /work/.mc/skills/review"));
}

#[test]
fn popup_renders_control_characters_as_printable_escapes() {
    let theme = TuiTheme::dark();
    let area = Rect::new(0, 0, 100, 6);
    let mut buffer = Buffer::empty(area);
    let state = SkillSuggestionState {
        active: true,
        matches: vec![SkillSuggestion {
            name: "review".into(),
            description: "first\nsecond\u{1b}".into(),
            source_dir: "/tmp/line\nbreak\u{1b}".into(),
        }],
        selected: 0,
        mention_start: 0,
        mention_end: 7,
    };
    SkillSuggestionsWidget {
        state: &state,
        theme: &theme,
    }
    .render(area, &mut buffer);
    let text: String = (0..area.height)
        .map(|y| {
            (0..area.width)
                .filter_map(|x| buffer.cell((x, y)).map(|cell| cell.symbol()))
                .collect::<String>()
        })
        .collect();

    assert!(text.contains("first\\nsecond\\u{1b}"));
    assert!(text.contains("Found at: /tmp/line\\nbreak\\u{1b}"));
    assert!(!text.contains('\u{1b}'));
}
