// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The 5250 Printer window on Windows: a window of the common controls with
//! the FLTK window's menus, toolbar, state strip, Received Output and
//! status bar, behind the same [`View`].

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use qsa_ui::Owner;
use qsa_ui::chan::Sender;
use qsa_ui::glyph::Glyph;
use qsa_ui::listtable::Cell as LCell;
use qsa_ui::native::Native;
use qsa_ui::statusbar::Status;
use qsa_win32::metrics::scale;
use qsa_win32::{
    Accelerators, Align, Colour, Column, Event, Font, Handler, Hwnd, ImageList, Key, ListView,
    Menu, MenuItem, Rect, Reply, StatusBar, ToolButton, Toolbar, Window, WindowOptions, code,
    controls,
};

use super::window::{COLUMNS, CONTEXT, Cmd, INFO_H, TOOLS, View};

const TOOLBAR: u16 = 100;
const SYSTEM: u16 = 101;
const DEVICE: u16 = 102;
const STATE: u16 = 103;
const LOCK: u16 = 104;
const CAPTION: u16 = 105;
const LIST: u16 = 106;
const STATUS: u16 = 107;

const SAVE: u16 = 110;
const SAVE_AS: u16 = 111;
const SETTINGS: u16 = 112;
const OPEN_FOLDER: u16 = 113;
const TEST_PAGE: u16 = 114;
const CLOSE: u16 = 115;
const OPEN: u16 = 116;
const SHOW_IN_FOLDER: u16 = 117;
const PRINT_AGAIN: u16 = 118;
const DELETE: u16 = 119;
const CONNECT: u16 = 120;
const DISCONNECT: u16 = 121;
const HELP_TOPICS: u16 = 122;
const ABOUT: u16 = 123;

/// Each command and its id.
const IDS: [(u16, Cmd); 14] = [
    (SAVE, Cmd::Save),
    (SAVE_AS, Cmd::SaveAs),
    (SETTINGS, Cmd::Settings),
    (OPEN_FOLDER, Cmd::OpenFolder),
    (TEST_PAGE, Cmd::TestPage),
    (CLOSE, Cmd::Close),
    (OPEN, Cmd::Open),
    (SHOW_IN_FOLDER, Cmd::ShowInFolder),
    (PRINT_AGAIN, Cmd::PrintAgain),
    (DELETE, Cmd::Delete),
    (CONNECT, Cmd::Connect),
    (DISCONNECT, Cmd::Disconnect),
    (HELP_TOPICS, Cmd::HelpTopics),
    (ABOUT, Cmd::About),
];

fn id_of(c: Cmd) -> u16 {
    IDS.iter().find(|(_, x)| *x == c).map_or(0, |(i, _)| *i)
}

fn cmd_of(id: u16) -> Option<Cmd> {
    IDS.iter().find(|(i, _)| *i == id).map(|(_, c)| *c)
}

fn menu() -> Menu {
    Menu::bar(&[
        MenuItem::submenu(
            "&File",
            vec![
                MenuItem::command(SAVE, "&Save Session\tCtrl+S"),
                MenuItem::command(SAVE_AS, "Save Session &As..."),
                MenuItem::Separator,
                MenuItem::command(SETTINGS, "Se&ttings..."),
                MenuItem::command(OPEN_FOLDER, "Open Output &Folder"),
                MenuItem::command(TEST_PAGE, "Print &Test Page"),
                MenuItem::Separator,
                MenuItem::command(CLOSE, "&Close\tAlt+F4"),
            ],
        ),
        MenuItem::submenu(
            "&Edit",
            vec![
                MenuItem::command(OPEN, "&Open Output"),
                MenuItem::command(SHOW_IN_FOLDER, "&Show in Folder"),
                MenuItem::command(PRINT_AGAIN, "&Print Again"),
                MenuItem::command(DELETE, "&Delete\tDel"),
            ],
        ),
        MenuItem::submenu(
            "&Communication",
            vec![
                MenuItem::command(CONNECT, "&Connect"),
                MenuItem::command(DISCONNECT, "&Disconnect"),
            ],
        ),
        MenuItem::submenu(
            "&Help",
            vec![
                MenuItem::command(HELP_TOPICS, "&Help Topics\tF1"),
                MenuItem::command(ABOUT, "&About QS/400 Access for Desktop..."),
            ],
        ),
    ])
}

