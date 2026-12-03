// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The Integrated File System window on Windows: a window of the common
//! controls with the FLTK window's menus, toolbar, path row, folder tree,
//! list and transfer queue, behind the same [`View`]. Files dropped on it
//! from the desktop are uploaded to the folder shown. Enter in the path
//! goes there (Go is the default button), in Show lists again; Ctrl+X, C,
//! V and A are the field's in either.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;

use qsa_ui::chan::Sender;
use qsa_ui::listtable::Cell as LCell;
use qsa_ui::native::Native;
use qsa_ui::statusbar::Status;
use qsa_ui::{Glyph, Owner};
use qsa_win32::controls;
use qsa_win32::metrics::scale;
use qsa_win32::{
    Accelerators, Align, Canvas, Colour, Column, Event, Font, Handler, Hwnd, ImageList, Key,
    ListView, Menu, MenuItem, Rect, Reply, Sort, StatusBar, ToolButton, Toolbar, TreeItem,
    TreeView, Window, WindowOptions, code, id,
};

use super::queue::{self, QueueList};

/// Keeps `list` from painting over the siblings above it, such as the
/// note shown in its body.
fn clip_siblings(list: Hwnd) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_STYLE, GetWindowLongPtrW, SetWindowLongPtrW, WS_CLIPSIBLINGS,
    };
    let h = list.raw() as *mut core::ffi::c_void;
    // SAFETY: the handle is a live control of this thread's; its style is
    // read and written back with one more bit.
    unsafe {
        let style = GetWindowLongPtrW(h, GWL_STYLE);
        SetWindowLongPtrW(h, GWL_STYLE, style | WS_CLIPSIBLINGS as isize);
    }
}
use super::{Act, FUNCTION, H, TreeEvent, View, W, model};

const BACK: u16 = 100;
const FORWARD: u16 = 101;
const PATH: u16 = 102;
const PATTERN: u16 = 103;
const TREE: u16 = 104;
const NOTE: u16 = 105;
const LIST: u16 = 106;
const QUEUE_TITLE: u16 = 107;
const QUEUE_LIST: u16 = 108;
const STATUS: u16 = 109;
const TOOLBAR: u16 = 110;
const GO: u16 = id::OK;
/// The queue's buttons.
const QUEUE_BUTTONS: [(u16, &str, queue::Act, i32); 4] = [
    (120, "Cancel", queue::Act::Cancel, 70),
    (121, "Retry", queue::Act::Retry, 70),
    (122, "Remove Finished", queue::Act::RemoveFinished, 118),
    (123, "Clear", queue::Act::Clear, 70),
];
/// Commands of the menus, the toolbar and the list's menu.
const COMMANDS: [(u16, Act); 21] = [
    (200, Act::Open),
    (201, Act::Edit),
    (202, Act::Download),
    (203, Act::Upload),
    (204, Act::NewFolder),
    (205, Act::Properties),
    (206, Act::Close),
    (207, Act::Cut),
    (208, Act::Copy),
    (209, Act::Paste),
    (210, Act::Rename),
    (211, Act::Delete),
    (212, Act::SelectAll),
    (213, Act::Refresh),
    (214, Act::Transfers),
    (215, Act::Back),
    (216, Act::Forward),
    (217, Act::Up),
    (218, Act::Home),
    (219, Act::Go),
    (220, Act::Dropped),
];

/// EN_SETFOCUS and EN_KILLFOCUS.
const EDIT_FOCUS: u16 = 0x0100;
const EDIT_BLUR: u16 = 0x0200;
/// VK_DELETE.
const DELETE_KEY: u16 = 0x2E;

fn id_of(a: Act) -> u16 {
    COMMANDS
        .iter()
        .find(|(_, x)| *x == a)
        .map_or(0, |(i, _)| *i)
}

fn command(id: u16) -> Option<Act> {
    COMMANDS.iter().find(|(i, _)| *i == id).map(|(_, a)| *a)
}

