// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Messages on Windows: a window of the common controls with the FLTK
//! window's menus and parts, behind the same [`View`]. Enter in the reply
//! field replies; Delete in the list removes; Escape closes.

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
    Accelerators, Align, Colour, Column, Event, Font, Handler, Hwnd, Key, ListView, Menu, MenuItem,
    Rect, Reply, Sort, StatusBar, Window, WindowOptions, code, id,
};

use super::{Cmd, FUNCTION, H, View, W, model};

const QUEUE: u16 = 100;
const LIST: u16 = 101;
const PREVIOUS: u16 = 102;
const NEXT: u16 = 103;
const PAGING: u16 = 104;
const DETAIL: u16 = 105;
const LINK: u16 = 106;
const REPLY_LABEL: u16 = 107;
const REPLY: u16 = 108;
const REPLY_BUTTON: u16 = 109;
const STATUS: u16 = 110;

/// Menu commands.
const SEND: u16 = 200;
const CLOSE: u16 = 201;
const REFRESH: u16 = 202;
const DETAILS: u16 = 203;
const REPLY_MENU: u16 = 204;
const REMOVE: u16 = 205;
const REMOVE_ANSWERED: u16 = 206;
const OPTIONS: u16 = 207;
const HELP_TOPICS: u16 = 208;
const ABOUT: u16 = 209;

/// VK_DELETE.
const DELETE_KEY: u16 = 0x2E;

/// A row as the list shows it: each cell's text and status.
type Row = Vec<(String, Status)>;

struct State {
    tx: Sender<Cmd>,
    font: RefCell<Option<Font>>,
    rows: RefCell<Vec<Row>>,
    bold: RefCell<Vec<bool>>,
    label: Cell<Option<Hwnd>>,
    status: Cell<Option<StatusBar>>,
}

fn menu() -> Menu {
    Menu::bar(&[
        MenuItem::submenu(
            "&File",
            vec![
                MenuItem::command(SEND, "&Send Message...\tCtrl+N"),
                MenuItem::Separator,
                MenuItem::command(CLOSE, "&Close\tCtrl+W"),
            ],
        ),
        MenuItem::submenu("&View", vec![MenuItem::command(REFRESH, "&Refresh\tF5")]),
        MenuItem::submenu(
            "&Messages",
            vec![
                MenuItem::command(DETAILS, "&Details..."),
                MenuItem::Separator,
                MenuItem::command(REPLY_MENU, "Re&ply\tCtrl+R"),
                MenuItem::command(REMOVE, "&Remove\tDel"),
                MenuItem::command(REMOVE_ANSWERED, "Remove All &Answered and Informational..."),
                MenuItem::Separator,
                MenuItem::command(OPTIONS, "&Options..."),
            ],
        ),
        MenuItem::submenu(
            "&Help",
            vec![
                MenuItem::command(HELP_TOPICS, "&Help Topics\tF1"),
                MenuItem::command(ABOUT, "&About..."),
            ],
        ),
    ])
}

impl State {
    fn create(&self, w: Hwnd) {
        self.label.set(Some(controls::label(w, "&Queue:")));
        Combo::drop_list(w, QUEUE);
        let list = ListView::create_multi(w, LIST);
        let dpi = w.dpi();
        list.set_columns(
            &model::COLUMNS
                .iter()
                .map(|(t, px)| Column::new(t, scale(*px, dpi), Align::Left))
                .collect::<Vec<_>>(),
        );
        controls::button(w, PREVIOUS, "&Previous", false);
        controls::button(w, NEXT, "&Next", false);
        controls::status_text(w, PAGING, "");
        controls::text_view(w, DETAIL);
        controls::button(w, LINK, "", false).set_visible(false);
        controls::status_text(w, REPLY_LABEL, "Reply (empty for default):");
        controls::edit(w, REPLY, false);
        controls::button(w, REPLY_BUTTON, "Repl&y", false);
        w.item(REPLY).set_enabled(false);
        w.item(REPLY_BUTTON).set_enabled(false);
        let status = StatusBar::create(w, STATUS);
        self.status.set(Some(status));
        let font = Font::message(dpi);
        w.set_font_all(&font);
        *self.font.borrow_mut() = Some(font);
        qsa_win32::set_accelerators(
            w,
            Accelerators::new(&[
                (Key::Ctrl('n'), SEND),
                (Key::Ctrl('w'), CLOSE),
                (Key::Function(5), REFRESH),
                (Key::Ctrl('r'), REPLY_MENU),
            ]),
        );
    }