fn keys() -> Accelerators {
    Accelerators::new(&[
        (Key::Ctrl('s'), SAVE),
        (Key::Delete, DELETE),
        (Key::Function(1), HELP_TOPICS),
    ])
}

/// A row as the list shows it: each cell's text and status.
type Row = Vec<(String, Status)>;

struct State {
    tx: Sender<Cmd>,
    fonts: RefCell<Vec<Font>>,
    images: RefCell<Option<ImageList>>,
    /// The lock, for the state strip.
    lock_image: RefCell<Option<ImageList>>,
    toolbar: Cell<Option<Toolbar>>,
    status: Cell<Option<StatusBar>>,
    rows: RefCell<Vec<Row>>,
    state_error: Cell<bool>,
    tls: Cell<bool>,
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
                    buttons.push(ToolButton::new(id_of(c), "", i));
                }
                None => buttons.push(ToolButton::Separator),
            }
        }
        self.toolbar
            .set(Some(Toolbar::create(w, TOOLBAR, &images, &buttons)));
        *self.images.borrow_mut() = Some(images);
        let mut lock = ImageList::new(scale(16, dpi));
        lock.add(&qsa_glyph::rgba_px(Glyph::Lock, scale(16, dpi) as usize));
        *self.lock_image.borrow_mut() = Some(lock);
        controls::status_text(w, SYSTEM, "");
        controls::status_text(w, DEVICE, "");
        controls::status_text(w, STATE, "");
        controls::drawing(w, LOCK).set_visible(false);
        controls::status_text(w, CAPTION, "Received output");
        let list = ListView::create(w, LIST);
        let fixed: i32 = COLUMNS.iter().map(|(_, cw)| cw).sum();
        list.set_columns(
            &COLUMNS
                .iter()
                .map(|(t, cw)| {
                    let width = if *cw == 0 {
                        super::window::W - 12 - fixed - 20
                    } else {
                        *cw
                    };
                    Column::new(t, scale(width, dpi), Align::Left)
                })
                .collect::<Vec<_>>(),
        );
        self.status.set(Some(StatusBar::create(w, STATUS)));
        let font = Font::message(dpi);
        w.set_font_all(&font);
        *self.fonts.borrow_mut() = vec![font];
        qsa_win32::set_accelerators(w, keys());
    }

    fn layout(&self, w: Hwnd, width: i32, height: i32) {
        let s = |v: i32| scale(v, w.dpi());
        let (Some(toolbar), Some(status)) = (self.toolbar.get(), self.status.get()) else {
            return;
        };
        let th = toolbar.size().1;
        toolbar.hwnd().set_rect(Rect::new(0, 0, width, th));
        status.place();
        let sh = status.height();
        status.set_parts(&[(width - s(260)).max(s(100)), -1]);
        let y = th + s(5);
        let lh = s(16);
        w.item(SYSTEM).set_rect(Rect::new(s(8), y, s(230), lh));
        w.item(DEVICE).set_rect(Rect::new(s(244), y, s(160), lh));
        w.item(STATE).set_rect(Rect::new(
            s(410),
            y,
            (width - s(410) - s(30)).max(s(40)),
            lh,
        ));
        w.item(LOCK)
            .set_rect(Rect::new(width - s(26), th + s(5), s(16), s(16)));
        let cy = th + s(INFO_H);
        w.item(CAPTION).set_rect(Rect::new(s(8), cy, s(200), lh));
        let top = cy + s(18);
        w.item(LIST).set_rect(Rect::new(
            s(6),
            top,
            (width - s(12)).max(s(60)),
            (height - top - sh - s(4)).max(s(40)),
        ));
    }
}

fn rows_of(cells: Vec<Vec<LCell>>) -> Vec<Row> {
    cells
        .into_iter()
        .map(|r| r.into_iter().map(|c| (c.text, c.status)).collect())
        .collect()
}

struct Handle(Rc<State>);

