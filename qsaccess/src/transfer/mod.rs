// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Data Transfer: rows between the system's tables and files on this
//! computer ([`qsa_transfer`]), from the task pane's General group.
//!
//! - [`download`]: from the system to a file.
//! - [`upload`]: from a file to the system.
//! - Every run has a connection of its own, attached to the session, and
//!   closes it when done; it runs on a thread of its own with a progress
//!   dialog and Cancel, and ends with a summary (`QAD7030`, `QAD7031`,
//!   `QAD7032`).
//! - Before QAP version 4 the windows do not open: `QAD5001`.
//!
//! The progress dialog and the table picker are dialogs of the common
//! controls on Windows (`native`), FLTK's elsewhere.

pub mod cli;
pub mod download;
#[cfg(windows)]
mod download_win;
pub mod upload;
#[cfg(windows)]
mod upload_win;

use qsa_ui::Owner;
#[cfg(not(windows))]
use std::cell::Cell as StdCell;
#[cfg(not(windows))]
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

#[cfg(not(windows))]
use fltk::frame::Frame;
#[cfg(not(windows))]
use fltk::prelude::*;
#[cfg(not(windows))]
use fltk::window::Window;
use qap_client::proto::Op;
use qsa_config::System;
use qsa_msg::{Message, id};
use qsa_transfer::Progress;
#[cfg(not(windows))]
use qsa_ui::controls;
#[cfg(not(windows))]
use qsa_ui::listtable::Cell;
#[cfg(not(windows))]
use qsa_ui::listtable::ListTable;
use qsa_ui::msgdetails;
#[cfg(not(windows))]
use qsa_ui::theme;
#[cfg(not(windows))]
use qsa_ui::theme::colors;

use crate::app::Shared;
use crate::qap::{self, Handle};

/// A duration as a summary says it: `0.4 s`, `2 min 05 s`.
pub fn took(d: Duration) -> String {
    let s = d.as_secs_f64();
    if s < 60.0 {
        format!("{s:.1} s")
    } else {
        let whole = d.as_secs();
        format!("{} min {:02} s", whole / 60, whole % 60)
    }
}

/// `QAD7030`: transfer `name` moved `rows` rows in `elapsed`.
pub fn complete(name: &str, rows: u64, elapsed: Duration) -> Message {
    qsa_msg::message(
        id::TRANSFER_COMPLETE,
        &[name, &rows.to_string(), &took(elapsed)],
    )
}

/// `QAD7032`: transfer `name` was cancelled.
pub fn cancelled(name: &str) -> Message {
    qsa_msg::message(id::TRANSFER_CANCELLED, &[name])
}

/// `QAD7031`: transfer `name` failed at `row`, line `line` of `file`.
pub fn failed(name: &str, row: u64, line: u64, file: &str, why: &str) -> Message {
    qsa_msg::message(
        id::TRANSFER_FAILED,
        &[
            name,
            &row.to_string(),
            &line.to_string(),
            file,
            why.trim_end_matches('.'),
        ],
    )
}

/// `QAD7036`: transfer `name` from the system failed, leaving `file` as it
/// was. A download has no row to name: the statement or a fetch is refused,
/// or the file cannot be written.
pub fn download_failed(name: &str, file: &str, why: &str) -> Message {
    qsa_msg::message(
        id::DOWNLOAD_FAILED,
        &[name, why.trim_end_matches('.'), file],
    )
}

/// The session on `system` for a transfer, signing on first if there is
/// none; `None` (shown) when the user cancels or the system's QAP version
/// has no `Sql` service (`QAD5001`).
pub fn session(
    parent: Option<&dyn Owner>,
    state: &Shared,
    system: &str,
) -> Option<(System, Handle)> {
    let sys = state.borrow().systems.get(system).cloned()?;
    let h = qap::session(parent, state, &sys.name)?;
    let refused = h.try_lock().ok().and_then(|mut c| {
        let has = c.version().unwrap_or(1);
        c.supports(Op::Prepare).err().map(|_| has)
    });
    if let Some(has) = refused {
        let m = qap::version_needed("Data Transfer", &sys.name, Op::Prepare, has);
        crate::log!("{m}");
        msgdetails::show_message(parent, &m);
        return None;
    }
    Some((sys, h))
}

/// A run's connection: attached to the session, with the job's date
/// style and CCSID.
pub struct RunConnection {
    pub q: qap_client::SqlConnection,
    pub dates: qsa_sql::DateStyle,
    pub ccsid: u16,
}

