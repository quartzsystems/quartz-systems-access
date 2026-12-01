// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Data Transfer from the system: a table or a query to a file.
//!
//! - Source: a table (Browse... picks one from the catalog) with a Where
//!   clause, or a query with Check (`Prepare`, then `Release`).
//! - Columns: the source's columns, those to write in their order (Add,
//!   Remove, Up, Down; none chosen writes them all), and a row limit.
//! - Output: CSV or TSV (delimiter, quote, header row, UTF-8 with or
//!   without BOM), XLSX or ODS (sheet name, header row), or fixed width
//!   (widths from the columns' lengths, editable); dates in ISO 8601 or the
//!   job's format; the decimal point; the file, and what to do when it is
//!   there (replace, ask, or append for CSV, TSV and fixed width).
//! - Run: the rows streamed to a temporary file renamed at the end, with
//!   progress and Cancel; a cancel or failure leaves nothing behind.
//!
//! What the window does is [`DownloadWindow`]'s on every platform; what
//! shows it is a [`View`] of its fields ([`F`]): on Windows a window of
//! the common controls (`download_win`), elsewhere FLTK's ([`FltkView`]).

use qsa_ui::Owner;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

#[cfg(not(windows))]
use fltk::button::CheckButton;
#[cfg(not(windows))]
use fltk::button::RadioRoundButton;
#[cfg(not(windows))]
use fltk::enums::Align;
#[cfg(not(windows))]
use fltk::group::Group;
#[cfg(not(windows))]
use fltk::input::Input;
#[cfg(not(windows))]
use fltk::input::MultilineInput;
#[cfg(not(windows))]
use fltk::menu::Choice;
#[cfg(not(windows))]
use fltk::prelude::*;
#[cfg(not(windows))]
use fltk::window::Window;
use qap_client::proto::ops::sql::Column;
use qsa_config::System;
use qsa_transfer::{
    Dates, Download, Encoding, Existing, Failure, FileOptions, Format, Source, download,
};
#[cfg(not(windows))]
use qsa_ui::Tabs;
use qsa_ui::chan;
#[cfg(not(windows))]
use qsa_ui::chan::Emit;
#[cfg(not(windows))]
use qsa_ui::controls;
use qsa_ui::listtable::Cell;
#[cfg(not(windows))]
use qsa_ui::listtable::ListTable;
use qsa_ui::msgdetails;
use qsa_ui::statusbar::Status;
#[cfg(not(windows))]
use qsa_ui::statusbar::StatusLine;
#[cfg(not(windows))]
use qsa_ui::theme;
#[cfg(not(windows))]
use qsa_ui::theme::colors;

use crate::app::Shared;
use crate::qap::{self, Handle};

/// Window width and height.
pub const W: i32 = 660;
pub const H: i32 = 500;

/// The window's fields, as the logic names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum F {
    FromTable,
    FromQuery,
    Schema,
    Table,
    Where,
    Query,
    Available,
    Chosen,
    Limit,
    Format,
    Delimiter,
    Quote,
    Header,
    Encoding,
    Sheet,
    Widths,
    Width,
    Dates,
    Point,
    File,
    Existing,
    /// The options of CSV and TSV, of a spreadsheet, and of fixed width.
    TextGroup,
    SheetGroup,
    FixedGroup,
}

/// What the logic asks of the window.
pub(crate) trait View {
    fn owner(&self) -> &dyn Owner;
    fn shown(&self) -> bool;
    fn show(&self, parent: Option<&dyn Owner>);
    fn hide(&self);
    fn text(&self, f: F) -> String;
    fn set_text(&self, f: F, text: &str);
    /// A choice's place.
    fn index(&self, f: F) -> usize;
    fn set_index(&self, f: F, at: usize);
    /// A tick or a radio button.
    fn on(&self, f: F) -> bool;
    fn set_on(&self, f: F, on: bool);
    fn set_enabled(&self, f: F, on: bool);
    /// A group of fields shown or not.
    fn set_shown(&self, f: F, on: bool);
    fn set_rows(&self, f: F, rows: Vec<Vec<Cell>>);
    fn selected_rows(&self, f: F) -> Vec<usize>;
    fn select(&self, f: F, row: Option<usize>);
    /// A list's row, cell by cell.
    fn row(&self, f: F, row: usize) -> Option<Vec<String>>;
    fn set_status(&self, text: &str, status: Status);
    fn select_tab(&self, tab: usize);
    fn view(&self) -> qsa_ui::goldens::View;
}

/// What the controls ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    SourceKind,
    Browse,
    Check,
    Columns,
    Add,
    Remove,
    Up,
    Down,
    Format,
    WidthSelected,
    SetWidth,
    BrowseFile,
    OpenRequest,
    SaveRequest,
    Run,
    Close,
}

