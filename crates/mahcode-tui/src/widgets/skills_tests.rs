use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::widgets::Widget;

use super::{SkillSuggestion, SkillSuggestionState, SkillSuggestionsWidget, filter_skills};
use crate::theme::TuiTheme;

#[test]
fn fuzzy_filter_prioritizes_prefix_then_substring_then_subsequence() {
    let catalog = vec![
        SkillSuggestion {
            name: "i-m-p-l-e-m-e-n-t-guide".into(),
            description: String::new(),
            source_dir: "a".into(),
        },
        SkillSuggestion {
            name: "issue-implementation".into(),
            description: String::new(),
            source_dir: "b".into(),
        },
        SkillSuggestion {
            name: "implement-first".into(),
            description: String::new(),
            source_dir: "c".into(),
        },
    ];
    let matches = filter_skills(&catalog, "IMPLEMENT");
    let names: Vec<_> = matches.iter().map(|skill| skill.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "implement-first",
            "issue-implementation",
            "i-m-p-l-e-m-e-n-t-guide"
        ]
    );
}

#[test]
fn popup_displays_skill_name_description_and_full_source_path() {
    let theme = TuiTheme::dark();
    let area = Rect::new(0, 0, 90, 3);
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
    assert!(text.contains("▶ @review  Review code  /work/.mc/skills/review"));
    assert_eq!(buffer.cell((1, 1)).unwrap().fg, theme.accent);
    assert_eq!(buffer.cell((12, 1)).unwrap().fg, theme.text_muted);
    assert_eq!(buffer.cell((25, 1)).unwrap().fg, theme.success);
}

#[test]
fn popup_renders_control_characters_as_printable_escapes() {
    let theme = TuiTheme::dark();
    let area = Rect::new(0, 0, 100, 3);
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
    assert!(text.contains("/tmp/line\\nbreak\\u{1b}"));
    assert!(text.contains("▶"));
    assert!(!text.contains('\u{1b}'));
}

#[test]
fn popup_caps_description_at_200_characters() {
    let theme = TuiTheme::dark();
    let area = Rect::new(0, 0, 400, 3);
    let mut buffer = Buffer::empty(area);
    let state = SkillSuggestionState {
        active: true,
        matches: vec![SkillSuggestion {
            name: "review".into(),
            description: "x".repeat(250),
            source_dir: "/work/skill".into(),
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
    let row: String = (1..area.width - 1)
        .filter_map(|x| buffer.cell((x, 1)).map(|cell| cell.symbol()))
        .collect();

    assert_eq!(
        row.chars().filter(|character| *character == 'x').count(),
        200
    );
    assert!(row.contains("/work/skill"));
}

#[test]
fn narrow_popup_keeps_the_source_visible_after_truncating_description() {
    let theme = TuiTheme::dark();
    let area = Rect::new(0, 0, 70, 3);
    let mut buffer = Buffer::empty(area);
    let state = SkillSuggestionState {
        active: true,
        matches: vec![SkillSuggestion {
            name: "review".into(),
            description: "Review this skill description carefully ".repeat(4),
            source_dir: "/skills/review".into(),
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
    let row: String = (1..area.width - 1)
        .filter_map(|x| buffer.cell((x, 1)).map(|cell| cell.symbol()))
        .collect();

    assert!(row.contains("@review"));
    assert!(row.contains("Review"));
    assert!(row.contains("/skills/review"));
    assert!(row.contains('…'));
}