impl Handler for Handle {
    fn event(&self, w: Hwnd, event: Event<'_>) -> Reply {
        let st = &self.0;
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
                *size = (scale(480, w.dpi()), scale(300, w.dpi()));
                Reply::Handled
            }
            Event::Command {
                id,
                code: code::CLICKED | code::ACCELERATOR,
            } => match cmd_of(id) {
                Some(c) => {
                    st.tx.send(c);
                    Reply::Handled
                }
                None => Reply::Default,
            },
            Event::Close => {
                st.tx.send(Cmd::Close);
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
            Event::StaticColour { id: STATE, colour } => {
                if st.state_error.get() {
                    *colour = Some(Colour::rgb(0xC0, 0x00, 0x00));
                }
                Reply::Handled
            }
            Event::Draw { id: LOCK, canvas } => {
                canvas.fill(Colour::face());
                if st.tls.get()
                    && let Some(lock) = st.lock_image.borrow().as_ref()
                {
                    canvas.image(lock, 0, 0, 0);
                }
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
                    && c.1 == Status::Error
                {
                    *colour = Some(Colour::rgb(0xC0, 0x00, 0x00));
                }
                Reply::Handled
            }
            Event::ListActivate { id: LIST, .. } => {
                st.tx.send(Cmd::Open);
                Reply::Handled
            }
            Event::ContextMenu { source, position } if source == w.item(LIST) => {
                if ListView::of(source).selected().is_none() {
                    return Reply::Handled;
                }
                let items: Vec<MenuItem> = CONTEXT
                    .iter()
                    .map(|(t, c)| MenuItem::command(id_of(*c), t))
                    .collect();
                if let Some(chosen) = Menu::popup(&items).choose(w, position)
                    && let Some(c) = cmd_of(chosen)
                {
                    st.tx.send(c);
                }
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

    fn show(&self) {
        self.hwnd().set_visible(true);
        self.hwnd().bring_to_front();
    }

    fn hide(&self) {
        self.hwnd().set_visible(false);
    }

    fn set_title(&self, title: &str) {
        self.hwnd().set_text(title);
    }

    fn rect(&self) -> (i32, i32, i32, i32) {
        self.owner.rect()
    }

    fn set_rect(&self, x: i32, y: i32, w: i32, h: i32) {
        let f = qsa_ui::rt::scale_at(x, y);
        let p = |v: i32| (f64::from(v) * f).round() as i32;
        self.hwnd().set_rect(Rect::new(p(x), p(y), p(w), p(h)));
    }

    fn centre_on(&self, parent: Option<&dyn Owner>) {
        qsa_ui::native::centre(self.hwnd(), parent);
    }

    fn set_info(&self, system: &str, device: &str, state: &str, error: bool, tls: bool) {
        let w = self.hwnd();
        w.item(SYSTEM).set_text(system);
        w.item(DEVICE).set_text(device);
        self.st.state_error.set(error);
        w.item(STATE).set_text(state);
        w.item(STATE).redraw();
        self.st.tls.set(tls);
        w.item(LOCK).set_visible(tls);
        w.item(LOCK).redraw();
    }

    fn set_can(&self, connect: bool, disconnect: bool) {
        if let Some(m) = Menu::of_window(self.hwnd()) {
            m.set_enabled(CONNECT, connect);
            m.set_enabled(DISCONNECT, disconnect);
        }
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

    fn set_rows(&self, rows: Vec<Vec<LCell>>) {
        let rows = rows_of(rows);
        let n = rows.len();
        *self.st.rows.borrow_mut() = rows;
        let list = self.list();
        list.set_row_count(n);
        list.redraw_visible();
    }

    fn select(&self, row: Option<usize>) {
        self.list().select(row);
    }

    fn selected(&self) -> Option<usize> {
        self.list().selected()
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

/// Makes the window titled `title`, `w` by `h` (FLTK's units), not shown,
/// centred on the main monitor; its menus, toolbar and list send `tx`
/// their commands.
pub(super) fn build(title: &str, w: i32, h: i32, tx: Sender<Cmd>) -> Box<dyn View> {
    let st = Rc::new(State {
        tx,
        fonts: RefCell::new(Vec::new()),
        images: RefCell::new(None),
        lock_image: RefCell::new(None),
        toolbar: Cell::new(None),
        status: Cell::new(None),
        rows: RefCell::new(Vec::new()),
        state_error: Cell::new(false),
        tls: Cell::new(false),
    });
    let dpi = qsa_win32::metrics::system_dpi();
    let hwnd = Window::create(
        WindowOptions {
            title,
            size: None,
            menu: Some(menu()),
            owner: None,
            dialog_keys: true,
        },
        Rc::new(Handle(st.clone())),
    )
    .expect("the 5250 Printer window can be made");
    hwnd.set_client_size(scale(w, dpi), scale(h, dpi));
    qsa_ui::native::centre(hwnd, None);
    let r = hwnd.client_rect();
    st.layout(hwnd, r.width, r.height);
    Box::new(NativeView {
        st,
        owner: Native(hwnd),
    })
}