    fn layout(&self, w: Hwnd, width: i32, height: i32) {
        let s = |v: i32| scale(v, w.dpi());
        let (m, fh, bw, bh) = (s(8), s(21), s(75), s(23));
        let Some(status) = self.status.get() else {
            return;
        };
        status.place();
        let sh = status.height();
        status.set_parts(&[(width - s(220)).max(s(100)), -1]);
        if let Some(l) = self.label.get() {
            l.set_rect(Rect::new(m, m + s(3), s(50), s(16)));
        }
        w.item(QUEUE)
            .set_rect(Rect::new(m + s(50), m, s(280), s(300)));
        let reply_y = height - sh - s(8) - bh;
        let detail_h = s(150);
        let detail_y = reply_y - s(6) - detail_h;
        let py = detail_y - s(8) - bh;
        let ly = m + fh + s(8);
        w.item(LIST)
            .set_rect(Rect::new(m, ly, width - 2 * m, (py - s(4) - ly).max(s(60))));
        w.item(PREVIOUS).set_rect(Rect::new(m, py, bw, bh));
        w.item(NEXT).set_rect(Rect::new(m + bw + s(6), py, bw, bh));
        w.item(PAGING)
            .set_rect(Rect::new(m + 2 * bw + s(18), py + s(4), s(320), s(16)));
        w.item(DETAIL)
            .set_rect(Rect::new(m, detail_y, width - 2 * m, detail_h));
        w.item(LINK).set_rect(Rect::new(m, reply_y, s(220), bh));
        let rw = s(260);
        let rx = width - m - bw - s(6) - rw;
        w.item(REPLY_LABEL)
            .set_rect(Rect::new(rx - s(156), reply_y + s(4), s(150), s(16)));
        w.item(REPLY)
            .set_rect(Rect::new(rx, reply_y + (bh - fh) / 2, rw, fh));
        w.item(REPLY_BUTTON)
            .set_rect(Rect::new(width - m - bw, reply_y, bw, bh));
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
                *size = (scale(640, w.dpi()), scale(440, w.dpi()));
                Reply::Handled
            }
            Event::Command {
                id: QUEUE,
                code: code::COMBO_SELECTION,
            } => {
                send(Cmd::QueueChanged);
                Reply::Handled
            }
            Event::Command {
                id,
                // A menu's command comes as a click does.
                code: code::CLICKED | code::ACCELERATOR,
            } => {
                let c = match id {
                    PREVIOUS => Cmd::Previous,
                    NEXT => Cmd::Next,
                    LINK => Cmd::Link,
                    REPLY_BUTTON | REPLY_MENU => Cmd::Reply,
                    // Enter: in the reply field it replies.
                    id::OK if qsa_win32::focused() == Some(w.item(REPLY)) => Cmd::Reply,
                    id::OK => return Reply::Handled,
                    SEND => Cmd::Send,
                    CLOSE | id::CANCEL => Cmd::Close,
                    REFRESH => Cmd::Refresh,
                    DETAILS => Cmd::Details,
                    REMOVE => Cmd::Remove,
                    REMOVE_ANSWERED => Cmd::RemoveAnswered,
                    OPTIONS => Cmd::Options,
                    HELP_TOPICS => Cmd::HelpTopics,
                    ABOUT => Cmd::About,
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
            Event::ListRowBold {
                id: LIST,
                row,
                bold,
            } => {
                *bold = st.bold.borrow().get(row).copied().unwrap_or(false);
                Reply::Handled
            }
            Event::ListColumnClick { id: LIST, column } => {
                send(Cmd::Sort(column));
                Reply::Handled
            }
            Event::ListSelection { id: LIST } => {
                send(Cmd::Selected);
                Reply::Handled
            }
            Event::ListActivate { id: LIST, .. } => {
                send(Cmd::Details);
                Reply::Handled
            }
            Event::ListKey {
                id: LIST,
                key: DELETE_KEY,
            } => {
                send(Cmd::Remove);
                Reply::Handled
            }
            Event::Help => {
                send(Cmd::HelpTopics);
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

    fn list(&self) -> ListView {
        ListView::of(self.hwnd().item(LIST))
    }
}

impl View for NativeView {
    fn owner(&self) -> &dyn Owner {
        &self.owner
    }

    fn shown(&self) -> bool {
        self.hwnd().exists() && self.hwnd().visible()
    }

    fn show(&self, parent: Option<&dyn Owner>) {
        qsa_ui::native::centre(self.hwnd(), parent);
        self.raise();
    }

    fn raise(&self) {
        self.hwnd().set_visible(true);
        self.hwnd().bring_to_front();
    }

    fn hide(&self) {
        self.hwnd().set_visible(false);
    }

    fn set_queues(&self, entries: &[String], at: usize) {
        let c = Combo::of(self.hwnd().item(QUEUE));
        c.clear();
        for e in entries {
            c.add(e);
        }
        c.select(Some(at));
    }

    fn queue_index(&self) -> usize {
        Combo::of(self.hwnd().item(QUEUE)).selected().unwrap_or(0)
    }

    fn set_rows(&self, rows: Vec<Vec<LCell>>, bold: Vec<bool>) {
        let r: Vec<Row> = rows
            .into_iter()
            .map(|cells| cells.into_iter().map(|c| (c.text, c.status)).collect())
            .collect();
        let n = r.len();
        *self.st.rows.borrow_mut() = r;
        *self.st.bold.borrow_mut() = bold;
        self.list().set_row_count(n);
        self.list().redraw_visible();
    }

    fn select_rows(&self, rows: &[usize]) {
        self.list().select_rows(rows);
    }

    fn scroll_to(&self, row: usize) {
        if row < self.list().row_count() {
            self.list().set_top_row(row);
        }
    }

    fn selected_rows(&self) -> Vec<usize> {
        self.list().selected_rows()
    }

    fn selected(&self) -> Option<usize> {
        self.list().selected_rows().first().copied()
    }

    fn set_sort(&self, sort: Option<(usize, bool)>) {
        self.list().set_sort_arrow(sort.map(|(c, asc)| {
            (
                c,
                if asc {
                    Sort::Ascending
                } else {
                    Sort::Descending
                },
            )
        }));
    }

    fn set_paging(&self, text: &str, previous: bool, next: bool) {
        self.hwnd().item(PAGING).set_text(text);
        self.hwnd().item(PREVIOUS).set_enabled(previous);
        self.hwnd().item(NEXT).set_enabled(next);
    }

    fn set_detail(&self, text: &str) {
        // An edit control breaks lines at CR LF only.
        let text = text.replace("\r\n", "\n").replace('\n', "\r\n");
        self.hwnd().item(DETAIL).set_text(&text);
    }

    fn set_link(&self, label: Option<&str>) {
        let link = self.hwnd().item(LINK);
        if let Some(l) = label {
            link.set_text(l);
        }
        link.set_visible(label.is_some());
    }

    fn set_reply_enabled(&self, on: bool) {
        if !on {
            self.clear_reply();
        }
        self.hwnd().item(REPLY).set_enabled(on);
        self.hwnd().item(REPLY_BUTTON).set_enabled(on);
    }

    fn reply(&self) -> String {
        self.hwnd().item(REPLY).text()
    }

    fn clear_reply(&self) {
        self.hwnd().item(REPLY).set_text("");
    }

    fn set_message(&self, text: &str) {
        if let Some(s) = self.st.status.get() {
            s.set_text(0, text);
        }
    }

    fn set_status(&self, text: &str, status: Status) {
        if let Some(s) = self.st.status.get() {
            s.set_text_coloured(1, text, qsa_ui::native::status_colour(status));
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

/// Makes the window for `system`, not shown; its menus and controls send
/// `tx` their commands.
pub fn build(system: &str, tx: Sender<Cmd>) -> Box<dyn View> {
    let st = Rc::new(State {
        tx,
        font: RefCell::new(None),
        rows: RefCell::new(Vec::new()),
        bold: RefCell::new(Vec::new()),
        label: Cell::new(None),
        status: Cell::new(None),
    });
    let dpi = qsa_win32::metrics::system_dpi();
    let hwnd = Window::create(
        WindowOptions {
            title: &format!("{FUNCTION} - {system}"),
            size: Some((scale(W, dpi), scale(H, dpi))),
            menu: Some(menu()),
            owner: None,
            dialog_keys: true,
        },
        Rc::new(Handle(st.clone())),
    )
    .expect("the Messages window can be made");
    let r = hwnd.client_rect();
    st.layout(hwnd, r.width, r.height);
    Box::new(NativeView {
        st,
        owner: Native(hwnd),
    })
}