/// The window drawn with FLTK (every platform but Windows).
#[cfg(not(windows))]
pub(crate) struct FltkView {
    window: Window,
    tabs: Tabs,
    from_table: RadioRoundButton,
    from_query: RadioRoundButton,
    schema: Input,
    table: Input,
    where_clause: Input,
    query: MultilineInput,
    available: ListTable,
    chosen: ListTable,
    limit: Input,
    format: Choice,
    delimiter: Input,
    quote: Input,
    header: CheckButton,
    encoding: Choice,
    sheet: Input,
    widths: ListTable,
    width: Input,
    dates: Choice,
    point: Choice,
    file: Input,
    existing: Choice,
    status: StatusLine,
    text_group: Group,
    sheet_group: Group,
    fixed_group: Group,
}

#[cfg(not(windows))]
impl FltkView {
    fn input(&self, f: F) -> Option<Input> {
        Some(match f {
            F::Schema => self.schema.clone(),
            F::Table => self.table.clone(),
            F::Where => self.where_clause.clone(),
            F::Limit => self.limit.clone(),
            F::Delimiter => self.delimiter.clone(),
            F::Quote => self.quote.clone(),
            F::Sheet => self.sheet.clone(),
            F::Width => self.width.clone(),
            F::File => self.file.clone(),
            _ => return None,
        })
    }

    fn choice(&self, f: F) -> Option<Choice> {
        Some(match f {
            F::Format => self.format.clone(),
            F::Encoding => self.encoding.clone(),
            F::Dates => self.dates.clone(),
            F::Point => self.point.clone(),
            F::Existing => self.existing.clone(),
            _ => return None,
        })
    }

    fn list(&self, f: F) -> Option<ListTable> {
        Some(match f {
            F::Available => self.available.clone(),
            F::Chosen => self.chosen.clone(),
            F::Widths => self.widths.clone(),
            _ => return None,
        })
    }

    fn widget(&self, f: F) -> Option<fltk::widget::Widget> {
        if let Some(i) = self.input(f) {
            return Some(i.as_base_widget());
        }
        if let Some(c) = self.choice(f) {
            return Some(c.as_base_widget());
        }
        Some(match f {
            F::FromTable => self.from_table.as_base_widget(),
            F::FromQuery => self.from_query.as_base_widget(),
            F::Query => self.query.as_base_widget(),
            F::Header => self.header.as_base_widget(),
            F::TextGroup => self.text_group.as_base_widget(),
            F::SheetGroup => self.sheet_group.as_base_widget(),
            F::FixedGroup => self.fixed_group.as_base_widget(),
            _ => return None,
        })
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
        let mut w = self.window.clone();
        qsa_ui::propdialog::center_on(&mut w, parent);
        qsa_ui::propdialog::show_placed(&mut w);
    }

    fn hide(&self) {
        self.window.clone().hide();
    }

    fn text(&self, f: F) -> String {
        match f {
            F::Query => self.query.value(),
            f => self.input(f).map(|i| i.value()).unwrap_or_default(),
        }
    }

    fn set_text(&self, f: F, text: &str) {
        match f {
            F::Query => self.query.clone().set_value(text),
            f => {
                if let Some(mut i) = self.input(f) {
                    i.set_value(text);
                }
            }
        }
    }

    fn index(&self, f: F) -> usize {
        self.choice(f)
            .and_then(|c| usize::try_from(c.value()).ok())
            .unwrap_or(0)
    }

    fn set_index(&self, f: F, at: usize) {
        if let Some(mut c) = self.choice(f) {
            c.set_value(at as i32);
        }
    }

    fn on(&self, f: F) -> bool {
        match f {
            F::FromTable => self.from_table.value(),
            F::FromQuery => self.from_query.value(),
            F::Header => self.header.value(),
            _ => false,
        }
    }

    fn set_on(&self, f: F, on: bool) {
        match f {
            F::FromTable => self.from_table.clone().set_value(on),
            F::FromQuery => self.from_query.clone().set_value(on),
            F::Header => self.header.clone().set_value(on),
            _ => {}
        }
    }

    fn set_enabled(&self, f: F, on: bool) {
        if let Some(mut w) = self.widget(f) {
            if on {
                w.activate();
            } else {
                w.deactivate();
            }
        }
    }

    fn set_shown(&self, f: F, on: bool) {
        if let Some(mut w) = self.widget(f) {
            if on {
                w.show();
            } else {
                w.hide();
            }
        }
    }

    fn set_rows(&self, f: F, rows: Vec<Vec<Cell>>) {
        if let Some(mut l) = self.list(f) {
            l.set_rows(rows);
        }
    }

    fn selected_rows(&self, f: F) -> Vec<usize> {
        self.list(f).map(|l| l.selected_rows()).unwrap_or_default()
    }

    fn select(&self, f: F, row: Option<usize>) {
        if let Some(mut l) = self.list(f) {
            l.select(row);
        }
    }

    fn row(&self, f: F, row: usize) -> Option<Vec<String>> {
        self.list(f)
            .and_then(|l| l.row(row))
            .map(|r| r.into_iter().map(|c| c.text).collect())
    }

    fn set_status(&self, text: &str, status: Status) {
        self.status.clone().set(text, status);
    }

    fn select_tab(&self, tab: usize) {
        self.tabs.clone().select(tab);
    }

