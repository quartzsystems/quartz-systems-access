// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Schemas: a system's catalog, from the main window's Database group,
//! over the session's shared connection (QAP version 4's `ListSchemas`,
//! `ListTables` and `ListColumns`).
//!
//! - The tree: the system, its schemas (a page of 100 at a time, matching
//!   the pattern), in each one Tables, Views, Aliases, Physical files and
//!   Logical files (a page at a time too), and in each object its columns.
//!   A level is read when it is first opened.
//! - The right pane: the selected object's properties, or its columns
//!   (Name, Label, Type, Length, Scale, Nullable, CCSID).
//! - Actions, from the menu, the buttons and a right-click: View Data (a
//!   Run SQL window running `SELECT * FROM schema.table`, its first 1,000
//!   rows), Copy Name, Transfer Data from... and Transfer Data to... (Data
//!   Transfer with the table set).
//! - An object the profile may not read shows the system's message, as it
//!   sent it, when opened (`NotAuthorized`, `SQL0551`).
//! - Before QAP version 4 the window does not open: `QAD5001`.
//!
//! What the window does is [`Schemas`]'s on every platform; what shows it
//! is a [`View`], its tree's items named by key (their path from the
//! system, as [`part`]s): on Windows a window of the common controls
//! (`schemas_win`), elsewhere FLTK's ([`FltkView`]).

use qsa_ui::Owner;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

#[cfg(not(windows))]
use fltk::app;
#[cfg(not(windows))]
use fltk::enums::Align;
#[cfg(not(windows))]
use fltk::enums::Key;
#[cfg(not(windows))]
use fltk::enums::Shortcut;
#[cfg(not(windows))]
use fltk::input::Input;
#[cfg(not(windows))]
use fltk::menu::MenuFlag;
#[cfg(not(windows))]
use fltk::menu::MenuItem;
#[cfg(not(windows))]
use fltk::prelude::*;
#[cfg(not(windows))]
use fltk::tree::Tree;
#[cfg(not(windows))]
use fltk::tree::TreeItem;
#[cfg(not(windows))]
use fltk::tree::TreeReason;
#[cfg(not(windows))]
use fltk::tree::TreeSelect;
#[cfg(not(windows))]
use fltk::window::Window;
use qap_client::proto::ops::sql::{Column, ListSchemas, ListTables, Table, TableKind};
use qsa_config::System;
use qsa_ui::chan;
#[cfg(not(windows))]
use qsa_ui::chan::Emit;
#[cfg(not(windows))]
use qsa_ui::chan::MenuEmit;
#[cfg(not(windows))]
use qsa_ui::controls;
use qsa_ui::listtable::Cell;
#[cfg(not(windows))]
use qsa_ui::listtable::ListTable;
#[cfg(not(windows))]
use qsa_ui::sampler::MENU_H;
#[cfg(not(windows))]
use qsa_ui::sampler::menu_bar;
use qsa_ui::statusbar::Status;
#[cfg(not(windows))]
use qsa_ui::statusbar::StatusBar;
#[cfg(not(windows))]
use qsa_ui::theme;
#[cfg(not(windows))]
use qsa_ui::theme::colors;

use crate::app::Shared;
use crate::qap::{self, Handle};

/// Window width and height.
pub const W: i32 = 900;
pub const H: i32 = 600;

/// Entries a page of the tree reads.
pub const PAGE: u32 = 100;

/// The columns grid.
pub const COLUMNS: [(&str, i32); 7] = [
    ("Name", 130),
    ("Label", 120),
    ("Type", 110),
    ("Length", 60),
    ("Scale", 50),
    ("Nullable", 62),
    ("CCSID", 56),
];

/// The kinds, in the tree's order, with their folders' names.
pub const KINDS: [(TableKind, &str); 5] = [
    (TableKind::Table, "Tables"),
    (TableKind::View, "Views"),
    (TableKind::Alias, "Aliases"),
    (TableKind::PhysicalFile, "Physical files"),
    (TableKind::LogicalFile, "Logical files"),
];

/// What a tree item is.
#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    System,
    Schema {
        name: String,
        text: String,
    },
    Kind {
        schema: String,
        kind: TableKind,
        loaded: u32,
        total: u32,
    },
    Object(Table),
    Column {
        table: Table,
        column: Column,
    },
    /// The next page of the parent's entries.
    More,
    /// Not read yet.
    Placeholder,
}

