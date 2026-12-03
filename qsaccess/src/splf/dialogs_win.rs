// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Printer Output's dialogs on Windows: Move, the delete confirmation,
//! Properties, Print and the summary, as dialogs of the common controls
//! with the FLTK dialogs' parts. The hold choice is a message box, which is
//! the system's task dialog already.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use qap_client::proto::ops::spool::{OutputQueue, SpooledFile};
use qap_client::proto::types::ObjectName;
use qsa_glyph::Glyph;
use qsa_ui::Owner;
use qsa_ui::goldens::View;
use qsa_ui::listtable::Cell as LCell;
use qsa_ui::native::Native;
use qsa_ui::statusbar::Status;
use qsa_win32::controls::{self, Combo};
use qsa_win32::units::{BUTTON_HEIGHT, BUTTON_WIDTH, GAP, MARGIN, TEXT_HEIGHT};
use qsa_win32::{
    Align, Colour, Column, DialogTemplate, Event, Handler, Hwnd, ImageList, ListView, Rect, Reply,
    code, id,
};

use super::dialogs::{DELETE_COLUMNS, what};
use super::model::{self, Done, Outcome};

const TEXT: u16 = 100;
const LIST: u16 = 101;
const CHOICE: u16 = 102;
const TOP: u16 = 103;
const STATUS: u16 = 104;
const ICON: u16 = 105;

/// The rows of a list as it shows them: each cell's text and status.
type Rows = Vec<Vec<(String, Status)>>;

fn rows_of(rows: Vec<Vec<LCell>>) -> Rows {
    rows.into_iter()
        .map(|r| r.into_iter().map(|c| (c.text, c.status)).collect())
        .collect()
}

/// OK and Cancel at the bottom right, the default as given.
fn buttons(t: DialogTemplate, ok: &str, ok_is_default: bool) -> DialogTemplate {
    let (w, h) = (t.width(), t.height());
    let by = h - MARGIN - BUTTON_HEIGHT;
    let cancel_x = w - MARGIN - BUTTON_WIDTH;
    let ok_x = cancel_x - GAP - BUTTON_WIDTH;
    if ok_is_default {
        t.default_button(id::OK, ok_x, by, BUTTON_WIDTH, BUTTON_HEIGHT, ok)
            .button(
                id::CANCEL,
                cancel_x,
                by,
                BUTTON_WIDTH,
                BUTTON_HEIGHT,
                "Cancel",
            )
    } else {
        t.button(id::OK, ok_x, by, BUTTON_WIDTH, BUTTON_HEIGHT, ok)
            .default_button(
                id::CANCEL,
                cancel_x,
                by,
                BUTTON_WIDTH,
                BUTTON_HEIGHT,
                "Cancel",
            )
    }
}

/// A list's columns, given in pixels at 96 DPI, for the dialog's DPI.
fn columns(d: Hwnd, cols: &[(&str, i32)]) {
    let dpi = d.dpi();
    ListView::of(d.item(LIST)).set_columns(
        &cols
            .iter()
            .map(|(t, px)| Column::new(t, qsa_win32::metrics::scale(*px, dpi), Align::Left))
            .collect::<Vec<_>>(),
    );
}

/// A dialog's handler, by kind.
struct Dialog {
    kind: Kind,
    rows: Rows,
    status_error: Cell<bool>,
    /// What OK gave: Move's queue and top, Print's printer.
    moved: RefCell<Option<(ObjectName, bool)>>,
    printed: RefCell<Option<String>>,
    /// The delete confirmation's glyph, kept while it is open.
    glyph: RefCell<Option<ImageList>>,
}

enum Kind {
    Move {
        queues: Vec<String>,
        current: String,
    },
    Delete,
    Properties,
    Print {
        printers: Vec<String>,
        at: usize,
    },
    Summary {
        done: Vec<Done>,
        heading: Status,
    },
}

