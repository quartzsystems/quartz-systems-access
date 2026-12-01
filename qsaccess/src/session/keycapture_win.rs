// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Change Key on Windows: a small window of the common controls that names
//! the next key pressed, as the 5250 window names it. Every key is taken
//! (Enter, Esc and Tab among them) by a surface that keeps the focus; the
//! buttons are for the mouse. The window that asked is disabled while it
//! is open, as a modal dialog's owner is.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use fltk::app;
use qsa_ui::terminal::native::key_press;
use qsa_win32::metrics::scale;
use qsa_win32::{
    Event, Font, Handler, Hwnd, KeyInput, Mouse, Painter, Rect, Reply, SurfaceHandler, Window,
    WindowOptions, code, controls,
};

use super::keymapdlg::Captured;
use super::keys::key_name;

const PROMPT: u16 = 100;
const SHOWN: u16 = 101;
const KEYS: u16 = 102;
const NO_KEY: u16 = 103;
const OK: u16 = 104;
const CANCEL: u16 = 105;

const W: i32 = 340;
const H: i32 = 150;

struct State {
    function: String,
    fonts: RefCell<Vec<Font>>,
    /// The key named so far.
    key: RefCell<Option<String>>,
    /// Right Ctrl is down, and nothing else has gone down since.
    right_ctrl: Cell<bool>,
    answer: Cell<Option<u16>>,
}

impl State {
    fn take(&self, w: Hwnd, k: &KeyInput) {
        let Some(p) = key_press(k) else { return };
        let name = if p.key == fltk::enums::Key::ControlR {
            if !p.up {
                self.right_ctrl.set(true);
                return;
            }
            if !self.right_ctrl.replace(false) {
                return;
            }
            Some("Right Ctrl".to_owned())
        } else if p.up {
            return;
        } else {
            self.right_ctrl.set(false);
            key_name(p.key, p.state)
        };
        if let Some(n) = name {
            w.item(SHOWN).set_text(&n);
            *self.key.borrow_mut() = Some(n);
        }
    }
}

/// The surface that has the keys: it shows nothing of its own.
struct Keys {
    st: Rc<State>,
}

impl SurfaceHandler for Keys {
    fn paint(&self, _surface: Hwnd, _painter: &mut Painter) {}

    fn key(&self, surface: Hwnd, key: &KeyInput) -> bool {
        if let Some(w) = surface.parent() {
            self.st.take(w, key);
        }
        true
    }

    fn mouse(&self, _surface: Hwnd, _mouse: Mouse) -> bool {
        false
    }
}

struct Handle(Rc<State>);

impl Handler for Handle {
    fn event(&self, w: Hwnd, event: Event<'_>) -> Reply {
        let st = &self.0;
        match event {
            Event::Create => {
                let dpi = w.dpi();
                let s = |v: i32| scale(v, dpi);
                let m = s(10);
                let (cw, ch) = (s(W), s(H));
                let (bw, bh) = (s(75), s(23));
                controls::status_text(w, PROMPT, &format!("Press the key for {}.", st.function))
                    .set_rect(Rect::new(m, m, cw - 2 * m, s(20)));
                let shown = controls::read_only_edit(w, SHOWN);
                shown.set_text("(none)");
                shown.set_rect(Rect::new(m, m + s(28), cw - 2 * m, s(24)));
                if let Some(k) = qsa_win32::surface(w, KEYS, Rc::new(Keys { st: st.clone() })) {
                    k.set_rect(Rect::new(0, 0, 0, 0));
                }
                let by = ch - m - bh;
                controls::button(w, NO_KEY, "&No key", false).set_rect(Rect::new(m, by, bw, bh));
                controls::button(w, OK, "OK", true).set_rect(Rect::new(
                    cw - 2 * m - 2 * bw,
                    by,
                    bw,
                    bh,
                ));
                controls::button(w, CANCEL, "Cancel", false).set_rect(Rect::new(
                    cw - m - bw,
                    by,
                    bw,
                    bh,
                ));
                let font = Font::message(dpi);
                w.set_font_all(&font);
                *st.fonts.borrow_mut() = vec![font];
                Reply::Default
            }
            Event::Focus => {
                w.item(KEYS).focus();
                Reply::Handled
            }
            Event::Command {
                id: id @ (NO_KEY | OK | CANCEL),
                code: code::CLICKED,
            } => {
                st.answer.set(Some(id));
                Reply::Handled
            }
            Event::Close => {
                st.answer.set(Some(CANCEL));
                Reply::Handled
            }
            _ => Reply::Default,
        }
    }
}

/// Asks for a key over `parent`: the next key pressed (Right Ctrl on
/// release) is shown; OK takes it.
pub(super) fn capture(parent: Hwnd, function: &str) -> Captured {
    let st = Rc::new(State {
        function: function.to_owned(),
        fonts: RefCell::new(Vec::new()),
        key: RefCell::new(None),
        right_ctrl: Cell::new(false),
        answer: Cell::new(None),
    });
    let dpi = parent.dpi();
    let Some(w) = Window::create(
        WindowOptions {
            title: "Change Key",
            size: None,
            menu: None,
            owner: Some(parent),
            dialog_keys: false,
        },
        Rc::new(Handle(st.clone())),
    ) else {
        return Captured::Cancel;
    };
    w.set_client_size(scale(W, dpi), scale(H, dpi));
    qsa_ui::native::centre(w, Some(&qsa_ui::native::Native(parent)));
    parent.set_enabled(false);
    w.set_visible(true);
    w.bring_to_front();
    w.item(KEYS).focus();
    while st.answer.get().is_none() && w.exists() {
        app::wait();
    }
    parent.set_enabled(true);
    w.destroy();
    parent.bring_to_front();
    match st.answer.get() {
        Some(OK) => match st.key.borrow().clone() {
            Some(k) => Captured::Key(k),
            None => Captured::Cancel,
        },
        Some(NO_KEY) => Captured::Clear,
        _ => Captured::Cancel,
    }
}
