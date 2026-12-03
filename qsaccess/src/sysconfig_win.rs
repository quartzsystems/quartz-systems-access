// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! System Configurations on Windows: a dialog of the common controls with
//! the FLTK dialog's list, buttons and status line. The buttons do what
//! they do there ([`crate::sysconfig::act`]).

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;

use qsa_ui::Owner;
use qsa_ui::native::Native;
use qsa_ui::statusbar::Status;
use qsa_win32::units::{BUTTON_HEIGHT, MARGIN, TEXT_HEIGHT};
use qsa_win32::{
    Align, Colour, Column, DialogTemplate, Event, Handler, Hwnd, ListView, Rect, Reply, code, id,
};

use crate::app::Shared;
use crate::mainwin::Ui;
use crate::sysconfig::{COLUMNS, Form, Request, act, chosen_row, rows};

const LIST: u16 = 100;
const NEW: u16 = 101;
const EDIT: u16 = 102;
const DELETE: u16 = 103;
const VERIFY: u16 = 104;
const IMPORT: u16 = 105;
const EXPORT: u16 = 106;
const STATUS: u16 = 107;

/// Each column's width in dialog units, in the order of [`COLUMNS`]: the
/// shares of the list FLTK's columns have, the last filling what is left.
const WIDTHS: [i32; 4] = [92, 120, 28, 50];

fn template() -> DialogTemplate {
    // FLTK's 620 by 360 pixels and its 75-pixel buttons, spaced as there.
    let (w, h) = (354, 190);
    let bw = 43;
    let bx = w - MARGIN - bw;
    let lw = bx - 6 - MARGIN;
    let lh = h - 2 * MARGIN - BUTTON_HEIGHT - 6;
    let by = h - MARGIN - BUTTON_HEIGHT;
    let b = |t: DialogTemplate, id: u16, y: i16, text: &str| {
        t.button(id, bx, y, bw, BUTTON_HEIGHT, text)
    };
    let t =
        DialogTemplate::new("System Configurations", w, h).list_view(LIST, MARGIN, MARGIN, lw, lh);
    let t = b(t, NEW, MARGIN, "&New...");
    let t = b(t, EDIT, MARGIN + 16, "&Edit...");
    let t = b(t, DELETE, MARGIN + 32, "&Delete");
    let t = b(t, VERIFY, MARGIN + 48, "&Verify...");
    let t = b(t, IMPORT, MARGIN + 70, "&Import...");
    let t = b(t, EXPORT, MARGIN + 86, "E&xport...");
    // Close is the default, with the id of Cancel so that Escape presses
    // it too.
    t.note(STATUS, MARGIN, by + 3, lw, TEXT_HEIGHT, "")
        .default_button(id::CANCEL, bx, by, bw, BUTTON_HEIGHT, "Close")
}

struct Dialog {
    state: Shared,
    /// The main window, for what a button does; none for a screenshot.
    ui: Option<Ui>,
    rows: RefCell<Vec<Vec<String>>>,
    window: Cell<Option<Hwnd>>,
    /// The dialog as an owner, from when it starts.
    owner: OnceCell<Native>,
    error: Cell<bool>,
}

impl Dialog {
    fn hwnd(&self) -> Hwnd {
        self.window.get().unwrap_or(Hwnd::from_raw(0))
    }

    fn buttons(&self) {
        let d = self.hwnd();
        let one = ListView::of(d.item(LIST)).selected().is_some();
        for b in [EDIT, DELETE, VERIFY] {
            d.item(b).set_enabled(one);
        }
        d.item(EXPORT)
            .set_enabled(!self.state.borrow().systems.is_empty());
    }
}

/// The dialog's handler; [`Form`] for the buttons' actions.
struct Handle(Rc<Dialog>);

