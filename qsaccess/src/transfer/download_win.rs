// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Data Transfer from the system on Windows: a window of the common
//! controls with the FLTK window's tabs and fields, behind the same
//! [`View`]. Run is the default button; Escape is Close.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use qsa_transfer::Format;
use qsa_ui::Owner;
use qsa_ui::chan::Sender;
use qsa_ui::listtable::Cell as LCell;
use qsa_ui::native::Native;
use qsa_ui::statusbar::Status;
use qsa_win32::controls::{self, Combo, Tabs};
use qsa_win32::metrics::scale;
use qsa_win32::{
    Align, Colour, Column, Event, Font, Handler, Hwnd, ListView, Rect, Reply, Window,
    WindowOptions, code, id,
};

use super::download::{Act, F, H, View, W};

const TABS: u16 = 100;
const FROM_TABLE: u16 = 101;
const SCHEMA: u16 = 102;
const TABLE: u16 = 103;
const BROWSE: u16 = 104;
const WHERE: u16 = 105;
const FROM_QUERY: u16 = 106;
const QUERY: u16 = 107;
const CHECK: u16 = 108;
const GET_COLUMNS: u16 = 110;
const AVAILABLE: u16 = 111;
const ADD: u16 = 112;
const REMOVE: u16 = 113;
const UP: u16 = 114;
const DOWN: u16 = 115;
const CHOSEN: u16 = 116;
const LIMIT: u16 = 117;
const FORMAT: u16 = 120;
const DELIMITER: u16 = 121;
const QUOTE: u16 = 122;
const ENCODING: u16 = 123;
const SHEET: u16 = 124;
const WIDTHS: u16 = 125;
const WIDTH: u16 = 126;
const SET_WIDTH: u16 = 127;
const HEADER: u16 = 128;
const DATES: u16 = 129;
const POINT: u16 = 130;
const FILE: u16 = 131;
const BROWSE_FILE: u16 = 132;
const EXISTING: u16 = 133;
const OPEN_REQUEST: u16 = 140;
const SAVE_REQUEST: u16 = 141;
const STATUS: u16 = 142;
const RUN: u16 = id::OK;
const CLOSE: u16 = id::CANCEL;

/// The face of the query, as Run Command's.
const MONO_FACE: &str = "Cascadia Mono";

/// A control's id for a field; 0 for a group.
fn id_of(f: F) -> u16 {
    match f {
        F::FromTable => FROM_TABLE,
        F::FromQuery => FROM_QUERY,
        F::Schema => SCHEMA,
        F::Table => TABLE,
        F::Where => WHERE,
        F::Query => QUERY,
        F::Available => AVAILABLE,
        F::Chosen => CHOSEN,
        F::Limit => LIMIT,
        F::Format => FORMAT,
        F::Delimiter => DELIMITER,
        F::Quote => QUOTE,
        F::Header => HEADER,
        F::Encoding => ENCODING,
        F::Sheet => SHEET,
        F::Widths => WIDTHS,
        F::Width => WIDTH,
        F::Dates => DATES,
        F::Point => POINT,
        F::File => FILE,
        F::Existing => EXISTING,
        F::TextGroup | F::SheetGroup | F::FixedGroup => 0,
    }
}

/// Where each control is: its page (0, 1 or 2; none for the window's
/// own), its group on the Output page if any, and its rectangle in pixels
/// at 96 DPI from the page's top left.
struct Place {
    hwnd: Hwnd,
    page: Option<usize>,
    group: Option<F>,
    rect: (i32, i32, i32, i32),
}

struct State {
    tx: Sender<Act>,
    fonts: RefCell<Vec<Font>>,
    places: RefCell<Vec<Place>>,
    rows: RefCell<HashMap<u16, Vec<Vec<String>>>>,
    groups: RefCell<Vec<(F, bool)>>,
    page: Cell<usize>,
    status: Cell<Status>,
}

impl State {
    fn place(&self, hwnd: Hwnd, page: Option<usize>, group: Option<F>, rect: (i32, i32, i32, i32)) {
        self.places.borrow_mut().push(Place {
            hwnd,
            page,
            group,
            rect,
        });
    }

