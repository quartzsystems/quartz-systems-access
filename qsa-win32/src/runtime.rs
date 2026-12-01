// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! A loop a program turns itself, a turn at a time, for a program whose
//! work is done between turns (as FLTK's `app::wait` is turned): waiting
//! for messages, waking the loop from another thread, and timers that run
//! a closure once.
//!
//! Messages are handled as [`crate::App::run`] handles them: keys go to
//! the accelerators and dialog navigation first ([`crate::pre_translate`]).

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, KillTimer, MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_REMOVE,
    PeekMessageW, PostThreadMessageW, QS_ALLINPUT, SetTimer, TranslateMessage, WM_APP, WM_QUIT,
};

use crate::app::pre_translate;

/// The message [`awake`] posts: it only ends a wait.
const WAKE: u32 = WM_APP + 0x51;

/// The thread the loop runs on, once [`wait`] has run on it.
static LOOP_THREAD: AtomicU32 = AtomicU32::new(0);

type Timeout = Box<dyn FnOnce()>;

thread_local! {
    /// Each timer's closure, by its id.
    static TIMERS: RefCell<HashMap<usize, Timeout>> = RefCell::new(HashMap::new());
}

/// Notes the calling thread as the one the loop runs on. [`wait`] does it
/// too; a program that wakes the loop before its first turn calls this
/// first.
pub fn set_loop_thread() {
    // SAFETY: the call takes nothing.
    LOOP_THREAD.store(unsafe { GetCurrentThreadId() }, Ordering::Relaxed);
}

/// Wakes the loop from any thread: the [`wait`] going on, or the next one,
/// returns. A wake while a modal loop of the system's runs (a message box,
/// a menu) is lost; the program turns its loop once that ends.
pub fn awake() {
    let thread = LOOP_THREAD.load(Ordering::Relaxed);
    if thread != 0 {
        // SAFETY: posting a message with no data to a thread; it fails
        // harmlessly once the thread is gone.
        unsafe {
            let _ = PostThreadMessageW(thread, WAKE, Default::default(), Default::default());
        }
    }
}

/// Waits until a message comes, or `timeout` passes, and handles every
/// message waiting. `false` once the program has been asked to end
/// ([`crate::App::quit`]).
pub fn wait(timeout: Option<Duration>) -> bool {
    set_loop_thread();
    let ms = timeout.map_or(u32::MAX, |t| {
        t.as_millis().min(u128::from(u32::MAX - 1)) as u32
    });
    // SAFETY: no handles are waited on, only this thread's messages.
    unsafe {
        MsgWaitForMultipleObjectsEx(None, ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
    }
    let mut message = MSG::default();
    // SAFETY: `message` is valid for the call to fill.
    while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
        if message.message == WM_QUIT {
            return false;
        }
        if message.hwnd == HWND::default() && message.message == WAKE {
            continue;
        }
        if pre_translate(&message) {
            continue;
        }
        // SAFETY: a message this thread just took off its queue.
        unsafe {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    true
}

/// Runs `f` once, on this thread, after `after` (as the loop turns, or
/// inside a modal loop of the system's, which also dispatches timers).
pub fn add_timeout(after: Duration, f: impl FnOnce() + 'static) {
    let ms = after.as_millis().clamp(1, u128::from(u32::MAX - 1)) as u32;
    // SAFETY: a timer of the thread, with no window; its procedure is a
    // plain function that lives for the program.
    let id = unsafe { SetTimer(None, 0, ms, Some(fire)) };
    if id != 0 {
        TIMERS.with(|t| t.borrow_mut().insert(id, Box::new(f)));
    }
}

unsafe extern "system" fn fire(_window: HWND, _message: u32, id: usize, _time: u32) {
    // SAFETY: the timer is this thread's; killing it again does nothing.
    unsafe {
        let _ = KillTimer(None, id);
    }
    let f = TIMERS.with(|t| t.borrow_mut().remove(&id));
    if let Some(f) = f {
        f();
    }
}

/// The usable part of the main monitor (without the taskbar), in pixels:
/// x, y, width and height.
pub fn work_area() -> crate::Rect {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_GETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
    };
    let mut r = RECT::default();
    // SAFETY: `r` is valid for the call to fill.
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&raw mut r).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
    }
    crate::Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
}

/// The DPI of the monitor at `(x, y)` (pixels), or the system's.
pub fn dpi_at(x: i32, y: i32) -> u32 {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint};
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    let (mut dx, mut dy) = (0, 0);
    // SAFETY: the monitor handle comes from the system; the outputs are
    // valid for the call to fill.
    let ok = unsafe {
        let m = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTOPRIMARY);
        GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_ok()
    };
    if ok && dx > 0 {
        dx
    } else {
        crate::metrics::system_dpi()
    }
}
