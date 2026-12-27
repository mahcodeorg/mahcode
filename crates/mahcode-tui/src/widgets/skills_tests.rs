use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::widgets::Widget;

use super::{
    SkillSuggestion, SkillSuggestionState, SkillSuggestionsWidget, abbreviate_home_from,
    filter_skills,
};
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
fn popup_displays_name_and_location_above_description() {
    let theme = TuiTheme::dark();
    let area = Rect::new(0, 0, 90, 4);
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
    let text = (0..area.height)
        .map(|y| {
            (0..area.width)
                .filter_map(|x| buffer.cell((x, y)).map(|cell| cell.symbol()))
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(text.contains("▶ @review  /work/.mc/skills/review"));
    assert!(text.contains("  Review code"));
    assert!(!text.lines().nth(1).unwrap().contains("Review code"));
    assert_eq!(buffer.cell((1, 1)).unwrap().fg, theme.accent);
    assert_eq!(buffer.cell((12, 1)).unwrap().fg, theme.success);
    assert_eq!(buffer.cell((3, 2)).unwrap().fg, theme.text_muted);
}

#[test]
fn popup_renders_control_characters_as_printable_escapes() {
    let theme = TuiTheme::dark();
    let area = Rect::new(0, 0, 100, 4);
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
    let area = Rect::new(0, 0, 400, 4);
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
        .filter_map(|x| buffer.cell((x, 2)).map(|cell| cell.symbol()))
        .collect();

    assert_eq!(
        row.chars().filter(|character| *character == 'x').count(),
        200
    );
    let heading: String = (1..area.width - 1)
        .filter_map(|x| buffer.cell((x, 1)).map(|cell| cell.symbol()))
        .collect();
    assert!(heading.contains("/work/skill"));
}

#[test]
fn narrow_popup_keeps_the_source_visible_after_truncating_description() {
    let theme = TuiTheme::dark();
    let area = Rect::new(0, 0, 70, 4);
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
    assert!(row.contains("/skills/review"));
    let description: String = (1..area.width - 1)
        .filter_map(|x| buffer.cell((x, 2)).map(|cell| cell.symbol()))
        .collect();
    assert!(description.contains("Review"));
    assert!(description.contains('…'));
}

#[test]
fn popup_scrolls_to_keep_a_later_selection_visible() {
    let theme = TuiTheme::dark();
    let area = Rect::new(0, 0, 60, 14);
    let mut buffer = Buffer::empty(area);
    let state = SkillSuggestionState {
        active: true,
        matches: (0..8)
            .map(|index| SkillSuggestion {
                name: format!("skill-{index}"),
                description: format!("Description {index}"),
                source_dir: format!("/skills/skill-{index}").into(),
            })
            .collect(),
        selected: 7,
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
    assert!(!text.contains("@skill-0"));
    assert!(!text.contains("@skill-2"));
    assert!(text.contains("@skill-3"));
    assert!(text.contains("@skill-6"));
    assert!(text.contains("▶ @skill-7"));
    assert!(text.contains("Description 7"));
    assert_eq!(text.matches("@skill-").count(), 5);
}

#[test]
fn very_short_popup_shows_the_selected_name_without_panicking() {
    let theme = TuiTheme::dark();
    let area = Rect::new(0, 0, 50, 3);
    let mut buffer = Buffer::empty(area);
    let state = SkillSuggestionState {
        active: true,
        matches: vec![
            SkillSuggestion {
                name: "first".into(),
                description: "First skill".into(),
                source_dir: "/skills/first".into(),
            },
            SkillSuggestion {
                name: "selected".into(),
                description: "Selected skill".into(),
                source_dir: "/skills/selected".into(),
            },
        ],
        selected: 1,
        mention_start: 0,
        mention_end: 7,
    };

    SkillSuggestionsWidget {
        state: &state,
        theme: &theme,
    }
    .render(area, &mut buffer);

    let heading: String = (0..area.width)
        .filter_map(|x| buffer.cell((x, 1)).map(|cell| cell.symbol()))
        .collect();
    assert!(heading.contains("▶ @selected"));
    assert!(!heading.contains("@first"));
}

#[test]
fn home_directory_is_abbreviated_only_at_a_path_boundary() {
    assert_eq!(
        abbreviate_home_from("/Users/nc/.codex/skills", "/Users/nc"),
        "~/.codex/skills"
    );
    assert_eq!(abbreviate_home_from("/Users/nc", "/Users/nc"), "~");
    assert_eq!(
        abbreviate_home_from("/Users/nc2/skills", "/Users/nc"),
        "/Users/nc2/skills"
    );
    assert_eq!(
        abbreviate_home_from(r"C:\Users\nc\.codex\skills", r"C:\Users\nc"),
        r"~\.codex\skills"
    );
    assert_eq!(
        abbreviate_home_from(r"C:\Users\nc", r"C:\Users\nc"),
        "~"
    );
    assert_eq!(
        abbreviate_home_from(r"C:\Users\nc2\skills", r"C:\Users\nc"),
        r"C:\Users\nc2\skills"
    );
}
