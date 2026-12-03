// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Verify Connection on Windows: a dialog of the common controls with the
//! FLTK dialog's list of checks, test sign-on and status line. The checks
//! run on their own thread ([`super::spawn`]); the dialog reads their
//! results on a timer while they run, since its own message loop does not
//! hear FLTK's wake-ups.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::mpsc;

use qap_client::Secret;
use qsa_config::System;
use qsa_ui::Owner;
use qsa_ui::native::Native;
use qsa_ui::statusbar::Status;
use qsa_win32::units::{BUTTON_HEIGHT, BUTTON_WIDTH, FIELD_HEIGHT, GAP, MARGIN, TEXT_HEIGHT};
use qsa_win32::{
    Align, Colour, Column, DialogTemplate, Event, Handler, Hwnd, ListView, Rect, Reply, code, id,
};

use super::checks::{self, Check, Outcome};
use super::{COLUMNS, SIGN_ON_WARNING, details, rows, shown, spawn, trust};
use crate::app::Shared;

const LIST: u16 = 100;
const USER: u16 = 101;
const PASSWORD: u16 = 102;
const WARNING: u16 = 103;
const STATUS: u16 = 104;
/// The timer that reads the results while the checks run.
const POLL: usize = 1;

/// Each column's width in dialog units, in the order of [`COLUMNS`].
const WIDTHS: [i32; 3] = [104, 34, 196];

fn template(system: &str) -> DialogTemplate {
    // FLTK's 640 by 304 pixels, the list as high as the header and its
    // seven rows, the group as tight as FLTK's.
    let (w, h) = (366, 167);
    let lw = w - 2 * MARGIN;
    let lh = 87;
    let gy = MARGIN + lh + GAP;
    let gh = 44;
    let x = MARGIN + 7;
    let by = h - MARGIN - BUTTON_HEIGHT;
    let close_x = w - MARGIN - BUTTON_WIDTH;
    DialogTemplate::new(&format!("Verify Connection - {system}"), w, h)
        .list_view(LIST, MARGIN, MARGIN, lw, lh)
        .group(MARGIN, gy, lw, gh, "Test sign-on (optional)")
        .label(x, gy + 12, 34, TEXT_HEIGHT, "&User ID:")
        .edit(USER, x + 36, gy + 10, 90, FIELD_HEIGHT)
        .label(x + 136, gy + 12, 38, TEXT_HEIGHT, "&Password:")
        .password(PASSWORD, x + 176, gy + 10, 90, FIELD_HEIGHT)
        .note(
            WARNING,
            x,
            gy + 26,
            lw - 14,
            2 * TEXT_HEIGHT,
            SIGN_ON_WARNING,
        )
        .note(
            STATUS,
            MARGIN,
            by + 3,
            close_x - GAP - BUTTON_WIDTH - 6 - MARGIN,
            TEXT_HEIGHT,
            "",
        )
        .default_button(
            id::OK,
            close_x - GAP - BUTTON_WIDTH,
            by,
            BUTTON_WIDTH,
            BUTTON_HEIGHT,
            "&Verify",
        )
        .button(
            id::CANCEL,
            close_x,
            by,
            BUTTON_WIDTH,
            BUTTON_HEIGHT,
            "Close",
        )
}

struct Dialog {
    /// The application's state; none for a screenshot.
    state: Option<Shared>,
    sys: RefCell<System>,
    results: RefCell<Vec<(Check, Outcome)>>,
    running: RefCell<Option<mpsc::Receiver<(Check, Outcome)>>>,
    status: Cell<Status>,
    /// The status line to show once the dialog is up (a screenshot's).
    first_status: Option<(String, Status)>,
}

impl Dialog {
    fn set_status(&self, d: Hwnd, text: &str, status: Status) {
        self.status.set(status);
        d.item(STATUS).set_text(text);
    }

    fn redraw(&self, d: Hwnd) {
        ListView::of(d.item(LIST)).redraw_visible();
    }

    fn start(&self, d: Hwnd) {
        self.results.borrow_mut().clear();
        self.redraw(d);
        d.item(id::OK).set_enabled(false);
        let name = self.sys.borrow().name.clone();
        self.set_status(
            d,
            &format!("Verifying the connection to {name}..."),
            Status::Neutral,
        );
        let user = d.item(USER).text().trim().to_owned();
        let sign_on = (!user.is_empty()).then(|| (user, Secret::new(d.item(PASSWORD).text())));
        d.item(PASSWORD).set_text("");
        *self.running.borrow_mut() = Some(spawn(&self.sys.borrow(), sign_on));
        d.set_timer(POLL, 100);
    }