/// What happened in the tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TreeEvent {
    Opened,
    Selected,
}

/// What the logic asks of the window. The tree's items are named by key:
/// the system's is empty, another's is its parent's, a `/` and its label
/// as a [`part`].
pub(crate) trait View {
    fn owner(&self) -> &dyn Owner;
    fn shown(&self) -> bool;
    fn show(&self, parent: Option<&dyn Owner>);
    fn hide(&self);
    fn pattern(&self) -> String;
    /// Adds the item `key` labelled `label` at the end of `parent`'s.
    fn tree_add(&self, parent: &str, key: &str, label: &str);
    fn tree_clear_children(&self, key: &str);
    fn tree_remove(&self, key: &str);
    /// Opens or closes an item, without telling the logic.
    fn tree_set_open(&self, key: &str, open: bool);
    /// Selects an item, without telling the logic.
    fn tree_select(&self, key: &str);
    fn tree_selected(&self) -> Option<String>;
    /// The keys of an item's children, in order.
    fn tree_children(&self, key: &str) -> Vec<String>;
    /// What happened in the tree, for [`Act::Tree`].
    fn tree_event(&self) -> Option<(TreeEvent, String)>;
    fn set_title(&self, text: &str);
    fn set_grid(&self, columns: &[(&str, i32)], rows: Vec<Vec<Cell>>);
    /// View Data and the transfers on for an object; Copy Name always.
    fn set_buttons(&self, object: bool);
    fn set_message(&self, text: &str);
    fn set_status(&self, text: &str, status: Status);
    fn view(&self) -> qsa_ui::goldens::View;
}

/// The key of the item `key` is under: `key` up to its last `/` that is
/// not escaped.
fn parent_key(key: &str) -> String {
    let mut last = None;
    let mut escaped = false;
    for (i, c) in key.char_indices() {
        match c {
            '\\' if !escaped => escaped = true,
            '/' if !escaped => last = Some(i),
            _ => escaped = false,
        }
    }
    last.map_or_else(String::new, |i| key[..i].to_owned())
}

/// What the controls ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Filter,
    Tree,
    ViewData,
    CopyName,
    TransferFrom,
    TransferTo,
    Refresh,
    Close,
}

/// The window drawn with FLTK (every platform but Windows).
#[cfg(not(windows))]
pub(crate) struct FltkView {
    window: Window,
    pattern: Input,
    tree: Tree,
    grid: ListTable,
    title: fltk::frame::Frame,
    status: StatusBar,
    view: fltk::button::Button,
    copy: fltk::button::Button,
    from: fltk::button::Button,
    to: fltk::button::Button,
}

#[cfg(not(windows))]
impl FltkView {
    fn item(&self, key: &str) -> Option<TreeItem> {
        if key.is_empty() {
            self.tree.root()
        } else {
            self.tree.find_item(key)
        }
    }

    /// An item's key: its path from the root, the root left out.
    fn key(&self, item: &TreeItem) -> String {
        let p = self.tree.item_pathname(item).unwrap_or_default();
        let root = self
            .tree
            .root()
            .and_then(|r| r.label())
            .map(|l| part(&l))
            .unwrap_or_default();
        if p == root {
            String::new()
        } else {
            p.strip_prefix(&format!("{root}/"))
                .map_or(p.clone(), str::to_owned)
        }
    }
}

#[cfg(not(windows))]
impl View for FltkView {
    fn owner(&self) -> &dyn Owner {
        &self.window
    }

    fn shown(&self) -> bool {
        self.window.shown()
    }

    fn show(&self, parent: Option<&dyn Owner>) {
        let mut win = self.window.clone();
        qsa_ui::propdialog::center_on(&mut win, parent);
        qsa_ui::propdialog::show_placed(&mut win);
    }

    fn hide(&self) {
        self.window.clone().hide();
    }

    fn pattern(&self) -> String {
        self.pattern.value()
    }

    fn tree_add(&self, _parent: &str, key: &str, _label: &str) {
        let _ = self.tree.clone().add(key);
    }

    fn tree_clear_children(&self, key: &str) {
        if let Some(item) = self.item(key) {
            self.tree.clone().clear_children(&item);
        }
    }

    fn tree_remove(&self, key: &str) {
        if let Some(item) = self.item(key) {
            let _ = self.tree.clone().remove(&item);
        }
    }

