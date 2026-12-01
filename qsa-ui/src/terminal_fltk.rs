// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! terminal: the parts drawn with FLTK (every platform but Windows).

#[allow(unused_imports)]
use super::*;

use std::cell::RefCell;
use std::rc::Rc;

use fltk::enums::{ColorDepth, Damage, Event};
use fltk::prelude::*;
use fltk::{app, draw, widget::Widget};
use tn5250::screen::Screen;

use crate::console::{self, Canvas, GLYPH_H, GLYPH_W, Layout, Look, Oia, Paint};

/// The 5250 display widget.
#[derive(Clone)]
pub struct TerminalView {
    widget: Widget,
    inner: Rc<RefCell<Inner>>,
}

fn device_scale(w: &Widget) -> f32 {
    w.window()
        .map(|win| app::screen_scale(win.screen_num()))
        .unwrap_or(1.0)
}

impl TerminalView {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> TerminalView {
        let mut widget = Widget::new(x, y, w, h, None);
        widget.set_frame(fltk::enums::FrameType::NoBox);
        let inner = Rc::new(RefCell::new(Inner::new()));
        let i2 = inner.clone();
        widget.draw(move |w| {
            let sc = device_scale(w);
            let dw = (w.w() as f32 * sc).round().max(1.0) as usize;
            let dh = (w.h() as f32 * sc).round().max(1.0) as usize;
            let mut inner = i2.borrow_mut();
            let partial = w.damage_type() == Damage::User1 && sc == 1.0;
            inner.update(dw, dh, sc);
            let c = &inner.canvas;
            if sc == 1.0 {
                let (y0, y1) = match (partial, inner.dirty) {
                    (true, Some(band)) => band,
                    _ => (0, c.h),
                };
                if y1 > y0 {
                    let s = &c.px[y0 * c.w * 3..y1 * c.w * 3];
                    let _ = draw::draw_image(
                        s,
                        w.x(),
                        w.y() + y0 as i32,
                        c.w as i32,
                        (y1 - y0) as i32,
                        ColorDepth::Rgb8,
                    );
                }
            } else if let Ok(mut img) =
                fltk::image::RgbImage::new(&c.px, c.w as i32, c.h as i32, ColorDepth::Rgb8)
            {
                img.scale(w.w(), w.h(), false, true);
                img.draw(w.x(), w.y(), w.w(), w.h());
            }
            inner.dirty = None;
        });
        let i3 = inner.clone();
        widget.handle(move |w, ev| match ev {
            Event::Focus | Event::Unfocus => {
                w.redraw();
                true
            }
            // A key declined here comes back as a shortcut for the menus;
            // it is not looked at twice.
            Event::KeyDown | Event::KeyUp => {
                let press = KeyPress {
                    key: Key::from_i32(app::event_key().bits()),
                    text: app::event_text(),
                    state: Shortcut::from_bits(app::event_state().bits()),
                    up: ev == Event::KeyUp,
                };
                let cb = i3.borrow_mut().on_key.take();
                match cb {
                    Some(mut cb) => {
                        let took = cb(&press);
                        i3.borrow_mut().on_key = Some(cb);
                        took
                    }
                    None => false,
                }
            }
            Event::Paste => {
                let text = app::event_text();
                let cb = i3.borrow_mut().on_paste.take();
                if let Some(mut cb) = cb {
                    cb(&text);
                    i3.borrow_mut().on_paste = Some(cb);
                }
                true
            }
            Event::Push => {
                let _ = w.take_focus();
                let cell = Self::cell_under(w, &i3.borrow());
                let mut inner = i3.borrow_mut();
                inner.anchor = cell;
                inner.dragged = false;
                true
            }
            Event::Drag => {
                let cell = Self::cell_under(w, &i3.borrow());
                let mut inner = i3.borrow_mut();
                if let (Some(a), Some(c)) = (inner.anchor, cell)
                    && (c != a || inner.dragged)
                {
                    inner.dragged = true;
                    inner.selection = Some((a, c));
                    drop(inner);
                    w.set_damage_type(Damage::User1);
                }
                true
            }
            Event::Enter | Event::Move | Event::Leave => {
                let cell = if ev == Event::Leave {
                    None
                } else {
                    Self::cell_under(w, &i3.borrow())
                };
                let cb = i3.borrow_mut().on_hover.take();
                let hand = match cb {
                    Some(mut cb) => {
                        let hand = cb(cell);
                        i3.borrow_mut().on_hover = Some(cb);
                        hand
                    }
                    None => false,
                };
                if std::mem::replace(&mut i3.borrow_mut().hand, hand) != hand
                    && let Some(mut win) = w.window()
                {
                    win.set_cursor(if hand {
                        fltk::enums::Cursor::Hand
                    } else {
                        fltk::enums::Cursor::Default
                    });
                }
                true
            }
            Event::Released => {
                let (clicked, cell) = {
                    let inner = i3.borrow();
                    (!inner.dragged, inner.anchor)
                };
                if clicked {
                    let had = i3.borrow_mut().selection.take().is_some();
                    if had {
                        w.set_damage_type(Damage::User1);
                    }
                    if let Some((r, c)) = cell {
                        let cb = i3.borrow_mut().on_click.take();
                        if let Some(mut cb) = cb {
                            cb(r, c);
                            i3.borrow_mut().on_click = Some(cb);
                        }
                    }
                }
                true
            }
            _ => false,
        });
        TerminalView { widget, inner }
    }