fn menu() -> Menu {
    let item = |a: Act, text: &str| MenuItem::command(id_of(a), text);
    Menu::bar(&[
        MenuItem::submenu(
            "&File",
            vec![
                item(Act::Open, "&Open"),
                item(Act::Edit, "&Edit\tCtrl+E"),
                MenuItem::Separator,
                item(Act::Download, "&Download...\tCtrl+D"),
                item(Act::Upload, "&Upload...\tCtrl+U"),
                MenuItem::Separator,
                item(Act::NewFolder, "New &Folder...\tCtrl+Shift+N"),
                MenuItem::Separator,
                item(Act::Properties, "P&roperties"),
                MenuItem::Separator,
                item(Act::Close, "&Close\tAlt+F4"),
            ],
        ),
        MenuItem::submenu(
            "&Edit",
            vec![
                item(Act::Cut, "Cu&t\tCtrl+X"),
                item(Act::Copy, "&Copy\tCtrl+C"),
                item(Act::Paste, "&Paste\tCtrl+V"),
                MenuItem::Separator,
                item(Act::Rename, "Re&name...\tF2"),
                item(Act::Delete, "&Delete\tDel"),
                MenuItem::Separator,
                item(Act::SelectAll, "Select &All\tCtrl+A"),
            ],
        ),
        MenuItem::submenu(
            "&View",
            vec![
                item(Act::Refresh, "&Refresh\tF5"),
                MenuItem::Separator,
                item(Act::Transfers, "&Transfers\tCtrl+T"),
            ],
        ),
        MenuItem::submenu(
            "&Go",
            vec![
                item(Act::Back, "&Back"),
                item(Act::Forward, "&Forward"),
                item(Act::Up, "&Up"),
                MenuItem::Separator,
                item(Act::Home, "&Home Folder"),
            ],
        ),
    ])
}

/// The keys of the window; in a field, the editing keys are the field's.
fn keys(in_field: bool) -> Accelerators {
    let mut keys = vec![
        (Key::Ctrl('e'), id_of(Act::Edit)),
        (Key::Ctrl('d'), id_of(Act::Download)),
        (Key::Ctrl('u'), id_of(Act::Upload)),
        (Key::CtrlShift('n'), id_of(Act::NewFolder)),
        (Key::Function(2), id_of(Act::Rename)),
        (Key::Function(5), id_of(Act::Refresh)),
        (Key::Ctrl('t'), id_of(Act::Transfers)),
    ];
    if !in_field {
        keys.extend([
            (Key::Ctrl('x'), id_of(Act::Cut)),
            (Key::Ctrl('c'), id_of(Act::Copy)),
            (Key::Ctrl('v'), id_of(Act::Paste)),
            (Key::Ctrl('a'), id_of(Act::SelectAll)),
        ]);
    }
    Accelerators::new(&keys)
}

/// The toolbar's buttons: a glyph, a tip and a command; `None` a gap.
const TOOLS: [Option<(Glyph, &str, Act)>; 9] = [
    Some((Glyph::Up, "Up one folder", Act::Up)),
    Some((Glyph::Folder, "New Folder", Act::NewFolder)),
    None,
    Some((Glyph::Download, "Download...", Act::Download)),
    Some((Glyph::Upload, "Upload...", Act::Upload)),
    None,
    Some((Glyph::Copy, "Copy", Act::Copy)),
    Some((Glyph::Paste, "Paste", Act::Paste)),
    Some((Glyph::Cross, "Delete", Act::Delete)),
];

/// The list's menu, on a right-click.
const CONTEXT: [(&str, Act); 11] = [
    ("&Open", Act::Open),
    ("&Edit", Act::Edit),
    ("&Download...", Act::Download),
    ("&Upload...", Act::Upload),
    ("Re&name...", Act::Rename),
    ("&Copy", Act::Copy),
    ("Cu&t", Act::Cut),
    ("&Paste", Act::Paste),
    ("De&lete", Act::Delete),
    ("New &Folder...", Act::NewFolder),
    ("P&roperties", Act::Properties),
];

/// A row as a list shows it: each cell's text and status.
type Row = Vec<(String, Status)>;

fn rows_of(cells: Vec<Vec<LCell>>) -> Vec<Row> {
    cells
        .into_iter()
        .map(|r| r.into_iter().map(|c| (c.text, c.status)).collect())
        .collect()
}

struct State {
    tx: Sender<Act>,
    fonts: RefCell<Vec<Font>>,
    images: RefCell<Option<ImageList>>,
    toolbar: Cell<Option<Toolbar>>,
    labels: RefCell<Vec<Hwnd>>,
    status: Cell<Option<StatusBar>>,
    rows: RefCell<Vec<Row>>,
    /// Each row's icon, as an index into the list's images.
    icons: RefCell<Vec<usize>>,
    /// The list's images, by glyph.
    glyphs: RefCell<Vec<(Glyph, usize)>>,
    list_images: RefCell<Option<ImageList>>,
    queue_rows: Rc<RefCell<Vec<Row>>>,
    queue_shown: Cell<bool>,
    note_shown: Cell<bool>,
    dropped: RefCell<Vec<PathBuf>>,
    /// The tree's items by key, and the other way.
    items: RefCell<HashMap<String, TreeItem>>,
    keys: RefCell<HashMap<TreeItem, String>>,
    events: RefCell<VecDeque<(TreeEvent, String)>>,
}

