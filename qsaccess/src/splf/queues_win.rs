// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Output Queues on Windows: a window of the common controls with the
//! FLTK window's parts, behind the same [`View`]. Enter in the library
//! presses Go (the default button); a double-click opens a queue.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use qsa_ui::Owner;
use qsa_ui::chan::Sender;
use qsa_ui::listtable::Cell as LCell;
use qsa_ui::native::Native;
use qsa_ui::statusbar::Status;
use qsa_win32::controls::{self, Combo};
use qsa_win32::metrics::scale;
use qsa_win32::{
    Align, Colour, Column, Event, Font, Handler, Hwnd, ListView, Rect, Reply, StatusBar, Window,
    WindowOptions, code, id,
};

use super::queues::{COLUMNS, Cmd, H, View, W};

const LIBRARY: u16 = 100;
const LIST: u16 = 101;
const PREVIOUS: u16 = 102;
const NEXT: u16 = 103;
const PAGING: u16 = 104;
const STATUS: u16 = 105;
/// Go is the default button: Enter in the library presses it.
const GO: u16 = id::OK;

/// A row as the list shows it: each cell's text and status.
type Row = Vec<(String, Status)>;

struct State {
    tx: Sender<Cmd>,
    font: RefCell<Option<Font>>,
    rows: RefCell<Vec<Row>>,
    label: Cell<Option<Hwnd>>,
    status: Cell<Option<StatusBar>>,
}

impl State {
    fn create(&self, w: Hwnd) {
        self.label.set(Some(controls::label(w, "&Library:")));
        let lib = Combo::editable(w, LIBRARY);
        for v in ["*ALL", "*LIBL"] {
            lib.add(v);
        }
        lib.set_text("*ALL");
        controls::button(w, GO, "&Go", true);
        let list = ListView::create(w, LIST);
        let dpi = w.dpi();
        list.set_columns(
            &COLUMNS
                .iter()
                .map(|(t, px)| Column::new(t, scale(*px, dpi), Align::Left))
                .collect::<Vec<_>>(),
        );
        controls::button(w, PREVIOUS, "&Previous", false);
        controls::button(w, NEXT, "&Next", false);
        controls::status_text(w, PAGING, "");
        self.status.set(Some(StatusBar::create(w, STATUS)));
        let font = Font::message(dpi);
        w.set_font_all(&font);
        *self.font.borrow_mut() = Some(font);
    }

    fn layout(&self, w: Hwnd, width: i32, height: i32) {
        let s = |v: i32| scale(v, w.dpi());
        let (m, fh, bw, bh) = (s(8), s(21), s(75), s(23));
        let Some(status) = self.status.get() else {
            return;
        };
        status.place();
        let sh = status.height();
        // A message and a status, the status FLTK's 180 pixels wide.
        status.set_parts(&[(width - s(184)).max(s(100)), -1]);
        if let Some(l) = self.label.get() {
            l.set_rect(Rect::new(m, m + s(3), s(50), s(16)));
        }
        w.item(LIBRARY)
            .set_rect(Rect::new(m + s(50), m, s(160), s(200)));
        w.item(GO).set_rect(Rect::new(m + s(220), m - s(1), bw, bh));
        let ly = m + fh + s(8);
        let py = height - sh - s(4) - bh;
        w.item(LIST)
            .set_rect(Rect::new(m, ly, width - 2 * m, (py - s(4) - ly).max(s(40))));
        w.item(PREVIOUS).set_rect(Rect::new(m, py, bw, bh));
        w.item(NEXT).set_rect(Rect::new(m + bw + s(6), py, bw, bh));
        w.item(PAGING).set_rect(Rect::new(
            m + 2 * bw + s(18),
            py + s(4),
            (width - m - (m + 2 * bw + s(18))).max(s(40)),
            s(16),
        ));
    }
}

struct Handle(Rc<State>);