    fn view(&self) -> qsa_ui::goldens::View {
        self.window.clone().into()
    }
}

/// The formats offered, in [`Format::ALL`]'s order.
fn format_index(f: Format) -> i32 {
    Format::ALL
        .iter()
        .position(|x| *x == f)
        .map_or(0, |i| i as i32)
}

const EXISTING: [(&str, Existing); 3] = [
    ("Replace it", Existing::Replace),
    ("Ask", Existing::Ask),
    ("Append to it", Existing::Append),
];

/// The FLTK window for `system`; its controls send `tx` their actions.
#[cfg(not(windows))]
fn build_fltk(system: &str, tx: chan::Sender<Act>) -> FltkView {
    let mut window = Window::new(0, 0, W, H, None);
    crate::help::attach(&mut window, crate::help::topic::DATA_TRANSFER);
    window.set_label(&qap::window_title(
        "Data Transfer from System",
        system,
        None,
    ));
    window.set_icon(Some(qsa_ui::glyph::app_icon()));
    window.set_color(colors::FACE);
    let m = 10;
    let fh = theme::FIELD_H;
    let (bw, bh) = (theme::BUTTON_W, theme::BUTTON_H);
    let mut tabs = Tabs::new(m, m, W - 2 * m, H - 3 * m - bh - 24);
    let mut parts = None;
    tabs.add_page("Source", |r| {
        let mut from_table = controls::radio(r.x, r.y, 120, fh, "A table");
        from_table.set_value(true);
        from_table.emit_to(tx, Act::SourceKind);
        let lx = r.x + 20;
        controls::label(lx, r.y + 28, 60, fh, "Schema:").set_align(Align::Left | Align::Inside);
        let schema = controls::field(lx + 64, r.y + 28, 140, fh);
        controls::label(lx + 214, r.y + 28, 44, fh, "Table:")
            .set_align(Align::Left | Align::Inside);
        let table = controls::field(lx + 258, r.y + 28, 160, fh);
        let mut browse = controls::button(lx + 426, r.y + 27, bw, bh, "Browse...");
        browse.emit_to(tx, Act::Browse);
        controls::label(lx, r.y + 56, 60, fh, "Where:").set_align(Align::Left | Align::Inside);
        let mut where_clause = controls::field(lx + 64, r.y + 56, r.w - 84, fh);
        where_clause
            .set_tooltip("A condition for the rows, without the word WHERE; blank for every row.");
        let mut from_query = controls::radio(r.x, r.y + 92, 160, fh, "An SQL query");
        from_query.emit_to(tx, Act::SourceKind);
        let mut query = MultilineInput::new(lx, r.y + 118, r.w - 20, r.h - 118 - bh - 8, None);
        query.set_text_font(theme::MONO_FONT);
        query.set_text_size(theme::MONO_SIZE);
        let mut check = controls::button(lx, r.y + r.h - bh, bw, bh, "Check");
        check.set_tooltip("Prepares the query on the system without running it.");
        check.emit_to(tx, Act::Check);
        parts = Some((from_table, from_query, schema, table, where_clause, query));
    });
    let (from_table, from_query, schema, table, where_clause, query) = parts.expect("built");
    let mut parts = None;
    tabs.add_page("Columns", |r| {
        let lw = (r.w - bw - 20) / 2;
        let mut get = controls::button(r.x, r.y, bw + 30, bh, "Get Columns");
        get.set_tooltip("Reads the source's columns from the system.");
        get.emit_to(tx, Act::Columns);
        let ly = r.y + bh + 6;
        let lh = r.h - (ly - r.y) - fh - 10;
        let mut available = ListTable::new(r.x, ly, lw, lh, &[("Available", 120), ("Type", 110)]);
        available.set_multi(true);
        let bx = r.x + lw + 10;
        for (i, (label, a)) in [
            ("Add >", Act::Add),
            ("< Remove", Act::Remove),
            ("Up", Act::Up),
            ("Down", Act::Down),
        ]
        .into_iter()
        .enumerate()
        {
            let mut b = controls::button(bx, ly + 20 + i as i32 * (bh + 6), bw, bh, label);
            b.emit_to(tx, a);
        }
        let chosen = ListTable::new(
            bx + bw + 10,
            ly,
            lw,
            lh,
            &[("Columns to write", 120), ("Type", 110)],
        );
        let yy = r.y + r.h - fh;
        controls::label(r.x, yy, 70, fh, "Row limit:").set_align(Align::Left | Align::Inside);
        let mut limit = controls::field(r.x + 72, yy, 90, fh);
        limit.set_tooltip("Blank for every row.");
        let mut note = controls::label(r.x + 170, yy, 300, fh, "None chosen writes every column.");
        note.set_align(Align::Left | Align::Inside);
        parts = Some((available, chosen, limit));
    });
    let (available, chosen, limit) = parts.expect("built");
    let mut parts = None;
    tabs.add_page("Output", |r| {
        let lw = 96;
        let row = |i: i32| r.y + i * (fh + 8);
        let label = |y: i32, t: &str| {
            let mut l = controls::label(r.x, y, lw, fh, t);
            l.set_align(Align::Left | Align::Inside);
        };
        label(row(0), "Format:");
        let mut format = controls::combo(r.x + lw, row(0), 230, fh);
        for f in Format::ALL {
            format.add_choice(f.label());
        }
        format.set_value(0);
        format.emit_to(tx, Act::Format);
        // The format's own options, one group shown at a time.
        let gy = row(1);
        let gh = 3 * (fh + 8);
        let text_group = Group::new(r.x, gy, r.w, gh, None);
        label(gy, "Delimiter:");
        let mut delimiter = controls::field(r.x + lw, gy, 40, fh);
        delimiter.set_value(",");
        controls::label(r.x + lw + 60, gy, 50, fh, "Quote:").set_align(Align::Left | Align::Inside);
        let mut quote = controls::field(r.x + lw + 110, gy, 40, fh);
        quote.set_value("\"");
        label(gy + fh + 8, "Encoding:");
        let mut encoding = controls::combo(r.x + lw, gy + fh + 8, 160, fh);
        encoding.add_choice("UTF-8");
        encoding.add_choice("UTF-8 with BOM");
        encoding.set_value(0);
        text_group.end();
        let sheet_group = Group::new(r.x, gy, r.w, gh, None);
        label(gy, "Sheet name:");
        let sheet = controls::field(r.x + lw, gy, 200, fh);
        sheet_group.end();
        let fixed_group = Group::new(r.x, gy, r.w, gh, None);
        let mut widths =
            ListTable::new(r.x + lw, gy, 260, gh - 4, &[("Column", 140), ("Width", 70)]);
        widths.on_select(move |_| tx.send(Act::WidthSelected));
        label(gy, "Widths:");
        let width = controls::field(r.x + lw + 270, gy, 60, fh);
        let mut set = controls::button(r.x + lw + 336, gy - 1, bw, bh, "Set");
        set.emit_to(tx, Act::SetWidth);
        fixed_group.end();
        let mut header =
            controls::check(r.x + lw, row(4), 200, fh, "Column names in the first row");
        header.set_value(true);
        label(row(5), "Dates:");
        let mut dates = controls::combo(r.x + lw, row(5), 200, fh);
        dates.add_choice("ISO 8601");
        dates.add_choice("The job's date format");
        dates.set_value(0);
        controls::label(r.x + lw + 214, row(5), 90, fh, "Decimal point:")
            .set_align(Align::Left | Align::Inside);
        let mut point = controls::combo(r.x + lw + 304, row(5), 90, fh);
        point.add_choice("Period (.)");
        point.add_choice("Comma (,)");
        point.set_value(0);
        label(row(6), "File:");
        let file = controls::field(r.x + lw, row(6), r.w - lw - bw - 8, fh);
        let mut browse = controls::button(r.x + r.w - bw, row(6) - 1, bw, bh, "Browse...");
        browse.emit_to(tx, Act::BrowseFile);
        label(row(7), "If it is there:");
        let mut existing = controls::combo(r.x + lw, row(7), 160, fh);
        for (t, _) in EXISTING {
            existing.add_choice(t);
        }
        existing.set_value(1);
        parts = Some((
            format,
            delimiter,
            quote,
            header,
            encoding,
            sheet,
            widths,
            width,
            dates,
            point,
            file,
            existing,
            text_group,
            sheet_group,
            fixed_group,
        ));
    });
    let (
        format,
        delimiter,
        quote,
        header,
        encoding,
        sheet,
        widths,
        width,
        dates,
        point,
        file,
        existing,
        text_group,
        sheet_group,
        fixed_group,
    ) = parts.expect("built");
    let mut open_request = controls::button(m, H - m - bh, bw + 34, bh, "Open Request...");
    open_request.emit_to(tx, Act::OpenRequest);
    let mut save_request =
        controls::button(m + bw + 40, H - m - bh, bw + 34, bh, "Save Request...");
    save_request.emit_to(tx, Act::SaveRequest);
    let status = StatusLine::new(m, H - m - bh - 26, W - 2 * m, 22);
    let mut run = controls::default_button(W - m - 2 * bw - 6, H - m - bh, bw, bh, "Run");
    run.emit_to(tx, Act::Run);
    let mut close = controls::button(W - m - bw, H - m - bh, bw, bh, "Close");
    close.emit_to(tx, Act::Close);
    window.end();
    window.set_callback(move |_| tx.send(Act::Close));
    FltkView {
        window,
        tabs,
        from_table,
        from_query,
        schema,
        table,
        where_clause,
        query,
        available,
        chosen,
        limit,
        format,
        delimiter,
        quote,
        header,
        encoding,
        sheet,
        widths,
        width,
        dates,
        point,
        file,
        existing,
        status,
        text_group,
        sheet_group,
        fixed_group,
    }
}