    fn tree_set_open(&self, key: &str, open: bool) {
        if let Some(mut item) = self.item(key) {
            if open {
                item.open();
            } else {
                item.close();
            }
        }
        self.tree.clone().redraw();
    }

    fn tree_select(&self, key: &str) {
        if let Some(item) = self.item(key) {
            let _ = self.tree.clone().select_only(&item, false);
        }
    }

    fn tree_selected(&self) -> Option<String> {
        self.tree.first_selected_item().map(|i| self.key(&i))
    }

    fn tree_children(&self, key: &str) -> Vec<String> {
        let Some(item) = self.item(key) else {
            return Vec::new();
        };
        (0..item.children())
            .filter_map(|i| item.child(i))
            .map(|c| self.key(&c))
            .collect()
    }

    fn tree_event(&self) -> Option<(TreeEvent, String)> {
        let item = self.tree.callback_item()?;
        let e = match self.tree.callback_reason() {
            TreeReason::Opened => TreeEvent::Opened,
            TreeReason::Selected => TreeEvent::Selected,
            _ => return None,
        };
        Some((e, self.key(&item)))
    }

    fn set_title(&self, text: &str) {
        self.title.clone().set_label(text);
    }

    fn set_grid(&self, columns: &[(&str, i32)], rows: Vec<Vec<Cell>>) {
        let mut grid = self.grid.clone();
        grid.set_columns(columns);
        grid.set_rows(rows);
    }

    fn set_buttons(&self, object: bool) {
        self.copy.clone().activate();
        for b in [&self.view, &self.from, &self.to] {
            let mut b = b.clone();
            if object {
                b.activate();
            } else {
                b.deactivate();
            }
        }
    }

    fn set_message(&self, text: &str) {
        self.status.clone().set_message(text);
    }

    fn set_status(&self, text: &str, status: Status) {
        self.status.clone().set_status(text, status);
    }

    fn view(&self) -> qsa_ui::goldens::View {
        self.window.clone().into()
    }
}

/// A label as a tree path part: its `/` and `\` kept.
fn part(label: &str) -> String {
    label.replace('\\', "\\\\").replace('/', "\\/")
}

fn kind_name(k: TableKind) -> &'static str {
    crate::transfer::kind_name(k)
}

