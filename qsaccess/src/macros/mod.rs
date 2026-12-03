// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Macros for 5250 display sessions.
//!
//! - [`player`]: running a macro, step by step.
//! - [`recorder`]: recording one from what is typed.
//! - [`editor`]: the Macro editor.
//!
//! A `.qsm` file opened on its own (a double-click) asks which open session
//! to run it in, or opens it in the Macro editor: Run Macro, on Windows a
//! dialog of the common controls (`native`), elsewhere FLTK's.

pub mod editor;
#[cfg(windows)]
mod editor_win;
pub mod player;
pub mod recorder;

use qsa_ui::Owner;
#[cfg(not(windows))]
use qsa_ui::chan;
#[cfg(not(windows))]
use qsa_ui::chan::Emit;
use std::path::Path;

#[cfg(not(windows))]
use fltk::prelude::*;
#[cfg(not(windows))]
use fltk::window::Window;
use qsa_config::qsm::MacroFile;
#[cfg(not(windows))]
use qsa_ui::controls;
#[cfg(not(windows))]
use qsa_ui::controls::Switch;
#[cfg(not(windows))]
use qsa_ui::listtable::Cell;
#[cfg(not(windows))]
use qsa_ui::listtable::ListTable;
#[cfg(not(windows))]
use qsa_ui::propdialog::center_on;
#[cfg(not(windows))]
use qsa_ui::theme;
#[cfg(not(windows))]
use qsa_ui::theme::colors;

use crate::app::Shared;

pub const RUN_W: i32 = 420;
pub const RUN_H: i32 = 300;

/// The Run Macro dialog's widgets.
#[cfg(not(windows))]
pub struct RunDialog {
    pub window: Window,
    pub list: ListTable,
}

/// Builds the FLTK Run Macro dialog: `sessions` are (title, system).
#[cfg(not(windows))]
pub fn build_run(name: &str, sessions: &[(String, String)]) -> (RunDialog, chan::Receiver<u8>) {
    let (tx, rx) = chan::channel::<u8>();
    let m = 10;
    let bh = theme::BUTTON_H;
    let bw = theme::BUTTON_W;
    let mut window = Window::new(0, 0, RUN_W, RUN_H, None);
    crate::help::attach(&mut window, crate::help::topic::DISPLAY_5250);
    window.set_label("Run Macro");
    window.set_color(colors::FACE);
    window.make_modal(true);
    let text = run_text(name, sessions.is_empty());
    let mut l = controls::label(m, m, RUN_W - 2 * m, 34, &text);
    l.set_align(fltk::enums::Align::Left | fltk::enums::Align::Inside | fltk::enums::Align::Wrap);
    let mut list = ListTable::new(
        m,
        m + 40,
        RUN_W - 2 * m,
        RUN_H - 3 * m - bh - 40,
        &[("Session", 170), ("System", RUN_W - 2 * m - 170 - 20)],
    );
    let mut edit = controls::button(m, RUN_H - m - bh, bw, bh, "Edit...");
    edit.emit_to(tx, 2);
    let mut run = controls::default_button(
        RUN_W - 2 * m - 2 * bw + m / 2,
        RUN_H - m - bh,
        bw,
        bh,
        "Run",
    );
    run.emit_to(tx, 1);
    let mut cancel = controls::button(RUN_W - m - bw, RUN_H - m - bh, bw, bh, "Cancel");
    cancel.emit_to(tx, 0);
    window.end();
    window.set_callback(move |_| tx.send(0));
    list.set_rows(
        sessions
            .iter()
            .map(|(t, s)| vec![Cell::from(t.as_str()), Cell::from(s.as_str())])
            .collect(),
    );
    list.select(if sessions.is_empty() { None } else { Some(0) });
    Switch::for_button(&mut run).set_enabled(!sessions.is_empty());
    list.on_activate(move |sel| {
        if sel.is_some() {
            tx.send(1);
        }
    });
    (RunDialog { window, list }, rx)
}

/// What Run Macro was left with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Choice {
    /// Run in the session at this row.
    Run(usize),
    Edit,
    Cancel,
}

/// What Run Macro says when no session is open, or above the list.
fn run_text(name: &str, none_open: bool) -> String {
    if none_open {
        format!("No session is open to run {name} in. Open a session first, or edit the macro.")
    } else {
        format!("Run {name} in:")
    }
}

/// Run Macro as a screenshot view: `sessions` are (title, system).
pub fn run_view(name: &str, sessions: &[(String, String)]) -> qsa_ui::goldens::View {
    #[cfg(windows)]
    return native::view(name, sessions);
    #[cfg(not(windows))]
    build_run(name, sessions).0.window.into()
}

/// Asks in Run Macro which of `sessions` to run `name` in.
fn ask_run(name: &str, sessions: &[(String, String)], parent: Option<&dyn Owner>) -> Choice {
    #[cfg(windows)]
    return native::ask(name, sessions, parent);
    #[cfg(not(windows))]
    ask_run_fltk(name, sessions, parent)
}

#[cfg(not(windows))]
fn ask_run_fltk(name: &str, sessions: &[(String, String)], parent: Option<&dyn Owner>) -> Choice {
    let (mut d, rx) = build_run(name, sessions);
    center_on(&mut d.window, parent);
    d.window.show();
    while d.window.shown() {
        qsa_ui::rt::wait();
        match rx.recv() {
            Some(1) => {
                if let Some(i) = d.list.selected() {
                    d.window.hide();
                    return Choice::Run(i);
                }
            }
            Some(2) => {
                d.window.hide();
                return Choice::Edit;
            }
            Some(_) => d.window.hide(),
            None => {}
        }
    }
    Choice::Cancel
}

