//! Line icons on a 16-point grid.

use rune::{Color, El, Icon, icon};

macro_rules! icons {
    ($($name:ident = $body:literal;)*) => {
        $(pub static $name: Icon = Icon {
            name: concat!("app-", stringify!($name)),
            view: 16.0,
            body: concat!(
                r#"<g stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" fill="none">"#,
                $body,
                "</g>"
            ),
        };)*
    };
}

icons! {
    SEND_UP = r#"<path d="M8 13V3.5M4 7.5L8 3.5L12 7.5"/>"#;
    CHEVRON_RIGHT = r#"<path d="M6 4L10 8L6 12"/>"#;
    CHEVRON_DOWN = r#"<path d="M4 6L8 10L12 6"/>"#;
    CHEVRON_UP = r#"<path d="M4 10L8 6L12 10"/>"#;
    BACK = r#"<path d="M10 3L5 8L10 13"/>"#;
    OPEN = r#"<path d="M5 11L11 5M6 5H11V10"/>"#;
    BOT = r#"<rect x="3" y="6" width="10" height="7.5" rx="2"/><path d="M8 6V3M6 9.2V10.2M10 9.2V10.2M1.5 9V11M14.5 9V11"/>"#;
    MESSAGE = r#"<path d="M2.5 4a1.5 1.5 0 011.5-1.5h8A1.5 1.5 0 0113.5 4v6a1.5 1.5 0 01-1.500 1.5H6l-3.500 2.5z"/>"#;
    CALENDAR = r#"<rect x="2.5" y="3.5" width="11" height="10" rx="2"/><path d="M2.5 7H13.500M5.5 2V4.500M10.500 2V4.500M8 9V10.500L9 11"/>"#;
    CLOCK = r#"<circle cx="8" cy="8" r="5.8"/><path d="M8 4.800V8L10.200 9.300"/>"#;
    MAIL = r#"<rect x="2" y="3.5" width="12" height="9" rx="1.5"/><path d="M2.500 5L8 9L13.500 5"/>"#;
    PLANE = r#"<path d="M14 2L7 9M14 2L9.500 14L7 9L2 6.500Z"/>"#;
    FOLDER = r#"<path d="M2 5a1.5 1.5 0 011.5-1.5h3L8 5h4.500A1.5 1.5 0 0114 6.500v5a1.5 1.5 0 01-1.500 1.5h-9A1.5 1.5 0 012 11.500z"/>"#;
    BRANCH = r#"<circle cx="4.5" cy="3.8" r="1.6"/><circle cx="4.5" cy="12.2" r="1.6"/><circle cx="11.5" cy="5" r="1.6"/><path d="M4.5 5.4V10.600M11.500 6.600C11.500 9.200 8 9 4.500 10.600"/>"#;
    SPARK = r#"<path d="M8 2V14M2 8H14M3.8 3.8L12.200 12.200M12.200 3.800L3.800 12.200"/>"#;
    IMAGE = r#"<rect x="2.5" y="3" width="11" height="10" rx="1.5"/><circle cx="6" cy="6.5" r="1"/><path d="M3 12L7 9L9.500 11L11 9.500L13 11.500"/>"#;
}

pub fn view(icon_of: &'static Icon, size: f32, color: Color) -> El {
    icon(icon_of, size).color(color)
}