/// The FLTK window for `system`; its controls send `tx` their actions.
#[cfg(not(windows))]
fn build_fltk(system: &str, tx: chan::Sender<Act>) -> FltkView {
    let mut window = Window::new(0, 0, W, H, None);
    crate::help::attach(&mut window, crate::help::topic::SCHEMAS);
    window.set_label(&format!("Schemas - {system}"));
    window.set_icon(Some(qsa_ui::glyph::app_icon()));
    window.set_color(colors::FACE);
    window.size_range(640, 400, 0, 0);
    let mut menu = menu_bar(0, 0, W);
    {
        let mut add = |p: &str, sc: Shortcut, a: Act, f: MenuFlag| {
            menu.add_emit_to(p, sc, f, tx, a);
        };
        let n = MenuFlag::Normal;
        add("&File/&Close", Shortcut::Alt | Key::F4, Act::Close, n);
        add(
            "&Actions/&View Data",
            Shortcut::Ctrl | 'v',
            Act::ViewData,
            n,
        );
        add(
            "&Actions/&Copy Name",
            Shortcut::Ctrl | 'c',
            Act::CopyName,
            MenuFlag::MenuDivider,
        );
        add(
            "&Actions/Transfer Data &from...",
            Shortcut::None,
            Act::TransferFrom,
            n,
        );
        add(
            "&Actions/Transfer Data &to...",
            Shortcut::None,
            Act::TransferTo,
            n,
        );
        add("&View/&Refresh", Shortcut::None | Key::F5, Act::Refresh, n);
    }
    let m = 8;
    let fh = theme::FIELD_H;
    let (bw, bh) = (theme::BUTTON_W, theme::BUTTON_H);
    let fy = MENU_H + 6;
    let mut l = controls::label(m, fy, 92, fh, "Schema pattern:");
    l.set_align(Align::Left | Align::Inside);
    let mut pattern = controls::field(m + 92, fy, 150, fh);
    pattern.set_value("%");
    pattern.set_tooltip("An SQL LIKE pattern: % for any characters, _ for one.");
    pattern.set_trigger(fltk::enums::CallbackTrigger::EnterKeyAlways);
    pattern.set_callback(move |_| tx.send(Act::Filter));
    let mut go = controls::default_button(m + 250, fy - 1, bw, bh, "Go");
    go.emit_to(tx, Act::Filter);
    let ty = fy + fh + 8;
    let th = H - ty - StatusBar::HEIGHT - bh - 14;
    let tw = 300;
    let mut tree = Tree::new(m, ty, tw, th, None);
    tree.set_select_mode(TreeSelect::Single);
    tree.set_item_label_font(theme::UI_FONT);
    tree.set_item_label_size(theme::UI_SIZE);
    tree.set_root_label(system);
    tree.set_callback(move |_| tx.send(Act::Tree));
    let mut title = fltk::frame::Frame::new(m + tw + 10, ty, W - tw - 2 * m - 10, fh, None);
    title.set_align(Align::Left | Align::Inside);
    title.set_label_font(theme::UI_FONT_BOLD);
    title.set_label_size(theme::UI_SIZE);
    let mut grid = ListTable::new(
        m + tw + 10,
        ty + fh + 4,
        W - tw - 2 * m - 10,
        th - fh - 4,
        &COLUMNS,
    );
    grid.on_context(move |_| {});
    let by = ty + th + 6;
    let mut x = m + tw + 10;
    let mut buttons = Vec::new();
    for (label, a, w) in [
        ("View Data", Act::ViewData, bw + 10),
        ("Copy Name", Act::CopyName, bw + 10),
        ("Transfer Data from...", Act::TransferFrom, bw + 60),
        ("Transfer Data to...", Act::TransferTo, bw + 50),
    ] {
        let mut b = controls::button(x, by, w, bh, label);
        b.emit_to(tx, a);
        buttons.push(b);
        x += w + 6;
    }
    let status = StatusBar::new(0, H - StatusBar::HEIGHT, W);
    window.resizable(grid.table());
    window.end();
    window.set_callback(move |_| tx.send(Act::Close));
    // A right-click in the tree: the actions.
    {
        let mut t = tree.clone();
        tree.handle(move |_, ev| {
            if ev == fltk::enums::Event::Push
                && app::event_mouse_button() == app::MouseButton::Right
            {
                if let Some(item) = t.find_clicked(false) {
                    let _ = t.select_only(&item, true);
                }
                let items = [
                    ("View Data", Act::ViewData),
                    ("Copy Name", Act::CopyName),
                    ("Transfer Data from...", Act::TransferFrom),
                    ("Transfer Data to...", Act::TransferTo),
                ];
                let labels: Vec<&str> = items.iter().map(|(l, _)| *l).collect();
                if let Some(chosen) = MenuItem::new(&labels).popup(app::event_x(), app::event_y())
                    && let Some((_, a)) = items
                        .iter()
                        .find(|(l, _)| chosen.label().as_deref() == Some(*l))
                {
                    tx.send(*a);
                }
                return true;
            }
            false
        });
    }
    let mut it = buttons.into_iter();
    let _ = menu;
    FltkView {
        window,
        pattern,
        tree,
        grid,
        title,
        status,
        view: it.next().expect("four"),
        copy: it.next().expect("four"),
        from: it.next().expect("four"),
        to: it.next().expect("four"),
    }
}

/// The window for `system`; its controls send `tx` their actions.
fn make(system: &str, tx: chan::Sender<Act>) -> Box<dyn View> {
    #[cfg(windows)]
    return crate::schemas_win::build(system, tx);
    #[cfg(not(windows))]
    Box::new(build_fltk(system, tx))
}

/// A column's row in the grid.
pub fn column_row(c: &Column) -> Vec<Cell> {
    let label = c.label.split_whitespace().collect::<Vec<_>>().join(" ");
    vec![
        Cell::from(c.name.as_str()),
        Cell::from(label),
        Cell::from(c.sql_type.as_str()),
        Cell::from(c.length.to_string()),
        Cell::from(c.scale.to_string()),
        Cell::from(if c.nullable { "Yes" } else { "No" }),
        Cell::from(if c.ccsid == 0 {
            String::new()
        } else {
            c.ccsid.to_string()
        }),
    ]
}

/// The Schemas window.
pub struct Schemas {
    w: Box<dyn View>,
    rx: chan::Receiver<Act>,
    nodes: RefCell<HashMap<String, Node>>,
    sys: System,
    h: Option<Handle>,
    state: Option<Shared>,
}

