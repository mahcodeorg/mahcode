//! Unit tests for the terminal dark theme.
//!
//! Tests live in this sibling file per the project's mandatory test-separation
//! rule: never at the bottom of `theme.rs`.

use super::*;

use ratatui::style::Color;

#[test]
fn dark_theme_palette_matches_spec() {
    let theme = TuiTheme::dark();

    assert_eq!(theme.bg, Color::Rgb(10, 10, 10));
    assert_eq!(theme.surface, Color::Rgb(18, 18, 18));
    assert_eq!(theme.border, Color::Rgb(39, 39, 42));
    assert_eq!(theme.border_active, Color::Rgb(34, 211, 238));
    assert_eq!(theme.text_primary, Color::Rgb(231, 229, 228));
    assert_eq!(theme.text_muted, Color::Rgb(161, 161, 170));
    assert_eq!(theme.accent, Color::Rgb(34, 211, 238));
    assert_eq!(theme.success, Color::Rgb(52, 211, 153));
    assert_eq!(theme.success_muted, Color::Rgb(54, 123, 94));
    assert_eq!(theme.warning, Color::Rgb(251, 191, 36));
    assert_eq!(theme.danger, Color::Rgb(248, 113, 113));
}

#[test]
fn default_theme_is_dark_theme() {
    assert_eq!(TuiTheme::default(), TuiTheme::dark());
}

#[test]
fn block_style_uses_background_and_primary_text() {
    let theme = TuiTheme::dark();
    let style = theme.block_style();

    assert_eq!(style.bg, Some(theme.bg));
    assert_eq!(style.fg, Some(theme.text_primary));
}

#[test]
fn active_block_style_uses_accent_foreground() {
    let theme = TuiTheme::dark();
    let style = theme.active_block_style();

    assert_eq!(style.bg, Some(theme.bg));
    assert_eq!(style.fg, Some(theme.border_active));
}

#[test]
fn badge_code_and_diff_styles_reference_theme_colors() {
    let theme = TuiTheme::dark();

    assert_eq!(theme.badge_style().bg, Some(theme.surface));
    assert_eq!(theme.badge_style().fg, Some(theme.accent));

    assert_eq!(theme.code_style().bg, Some(theme.surface));
    assert_eq!(theme.code_style().fg, Some(theme.text_primary));

    assert_eq!(theme.diff_added_style().fg, Some(theme.success));
    assert_eq!(theme.diff_added_style().bg, None);

    assert_eq!(theme.diff_removed_style().fg, Some(theme.danger));
    assert_eq!(theme.diff_removed_style().bg, None);
}

#[test]
fn theme_is_cloneable_and_comparable() {
    let a = TuiTheme::dark();
    let b = a.clone();
    assert_eq!(a, b);

    let brighter = TuiTheme {
        bg: Color::Rgb(0, 0, 0),
        ..a
    };
    assert_ne!(a, brighter);
}