/// Attaches a connection for a run (`QAD7003` when the session has its 16).
pub fn attach(parent: Option<&dyn Owner>, h: &Handle, sys: &System) -> Option<RunConnection> {
    let a = qap::attach(parent, h, sys, "Data Transfer")?;
    let p = a.profile().clone();
    let ccsid = match p.ccsid {
        0 | 65535 => a.hello().system_ccsid,
        c => c,
    };
    Some(RunConnection {
        q: qap_client::SqlConnection::new(a),
        dates: qsa_sql::DateStyle::job(&p.date_format, &p.date_separator, &p.time_separator),
        ccsid,
    })
}

/// What the progress dialog hears from the run's thread.
enum Msg<T, P> {
    Progress(P),
    Done(T),
}

/// The FLTK progress dialog's widgets.
#[cfg(not(windows))]
pub struct ProgressDialog {
    pub window: Window,
    pub rows: Frame,
    pub cancel: fltk::button::Button,
}

/// The FLTK progress dialog for transfer `name`, not shown.
#[cfg(not(windows))]
pub fn progress_dialog(name: &str) -> ProgressDialog {
    let (w, h) = (380, 120);
    let mut window = Window::new(0, 0, w, h, None);
    crate::help::attach(&mut window, crate::help::topic::DATA_TRANSFER);
    window.set_label(&format!("Transferring {name}"));
    window.set_color(colors::FACE);
    let m = 12;
    let mut what = Frame::new(m, m, w - 2 * m, theme::FIELD_H, None);
    what.set_label(&format!("Transfer {name}"));
    what.set_align(fltk::enums::Align::Left | fltk::enums::Align::Inside);
    what.set_label_size(theme::UI_SIZE);
    let mut rows = Frame::new(m, m + theme::FIELD_H + 4, w - 2 * m, theme::FIELD_H, None);
    rows.set_label("Starting...");
    rows.set_align(fltk::enums::Align::Left | fltk::enums::Align::Inside);
    rows.set_label_size(theme::UI_SIZE);
    let cancel = controls::button(
        w - m - theme::BUTTON_W,
        h - m - theme::BUTTON_H,
        theme::BUTTON_W,
        theme::BUTTON_H,
        "Cancel",
    );
    window.end();
    window.make_modal(true);
    ProgressDialog {
        window,
        rows,
        cancel,
    }
}

/// The progress dialog for transfer `name` showing `rows`, as a
/// screenshot view.
pub fn progress_view(name: &str, rows: &str) -> qsa_ui::goldens::View {
    #[cfg(windows)]
    return native::progress_view(name, rows);
    #[cfg(not(windows))]
    {
        let mut d = progress_dialog(name);
        d.rows.set_label(rows);
        d.window.into()
    }
}

/// The FLTK progress dialog shown, Cancel (or closing it) setting `cancel`.
#[cfg(not(windows))]
struct FltkProgress(ProgressDialog);

#[cfg(not(windows))]
impl FltkProgress {
    fn show(parent: Option<&dyn Owner>, name: &str, cancel: &Arc<AtomicBool>) -> FltkProgress {
        let mut d = progress_dialog(name);
        let c = Arc::clone(cancel);
        let mut rows = d.rows.clone();
        d.cancel.set_callback(move |b| {
            c.store(true, Ordering::SeqCst);
            b.deactivate();
            rows.set_label("Cancelling...");
        });
        let c = Arc::clone(cancel);
        d.window
            .set_callback(move |_| c.store(true, Ordering::SeqCst));
        qsa_ui::propdialog::center_on(&mut d.window, parent);
        qsa_ui::propdialog::show_placed(&mut d.window);
        FltkProgress(d)
    }

    fn set_rows(&mut self, text: &str) {
        self.0.rows.set_label(text);
        self.0.rows.redraw();
    }

    fn close(mut self) {
        self.0.window.hide();
    }
}

/// The progress line: `1,500 rows, 2.5 s`.
pub fn progress_text(p: Progress) -> String {
    format!("{} rows, {}", p.rows, took(p.elapsed))
}

/// Runs `work` on a thread of its own with the progress dialog for
/// `name`; Cancel (or closing the dialog) sets the flag `work` gets. Other
/// windows go on meanwhile. What `work` returned.
pub fn with_progress<T: Send + 'static>(
    parent: Option<&dyn Owner>,
    name: &str,
    work: impl FnOnce(&dyn Fn(Progress), &AtomicBool) -> T + Send + 'static,
) -> T {
    with_progress_as(parent, name, progress_text, work)
}

