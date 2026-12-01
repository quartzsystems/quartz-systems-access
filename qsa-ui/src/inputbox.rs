// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! A small modal box that asks for one line of text, with OK and Cancel.
//! A hidden box shows the text as it is typed as dots (for passwords).
//!
//! On Windows it is a dialog of the common controls ([`InputBox::template`]);
//! elsewhere it is drawn with FLTK.

use crate::owner::Owner;
#[cfg(not(windows))]
use std::cell::Cell;
use std::rc::Rc;

#[cfg(not(windows))]
use fltk::app;
#[cfg(not(windows))]
use fltk::enums::Align;
#[cfg(not(windows))]
use fltk::frame::Frame;
#[cfg(not(windows))]
use fltk::input::{Input, SecretInput};
#[cfg(not(windows))]
use fltk::prelude::*;
#[cfg(not(windows))]
use fltk::window::Window;

#[cfg(not(windows))]
use crate::controls;
#[cfg(not(windows))]
use crate::propdialog::center_on;
#[cfg(not(windows))]
use crate::theme::{self, colors};

/// An input box under construction.
pub struct InputBox {
    title: String,
    prompt: String,
    value: String,
    hidden: bool,
}

#[cfg(not(windows))]
/// The text field: plain or hidden.
pub enum Field {
    Plain(Input),
    Hidden(SecretInput),
}

#[cfg(not(windows))]
impl Field {
    /// The text in the field.
    pub fn value(&self) -> String {
        match self {
            Field::Plain(i) => i.value(),
            Field::Hidden(i) => i.value(),
        }
    }
}

impl InputBox {
    /// A box titled `title` showing `prompt` above the field.
    pub fn new(title: &str, prompt: &str) -> InputBox {
        InputBox {
            title: title.to_owned(),
            prompt: prompt.to_owned(),
            value: String::new(),
            hidden: false,
        }
    }

    /// The text the field starts with (selected, so typing replaces it).
    pub fn value(mut self, v: &str) -> InputBox {
        self.value = v.to_owned();
        self
    }

    /// Shows dots instead of what is typed.
    pub fn hidden(mut self, on: bool) -> InputBox {
        self.hidden = on;
        self
    }

    #[cfg(not(windows))]
    /// Builds the window without showing it. The cell is set to true for
    /// OK and false for Cancel.
    pub fn build(&self) -> (Window, Field, Rc<Cell<Option<bool>>>) {
        let (w, h) = (360, 124);
        let m = 12;
        let bw = theme::BUTTON_W;
        let bh = theme::BUTTON_H;
        let mut win = Window::new(0, 0, w, h, None);
        win.set_label(&self.title);
        win.set_color(colors::FACE);
        win.make_modal(true);
        let mut text = Frame::new(m, m, w - 2 * m, 20, None);
        text.set_label(&self.prompt);
        text.set_align(Align::Left | Align::Inside);
        text.set_label_size(theme::UI_SIZE);
        let fy = m + 24;
        let field = if self.hidden {
            let mut i = controls::secret_field(m, fy, w - 2 * m, theme::FIELD_H);
            i.set_value(&self.value);
            Field::Hidden(i)
        } else {
            let mut i = controls::field(m, fy, w - 2 * m, theme::FIELD_H);
            i.set_value(&self.value);
            let _ = i.set_position(self.value.len() as i32);
            let _ = i.set_mark(0);
            Field::Plain(i)
        };
        let answer = Rc::new(Cell::new(None));
        let mut ok = controls::default_button(w - m - 2 * bw - 6, h - m - bh, bw, bh, "OK");
        let a = answer.clone();
        ok.set_callback(move |_| a.set(Some(true)));
        let mut cancel = controls::button(w - m - bw, h - m - bh, bw, bh, "Cancel");
        let a = answer.clone();
        cancel.set_callback(move |_| a.set(Some(false)));
        win.end();
        let a = answer.clone();
        win.set_callback(move |_| a.set(Some(false)));
        (win, field, answer)
    }