/// A `.qsm` file opened on its own: asks which open session to run it in,
/// or opens it in the Macro editor.
pub fn open_file(_state: &Shared, path: &Path, parent: Option<&dyn Owner>) {
    let m = match MacroFile::load(path) {
        Ok(m) => m,
        Err(e) => {
            let msg = e.message(path);
            crate::log!("{msg}");
            qsa_ui::msgdetails::show_message(parent, &msg);
            return;
        }
    };
    let open = crate::session::windows();
    let rows: Vec<(String, String)> = open.iter().map(|s| (s.title(), s.system_name())).collect();
    match ask_run(&m.display_name(Some(path)), &rows, parent) {
        Choice::Run(i) => {
            if let Some(s) = open.get(i) {
                s.show();
                s.play(&m, path);
            }
        }
        Choice::Edit => editor::open(path, parent),
        Choice::Cancel => {}
    }
}

#[cfg(windows)]
mod native {
    use std::cell::Cell;
    use std::rc::Rc;

    use qsa_ui::Owner;
    use qsa_win32::units::{BUTTON_HEIGHT, BUTTON_WIDTH, GAP, MARGIN, TEXT_HEIGHT};
    use qsa_win32::{
        Align, Column, DialogTemplate, Event, Handler, Hwnd, ListView, Reply, code, id,
    };

    use super::Choice;

    const TEXT: u16 = 100;
    const LIST: u16 = 101;
    const EDIT: u16 = 102;

    fn template(name: &str, none_open: bool) -> DialogTemplate {
        let (w, h) = (240, 160);
        let by = h - MARGIN - BUTTON_HEIGHT;
        let ly = MARGIN + 2 * TEXT_HEIGHT + 6;
        let cancel_x = w - MARGIN - BUTTON_WIDTH;
        DialogTemplate::new("Run Macro", w, h)
            .note(
                TEXT,
                MARGIN,
                MARGIN,
                w - 2 * MARGIN,
                2 * TEXT_HEIGHT + 2,
                &super::run_text(name, none_open),
            )
            .list_view(LIST, MARGIN, ly, w - 2 * MARGIN, by - 6 - ly)
            .button(EDIT, MARGIN, by, BUTTON_WIDTH, BUTTON_HEIGHT, "&Edit...")
            .default_button(
                id::OK,
                cancel_x - GAP - BUTTON_WIDTH,
                by,
                BUTTON_WIDTH,
                BUTTON_HEIGHT,
                "&Run",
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

    struct Dialog {
        rows: Vec<(String, String)>,
        chosen: Cell<Choice>,
    }

    impl Dialog {
        fn run(&self, d: Hwnd) {
            if let Some(i) = ListView::of(d.item(LIST)).selected() {
                self.chosen.set(Choice::Run(i));
                d.end_dialog(id::OK);
            }
        }
    }

    impl Handler for Dialog {
        fn event(&self, d: Hwnd, event: Event<'_>) -> Reply {
            match event {
                Event::InitDialog => {
                    let list = ListView::of(d.item(LIST));
                    let dpi = d.dpi();
                    let width = list.hwnd().client_rect().width;
                    let first = qsa_win32::metrics::scale(170, dpi);
                    list.set_columns(&[
                        Column::new("Session", first, Align::Left),
                        Column::new("System", (width - first).max(first / 2), Align::Left),
                    ]);
                    list.set_row_count(self.rows.len());
                    let any = !self.rows.is_empty();
                    list.select(any.then_some(0));
                    d.item(id::OK).set_enabled(any);
                    if any {
                        list.hwnd().focus();
                        Reply::Handled
                    } else {
                        Reply::Default
                    }
                }
                Event::ListCell {
                    id: LIST,
                    row,
                    column,
                    cell,
                } => {
                    if let Some((title, system)) = self.rows.get(row) {
                        cell.text
                            .clone_from(if column == 0 { title } else { system });
                    }
                    Reply::Handled
                }
                Event::ListActivate { id: LIST, .. } => {
                    self.run(d);
                    Reply::Handled
                }
                Event::Command {
                    id: id::OK,
                    code: code::CLICKED,
                } => {
                    self.run(d);
                    Reply::Handled
                }
                Event::Command {
                    id: EDIT,
                    code: code::CLICKED,
                } => {
                    self.chosen.set(Choice::Edit);
                    d.end_dialog(EDIT);
                    Reply::Handled
                }
                Event::Help => {
                    crate::help::show(crate::help::topic::DISPLAY_5250);
                    Reply::Handled
                }
                _ => Reply::Default,
            }
        }
    }

    fn dialog(sessions: &[(String, String)]) -> Rc<Dialog> {
        Rc::new(Dialog {
            rows: sessions.to_vec(),
            chosen: Cell::new(Choice::Cancel),
        })
    }

    pub fn ask(name: &str, sessions: &[(String, String)], parent: Option<&dyn Owner>) -> Choice {
        let d = dialog(sessions);
        qsa_ui::native::modal(&template(name, sessions.is_empty()), parent, d.clone());
        d.chosen.get()
    }

    pub fn view(name: &str, sessions: &[(String, String)]) -> qsa_ui::goldens::View {
        let d = dialog(sessions);
        let t = template(name, sessions.is_empty());
        qsa_ui::goldens::View::image(move || qsa_ui::native::capture_modal(&t, d))
    }
}
