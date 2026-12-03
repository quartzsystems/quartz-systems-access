// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Printer Output on Windows: a window of the common controls with the
//! FLTK window's menus, toolbar, filter row, list and status bar, behind
//! the same [`View`]. Enter in the filter row presses Go (the default
//! button); Delete in the list deletes; a right-click on a file offers the
//! actions.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use qsa_ui::chan::Sender;
use qsa_ui::listtable::Cell as LCell;
use qsa_ui::native::Native;
use qsa_ui::statusbar::Status;
use qsa_ui::{Glyph, Owner};
use qsa_win32::controls::{self, Combo};
use qsa_win32::metrics::scale;
use qsa_win32::{
    Accelerators, Align, Colour, Column, Event, Font, Handler, Hwnd, ImageList, Key, ListView,
    Menu, MenuItem, Rect, Reply, Sort, StatusBar, ToolButton, Toolbar, Window, WindowOptions, code,
    id,
};

use super::model::{self, Filter};
use super::{Cmd, H, View, W};

const USER: u16 = 100;
const OUTQ: u16 = 101;
const STATUS_FILTER: u16 = 102;
const FORM_TYPE: u16 = 103;
const USER_DATA: u16 = 104;
const LIST: u16 = 105;
const PREVIOUS: u16 = 106;
const NEXT: u16 = 107;
const PAGING: u16 = 108;
const CANCEL_READ: u16 = 109;
const AUTO_REFRESH: u16 = 111;
const STATUS: u16 = 112;
const TOOLBAR: u16 = 113;
/// Go is the default button: Enter in the filter row presses it.
const GO: u16 = id::OK;

/// Commands of the menus, the toolbar and the list's menu.
const COMMANDS: [(u16, Cmd); 16] = [
    (200, Cmd::Open),
    (201, Cmd::SavePdf),
    (202, Cmd::SaveText),
    (203, Cmd::Print),
    (204, Cmd::Close),
    (205, Cmd::Hold),
    (206, Cmd::Release),
    (207, Cmd::Delete),
    (208, Cmd::Move),
    (209, Cmd::Properties),
    (210, Cmd::Refresh),
    (211, Cmd::OutputQueues),
    (212, Cmd::HelpTopics),
    (213, Cmd::About),
    (214, Cmd::Go),
    (215, Cmd::CancelRead),
];

/// The id of a command.
fn id_of(c: Cmd) -> u16 {
    COMMANDS
        .iter()
        .find(|(_, x)| *x == c)
        .map_or(0, |(id, _)| *id)
}

/// The command of an id.
fn command(id: u16) -> Option<Cmd> {
    COMMANDS.iter().find(|(i, _)| *i == id).map(|(_, c)| *c)
}

/// VK_DELETE.
const DELETE_KEY: u16 = 0x2E;

fn menu() -> Menu {
    let item = |c: Cmd, text: &str| MenuItem::command(id_of(c), text);
    Menu::bar(&[
        MenuItem::submenu(
            "&File",
            vec![
                item(Cmd::Open, "&Open\tCtrl+O"),
                item(Cmd::SavePdf, "Save as &PDF...\tCtrl+S"),
                item(Cmd::SaveText, "Save as &Text..."),
                item(Cmd::Print, "P&rint...\tCtrl+P"),
                MenuItem::Separator,
                item(Cmd::Close, "&Close\tAlt+F4"),
            ],
        ),
        MenuItem::submenu(
            "&Actions",
            vec![
                item(Cmd::Hold, "&Hold..."),
                item(Cmd::Release, "&Release"),
                item(Cmd::Delete, "&Delete...\tDel"),
                item(Cmd::Move, "&Move..."),
                MenuItem::Separator,
                item(Cmd::Properties, "Propert&ies"),
            ],
        ),
        MenuItem::submenu(
            "&View",
            vec![
                item(Cmd::Refresh, "&Refresh\tF5"),
                item(Cmd::OutputQueues, "&Output Queues..."),
            ],
        ),
        MenuItem::submenu(
            "&Help",
            vec![
                item(Cmd::HelpTopics, "&Help Topics\tF1"),
                item(Cmd::About, "&About QS/400 Access for Desktop..."),
            ],
        ),
    ])
}

