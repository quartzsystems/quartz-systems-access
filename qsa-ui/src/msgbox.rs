// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! A small modal message box with a row of buttons at the bottom right.
//!
//! On Windows it is a dialog of the common controls laid out as the FLTK
//! box is: the glyph at the left, the text wrapped beside it, the window
//! sized to the text, and the buttons at the bottom right ([`native`]);
//! elsewhere it is drawn with FLTK.

use crate::owner::Owner;
#[cfg(not(windows))]
use std::cell::Cell;
#[cfg(not(windows))]
use std::rc::Rc;

#[cfg(not(windows))]
use fltk::app;
#[cfg(not(windows))]
use fltk::draw;
#[cfg(not(windows))]
use fltk::enums::{Align, FrameType};
#[cfg(not(windows))]
use fltk::frame::Frame;
#[cfg(not(windows))]
use fltk::prelude::*;
#[cfg(not(windows))]
use fltk::window::Window;

#[cfg(not(windows))]
use crate::controls;
use crate::glyph::Glyph;
#[cfg(not(windows))]
use crate::glyph::{self, Size};
#[cfg(not(windows))]
use crate::propdialog::center_on;
#[cfg(not(windows))]
use crate::theme::{self, colors};

/// The dialog's id of the first button (Windows); the others follow.
/// Clear of the system's ids, Cancel's (2) above all, which Escape gives.
pub const FIRST_BUTTON: u16 = 100;

/// Widest line of text, in pixels at 96 DPI; longer lines wrap.
const WRAP: i32 = 360;

/// FLTK draws a left- or right-aligned label 3 pixels in from each side of
/// its widget, and wraps it there: a frame for text measured `w` wide must
/// be `w + 2 * LABEL_INSET` wide, starting `LABEL_INSET` to the left. The
/// Windows dialogs place their text where FLTK draws it.
pub const LABEL_INSET: i32 = 3;

/// `text` with every word wider than `max` pixels broken onto more lines,
/// since FLTK wraps only at spaces. A word (a long path, say) breaks after
/// a `\` or `/` where it can, else between any two characters. `width`
/// measures a string.
pub fn break_long_words(text: &str, max: i32, width: impl Fn(&str) -> f64) -> String {
    let fits = |s: &str| width(s) <= f64::from(max);
    let mut out = String::with_capacity(text.len());
    for (li, line) in text.split('\n').enumerate() {
        if li > 0 {
            out.push('\n');
        }
        for (wi, word) in line.split(' ').enumerate() {
            if wi > 0 {
                out.push(' ');
            }
            if fits(word) {
                out.push_str(word);
                continue;
            }
            let mut piece = String::new();
            let mut last_sep: Option<usize> = None;
            for c in word.chars() {
                piece.push(c);
                if !fits(&piece) {
                    let cut = last_sep
                        .filter(|&i| i > 0)
                        .unwrap_or(piece.len() - c.len_utf8());
                    let rest = piece.split_off(cut);
                    out.push_str(&piece);
                    out.push('\n');
                    piece = rest;
                    last_sep = None;
                }
                if c == '\\' || c == '/' {
                    last_sep = Some(piece.len());
                }
            }
            out.push_str(&piece);
        }
    }
    out
}

/// `text` broken into the lines it takes when wrapped at spaces to `max`
/// pixels, as FLTK wraps a label: a line break starts a new line, and a
/// word wider than `max` (see [`break_long_words`]) has a line of its own.
/// `width` measures a string.
#[cfg(any(windows, test))]
pub(crate) fn wrap_lines(text: &str, max: i32, width: impl Fn(&str) -> f64) -> Vec<String> {
    let mut out = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        for (i, word) in paragraph.split(' ').enumerate() {
            if i == 0 {
                line.push_str(word);
                continue;
            }
            let longer = format!("{line} {word}");
            if width(&longer) <= f64::from(max) {
                line = longer;
            } else {
                out.push(std::mem::replace(&mut line, word.to_owned()));
            }
        }
        out.push(line);
    }
    out
}

/// A message box under construction.
#[derive(Clone)]
pub struct MessageBox {
    title: String,
    text: String,
    glyph: Option<Glyph>,
    buttons: Vec<String>,
    default: usize,
    cancel: usize,
}

impl MessageBox {
    /// A message box with an OK button.
    pub fn new(title: &str, text: &str) -> MessageBox {
        MessageBox {
            title: title.to_owned(),
            text: text.to_owned(),
            glyph: None,
            buttons: vec!["OK".to_owned()],
            default: 0,
            cancel: 0,
        }
    }