/// [`with_progress`] for work whose progress is a `P`, shown as `text`
/// makes it.
pub fn with_progress_as<T: Send + 'static, P: Send + 'static>(
    parent: Option<&dyn Owner>,
    name: &str,
    text: impl Fn(P) -> String,
    work: impl FnOnce(&dyn Fn(P), &AtomicBool) -> T + Send + 'static,
) -> T {
    let (tx, rx) = mpsc::channel::<Msg<T, P>>();
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&cancel);
    let ptx = tx.clone();
    std::thread::spawn(move || {
        let report = move |p: P| {
            let _ = ptx.send(Msg::Progress(p));
            qsa_ui::rt::awake();
        };
        let r = work(&report, &flag);
        let _ = tx.send(Msg::Done(r));
        qsa_ui::rt::awake();
    });
    #[cfg(windows)]
    #[allow(unused_mut)]
    let mut d = native::Progress::show(parent, name, &cancel);
    #[cfg(not(windows))]
    let mut d = FltkProgress::show(parent, name, &cancel);
    loop {
        let _ = qsa_ui::rt::wait_for(0.05);
        loop {
            match rx.try_recv() {
                Ok(Msg::Progress(p)) => {
                    if !cancel.load(Ordering::SeqCst) {
                        d.set_rows(&text(p));
                    }
                }
                Ok(Msg::Done(r)) => {
                    d.close();
                    return r;
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    panic!("the transfer thread ended without an answer")
                }
            }
        }
    }
}

/// Picks a schema and a table from the system's catalog, on the shared
/// connection; `None` when the user cancels.
pub fn pick_table(parent: Option<&dyn Owner>, h: &Handle, title: &str) -> Option<(String, String)> {
    let schemas = match qap::busy(|| qap::lock(h).all_schemas("%")) {
        Ok(s) => s,
        Err(e) => {
            crate::log!("schemas: {e}");
            return None;
        }
    };
    #[cfg(windows)]
    return native::pick_table(
        parent,
        h,
        title,
        schemas
            .iter()
            .map(|s| (s.name.clone(), s.text.clone()))
            .collect(),
    );
    #[cfg(not(windows))]
    pick_table_fltk(parent, h, title, schemas)
}

#[cfg(not(windows))]
fn pick_table_fltk(
    parent: Option<&dyn Owner>,
    h: &Handle,
    title: &str,
    schemas: Vec<qap_client::proto::ops::sql::Schema>,
) -> Option<(String, String)> {
    let (w, hh) = (640, 420);
    let mut win = Window::new(0, 0, w, hh, None);
    crate::help::attach(&mut win, crate::help::topic::DATA_TRANSFER);
    win.set_label(title);
    win.set_color(colors::FACE);
    win.make_modal(true);
    let m = 10;
    let (bw, bh) = (theme::BUTTON_W, theme::BUTTON_H);
    let lh = hh - 3 * m - bh;
    let mut left = ListTable::new(m, m, 240, lh, &[("Schema", 100), ("Text", 120)]);
    left.set_rows(
        schemas
            .iter()
            .map(|s| vec![Cell::from(s.name.as_str()), Cell::from(s.text.as_str())])
            .collect(),
    );
    let mut right = ListTable::new(
        m + 250,
        m,
        w - 2 * m - 250,
        lh,
        &[("Table", 120), ("Kind", 90), ("Text", 150)],
    );
    let mut ok = controls::default_button(w - m - 2 * bw - 6, hh - m - bh, bw, bh, "OK");
    let mut cancel = controls::button(w - m - bw, hh - m - bh, bw, bh, "Cancel");
    win.end();
    let tables: Rc<std::cell::RefCell<Vec<qap_client::proto::ops::sql::Table>>> = Rc::default();
    {
        let (h, t, mut r, names) = (
            Arc::clone(h),
            tables.clone(),
            right.clone(),
            schemas.clone(),
        );
        left.on_select(move |row| {
            let Some(s) = row.and_then(|i| names.get(i)) else {
                return;
            };
            let schema = s.name.clone();
            let got = qap::busy(|| qap::lock(&h).all_tables(&schema, "%", &[])).unwrap_or_default();
            r.set_rows(
                got.iter()
                    .map(|t| {
                        vec![
                            Cell::from(t.name.as_str()),
                            Cell::from(kind_name(t.kind)),
                            Cell::from(t.text.as_str()),
                        ]
                    })
                    .collect(),
            );
            *t.borrow_mut() = got;
        });
    }
    let chosen = Rc::new(StdCell::new(false));
    {
        let (c, mut wn) = (chosen.clone(), win.clone());
        ok.set_callback(move |_| {
            c.set(true);
            wn.hide();
        });
        let (c, mut wn) = (chosen.clone(), win.clone());
        right.on_activate(move |row| {
            if row.is_some() {
                c.set(true);
                wn.hide();
            }
        });
        let mut wn = win.clone();
        cancel.set_callback(move |_| wn.hide());
    }
    qsa_ui::propdialog::center_on(&mut win, parent);
    qsa_ui::propdialog::show_placed(&mut win);
    while win.shown() {
        qsa_ui::rt::wait();
    }
    if !chosen.get() {
        return None;
    }
    let t = tables.borrow();
    right
        .selected()
        .and_then(|i| t.get(i))
        .map(|t| (t.schema.clone(), t.name.clone()))
}

