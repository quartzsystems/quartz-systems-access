// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The 5250 display on Windows: the same grid, drawn by the same rules
//! into the same back buffer as [`super::TerminalView`], on a surface of
//! [`qsa_win32`] in a window of the common controls. Keys come as FLTK
//! would give them ([`KeyPress`]), so the keyboard map reads them alike.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::keys::{Key, Shortcut};
use qsa_win32::{Hwnd, KeyInput, Mouse, Painter, SurfaceHandler};
use tn5250::screen::Screen;

use super::{ClickCb, HoverCb, Inner, KeyCb, KeyPress};
use crate::console::{Canvas, Layout, Look, Oia};

struct Surface {
    inner: Rc<RefCell<Inner>>,
    /// Whether the left button is down.
    pressed: Cell<bool>,
}

impl Surface {
    fn cell_at(&self, x: i32, y: i32) -> Option<(usize, usize)> {
        let l = self.inner.borrow().layout?;
        l.cell_at(x.max(0) as usize, y.max(0) as usize)
    }

    fn call_key(&self, p: &KeyPress) -> bool {
        let cb = self.inner.borrow_mut().on_key.take();
        match cb {
            Some(mut cb) => {
                let took = cb(p);
                self.inner.borrow_mut().on_key = Some(cb);
                took
            }
            None => false,
        }
    }

    fn call_hover(&self, cell: Option<(usize, usize)>) -> bool {
        let cb = self.inner.borrow_mut().on_hover.take();
        match cb {
            Some(mut cb) => {
                let hand = cb(cell);
                self.inner.borrow_mut().on_hover = Some(cb);
                hand
            }
            None => false,
        }
    }

    fn call_click(&self, r: usize, c: usize) {
        let cb = self.inner.borrow_mut().on_click.take();
        if let Some(mut cb) = cb {
            cb(r, c);
            self.inner.borrow_mut().on_click = Some(cb);
        }
    }
}

impl SurfaceHandler for Surface {
    fn paint(&self, surface: Hwnd, painter: &mut Painter) {
        let r = surface.client_rect();
        let (w, h) = (r.width.max(1) as usize, r.height.max(1) as usize);
        let mut inner = self.inner.borrow_mut();
        inner.update(w, h, 1.0);
        let c = &inner.canvas;
        painter.rgb(&c.px, c.w, c.h, 0, 0);
        inner.dirty = None;
    }

    fn key(&self, _surface: Hwnd, k: &KeyInput) -> bool {
        match key_press(k) {
            Some(p) => self.call_key(&p),
            None => false,
        }
    }

    fn mouse(&self, surface: Hwnd, m: Mouse) -> bool {
        match m {
            Mouse::Down { x, y } => {
                let cell = self.cell_at(x, y);
                let mut inner = self.inner.borrow_mut();
                inner.anchor = cell;
                inner.dragged = false;
                self.pressed.set(true);
                false
            }
            Mouse::Move { x, y } => {
                let cell = self.cell_at(x, y);
                if self.pressed.get() {
                    let mut inner = self.inner.borrow_mut();
                    if let (Some(a), Some(c)) = (inner.anchor, cell)
                        && (c != a || inner.dragged)
                    {
                        inner.dragged = true;
                        inner.selection = Some((a, c));
                        drop(inner);
                        surface.redraw();
                    }
                }
                self.call_hover(cell)
            }
            Mouse::Up { .. } => {
                self.pressed.set(false);
                let (clicked, cell) = {
                    let inner = self.inner.borrow();
                    (!inner.dragged, inner.anchor)
                };
                if clicked {
                    if self.inner.borrow_mut().selection.take().is_some() {
                        surface.redraw();
                    }
                    if let Some((r, c)) = cell {
                        self.call_click(r, c);
                    }
                }
                false
            }
            Mouse::Leave => self.call_hover(None),
        }
    }

    fn focus(&self, surface: Hwnd, _focused: bool) {
        surface.redraw();
    }
}

/// A key from Windows as FLTK gives it: FLTK's key code, its text and its
/// modifiers. `None` for nothing FLTK would report.
pub fn key_press(k: &KeyInput) -> Option<KeyPress> {
    let mut state = Shortcut::None;
    // AltGr comes as Ctrl and Alt; with a character typed it is neither.
    let typed = {
        let mut chars = k.text.chars();
        matches!((chars.next(), chars.next()), (Some(c), None) if !c.is_control())
    };
    let alt_gr = k.ctrl && k.alt && typed;
    if k.ctrl && !alt_gr {
        state |= Shortcut::Ctrl;
    }
    if k.alt && !alt_gr {
        state |= Shortcut::Alt;
    }
    if k.shift {
        state |= Shortcut::Shift;
    }
    let key = if k.vk == 0 {
        let c = k.text.chars().next()?;
        Key::from_char(c.to_ascii_lowercase())
    } else {
        fltk_key(k.vk, k.extended)?
    };
    Some(KeyPress {
        key,
        text: k.text.clone(),
        state,
        up: k.up,
    })
}