impl Handler for Dialog {
    fn event(&self, d: Hwnd, event: Event<'_>) -> Reply {
        match event {
            Event::InitDialog => {
                match &self.kind {
                    Kind::Move { queues, current } => {
                        let c = Combo::of(d.item(CHOICE));
                        for q in queues {
                            c.add(q);
                        }
                        c.set_text(current);
                    }
                    Kind::Delete => {
                        // The red cross FLTK's dialog shows, the program's
                        // glyph at 32 pixels: deleting cannot be undone.
                        let dpi = d.dpi();
                        let px = qsa_win32::metrics::scale(32, dpi);
                        let m = qsa_win32::metrics::scale(12, dpi);
                        let mut list = ImageList::new(px);
                        let _ = list.add(&qsa_glyph::rgba_px(Glyph::Cross, px as usize));
                        *self.glyph.borrow_mut() = Some(list);
                        d.item(ICON).set_rect(Rect::new(m, m, px, px));
                        columns(d, &DELETE_COLUMNS);
                        ListView::of(d.item(LIST)).set_row_count(self.rows.len());
                        // Cancel, the default, has the focus.
                        d.item(id::CANCEL).focus();
                        return Reply::Handled;
                    }
                    Kind::Properties => {}
                    Kind::Print { printers, at } => {
                        let c = Combo::of(d.item(CHOICE));
                        for p in printers {
                            c.add(p);
                        }
                        c.select(Some(*at));
                    }
                    Kind::Summary { .. } => {
                        columns(d, &model::SUMMARY_COLUMNS);
                        ListView::of(d.item(LIST)).set_row_count(self.rows.len());
                    }
                }
                Reply::Default
            }
            Event::ListCell {
                id: LIST,
                row,
                column,
                cell,
            } => {
                if let Some(c) = self.rows.get(row).and_then(|r| r.get(column)) {
                    cell.text.clone_from(&c.0);
                }
                Reply::Handled
            }
            Event::ListCellColour {
                id: LIST,
                row,
                column,
                colour,
            } => {
                if let Some(c) = self.rows.get(row).and_then(|r| r.get(column))
                    && c.1 != Status::Neutral
                {
                    let (r, g, b) = c.1.color().to_rgb();
                    *colour = Some(qsa_win32::metrics::chosen(Colour::rgb(r, g, b)));
                }
                Reply::Handled
            }
            Event::ListActivate { id: LIST, row } => {
                if let Kind::Summary { done, .. } = &self.kind
                    && let Some(Done {
                        outcome:
                            Outcome::Refused {
                                server: Some(m), ..
                            },
                        ..
                    }) = done.get(row)
                {
                    qsa_ui::msgdetails::show_system_message(
                        Some(&Native(d)),
                        None,
                        &crate::qap::shown(m),
                    );
                }
                Reply::Handled
            }
            Event::Command {
                id: id::OK,
                code: code::CLICKED,
            } => {
                match &self.kind {
                    Kind::Move { .. } => {
                        let typed = Combo::of(d.item(CHOICE)).text();
                        match model::object_named(&typed) {
                            Some(q) => {
                                *self.moved.borrow_mut() =
                                    Some((q, controls::checked(d.item(TOP))));
                                d.end_dialog(id::OK);
                            }
                            None => {
                                self.status_error.set(true);
                                d.item(STATUS).set_text("Type or pick an output queue.");
                            }
                        }
                    }
                    Kind::Print { printers, .. } => {
                        let i = Combo::of(d.item(CHOICE)).selected();
                        *self.printed.borrow_mut() = i.and_then(|i| printers.get(i).cloned());
                        d.end_dialog(id::OK);
                    }
                    _ => d.end_dialog(id::OK),
                }
                Reply::Handled
            }
            Event::Draw { id: ICON, canvas } => {
                canvas.fill(qsa_win32::metrics::face());
                if let Some(list) = &*self.glyph.borrow() {
                    canvas.image(list, 0, 0, 0);
                }
                Reply::Handled
            }
            Event::StaticColour { id: STATUS, colour } if self.status_error.get() => {
                let (r, g, b) = Status::Error.color().to_rgb();
                *colour = Some(Colour::rgb(r, g, b));
                Reply::Handled
            }
            Event::StaticColour { id: TEXT, colour } => {
                if let Kind::Summary { heading, .. } = &self.kind
                    && *heading != Status::Neutral
                {
                    let (r, g, b) = heading.color().to_rgb();
                    *colour = Some(Colour::rgb(r, g, b));
                    return Reply::Handled;
                }
                Reply::Default
            }
            Event::Help => {
                crate::help::show(crate::help::topic::PRINTER_OUTPUT);
                Reply::Handled
            }
            _ => Reply::Default,
        }
    }
}