/// The window and what it knows of the source's columns.
pub struct DownloadWindow {
    w: Box<dyn View>,
    rx: chan::Receiver<Act>,
    /// The source's columns, from the system.
    columns: RefCell<Vec<Column>>,
    /// The columns chosen, by name, in order.
    chosen: RefCell<Vec<String>>,
    /// Fixed-width widths set by hand, by column name.
    widths: RefCell<Vec<(String, usize)>>,
    sys: System,
    h: Option<Handle>,
    state: Option<Shared>,
}

impl DownloadWindow {
    /// The window for `system`, filled from `d`, not shown and without a
    /// connection: for screenshots, and before [`open`] shows it.
    pub fn build(system: &System, d: &Download, columns: &[Column]) -> DownloadWindow {
        let (tx, rx) = chan::channel::<Act>();
        #[cfg(windows)]
        let w: Box<dyn View> = super::download_win::build(&system.name, tx);
        #[cfg(not(windows))]
        let w: Box<dyn View> = Box::new(build_fltk(&system.name, tx));
        let win = DownloadWindow {
            w,
            rx,
            columns: RefCell::new(columns.to_vec()),
            chosen: RefCell::new(d.columns.clone()),
            widths: RefCell::new(Vec::new()),
            sys: system.clone(),
            h: None,
            state: None,
        };
        win.fill(d);
        win
    }

