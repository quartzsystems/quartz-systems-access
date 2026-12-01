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

use crate::owner::Owner;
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
    if blocked_by_fltk_modal(message) {
        return 1;
    }
    i32::from(qsa_win32::pre_translate(message))
}

/// Whether `message` is the user's input (a key or the mouse, in the
/// window or on its frame) for a native window while FLTK has a modal
/// window up. FLTK's modality holds back only its own windows; this does
/// the same for the native ones, as Windows does for a modal dialog's
/// owner.
fn blocked_by_fltk_modal(message: &qsa_win32::Msg) -> bool {
    /// WM_KEYFIRST to WM_KEYLAST, WM_MOUSEFIRST to WM_MOUSELAST, and the
    /// frame's mouse messages, WM_NCMOUSEMOVE to WM_NCMBUTTONDBLCLK.
    const KEYS: std::ops::RangeInclusive<u32> = 0x0100..=0x0109;
    const MOUSE: std::ops::RangeInclusive<u32> = 0x0201..=0x020E;
    const FRAME: std::ops::RangeInclusive<u32> = 0x00A1..=0x00A9;
    let m = message.message;
    if !(KEYS.contains(&m) || MOUSE.contains(&m) || FRAME.contains(&m)) {
        return false;
    }
    if app::modal().is_none() {
        return false;
    }
    let root = qsa_win32::Hwnd::from_raw(message.hwnd.0 as isize).root();
    let class = root.class_name();
    // This program's windows and dialogs; FLTK's own are FLTK's to judge.
    class.starts_with("QuartzSystems.") || class == "#32770"
}

/// After a native modal loop returns: wakes FLTK, whose wake-ups posted
/// while the loop ran were dropped.
pub fn after_modal() {
    app::awake();
}

/// The native handle of a dialog's owner: `None` for no owner, or one not
/// shown (it has no handle yet).
pub fn owner(parent: Option<&dyn Owner>) -> Option<qsa_win32::Hwnd> {
    let raw = parent?.native_handle();
    (raw != 0).then(|| qsa_win32::Hwnd::from_raw(raw))
}

/// A window of the common controls, as the owner of a dialog: it owns
/// dialogs as an FLTK window does. Its place is given in FLTK's
/// coordinates: Windows gives pixels, FLTK divides them by its scale for
/// the screen the window is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Native(pub qsa_win32::Hwnd);

impl Owner for Native {
    fn is_shown(&self) -> bool {
        self.0.exists() && self.0.visible()
    }

    fn rect(&self) -> (i32, i32, i32, i32) {
        let r = self.0.screen_rect();
        let n = app::screen_num(r.x + r.width / 2, r.y + r.height / 2);
        let scale = f64::from(app::screen_scale(n)).max(0.1);
        let f = |v: i32| (f64::from(v) / scale).round() as i32;
        (f(r.x), f(r.y), f(r.width), f(r.height))
    }