/// FLTK's key code for virtual key `vk`.
fn fltk_key(vk: u16, extended: bool) -> Option<Key> {
    const KP: i32 = 0xff80;
    let kp = |c: u8| Key::from_i32(KP + i32::from(c));
    Some(match vk {
        0x08 => Key::BackSpace,
        0x09 => Key::Tab,
        0x0D if extended => Key::KPEnter,
        0x0D => Key::Enter,
        0x10 => Key::ShiftL,
        0x11 if extended => Key::ControlR,
        0x11 => Key::ControlL,
        0x12 if extended => Key::AltR,
        0x12 => Key::AltL,
        0x13 => Key::Pause,
        0x14 => Key::CapsLock,
        0x1B => Key::Escape,
        0x20 => Key::from_char(' '),
        0x21 => Key::PageUp,
        0x22 => Key::PageDown,
        0x23 => Key::End,
        0x24 => Key::Home,
        0x25 => Key::Left,
        0x26 => Key::Up,
        0x27 => Key::Right,
        0x28 => Key::Down,
        0x2C => Key::Print,
        0x2D => Key::Insert,
        0x2E => Key::Delete,
        0x30..=0x39 => Key::from_char(char::from(vk as u8)),
        0x41..=0x5A => Key::from_char(char::from(vk as u8).to_ascii_lowercase()),
        0x5B => Key::MetaL,
        0x5C => Key::MetaR,
        0x5D => Key::Menu,
        0x60..=0x69 => kp(b'0' + (vk - 0x60) as u8),
        0x6A => kp(b'*'),
        0x6B => kp(b'+'),
        0x6D => kp(b'-'),
        0x6E => kp(b'.'),
        0x6F => kp(b'/'),
        0x70..=0x87 => Key::from_i32(Key::F1.bits() + i32::from(vk - 0x70)),
        0x90 => Key::NumLock,
        0x91 => Key::ScrollLock,
        0xA0 | 0xA1 => Key::ShiftL,
        0xA2 => Key::ControlL,
        0xA3 => Key::ControlR,
        0xA4 => Key::AltL,
        0xA5 => Key::AltR,
        // The punctuation keys: the character on the key, unshifted.
        _ => {
            let c = qsa_win32::key_char(vk)?;
            Key::from_char(c.to_ascii_lowercase())
        }
    })
}

/// The 5250 display on a surface.
#[derive(Clone)]
pub struct NativeTerminal {
    hwnd: Hwnd,
    inner: Rc<RefCell<Inner>>,
}

impl NativeTerminal {
    /// Makes the display in `parent`, with id `id`.
    pub fn create(parent: Hwnd, id: u16) -> NativeTerminal {
        let inner = Rc::new(RefCell::new(Inner::new()));
        let hwnd = qsa_win32::surface(
            parent,
            id,
            Rc::new(Surface {
                inner: inner.clone(),
                pressed: Cell::new(false),
            }),
        )
        .expect("the terminal's surface can be made");
        NativeTerminal { hwnd, inner }
    }

    /// The surface, for placing it.
    pub fn hwnd(&self) -> Hwnd {
        self.hwnd
    }

    /// Shows a screen and its status line. `cursor` draws the cursor.
    pub fn show_screen(&self, s: &Screen, oia: &Oia, cursor: bool) {
        self.inner.borrow_mut().set_screen(s, oia, cursor);
        self.hwnd.redraw();
    }

    pub fn set_look(&self, look: Look) {
        self.inner.borrow_mut().look = look;
        self.hwnd.redraw();
    }

    pub fn look(&self) -> Look {
        self.inner.borrow().look
    }

    /// As [`super::TerminalView::on_key`].
    pub fn on_key(&self, cb: impl FnMut(&KeyPress) -> bool + 'static) {
        self.inner.borrow_mut().on_key = Some(Box::new(cb) as KeyCb);
    }

    /// As [`super::TerminalView::on_hover`].
    pub fn on_hover(&self, cb: impl FnMut(Option<(usize, usize)>) -> bool + 'static) {
        self.inner.borrow_mut().on_hover = Some(Box::new(cb) as HoverCb);
    }

    /// As [`super::TerminalView::on_click`].
    pub fn on_click(&self, cb: impl FnMut(usize, usize) + 'static) {
        self.inner.borrow_mut().on_click = Some(Box::new(cb) as ClickCb);
    }

    /// The selected rectangle, top-left and bottom-right, 0-based.
    pub fn selection(&self) -> Option<((usize, usize), (usize, usize))> {
        self.inner
            .borrow()
            .selection
            .map(|((r0, c0), (r1, c1))| ((r0.min(r1), c0.min(c1)), (r0.max(r1), c0.max(c1))))
    }

    /// Selects a rectangle (0-based, inclusive); `None` clears.
    pub fn set_selection(&self, sel: Option<((usize, usize), (usize, usize))>) {
        self.inner.borrow_mut().selection = sel;
        self.hwnd.redraw();
    }

    /// The selected cells' text, one line per row, trailing blanks dropped.
    pub fn selected_text(&self, s: &Screen) -> Option<String> {
        let ((r0, c0), (r1, c1)) = self.selection()?;
        Some(super::block_text(s, r0, c0, r1, c1))
    }

    /// Renders the current state into a fresh canvas of `w` by `h` pixels,
    /// for tests and Print Screen.
    pub fn render(&self, w: usize, h: usize) -> (Canvas, Layout) {
        let mut inner = self.inner.borrow_mut();
        inner.drawn.clear();
        inner.update(w, h, 1.0);
        let l = inner.layout.expect("laid out");
        (inner.canvas.clone(), l)
    }
}
