// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The status bar at the foot of every main window.

/// What a status word means. Status words are coloured by text only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Plain text.
    Neutral,
    /// Active, running, connected: green.
    Active,
    /// Ended, error, not connected: red.
    Error,
    /// Not a value (an SQL null): grey.
    Muted,
}

#[cfg(not(windows))]
#[path = "statusbar_fltk.rs"]
mod widgets;
#[cfg(not(windows))]
pub use widgets::*;