impl Schemas {
    /// The window for `system`, with `schemas` under its root and an object
    /// shown with its `columns`, not shown and without a connection: for
    /// screenshots.
    pub fn build(
        system: &System,
        schemas: &[(String, String)],
        shown: Option<(&Table, &[Column])>,
    ) -> Schemas {
        let (tx, rx) = chan::channel::<Act>();
        let s = Schemas {
            w: make(&system.name, tx),
            rx,
            nodes: RefCell::default(),
            sys: system.clone(),
            h: None,
            state: None,
        };
        s.add_schemas(schemas, schemas.len() as u32);
        if let Some((t, cols)) = shown {
            let kind = KINDS
                .iter()
                .find(|(k, _)| *k == t.kind)
                .map_or("Tables", |(_, n)| n);
            let folder = format!("{}/{}", part(&t.schema), kind);
            if self_has(&s, &folder) {
                s.clear(&folder);
                s.fill_objects(&folder, std::slice::from_ref(t), 1, 1);
                s.w.tree_set_open(&folder, true);
                s.w.tree_set_open(&part(&t.schema), true);
            }
            let item = format!("{folder}/{}", part(&t.name));
            if self_has(&s, &item) {
                s.fill_columns(&item, t, cols);
                s.w.tree_select(&item);
            }
            s.show_object(t, cols);
        }
        s
    }

    /// The window as a screenshot view.
    pub fn view(&self) -> qsa_ui::goldens::View {
        self.w.view()
    }

    fn parent(&self) -> Option<&dyn Owner> {
        Some(self.w.owner())
    }

    fn report(&self, text: &str) {
        self.w.set_message(text);
    }

    fn node(&self, key: &str) -> Option<Node> {
        self.nodes.borrow().get(key).cloned()
    }

    fn add_child(&self, parent: &str, label: &str, node: Node) -> Option<String> {
        let key = if parent.is_empty() {
            part(label)
        } else {
            format!("{parent}/{}", part(label))
        };
        self.w.tree_add(parent, &key, label);
        let closed = matches!(
            node,
            Node::Schema { .. } | Node::Kind { .. } | Node::Object(_)
        );
        self.nodes.borrow_mut().insert(key.clone(), node);
        if closed {
            // Something to open: read when it is.
            let ph = format!("{key}/...");
            self.w.tree_add(&key, &ph, "...");
            self.nodes.borrow_mut().insert(ph, Node::Placeholder);
            self.w.tree_set_open(&key, false);
        }
        Some(key)
    }

    fn clear(&self, key: &str) {
        let prefix = format!("{key}/");
        self.nodes
            .borrow_mut()
            .retain(|k, _| !k.starts_with(&prefix));
        self.w.tree_clear_children(key);
    }

    /// Schemas under the root, a "more" entry when there are more.
    fn add_schemas(&self, schemas: &[(String, String)], total: u32) {
        self.nodes.borrow_mut().insert(String::new(), Node::System);
        for (name, text) in schemas {
            if let Some(item) = self.add_child(
                "",
                name,
                Node::Schema {
                    name: name.clone(),
                    text: text.clone(),
                },
            ) {
                // Its folders, ready to open.
                self.clear(&item);
                for (kind, label) in KINDS {
                    self.add_child(
                        &item,
                        label,
                        Node::Kind {
                            schema: name.clone(),
                            kind,
                            loaded: 0,
                            total: 0,
                        },
                    );
                }
                self.w.tree_set_open(&item, false);
            }
        }
        let shown = self
            .nodes
            .borrow()
            .values()
            .filter(|n| matches!(n, Node::Schema { .. }))
            .count() as u32;
        if shown < total {
            self.add_child(
                "",
                &format!("More schemas ({shown} of {total})..."),
                Node::More,
            );
        }
    }

    fn fill_objects(&self, folder: &str, tables: &[Table], loaded: u32, total: u32) {
        for t in tables {
            self.add_child(folder, &t.name, Node::Object(t.clone()));
        }
        if let Some(Node::Kind { schema, kind, .. }) = self.node(folder) {
            self.nodes.borrow_mut().insert(
                folder.to_owned(),
                Node::Kind {
                    schema,
                    kind,
                    loaded,
                    total,
                },
            );
        }
        if loaded < total {
            self.add_child(
                folder,
                &format!("More ({loaded} of {total})..."),
                Node::More,
            );
        }
    }

