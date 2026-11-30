// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Native windows (`qsa-win32`) beside FLTK's, on Windows, while the
//! Windows build moves to the common controls one window at a time.
//!
//! Both kinds live on the one UI thread and in FLTK's message loop:
//! FLTK takes every message of the thread off the queue and dispatches it,
//! so a native window's messages reach it as they would in a loop of its
//! own. What FLTK's loop does not do is offer keys to a native window's
//! accelerators and to dialog navigation (Tab, the arrow keys, Enter and
//! Esc); [`install`] puts that in as FLTK's system handler, which sees each
//! message before FLTK dispatches it.
//!
//! A native modal loop (a task dialog, a dialog box, a file dialog) runs
//! its own loop, which drops FLTK's wake-ups (they are thread messages):
//! [`after_modal`] wakes FLTK again, so a channel's messages that came in
//! meanwhile are read.

use std::ffi::c_void;

use fltk::app;
use fltk::prelude::WindowExt;

use crate::snapshot::Rgb;

/// Sets up the common controls and joins native windows to FLTK's loop.
/// Once, from [`crate::theme::init`].
pub(crate) fn install() {
    let _ = qsa_win32::App::new();
    // SAFETY: on the UI thread (theme::init's contract); the handler is a
    // plain function for the life of the program and takes no data.
    unsafe { app::add_system_handler(Some(handler), std::ptr::null_mut()) };
}

/// FLTK's system handler: `event` is the `MSG` FLTK just took off the
/// queue. Non-zero tells FLTK the message was handled and is not to be
/// dispatched.
unsafe extern "C" fn handler(event: *mut c_void, _data: *mut c_void) -> i32 {
    if event.is_null() {
        return 0;
    }
    // SAFETY: on Windows FLTK passes its `MSG` (Fl_win32.cxx, the wait
    // loop's `fl_send_system_handlers(&fl_msg)`), valid for this call.
    let message = unsafe { &*event.cast::<qsa_win32::Msg>() };
    i32::from(qsa_win32::pre_translate(message))
}

/// After a native modal loop returns: wakes FLTK, whose wake-ups posted
/// while the loop ran were dropped.
pub fn after_modal() {
    app::awake();
}

/// The native handle of an FLTK window, to own a native window: `None`
/// for no window, or one not shown (it has no handle yet).
pub fn owner(parent: Option<&dyn WindowExt>) -> Option<qsa_win32::Hwnd> {
    let p = parent?;
    if !p.shown() {
        return None;
    }
    let raw = p.raw_handle() as isize;
    (raw != 0).then(|| qsa_win32::Hwnd::from_raw(raw))
}

/// A native window's capture as a golden's pixels.
pub fn to_rgb(image: &qsa_win32::Image) -> Rgb {
    Rgb {
        w: image.width,
        h: image.height,
        px: image
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|[r, g, b, _]| [*r, *g, *b])
            .collect(),
    }
}

/// Shows `dialog` (a task dialog), waits until it has drawn, captures it
/// and closes it with `close`, for a golden.
pub fn capture_task_dialog(dialog: &qsa_win32::TaskDialog, close: u16) -> Rgb {
    let mut picture = None;
    qsa_win32::task_dialog_watched(None, dialog, &mut |window, shown_ms| {
        // The timer ticks about five times a second; the second tick is
        // after the dialog has drawn.
        if shown_ms < 300 {
            return None;
        }
        picture = qsa_win32::capture(window);
        Some(close)
    });
    after_modal();
    picture.map(|p| to_rgb(&p)).unwrap_or(Rgb {
        w: 1,
        h: 1,
        px: vec![0, 0, 0],
    })
}