/// A catalog entry's kind where the user sees it.
pub fn kind_name(k: qap_client::proto::ops::sql::TableKind) -> &'static str {
    use qap_client::proto::ops::sql::TableKind;
    match k {
        TableKind::Table => "Table",
        TableKind::View => "View",
        TableKind::Alias => "Alias",
        TableKind::PhysicalFile => "Physical file",
        TableKind::LogicalFile => "Logical file",
    }
}

/// The file pattern of request files.
pub const REQUEST_PATTERN: &str = "Transfer requests (*.qdx)\tAll Files (*)";

/// Opens the request at `path` (a double-click, File > Open, a window's
/// Open Request): the window for its direction, filled in, ready to run.
pub fn open_request(state: &Shared, path: &std::path::Path, parent: Option<&dyn Owner>) {
    match qsa_transfer::request::load(path) {
        Ok(r) => {
            if state.borrow().systems.get(r.system()).is_none() {
                let m = qsa_msg::message(id::SYSTEM_NOT_CONFIGURED, &[r.system()]);
                crate::log!("{m}");
                msgdetails::show_message(parent, &m);
                return;
            }
            crate::log!("opening request {}", path.display());
            match r {
                qsa_transfer::request::Request::Download {
                    system,
                    download: d,
                } => {
                    download::open(parent, state, &system, Some(&d));
                }
                qsa_transfer::request::Request::Upload { system, upload: u } => {
                    upload::open(parent, state, &system, Some(&u));
                }
                qsa_transfer::request::Request::Files { system, files } => {
                    crate::ifs::open_request(parent, state, &system, files);
                }
            }
        }
        Err(e) => {
            let m = qsa_msg::message(
                id::SESSION_FILE_UNREADABLE,
                &[&path.display().to_string(), &e.to_string()],
            );
            crate::log!("{m}");
            msgdetails::show_message(parent, &m);
        }
    }
}

/// Save Request: asks where, writes `r` there; `QAD7040` when saved.
pub fn save_request(r: &qsa_transfer::request::Request) -> Option<Result<Message, String>> {
    let stem = r.file().file_stem().map_or_else(
        || "transfer".to_owned(),
        |s| s.to_string_lossy().into_owned(),
    );
    let mut p = crate::files::choose_save(
        "Save Transfer Request",
        REQUEST_PATTERN,
        &format!("{stem}.qdx"),
    )?;
    if p.extension().is_none() {
        p.set_extension(qsa_transfer::request::EXTENSION);
    }
    Some(match qsa_transfer::request::save(r, &p) {
        Ok(()) => {
            let m = qsa_msg::message(id::REQUEST_SAVED, &[&p.display().to_string()]);
            crate::log!("{m}");
            Ok(m)
        }
        Err(e) => Err(format!("{} cannot be written: {e}", p.display())),
    })
}

/// Open Request: asks for a request file and opens it.
pub fn choose_request(state: &Shared, parent: Option<&dyn Owner>) {
    if let Some(p) = crate::files::choose_open("Open Transfer Request", REQUEST_PATTERN) {
        open_request(state, &p, parent);
    }
}

#[cfg(windows)]
mod native {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use qap_client::proto::ops::sql::Table;
    use qsa_ui::Owner;
    use qsa_win32::units::{BUTTON_HEIGHT, BUTTON_WIDTH, MARGIN, TEXT_HEIGHT};
    use qsa_win32::{
        Align, Column, DialogTemplate, Event, Handler, Hwnd, ListView, ModelessDialog, Reply, code,
        id,
    };

