// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The event loop and what goes with it: FLTK's everywhere but Windows,
//! where the windows are all of the common controls and the loop is
//! Windows' own ([`qsa_win32::runtime`]).
//!
//! Places and sizes are in the program's units, as the session files keep
//! them: pixels at 100 %, so the same on every screen scale (FLTK's own
//! units; on Windows, pixels over the monitor's DPI times 96).

#[cfg(windows)]
use std::time::Duration;

/// Wakes the loop from any thread.
pub fn awake() {
    #[cfg(windows)]
    qsa_win32::runtime::awake();
    #[cfg(not(windows))]
    fltk::app::awake();
}

/// Waits for events and handles them. `false` once there is nothing left
/// to wait for (FLTK: no window shown; Windows: the program was asked to
/// end).
pub fn wait() -> bool {
    #[cfg(windows)]
    return qsa_win32::runtime::wait(None);
    #[cfg(not(windows))]
    fltk::app::wait()
}

/// As [`wait`], for at most `secs` seconds.
pub fn wait_for(secs: f64) -> bool {
    #[cfg(windows)]
    return qsa_win32::runtime::wait(Some(Duration::from_secs_f64(secs.max(0.0))));
    #[cfg(not(windows))]
    fltk::app::wait_for(secs).unwrap_or(false)
}

/// Runs `f` once on the loop's thread after `secs` seconds.
pub fn add_timeout(secs: f64, f: impl FnOnce() + 'static) {
    #[cfg(windows)]
    qsa_win32::runtime::add_timeout(Duration::from_secs_f64(secs.max(0.0)), f);
    #[cfg(not(windows))]
    {
        let mut f = Some(f);
        fltk::app::add_timeout3(secs, move |_| {
            if let Some(f) = f.take() {
                f();
            }
        });
    }
}

/// Runs `f` every `secs` seconds on the loop's thread for as long as it
/// returns `true`.
pub fn every(secs: f64, mut f: impl FnMut() -> bool + 'static) {
    add_timeout(secs, move || {
        if f() {
            every(secs, f);
        }
    });
}

/// The usable part (without the taskbar or panels) of the main monitor,
/// in the program's units: x, y, width, height. The main monitor is the
/// one at the origin of the desktop, wherever the pointer is.
pub fn work_area() -> (i32, i32, i32, i32) {
    #[cfg(windows)]
    {
        let r = qsa_win32::runtime::work_area();
        let f = scale_at(r.x, r.y);
        let u = |v: i32| (f64::from(v) / f).round() as i32;
        (u(r.x), u(r.y), u(r.width), u(r.height))
    }
    #[cfg(not(windows))]
    fltk::app::screen_work_area(fltk::app::screen_num(0, 0))
}

/// Pixels to one of the program's units on the monitor at `(x, y)`
/// (pixels on Windows; FLTK's units elsewhere).
pub fn scale_at(x: i32, y: i32) -> f64 {
    #[cfg(windows)]
    return f64::from(qsa_win32::runtime::dpi_at(x, y)) / 96.0;
    #[cfg(not(windows))]
    f64::from(fltk::app::screen_scale(fltk::app::screen_num(x, y))).max(0.1)
}

/// Puts `text` on the clipboard.
pub fn copy(text: &str) {
    #[cfg(windows)]
    {
        qsa_win32::clipboard::set_text(&text.replace("\r\n", "\n").replace('\n', "\r\n"));
    }
    #[cfg(not(windows))]
    fltk::app::copy(text);
}

/// Whether a modal window of the toolkit's is up: one whose loop a window
/// opened now must run inside. Native dialogs run their own loop, so on
/// Windows there is none.
pub fn modal_open() -> bool {
    #[cfg(windows)]
    return false;
    #[cfg(not(windows))]
    fltk::app::modal().is_some()
}
