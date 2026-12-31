//! Read-only child-session / attached-session overlay drawer (`SubagentOverlay.tsx`,
//! `useChildSession.ts`).

mod events;
mod poll;
pub mod state;
pub mod view;

pub use state::ChildOverlayState;
pub use view::view;

pub(in crate::ui) use events::register_transcript_children;

pub(in crate::ui) use state::Reconnect;