/// The toolbar's buttons: a glyph, a tip and a command; `None` a gap.
const TOOLS: [Option<(Glyph, &str, Cmd)>; 13] = [
    Some((Glyph::Connect, "Refresh (F5)", Cmd::Refresh)),
    None,
    Some((Glyph::Table, "Open", Cmd::Open)),
    Some((Glyph::Disk, "Save as PDF", Cmd::SavePdf)),
    Some((Glyph::Printer, "Print", Cmd::Print)),
    None,
    Some((Glyph::Lock, "Hold", Cmd::Hold)),
    Some((Glyph::Check, "Release", Cmd::Release)),
    Some((Glyph::Cross, "Delete", Cmd::Delete)),
    Some((Glyph::Paste, "Move", Cmd::Move)),
    None,
    Some((Glyph::System, "Properties", Cmd::Properties)),
    Some((Glyph::Folder, "Output Queues", Cmd::OutputQueues)),
];

/// The list's menu, on a right-click on a file.
const CONTEXT: [(&str, Cmd); 9] = [
    ("&Open", Cmd::Open),
    ("Save as &PDF...", Cmd::SavePdf),
    ("Save as &Text...", Cmd::SaveText),
    ("P&rint...", Cmd::Print),
    ("&Hold...", Cmd::Hold),
    ("R&elease", Cmd::Release),
    ("&Delete...", Cmd::Delete),
    ("&Move...", Cmd::Move),
    ("Propert&ies", Cmd::Properties),
];

/// A row as the list shows it: each cell's text and status.
type Row = Vec<(String, Status)>;

struct State {
    tx: Sender<Cmd>,
    rows_per_page: u32,
    refresh_secs: u32,
    font: RefCell<Option<Font>>,
    images: RefCell<Option<ImageList>>,
    toolbar: Cell<Option<Toolbar>>,
    rows: RefCell<Vec<Row>>,
    labels: RefCell<Vec<(Hwnd, i32)>>,
    auto_refresh_label: Cell<Option<Hwnd>>,
    status: Cell<Option<StatusBar>>,
}

impl State {
    fn create(&self, w: Hwnd) {
        let dpi = w.dpi();
        let mut images = ImageList::new(scale(16, dpi));
        let mut buttons = Vec::new();
        for t in TOOLS {
            match t {
                Some((g, _, c)) => {
                    let i = images
                        .add(&qsa_glyph::rgba_px(g, scale(16, dpi) as usize))
                        .unwrap_or(0);
                    // Pictures only, as the FLTK toolbar: the name is the tip.
                    buttons.push(ToolButton::new(id_of(c), "", i));
                }
                None => buttons.push(ToolButton::Separator),
            }
        }
        self.toolbar
            .set(Some(Toolbar::create(w, TOOLBAR, &images, &buttons)));
        *self.images.borrow_mut() = Some(images);

        let mut labels = Vec::new();
        for (text, width) in [
            ("&User:", 34),
            ("Output &queue:", 84),
            ("&Status:", 44),
            ("&Form type:", 66),
            ("User &data:", 64),
        ] {
            labels.push((controls::label(w, text), width));
        }
        *self.labels.borrow_mut() = labels;
        let user = Combo::editable(w, USER);
        for v in ["*CURRENT", "*ALL"] {
            user.add(v);
        }
        user.set_text("*CURRENT");
        let outq = Combo::editable(w, OUTQ);
        outq.add("*ALL");
        outq.set_text("*ALL");
        let status = Combo::drop_list(w, STATUS_FILTER);
        status.add("*ALL");
        for s in model::STATUSES {
            status.add(model::status_word(s));
        }
        status.select(Some(0));
        controls::edit(w, FORM_TYPE, false);
        controls::edit(w, USER_DATA, false);
        controls::button(w, GO, "&Go", true);

        let list = ListView::create_multi(w, LIST);
        list.set_columns(
            &model::COLUMNS
                .iter()
                .map(|(t, px)| Column::new(t, scale(*px, dpi), Align::Left))
                .collect::<Vec<_>>(),
        );
        controls::button(w, PREVIOUS, "&Previous", false);
        controls::button(w, NEXT, "&Next", false);
        controls::status_text(w, PAGING, &format!("{} files a page", self.rows_per_page));
        controls::button(w, CANCEL_READ, "Cancel &Reading", false).set_visible(false);
        let ar = controls::label(w, "Auto-refres&h:");
        self.auto_refresh_label.set(Some(ar));
        let ar = Combo::drop_list(w, AUTO_REFRESH);
        for s in qsa_config::settings::AUTO_REFRESH {
            ar.add(&super::auto_refresh_label(s));
        }
        let at = qsa_config::settings::AUTO_REFRESH
            .iter()
            .position(|s| *s == self.refresh_secs)
            .unwrap_or(2);
        ar.select(Some(at));
        self.status.set(Some(StatusBar::create(w, STATUS)));
        let font = Font::message(dpi);
        w.set_font_all(&font);
        *self.font.borrow_mut() = Some(font);
        qsa_win32::set_accelerators(
            w,
            Accelerators::new(&[
                (Key::Ctrl('o'), id_of(Cmd::Open)),
                (Key::Ctrl('s'), id_of(Cmd::SavePdf)),
                (Key::Ctrl('p'), id_of(Cmd::Print)),
                (Key::Function(5), id_of(Cmd::Refresh)),
            ]),
        );
    }