    /// Brings a tab to the front (screenshots).
    pub fn select_tab(&self, tab: usize) {
        self.w.select_tab(tab);
    }

    /// The window as a screenshot view.
    pub fn view(&self) -> qsa_ui::goldens::View {
        self.w.view()
    }

    fn format(&self) -> Format {
        Format::ALL
            .get(self.w.index(F::Format))
            .copied()
            .unwrap_or_default()
    }

    /// The format's own options, the others hidden.
    fn show_format(&self) {
        let f = self.format();
        let w = &self.w;
        w.set_shown(F::TextGroup, matches!(f, Format::Csv | Format::Tsv));
        w.set_shown(F::SheetGroup, f.has_sheets());
        w.set_shown(F::FixedGroup, f == Format::Fixed);
        if f == Format::Tsv {
            w.set_text(F::Delimiter, "Tab");
            w.set_enabled(F::Delimiter, false);
        } else {
            if w.text(F::Delimiter) == "Tab" {
                w.set_text(F::Delimiter, ",");
            }
            w.set_enabled(F::Delimiter, true);
        }
        w.set_enabled(F::Header, f != Format::Fixed);
        if !f.appends() && w.index(F::Existing) == 2 {
            w.set_index(F::Existing, 1);
        }
    }

    fn show_source_kind(&self) {
        let table = self.w.on(F::FromTable);
        for f in [F::Schema, F::Table, F::Where] {
            self.w.set_enabled(f, table);
        }
        self.w.set_enabled(F::Query, !table);
    }

    /// Shows request `d` in the controls.
    pub fn fill(&self, d: &Download) {
        let w = &self.w;
        match &d.source {
            Source::Table {
                schema,
                table,
                where_clause,
            } => {
                w.set_on(F::FromTable, true);
                w.set_on(F::FromQuery, false);
                w.set_text(F::Schema, schema);
                w.set_text(F::Table, table);
                w.set_text(F::Where, where_clause);
            }
            Source::Query { sql } => {
                w.set_on(F::FromTable, false);
                w.set_on(F::FromQuery, true);
                w.set_text(F::Query, sql);
            }
        }
        *self.chosen.borrow_mut() = d.columns.clone();
        w.set_text(
            F::Limit,
            &d.limit.map(|n| n.to_string()).unwrap_or_default(),
        );
        let o = &d.options;
        w.set_index(F::Format, format_index(o.format) as usize);
        if o.format != Format::Tsv {
            w.set_text(F::Delimiter, &o.delimiter.to_string());
        }
        w.set_text(F::Quote, &o.quote.to_string());
        w.set_on(F::Header, o.header);
        w.set_index(F::Encoding, usize::from(o.encoding == Encoding::Utf8Bom));
        w.set_text(F::Sheet, &o.sheet);
        w.set_index(F::Dates, usize::from(o.dates == Dates::Job));
        w.set_index(F::Point, usize::from(o.point == ','));
        if !d.file.as_os_str().is_empty() {
            w.set_text(F::File, &d.file.display().to_string());
        }
        let e = EXISTING
            .iter()
            .position(|(_, x)| *x == d.existing)
            .unwrap_or(1);
        w.set_index(F::Existing, e);
        let names: Vec<String> = self
            .columns
            .borrow()
            .iter()
            .map(|c| c.name.clone())
            .collect();
        *self.widths.borrow_mut() = names
            .iter()
            .zip(o.widths.iter())
            .map(|(n, w)| (n.clone(), *w))
            .collect();
        self.show_source_kind();
        self.show_format();
        self.show_columns();
    }

    /// The source as the controls say.
    fn source(&self) -> Source {
        let w = &self.w;
        if w.on(F::FromTable) {
            Source::Table {
                schema: w.text(F::Schema).trim().to_ascii_uppercase(),
                table: w.text(F::Table).trim().to_ascii_uppercase(),
                where_clause: w.text(F::Where).trim().to_owned(),
            }
        } else {
            Source::Query {
                sql: w.text(F::Query),
            }
        }
    }