impl Form for Dialog {
    fn fill(&self, state: &Shared, select: Option<&str>) {
        let r: Vec<Vec<String>> = rows(state.borrow().systems.as_slice())
            .into_iter()
            .map(|cells| cells.into_iter().map(|c| c.text).collect())
            .collect();
        let n = r.len();
        *self.rows.borrow_mut() = r;
        let list = ListView::of(self.hwnd().item(LIST));
        list.set_row_count(n);
        list.select(chosen_row(state, select));
        list.redraw_visible();
        self.buttons();
        // The systems, or one's CA list, may have changed.
        crate::certs::changed(state);
    }

    fn selected_row(&self) -> Option<usize> {
        ListView::of(self.hwnd().item(LIST)).selected()
    }

    fn set_status(&self, text: &str, status: Status) {
        self.error.set(status == Status::Error);
        self.hwnd().item(STATUS).set_text(text);
    }

    fn owner(&self) -> &dyn Owner {
        // Set when the dialog starts, before any button can be pressed.
        self.owner.get_or_init(|| Native(self.hwnd()))
    }
}

impl Handler for Handle {
    fn event(&self, d: Hwnd, event: Event<'_>) -> Reply {
        let dl = &self.0;
        match event {
            Event::InitDialog => {
                dl.window.set(Some(d));
                let _ = dl.owner.set(Native(d));
                let list = ListView::of(d.item(LIST));
                let columns: Vec<Column> = COLUMNS
                    .iter()
                    .zip(WIDTHS)
                    .map(|((title, _), w)| {
                        let px = d.dialog_units(Rect::new(0, 0, w, 8)).width;
                        Column::new(title, px, Align::Left)
                    })
                    .collect();
                list.set_columns(&columns);
                dl.fill(&dl.state, None);
                Reply::Default
            }
            Event::ListCell {
                id: LIST,
                row,
                column,
                cell,
            } => {
                if let Some(t) = dl.rows.borrow().get(row).and_then(|r| r.get(column)) {
                    cell.text.clone_from(t);
                }
                Reply::Handled
            }
            Event::ListSelection { id: LIST } => {
                dl.buttons();
                Reply::Handled
            }
            Event::ListActivate { id: LIST, .. } => {
                if let Some(ui) = &dl.ui {
                    act(dl.as_ref(), ui, Request::Edit);
                }
                Reply::Handled
            }
            Event::Command {
                id,
                code: code::CLICKED,
            } => {
                let request = match id {
                    NEW => Request::New,
                    EDIT => Request::Edit,
                    DELETE => Request::Delete,
                    VERIFY => Request::Verify,
                    IMPORT => Request::Import,
                    EXPORT => Request::Export,
                    _ => return Reply::Default,
                };
                if let Some(ui) = &dl.ui {
                    act(dl.as_ref(), ui, request);
                }
                Reply::Handled
            }
            Event::StaticColour { id: STATUS, colour } if dl.error.get() => {
                let (r, g, b) = qsa_ui::theme::colors::STATUS_ERROR.to_rgb();
                *colour = Some(Colour::rgb(r, g, b));
                Reply::Handled
            }
            Event::Help => {
                crate::help::show_at(
                    crate::help::topic::GETTING_STARTED,
                    Some(crate::help::SYSTEM_CONFIGURATIONS),
                );
                Reply::Handled
            }
            _ => Reply::Default,
        }
    }
}

fn handler(state: &Shared, ui: Option<Ui>) -> Rc<Handle> {
    Rc::new(Handle(Rc::new(Dialog {
        state: state.clone(),
        ui,
        rows: RefCell::new(Vec::new()),
        window: Cell::new(None),
        owner: OnceCell::new(),
        error: Cell::new(false),
    })))
}

/// Runs the dialog over the main window until it is closed.
pub fn run(ui: &Ui) {
    let h = handler(&ui.state, Some(ui.clone()));
    qsa_ui::native::modal(&template(), Some(ui.owner()), h);
}

/// The dialog as a screenshot view.
pub fn view(state: &Shared) -> qsa_ui::goldens::View {
    let state = state.clone();
    qsa_ui::goldens::View::image(move || {
        qsa_ui::native::capture_modal(&template(), handler(&state, None))
    })
}