    /// Shows a 32×32 glyph to the left of the text.
    pub fn glyph(mut self, g: Glyph) -> MessageBox {
        self.glyph = Some(g);
        self
    }

    /// Sets the buttons, left to right; `default` is pressed by Enter and
    /// `cancel` is the answer when the box is closed or Escape is pressed.
    pub fn buttons(mut self, labels: &[&str], default: usize, cancel: usize) -> MessageBox {
        self.buttons = labels.iter().map(|s| (*s).to_owned()).collect();
        self.default = default.min(self.buttons.len() - 1);
        self.cancel = cancel.min(self.buttons.len() - 1);
        self
    }

    #[cfg(not(windows))]
    /// Builds the window without showing it. The cell receives the index of
    /// the button pressed.
    pub fn build(&self) -> (Window, Rc<Cell<Option<usize>>>) {
        let m = 12;
        let bw = theme::BUTTON_W;
        let bh = theme::BUTTON_H;
        let text_x = if self.glyph.is_some() { m + 32 + 12 } else { m };
        draw::set_font(theme::UI_FONT, theme::UI_SIZE);
        let wrap = WRAP;
        let body = break_long_words(&self.text, wrap, draw::width);
        let (tw, th) = draw::wrap_measure(&body, wrap, false);
        let tw = tw.min(wrap);
        // A button is as wide as its label needs, and never narrower than
        // the standard width.
        let widths: Vec<i32> = self
            .buttons
            .iter()
            .map(|l| bw.max(draw::width(l) as i32 + 20))
            .collect();
        let n = self.buttons.len() as i32;
        let buttons_w = widths.iter().sum::<i32>() + (n - 1) * 6;
        let w = (text_x + tw.max(180) + m).max(buttons_w + 2 * m);
        let body_h = th.max(32);
        let h = m + body_h + m + bh + m;

        let mut win = Window::new(0, 0, w, h, None);
        win.set_label(&self.title);
        win.set_color(colors::FACE);
        win.make_modal(true);
        if let Some(g) = self.glyph {
            let mut icon = Frame::new(m, m, 32, 32, None);
            icon.set_frame(FrameType::NoBox);
            icon.set_image(Some(glyph::image(g, Size::Large)));
        }
        let mut text = Frame::new(
            text_x - LABEL_INSET,
            m,
            w - text_x - m + 2 * LABEL_INSET,
            body_h,
            None,
        );
        text.set_label(&body);
        text.set_align(Align::Left | Align::Top | Align::Inside | Align::Wrap);
        text.set_label_size(theme::UI_SIZE);

        let answer = Rc::new(Cell::new(None));
        let mut x = w - m - buttons_w;
        for (i, label) in self.buttons.iter().enumerate() {
            let bw = widths[i];
            let mut b = if i == self.default {
                controls::default_button(x, h - m - bh, bw, bh, label)
            } else {
                controls::button(x, h - m - bh, bw, bh, label)
            };
            let a = answer.clone();
            b.set_callback(move |_| a.set(Some(i)));
            if i == self.default {
                let _ = b.take_focus();
            }
            x += bw + 6;
        }
        win.end();
        let a = answer.clone();
        let cancel = self.cancel;
        win.set_callback(move |_| a.set(Some(cancel)));
        (win, answer)
    }

    /// Shows the box centred on `parent` and waits for an answer.
    #[cfg(windows)]
    pub fn run(&self, parent: Option<&dyn Owner>) -> usize {
        let pressed = crate::native::modal(&native::template(self), parent, native::handler(self));
        self.answer(pressed)
    }

    /// The button the dialog's answer stands for: Escape and the close
    /// button are the cancel button.
    #[cfg(windows)]
    fn answer(&self, pressed: u16) -> usize {
        match pressed.checked_sub(FIRST_BUTTON).map(usize::from) {
            Some(i) if i < self.buttons.len() => i,
            _ => self.cancel,
        }
    }

    /// The box as a screenshot view: on Windows the dialog, shown,
    /// captured and closed; elsewhere the FLTK window.
    pub fn view(&self) -> crate::goldens::View {
        #[cfg(windows)]
        {
            let mb = self.clone();
            crate::goldens::View::image(move || {
                crate::native::capture_modal(&native::template(&mb), native::handler(&mb))
            })
        }
        #[cfg(not(windows))]
        {
            crate::goldens::View::Fltk(self.build().0)
        }
    }

