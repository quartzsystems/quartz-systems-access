// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Schemas on Windows: a window of the common controls with the FLTK
//! window's menus, tree, grid and buttons, behind the same [`View`]. Enter
//! in the pattern presses Go (the default button); a right-click offers
//! the actions; Ctrl+V and Ctrl+C are View Data and Copy Name except in
//! the pattern, where they are the field's.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

use qsa_ui::Owner;
use qsa_ui::chan::Sender;
use qsa_ui::listtable::Cell as LCell;
use qsa_ui::native::Native;
use qsa_ui::statusbar::Status;
use qsa_win32::controls;
use qsa_win32::metrics::scale;
use qsa_win32::{
    Accelerators, Align, Column, Event, Font, Handler, Hwnd, Key, ListView, Menu, MenuItem, Rect,
    Reply, StatusBar, TreeItem, TreeView, Window, WindowOptions, code, id,
};

use crate::schemas::{Act, COLUMNS, H, TreeEvent, View, W};

const PATTERN: u16 = 100;
const TREE: u16 = 101;
const TITLE: u16 = 102;
const GRID: u16 = 103;
const VIEW_DATA: u16 = 104;
const COPY_NAME: u16 = 105;
const TRANSFER_FROM: u16 = 106;
const TRANSFER_TO: u16 = 107;
const STATUS: u16 = 108;
const CLOSE: u16 = 109;
const REFRESH: u16 = 110;
const GO: u16 = id::OK;

/// EN_SETFOCUS and EN_KILLFOCUS.
const EDIT_FOCUS: u16 = 0x0100;
const EDIT_BLUR: u16 = 0x0200;

/// The actions, as the menu, the buttons and a right-click offer them.
const ACTIONS: [(u16, &str, Act); 4] = [
    (VIEW_DATA, "&View Data", Act::ViewData),
    (COPY_NAME, "&Copy Name", Act::CopyName),
    (TRANSFER_FROM, "Transfer Data &from...", Act::TransferFrom),
    (TRANSFER_TO, "Transfer Data &to...", Act::TransferTo),
];

fn menu() -> Menu {
    Menu::bar(&[
        MenuItem::submenu("&File", vec![MenuItem::command(CLOSE, "&Close\tAlt+F4")]),
        MenuItem::submenu(
            "&Actions",
            vec![
                MenuItem::command(VIEW_DATA, "&View Data\tCtrl+V"),
                MenuItem::command(COPY_NAME, "&Copy Name\tCtrl+C"),
                MenuItem::Separator,
                MenuItem::command(TRANSFER_FROM, "Transfer Data &from..."),
                MenuItem::command(TRANSFER_TO, "Transfer Data &to..."),
            ],
        ),
        MenuItem::submenu("&View", vec![MenuItem::command(REFRESH, "&Refresh\tF5")]),
    ])
}

/// The keys of the window; in the pattern, Ctrl+V and Ctrl+C are its.
fn keys(in_field: bool) -> Accelerators {
    let mut keys = vec![(Key::Function(5), REFRESH)];
    if !in_field {
        keys.extend([(Key::Ctrl('v'), VIEW_DATA), (Key::Ctrl('c'), COPY_NAME)]);
    }
    Accelerators::new(&keys)
}

struct State {
    tx: Sender<Act>,
    system: String,
    fonts: RefCell<Vec<Font>>,
    label: Cell<Option<Hwnd>>,
    status: Cell<Option<StatusBar>>,
    /// The tree's items by key, and the other way.
    items: RefCell<HashMap<String, TreeItem>>,
    keys: RefCell<HashMap<TreeItem, String>>,
    /// What happened in the tree, for the logic to take.
    events: RefCell<VecDeque<(TreeEvent, String)>>,
    grid: RefCell<Vec<Vec<String>>>,
    /// The grid's columns' widths as given, in pixels at 96 DPI.
    widths: RefCell<Vec<i32>>,
}