    use crate::qap::{self, Handle};

    const WHAT: u16 = 100;
    const ROWS: u16 = 101;
    const SCHEMAS: u16 = 102;
    const TABLES: u16 = 103;

    fn progress_template(name: &str, rows: &str) -> DialogTemplate {
        let (w, h) = (230, 64);
        DialogTemplate::new(&format!("Transferring {name}"), w, h)
            .value(
                WHAT,
                MARGIN,
                MARGIN,
                w - 2 * MARGIN,
                TEXT_HEIGHT,
                &format!("Transfer {name}"),
            )
            .value(
                ROWS,
                MARGIN,
                MARGIN + TEXT_HEIGHT + 4,
                w - 2 * MARGIN,
                TEXT_HEIGHT,
                rows,
            )
            .default_button(
                id::CANCEL,
                w - MARGIN - BUTTON_WIDTH,
                h - MARGIN - BUTTON_HEIGHT,
                BUTTON_WIDTH,
                BUTTON_HEIGHT,
                "Cancel",
            )
    }

    /// Cancel (or closing the dialog) sets the run's flag.
    struct ProgressHandler {
        cancel: Option<Arc<AtomicBool>>,
    }

    impl Handler for ProgressHandler {
        fn event(&self, d: Hwnd, event: Event<'_>) -> Reply {
            match event {
                Event::Command {
                    id: id::CANCEL,
                    code: code::CLICKED,
                } => {
                    if let Some(c) = &self.cancel {
                        c.store(true, Ordering::SeqCst);
                        d.item(id::CANCEL).set_enabled(false);
                        d.item(ROWS).set_text("Cancelling...");
                    }
                    Reply::Handled
                }
                Event::Help => {
                    crate::help::show(crate::help::topic::DATA_TRANSFER);
                    Reply::Handled
                }
                _ => Reply::Default,
            }
        }
    }

    /// The progress dialog shown, its owner off until it goes.
    pub struct Progress {
        dialog: ModelessDialog,
        owner: Option<Hwnd>,
    }

    impl Progress {
        pub fn show(parent: Option<&dyn Owner>, name: &str, cancel: &Arc<AtomicBool>) -> Progress {
            let owner = qsa_ui::native::owner(parent);
            let dialog = progress_template(name, "Starting...")
                .create_modeless(
                    owner,
                    Rc::new(ProgressHandler {
                        cancel: Some(Arc::clone(cancel)),
                    }),
                )
                .expect("the progress dialog can be made");
            qsa_ui::native::centre(dialog.hwnd(), parent);
            if let Some(o) = owner {
                o.set_enabled(false);
            }
            dialog.hwnd().set_visible(true);
            Progress { dialog, owner }
        }

        pub fn set_rows(&self, text: &str) {
            self.dialog.hwnd().item(ROWS).set_text(text);
        }

        pub fn close(self) {}
    }

    impl Drop for Progress {
        fn drop(&mut self) {
            // The owner on again before the dialog goes, so it is the one
            // that takes the focus back.
            if let Some(o) = self.owner {
                o.set_enabled(true);
            }
        }
    }

    pub fn progress_view(name: &str, rows: &str) -> qsa_ui::goldens::View {
        let t = progress_template(name, rows);
        qsa_ui::goldens::View::image(move || {
            qsa_ui::native::capture_modal(&t, Rc::new(ProgressHandler { cancel: None }))
        })
    }

    /// Columns given in pixels at 96 DPI, for the dialog's DPI.
    fn columns(list: ListView, dpi: u32, cols: &[(&str, i32)]) {
        list.set_columns(
            &cols
                .iter()
                .map(|(t, px)| Column::new(t, qsa_win32::metrics::scale(*px, dpi), Align::Left))
                .collect::<Vec<_>>(),
        );
    }

    struct Picker {
        h: Handle,
        schemas: Vec<(String, String)>,
        tables: RefCell<Vec<Table>>,
        loaded: Cell<Option<usize>>,
        chosen: RefCell<Option<(String, String)>>,
    }

    impl Picker {
        fn load(&self, d: Hwnd) {
            let row = ListView::of(d.item(SCHEMAS)).selected();
            if row == self.loaded.get() {
                return;
            }
            self.loaded.set(row);
            let Some((schema, _)) = row.and_then(|i| self.schemas.get(i)) else {
                return;
            };
            let h = &self.h;
            let got = qap::busy(|| qap::lock(h).all_tables(schema, "%", &[])).unwrap_or_default();
            let n = got.len();
            *self.tables.borrow_mut() = got;
            let list = ListView::of(d.item(TABLES));
            list.set_row_count(n);
            list.redraw_visible();
        }

