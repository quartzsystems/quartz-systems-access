// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Data Transfer to the system on Windows: a window of the common controls
//! with the FLTK window's tabs and fields, behind the same [`View`]. Run is
//! the default button; Escape is Close.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use qsa_transfer::{Encoding, Format};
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

use super::upload::{Act, F, H, MAPPING_COLUMNS, View, W};

const TABS: u16 = 100;
const FILE: u16 = 101;
const BROWSE_FILE: u16 = 102;
const FORMAT: u16 = 103;
const SHEET: u16 = 104;
const ENCODING: u16 = 105;
const DELIMITER: u16 = 106;
const QUOTE: u16 = 107;
const HEADER: u16 = 108;
const PREVIEW_BUTTON: u16 = 109;
const PREVIEW: u16 = 110;
const SCHEMA: u16 = 111;
const TABLE: u16 = 112;
const BROWSE: u16 = 113;
const APPEND: u16 = 114;
const REPLACE: u16 = 115;
const GET_COLUMNS: u16 = 116;
const BY_NAME: u16 = 117;
const BY_POSITION: u16 = 118;
const MAPPING: u16 = 119;
const SOURCE: u16 = 120;
const SET: u16 = 121;
const ONCE: u16 = 122;
const EVERY: u16 = 123;
const BATCHES: u16 = 124;
const WITHOUT: u16 = 125;
const RESUME: u16 = 126;
const DATES: u16 = 127;
const POINT: u16 = 128;
const BITS: u16 = 129;
const OPEN_REQUEST: u16 = 140;
const SAVE_REQUEST: u16 = 141;
const STATUS: u16 = 142;
const RUN: u16 = id::OK;
const CLOSE: u16 = id::CANCEL;

/// A control's id for a field.
fn id_of(f: F) -> u16 {
    match f {
        F::File => FILE,
        F::Format => FORMAT,
        F::Encoding => ENCODING,
        F::Delimiter => DELIMITER,
        F::Quote => QUOTE,
        F::Header => HEADER,
        F::Sheet => SHEET,
        F::Preview => PREVIEW,
        F::Schema => SCHEMA,
        F::Table => TABLE,
        F::Append => APPEND,
        F::Replace => REPLACE,
        F::Mapping => MAPPING,
        F::Source => SOURCE,
        F::Once => ONCE,
        F::Every => EVERY,
        F::Batches => BATCHES,
        F::Without => WITHOUT,
        F::Resume => RESUME,
        F::Dates => DATES,
        F::Point => POINT,
        F::Bits => BITS,
    }
}

/// A control's page, and its rectangle in pixels at 96 DPI from the
/// page's top left; a negative place or size counts from the page's right
/// or bottom.
struct Place {
    hwnd: Hwnd,
    page: usize,
    rect: (i32, i32, i32, i32),
}

/// A row as a list shows it: each cell's text and status.
type Row = Vec<(String, Status)>;

struct State {
    tx: Sender<Act>,
    fonts: RefCell<Vec<Font>>,
    places: RefCell<Vec<Place>>,
    rows: RefCell<HashMap<u16, Vec<Row>>>,
    status: Cell<Status>,
}

impl State {
    fn place(&self, hwnd: Hwnd, page: usize, rect: (i32, i32, i32, i32)) {
        self.places.borrow_mut().push(Place { hwnd, page, rect });
    }

    fn combo(&self, w: Hwnd, id: u16, entries: &[&str], page: usize, rect: (i32, i32, i32, i32)) {
        let c = Combo::drop_list(w, id);
        for e in entries {
            c.add(e);
        }
        c.select(Some(0));
        self.place(c.hwnd(), page, rect);
    }