    fn fill_columns(&self, item: &str, table: &Table, cols: &[Column]) {
        self.clear(item);
        for c in cols {
            self.add_child(
                item,
                &c.name,
                Node::Column {
                    table: table.clone(),
                    column: c.clone(),
                },
            );
        }
    }

    fn pump(&self) -> bool {
        while let Some(a) = self.rx.recv() {
            self.act(a);
        }
        self.w.shown()
    }

    fn act(&self, a: Act) {
        match a {
            Act::Close => self.w.hide(),
            Act::Filter | Act::Refresh => self.load_schemas(0),
            Act::Tree => self.tree_event(),
            Act::CopyName => {
                if let Some(name) = self.selected_name() {
                    qsa_ui::rt::copy(&name);
                    self.report(&format!("Copied {name}."));
                }
            }
            Act::ViewData => {
                let (Some(state), Some(t)) = (&self.state, self.selected_table()) else {
                    return;
                };
                let sql = format!(
                    "SELECT * FROM {}",
                    qsa_transfer::download::qualified(&t.schema, &t.name)
                );
                crate::runsql::open(
                    self.parent(),
                    state,
                    &self.sys.name,
                    Some(&sql),
                    true,
                    crate::runsql::VIEW_ROWS,
                );
            }
            Act::TransferFrom => {
                let (Some(state), Some(t)) = (&self.state, self.selected_table()) else {
                    return;
                };
                let d = qsa_transfer::Download {
                    source: qsa_transfer::Source::Table {
                        schema: t.schema.clone(),
                        table: t.name.clone(),
                        where_clause: String::new(),
                    },
                    ..qsa_transfer::Download::default()
                };
                crate::transfer::download::open(self.parent(), state, &self.sys.name, Some(&d));
            }
            Act::TransferTo => {
                let (Some(state), Some(t)) = (&self.state, self.selected_table()) else {
                    return;
                };
                let u = qsa_transfer::Upload {
                    schema: t.schema.clone(),
                    table: t.name.clone(),
                    ..qsa_transfer::Upload::default()
                };
                crate::transfer::upload::open(self.parent(), state, &self.sys.name, Some(&u));
            }
        }
    }

    /// The table, view, alias or file selected, or the one of the column
    /// selected.
    fn selected_table(&self) -> Option<Table> {
        let item = self.w.tree_selected()?;
        match self.node(&item)? {
            Node::Object(t) | Node::Column { table: t, .. } => Some(t),
            _ => {
                self.report("Select a table, view, alias or file.");
                None
            }
        }
    }

    /// The selected entry's name, qualified for SQL.
    fn selected_name(&self) -> Option<String> {
        let item = self.w.tree_selected()?;
        Some(match self.node(&item)? {
            Node::Schema { name, .. } => qsa_transfer::download::sql_name(&name),
            Node::Object(t) => qsa_transfer::download::qualified(&t.schema, &t.name),
            Node::Column { column, .. } => qsa_transfer::download::sql_name(&column.name),
            _ => return None,
        })
    }

    fn tree_event(&self) {
        let Some((reason, item)) = self.w.tree_event() else {
            return;
        };
        let node = self.node(&item);
        match (reason, node) {
            (TreeEvent::Opened, Some(Node::Kind { schema, kind, .. })) => {
                if self.children_unread(&item) {
                    self.load_objects(&item, &schema, kind, 0);
                }
            }
            (TreeEvent::Opened, Some(Node::Object(t))) => {
                if self.children_unread(&item) {
                    self.load_columns(&item, &t);
                }
            }
            (TreeEvent::Selected, Some(Node::More)) => {
                let parent = parent_key(&item);
                self.w.tree_remove(&item);
                self.nodes.borrow_mut().remove(&item);
                match self.node(&parent) {
                    Some(Node::Kind {
                        schema,
                        kind,
                        loaded,
                        ..
                    }) => self.load_objects(&parent, &schema, kind, loaded),
                    Some(Node::System) => {
                        let n = self
                            .nodes
                            .borrow()
                            .values()
                            .filter(|n| matches!(n, Node::Schema { .. }))
                            .count() as u32;
                        self.load_schemas(n);
                    }
                    _ => {}
                }
            }
            (TreeEvent::Selected, Some(n)) => self.show(&item, n),
            _ => {}
        }
    }