impl State {
    fn create(&self, w: Hwnd) {
        let dpi = w.dpi();
        let mut images = ImageList::new(scale(16, dpi));
        let mut buttons = Vec::new();
        for t in TOOLS {
            match t {
                Some((g, _, a)) => {
                    let i = images
                        .add(&qsa_glyph::rgba_px(g, scale(16, dpi) as usize))
                        .unwrap_or(0);
                    // Pictures only, as the FLTK toolbar: the name is the tip.
                    buttons.push(ToolButton::new(id_of(a), "", i));
                }
                None => buttons.push(ToolButton::Separator),
            }
        }
        self.toolbar
            .set(Some(Toolbar::create(w, TOOLBAR, &images, &buttons)));
        *self.images.borrow_mut() = Some(images);
        controls::button(w, BACK, "&Back", false);
        controls::button(w, FORWARD, "&Forward", false);
        let mut labels = vec![controls::label(w, "Pat&h:")];
        controls::edit(w, PATH, false);
        controls::button(w, GO, "&Go", true);
        labels.push(controls::label(w, "&Show:"));
        controls::edit(w, PATTERN, false).set_text("*");
        *self.labels.borrow_mut() = labels;
        TreeView::create(w, TREE);
        // The note before the list: a control made later is below. The
        // window paints it, centred in the list's empty body as FLTK's.
        controls::drawing(w, NOTE).set_visible(false);
        let list = ListView::create_multi(w, LIST);
        clip_siblings(list.hwnd());
        list.set_columns(
            &model::COLUMNS
                .iter()
                .map(|(t, px)| Column::new(t, scale(*px, dpi), Align::Left))
                .collect::<Vec<_>>(),
        );
        let list_images = ImageList::new(scale(16, dpi));
        list.set_images(&list_images);
        *self.list_images.borrow_mut() = Some(list_images);
        controls::status_text(w, QUEUE_TITLE, "Transfers").set_visible(false);
        for (id, text, _, _) in QUEUE_BUTTONS {
            controls::button(w, id, text, false).set_visible(false);
        }
        let ql = ListView::create_multi(w, QUEUE_LIST);
        ql.set_columns(
            &queue::COLUMNS
                .iter()
                .map(|(t, px)| Column::new(t, scale(*px, dpi), Align::Left))
                .collect::<Vec<_>>(),
        );
        ql.hwnd().set_visible(false);
        self.status.set(Some(StatusBar::create(w, STATUS)));
        let font = Font::message(dpi);
        w.set_font_all(&font);
        let bold = Font::bold(dpi);
        w.item(QUEUE_TITLE).set_font(&bold);
        *self.fonts.borrow_mut() = vec![font, bold];
        qsa_win32::set_accelerators(w, keys(false));
        w.accept_files();
    }