    fn create(&self, w: Hwnd) {
        let dpi = w.dpi();
        let tabs = Tabs::create(w, TABS);
        for t in ["Input", "Target", "Mapping", "Commit"] {
            tabs.add(t);
        }
        tabs.select(0);
        let (fh, bw, bh) = (21, 75, 23);
        let label = |t: &str| controls::label(w, t);
        // Input.
        let lw = 80;
        self.place(label("&File:"), 0, (0, 3, lw, 16));
        self.place(controls::edit(w, FILE, false), 0, (lw, 0, -(bw + 8), fh));
        self.place(
            controls::button(w, BROWSE_FILE, "B&rowse...", false),
            0,
            (-bw, -1_000, bw, bh),
        );
        let y2 = fh + 8;
        self.place(label("F&ormat:"), 0, (0, y2 + 3, lw, 16));
        let formats: Vec<&str> = Format::ALL.iter().map(|f| f.label()).collect();
        self.combo(w, FORMAT, &formats, 0, (lw, y2, 220, 200));
        self.place(label("S&heet:"), 0, (lw + 236, y2 + 3, 60, 16));
        self.combo(w, SHEET, &[], 0, (lw + 296, y2, 160, 200));
        let y3 = y2 + fh + 8;
        self.place(label("&Encoding:"), 0, (0, y3 + 3, lw, 16));
        let encodings: Vec<&str> = Encoding::READ.iter().map(|e| e.label()).collect();
        self.combo(w, ENCODING, &encodings, 0, (lw, y3, 140, 200));
        self.place(label("&Delimiter:"), 0, (lw + 156, y3 + 3, 64, 16));
        self.place(
            controls::edit(w, DELIMITER, false),
            0,
            (lw + 220, y3, 36, fh),
        );
        self.place(label("&Quote:"), 0, (lw + 270, y3 + 3, 44, 16));
        self.place(controls::edit(w, QUOTE, false), 0, (lw + 314, y3, 36, fh));
        let y4 = y3 + fh + 8;
        self.place(
            controls::check_box(w, HEADER, "&Column names in the first row"),
            0,
            (lw, y4, 240, fh),
        );
        self.place(
            controls::button(w, PREVIEW_BUTTON, "&Preview", false),
            0,
            (-bw, y4 - 1, bw, bh),
        );
        self.place(
            ListView::create(w, PREVIEW).hwnd(),
            0,
            (0, y4 + fh + 10, -1, -1),
        );
        // Target.
        self.place(label("&Schema:"), 1, (0, 3, lw, 16));
        self.place(controls::edit(w, SCHEMA, false), 1, (lw, 0, 150, fh));
        self.place(label("&Table:"), 1, (lw + 166, 3, 50, 16));
        self.place(controls::edit(w, TABLE, false), 1, (lw + 216, 0, 170, fh));
        self.place(
            controls::button(w, BROWSE, "Bro&wse...", false),
            1,
            (lw + 396, -1_000, bw, bh),
        );
        let y2 = fh + 16;
        self.place(
            controls::radio_button(w, APPEND, "&Append the rows to the table", true),
            1,
            (lw, y2, 300, fh),
        );
        self.place(
            controls::radio_button(
                w,
                REPLACE,
                "Re&place the table's rows (DELETE, then insert)",
                false,
            ),
            1,
            (lw, y2 + fh + 6, 420, fh),
        );
        let note = controls::wrapped_text(w, 0);
        note.set_text(
            "Under commitment control the DELETE is undone if the upload fails.\r\nWithout \
             it, the DELETE cannot be undone.",
        );
        // Grey, as FLTK's note is.
        note.set_enabled(false);
        self.place(note, 1, (lw + 18, y2 + 2 * fh + 10, -1, 2 * fh));
        // Mapping.
        self.place(
            controls::button(w, GET_COLUMNS, "&Get Columns", false),
            2,
            (0, 0, bw + 30, bh),
        );
        self.place(
            controls::button(w, BY_NAME, "Map by &Name", false),
            2,
            (bw + 40, 0, bw + 20, bh),
        );
        self.place(
            controls::button(w, BY_POSITION, "Map by P&osition", false),
            2,
            (2 * bw + 70, 0, bw + 34, bh),
        );
        self.place(
            ListView::create(w, MAPPING).hwnd(),
            2,
            (0, bh + 8, -1, -(fh + 10)),
        );
        self.place(label("So&urce:"), 2, (0, -fh + 3, 54, 16));
        self.combo(w, SOURCE, &[], 2, (54, -fh, 200, 200));
        self.place(
            controls::button(w, SET, "S&et", false),
            2,
            (262, -fh - 1, bw, bh),
        );
        self.place(
            controls::status_text(w, 0, "Unmapped columns get their defaults."),
            2,
            (350, -fh + 3, -1, 16),
        );
        // Commit.
        self.place(
            controls::radio_button(w, ONCE, "&One transaction: a failure keeps nothing", true),
            3,
            (0, 0, 460, fh),
        );
        self.place(
            controls::radio_button(w, EVERY, "Commit e&very", false),
            3,
            (0, fh + 6, 106, fh),
        );
        self.place(controls::edit(w, BATCHES, false), 3, (108, fh + 6, 50, fh));
        self.place(
            controls::status_text(w, 0, "batches: a failure keeps the batches committed"),
            3,
            (164, fh + 9, 330, 16),
        );
        self.place(
            controls::radio_button(
                w,
                WITHOUT,
                "Without co&mmitment control: a failure leaves every earlier row in place",
                false,
            ),
            3,
            (0, 2 * (fh + 6), -1, fh),
        );
        let y = 3 * (fh + 6) + 12;
        let lw = 130;
        self.place(label("Resume from &row:"), 3, (0, y + 3, lw, 16));
        self.place(controls::edit(w, RESUME, false), 3, (lw, y, 80, fh));
        self.place(label("Da&tes:"), 3, (0, y + fh + 11, lw, 16));
        self.combo(
            w,
            DATES,
            &["ISO 8601", "The job's date format"],
            3,
            (lw, y + fh + 8, 200, 200),
        );
        self.place(
            label("Decimal po&int:"),
            3,
            (0, y + 2 * (fh + 8) + 3, lw, 16),
        );
        self.combo(
            w,
            POINT,
            &["Period (.)", "Comma (,)"],
            3,
            (lw, y + 2 * (fh + 8), 120, 200),
        );
        self.place(
            label("CCSID 65535 &data:"),
            3,
            (0, y + 3 * (fh + 8) + 3, lw, 16),
        );
        self.combo(
            w,
            BITS,
            &["Hex", "Text in the job's CCSID"],
            3,
            (lw, y + 3 * (fh + 8), 200, 200),
        );
        // The window's own.
        controls::button(w, OPEN_REQUEST, "Open Re&quest...", false);
        controls::button(w, SAVE_REQUEST, "Sa&ve Request...", false);
        controls::status_text(w, STATUS, "");
        controls::button(w, RUN, "R&un", true);
        controls::button(w, CLOSE, "Close", false);
        controls::set_checked(w.item(HEADER), true);
        controls::set_checked(w.item(APPEND), true);
        controls::set_checked(w.item(ONCE), true);
        w.item(DELIMITER).set_text(",");
        w.item(QUOTE).set_text("\"");
        w.item(BATCHES).set_text("10");
        ListView::of(w.item(MAPPING)).set_columns(
            &MAPPING_COLUMNS
                .iter()
                .map(|(t, px)| Column::new(t, scale(*px, dpi), Align::Left))
                .collect::<Vec<_>>(),
        );
        ListView::of(w.item(PREVIEW)).set_columns(&[Column::new("", scale(80, dpi), Align::Left)]);
        let font = Font::message(dpi);
        w.set_font_all(&font);
        *self.fonts.borrow_mut() = vec![font];
        self.show_page(0);

        Tabs::of(w.item(TABS)).send_to_back();
    }