    fn children_unread(&self, item: &str) -> bool {
        self.w
            .tree_children(item)
            .first()
            .is_some_and(|c| self.node(c) == Some(Node::Placeholder))
    }

    fn show(&self, item: &str, n: Node) {
        let props = |rows: Vec<(&str, String)>| -> Vec<Vec<Cell>> {
            rows.into_iter()
                .map(|(k, v)| vec![Cell::from(k), Cell::from(v)])
                .collect()
        };
        const PROPERTIES: [(&str, i32); 2] = [("Property", 120), ("Value", 400)];
        match n {
            Node::Object(t) => {
                // Its columns, read when first shown.
                if self.children_unread(item) {
                    self.load_columns(item, &t);
                }
                // In their order in the tree.
                let cols: Vec<Column> = self
                    .w
                    .tree_children(item)
                    .iter()
                    .filter_map(|k| match self.node(k) {
                        Some(Node::Column { column, .. }) => Some(column),
                        _ => None,
                    })
                    .collect();
                self.show_object(&t, &cols);
                self.w.set_buttons(true);
                return;
            }
            Node::Schema { name, text } => {
                self.w.set_title(&format!("Schema {name}"));
                self.w.set_grid(
                    &PROPERTIES,
                    props(vec![("Name", name), ("Description", text)]),
                );
            }
            Node::Column { table, column } => {
                self.w.set_title(&format!(
                    "Column {} of {}.{}",
                    column.name, table.schema, table.name
                ));
                self.w.set_grid(
                    &PROPERTIES,
                    props(vec![
                        ("Name", column.name.clone()),
                        (
                            "Label",
                            column
                                .label
                                .split_whitespace()
                                .collect::<Vec<_>>()
                                .join(" "),
                        ),
                        ("Type", qsa_sql::value::type_name(&column)),
                        ("Length", column.length.to_string()),
                        ("Scale", column.scale.to_string()),
                        (
                            "Nullable",
                            if column.nullable { "Yes" } else { "No" }.into(),
                        ),
                        ("CCSID", column.ccsid.to_string()),
                    ]),
                );
                self.w.set_buttons(true);
                return;
            }
            Node::Kind {
                schema,
                kind,
                loaded,
                total,
            } => {
                self.w.set_title(&format!(
                    "{} in {schema}",
                    KINDS
                        .iter()
                        .find(|(k, _)| *k == kind)
                        .map_or("", |(_, n)| n)
                ));
                self.w.set_grid(
                    &PROPERTIES,
                    props(vec![("Shown", format!("{loaded} of {total}"))]),
                );
            }
            Node::System => {
                self.w.set_title(&format!("System {}", self.sys.name));
                self.w.set_grid(&PROPERTIES, Vec::new());
            }
            Node::More | Node::Placeholder => return,
        }
        self.w.set_buttons(false);
    }

    /// The object's properties in the title, its columns in the grid.
    fn show_object(&self, t: &Table, cols: &[Column]) {
        let text = if t.text.is_empty() {
            String::new()
        } else {
            format!(": {}", t.text)
        };
        self.w.set_title(&format!(
            "{} {}.{}{text}",
            kind_name(t.kind),
            t.schema,
            t.name
        ));
        self.w
            .set_grid(&COLUMNS, cols.iter().map(column_row).collect());
    }

    fn load_schemas(&self, start: u32) {
        let Some(h) = &self.h else { return };
        let pattern = match self.w.pattern().trim() {
            "" => "%".to_owned(),
            p => p.to_ascii_uppercase(),
        };
        let req = ListSchemas {
            pattern: pattern.clone(),
            start,
            max: PAGE,
        };
        match qap::busy(|| qap::lock(h).list_schemas(&req)) {
            Ok(page) => {
                if start == 0 {
                    self.w.tree_clear_children("");
                    self.nodes.borrow_mut().clear();
                }
                let list: Vec<(String, String)> =
                    page.schemas.into_iter().map(|s| (s.name, s.text)).collect();
                self.add_schemas(&list, page.total);
                self.report(&format!(
                    "{} schemas match {pattern} on {}.",
                    page.total, self.sys.name
                ));
            }
            Err(e) => self.failed(&e),
        }
    }