    /// Shows the box centred on `parent` and waits. `Some` with the text on
    /// OK.
    #[cfg(windows)]
    pub fn run(&self, parent: Option<&dyn Owner>) -> Option<String> {
        let h = Rc::new(native::Field::new(&self.value));
        let r = crate::native::modal(&self.template(), parent, h.clone());
        (r == qsa_win32::id::OK).then(|| h.typed.take())
    }

    /// The box as a dialog template (Windows): the prompt, the field
    /// ([`native::FIELD`]), OK and Cancel.
    #[cfg(windows)]
    pub fn template(&self) -> qsa_win32::DialogTemplate {
        use qsa_win32::DialogTemplate;
        use qsa_win32::units::{FIELD_HEIGHT, MARGIN, TEXT_HEIGHT};
        let (w, h) = (212, 64);
        let inner = w - 2 * MARGIN;
        let t = DialogTemplate::new(&self.title, w, h).label(
            MARGIN,
            MARGIN,
            inner,
            TEXT_HEIGHT,
            &crate::native::literal(&self.prompt),
        );
        let fy = MARGIN + TEXT_HEIGHT + 3;
        let t = if self.hidden {
            t.password(native::FIELD, MARGIN, fy, inner, FIELD_HEIGHT)
        } else {
            t.edit(native::FIELD, MARGIN, fy, inner, FIELD_HEIGHT)
        };
        t.ok_cancel()
    }

    /// The box as a screenshot view: on Windows the dialog, shown,
    /// captured and closed; elsewhere the FLTK window.
    pub fn view(&self) -> crate::goldens::View {
        #[cfg(windows)]
        {
            let template = self.template();
            let value = self.value.clone();
            crate::goldens::View::image(move || {
                crate::native::capture_modal(&template, Rc::new(native::Field::new(&value)))
            })
        }
        #[cfg(not(windows))]
        {
            crate::goldens::View::Fltk(self.build().0)
        }
    }

    /// Shows the box centred on `parent` and waits. `Some` with the text on
    /// OK.
    #[cfg(not(windows))]
    pub fn run(&self, parent: Option<&dyn Owner>) -> Option<String> {
        let (mut win, field, answer) = self.build();
        center_on(&mut win, parent);
        crate::propdialog::show_placed(&mut win);
        match &field {
            Field::Plain(i) => {
                let _ = i.clone().take_focus();
            }
            Field::Hidden(i) => {
                let _ = i.clone().take_focus();
            }
        }
        while win.shown() {
            app::wait();
            if let Some(ok) = answer.take() {
                win.hide();
                return ok.then(|| field.value());
            }
        }
        None
    }
}

#[cfg(windows)]
mod native {
    use std::cell::RefCell;

    use qsa_win32::{Event, Handler, Hwnd, Reply, code, id};

    /// The field's control id.
    pub const FIELD: u16 = 100;

    /// The dialog's handler: puts the starting text in the field and keeps
    /// what is typed when OK is pressed.
    pub struct Field {
        start: String,
        pub typed: RefCell<String>,
    }

    impl Field {
        pub fn new(start: &str) -> Field {
            Field {
                start: start.to_owned(),
                typed: RefCell::new(String::new()),
            }
        }
    }

    impl Handler for Field {
        fn event(&self, dialog: Hwnd, event: Event<'_>) -> Reply {
            match event {
                // The dialog manager gives the field the focus and selects
                // its text, so typing replaces it.
                Event::InitDialog => {
                    dialog.item(FIELD).set_text(&self.start);
                    Reply::Default
                }
                Event::Command {
                    id: id::OK,
                    code: code::CLICKED,
                } => {
                    *self.typed.borrow_mut() = dialog.item(FIELD).text();
                    dialog.end_dialog(id::OK);
                    Reply::Handled
                }
                _ => Reply::Default,
            }
        }
    }
}