    fn layout(&self, w: Hwnd, width: i32, height: i32) {
        let s = |v: i32| scale(v, w.dpi());
        let (m, fh, bw, bh) = (s(8), s(21), s(75), s(23));
        let (Some(toolbar), Some(status)) = (self.toolbar.get(), self.status.get()) else {
            return;
        };
        let th = toolbar.size().1;
        toolbar.hwnd().set_rect(Rect::new(0, 0, width, th));
        status.place();
        let sh = status.height();
        status.set_parts(&[(width - s(260)).max(s(100)), -1]);
        let fy = th + s(6);
        let mut x = m;
        let fields = [
            (USER, 100),
            (OUTQ, 150),
            (STATUS_FILTER, 90),
            (FORM_TYPE, 70),
            (USER_DATA, 86),
        ];
        for ((label, lw), (id, fw)) in self.labels.borrow().iter().zip(fields) {
            label.set_rect(Rect::new(x, fy + s(3), s(*lw), s(16)));
            x += s(*lw);
            let h = if matches!(id, FORM_TYPE | USER_DATA) {
                fh
            } else {
                s(200)
            };
            w.item(id).set_rect(Rect::new(x, fy, s(fw), h));
            x += s(fw) + s(8);
        }
        w.item(GO).set_rect(Rect::new(x, fy - s(1), bw, bh));
        let ly = fy + fh + s(8);
        let ph = bh + s(8);
        let lh = (height - ly - ph - sh - s(4)).max(s(60));
        w.item(LIST).set_rect(Rect::new(m, ly, width - 2 * m, lh));
        let py = ly + lh + s(4);
        w.item(PREVIOUS).set_rect(Rect::new(m, py, bw, bh));
        w.item(NEXT).set_rect(Rect::new(m + bw + s(6), py, bw, bh));
        w.item(PAGING)
            .set_rect(Rect::new(m + 2 * bw + s(18), py + s(4), s(300), s(16)));
        w.item(CANCEL_READ)
            .set_rect(Rect::new(width - m - 3 * bw - s(230), py, bw + s(20), bh));
        let Some(ar) = self.auto_refresh_label.get() else {
            return;
        };
        ar.set_rect(Rect::new(
            width - m - s(110) - s(86),
            py + s(4),
            s(82),
            s(16),
        ));
        w.item(AUTO_REFRESH)
            .set_rect(Rect::new(width - m - s(110), py, s(110), s(200)));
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
                *size = (scale(640, w.dpi()), scale(360, w.dpi()));
                Reply::Handled
            }
            Event::ToolTip { id, text } => {
                if let Some(Some((_, tip, _))) = TOOLS
                    .iter()
                    .find(|t| t.is_some_and(|(_, _, c)| id_of(c) == id))
                {
                    *text = (*tip).to_owned();
                }
                Reply::Handled
            }
            Event::Command {
                id: AUTO_REFRESH,
                code: code::COMBO_SELECTION,
            } => {
                send(Cmd::AutoRefresh);
                Reply::Handled
            }
            Event::Command {
                id,
                // A menu's command comes as a click does.
                code: code::CLICKED | code::ACCELERATOR,
            } => {
                let c = match id {
                    GO => Cmd::Go,
                    PREVIOUS => Cmd::Previous,
                    NEXT => Cmd::Next,
                    CANCEL_READ => Cmd::CancelRead,
                    id::CANCEL => return Reply::Handled,
                    other => match command(other) {
                        Some(c) => c,
                        None => return Reply::Default,
                    },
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
            Event::ListColumnClick { id: LIST, column } => {
                send(Cmd::Sort(column));
                Reply::Handled
            }
            Event::ListActivate { id: LIST, .. } => {
                send(Cmd::Open);
                Reply::Handled
            }
            Event::ListKey {
                id: LIST,
                key: DELETE_KEY,
            } => {
                send(Cmd::Delete);
                Reply::Handled
            }
            Event::ContextMenu { source, position } if source == w.item(LIST) => {
                if ListView::of(source).selected_rows().is_empty() {
                    return Reply::Handled;
                }
                let items: Vec<MenuItem> = CONTEXT
                    .iter()
                    .map(|(t, c)| MenuItem::command(id_of(*c), t))
                    .collect();
                if let Some(c) = Menu::popup(&items).choose(w, position).and_then(command) {
                    send(c);
                }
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

    fn in_view(&self) -> bool {
        self.shown() && !self.hwnd().minimised()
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

    fn set_filter(&self, f: &Filter) {
        let w = self.hwnd();
        Combo::of(w.item(USER)).set_text(&f.user);
        Combo::of(w.item(OUTQ)).set_text(&f.outq);
        Combo::of(w.item(STATUS_FILTER)).select(Some(model::status_index(f.status)));
        w.item(FORM_TYPE).set_text(&f.form_type);
        w.item(USER_DATA).set_text(&f.user_data);
    }

    fn filter(&self) -> Filter {
        let w = self.hwnd();
        Filter {
            user: Combo::of(w.item(USER)).text().trim().to_owned(),
            outq: Combo::of(w.item(OUTQ)).text().trim().to_owned(),
            status: model::status_at(Combo::of(w.item(STATUS_FILTER)).selected().unwrap_or(0)),
            form_type: w.item(FORM_TYPE).text().trim().to_owned(),
            user_data: w.item(USER_DATA).text(),
        }
    }

    fn set_queue_choices(&self, queues: &[String]) {
        let outq = Combo::of(self.hwnd().item(OUTQ));
        let typed = outq.text();
        outq.clear();
        outq.add("*ALL");
        for q in queues {
            outq.add(q);
        }
        outq.set_text(&typed);
    }

    fn set_rows(&self, rows: Vec<Vec<LCell>>) {
        let r: Vec<Row> = rows
            .into_iter()
            .map(|cells| cells.into_iter().map(|c| (c.text, c.status)).collect())
            .collect();
        let n = r.len();
        *self.st.rows.borrow_mut() = r;
        self.list().set_row_count(n);
        self.list().redraw_visible();
    }

    fn select_rows(&self, rows: &[usize]) {
        self.list().select_rows(rows);
    }

    fn selected_rows(&self) -> Vec<usize> {
        self.list().selected_rows()
    }

    fn top_row(&self) -> usize {
        self.list().top_row()
    }

    fn set_top_row(&self, row: usize) {
        if row < self.list().row_count() {
            self.list().set_top_row(row);
        }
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

    fn auto_refresh_index(&self) -> usize {
        Combo::of(self.hwnd().item(AUTO_REFRESH))
            .selected()
            .unwrap_or(0)
    }

    fn set_auto_refresh(&self, on: bool, _tip: &str) {
        self.hwnd().item(AUTO_REFRESH).set_enabled(on);
    }

    fn set_cancel_read(&self, shown: bool) {
        self.hwnd().item(CANCEL_READ).set_visible(shown);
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

/// Makes the window for `system`, `rows` files a page and Auto-refresh at
/// `refresh_secs`, not shown; its menus and controls send `tx` their
/// commands.
pub fn build(system: &str, rows: u32, refresh_secs: u32, tx: Sender<Cmd>) -> Box<dyn View> {
    let st = Rc::new(State {
        tx,
        rows_per_page: rows,
        refresh_secs,
        font: RefCell::new(None),
        images: RefCell::new(None),
        toolbar: Cell::new(None),
        rows: RefCell::new(Vec::new()),
        labels: RefCell::new(Vec::new()),
        auto_refresh_label: Cell::new(None),
        status: Cell::new(None),
    });
    let dpi = qsa_win32::metrics::system_dpi();
    let hwnd = Window::create(
        WindowOptions {
            title: &format!("Printer Output - {system}"),
            size: Some((scale(W, dpi), scale(H, dpi))),
            menu: Some(menu()),
            owner: None,
            dialog_keys: true,
        },
        Rc::new(Handle(st.clone())),
    )
    .expect("the Printer Output window can be made");
    let r = hwnd.client_rect();
    st.layout(hwnd, r.width, r.height);
    Box::new(NativeView {
        st,
        owner: Native(hwnd),
    })
}