    fn cell_under(w: &Widget, inner: &Inner) -> Option<(usize, usize)> {
        let l = inner.layout?;
        let sc = device_scale(w);
        let x = ((app::event_x() - w.x()) as f32 * sc).max(0.0) as usize;
        let y = ((app::event_y() - w.y()) as f32 * sc).max(0.0) as usize;
        l.cell_at(x, y)
    }

    /// The widget, for placing it in a window.
    pub fn widget(&self) -> &Widget {
        &self.widget
    }

    /// The size the widget needs at a scale: the grid and the status line.
    pub fn size_for(rows: usize, cols: usize, scale: usize) -> (i32, i32) {
        (
            (cols * GLYPH_W * scale) as i32,
            ((rows + 1) * GLYPH_H * scale) as i32,
        )
    }

    /// Shows a screen and its status line. `cursor` draws the cursor.
    pub fn show_screen(&self, s: &Screen, oia: &Oia, cursor: bool) {
        self.inner.borrow_mut().set_screen(s, oia, cursor);
        let mut w = self.widget.clone();
        w.set_damage_type(Damage::User1);
    }

    pub fn set_look(&self, look: Look) {
        self.inner.borrow_mut().look = look;
        self.widget.clone().redraw();
    }

    pub fn look(&self) -> Look {
        self.inner.borrow().look
    }

    /// Keys typed while the widget has focus. The callback returns whether
    /// it used the key.
    pub fn on_key(&self, cb: impl FnMut(&KeyPress) -> bool + 'static) {
        self.inner.borrow_mut().on_key = Some(Box::new(cb));
    }

    /// The pointer moved over a cell (0-based row and column), or left the
    /// terminal (`None`). The callback answers whether to show the hand
    /// pointer there. Nothing else changes on screen.
    pub fn on_hover(&self, cb: impl FnMut(Option<(usize, usize)>) -> bool + 'static) {
        self.inner.borrow_mut().on_hover = Some(Box::new(cb));
    }

    /// A click on a cell without a drag (0-based row and column).
    pub fn on_click(&self, cb: impl FnMut(usize, usize) + 'static) {
        self.inner.borrow_mut().on_click = Some(Box::new(cb));
    }

    /// Text pasted into the widget (after `fltk::app::paste_text`).
    pub fn on_paste(&self, cb: impl FnMut(&str) + 'static) {
        self.inner.borrow_mut().on_paste = Some(Box::new(cb));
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
        self.widget.clone().set_damage_type(Damage::User1);
    }

    /// The selected cells' text, one line per row, trailing blanks dropped.
    pub fn selected_text(&self, s: &Screen) -> Option<String> {
        let ((r0, c0), (r1, c1)) = self.selection()?;
        Some(block_text(s, r0, c0, r1, c1))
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
fltk::widget_extends!(TerminalView, Widget, widget);