    /// Shows the box centred on `parent` and waits for an answer.
    #[cfg(not(windows))]
    pub fn run(&self, parent: Option<&dyn Owner>) -> usize {
        let (mut win, answer) = self.build();
        center_on(&mut win, parent);
        crate::propdialog::show_placed(&mut win);
        while win.shown() {
            app::wait();
            if let Some(i) = answer.take() {
                win.hide();
                return i;
            }
        }
        self.cancel
    }
}

/// The box on Windows: a dialog of the common controls in the system's
/// font, laid out in pixels when it starts as the FLTK box is, at the
/// window's DPI. The glyph is drawn as FLTK draws it, at the left; the
/// text, broken and wrapped as FLTK wraps it, beside it; the window as
/// wide as the text needs within the FLTK box's limits; the buttons, each
/// as wide as its label needs, at the bottom right.
#[cfg(windows)]
pub(crate) mod native {
    use std::cell::RefCell;
    use std::rc::Rc;

    use qsa_win32::{DialogTemplate, Event, Handler, Hwnd, ImageList, Rect, Reply, code, metrics};

    use super::{FIRST_BUTTON, MessageBox, WRAP, break_long_words, wrap_lines};

    /// The ids of the glyph and the text; clear of the buttons'.
    const GLYPH: u16 = 98;
    const TEXT: u16 = 99;

    /// The FLTK box's sizes, in pixels at 96 DPI: the margin, the glyph,
    /// the gap after it, a button's least width and its height, the gap
    /// between buttons, the padding of a button's label, and the least
    /// width of the text.
    const M: i32 = 12;
    const GLYPH_SIZE: i32 = 32;
    const GLYPH_GAP: i32 = 12;
    const BUTTON_W: i32 = 75;
    const BUTTON_H: i32 = 23;
    const BUTTON_GAP: i32 = 6;
    const BUTTON_PAD: i32 = 20;
    const MIN_TEXT_W: i32 = 180;

    /// The dialog's controls, in tab order; they are placed when it starts.
    pub fn template(mb: &MessageBox) -> DialogTemplate {
        let mut t = DialogTemplate::new(&mb.title, 100, 40);
        if mb.glyph.is_some() {
            t = t.rule(GLYPH, 0, 0, 1, 1);
        }
        t = t.note(TEXT, 0, 0, 1, 1, "");
        for (i, label) in mb.buttons.iter().enumerate() {
            let id = FIRST_BUTTON + i as u16;
            t = if i == mb.default {
                t.default_button(id, 0, 0, 1, 1, label)
            } else {
                t.button(id, 0, 0, 1, 1, label)
            };
        }
        t
    }

    /// The dialog's handler; it keeps the glyph while the dialog is open.
    struct Dialog {
        mb: MessageBox,
        glyph: RefCell<Option<ImageList>>,
    }

    pub fn handler(mb: &MessageBox) -> Rc<dyn Handler> {
        Rc::new(Dialog {
            mb: mb.clone(),
            glyph: RefCell::new(None),
        })
    }

    /// Sizes a dialog laid out in pixels to `width` by `height`, and
    /// centres it again: on its owner (the dialog manager does that after
    /// the start), or, with none, on the main monitor, where it was
    /// centred at the size of its template.
    pub(crate) fn fit(dialog: Hwnd, width: i32, height: i32) {
        dialog.set_client_size(width, height);
        if dialog.parent().is_none() {
            crate::native::centre(dialog, None);
        }
    }

    impl Dialog {
        /// Places the controls and sizes the window, as the FLTK box's
        /// `build` does.
        fn lay_out(&self, dialog: Hwnd) {
            let dpi = dialog.dpi();
            let px = |v: i32| metrics::scale(v, dpi);
            let text = dialog.item(TEXT);
            let width = |s: &str| f64::from(text.text_extent(s).0);
            let wrap = px(WRAP);
            let body = break_long_words(&self.mb.text, wrap, width);
            let lines = wrap_lines(&body, wrap, width);
            let line_h = text.text_extent("").1;
            let tw = lines
                .iter()
                .map(|l| width(l) as i32)
                .max()
                .unwrap_or(0)
                .min(wrap);
            let th = line_h * lines.len() as i32;

            let (m, bh, gap) = (px(M), px(BUTTON_H), px(BUTTON_GAP));
            let icon = px(GLYPH_SIZE);
            let text_x = if self.mb.glyph.is_some() {
                m + icon + px(GLYPH_GAP)
            } else {
                m
            };
            let buttons: Vec<(Hwnd, i32)> = self
                .mb
                .buttons
                .iter()
                .enumerate()
                .map(|(i, label)| {
                    let b = dialog.item(FIRST_BUTTON + i as u16);
                    let label_w = b.text_extent(&label.replace('&', "")).0;
                    (b, px(BUTTON_W).max(label_w + px(BUTTON_PAD)))
                })
                .collect();
            let n = buttons.len() as i32;
            let buttons_w = buttons.iter().map(|(_, w)| w).sum::<i32>() + (n - 1) * gap;
            let w = (text_x + tw.max(px(MIN_TEXT_W)) + m).max(buttons_w + 2 * m);
            let body_h = th.max(icon);
            let h = m + body_h + m + bh + m;

            if self.mb.glyph.is_some() {
                dialog.item(GLYPH).set_rect(Rect::new(m, m, icon, icon));
            }
            text.set_text(&lines.join("\r\n"));
            text.set_rect(Rect::new(text_x, m, w - text_x - m, body_h));
            let mut x = w - m - buttons_w;
            for (b, bw) in buttons {
                b.set_rect(Rect::new(x, h - m - bh, bw, bh));
                x += bw + gap;
            }
            fit(dialog, w, h);
        }