fn dialog(kind: Kind, rows: Rows) -> Rc<Dialog> {
    Rc::new(Dialog {
        kind,
        rows,
        status_error: Cell::new(false),
        moved: RefCell::new(None),
        printed: RefCell::new(None),
        glyph: RefCell::new(None),
    })
}

/// A list's height in dialog units for `n` rows, the header and a little.
fn list_height(n: usize) -> i16 {
    14 + 10 * n as i16 + 4
}

fn move_dialog(
    files: &[SpooledFile],
    queues: &[OutputQueue],
    current: &str,
) -> (DialogTemplate, Rc<Dialog>) {
    let (w, h) = (240, 86);
    let iw = w - 2 * MARGIN;
    let t = DialogTemplate::new("Move", w, h)
        .label(
            MARGIN,
            MARGIN,
            iw,
            TEXT_HEIGHT,
            &format!("&Move {} to output queue:", what(files)),
        )
        .combo_editable(CHOICE, MARGIN, MARGIN + 11, iw, 100)
        .check_box(TOP, MARGIN, MARGIN + 30, iw, 10, "To the &top of the queue")
        .note(
            STATUS,
            MARGIN,
            h - MARGIN - 11,
            iw - 2 * BUTTON_WIDTH - GAP - 6,
            TEXT_HEIGHT,
            "",
        );
    let d = dialog(
        Kind::Move {
            queues: model::queue_choices(queues),
            current: current.to_owned(),
        },
        Vec::new(),
    );
    (buttons(t, "OK", true), d)
}

fn delete_dialog(files: &[SpooledFile]) -> (DialogTemplate, Rc<Dialog>) {
    let w = 320;
    let lh = list_height(files.len().clamp(1, 10));
    let h = MARGIN + 20 + 4 + lh + MARGIN + BUTTON_HEIGHT + MARGIN;
    let message = match files {
        [f] => format!(
            "Delete spooled file {} from the system? It cannot be brought back.",
            f.id.file
        ),
        _ => format!(
            "Delete these {} spooled files from the system? They cannot be brought back.",
            files.len()
        ),
    };
    // The text beside the icon, as FLTK's.
    let tx = MARGIN + 28;
    let t = DialogTemplate::new("Delete", w, h)
        .rule(ICON, MARGIN, MARGIN, 20, 20)
        .note(TEXT, tx, MARGIN + 2, w - tx - MARGIN, 20, &message)
        .list_view(LIST, MARGIN, MARGIN + 24, w - 2 * MARGIN, lh);
    let rows = files
        .iter()
        .map(|f| {
            vec![
                (f.id.file.clone(), Status::Neutral),
                (f.id.number.to_string(), Status::Neutral),
                (model::job_text(&f.id.job), Status::Neutral),
                (f.user.clone(), Status::Neutral),
                (model::object_text(&f.outq), Status::Neutral),
            ]
        })
        .collect();
    (buttons(t, "&Delete", false), dialog(Kind::Delete, rows))
}

fn properties_dialog(
    f: &SpooledFile,
    created: &dyn Fn(i64) -> String,
) -> (DialogTemplate, Rc<Dialog>) {
    let fields: Vec<(String, String)> = model::properties(f, created)
        .into_iter()
        .map(|(l, v)| (l.to_string(), v.to_string()))
        .collect();
    let w = 230;
    let rh = TEXT_HEIGHT + 3;
    let h = MARGIN + fields.len() as i16 * rh + MARGIN + BUTTON_HEIGHT + MARGIN;
    let mut t = DialogTemplate::new(&format!("Properties - {}", f.id.file), w, h);
    for (i, (label, value)) in fields.iter().enumerate() {
        let y = MARGIN + i as i16 * rh;
        t = t
            .note(0xFFFF, MARGIN, y, 68, TEXT_HEIGHT, &format!("{label}:"))
            .value(
                0xFFFF,
                MARGIN + 70,
                y,
                w - 2 * MARGIN - 70,
                TEXT_HEIGHT,
                value,
            );
    }
    let t = t.default_button(
        id::OK,
        w - MARGIN - BUTTON_WIDTH,
        h - MARGIN - BUTTON_HEIGHT,
        BUTTON_WIDTH,
        BUTTON_HEIGHT,
        "OK",
    );
    (t, dialog(Kind::Properties, Vec::new()))
}