    /// Reads what has come in; once every check is in, the summary, and
    /// the offer to trust a certificate that was not.
    fn poll(&self, d: Hwnd) {
        if let Some(r) = self.running.borrow().as_ref() {
            while let Ok(res) = r.try_recv() {
                self.results.borrow_mut().push(res);
            }
        }
        self.redraw(d);
        if self.results.borrow().len() < Check::ALL.len() {
            return;
        }
        d.kill_timer(POLL);
        self.running.borrow_mut().take();
        d.item(id::OK).set_enabled(true);
        let name = self.sys.borrow().name.clone();
        let results = self.results.borrow().clone();
        let m = checks::summary(&name, &results);
        crate::log!("{m}");
        self.set_status(d, &m.to_string(), shown(&m));
        let Some(state) = &self.state else { return };
        let owner = Native(d);
        let trusted = trust(&owner, state, &name, &results, |m| {
            self.set_status(d, &m.to_string(), Status::Neutral)
        });
        if trusted {
            // Run again with the certificate trusted.
            if let Some(s) = state.borrow().systems.get(&name) {
                *self.sys.borrow_mut() = s.clone();
            }
            self.start(d);
        }
    }
}

impl Handler for Dialog {
    fn event(&self, d: Hwnd, event: Event<'_>) -> Reply {
        match event {
            Event::InitDialog => {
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
                list.set_row_count(Check::ALL.len());
                d.item(USER).set_text(&self.sys.borrow().default_user);
                if let Some((text, status)) = &self.first_status {
                    self.set_status(d, text, *status);
                }
                Reply::Default
            }
            Event::ListCell {
                id: LIST,
                row,
                column,
                cell,
            } => {
                let rows = rows(&self.sys.borrow(), &self.results.borrow());
                if let Some(c) = rows.get(row).and_then(|r| r.get(column)) {
                    cell.text.clone_from(&c.text);
                }
                Reply::Handled
            }
            Event::ListCellColour {
                id: LIST,
                row,
                column: 1,
                colour,
            } => {
                let rows = rows(&self.sys.borrow(), &self.results.borrow());
                if let Some(c) = rows.get(row).and_then(|r| r.get(1))
                    && c.status != Status::Neutral
                {
                    let (r, g, b) = c.status.color().to_rgb();
                    *colour = Some(qsa_win32::metrics::chosen(Colour::rgb(r, g, b)));
                }
                Reply::Handled
            }
            Event::ListActivate { id: LIST, row } => {
                if let Some(c) = Check::ALL.get(row) {
                    details(&Native(d), *c, &self.results.borrow());
                }
                Reply::Handled
            }
            Event::Command {
                id: id::OK,
                code: code::CLICKED,
            } => {
                if self.running.borrow().is_none() && self.state.is_some() {
                    self.start(d);
                }
                Reply::Handled
            }
            Event::Command {
                id: id::CANCEL,
                code: code::CLICKED,
            } => {
                d.item(PASSWORD).set_text("");
                d.kill_timer(POLL);
                Reply::Default
            }
            Event::Timer { id: POLL } => {
                self.poll(d);
                Reply::Handled
            }
            Event::StaticColour { id: STATUS, colour } if self.status.get() != Status::Neutral => {
                let (r, g, b) = self.status.get().color().to_rgb();
                *colour = Some(Colour::rgb(r, g, b));
                Reply::Handled
            }
            Event::Help => {
                crate::help::show(crate::help::topic::VERIFY_CONNECTION);
                Reply::Handled
            }
            _ => Reply::Default,
        }
    }
}

/// Runs the dialog for `sys` until it is closed.
pub fn run(parent: Option<&dyn Owner>, state: &Shared, sys: System) {
    let name = sys.name.clone();
    let d = Rc::new(Dialog {
        state: Some(state.clone()),
        sys: RefCell::new(sys),
        results: RefCell::new(Vec::new()),
        running: RefCell::new(None),
        status: Cell::new(Status::Neutral),
        first_status: None,
    });
    qsa_ui::native::modal(&template(&name), parent, d);
}

/// The dialog for `system` showing `results`, as a screenshot view.
pub fn view(system: &System, results: &[(Check, Outcome)]) -> qsa_ui::goldens::View {
    let first_status = (results.len() == Check::ALL.len()).then(|| {
        let m = checks::summary(&system.name, results);
        (m.to_string(), shown(&m))
    });
    let d = Rc::new(Dialog {
        state: None,
        sys: RefCell::new(system.clone()),
        results: RefCell::new(results.to_vec()),
        running: RefCell::new(None),
        status: Cell::new(Status::Neutral),
        first_status,
    });
    let name = system.name.clone();
    qsa_ui::goldens::View::image(move || qsa_ui::native::capture_modal(&template(&name), d))
}
