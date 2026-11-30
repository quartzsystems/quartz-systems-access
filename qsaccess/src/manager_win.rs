// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Session Manager on Windows: a window of the common controls with the
//! FLTK window's parts, behind the same [`View`]. Its controls send the
//! same [`Req`]s down the same channel, which [`crate::manager::pump`]
//! reads.
//!
//! - The list takes several rows at once (Ctrl and Shift with a click);
//!   each row has its kind's icon. A click on a header sorts by it, the
//!   arrow showing which way; a double-click starts a session.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use qsa_ui::Owner;
use qsa_ui::chan::Sender;
use qsa_ui::listtable::Cell as LCell;
use qsa_ui::native::Native;
use qsa_ui::statusbar::Status;
use qsa_ui::{Glyph, goldens};
use qsa_win32::controls::{self, Combo};
use qsa_win32::metrics::scale;
use qsa_win32::{
    Align, Colour, Column, Event, Font, Handler, Hwnd, ImageList, ListView, Rect, Reply, Sort,
    Window, WindowOptions, code, id,
};

use crate::manager::{COLUMNS, Filter, Group, H, Req, View, W};

const FILTER: u16 = 100;
const LIST: u16 = 101;
const NEW: u16 = 102;
const START: u16 = 103;
const EDIT: u16 = 104;
const COPY: u16 = 105;
const RENAME: u16 = 106;
const DELETE: u16 = 107;
const ADD_FOLDER: u16 = 108;
const REMOVE_FOLDER: u16 = 109;
const REFRESH: u16 = 110;
const STATUS: u16 = 111;
/// Close is the default button; Escape closes too.
const CLOSE: u16 = id::OK;

/// The buttons down the side: each with the space after it.
const BUTTONS: [(u16, &str, i32); 9] = [
    (NEW, "&New...", 6),
    (START, "&Start", 6),
    (EDIT, "&Edit...", 6),
    (COPY, "&Copy", 6),
    (RENAME, "Re&name...", 6),
    (DELETE, "&Delete", 18),
    (ADD_FOLDER, "&Add Folder...", 6),
    (REMOVE_FOLDER, "Re&move Folder", 18),
    (REFRESH, "Re&fresh", 6),
];

/// A row as the list shows it: each cell's text and status, and the row's
/// image.
type Row = (Vec<(String, Status)>, Option<usize>);

struct State {
    tx: Sender<Req>,
    font: RefCell<Option<Font>>,
    images: RefCell<Option<ImageList>>,
    /// The rows as the list shows them: each cell's text and status, and
    /// the row's image.
    rows: RefCell<Vec<Row>>,
    status: Cell<Status>,
    label: Cell<Option<Hwnd>>,
}

impl State {
    fn create(&self, w: Hwnd) {
        self.label.set(Some(controls::label(w, "S&how:")));
        let filter = Combo::drop_list(w, FILTER);
        for (_, name) in Filter::CHOICES {
            filter.add(name);
        }
        filter.select(Some(0));
        let list = ListView::create_multi(w, LIST);
        let dpi = w.dpi();
        list.set_columns(
            &COLUMNS
                .iter()
                .map(|(t, px)| Column::new(t, scale(*px, dpi), Align::Left))
                .collect::<Vec<_>>(),
        );
        let mut images = ImageList::new(scale(16, dpi));
        for g in [Glyph::Terminal, Glyph::Printer] {
            images.add(&qsa_glyph::rgba_px(g, scale(16, dpi) as usize));
        }
        list.set_images(&images);
        *self.images.borrow_mut() = Some(images);
        for (id, text, _) in BUTTONS {
            controls::button(w, id, text, false);
        }
        controls::status_text(w, STATUS, "");
        controls::button(w, CLOSE, "Close", true);
        let font = Font::message(dpi);
        w.set_font_all(&font);
        *self.font.borrow_mut() = Some(font);
    }