    fn create(&self, w: Hwnd) {
        let dpi = w.dpi();
        let tabs = Tabs::create(w, TABS);
        for t in ["Source", "Columns", "Output"] {
            tabs.add(t);
        }
        tabs.select(0);
        let (fh, bw, bh) = (21, 75, 23);
        let label = |t: &str| controls::label(w, t);
        // Source.
        let p = Some(0);
        self.place(
            controls::radio_button(w, FROM_TABLE, "A &table", true),
            p,
            None,
            (0, 0, 120, fh),
        );
        let lx = 20;
        self.place(label("&Schema:"), p, None, (lx, 31, 60, 16));
        self.place(
            controls::edit(w, SCHEMA, false),
            p,
            None,
            (lx + 64, 28, 140, fh),
        );
        self.place(label("Ta&ble:"), p, None, (lx + 214, 31, 44, 16));
        self.place(
            controls::edit(w, TABLE, false),
            p,
            None,
            (lx + 258, 28, 160, fh),
        );
        self.place(
            controls::button(w, BROWSE, "B&rowse...", false),
            p,
            None,
            (lx + 426, 27, bw, bh),
        );
        self.place(label("&Where:"), p, None, (lx, 59, 60, 16));
        self.place(
            controls::edit(w, WHERE, false),
            p,
            None,
            (lx + 64, 56, -1, fh),
        );
        self.place(
            controls::radio_button(w, FROM_QUERY, "An S&QL query", false),
            p,
            None,
            (0, 92, 160, fh),
        );
        self.place(
            controls::multiline_edit(w, QUERY, 32_000),
            p,
            None,
            (lx, 118, -1, -(bh + 8)),
        );
        self.place(
            controls::button(w, CHECK, "C&heck", false),
            p,
            None,
            (lx, -bh, bw, bh),
        );
        // Columns.
        let p = Some(1);
        self.place(
            controls::button(w, GET_COLUMNS, "&Get Columns", false),
            p,
            None,
            (0, 0, bw + 30, bh),
        );
        self.place(
            ListView::create_multi(w, AVAILABLE).hwnd(),
            p,
            None,
            (0, 0, 0, 0),
        );
        for (id, t) in [
            (ADD, "&Add >"),
            (REMOVE, "< Re&move"),
            (UP, "&Up"),
            (DOWN, "&Down"),
        ] {
            self.place(controls::button(w, id, t, false), p, None, (0, 0, 0, 0));
        }
        self.place(ListView::create(w, CHOSEN).hwnd(), p, None, (0, 0, 0, 0));
        self.place(label("Row &limit:"), p, None, (0, -fh + 3, 70, 16));
        self.place(controls::edit(w, LIMIT, false), p, None, (72, -fh, 90, fh));
        self.place(
            controls::status_text(w, 0, "None chosen writes every column."),
            p,
            None,
            (170, -fh + 3, 300, 16),
        );
        // Output.
        let p = Some(2);
        let lw = 96;
        let row = |i: i32| i * (fh + 8);
        self.place(label("&Format:"), p, None, (0, row(0) + 3, lw, 16));
        let format = Combo::drop_list(w, FORMAT);
        for f in Format::ALL {
            format.add(f.label());
        }
        format.select(Some(0));
        self.place(format.hwnd(), p, None, (lw, row(0), 230, 200));
        let gy = row(1);
        let g = Some(F::TextGroup);
        self.place(label("&Delimiter:"), p, g, (0, gy + 3, lw, 16));
        self.place(controls::edit(w, DELIMITER, false), p, g, (lw, gy, 40, fh));
        self.place(label("&Quote:"), p, g, (lw + 60, gy + 3, 50, 16));
        self.place(
            controls::edit(w, QUOTE, false),
            p,
            g,
            (lw + 110, gy, 40, fh),
        );
        self.place(label("&Encoding:"), p, g, (0, gy + fh + 11, lw, 16));
        let encoding = Combo::drop_list(w, ENCODING);
        encoding.add("UTF-8");
        encoding.add("UTF-8 with BOM");
        encoding.select(Some(0));
        self.place(encoding.hwnd(), p, g, (lw, gy + fh + 8, 160, 200));
        let g = Some(F::SheetGroup);
        self.place(label("S&heet name:"), p, g, (0, gy + 3, lw, 16));
        self.place(controls::edit(w, SHEET, false), p, g, (lw, gy, 200, fh));
        let g = Some(F::FixedGroup);
        let gh = 3 * (fh + 8);
        self.place(label("Widths:"), p, g, (0, gy + 3, lw, 16));
        self.place(
            ListView::create(w, WIDTHS).hwnd(),
            p,
            g,
            // The header and three rows, as FLTK's shows, to the row below.
            (lw, gy, 260, gh),
        );
        self.place(
            controls::edit(w, WIDTH, false),
            p,
            g,
            (lw + 270, gy, 60, fh),
        );
        self.place(
            controls::button(w, SET_WIDTH, "S&et", false),
            p,
            g,
            (lw + 336, gy - 1, bw, bh),
        );
        self.place(
            controls::check_box(w, HEADER, "&Column names in the first row"),
            p,
            None,
            (lw, row(4), 220, fh),
        );
        self.place(label("Da&tes:"), p, None, (0, row(5) + 3, lw, 16));
        let dates = Combo::drop_list(w, DATES);
        dates.add("ISO 8601");
        dates.add("The job's date format");
        dates.select(Some(0));
        self.place(dates.hwnd(), p, None, (lw, row(5), 200, 200));
        self.place(
            label("Decimal &point:"),
            p,
            None,
            (lw + 214, row(5) + 3, 90, 16),
        );
        let point = Combo::drop_list(w, POINT);
        point.add("Period (.)");
        point.add("Comma (,)");
        point.select(Some(0));
        self.place(point.hwnd(), p, None, (lw + 304, row(5), 90, 200));
        self.place(label("F&ile:"), p, None, (0, row(6) + 3, lw, 16));
        self.place(
            controls::edit(w, FILE, false),
            p,
            None,
            (lw, row(6), -(bw + 8), fh),
        );
        self.place(
            controls::button(w, BROWSE_FILE, "Br&owse...", false),
            p,
            None,
            (-bw, row(6) - 1, bw, bh),
        );
        self.place(label("If it is the&re:"), p, None, (0, row(7) + 3, lw, 16));
        let existing = Combo::drop_list(w, EXISTING);
        for t in ["Replace it", "Ask", "Append to it"] {
            existing.add(t);
        }
        existing.select(Some(1));
        self.place(existing.hwnd(), p, None, (lw, row(7), 160, 200));
        // The window's own.
        controls::button(w, OPEN_REQUEST, "Open Re&quest...", false);
        controls::button(w, SAVE_REQUEST, "Sa&ve Request...", false);
        controls::status_text(w, STATUS, "");
        controls::button(w, RUN, "R&un", true);
        controls::button(w, CLOSE, "Close", false);
        controls::set_checked(w.item(HEADER), true);
        controls::set_checked(w.item(FROM_TABLE), true);
        w.item(DELIMITER).set_text(",");
        w.item(QUOTE).set_text("\"");
        for (list, cols) in [
            (AVAILABLE, [("Available", 120), ("Type", 110)]),
            (CHOSEN, [("Columns to write", 120), ("Type", 110)]),
            (WIDTHS, [("Column", 140), ("Width", 70)]),
        ] {
            ListView::of(w.item(list)).set_columns(
                &cols
                    .iter()
                    .map(|(t, px)| Column::new(t, scale(*px, dpi), Align::Left))
                    .collect::<Vec<_>>(),
            );
        }
        let font = Font::message(dpi);
        w.set_font_all(&font);
        let mono = Font::with_face(dpi, MONO_FACE);
        w.item(QUERY).set_font(&mono);
        *self.fonts.borrow_mut() = vec![font, mono];
        *self.groups.borrow_mut() = vec![
            (F::TextGroup, true),
            (F::SheetGroup, false),
            (F::FixedGroup, false),
        ];
        self.show_page(0);

        Tabs::of(w.item(TABS)).send_to_back();
    }