fn print_dialog(
    f: &SpooledFile,
    printers: &[String],
    default: Option<&str>,
) -> (DialogTemplate, Rc<Dialog>) {
    let (w, h) = (240, 66);
    let iw = w - 2 * MARGIN;
    let t = DialogTemplate::new("Print", w, h)
        .label(
            MARGIN,
            MARGIN,
            iw,
            TEXT_HEIGHT,
            &format!("&Print spooled file {} on:", f.id.file),
        )
        .combo(CHOICE, MARGIN, MARGIN + 11, iw, 120);
    let at = default
        .and_then(|d| printers.iter().position(|p| p == d))
        .unwrap_or(0);
    let d = dialog(
        Kind::Print {
            printers: printers.to_vec(),
            at,
        },
        Vec::new(),
    );
    (buttons(t, "&Print", true), d)
}

fn summary_dialog(done: &[Done]) -> (DialogTemplate, Rc<Dialog>) {
    let w = 376;
    let lh = list_height(done.len().clamp(3, 12));
    let h = MARGIN + 12 + lh + MARGIN + BUTTON_HEIGHT + MARGIN;
    let name = done
        .first()
        .map_or("Actions", |d| model::action_name(&d.action));
    let (heading, status) = model::summary_heading(done);
    let t = DialogTemplate::new(&format!("{name} - {} spooled files", done.len()), w, h)
        .note(TEXT, MARGIN, MARGIN, w - 2 * MARGIN, TEXT_HEIGHT, &heading)
        .list_view(LIST, MARGIN, MARGIN + 12, w - 2 * MARGIN, lh)
        .close_button();
    let rows = rows_of(model::summary_rows(done));
    let d = dialog(
        Kind::Summary {
            done: done.to_vec(),
            heading: status,
        },
        rows,
    );
    (t, d)
}

/// Runs a dialog over `parent`; true when it ended with OK.
fn run(t: &DialogTemplate, d: Rc<Dialog>, parent: Option<&dyn Owner>) -> bool {
    qsa_ui::native::modal(t, parent, d) == id::OK
}

fn capture(t: DialogTemplate, d: Rc<Dialog>) -> View {
    View::image(move || qsa_ui::native::capture_modal(&t, d))
}

pub fn ask_move(
    parent: Option<&dyn Owner>,
    files: &[SpooledFile],
    queues: &[OutputQueue],
    current: &str,
) -> Option<(ObjectName, bool)> {
    let (t, d) = move_dialog(files, queues, current);
    run(&t, d.clone(), parent);
    d.moved.borrow_mut().take()
}

pub fn ask_delete(parent: Option<&dyn Owner>, files: &[SpooledFile]) -> bool {
    let (t, d) = delete_dialog(files);
    run(&t, d, parent)
}

pub fn show_properties(parent: Option<&dyn Owner>, f: &SpooledFile) {
    let (t, d) = properties_dialog(f, &model::local_time);
    run(&t, d, parent);
}

pub fn ask_print(
    parent: Option<&dyn Owner>,
    f: &SpooledFile,
    printers: &[String],
    default: Option<&str>,
) -> Option<String> {
    let (t, d) = print_dialog(f, printers, default);
    run(&t, d.clone(), parent);
    d.printed.borrow_mut().take()
}

pub fn show_summary(parent: Option<&dyn Owner>, done: &[Done]) {
    let (t, d) = summary_dialog(done);
    run(&t, d, parent);
}

pub fn move_view(files: &[SpooledFile], queues: &[OutputQueue], current: &str) -> View {
    let (t, d) = move_dialog(files, queues, current);
    capture(t, d)
}

pub fn delete_view(files: &[SpooledFile]) -> View {
    let (t, d) = delete_dialog(files);
    capture(t, d)
}

pub fn properties_view(f: &SpooledFile, created: &dyn Fn(i64) -> String) -> View {
    let (t, d) = properties_dialog(f, created);
    capture(t, d)
}

pub fn summary_view(done: &[Done]) -> View {
    let (t, d) = summary_dialog(done);
    capture(t, d)
}