    fn layout(&self, w: Hwnd, width: i32, height: i32) {
        let s = |v: i32| scale(v, w.dpi());
        let (m, fh, bw, bh) = (s(10), s(21), s(89), s(23));
        if let Some(l) = self.label.get() {
            l.set_rect(Rect::new(m, m + s(3), s(44), s(16)));
        }
        w.item(FILTER)
            .set_rect(Rect::new(m + s(44), m, s(170), s(200)));
        let top = m + fh + s(6);
        let bx = width - m - bw;
        let lw = bx - m - m;
        let bottom = height - m - bh;
        w.item(LIST)
            .set_rect(Rect::new(m, top, lw, (bottom - s(8) - top).max(s(40))));
        let mut y = m;
        for (id, _, gap) in BUTTONS {
            w.item(id).set_rect(Rect::new(bx, y, bw, bh));
            y += bh + s(gap);
        }
        w.item(STATUS)
            .set_rect(Rect::new(m, bottom + s(4), lw, s(16)));
        w.item(CLOSE).set_rect(Rect::new(bx, bottom, bw, bh));
    }
}

struct Handle(Rc<State>);

impl Handler for Handle {
    fn event(&self, w: Hwnd, event: Event<'_>) -> Reply {
        let st = &self.0;
        let send = |r: Req| st.tx.send(r);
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
                *size = (scale(560, w.dpi()), scale(320, w.dpi()));
                Reply::Handled
            }
            Event::Command {
                id: FILTER,
                code: code::COMBO_SELECTION,
            } => {
                send(Req::Filter);
                Reply::Handled
            }
            Event::Command {
                id,
                code: code::CLICKED,
            } => {
                let r = match id {
                    NEW => Req::New,
                    START => Req::Start,
                    EDIT => Req::Edit,
                    COPY => Req::Copy,
                    RENAME => Req::Rename,
                    DELETE => Req::Delete,
                    ADD_FOLDER => Req::AddFolder,
                    REMOVE_FOLDER => Req::RemoveFolder,
                    REFRESH => Req::Refresh,
                    CLOSE | id::CANCEL => Req::Close,
                    _ => return Reply::Default,
                };
                send(r);
                Reply::Handled
            }
            Event::Close => {
                send(Req::Close);
                Reply::Handled
            }
            Event::ListCell {
                id: LIST,
                row,
                column,
                cell,
            } => {
                if let Some((cells, image)) = st.rows.borrow().get(row) {
                    if let Some(c) = cells.get(column) {
                        cell.text.clone_from(&c.0);
                    }
                    if column == 0 {
                        cell.image = *image;
                    }
                }
                Reply::Handled
            }
            Event::ListCellColour {
                id: LIST,
                row,
                column,
                colour,
            } => {
                let bad = st
                    .rows
                    .borrow()
                    .get(row)
                    .and_then(|r| r.0.get(column))
                    .is_some_and(|c| c.1 == Status::Error);
                if bad {
                    let (r, g, b) = Status::Error.color().to_rgb();
                    *colour = Some(qsa_win32::metrics::chosen(Colour::rgb(r, g, b)));
                }
                Reply::Handled
            }
            Event::ListSelection { id: LIST } => {
                send(Req::Selected);
                Reply::Handled
            }
            Event::ListActivate { id: LIST, .. } => {
                send(Req::Start);
                Reply::Handled
            }
            Event::ListColumnClick { id: LIST, column } => {
                send(Req::Sort(column));
                Reply::Handled
            }
            Event::StaticColour { id: STATUS, colour } if st.status.get() != Status::Neutral => {
                let (r, g, b) = st.status.get().color().to_rgb();
                *colour = Some(Colour::rgb(r, g, b));
                Reply::Handled
            }
            Event::Help => {
                crate::help::show(crate::help::topic::SESSION_MANAGER);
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
        let w = self.hwnd();
        let r = w.screen_rect();
        let (x, y) = match qsa_ui::native::owner(parent) {
            Some(o) => {
                let o = o.screen_rect();
                (
                    o.x + (o.width - r.width) / 2,
                    o.y + (o.height - r.height) / 2,
                )
            }
            None => {
                let (sx, sy, sw, sh) = qsa_ui::propdialog::work_area();
                let f = f64::from(fltk::app::screen_scale(0));
                let p = |v: i32| (f64::from(v) * f).round() as i32;
                (
                    p(sx) + (p(sw) - r.width) / 2,
                    p(sy) + (p(sh) - r.height) / 2,
                )
            }
        };
        w.set_rect(Rect::new(x.max(0), y.max(0), r.width, r.height));
    }

