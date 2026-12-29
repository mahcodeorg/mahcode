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
    CHEVRONS_UP_DOWN = r#"<path d="M5 6.5L8 3.5L11 6.5M5 9.5L8 12.5L11 9.5"/>"#;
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
    TICK = r#"<path d="M3 8.5L6.5 12L13 4.5"/>"#;
    STAR = r#"<path d="M8 2l1.8 3.7 4 .6-2.900 2.800.700 4L8 11.200 4.400 13.100l.700-4L2.200 6.300l4-.600z"/>"#;
    STAR_FILLED = r#"<path fill="currentColor" d="M8 2l1.8 3.7 4 .6-2.900 2.800.700 4L8 11.200 4.400 13.100l.700-4L2.200 6.300l4-.600z"/>"#;
    REASONING = r#"<circle cx="8" cy="8" r="6"/><path d="M8 5v3.500M8 11v.100"/>"#;
    IMAGE = r#"<rect x="2.5" y="3" width="11" height="10" rx="1.5"/><circle cx="6" cy="6.5" r="1"/><path d="M3 12L7 9L9.500 11L11 9.500L13 11.500"/>"#;
}

pub fn view(icon_of: &'static Icon, size: f32, color: Color) -> El {
    icon(icon_of, size).color(color)
}

icons! {
    REFRESH = r#"<path d="M13 8a5 5 0 11-1.5-3.6M13 2.5V5H10.500"/>"#;
    PANEL = r#"<rect x="2" y="3" width="12" height="10" rx="2"/><path d="M10 3V13"/>"#;
    SEARCH = r#"<circle cx="7" cy="7" r="4.200"/><path d="M10.200 10.200L13.500 13.500"/>"#;
    CLOSE = r#"<path d="M4 4L12 12M12 4L4 12"/>"#;
    STOP = r#"<rect x="4.500" y="4.500" width="7" height="7" rx="1.500" fill="currentColor"/>"#;
    TRASH = r#"<path d="M3 4.500H13M6 4.500V3H10V4.500M4.500 4.500L5 13H11L11.500 4.500M6.800 7V10.500M9.200 7V10.500"/>"#;
    PLUG = r#"<path d="M6 2V5M10 2V5M4 5H12V7.500a4 4 0 01-8 0zM8 11.500V14"/>"#;
    GAUGE = r#"<path d="M2.500 11.500a5.500 5.500 0 1111 0M8 11.500L10.500 7.500"/>"#;
    BOOK = r#"<path d="M8 4C6.500 3 4.500 3 2.500 3.500V12.500C4.500 12 6.500 12 8 13C9.500 12 11.500 12 13.500 12.500V3.500C11.500 3 9.500 3 8 4ZM8 4V13"/>"#;
    SHIELD = r#"<path d="M8 2L13 4V8c0 3-2.200 5-5 6c-2.800-1-5-3-5-6V4ZM6 8L7.500 9.500L10.200 6.500"/>"#;
    LOCK = r#"<rect x="3.500" y="7" width="9" height="6.500" rx="1.500"/><path d="M5.500 7V5a2.500 2.500 0 015 0V7"/>"#;
    UNLOCK = r#"<rect x="3.500" y="7" width="9" height="6.500" rx="1.500"/><path d="M5.500 7V5a2.500 2.500 0 014.800-1"/>"#;
    USER = r#"<circle cx="8" cy="5.500" r="2.800"/><path d="M3 13.500c.5-2.700 2.500-4 5-4s4.500 1.300 5 4"/>"#;
    COMPACT = r#"<path d="M9.500 6.500L13.500 2.500M9.500 3V6.500H13M6.500 9.500L2.500 13.500M6.500 13V9.500H3"/>"#;
    ALERT = r#"<path d="M8 2.500L14 13H2ZM8 6.500V9.500M8 11.200V11.300"/>"#;
    CHECK = r#"<circle cx="8" cy="8" r="5.800"/><path d="M5.500 8L7.300 9.800L10.700 6.300"/>"#;
    CHIP = r#"<rect x="4" y="4" width="8" height="8" rx="1.500"/><path d="M6.500 4V2M9.500 4V2M6.500 14V12M9.500 14V12M4 6.500H2M4 9.500H2M14 6.500H12M14 9.500H12"/>"#;
    EXTERNAL = r#"<path d="M9 3H13V7M13 3L7.500 8.500M11.500 9.500V12a1 1 0 01-1 1H4a1 1 0 01-1-1V5.500a1 1 0 011-1H6.500"/>"#;
    SETTINGS = r#"<circle cx="8" cy="8" r="2.1"/><circle cx="8" cy="8" r="4.6"/><path stroke-width="2" d="M8 1.5v1.6M8 12.9v1.6M1.5 8h1.6M12.9 8h1.6M3.4 3.4l1.1 1.1M11.5 11.5l1.1 1.1M12.6 3.4l-1.1 1.1M4.5 11.5l-1.1 1.1"/>"#;
    FILE_TEXT = r#"<path d="M4 2.5h5.2L12.5 5.8V13a1 1 0 01-1 1h-7a1 1 0 01-1-1V3.5a1 1 0 011-1z"/><path d="M9 2.5V6h3.5M5.5 8.5h5M5.5 11h3.5"/>"#;
    FILE_PLUS = r#"<path d="M4 2.5h5.2L12.5 5.8V13a1 1 0 01-1 1h-7a1 1 0 01-1-1V3.5a1 1 0 011-1z"/><path d="M9 2.5V6h3.5M8 8v4M6 10h4"/>"#;
    FILE_DIFF = r#"<path d="M4 2.5h5.2L12.5 5.8V13a1 1 0 01-1 1h-7a1 1 0 01-1-1V3.5a1 1 0 011-1z"/><path d="M9 2.5V6h3.5M8 7.5v3M6.5 9h3M6.5 12h3"/>"#;
    BRACES = r#"<path d="M5.5 3C4.5 3 4 3.6 4 4.6v2c0 .7-.4 1.2-1 1.4.6.2 1 .7 1 1.4v2c0 1 .5 1.6 1.5 1.6M10.5 3c1 0 1.5.6 1.5 1.6v2c0 .7.4 1.2 1 1.4-.6.2-1 .7-1 1.4v2c0 1-.5 1.6-1.5 1.6"/>"#;
    PALETTE = r#"<path d="M8 2a6 6 0 100 12c.9 0 1.4-.6 1.4-1.3 0-.4-.2-.8-.4-1.1-.2-.3-.1-.8.4-.8h1.4A3.2 3.2 0 0014 7.6C14 4.5 11.3 2 8 2z"/><circle cx="5.2" cy="7.2" r=".7" fill="currentColor"/><circle cx="7.4" cy="4.8" r=".7" fill="currentColor"/><circle cx="10.4" cy="5.4" r=".7" fill="currentColor"/>"#;
    PENCIL = r#"<path d="M11 2.5l2.5 2.5L5.8 12.7H3.3v-2.5L11 2.5zM9.2 4.3l2.5 2.5"/>"#;
    PLAY = r#"<path d="M4.5 3.2L12.8 8l-8.3 4.8V3.2z"/>"#;
    PLUS = r#"<path d="M8 3v10M3 8h10"/>"#;
    SHUFFLE = r#"<path d="M2.5 5h2.2c1.2 0 2 .6 2.8 1.8l1.2 2c.8 1.2 1.6 1.8 2.8 1.8h2M11.8 8.7l1.7 1.9-1.7 1.9M2.5 11h2.2c.8 0 1.4-.3 1.9-.8M9.5 5.8c.5-.5 1.1-.8 2-.8h2M11.8 3.1l1.7 1.9-1.7 1.9"/>"#;
    PIN = r#"<path d="M5.500 2.500H10.500L10 6.500L12 9H4L6 6.500ZM8 9V13.500"/>"#;
    GIT_BRANCH = r#"<circle cx="5" cy="3.500" r="1.500"/><circle cx="5" cy="12.500" r="1.500"/><circle cx="11.500" cy="5" r="1.500"/><path d="M5 5V11M11.500 6.500C11.500 9 5 8.500 5 11"/>"#;
    COPY = r#"<rect x="5.500" y="5.500" width="8" height="8" rx="1.500"/><path d="M10.500 5.500V4a1.500 1.500 0 00-1.500-1.500H4A1.500 1.500 0 002.500 4v5A1.500 1.500 0 004 10.500h1.500"/>"#;
    GIT_FORK = r#"<circle cx="4.500" cy="3.800" r="1.500"/><circle cx="11.500" cy="3.800" r="1.500"/><circle cx="8" cy="12.200" r="1.500"/><path d="M4.500 5.300V7c0 1.200 1 2 3.500 2s3.500-.8 3.500-2V5.300M8 9v1.700"/>"#;
    ARROW_UP = r#"<path d="M8 13V3.500M4 7.500L8 3.500L12 7.500"/>"#;
    ARROW_DOWN = r#"<path d="M8 3v9.500M4 8.500L8 12.500L12 8.500"/>"#;
    MORE_HORIZONTAL = r#"<circle cx="3.500" cy="8" r="1" fill="currentColor"/><circle cx="8" cy="8" r="1" fill="currentColor"/><circle cx="12.500" cy="8" r="1" fill="currentColor"/>"#;
    EYE = r#"<path d="M1.5 8s2.4-4.2 6.5-4.2S14.5 8 14.5 8s-2.4 4.2-6.5 4.2S1.5 8 1.5 8z"/><circle cx="8" cy="8" r="1.9"/>"#;
    TERMINAL = r#"<rect x="2" y="2.8" width="12" height="10.4" rx="1.8"/><path d="M4.8 6.2L7 8l-2.2 1.8M8.3 9.8h2.9"/>"#;
    GLOBE = r#"<circle cx="8" cy="8" r="5.8"/><path d="M2.2 8h11.6M8 2.2c1.8 1.7 2.8 3.7 2.8 5.8S9.8 12.1 8 13.8M8 2.2C6.2 3.9 5.2 5.9 5.2 8S6.2 12.1 8 13.8"/>"#;
    LIST_CHECKS = r#"<path d="M2.3 4.3l1.1 1.1L5.2 3.6M7.2 4.5h6.5M2.3 8l1.1 1.1L5.2 7.3M7.2 8.2h6.5M2.3 11.7l1.1 1.1 1.8-1.8M7.2 11.9h6.5"/>"#;
    WRENCH = r#"<path d="M9.8 3.4a3.3 3.3 0 00-4.2 4.2L2.4 10.8a1.4 1.4 0 002 2l3.2-3.2a3.3 3.3 0 004.2-4.2L9.9 7.3 8.7 6.1z"/>"#;
    BRAIN = r#"<path d="M8 3.4a2.2 2.2 0 00-3.9 1.3 2 2 0 00-1.6 3 2.2 2.2 0 00.8 3.5 2.1 2.1 0 004.7-.2V3.4zM8 3.4a2.2 2.2 0 013.9 1.3 2 2 0 011.6 3 2.2 2.2 0 01-.8 3.5 2.1 2.1 0 01-4.7-.2"/>"#;
    MINUS = r#"<path d="M3.5 8h9"/>"#;
    LINK = r#"<path d="M6 10.67H4.67a2.67 2.67 0 010-5.34H6M10 5.33h1.33a2.67 2.67 0 010 5.34H10M5.33 8h5.34"/>"#;
    CLOSE_CIRCLE = r#"<circle cx="8" cy="8" r="5.800"/><path d="M6 6L10 10M10 6L6 10"/>"#;
}