    /// The columns written, in order: those chosen, else every one.
    fn written(&self) -> Vec<Column> {
        let all = self.columns.borrow();
        let chosen = self.chosen.borrow();
        if chosen.is_empty() {
            return all.clone();
        }
        chosen
            .iter()
            .filter_map(|n| all.iter().find(|c| c.name.eq_ignore_ascii_case(n)).cloned())
            .collect()
    }

    /// The request the controls make; why not, when they make none.
    pub fn request(&self) -> Result<Download, String> {
        let w = &self.w;
        let source = self.source();
        match &source {
            Source::Table { schema, table, .. } if schema.is_empty() || table.is_empty() => {
                return Err("Name the schema and the table, or choose Browse.".into());
            }
            Source::Query { sql } if sql.trim().is_empty() => return Err("Type the query.".into()),
            _ => {}
        }
        let limit = match w.text(F::Limit).trim() {
            "" => None,
            t => Some(t.parse::<u64>().map_err(|_| {
                "The row limit is a whole number, or blank for every row.".to_owned()
            })?),
        };
        let file = w.text(F::File).trim().to_owned();
        if file.is_empty() {
            return Err("Name the output file, or choose Browse.".into());
        }
        let format = self.format();
        let one = |f: F, what: &str| -> Result<char, String> {
            let v = w.text(f);
            let mut c = v.chars();
            match (c.next(), c.next()) {
                (Some(ch), None) => Ok(ch),
                _ => Err(format!("The {what} is one character.")),
            }
        };
        let delimiter = if format == Format::Tsv {
            '\t'
        } else {
            one(F::Delimiter, "delimiter")?
        };
        let quote = one(F::Quote, "quote")?;
        let written = self.written();
        let widths: Vec<usize> = if format == Format::Fixed {
            let set = self.widths.borrow();
            written
                .iter()
                .map(|c| {
                    set.iter()
                        .find(|(n, _)| n == &c.name)
                        .map_or_else(|| qsa_transfer::writer::default_width(c), |(_, w)| *w)
                })
                .collect()
        } else {
            Vec::new()
        };
        Ok(Download {
            source,
            columns: self.chosen.borrow().clone(),
            limit,
            file: PathBuf::from(file),
            options: FileOptions {
                format,
                delimiter,
                quote,
                header: w.on(F::Header) && format != Format::Fixed,
                encoding: if w.index(F::Encoding) == 1 {
                    Encoding::Utf8Bom
                } else {
                    Encoding::Utf8
                },
                sheet: w.text(F::Sheet).trim().to_owned(),
                widths,
                null_indicators: true,
                dates: if w.index(F::Dates) == 1 {
                    Dates::Job
                } else {
                    Dates::Iso
                },
                point: if w.index(F::Point) == 1 { ',' } else { '.' },
                bit_data_as_text: false,
            },
            existing: EXISTING
                .get(w.index(F::Existing))
                .map_or(Existing::Ask, |(_, e)| *e),
        })
    }

    /// The Columns page and the fixed widths from what is known.
    fn show_columns(&self) {
        let all = self.columns.borrow();
        let chosen = self.chosen.borrow();
        let row = |c: &Column| {
            vec![
                Cell::from(c.name.as_str()),
                Cell::from(qsa_sql::value::type_name(c)),
            ]
        };
        self.w.set_rows(
            F::Available,
            all.iter()
                .filter(|c| !chosen.iter().any(|n| n.eq_ignore_ascii_case(&c.name)))
                .map(row)
                .collect(),
        );
        self.w.set_rows(
            F::Chosen,
            chosen
                .iter()
                .map(
                    |n| match all.iter().find(|c| c.name.eq_ignore_ascii_case(n)) {
                        Some(c) => row(c),
                        None => vec![Cell::from(n.as_str()), Cell::from("")],
                    },
                )
                .collect(),
        );
        drop((all, chosen));
        let written = self.written();
        let set = self.widths.borrow();
        self.w.set_rows(
            F::Widths,
            written
                .iter()
                .map(|c| {
                    let width = set
                        .iter()
                        .find(|(n, _)| n == &c.name)
                        .map_or_else(|| qsa_transfer::writer::default_width(c), |(_, w)| *w);
                    vec![Cell::from(c.name.as_str()), Cell::from(width.to_string())]
                })
                .collect(),
        );
    }

    fn report(&self, text: &str, s: Status) {
        self.w.set_status(text, s);
    }

    fn parent(&self) -> Option<&dyn Owner> {
        Some(self.w.owner())
    }

    /// Takes in what the controls asked for; false once closed.
    fn pump(&self) -> bool {
        while let Some(a) = self.rx.recv() {
            self.act(a);
        }
        self.w.shown()
    }