impl Handler for Handle {
    fn event(&self, w: Hwnd, event: Event<'_>) -> Reply {
        let st = &self.0;
        let send = |c: Cmd| st.tx.send(c);
        match event {
            Event::Create => {
                st.create(w);
                Reply::Default
            }
            Event::Size { width, height, .. } => {
                st.layout(w, width, height);
                Reply::Handled
            }
            Event::MinSize(size) => {
                *size = (scale(420, w.dpi()), scale(260, w.dpi()));
                Reply::Handled
            }
            Event::Command {
                id,
                code: code::CLICKED,
            } => {
                let c = match id {
                    GO => Cmd::Go,
                    PREVIOUS => Cmd::Previous,
                    NEXT => Cmd::Next,
                    id::CANCEL => Cmd::Close,
                    _ => return Reply::Default,
                };
                send(c);
                Reply::Handled
            }
            Event::Close => {
                send(Cmd::Close);
                Reply::Handled
            }
            Event::ListCell {
                id: LIST,
                row,
                column,
                cell,
            } => {
                if let Some(c) = st.rows.borrow().get(row).and_then(|r| r.get(column)) {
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
                if let Some(c) = st.rows.borrow().get(row).and_then(|r| r.get(column))
                    && c.1 != Status::Neutral
                {
                    let (r, g, b) = c.1.color().to_rgb();
                    *colour = Some(qsa_win32::metrics::chosen(Colour::rgb(r, g, b)));
                }
                Reply::Handled
            }
            Event::ListActivate { id: LIST, .. } => {
                send(Cmd::Open);
                Reply::Handled
            }
            Event::Help => {
                crate::help::show(crate::help::topic::PRINTER_OUTPUT);
                Reply::Handled
            }
            _ => Reply::Default,
        }
    }
}

struct NativeView {
    st: Rc<State>,
    owner: Native,
}

impl NativeView {
    fn hwnd(&self) -> Hwnd {
        self.owner.0
    }
}

impl View for NativeView {
    fn owner(&self) -> &dyn Owner {
        &self.owner
    }

    fn shown(&self) -> bool {
        self.hwnd().exists() && self.hwnd().visible()
    }

    fn show(&self) {
        self.hwnd().set_visible(true);
        self.hwnd().bring_to_front();
    }

    fn hide(&self) {
        self.hwnd().set_visible(false);
    }

    fn centre(&self, parent: Option<&dyn Owner>) {
        qsa_ui::native::centre(self.hwnd(), parent);
    }

    fn library(&self) -> String {
        Combo::of(self.hwnd().item(LIBRARY)).text()
    }

    fn set_library(&self, text: &str) {
        Combo::of(self.hwnd().item(LIBRARY)).set_text(text);
    }

    fn set_rows(&self, rows: Vec<Vec<LCell>>) {
        let r: Vec<Row> = rows
            .into_iter()
            .map(|cells| cells.into_iter().map(|c| (c.text, c.status)).collect())
            .collect();
        let n = r.len();
        *self.st.rows.borrow_mut() = r;
        let list = ListView::of(self.hwnd().item(LIST));
        list.set_row_count(n);
        list.redraw_visible();
    }

    fn selected(&self) -> Option<usize> {
        ListView::of(self.hwnd().item(LIST)).selected()
    }

    fn set_paging(&self, text: &str, previous: bool, next: bool) {
        self.hwnd().item(PAGING).set_text(text);
        self.hwnd().item(PREVIOUS).set_enabled(previous);
        self.hwnd().item(NEXT).set_enabled(next);
    }

    fn set_message(&self, text: &str) {
        if let Some(s) = self.st.status.get() {
            s.set_text(0, text);
        }
    }

    fn view(&self) -> qsa_ui::goldens::View {
        qsa_ui::native::window_view(self.hwnd())
    }
}

impl Drop for NativeView {
    fn drop(&mut self) {
        self.hwnd().destroy();
    }
}

/// Makes the window for `system`, not shown; its controls send `tx` their
/// commands.
pub fn build(system: &str, tx: Sender<Cmd>) -> Box<dyn View> {
    let st = Rc::new(State {
        tx,
        font: RefCell::new(None),
        rows: RefCell::new(Vec::new()),
        label: Cell::new(None),
        status: Cell::new(None),
    });
    let dpi = qsa_win32::metrics::system_dpi();
    let hwnd = Window::create(
        WindowOptions {
            title: &format!("Output Queues - {system}"),
            size: Some((scale(W, dpi), scale(H, dpi))),
            menu: None,
            owner: None,
            dialog_keys: true,
        },
        Rc::new(Handle(st.clone())),
    )
    .expect("the Output Queues window can be made");
    let r = hwnd.client_rect();
    st.layout(hwnd, r.width, r.height);
    Box::new(NativeView {
        st,
        owner: Native(hwnd),
    })
}
