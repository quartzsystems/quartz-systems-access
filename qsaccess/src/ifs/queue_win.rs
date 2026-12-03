// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The transfer options dialog on Windows: a dialog of the common controls
//! with the FLTK dialog's choices. What it shows stays from one run to the
//! next, as the FLTK dialog's widgets keep it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use qsa_transfer::files::{Options, Policy};
use qsa_ui::Owner;
use qsa_win32::controls::{self, Combo};
use qsa_win32::units::{BUTTON_HEIGHT, BUTTON_WIDTH, GAP, MARGIN, TEXT_HEIGHT};
use qsa_win32::{DialogTemplate, Event, Handler, Hwnd, Reply, code, id};

use super::queue::{Asked, CCSIDS, POLICIES, ccsid_of};

const BINARY: u16 = 100;
const TEXT: u16 = 101;
const CCSID: u16 = 102;
const CRLF: u16 = 103;
const EXISTING: u16 = 104;
const SAVE_REQUEST: u16 = 105;
const OPEN_REQUEST: u16 = 106;
const NOTE: u16 = 107;

/// What the dialog shows: text or binary, the CCSID as typed, line
/// endings, and the policy's place.
#[derive(Clone)]
struct Fields {
    text: bool,
    ccsid: String,
    crlf: bool,
    existing: usize,
}

fn template(what: &str) -> DialogTemplate {
    // The buttons are 12 pixels below the note's text, as FLTK's are.
    let (w, h) = (252, 145);
    let x = MARGIN + 7;
    let fw = w - 2 * MARGIN;
    let lw = 86;
    let by = h - MARGIN - BUTTON_HEIGHT;
    let cancel_x = w - MARGIN - BUTTON_WIDTH;
    DialogTemplate::new(&format!("Transfer Options - {what}"), w, h)
        .label(MARGIN, MARGIN, fw, TEXT_HEIGHT, "Transfer files as:")
        .radio_button(
            BINARY,
            x,
            MARGIN + 12,
            fw - 7,
            10,
            "&Binary: the bytes as they are",
            true,
        )
        .radio_button(
            TEXT,
            x,
            MARGIN + 25,
            fw - 7,
            10,
            "&Text: converted by the system between its CCSID and UTF-8",
            false,
        )
        .label(
            MARGIN,
            MARGIN + 44,
            lw,
            TEXT_HEIGHT,
            "&CCSID for new files:",
        )
        .combo_editable(CCSID, MARGIN + lw, MARGIN + 42, fw - lw, 120)
        .check_box(
            CRLF,
            MARGIN,
            MARGIN + 60,
            fw,
            10,
            "Change &line endings: LF on the system, CR LF on this computer",
        )
        .label(
            MARGIN,
            MARGIN + 79,
            lw,
            TEXT_HEIGHT,
            "If a file already &exists:",
        )
        .combo(EXISTING, MARGIN + lw, MARGIN + 77, 90, 80)
        .note(
            NOTE,
            MARGIN,
            MARGIN + 96,
            fw,
            2 * TEXT_HEIGHT + 2,
            "Text mode changes only line endings here; the characters are converted by the \
             system.",
        )
        .button(
            SAVE_REQUEST,
            MARGIN,
            by,
            62,
            BUTTON_HEIGHT,
            "&Save Request...",
        )
        .button(
            OPEN_REQUEST,
            MARGIN + 62 + GAP,
            by,
            62,
            BUTTON_HEIGHT,
            "&Open Request...",
        )
        .default_button(
            id::OK,
            cancel_x - GAP - BUTTON_WIDTH,
            by,
            BUTTON_WIDTH,
            BUTTON_HEIGHT,
            "OK",
        )
        .button(
            id::CANCEL,
            cancel_x,
            by,
            BUTTON_WIDTH,
            BUTTON_HEIGHT,
            "Cancel",
        )
}

/// The dialog's handler: what it shows, and the button chosen.
struct Dialog {
    fields: RefCell<Fields>,
    answer: Cell<Option<Asked>>,
}