    fn act(&self, a: Act) {
        match a {
            Act::SourceKind => self.show_source_kind(),
            Act::Format => self.show_format(),
            Act::Browse => {
                if let Some(h) = &self.h
                    && let Some((s, t)) = super::pick_table(self.parent(), h, "Choose a Table")
                {
                    self.w.set_text(F::Schema, &s);
                    self.w.set_text(F::Table, &t);
                    self.w.set_on(F::FromTable, true);
                    self.w.set_on(F::FromQuery, false);
                    self.show_source_kind();
                    self.get_columns();
                }
            }
            Act::Check => self.check(),
            Act::Columns => self.get_columns(),
            Act::Add => {
                let sel = self.w.selected_rows(F::Available);
                let names: Vec<String> = {
                    let all = self.columns.borrow();
                    let chosen = self.chosen.borrow();
                    all.iter()
                        .filter(|c| !chosen.iter().any(|n| n.eq_ignore_ascii_case(&c.name)))
                        .enumerate()
                        .filter(|(i, _)| sel.contains(i))
                        .map(|(_, c)| c.name.clone())
                        .collect()
                };
                self.chosen.borrow_mut().extend(names);
                self.show_columns();
            }
            Act::Remove => {
                if let Some(&i) = self.w.selected_rows(F::Chosen).first() {
                    let mut c = self.chosen.borrow_mut();
                    if i < c.len() {
                        c.remove(i);
                    }
                    drop(c);
                    self.show_columns();
                }
            }
            Act::Up | Act::Down => {
                let Some(&i) = self.w.selected_rows(F::Chosen).first() else {
                    return;
                };
                let mut c = self.chosen.borrow_mut();
                let j = if a == Act::Up {
                    i.checked_sub(1)
                } else {
                    (i + 1 < c.len()).then_some(i + 1)
                };
                if let Some(j) = j {
                    c.swap(i, j);
                    drop(c);
                    self.show_columns();
                    self.w.select(F::Chosen, Some(j));
                }
            }
            Act::WidthSelected => {
                if let Some(row) = self
                    .w
                    .selected_rows(F::Widths)
                    .first()
                    .and_then(|&i| self.w.row(F::Widths, i))
                {
                    self.w.set_text(F::Width, &row[1]);
                }
            }
            Act::SetWidth => self.set_width(),
            Act::BrowseFile => {
                let f = self.format();
                let pattern = format!("{} (*.{})\tAll Files (*)", f.label(), f.extension());
                let name = match self.source() {
                    Source::Table { table, .. } if !table.is_empty() => {
                        format!("{}.{}", table, f.extension())
                    }
                    _ => format!("result.{}", f.extension()),
                };
                if let Some(mut p) =
                    crate::files::choose_save("Data Transfer Output File", &pattern, &name)
                {
                    if p.extension().is_none() {
                        p.set_extension(f.extension());
                    }
                    self.w.set_text(F::File, &p.display().to_string());
                }
            }
            Act::OpenRequest => {
                if let Some(st) = &self.state {
                    super::choose_request(st, self.parent());
                }
            }
            Act::SaveRequest => self.save_request(),
            Act::Run => self.run(),
            Act::Close => self.w.hide(),
        }
    }

    /// The width field shows the selected column's; Set changes it.
    fn set_width(&self) {
        let Some(&i) = self.w.selected_rows(F::Widths).first() else {
            return;
        };
        let Some(row) = self.w.row(F::Widths, i) else {
            return;
        };
        let name = row[0].clone();
        let typed = self.w.text(F::Width);
        match typed.trim().parse::<usize>() {
            Ok(n) if n > 0 => {
                let mut set = self.widths.borrow_mut();
                set.retain(|(c, _)| c != &name);
                set.push((name, n));
                drop(set);
                self.show_columns();
                self.w.select(F::Widths, Some(i));
            }
            _ => self.report("A width is a whole number of characters.", Status::Error),
        }
    }

    /// The source's columns: a table's from the catalog, a query's from
    /// `Prepare`.
    fn get_columns(&self) {
        let Some(h) = &self.h else { return };
        let source = self.source();
        let r = match &source {
            Source::Table { schema, table, .. } => {
                let (s, t) = (schema.clone(), table.clone());
                qap::busy(|| qap::lock(h).list_columns(&s, &t))
            }
            Source::Query { sql } => {
                let Some(mut rc) = super::attach(self.parent(), h, &self.sys) else {
                    return;
                };
                let sql = sql.clone();
                qap::busy(move || {
                    let p = rc.q.prepare(&sql)?;
                    let _ = rc.q.release(p.statement);
                    Ok(p.columns)
                })
            }
        };
        match r {
            Ok(cols) => {
                let n = cols.len();
                *self.columns.borrow_mut() = cols;
                self.show_columns();
                self.report(&format!("{n} columns."), Status::Neutral);
            }
            Err(e) => {
                let x = qap::explain(&self.sys, &e);
                self.report(&x.line(), Status::Error);
                qap::show(self.parent(), &x);
            }
        }
    }