        fn choose(&self, d: Hwnd) {
            let t = self.tables.borrow();
            *self.chosen.borrow_mut() = ListView::of(d.item(TABLES))
                .selected()
                .and_then(|i| t.get(i))
                .map(|t| (t.schema.clone(), t.name.clone()));
            d.end_dialog(id::OK);
        }
    }

    impl Handler for Picker {
        fn event(&self, d: Hwnd, event: Event<'_>) -> Reply {
            match event {
                Event::InitDialog => {
                    let dpi = d.dpi();
                    columns(
                        ListView::of(d.item(SCHEMAS)),
                        dpi,
                        &[("Schema", 100), ("Text", 120)],
                    );
                    columns(
                        ListView::of(d.item(TABLES)),
                        dpi,
                        &[("Table", 120), ("Kind", 90), ("Text", 150)],
                    );
                    ListView::of(d.item(SCHEMAS)).set_row_count(self.schemas.len());
                    Reply::Default
                }
                Event::ListCell {
                    id: SCHEMAS,
                    row,
                    column,
                    cell,
                } => {
                    if let Some((name, text)) = self.schemas.get(row) {
                        cell.text.clone_from(if column == 0 { name } else { text });
                    }
                    Reply::Handled
                }
                Event::ListCell {
                    id: TABLES,
                    row,
                    column,
                    cell,
                } => {
                    if let Some(t) = self.tables.borrow().get(row) {
                        cell.text = match column {
                            0 => t.name.clone(),
                            1 => super::kind_name(t.kind).to_owned(),
                            _ => t.text.clone(),
                        };
                    }
                    Reply::Handled
                }
                Event::ListSelection { id: SCHEMAS } => {
                    self.load(d);
                    Reply::Handled
                }
                Event::ListActivate { id: TABLES, .. } => {
                    if ListView::of(d.item(TABLES)).selected().is_some() {
                        self.choose(d);
                    }
                    Reply::Handled
                }
                Event::Command {
                    id: id::OK,
                    code: code::CLICKED,
                } => {
                    self.choose(d);
                    Reply::Handled
                }
                Event::Help => {
                    crate::help::show(crate::help::topic::DATA_TRANSFER);
                    Reply::Handled
                }
                _ => Reply::Default,
            }
        }
    }

    pub fn pick_table(
        parent: Option<&dyn Owner>,
        h: &Handle,
        title: &str,
        schemas: Vec<(String, String)>,
    ) -> Option<(String, String)> {
        let (w, hh) = (370, 230);
        let lh = hh - 3 * MARGIN - BUTTON_HEIGHT;
        let lw = 140;
        let t = DialogTemplate::new(title, w, hh)
            .list_view(SCHEMAS, MARGIN, MARGIN, lw, lh)
            .list_view(TABLES, MARGIN + lw + 6, MARGIN, w - 2 * MARGIN - lw - 6, lh)
            .ok_cancel();
        let p = Rc::new(Picker {
            h: Arc::clone(h),
            schemas,
            tables: RefCell::new(Vec::new()),
            loaded: Cell::new(None),
            chosen: RefCell::new(None),
        });
        qsa_ui::native::modal(&t, parent, p.clone());
        p.chosen.borrow_mut().take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summaries() {
        assert_eq!(took(Duration::from_millis(400)), "0.4 s");
        assert_eq!(took(Duration::from_secs(125)), "2 min 05 s");
        assert_eq!(
            complete("assets.csv", 12, Duration::from_millis(400)).text,
            "Transfer assets.csv complete: 12 rows in 0.4 s."
        );
        assert_eq!(
            download_failed("assets.csv", "out.csv", "SQL0204: NOSUCH not found.").text,
            "Transfer assets.csv failed: SQL0204: NOSUCH not found."
        );
        assert_eq!(
            failed("up.csv", 7, 8, "up.csv", "SQL0803: Duplicate key.").text,
            "Transfer up.csv failed at row 7 (line 8 of up.csv): SQL0803: Duplicate key."
        );
        assert_eq!(cancelled("x").id, "QAD7032");
        assert_eq!(
            progress_text(Progress {
                rows: 1500,
                elapsed: Duration::from_millis(2500)
            }),
            "1500 rows, 2.5 s"
        );
    }
}
