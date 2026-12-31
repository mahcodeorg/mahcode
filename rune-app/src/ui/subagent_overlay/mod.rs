//! Read-only child-session / attached-session overlay drawer (`SubagentOverlay.tsx`,
//! `useChildSession.ts`).

pub mod state;
pub mod view;

pub use state::ChildOverlayState;
pub use view::view;

pub(in crate::ui) use state::register_transcript_children;