    fn show_page(&self, page: usize) {
        for p in self.places.borrow().iter() {
            p.hwnd.set_visible(p.page == page);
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
        // -1000 is a button one pixel above the field it sits beside.
        let at = |v: i32, from: i32, size: i32| match v {
            -1_000 => from - s(1),
            v if v < 0 => from + size + s(v),
            v => from + s(v),
        };
        let extent = |at: i32, v: i32, size: i32, from: i32| {
            if v < 0 {
                (from + size + s(v + 1)) - at
            } else {
                s(v)
            }
        };
        for p in self.places.borrow().iter() {
            let (x, y, pw, ph) = p.rect;
            let ax = at(x, page.x, page.width);
            let ay = at(y, page.y, page.height);
            p.hwnd.set_rect(Rect::new(
                ax,
                ay,
                extent(ax, pw, page.width, page.x),
                extent(ay, ph, page.height, page.y),
            ));
        }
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
                    BROWSE_FILE => Act::BrowseFile,
                    PREVIEW_BUTTON => Act::Preview,
                    BROWSE => Act::Browse,
                    GET_COLUMNS => Act::Columns,
                    BY_NAME => Act::MapByName,
                    BY_POSITION => Act::MapByPosition,
                    SET => Act::SetMapping,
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
                    cell.text.clone_from(&c.0);
                }
                Reply::Handled
            }
            Event::ListCellColour {
                id,
                row,
                column,
                colour,
            } => {
                if let Some(c) = st
                    .rows
                    .borrow()
                    .get(&id)
                    .and_then(|r| r.get(row))
                    .and_then(|r| r.get(column))
                    && c.1 != Status::Neutral
                {
                    let (r, g, b) = c.1.color().to_rgb();
                    *colour = Some(qsa_win32::metrics::chosen(Colour::rgb(r, g, b)));
                }
                Reply::Handled
            }
            Event::ListSelection { id: MAPPING } => {
                send(Act::MappingSelected);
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
        self.item(f).text()
    }