    /// Check: the query prepared on the system and released, nothing run.
    fn check(&self) {
        let Some(h) = &self.h else { return };
        let Source::Query { sql } = self.source() else {
            self.report("Check is for a query.", Status::Neutral);
            return;
        };
        let Some(mut rc) = super::attach(self.parent(), h, &self.sys) else {
            return;
        };
        let r = qap::busy(move || {
            let p = rc.q.prepare(&sql)?;
            let _ = rc.q.release(p.statement);
            Ok::<_, qap_client::Error>(p.columns)
        });
        match r {
            Ok(cols) if cols.is_empty() => {
                self.report("The statement is not a query.", Status::Error)
            }
            Ok(cols) => {
                let n = cols.len();
                *self.columns.borrow_mut() = cols;
                self.show_columns();
                self.report(
                    &format!("The query is valid: {n} columns."),
                    Status::Neutral,
                );
            }
            Err(e) => {
                let x = qap::explain(&self.sys, &e);
                self.report(&x.line(), Status::Error);
                qap::show(self.parent(), &x);
            }
        }
    }

    fn run(&self) {
        let Some(h) = self.h.clone() else { return };
        let mut d = match self.request() {
            Ok(d) => d,
            Err(t) => return self.report(&t, Status::Error),
        };
        if d.file.exists() && d.existing == Existing::Ask {
            let q = format!("{} is there already. Replace it?", d.file.display());
            let mb =
                qsa_ui::MessageBox::new("Data Transfer", &q).buttons(&["Replace", "Cancel"], 1, 1);
            if mb.run(self.parent()) != 0 {
                return;
            }
            d.existing = Existing::Replace;
        }
        if self.columns.borrow().is_empty() && !d.columns.is_empty() {
            self.get_columns();
        }
        let Some(rc) = super::attach(self.parent(), &h, &self.sys) else {
            return;
        };
        let name = d
            .file
            .file_name()
            .map_or_else(|| "download".into(), |n| n.to_string_lossy().into_owned());
        crate::log!(
            "Data Transfer from {} to {}",
            self.sys.name,
            d.file.display()
        );
        let req = d.clone();
        let r = super::with_progress(self.parent(), &name, move |progress, cancel| {
            let mut rc = rc;
            let r = download::run(&mut rc.q, &req, rc.dates, rc.ccsid, progress, cancel);
            rc.q.close();
            r
        });
        self.summary(&name, &d, r);
    }

    fn summary(&self, name: &str, d: &Download, r: Result<qsa_transfer::Summary, Failure>) {
        let file = d.file.display().to_string();
        let m = match r {
            Ok(s) => super::complete(name, s.rows, s.elapsed),
            Err(Failure::Cancelled { .. }) => super::cancelled(name),
            Err(f) => {
                let why = match f.server_message() {
                    Some(sm) => format!("{}: {}", sm.id, sm.text),
                    None => match &f {
                        Failure::System(e) => qap::explain(&self.sys, e).line(),
                        f => f.to_string(),
                    },
                };
                super::download_failed(name, &file, &why)
            }
        };
        crate::log!("{m}");
        let s = if m.kind() == qsa_msg::Kind::Error {
            Status::Error
        } else {
            Status::Neutral
        };
        self.report(&m.to_string(), s);
        msgdetails::show_message(self.parent(), &m);
    }
}

thread_local! {
    static WINDOWS: RefCell<Vec<Rc<DownloadWindow>>> = const { RefCell::new(Vec::new()) };
}

/// Opens Data Transfer from the system for `system`, signing on first when
/// this program has no session on it, filled from `preset` (Schemas'
/// Transfer data from..., a `.qdx` request).
pub fn open(parent: Option<&dyn Owner>, state: &Shared, system: &str, preset: Option<&Download>) {
    let Some((sys, h)) = super::session(parent, state, system) else {
        return;
    };
    let d = preset.cloned().unwrap_or_default();
    let mut win = DownloadWindow::build(&sys, &d, &[]);
    win.h = Some(h);
    win.state = Some(state.clone());
    let win = Rc::new(win);
    let profile = qap::signed_on(state, &sys.name).unwrap_or_default();
    win.report(&format!("{}: {profile}", sys.name), Status::Neutral);
    if preset.is_some() {
        win.get_columns();
    }
    win.w.show(parent);
    WINDOWS.with(|v| v.borrow_mut().push(win));
    tick();
}

fn tick() {
    thread_local! { static TICKING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
    if TICKING.with(|t| t.replace(true)) {
        return;
    }
    qsa_ui::rt::every(0.05, move || {
        let mut again = false;
        let windows: Vec<Rc<DownloadWindow>> = WINDOWS.with(|v| v.borrow().clone());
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

impl DownloadWindow {
    /// Save Request: the request the controls make, to a `.qdx` file.
    fn save_request(&self) {
        let r = match self.request() {
            Ok(x) => qsa_transfer::request::Request::Download {
                system: self.sys.name.clone(),
                download: x,
            },
            Err(t) => return self.report(&t, Status::Error),
        };
        match super::save_request(&r) {
            Some(Ok(m)) => self.report(&m.to_string(), Status::Neutral),
            Some(Err(t)) => self.report(&t, Status::Error),
            None => {}
        }
    }
}

/// Whether any of these windows is open.
pub fn any_open() -> bool {
    WINDOWS.with(|v| v.borrow().iter().any(|w| w.w.shown()))
}
