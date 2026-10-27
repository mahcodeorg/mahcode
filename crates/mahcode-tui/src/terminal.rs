//! RAII terminal guard: raw mode and alternate screen.
//!
//! [`TerminalGuard`] enters raw mode and the alternate screen on construction
//! and restores the previous terminal state on [`Drop`] (or via
//! [`restore`](Self::restore)), so the terminal is never left in a broken
//! state even across panics or early returns.

use crate::TuiError;
use crossterm::execute;
use crossterm::event::{
    DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
};
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use std::io;

/// RAII guard for the terminal.
///
/// On construction the guard enters raw mode, the alternate screen,
/// bracketed paste, and mouse capture on `stdout`. On [`Drop`] (or explicit
/// [`restore`](Self::restore)) it leaves the alternate screen, disables
/// mouse capture and bracketed paste, and disables raw mode. Repeated
/// `restore` calls and [`Drop`] after an explicit `restore` are no-ops.
pub struct TerminalGuard {
    active: bool,
}

impl TerminalGuard {
    /// Enters raw mode, the alternate screen, bracketed paste, and mouse capture on `stdout`.
    pub fn new() -> Result<Self, TuiError> {
        // Raw mode first: if entering the alternate screen or enabling
        // bracketed paste fails afterwards, we can still disable raw mode and
        // leave the terminal usable.
        enable_raw_mode().map_err(|e| TuiError::Crossterm(e.to_string()))?;
        let mut stdout = io::stdout();
        execute!(
            stdout,
            EnterAlternateScreen,
            EnableBracketedPaste,
            EnableMouseCapture
        )
        .map_err(|e| {
            let _ = disable_raw_mode();
            TuiError::Crossterm(e.to_string())
        })?;
        Ok(Self { active: true })
    }

    /// Explicitly leaves the alternate screen, disables mouse capture and
    /// bracketed paste, and disables raw mode.
    ///
    /// Safe to call multiple times; subsequent calls and [`Drop`] are no-ops.
    pub fn restore(&mut self) -> Result<(), TuiError> {
        if !self.active {
            return Ok(());
        }
        let mut stdout = io::stdout();
        execute!(
            stdout,
            LeaveAlternateScreen,
            DisableBracketedPaste,
            DisableMouseCapture
        )
        .map_err(|e| TuiError::Crossterm(e.to_string()))?;
        disable_raw_mode()
            .map_err(|e| TuiError::Crossterm(e.to_string()))?;
        self.active = false;
        Ok(())
    }

    /// Returns `true` while the guard still owns the terminal (raw mode and
    /// alternate screen active).
    pub fn is_active(&self) -> bool {
        self.active
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = self.restore();
    }
}

#[cfg(test)]
#[path = "terminal_tests.rs"]
mod terminal_tests;