    fn set_text(&self, f: F, text: &str) {
        self.item(f).set_text(text);
    }

    fn index(&self, f: F) -> usize {
        Combo::of(self.item(f)).selected().unwrap_or(0)
    }

    fn set_index(&self, f: F, at: usize) {
        Combo::of(self.item(f)).select(Some(at));
    }

    fn choice_text(&self, f: F) -> Option<String> {
        let c = Combo::of(self.item(f));
        c.selected().map(|i| c.entry(i))
    }

    fn set_choices(&self, f: F, entries: &[String], at: usize) {
        let c = Combo::of(self.item(f));
        c.clear();
        for e in entries {
            c.add(e);
        }
        c.select(Some(at));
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

    fn set_columns(&self, f: F, columns: &[(String, i32)]) {
        let dpi = self.hwnd().dpi();
        ListView::of(self.item(f)).set_columns(
            &columns
                .iter()
                .map(|(t, px)| Column::new(t, scale(*px, dpi), Align::Left))
                .collect::<Vec<_>>(),
        );
    }

    fn set_rows(&self, f: F, rows: Vec<Vec<LCell>>) {
        let r: Vec<Row> = rows
            .into_iter()
            .map(|cells| cells.into_iter().map(|c| (c.text, c.status)).collect())
            .collect();
        let n = r.len();
        self.st.rows.borrow_mut().insert(id_of(f), r);
        let list = ListView::of(self.item(f));
        list.set_row_count(n);
        list.redraw_visible();
    }

    fn selected(&self, f: F) -> Option<usize> {
        ListView::of(self.item(f)).selected()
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
            .map(|r| r.iter().map(|c| c.0.clone()).collect())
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
        status: Cell::new(Status::Neutral),
    });
    let dpi = qsa_win32::metrics::system_dpi();
    let hwnd = Window::create(
        WindowOptions {
            title: &crate::qap::window_title("Data Transfer to System", system, None),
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