impl State {
    fn create(&self, w: Hwnd) {
        let dpi = w.dpi();
        self.label.set(Some(controls::label(w, "Schema &pattern:")));
        controls::edit(w, PATTERN, false).set_text("%");
        controls::button(w, GO, "&Go", true);
        let tree = TreeView::create(w, TREE);
        if let Some(root) = tree.add(None, &self.system) {
            self.items.borrow_mut().insert(String::new(), root);
            self.keys.borrow_mut().insert(root, String::new());
        }
        controls::status_text(w, TITLE, "");
        // The columns grid's columns until something is chosen, as FLTK's
        // grid starts with them.
        ListView::create(w, GRID).set_columns(
            &COLUMNS
                .iter()
                .map(|(t, px)| Column::new(t, scale(*px, dpi), Align::Left))
                .collect::<Vec<_>>(),
        );
        *self.widths.borrow_mut() = COLUMNS.iter().map(|(_, px)| *px).collect();
        for (id, text, _) in ACTIONS {
            controls::button(w, id, text, false);
        }
        self.status.set(Some(StatusBar::create(w, STATUS)));
        let font = Font::message(dpi);
        w.set_font_all(&font);
        let bold = Font::bold(dpi);
        w.item(TITLE).set_font(&bold);
        *self.fonts.borrow_mut() = vec![font, bold];
        qsa_win32::set_accelerators(w, keys(false));
    }

    fn layout(&self, w: Hwnd, width: i32, height: i32) {
        let s = |v: i32| scale(v, w.dpi());
        let (m, fh, bw, bh) = (s(8), s(21), s(75), s(23));
        let (Some(status), Some(label)) = (self.status.get(), self.label.get()) else {
            return;
        };
        status.place();
        let sh = status.height();
        status.set_parts(&[(width - s(260)).max(s(100)), -1]);
        label.set_rect(Rect::new(m, m + s(3), s(92), s(16)));
        w.item(PATTERN)
            .set_rect(Rect::new(m + s(92), m, s(150), fh));
        w.item(GO).set_rect(Rect::new(m + s(250), m - s(1), bw, bh));
        let ty = m + fh + s(8);
        let th = (height - ty - sh - bh - s(14)).max(s(60));
        let tw = s(300);
        w.item(TREE).set_rect(Rect::new(m, ty, tw, th));
        let gx = m + tw + s(10);
        let gw = (width - gx - m).max(s(100));
        w.item(TITLE).set_rect(Rect::new(gx, ty + s(3), gw, s(16)));
        w.item(GRID)
            .set_rect(Rect::new(gx, ty + fh + s(4), gw, th - fh - s(4)));
        self.fit_grid(w);
        let by = ty + th + s(6);
        let mut x = gx;
        for ((id, _, _), bw) in ACTIONS
            .iter()
            .zip([bw + s(10), bw + s(10), bw + s(60), bw + s(50)])
        {
            w.item(*id).set_rect(Rect::new(x, by, bw, bh));
            x += bw + s(6);
        }
    }

    /// Sizes the grid's columns to fit across it, as FLTK's grid shows
    /// them all: when they are wider than the list, the wide ones (the
    /// names, labels and types) give up the difference in proportion, so
    /// that the narrow ones, the last among them, keep their headers.
    fn fit_grid(&self, w: Hwnd) {
        let grid = ListView::of(w.item(GRID));
        let dpi = w.dpi();
        let mut widths: Vec<i32> = self
            .widths
            .borrow()
            .iter()
            .map(|px| scale(*px, dpi))
            .collect();
        if widths.len() != grid.column_count() {
            return;
        }
        let room = grid.hwnd().client_rect().width;
        let over = widths.iter().sum::<i32>() - room;
        let wide = scale(100, dpi);
        let least = scale(60, dpi);
        let shrinkable: i32 = widths
            .iter()
            .filter(|w| **w >= wide)
            .map(|w| *w - least)
            .sum();
        if room > 0 && over > 0 && shrinkable > 0 {
            let over = over.min(shrinkable);
            let mut taken = 0;
            let last_wide = widths.iter().rposition(|w| *w >= wide);
            for (i, w) in widths.iter_mut().enumerate() {
                if *w < wide {
                    continue;
                }
                let share = if Some(i) == last_wide {
                    over - taken
                } else {
                    over * (*w - least) / shrinkable
                };
                taken += share;
                *w -= share;
            }
        }
        for (column, width) in widths.into_iter().enumerate() {
            grid.set_column_width(column, width);
        }
    }

