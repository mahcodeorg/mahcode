use crate::theme::{
    ColorScheme, parse_gnome_color_scheme, parse_gtk_theme_hint, parse_portal_color_scheme,
};

#[test]
fn parses_gnome_and_portal_color_schemes() {
    assert_eq!(parse_gnome_color_scheme("prefer-dark"), Some(ColorScheme::Dark));
    assert_eq!(
        parse_gnome_color_scheme("prefer-light"),
        Some(ColorScheme::Light)
    );
    assert_eq!(parse_gnome_color_scheme("default"), None);

    assert_eq!(parse_portal_color_scheme(1), Some(ColorScheme::Dark));
    assert_eq!(parse_portal_color_scheme(2), Some(ColorScheme::Light));
    assert_eq!(parse_portal_color_scheme(0), None);
}

#[test]
fn parses_gtk_theme_suffix_hints() {
    assert_eq!(parse_gtk_theme_hint("Adwaita:dark"), Some(ColorScheme::Dark));
    assert_eq!(parse_gtk_theme_hint("Breeze-Dark"), Some(ColorScheme::Dark));
    assert_eq!(parse_gtk_theme_hint("Adwaita:light"), Some(ColorScheme::Light));
    assert_eq!(parse_gtk_theme_hint("Omarchy-A"), None);
}