    /// Shows the controls of page `page` (and of the groups shown), hides
    /// the rest.
    fn show_page(&self, page: usize) {
        self.page.set(page);
        let groups = self.groups.borrow();
        for p in self.places.borrow().iter() {
            let group_on = p
                .group
                .is_none_or(|g| groups.iter().any(|(x, on)| *x == g && *on));
            p.hwnd.set_visible(p.page == Some(page) && group_on);
        }
    }

    fn layout(&self, w: Hwnd, width: i32, height: i32) {
        let s = |v: i32| scale(v, w.dpi());
        let (m, bw, bh) = (s(10), s(75), s(23));
        let tabs = Tabs::of(w.item(TABS));
        let area = Rect::new(m, m, width - 2 * m, height - 3 * m - bh - s(24));
        tabs.hwnd().set_rect(area);
        let page = tabs.page_rect(area);
        // A margin inside the page.
        let page = Rect::new(
            page.x + s(6),
            page.y + s(6),
            page.width - 2 * s(6),
            page.height - 2 * s(6),
        );
        // Negative sizes and places count from the page's right or bottom.
        let fit = |v: i32, from: i32, size: i32| {
            if v < 0 {
                from + size + s(v)
            } else {
                from + s(v)
            }
        };
        let extent = |at: i32, v: i32, size: i32, from: i32| {
            if v <= 0 {
                (from + size + s(v)) - at
            } else {
                s(v)
            }
        };
        for p in self.places.borrow().iter() {
            let (x, y, pw, ph) = p.rect;
            if (x, y, pw, ph) == (0, 0, 0, 0) {
                continue;
            }
            let ax = fit(x, page.x, page.width);
            let ay = fit(y, page.y, page.height);
            p.hwnd.set_rect(Rect::new(
                ax,
                ay,
                extent(ax, pw, page.width, page.x),
                extent(ay, ph, page.height, page.y),
            ));
        }
        // The Columns page: two lists with buttons between them.
        let lw = (page.width - bw - s(20)) / 2;
        let ly = page.y + bh + s(6);
        let lh = page.height - (ly - page.y) - s(21) - s(10);
        w.item(AVAILABLE).set_rect(Rect::new(page.x, ly, lw, lh));
        let bx = page.x + lw + s(10);
        for (i, id) in [ADD, REMOVE, UP, DOWN].into_iter().enumerate() {
            w.item(id)
                .set_rect(Rect::new(bx, ly + s(20) + i as i32 * (bh + s(6)), bw, bh));
        }
        w.item(CHOSEN)
            .set_rect(Rect::new(bx + bw + s(10), ly, lw, lh));
        let by = height - m - bh;
        w.item(OPEN_REQUEST)
            .set_rect(Rect::new(m, by, bw + s(34), bh));
        w.item(SAVE_REQUEST)
            .set_rect(Rect::new(m + bw + s(40), by, bw + s(34), bh));
        w.item(STATUS)
            .set_rect(Rect::new(m, by - s(24), width - 2 * m, s(16)));
        w.item(RUN)
            .set_rect(Rect::new(width - m - 2 * bw - s(6), by, bw, bh));
        w.item(CLOSE)
            .set_rect(Rect::new(width - m - bw, by, bw, bh));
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
            Event::StaticBackground { control, window } => {
                *window = st.places.borrow().iter().any(|p| p.hwnd == control);
                Reply::Handled
            }
            Event::TabChanged { id: TABS } => {
                st.show_page(Tabs::of(w.item(TABS)).selected().unwrap_or(0));
                Reply::Handled
            }
            Event::Command {
                id: FORMAT,
                code: code::COMBO_SELECTION,
            } => {
                send(Act::Format);
                Reply::Handled
            }
            Event::Command {
                id,
                code: code::CLICKED,
            } => {
                let a = match id {
                    FROM_TABLE | FROM_QUERY => Act::SourceKind,
                    BROWSE => Act::Browse,
                    CHECK => Act::Check,
                    GET_COLUMNS => Act::Columns,
                    ADD => Act::Add,
                    REMOVE => Act::Remove,
                    UP => Act::Up,
                    DOWN => Act::Down,
                    SET_WIDTH => Act::SetWidth,
                    BROWSE_FILE => Act::BrowseFile,
                    OPEN_REQUEST => Act::OpenRequest,
                    SAVE_REQUEST => Act::SaveRequest,
                    RUN => Act::Run,
                    CLOSE => Act::Close,
                    _ => return Reply::Default,
                };
                send(a);
                Reply::Handled
            }
            Event::Close => {
                send(Act::Close);
                Reply::Handled
            }
            Event::ListCell {
                id,
                row,
                column,
                cell,
            } => {
                if let Some(c) = st
                    .rows
                    .borrow()
                    .get(&id)
                    .and_then(|r| r.get(row))
                    .and_then(|r| r.get(column))
                {
                    cell.text.clone_from(c);
                }
                Reply::Handled
            }
            Event::ListSelection { id: WIDTHS } => {
                send(Act::WidthSelected);
                Reply::Handled
            }
            Event::StaticColour { id: STATUS, colour } if st.status.get() != Status::Neutral => {
                let (r, g, b) = st.status.get().color().to_rgb();
                *colour = Some(Colour::rgb(r, g, b));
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

struct NativeView {
    st: Rc<State>,
    owner: Native,
}

impl NativeView {
    fn hwnd(&self) -> Hwnd {
        self.owner.0
    }

    fn item(&self, f: F) -> Hwnd {
        self.hwnd().item(id_of(f))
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

    fn text(&self, f: F) -> String {
        let t = self.item(f).text();
        if f == F::Query {
            t.replace("\r\n", "\n")
        } else {
            t
        }
    }

    fn set_text(&self, f: F, text: &str) {
        if f == F::Query {
            let t = text.replace("\r\n", "\n").replace('\n', "\r\n");
            self.item(f).set_text(&t);
        } else {
            self.item(f).set_text(text);
        }
    }

    fn index(&self, f: F) -> usize {
        Combo::of(self.item(f)).selected().unwrap_or(0)
    }

    fn set_index(&self, f: F, at: usize) {
        Combo::of(self.item(f)).select(Some(at));
    }

    fn on(&self, f: F) -> bool {
        controls::checked(self.item(f))
    }

    fn set_on(&self, f: F, on: bool) {
        controls::set_checked(self.item(f), on);
    }

    fn set_enabled(&self, f: F, on: bool) {
        self.item(f).set_enabled(on);
    }

    fn set_shown(&self, f: F, on: bool) {
        for g in self.st.groups.borrow_mut().iter_mut() {
            if g.0 == f {
                g.1 = on;
            }
        }
        self.st.show_page(self.st.page.get());
    }

    fn set_rows(&self, f: F, rows: Vec<Vec<LCell>>) {
        let id = id_of(f);
        let r: Vec<Vec<String>> = rows
            .into_iter()
            .map(|cells| cells.into_iter().map(|c| c.text).collect())
            .collect();
        let n = r.len();
        self.st.rows.borrow_mut().insert(id, r);
        let list = ListView::of(self.item(f));
        list.set_row_count(n);
        list.redraw_visible();
    }

    fn selected_rows(&self, f: F) -> Vec<usize> {
        ListView::of(self.item(f)).selected_rows()
    }

    fn select(&self, f: F, row: Option<usize>) {
        ListView::of(self.item(f)).select(row);
    }

    fn row(&self, f: F, row: usize) -> Option<Vec<String>> {
        self.st
            .rows
            .borrow()
            .get(&id_of(f))
            .and_then(|r| r.get(row))
            .cloned()
    }

    fn set_status(&self, text: &str, status: Status) {
        self.st.status.set(status);
        self.hwnd().item(STATUS).set_text(text);
    }

    fn select_tab(&self, tab: usize) {
        Tabs::of(self.hwnd().item(TABS)).select(tab);
        self.st.show_page(tab);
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
/// actions.
pub fn build(system: &str, tx: Sender<Act>) -> Box<dyn View> {
    let st = Rc::new(State {
        tx,
        fonts: RefCell::new(Vec::new()),
        places: RefCell::new(Vec::new()),
        rows: RefCell::new(HashMap::new()),
        groups: RefCell::new(Vec::new()),
        page: Cell::new(0),
        status: Cell::new(Status::Neutral),
    });
    let dpi = qsa_win32::metrics::system_dpi();
    let hwnd = Window::create(
        WindowOptions {
            title: &crate::qap::window_title("Data Transfer from System", system, None),
            size: Some((scale(W, dpi), scale(H, dpi))),
            menu: None,
            owner: None,
            dialog_keys: true,
        },
        Rc::new(Handle(st.clone())),
    )
    .expect("the Data Transfer window can be made");
    let r = hwnd.client_rect();
    st.layout(hwnd, r.width, r.height);
    Box::new(NativeView {
        st,
        owner: Native(hwnd),
    })
}
