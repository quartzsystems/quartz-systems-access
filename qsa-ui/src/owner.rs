// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The window a dialog belongs to: what a dialog needs of its owner, from
//! an FLTK window or (on Windows) a window of the common controls alike.
//!
//! While the Windows build moves to the common controls a window at a time,
//! a dialog of either kind can be opened from a window of either kind: a
//! dialog is centred on its owner, and a native one is owned by its
//! window handle. Every function that opens a dialog takes
//! `Option<&dyn Owner>`; `None` centres it on the main monitor.

#[cfg(not(windows))]
use fltk::prelude::WindowExt;

/// What a dialog needs of the window it is opened from.
pub trait Owner {
    /// Whether the window is on the screen (a window not shown has no
    /// place to be centred on, and no handle).
    fn is_shown(&self) -> bool;
    /// Where the window is, in FLTK's screen coordinates: x, y, width and
    /// height of its client area.
    fn rect(&self) -> (i32, i32, i32, i32);
    /// The platform's handle of the window (`HWND` on Windows); 0 for
    /// none.
    fn native_handle(&self) -> isize;
}

#[cfg(not(windows))]
impl<T: WindowExt + ?Sized> Owner for T {
    fn is_shown(&self) -> bool {
        self.shown()
    }

    fn rect(&self) -> (i32, i32, i32, i32) {
        (self.x(), self.y(), self.w(), self.h())
    }

    fn native_handle(&self) -> isize {
        if self.shown() {
            self.raw_handle() as isize
        } else {
            0
        }
    }
}

/// An FLTK window known only as `dyn WindowExt` (what a widget's
/// `window()` gives), as an owner.
#[cfg(not(windows))]
pub struct Dyn<'a>(pub &'a dyn WindowExt);

#[cfg(not(windows))]
impl Owner for Dyn<'_> {
    fn is_shown(&self) -> bool {
        self.0.is_shown()
    }

    fn rect(&self) -> (i32, i32, i32, i32) {
        self.0.rect()
    }

    fn native_handle(&self) -> isize {
        self.0.native_handle()
    }
}