    fn native_handle(&self) -> isize {
        self.0.raw()
    }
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

/// Runs `f` with the pointer at the top left corner of the main monitor,
/// where no window that is captured is, and puts it back after: a control
/// under the pointer shows it (an edit's border darkens, a row lights up),
/// and where the pointer happens to be must not change a golden.
fn pointer_away<T>(f: impl FnOnce() -> T) -> T {
    let was = qsa_win32::pointer();
    qsa_win32::move_pointer(0, 0);
    let r = f();
    qsa_win32::move_pointer(was.0, was.1);
    r
}

/// Shows `dialog` (a task dialog), waits until it has drawn, captures it
/// and closes it with `close`, for a golden.
pub fn capture_task_dialog(dialog: &qsa_win32::TaskDialog, close: u16) -> Rgb {
    pointer_away(|| capture_task_dialog_here(dialog, close))
}

fn capture_task_dialog_here(dialog: &qsa_win32::TaskDialog, close: u16) -> Rgb {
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

/// Shows `template` as a modal dialog owned by `parent` (centred on it, or
/// on the main monitor without one) with `handler`, and returns the id it
/// ended with: `qsa_win32::id::OK`, `CANCEL`, or one of the handler's.
pub fn modal(
    template: &qsa_win32::DialogTemplate,
    parent: Option<&dyn Owner>,
    handler: std::rc::Rc<dyn qsa_win32::Handler>,
) -> u16 {
    let r = template.show_modal(owner(parent), handler);
    after_modal();
    r
}

/// A dialog's handler with a camera: it lets `inner` set the dialog up,
/// waits until the dialog has drawn, captures it and closes it.
struct Capturing {
    inner: std::rc::Rc<dyn qsa_win32::Handler>,
    picture: std::cell::RefCell<Option<qsa_win32::Image>>,
}

/// The timer [`Capturing`] waits on; clear of the ones a dialog uses.
const CAPTURE_TIMER: usize = 0xC0DE;

impl qsa_win32::Handler for Capturing {
    fn event(&self, window: qsa_win32::Hwnd, event: qsa_win32::Event<'_>) -> qsa_win32::Reply {
        match event {
            qsa_win32::Event::Timer { id: CAPTURE_TIMER } => {
                window.kill_timer(CAPTURE_TIMER);
                *self.picture.borrow_mut() = qsa_win32::capture(window);
                window.end_dialog(qsa_win32::id::CANCEL);
                qsa_win32::Reply::Handled
            }
            qsa_win32::Event::InitDialog => {
                window.set_timer(CAPTURE_TIMER, 300);
                self.inner.event(window, qsa_win32::Event::InitDialog)
            }
            e => self.inner.event(window, e),
        }
    }
}

/// Shows `template` with `handler` as a modal dialog, captures it once it
/// has drawn, and closes it, for a golden.
pub fn capture_modal(
    template: &qsa_win32::DialogTemplate,
    handler: std::rc::Rc<dyn qsa_win32::Handler>,
) -> Rgb {
    pointer_away(|| capture_modal_here(template, handler))
}

fn capture_modal_here(
    template: &qsa_win32::DialogTemplate,
    handler: std::rc::Rc<dyn qsa_win32::Handler>,
) -> Rgb {
    let capturing = std::rc::Rc::new(Capturing {
        inner: handler,
        picture: std::cell::RefCell::new(None),
    });
    template.show_modal(None, capturing.clone());
    after_modal();
    let picture = capturing.picture.borrow_mut().take();
    picture.map(|p| to_rgb(&p)).unwrap_or(Rgb {
        w: 1,
        h: 1,
        px: vec![0, 0, 0],
    })
}

/// `text` for a dialog's label (`DialogTemplate::label`, whose `&` marks a
/// mnemonic): a `&` shows as itself. Values (`DialogTemplate::value`) take
/// text as it is.
pub fn literal(text: &str) -> String {
    text.replace('&', "&&")
}

/// A page of a property sheet: its tab's title, its template and its
/// handler.
pub type Page = (
    String,
    qsa_win32::DialogTemplate,
    std::rc::Rc<dyn qsa_win32::Handler>,
);

/// Shows a property sheet owned by `parent`, open on page `start`, and
/// returns whether it closed with OK (or had something applied).
pub fn sheet(parent: Option<&dyn Owner>, title: &str, pages: Vec<Page>, start: usize) -> bool {
    let r = qsa_win32::property_sheet_at(owner(parent), title, pages, start);
    after_modal();
    r
}

/// A page's handler that captures the whole sheet once it has drawn, and
/// cancels it.
struct CapturingPage {
    inner: std::rc::Rc<dyn qsa_win32::Handler>,
    picture: std::rc::Rc<std::cell::RefCell<Option<qsa_win32::Image>>>,
}

impl qsa_win32::Handler for CapturingPage {
    fn event(&self, page: qsa_win32::Hwnd, event: qsa_win32::Event<'_>) -> qsa_win32::Reply {
        match event {
            qsa_win32::Event::Timer { id: CAPTURE_TIMER } => {
                page.kill_timer(CAPTURE_TIMER);
                if let Some(sheet) = page.parent() {
                    *self.picture.borrow_mut() = qsa_win32::capture(sheet);
                    // A sheet takes closing as Cancel.
                    sheet.close();
                }
                qsa_win32::Reply::Handled
            }
            qsa_win32::Event::InitDialog => {
                page.set_timer(CAPTURE_TIMER, 300);
                self.inner.event(page, qsa_win32::Event::InitDialog)
            }
            e => self.inner.event(page, e),
        }
    }
}

/// Shows a property sheet open on page `start`, captures it once it has
/// drawn and cancels it, for a golden.
pub fn capture_sheet(title: &str, pages: Vec<Page>, start: usize) -> Rgb {
    pointer_away(|| capture_sheet_here(title, pages, start))
}

fn capture_sheet_here(title: &str, mut pages: Vec<Page>, start: usize) -> Rgb {
    let picture = std::rc::Rc::new(std::cell::RefCell::new(None));
    if let Some(p) = pages.get_mut(start) {
        p.2 = std::rc::Rc::new(CapturingPage {
            inner: p.2.clone(),
            picture: picture.clone(),
        });
    }
    qsa_win32::property_sheet_at(None, title, pages, start);
    after_modal();
    let taken = picture.borrow_mut().take();
    taken.map(|p| to_rgb(&p)).unwrap_or(Rgb {
        w: 1,
        h: 1,
        px: vec![0, 0, 0],
    })
}

/// Places `w` (a top-level window of the common controls) in the middle of
/// `parent`, or of the main monitor's work area without one.
pub fn centre(w: qsa_win32::Hwnd, parent: Option<&dyn Owner>) {
    let r = w.screen_rect();
    let (x, y) = match owner(parent) {
        Some(o) => {
            let o = o.screen_rect();
            (
                o.x + (o.width - r.width) / 2,
                o.y + (o.height - r.height) / 2,
            )
        }
        None => {
            let (sx, sy, sw, sh) = crate::propdialog::work_area();
            let f = f64::from(app::screen_scale(0));
            let p = |v: i32| (f64::from(v) * f).round() as i32;
            (
                p(sx) + (p(sw) - r.width) / 2,
                p(sy) + (p(sh) - r.height) / 2,
            )
        }
    };
    w.set_rect(qsa_win32::Rect::new(x.max(0), y.max(0), r.width, r.height));
}

/// Moves `w` left and up as far as it takes to be wholly on the main
/// monitor (as far as it fits): what is off the screen captures blank.
fn on_main_monitor(w: qsa_win32::Hwnd) {
    let (sx, sy, sw, sh) = app::screen_xywh(0);
    let f = f64::from(app::screen_scale(0));
    let p = |v: i32| (f64::from(v) * f).round() as i32;
    let (sx, sy, sw, sh) = (p(sx), p(sy), p(sw), p(sh));
    let r = w.screen_rect();
    let x = r.x.min(sx + sw - r.width).max(sx);
    let y = r.y.min(sy + sh - r.height).max(sy);
    if (x, y) != (r.x, r.y) {
        w.set_rect(qsa_win32::Rect::new(x, y, r.width, r.height));
    }
}

/// A top-level window of the common controls as a screenshot view: shown,
/// let draw, captured with its frame and hidden again.
pub fn window_view(w: qsa_win32::Hwnd) -> crate::goldens::View {
    crate::goldens::View::image(move || {
        pointer_away(|| {
            on_main_monitor(w);
            w.set_visible(true);
            for _ in 0..10 {
                let _ = app::wait_for(0.03);
            }
            let picture = qsa_win32::capture(w);
            w.set_visible(false);
            picture.map(|p| to_rgb(&p)).unwrap_or(Rgb {
                w: 1,
                h: 1,
                px: vec![0, 0, 0],
            })
        })
    })
}