    fn tree(&self, w: Hwnd) -> TreeView {
        TreeView::of(w.item(TREE))
    }

    /// Forgets the keys under `key` (and `key` itself, when `with`).
    fn forget(&self, key: &str, with: bool) {
        let prefix = format!("{key}/");
        let gone: Vec<String> = self
            .items
            .borrow()
            .keys()
            .filter(|k| {
                (with && k.as_str() == key)
                    || if key.is_empty() {
                        !k.is_empty()
                    } else {
                        k.starts_with(&prefix)
                    }
            })
            .cloned()
            .collect();
        let mut items = self.items.borrow_mut();
        let mut keys = self.keys.borrow_mut();
        for k in gone {
            if let Some(i) = items.remove(&k) {
                keys.remove(&i);
            }
        }
    }
}

struct Handle(Rc<State>);

impl Handler for Handle {
    fn event(&self, w: Hwnd, event: Event<'_>) -> Reply {
        let st = &self.0;
        let send = |a: Act| st.tx.send(a);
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
                *size = (scale(640, w.dpi()), scale(400, w.dpi()));
                Reply::Handled
            }
            Event::Command {
                id: PATTERN,
                code: code @ (EDIT_FOCUS | EDIT_BLUR),
            } => {
                qsa_win32::set_accelerators(w, keys(code == EDIT_FOCUS));
                Reply::Default
            }
            Event::Command {
                id,
                code: code::CLICKED | code::ACCELERATOR,
            } => {
                let a = match id {
                    GO => Act::Filter,
                    CLOSE | id::CANCEL => Act::Close,
                    REFRESH => Act::Refresh,
                    other => match ACTIONS.iter().find(|(i, _, _)| *i == other) {
                        Some((_, _, a)) => *a,
                        None => return Reply::Default,
                    },
                };
                send(a);
                Reply::Handled
            }
            Event::Close => {
                send(Act::Close);
                Reply::Handled
            }
            Event::TreeSelection { id: TREE, item } | Event::TreeExpanding { id: TREE, item } => {
                let reason = if matches!(event, Event::TreeSelection { .. }) {
                    TreeEvent::Selected
                } else {
                    TreeEvent::Opened
                };
                if let Some(key) = st.keys.borrow().get(&item).cloned() {
                    st.events.borrow_mut().push_back((reason, key));
                    send(Act::Tree);
                }
                Reply::Default
            }
            Event::ContextMenu { source, position } if source == w.item(TREE) => {
                let items: Vec<MenuItem> = ACTIONS
                    .iter()
                    .map(|(id, t, _)| MenuItem::command(*id, t))
                    .collect();
                if let Some(chosen) = Menu::popup(&items).choose(w, position)
                    && let Some((_, _, a)) = ACTIONS.iter().find(|(i, _, _)| *i == chosen)
                {
                    send(*a);
                }
                Reply::Handled
            }
            Event::ListCell {
                id: GRID,
                row,
                column,
                cell,
            } => {
                if let Some(c) = st.grid.borrow().get(row).and_then(|r| r.get(column)) {
                    cell.text.clone_from(c);
                }
                Reply::Handled
            }
            Event::Help => {
                crate::help::show(crate::help::topic::SCHEMAS);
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

    fn item(&self, key: &str) -> Option<TreeItem> {
        self.st.items.borrow().get(key).copied()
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
        self.hwnd().set_visible(true);
        self.hwnd().bring_to_front();
    }

    fn hide(&self) {
        self.hwnd().set_visible(false);
    }

    fn pattern(&self) -> String {
        self.hwnd().item(PATTERN).text()
    }

    fn tree_add(&self, parent: &str, key: &str, label: &str) {
        let Some(p) = self.item(parent) else { return };
        let tree = self.st.tree(self.hwnd());
        if let Some(item) = tree.add(Some(p), label) {
            self.st.items.borrow_mut().insert(key.to_owned(), item);
            self.st.keys.borrow_mut().insert(item, key.to_owned());
        }
        // The system's own level is always open.
        if parent.is_empty() {
            tree.expand(p, true);
        }
    }

    fn tree_clear_children(&self, key: &str) {
        let Some(item) = self.item(key) else { return };
        self.st.forget(key, false);
        self.st.tree(self.hwnd()).clear_children(item);
    }

    fn tree_remove(&self, key: &str) {
        let Some(item) = self.item(key) else { return };
        self.st.forget(key, true);
        self.st.tree(self.hwnd()).remove(item);
    }

    fn tree_set_open(&self, key: &str, open: bool) {
        if let Some(item) = self.item(key) {
            self.st.tree(self.hwnd()).expand(item, open);
        }
    }

    fn tree_select(&self, key: &str) {
        if let Some(item) = self.item(key) {
            let tree = self.st.tree(self.hwnd());
            tree.select(item);
            // Selecting it says so; the logic did it, and needs no word.
            self.st.events.borrow_mut().clear();
        }
    }

    fn tree_selected(&self) -> Option<String> {
        let item = self.st.tree(self.hwnd()).selected()?;
        self.st.keys.borrow().get(&item).cloned()
    }

    fn tree_children(&self, key: &str) -> Vec<String> {
        let Some(item) = self.item(key) else {
            return Vec::new();
        };
        let keys = self.st.keys.borrow();
        self.st
            .tree(self.hwnd())
            .children(Some(item))
            .into_iter()
            .filter_map(|c| keys.get(&c).cloned())
            .collect()
    }

    fn tree_event(&self) -> Option<(TreeEvent, String)> {
        self.st.events.borrow_mut().pop_front()
    }

    fn set_title(&self, text: &str) {
        self.hwnd().item(TITLE).set_text(text);
    }

    fn set_grid(&self, columns: &[(&str, i32)], rows: Vec<Vec<LCell>>) {
        let dpi = self.hwnd().dpi();
        let grid = ListView::of(self.hwnd().item(GRID));
        grid.set_columns(
            &columns
                .iter()
                .map(|(t, px)| Column::new(t, scale(*px, dpi), Align::Left))
                .collect::<Vec<_>>(),
        );
        let r: Vec<Vec<String>> = rows
            .into_iter()
            .map(|cells| cells.into_iter().map(|c| c.text).collect())
            .collect();
        let n = r.len();
        *self.st.grid.borrow_mut() = r;
        grid.set_row_count(n);
        *self.st.widths.borrow_mut() = columns.iter().map(|(_, px)| *px).collect();
        // Once the rows are in, the list knows whether it has a vertical
        // scroll bar, which the columns fit beside.
        self.st.fit_grid(self.hwnd());
        grid.redraw_visible();
    }

    fn set_buttons(&self, object: bool) {
        self.hwnd().item(COPY_NAME).set_enabled(true);
        for id in [VIEW_DATA, TRANSFER_FROM, TRANSFER_TO] {
            self.hwnd().item(id).set_enabled(object);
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
/// `tx` their actions.
pub fn build(system: &str, tx: Sender<Act>) -> Box<dyn View> {
    let st = Rc::new(State {
        tx,
        system: system.to_owned(),
        fonts: RefCell::new(Vec::new()),
        label: Cell::new(None),
        status: Cell::new(None),
        items: RefCell::new(HashMap::new()),
        keys: RefCell::new(HashMap::new()),
        events: RefCell::new(VecDeque::new()),
        grid: RefCell::new(Vec::new()),
        widths: RefCell::new(Vec::new()),
    });
    let dpi = qsa_win32::metrics::system_dpi();
    let hwnd = Window::create(
        WindowOptions {
            title: &format!("Schemas - {system}"),
            size: Some((scale(W, dpi), scale(H, dpi))),
            menu: Some(menu()),
            owner: None,
            dialog_keys: true,
        },
        Rc::new(Handle(st.clone())),
    )
    .expect("the Schemas window can be made");
    let r = hwnd.client_rect();
    st.layout(hwnd, r.width, r.height);
    Box::new(NativeView {
        st,
        owner: Native(hwnd),
    })
}