    /// Paints the note as FLTK's list shows it: on the list's colour, in
    /// the middle of its body, wrapped when it is wider than the body.
    fn paint_note(&self, w: Hwnd, canvas: &mut Canvas) {
        canvas.fill(Colour::window());
        let fonts = self.fonts.borrow();
        let Some(font) = fonts.first() else {
            return;
        };
        let text = w.item(NOTE).text();
        let (width, height) = (canvas.width(), canvas.height());
        let inset = scale(8, w.dpi());
        let (tw, th) = canvas.text_size(&text, font);
        if tw <= width - 2 * inset {
            let (x, y) = ((width - tw) / 2, ((height - th) / 2).max(0));
            canvas.text(
                (x, y, x + tw + 1, y + th),
                &text,
                font,
                Colour::window_text(),
                false,
            );
            return;
        }
        // Wrapped: measured first below the canvas, where nothing shows.
        let area = |top: i32| (inset, top, width - inset, top + height);
        let tall = canvas.text(area(height + 1), &text, font, Colour::window_text(), true);
        let y = ((height - tall) / 2).max(0);
        canvas.text(area(y), &text, font, Colour::window_text(), true);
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
        w.item(BACK).set_rect(Rect::new(m, fy - s(1), s(52), bh));
        w.item(FORWARD)
            .set_rect(Rect::new(m + s(56), fy - s(1), s(62), bh));
        let labels = self.labels.borrow();
        let pw = (width - (m + s(162)) - bw - s(8) - s(182)).max(s(100));
        if let Some(l) = labels.first() {
            l.set_rect(Rect::new(m + s(126), fy + s(3), s(36), s(16)));
        }
        w.item(PATH).set_rect(Rect::new(m + s(162), fy, pw, fh));
        w.item(GO)
            .set_rect(Rect::new(m + s(162) + pw + s(4), fy - s(1), bw - s(20), bh));
        let px = m + s(162) + pw + bw - s(10);
        if let Some(l) = labels.get(1) {
            l.set_rect(Rect::new(px, fy + s(3), s(44), s(16)));
        }
        w.item(PATTERN).set_rect(Rect::new(
            px + s(44),
            fy,
            (width - px - s(44) - m).max(s(40)),
            fh,
        ));
        let ty = fy + fh + s(8);
        let bottom = height - sh - s(6);
        let tw = s(240);
        w.item(TREE)
            .set_rect(Rect::new(m, ty, tw, (bottom - ty).max(s(60))));
        let lx = m + tw + s(6);
        let lw = (width - lx - m).max(s(100));
        let panel = s(queue::PANEL_H);
        let list_h = if self.queue_shown.get() {
            (bottom - ty - panel - s(6)).max(s(60))
        } else {
            (bottom - ty).max(s(60))
        };
        w.item(LIST).set_rect(Rect::new(lx, ty, lw, list_h));
        // The list's body, inside its edge and below its header.
        let header = s(25);
        w.item(NOTE).set_rect(Rect::new(
            lx + s(2),
            ty + header + s(2),
            (lw - s(4)).max(s(20)),
            (list_h - header - s(4)).max(s(20)),
        ));
        let qy = bottom - panel;
        w.item(QUEUE_TITLE)
            .set_rect(Rect::new(lx, qy + s(6), s(120), s(16)));
        let mut bx = lx + lw;
        for (id, _, _, bwid) in QUEUE_BUTTONS.iter().rev() {
            bx -= s(*bwid);
            w.item(*id).set_rect(Rect::new(bx, qy + s(2), s(*bwid), bh));
            bx -= s(6);
        }
        let ly = qy + bh + s(6);
        w.item(QUEUE_LIST)
            .set_rect(Rect::new(lx, ly, lw, (bottom - ly).max(s(40))));
    }

    /// The list's image for `g`, added the first time.
    fn image(&self, dpi: u32, g: Glyph) -> usize {
        if let Some((_, i)) = self.glyphs.borrow().iter().find(|(x, _)| *x == g) {
            return *i;
        }
        let i = self
            .list_images
            .borrow_mut()
            .as_mut()
            .and_then(|l| l.add(&qsa_glyph::rgba_px(g, scale(16, dpi) as usize)))
            .unwrap_or(0);
        self.glyphs.borrow_mut().push((g, i));
        i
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
                id: PATH | PATTERN,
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
                    BACK => Act::Back,
                    FORWARD => Act::Forward,
                    // Enter: in Show it lists again; elsewhere it goes.
                    GO if qsa_win32::focused() == Some(w.item(PATTERN)) => Act::Refresh,
                    GO => Act::Go,
                    id::CANCEL => return Reply::Handled,
                    id => match QUEUE_BUTTONS.iter().find(|(i, _, _, _)| *i == id) {
                        Some((_, _, q, _)) => Act::Queue(*q),
                        None => match command(id) {
                            Some(a) => a,
                            None => return Reply::Default,
                        },
                    },
                };
                send(a);
                Reply::Handled
            }
            Event::Close => {
                send(Act::Close);
                Reply::Handled
            }
            Event::FilesDropped { paths } => {
                st.dropped.borrow_mut().extend(paths.iter().cloned());
                send(Act::Dropped);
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
            Event::ListCell {
                id,
                row,
                column,
                cell,
            } => {
                let rows = if id == LIST {
                    st.rows.borrow()
                } else if id == QUEUE_LIST {
                    st.queue_rows.borrow()
                } else {
                    return Reply::Default;
                };
                if let Some(c) = rows.get(row).and_then(|r| r.get(column)) {
                    cell.text.clone_from(&c.0);
                }
                if id == LIST && column == 0 {
                    cell.image = st.icons.borrow().get(row).copied();
                }
                Reply::Handled
            }
            Event::ListCellColour {
                id,
                row,
                column,
                colour,
            } => {
                let rows = if id == LIST {
                    st.rows.borrow()
                } else if id == QUEUE_LIST {
                    st.queue_rows.borrow()
                } else {
                    return Reply::Default;
                };
                if let Some(c) = rows.get(row).and_then(|r| r.get(column))
                    && c.1 != Status::Neutral
                {
                    let (r, g, b) = c.1.color().to_rgb();
                    *colour = Some(qsa_win32::metrics::chosen(Colour::rgb(r, g, b)));
                }
                Reply::Handled
            }
            Event::ListColumnClick { id: LIST, column } => {
                send(Act::Sort(column));
                Reply::Handled
            }
            Event::ListActivate { id: LIST, .. } => {
                send(Act::Open);
                Reply::Handled
            }
            Event::ListKey {
                id: LIST,
                key: DELETE_KEY,
            } => {
                send(Act::Delete);
                Reply::Handled
            }
            Event::ContextMenu { source, position } if source == w.item(LIST) => {
                let items: Vec<MenuItem> = CONTEXT
                    .iter()
                    .map(|(t, a)| MenuItem::command(id_of(*a), t))
                    .collect();
                if let Some(a) = Menu::popup(&items).choose(w, position).and_then(command) {
                    send(a);
                }
                Reply::Handled
            }
            Event::Draw { id: NOTE, canvas } => {
                st.paint_note(w, canvas);
                Reply::Handled
            }
            Event::Help => {
                crate::help::show(crate::help::topic::INTEGRATED_FILE_SYSTEM);
                Reply::Handled
            }
            _ => Reply::Default,
        }
    }
}