    fn load_objects(&self, folder: &str, schema: &str, kind: TableKind, start: u32) {
        let Some(h) = &self.h else { return };
        let req = ListTables {
            schema: schema.to_owned(),
            pattern: "%".into(),
            kinds: vec![kind],
            start,
            max: PAGE,
        };
        match qap::busy(|| qap::lock(h).list_tables(&req)) {
            Ok(page) => {
                if start == 0 {
                    self.clear(folder);
                }
                let loaded = start + page.tables.len() as u32;
                self.fill_objects(folder, &page.tables, loaded, page.total);
            }
            Err(e) => self.failed(&e),
        }
    }

    fn load_columns(&self, item: &str, t: &Table) {
        let Some(h) = &self.h else { return };
        let (s, n) = (t.schema.clone(), t.name.clone());
        match qap::busy(|| qap::lock(h).list_columns(&s, &n)) {
            Ok(cols) => {
                self.fill_columns(item, t, &cols);
            }
            Err(e) => {
                // Not authorized: the system's message as it sent it; the
                // object stays, without columns.
                self.clear(item);
                self.failed(&e);
            }
        }
    }

    fn failed(&self, e: &qap_client::Error) {
        let x = qap::explain(&self.sys, e);
        self.report(&x.line());
        qap::show(self.parent(), &x);
    }
}

/// Whether the window's tree has the item `key`.
fn self_has(s: &Schemas, key: &str) -> bool {
    s.nodes.borrow().contains_key(key)
}

thread_local! {
    static WINDOWS: RefCell<Vec<Rc<Schemas>>> = const { RefCell::new(Vec::new()) };
}

/// Opens Schemas for `system`, signing on first when this program has no
/// session on it. Before QAP version 4: `QAD5001`.
pub fn open(parent: Option<&dyn Owner>, state: &Shared, system: &str) {
    let Some(sys) = state.borrow().systems.get(system).cloned() else {
        return;
    };
    let Some(h) = qap::session(parent, state, &sys.name) else {
        return;
    };
    let refused = h.try_lock().ok().and_then(|mut c| {
        let has = c.version().unwrap_or(1);
        c.supports(qap_client::proto::Op::ListSchemas)
            .err()
            .map(|_| has)
    });
    if let Some(has) = refused {
        let m = qap::version_needed(
            "Schemas",
            &sys.name,
            qap_client::proto::Op::ListSchemas,
            has,
        );
        crate::log!("{m}");
        qsa_ui::msgdetails::show_message(parent, &m);
        return;
    }
    let (tx, rx) = chan::channel::<Act>();
    let s = Rc::new(Schemas {
        w: make(&sys.name, tx),
        rx,
        nodes: RefCell::default(),
        sys: sys.clone(),
        h: Some(h),
        state: Some(state.clone()),
    });
    s.w.show(parent);
    let profile = qap::signed_on(state, &sys.name).unwrap_or_default();
    s.w.set_status(&format!("{}: {profile}", sys.name), Status::Active);
    s.w.set_buttons(false);
    s.load_schemas(0);
    WINDOWS.with(|v| v.borrow_mut().push(s));
    tick();
}

fn tick() {
    thread_local! { static TICKING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
    if TICKING.with(|t| t.replace(true)) {
        return;
    }
    qsa_ui::rt::every(0.05, move || {
        let mut again = false;
        let windows: Vec<Rc<Schemas>> = WINDOWS.with(|v| v.borrow().clone());
        let open: Vec<bool> = windows.iter().map(|w| w.pump()).collect();
        WINDOWS.with(|v| {
            let mut i = 0;
            v.borrow_mut().retain(|_| {
                let keep = open.get(i).copied().unwrap_or(true);
                i += 1;
                keep
            });
        });
        if WINDOWS.with(|v| !v.borrow().is_empty()) {
            again = true;
        } else {
            TICKING.with(|t| t.set(false));
        }
        again
    });
}

/// Whether any of these windows is open.
pub fn any_open() -> bool {
    WINDOWS.with(|v| v.borrow().iter().any(|w| w.w.shown()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_and_parts() {
        let c = Column {
            name: "COST".into(),
            label: "Purchase            cost".into(),
            sql_type: "DECIMAL".into(),
            length: 11,
            scale: 2,
            nullable: true,
            ccsid: 0,
        };
        let r = column_row(&c);
        assert_eq!(r[1].text, "Purchase cost");
        assert_eq!((r[5].text.as_str(), r[6].text.as_str()), ("Yes", ""));
        assert_eq!(part("a/b\\c"), "a\\/b\\\\c");
        assert_eq!(KINDS.len(), 5);
    }
}