impl Dialog {
    fn read(&self, d: Hwnd) {
        *self.fields.borrow_mut() = Fields {
            text: controls::checked(d.item(TEXT)),
            ccsid: Combo::of(d.item(CCSID)).text(),
            crlf: controls::checked(d.item(CRLF)),
            existing: Combo::of(d.item(EXISTING)).selected().unwrap_or(0),
        };
    }
}

impl Handler for Dialog {
    fn event(&self, d: Hwnd, event: Event<'_>) -> Reply {
        match event {
            Event::InitDialog => {
                let f = self.fields.borrow().clone();
                controls::set_checked(d.item(TEXT), f.text);
                controls::set_checked(d.item(BINARY), !f.text);
                let ccsid = Combo::of(d.item(CCSID));
                for (_, label) in CCSIDS {
                    ccsid.add(label);
                }
                ccsid.set_text(&f.ccsid);
                controls::set_checked(d.item(CRLF), f.crlf);
                d.item(CRLF).set_enabled(f.text);
                let existing = Combo::of(d.item(EXISTING));
                for (_, label) in POLICIES {
                    existing.add(label);
                }
                existing.select(Some(f.existing));
                // Grey, as FLTK's note is.
                d.item(NOTE).set_enabled(false);
                Reply::Default
            }
            Event::Command {
                id: id @ (BINARY | TEXT),
                code: code::CLICKED,
            } => {
                // Line endings only mean something for text.
                d.item(CRLF).set_enabled(id == TEXT);
                Reply::Handled
            }
            Event::Command {
                id: id @ (id::OK | id::CANCEL | SAVE_REQUEST | OPEN_REQUEST),
                code: code::CLICKED,
            } => {
                self.read(d);
                self.answer.set(Some(match id {
                    id::OK => Asked::Ok,
                    SAVE_REQUEST => Asked::SaveRequest,
                    OPEN_REQUEST => Asked::OpenRequest,
                    _ => Asked::Cancel,
                }));
                d.end_dialog(id);
                Reply::Handled
            }
            Event::Help => {
                crate::help::show(crate::help::topic::INTEGRATED_FILE_SYSTEM);
                Reply::Handled
            }
            _ => Reply::Default,
        }
    }
}

/// The dialog for a batch, what it shows kept between runs.
pub struct OptionsDialog {
    template: DialogTemplate,
    dialog: Rc<Dialog>,
}

impl OptionsDialog {
    /// The dialog for `what` (the batch, for its title), showing `o`.
    pub fn new(what: &str, o: Options) -> OptionsDialog {
        let ccsid = CCSIDS
            .iter()
            .find(|(c, _)| *c == o.ccsid)
            .map_or_else(|| o.ccsid.to_string(), |(_, l)| (*l).to_owned());
        OptionsDialog {
            template: template(what),
            dialog: Rc::new(Dialog {
                fields: RefCell::new(Fields {
                    text: o.text,
                    ccsid,
                    crlf: o.crlf,
                    existing: POLICIES
                        .iter()
                        .position(|(p, _)| *p == o.existing)
                        .unwrap_or(0),
                }),
                answer: Cell::new(None),
            }),
        }
    }

    /// The options as shown; `None` when the CCSID is not a number.
    pub fn options(&self) -> Option<Options> {
        let f = self.dialog.fields.borrow();
        Some(Options {
            text: f.text,
            ccsid: ccsid_of(&f.ccsid)?,
            crlf: f.crlf,
            existing: POLICIES.get(f.existing).map_or(Policy::Ask, |(p, _)| *p),
        })
    }

    /// Shows the dialog over `parent` until a button is chosen.
    pub fn run(&mut self, parent: Option<&dyn Owner>) -> Asked {
        self.dialog.answer.set(None);
        qsa_ui::native::modal(&self.template, parent, self.dialog.clone());
        self.dialog.answer.get().unwrap_or(Asked::Cancel)
    }

    /// The dialog as a screenshot view.
    pub fn view(&self) -> qsa_ui::goldens::View {
        let t = self.template.clone();
        let d = Rc::new(Dialog {
            fields: RefCell::new(self.dialog.fields.borrow().clone()),
            answer: Cell::new(None),
        });
        qsa_ui::goldens::View::image(move || qsa_ui::native::capture_modal(&t, d))
    }
}