/// The queue's list, for the queue.
struct NativeQueueList {
    list: Hwnd,
    rows: Rc<RefCell<Vec<Row>>>,
}

impl QueueList for NativeQueueList {
    fn len(&self) -> usize {
        self.rows.borrow().len()
    }

    fn set_rows(&self, rows: Vec<Vec<LCell>>) {
        let r = rows_of(rows);
        let n = r.len();
        *self.rows.borrow_mut() = r;
        let list = ListView::of(self.list);
        list.set_row_count(n);
        list.redraw_visible();
    }

    fn selected_rows(&self) -> Vec<usize> {
        ListView::of(self.list).selected_rows()
    }

    fn select_rows(&self, rows: &[usize]) {
        ListView::of(self.list).select_rows(rows);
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

    fn tree(&self) -> TreeView {
        TreeView::of(self.hwnd().item(TREE))
    }

    fn item(&self, key: &str) -> Option<TreeItem> {
        self.st.items.borrow().get(key).copied()
    }

    fn forget_under(&self, key: &str) {
        let prefix = format!("{key}/");
        let gone: Vec<String> = self
            .st
            .items
            .borrow()
            .keys()
            .filter(|k| k.starts_with(&prefix))
            .cloned()
            .collect();
        let mut items = self.st.items.borrow_mut();
        let mut keys = self.st.keys.borrow_mut();
        for k in gone {
            if let Some(i) = items.remove(&k) {
                keys.remove(&i);
            }
        }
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

    fn set_wait(&self, _on: bool) {}

    fn path(&self) -> String {
        self.hwnd().item(PATH).text()
    }

    fn set_path(&self, text: &str) {
        self.hwnd().item(PATH).set_text(text);
    }

    fn pattern(&self) -> String {
        self.hwnd().item(PATTERN).text()
    }

    fn tree_add(&self, parent: Option<&str>, key: &str, label: &str) {
        let p = match parent {
            Some(p) => match self.item(p) {
                Some(i) => Some(i),
                None => return,
            },
            None => None,
        };
        if let Some(item) = self.tree().add(p, label) {
            self.st.items.borrow_mut().insert(key.to_owned(), item);
            self.st.keys.borrow_mut().insert(item, key.to_owned());
        }
    }

    fn tree_clear_children(&self, key: &str) {
        let Some(item) = self.item(key) else { return };
        self.forget_under(key);
        self.tree().clear_children(item);
    }

    fn tree_close(&self, key: &str) {
        if let Some(item) = self.item(key) {
            self.tree().expand(item, false);
        }
    }

    fn tree_first_child_label(&self, key: &str) -> Option<String> {
        let item = self.item(key)?;
        let first = *self.tree().children(Some(item)).first()?;
        Some(self.tree().text(first))
    }

    fn tree_event(&self) -> Option<(TreeEvent, String)> {
        self.st.events.borrow_mut().pop_front()
    }

    fn set_rows(&self, rows: Vec<Vec<LCell>>, icons: Vec<Glyph>, sort: (usize, bool)) {
        let dpi = self.hwnd().dpi();
        let icons: Vec<usize> = icons.into_iter().map(|g| self.st.image(dpi, g)).collect();
        let r = rows_of(rows);
        let n = r.len();
        *self.st.rows.borrow_mut() = r;
        *self.st.icons.borrow_mut() = icons;
        let list = self.list();
        list.set_row_count(n);
        list.redraw_visible();
        let (c, asc) = sort;
        list.set_sort_arrow(Some((
            c,
            if asc {
                Sort::Ascending
            } else {
                Sort::Descending
            },
        )));
    }

    fn selected_rows(&self) -> Vec<usize> {
        self.list().selected_rows()
    }

    fn select_rows(&self, rows: &[usize]) {
        self.list().select_rows(rows);
    }

    fn len(&self) -> usize {
        self.st.rows.borrow().len()
    }

    fn near_end(&self, n: usize) -> bool {
        let list = self.list();
        let total = self.len();
        if total == 0 {
            return false;
        }
        let row_h = list
            .row_screen_rect(list.top_row())
            .map_or(scale(19, self.hwnd().dpi()), |r| r.height.max(1));
        let shown = (list.hwnd().client_rect().height / row_h).max(1) as usize;
        list.top_row() + shown + n >= total
    }

    fn top_row(&self) -> usize {
        self.list().top_row()
    }

    fn set_top_row(&self, row: usize) {
        if row < self.len() {
            self.list().set_top_row(row);
        }
    }

    fn show_note(&self, text: &str) {
        self.st.rows.borrow_mut().clear();
        self.list().set_row_count(0);
        let note = self.hwnd().item(NOTE);
        note.set_text(text);
        note.set_visible(true);
        note.redraw();
        self.st.note_shown.set(true);
    }

    fn hide_note(&self) {
        self.hwnd().item(NOTE).set_visible(false);
        self.st.note_shown.set(false);
    }

    fn set_nav(&self, back: bool, forward: bool) {
        self.hwnd().item(BACK).set_enabled(back);
        self.hwnd().item(FORWARD).set_enabled(forward);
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

    fn queue_shown(&self) -> bool {
        self.st.queue_shown.get()
    }

    fn show_queue(&self, on: bool) {
        self.st.queue_shown.set(on);
        let w = self.hwnd();
        for id in [QUEUE_TITLE, QUEUE_LIST]
            .into_iter()
            .chain(QUEUE_BUTTONS.iter().map(|(i, _, _, _)| *i))
        {
            w.item(id).set_visible(on);
        }
        let r = w.client_rect();
        self.st.layout(w, r.width, r.height);
    }

    fn take_dropped(&self) -> Vec<PathBuf> {
        std::mem::take(&mut *self.st.dropped.borrow_mut())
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

/// Makes the window for `system`, not shown, and its transfer queue's
/// list; the menus and controls send `tx` their actions.
pub fn build(system: &str, tx: Sender<Act>) -> (Box<dyn View>, Box<dyn QueueList>) {
    let queue_rows = Rc::new(RefCell::new(Vec::new()));
    let st = Rc::new(State {
        tx,
        fonts: RefCell::new(Vec::new()),
        images: RefCell::new(None),
        toolbar: Cell::new(None),
        labels: RefCell::new(Vec::new()),
        status: Cell::new(None),
        rows: RefCell::new(Vec::new()),
        icons: RefCell::new(Vec::new()),
        glyphs: RefCell::new(Vec::new()),
        list_images: RefCell::new(None),
        queue_rows: queue_rows.clone(),
        queue_shown: Cell::new(false),
        note_shown: Cell::new(false),
        dropped: RefCell::new(Vec::new()),
        items: RefCell::new(HashMap::new()),
        keys: RefCell::new(HashMap::new()),
        events: RefCell::new(VecDeque::new()),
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
    .expect("the Integrated File System window can be made");
    let r = hwnd.client_rect();
    st.layout(hwnd, r.width, r.height);
    let list = Box::new(NativeQueueList {
        list: hwnd.item(QUEUE_LIST),
        rows: queue_rows,
    });
    (
        Box::new(NativeView {
            st,
            owner: Native(hwnd),
        }),
        list,
    )
}