    fn set_rows(
        &self,
        rows: Vec<Vec<LCell>>,
        icons: Vec<Option<Glyph>>,
        sort: (usize, bool),
        picks: &[usize],
    ) {
        let r: Vec<Row> = rows
            .into_iter()
            .zip(icons)
            .map(|(cells, icon)| {
                let image = icon.map(|g| usize::from(g == Glyph::Printer));
                (
                    cells.into_iter().map(|c| (c.text, c.status)).collect(),
                    image,
                )
            })
            .collect();
        let n = r.len();
        *self.st.rows.borrow_mut() = r;
        let list = ListView::of(self.hwnd().item(LIST));
        list.set_row_count(n);
        list.set_sort_arrow(Some((
            sort.0,
            if sort.1 {
                Sort::Ascending
            } else {
                Sort::Descending
            },
        )));
        list.select_rows(picks);
        list.redraw_visible();
    }

    fn selected_rows(&self) -> Vec<usize> {
        ListView::of(self.hwnd().item(LIST)).selected_rows()
    }

    fn filter(&self) -> usize {
        Combo::of(self.hwnd().item(FILTER)).selected().unwrap_or(0)
    }

    fn set_status(&self, text: &str, status: Status) {
        self.st.status.set(status);
        self.hwnd().item(STATUS).set_text(text);
    }

    fn set_enabled(&self, group: Group, on: bool) {
        let ids: &[u16] = match group {
            Group::Any => &[START, COPY, DELETE],
            Group::One => &[EDIT, RENAME],
            Group::Folder => &[REMOVE_FOLDER],
        };
        for id in ids {
            self.hwnd().item(*id).set_enabled(on);
        }
    }

    fn view(&self) -> goldens::View {
        let w = self.hwnd();
        goldens::View::image(move || {
            w.set_visible(true);
            for _ in 0..10 {
                let _ = fltk::app::wait_for(0.03);
            }
            let picture = qsa_win32::capture(w);
            w.set_visible(false);
            picture
                .map(|p| qsa_ui::native::to_rgb(&p))
                .unwrap_or(qsa_ui::snapshot::Rgb {
                    w: 1,
                    h: 1,
                    px: vec![0, 0, 0],
                })
        })
    }
}

impl Drop for NativeView {
    fn drop(&mut self) {
        self.hwnd().destroy();
    }
}

/// Makes the window, not shown; its controls send `tx` their requests.
pub fn build(tx: Sender<Req>) -> Box<dyn View> {
    let st = Rc::new(State {
        tx,
        font: RefCell::new(None),
        images: RefCell::new(None),
        rows: RefCell::new(Vec::new()),
        status: Cell::new(Status::Neutral),
        label: Cell::new(None),
    });
    let dpi = qsa_win32::metrics::system_dpi();
    let hwnd = Window::create(
        WindowOptions {
            title: "Session Manager",
            size: Some((scale(W, dpi), scale(H, dpi))),
            menu: None,
            owner: None,
            dialog_keys: true,
        },
        Rc::new(Handle(st.clone())),
    )
    .expect("the Session Manager window can be made");
    let r = hwnd.client_rect();
    st.layout(hwnd, r.width, r.height);
    Box::new(NativeView {
        st,
        owner: Native(hwnd),
    })
}