        /// The id of a button whose label is Help, which F1 presses.
        fn help_button(&self) -> Option<u16> {
            self.mb
                .buttons
                .iter()
                .position(|l| l.replace('&', "").starts_with("Help"))
                .map(|i| FIRST_BUTTON + i as u16)
        }
    }

    impl Handler for Dialog {
        fn event(&self, dialog: Hwnd, event: Event<'_>) -> Reply {
            let n = self.mb.buttons.len() as u16;
            match event {
                Event::InitDialog => {
                    if let Some(g) = self.mb.glyph {
                        let size = metrics::scale(GLYPH_SIZE, dialog.dpi());
                        let mut list = ImageList::new(size);
                        let _ = list.add(&qsa_glyph::rgba_px(g, size as usize));
                        *self.glyph.borrow_mut() = Some(list);
                    }
                    self.lay_out(dialog);
                    // Enter presses the default button, which has the focus
                    // to start with, as in the FLTK box.
                    let default = FIRST_BUTTON + self.mb.default as u16;
                    dialog.set_default_id(default);
                    dialog.item(default).focus();
                    Reply::Handled
                }
                Event::Draw { id: GLYPH, canvas } => {
                    canvas.fill(metrics::face());
                    if let Some(list) = &*self.glyph.borrow() {
                        canvas.image(list, 0, 0, 0);
                    }
                    Reply::Handled
                }
                Event::Command {
                    id,
                    code: code::CLICKED,
                } if (FIRST_BUTTON..FIRST_BUTTON + n).contains(&id) => {
                    dialog.end_dialog(id);
                    Reply::Handled
                }
                Event::Help => match self.help_button() {
                    Some(id) => {
                        dialog.end_dialog(id);
                        Reply::Handled
                    }
                    None => Reply::Default,
                },
                _ => Reply::Default,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{break_long_words, wrap_lines};

    #[test]
    fn lines_wrap_at_spaces_and_breaks() {
        let lines = wrap_lines("aaa bbb ccc\n\nddd", 42, w);
        assert_eq!(lines, ["aaa bbb", "ccc", "", "ddd"]);
        // A word too wide for a line has one of its own.
        let lines = wrap_lines("a bbbbbbbbbb c", 30, w);
        assert_eq!(lines, ["a", "bbbbbbbbbb", "c"]);
    }

    /// Every character 6 pixels wide.
    fn w(s: &str) -> f64 {
        6.0 * s.chars().count() as f64
    }

    #[test]
    fn long_paths_break_after_separators() {
        let p = r"C:\Users\someone\AppData\Local\Temp\claude\scratchpad\e2e\cfg\settings.toml";
        let text = format!("Settings file {p} could not be read.");
        let out = break_long_words(&text, 120, w);
        for line in out.lines() {
            for word in line.split(' ') {
                assert!(w(word) <= 120.0, "{word:?} in {out}");
            }
        }
        // Nothing is lost, and breaks fall after a backslash.
        assert_eq!(out.replace('\n', ""), text);
        assert!(out.lines().skip(1).all(|l| !l.starts_with('\\')), "{out}");
    }

    #[test]
    fn short_text_is_unchanged() {
        assert_eq!(
            break_long_words("Session saved.\nOK", 120, w),
            "Session saved.\nOK"
        );
        // No separator: breaks between characters.
        let out = break_long_words(&"x".repeat(50), 60, w);
        assert!(out.lines().all(|l| l.len() <= 10), "{out}");
    }
}
