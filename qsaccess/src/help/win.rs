// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Help on Windows: a window of the common controls with the FLTK window's
//! buttons, Contents and Search tabs and status line, behind the same
//! [`View`]. The topic is shown in a rich edit control, made from its HTML
//! by [`super::doc`] and given to the control as RTF, so that a table is a
//! table of bordered cells as FLTK's help view draws it; a click on a link
//! is reported as FLTK's help view reports one, by where it went.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use qsa_ui::Owner;
use qsa_ui::native::Native;
use qsa_ui::statusbar::Status;
use qsa_win32::controls::{self, Tabs};
use qsa_win32::metrics::scale;
use qsa_win32::{
    Align, Column, Event, Font, Handler, Hwnd, ListView, Rect, Reply, RichEdit, TreeItem, TreeView,
    Window, WindowOptions, code, id,
};

use super::doc::{self, Doc};
use super::{Act, H, SIDE_W, TAB_SEARCH, View, W, anchor};

const BACK: u16 = 100;
const FORWARD: u16 = 101;
const HOME: u16 = 102;
const PRINT: u16 = 103;
const TABS: u16 = 104;
const TREE: u16 = 105;
const QUERY: u16 = 106;
const RESULTS: u16 = 107;
const TOPIC: u16 = 108;
const STATUS: u16 = 109;
const CLOSE: u16 = id::OK;

/// The face code is shown in.
const MONO_FACE: &str = "Cascadia Mono";

struct State {
    on: Rc<dyn Fn(Act)>,
    fonts: RefCell<Vec<Font>>,
    query_label: Cell<Option<Hwnd>>,
    /// Contents' rows by key, and the other way.
    items: RefCell<HashMap<String, TreeItem>>,
    keys: RefCell<HashMap<TreeItem, String>>,
    /// Search's rows.
    titles: RefCell<Vec<String>>,
    /// The topic on screen, as runs, with its anchors and links.
    doc: RefCell<Doc>,
    /// Where each position of the topic's text, and its end, is in the
    /// control, whose tables have characters of their own.
    places: RefCell<Vec<usize>>,
    /// Where the last link clicked went.
    followed: RefCell<String>,
    can_go: Cell<(bool, bool)>,
    /// What the status line says, for its colour.
    status: Cell<Status>,
}

impl State {
    fn create(&self, w: Hwnd) {
        let dpi = w.dpi();
        for (id, text) in [
            (BACK, "&Back"),
            (FORWARD, "&Forward"),
            (HOME, "&Home"),
            (PRINT, "&Print..."),
        ] {
            controls::button(w, id, text, false);
        }
        let tabs = Tabs::create(w, TABS);
        tabs.add("Contents");
        tabs.add("Search");
        tabs.select(0);
        TreeView::create(w, TREE);
        self.query_label
            .set(Some(controls::label(w, "Search &for:")));
        controls::edit(w, QUERY, false);
        let results = ListView::create(w, RESULTS);
        results.set_columns(&[Column::new("Topic", scale(SIDE_W - 40, dpi), Align::Left)]);
        RichEdit::create(w, TOPIC);
        controls::status_text(w, STATUS, "");
        controls::button(w, CLOSE, "Close", true);
        tabs.send_to_back();
        let font = Font::message(dpi);
        w.set_font_all(&font);
        *self.fonts.borrow_mut() = vec![font];
        self.show_page(w, 0);
    }

    fn layout(&self, w: Hwnd, width: i32, height: i32) {
        let s = |v: i32| scale(v, w.dpi());
        let (m, bw, bh, fh) = (s(8), s(75), s(23), s(21));
        let Some(label) = self.query_label.get() else {
            return;
        };
        let mut x = m;
        for (id, gap) in [(BACK, 4), (FORWARD, 4), (HOME, 14), (PRINT, 0)] {
            w.item(id).set_rect(Rect::new(x, m, bw, bh));
            x += bw + s(gap);
        }
        let top = m + bh + s(8);
        let bottom = height - m - bh - s(4);
        let area = Rect::new(m, top, s(SIDE_W), (bottom - top).max(s(100)));
        let tabs = Tabs::of(w.item(TABS));
        tabs.hwnd().set_rect(area);
        let page = tabs.page_rect(area);
        w.item(TREE).set_rect(page);
        label.set_rect(Rect::new(page.x, page.y, page.width, s(16)));
        w.item(QUERY)
            .set_rect(Rect::new(page.x, page.y + s(18), page.width, fh));
        let ly = page.y + s(18) + fh + s(8);
        w.item(RESULTS).set_rect(Rect::new(
            page.x,
            ly,
            page.width,
            (page.y + page.height - ly).max(s(40)),
        ));
        let vx = m + s(SIDE_W) + s(6);
        w.item(TOPIC).set_rect(Rect::new(
            vx,
            top,
            (width - vx - m).max(s(100)),
            (bottom - top).max(s(100)),
        ));
        let by = height - m - bh;
        w.item(STATUS)
            .set_rect(Rect::new(m, by + s(4), width - 3 * m - bw, s(16)));
        w.item(CLOSE)
            .set_rect(Rect::new(width - m - bw, by, bw, bh));
    }

    /// Shows the controls of tab `page`.
    fn show_page(&self, w: Hwnd, page: usize) {
        let search = page == TAB_SEARCH;
        w.item(TREE).set_visible(!search);
        if let Some(l) = self.query_label.get() {
            l.set_visible(search);
        }
        w.item(QUERY).set_visible(search);
        w.item(RESULTS).set_visible(search);
    }

    fn topic(&self, w: Hwnd) -> RichEdit {
        RichEdit::of(w.item(TOPIC))
    }

    /// Where anchor `a` is in the control.
    fn anchor_at(&self, a: &str) -> Option<usize> {
        let at = self
            .doc
            .borrow()
            .anchors
            .iter()
            .find(|(name, _)| anchor(name) == a)
            .map(|(_, at)| *at)?;
        Some(self.place(at))
    }

    /// Where position `at` of the topic's text is in the control.
    fn place(&self, at: usize) -> usize {
        let places = self.places.borrow();
        places.get(at).or(places.last()).copied().unwrap_or(at)
    }

    /// The position of the topic's text at position `at` in the control.
    fn position(&self, at: usize) -> usize {
        let places = self.places.borrow();
        if places.is_empty() {
            return at;
        }
        places.partition_point(|p| *p <= at).saturating_sub(1)
    }

    /// A link at `at`, a position in the control, was clicked: one in the
    /// topic is gone to here, one to another topic is reported.
    fn link(&self, w: Hwnd, at: usize) {
        let at = self.position(at);
        let href = self
            .doc
            .borrow()
            .links
            .iter()
            .find(|(start, end, _)| *start <= at && at < *end)
            .map(|(_, _, href)| href.clone());
        let Some(href) = href else { return };
        if let Some(a) = href.strip_prefix('#') {
            if let Some(at) = self.anchor_at(&anchor(a)) {
                self.topic(w).scroll_to(at);
            }
            return;
        }
        *self.followed.borrow_mut() = directory_of(&href);
        (self.on)(Act::Link);
    }
}

/// The DPI the message font's size in points is read at.
const BASE_DPI: u32 = 96;

/// About how wide a character of a table's text is, in twips.
const CHAR_TWIPS: usize = 110;
/// The widest a table's column is laid out before its text wraps, in
/// twips.
const MOST_COLUMN: usize = 4000;
/// The space between a cell's border and its text, left and right, in
/// twips.
const CELL_GAP: usize = 100;
/// How far a table is in from the text's left, in twips.
const TABLE_LEFT: usize = 160;
/// The space above and below a cell's text, in twips.
const CELL_SPACE: usize = 60;

/// A piece of a paragraph: its text, none of it a paragraph's end, and the
/// run it is from.
struct Piece<'a> {
    text: String,
    run: &'a doc::Run,
}

/// The topic as an RTF document: its runs as they look, in the message
/// font `face` at `points`, a table's rows (the paragraphs whose runs
/// have tab stops, a tab between cells) as rows of bordered cells, the
/// first a centred heading when all of it is bold, as FLTK's help view
/// draws a table's `<th>` row. A table `wide` says is wide (in the order
/// of the tables) is stretched by its last column to `width` twips, as
/// FLTK's help view draws a table given a width. Links are coloured and
/// underlined; they are made links once the text is in.
fn rtf(d: &Doc, face: &str, points: u16, wide: &[bool], width: usize) -> String {
    let mut wide = wide.iter().copied();
    let mut paragraphs: Vec<Vec<Piece<'_>>> = vec![Vec::new()];
    for run in &d.runs {
        for (i, part) in run.text.split('\r').enumerate() {
            if i > 0 {
                paragraphs.push(Vec::new());
            }
            if !part.is_empty()
                && let Some(p) = paragraphs.last_mut()
            {
                p.push(Piece {
                    text: part.to_owned(),
                    run,
                });
            }
        }
    }
    // Text ending in a paragraph's end leaves an empty one after it, which
    // is the control's own last paragraph.
    if paragraphs.last().is_some_and(Vec::is_empty) {
        paragraphs.pop();
    }
    let mut out = format!(
        "{{\\rtf1\\ansi\\deff0\\uc1{{\\fonttbl{{\\f0\\fnil {};}}{{\\f1\\fmodern {};}}}}\
         {{\\colortbl ;\\red0\\green102\\blue204;}}\n",
        escape(face),
        escape(MONO_FACE)
    );
    let table_row = |p: &[Piece<'_>]| p.iter().any(|piece| !piece.run.tabs.is_empty());
    let mut i = 0;
    while i < paragraphs.len() {
        if table_row(&paragraphs[i]) {
            let tabs = &paragraphs[i][0].run.tabs;
            let mut end = i;
            while end < paragraphs.len()
                && table_row(&paragraphs[end])
                && paragraphs[end].iter().all(|p| p.run.tabs == *tabs)
            {
                end += 1;
            }
            let fill = wide.next().unwrap_or(false).then_some(width);
            table(&mut out, &paragraphs[i..end], points, fill);
            i = end;
        } else {
            out.push_str("\\pard ");
            for piece in &paragraphs[i] {
                run_rtf(&mut out, &piece.text, piece.run, points);
            }
            out.push_str("\\par\n");
            i += 1;
        }
    }
    out.push('}');
    out
}

/// Adds the rows `rows` (paragraphs of pieces, a tab between cells) to
/// `out` as an RTF table, its columns as wide as their text up to
/// [`MOST_COLUMN`], the last widened to reach `fill` twips when given.
fn table(out: &mut String, rows: &[Vec<Piece<'_>>], points: u16, fill: Option<usize>) {
    // Each row's cells, each a list of pieces.
    let cells: Vec<Vec<Vec<(&str, &doc::Run)>>> = rows
        .iter()
        .map(|row| {
            let mut cells = vec![Vec::new()];
            for piece in row {
                for (i, part) in piece.text.split('\t').enumerate() {
                    if i > 0 {
                        cells.push(Vec::new());
                    }
                    if !part.is_empty()
                        && let Some(c) = cells.last_mut()
                    {
                        c.push((part, piece.run));
                    }
                }
            }
            cells
        })
        .collect();
    let columns = cells.iter().map(Vec::len).max().unwrap_or(1);
    let mut widths = vec![0; columns];
    for row in &cells {
        for (n, cell) in row.iter().enumerate() {
            let chars: usize = cell.iter().map(|(t, _)| t.trim().chars().count()).sum();
            widths[n] = widths[n].max((chars * CHAR_TWIPS).min(MOST_COLUMN));
        }
    }
    if let Some(fill) = fill {
        let right = TABLE_LEFT + widths.iter().map(|w| w + 3 * CELL_GAP).sum::<usize>();
        if let Some(last) = widths.last_mut() {
            *last += fill.saturating_sub(right);
        }
    }
    let border = "\\brdrs\\brdrw15";
    let mut definition = format!("\\trowd\\trgaph{CELL_GAP}\\trleft{TABLE_LEFT}");
    let mut x = TABLE_LEFT;
    for w in &widths {
        x += w + 3 * CELL_GAP;
        definition.push_str(&format!(
            "\\clvertalc\\clbrdrt{border}\\clbrdrl{border}\\clbrdrb{border}\\clbrdrr{border}\\cellx{x}"
        ));
    }
    for (r, row) in cells.iter().enumerate() {
        let heading = r == 0
            && row
                .iter()
                .flatten()
                .all(|(t, run)| run.bold || t.trim().is_empty());
        out.push_str(&definition);
        out.push('\n');
        for n in 0..columns {
            out.push_str(&format!(
                "\\pard\\intbl\\sb{CELL_SPACE}\\sa{CELL_SPACE}{} ",
                if heading { "\\qc" } else { "" }
            ));
            for (text, run) in row.get(n).map_or(&[][..], Vec::as_slice) {
                run_rtf(out, text, run, points);
            }
            out.push_str("\\cell ");
        }
        out.push_str("\\row\n");
    }
}

/// Adds `text`, of `run`, to `out` as an RTF group in the run's look.
fn run_rtf(out: &mut String, text: &str, run: &doc::Run, points: u16) {
    let size = run.points.unwrap_or(u32::from(points)) * 2;
    out.push_str(&format!(
        "{{\\f{}\\fs{size}{}{}{} {}}}",
        u8::from(run.mono),
        if run.bold { "\\b" } else { "" },
        if run.italic { "\\i" } else { "" },
        if run.link { "\\cf1\\ul" } else { "" },
        escape(text)
    ));
}

/// `text` as RTF's text: ASCII, its specials escaped, a tab a tab, and
/// anything else as its UTF-16 units.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\\' | '{' | '}' => {
                out.push('\\');
                out.push(c);
            }
            '\t' => out.push_str("\\tab "),
            ' '..='~' => out.push(c),
            _ => {
                let mut units = [0u16; 2];
                for u in c.encode_utf16(&mut units) {
                    // RTF's numbers are signed 16-bit.
                    out.push_str(&format!("\\u{}?", *u as i16));
                }
            }
        }
    }
    out
}

/// Where each position of `text`, and its end, is in `raw`, the same text
/// as a rich edit control holds it: with a table's structure characters
/// as well, and a cell's end where `text` has a tab or a row's end.
fn places(text: &[u16], raw: &[u16]) -> Vec<usize> {
    /// A cell's end, a row's start and a row's end.
    const CELL: u16 = 0x0007;
    const ROW_START: u16 = 0xFFF9;
    const ROW_END: u16 = 0xFFFB;
    const CR: u16 = 0x000D;
    const TAB: u16 = 0x0009;
    let mut out = Vec::with_capacity(text.len() + 1);
    let mut j = 0;
    for &u in text {
        while let Some(&r) = raw.get(j) {
            let same = r == u || (r == CELL && (u == TAB || u == CR));
            if same || !matches!(r, CELL | ROW_START | ROW_END | CR) {
                break;
            }
            j += 1;
        }
        out.push(j);
        j = (j + 1).min(raw.len());
    }
    out.push(j);
    out
}

/// Where FLTK's help view says it is once it has tried to load `address`:
/// the address up to its last `/`.
fn directory_of(address: &str) -> String {
    address
        .rsplit_once('/')
        .map_or_else(String::new, |(d, _)| d.to_owned())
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
                *size = (scale(640, w.dpi()), scale(400, w.dpi()));
                Reply::Handled
            }
            Event::StaticBackground { control, window } => {
                *window = st.query_label.get() == Some(control);
                Reply::Handled
            }
            // The status line in its status's colour, as FLTK's.
            Event::StaticColour { id: STATUS, colour } => {
                *colour = qsa_ui::native::status_colour(st.status.get());
                Reply::Handled
            }
            Event::TabChanged { id: TABS } => {
                st.show_page(w, Tabs::of(w.item(TABS)).selected().unwrap_or(0));
                Reply::Handled
            }
            Event::Command {
                id: QUERY,
                code: code::EDIT_CHANGE,
            } => {
                (st.on)(Act::Search);
                Reply::Handled
            }
            Event::Command {
                id,
                code: code::CLICKED,
            } => {
                let a = match id {
                    BACK => Act::Back,
                    FORWARD => Act::Forward,
                    HOME => Act::Home,
                    PRINT => Act::Print,
                    CLOSE | id::CANCEL => {
                        w.set_visible(false);
                        return Reply::Handled;
                    }
                    _ => return Reply::Default,
                };
                (st.on)(a);
                Reply::Handled
            }
            Event::Close => {
                w.set_visible(false);
                Reply::Handled
            }
            Event::TreeSelection { id: TREE, item } => {
                let key = st.keys.borrow().get(&item).cloned();
                if let Some(key) = key {
                    (st.on)(Act::Contents(key));
                }
                Reply::Default
            }
            Event::ListSelection { id: RESULTS } => {
                (st.on)(Act::Result);
                Reply::Default
            }
            Event::ListCell {
                id: RESULTS,
                row,
                cell,
                ..
            } => {
                if let Some(t) = st.titles.borrow().get(row) {
                    cell.text.clone_from(t);
                }
                Reply::Handled
            }
            Event::Link { id: TOPIC, at } => {
                st.link(w, at);
                Reply::Handled
            }
            // F1 in Help is Help on Help: Home.
            Event::Help => {
                (st.on)(Act::Home);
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

    fn topic(&self) -> RichEdit {
        self.st.topic(self.hwnd())
    }

    fn tree(&self) -> TreeView {
        TreeView::of(self.hwnd().item(TREE))
    }

    fn results(&self) -> ListView {
        ListView::of(self.hwnd().item(RESULTS))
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

    fn run_modal(&self) {
        self.show();
        while self.shown() {
            qsa_ui::rt::wait();
        }
    }

    fn hide(&self) {
        self.hwnd().set_visible(false);
    }

    fn title(&self) -> String {
        self.hwnd().text()
    }

    fn set_title(&self, title: &str) {
        self.hwnd().set_text(title);
    }

    fn set_document(&self, html: &str) {
        let d = doc::runs(html);
        let base = Font::message(BASE_DPI);
        let topic = self.topic();
        // Which tables are given a width (the help's long ones,
        // `width="96%"`), and the 96 % of the pane's width they take.
        let wide: Vec<bool> = html
            .match_indices("<table")
            .map(|(i, _)| {
                html[i..]
                    .split('>')
                    .next()
                    .is_some_and(|t| t.contains("width="))
            })
            .collect();
        let pane = topic.hwnd();
        let px = usize::try_from(pane.client_rect().width).unwrap_or(0);
        let width = px * 1440 / pane.dpi().max(1) as usize * 96 / 100;
        topic.set_rtf(&rtf(&d, base.face(), base.points(BASE_DPI), &wide, width));
        let text: Vec<u16> = d.text.encode_utf16().collect();
        let places = places(&text, &topic.raw_text());
        for (start, end, _) in &d.links {
            if let (Some(s), Some(e)) = (places.get(*start), places.get(*end)) {
                topic.set_link(*s, *e);
            }
        }
        *self.st.places.borrow_mut() = places;
        *self.st.doc.borrow_mut() = d;
    }

    fn top(&self) -> i32 {
        i32::try_from(self.topic().first_visible_line()).unwrap_or(0)
    }

    fn set_top(&self, top: i32) {
        self.topic()
            .scroll_to_line(usize::try_from(top).unwrap_or(0));
    }

    fn to_anchor(&self, anchor: &str) {
        if let Some(at) = self.st.anchor_at(anchor) {
            self.topic().scroll_to(at);
        }
    }

    fn find(&self, text: &str) {
        let (start, len) = {
            let d = self.st.doc.borrow();
            let Some(i) = d
                .text
                .to_lowercase()
                .find(&text.to_lowercase())
                .filter(|i| d.text.is_char_boundary(*i))
            else {
                return;
            };
            (
                d.text[..i].encode_utf16().count(),
                text.encode_utf16().count(),
            )
        };
        let (start, end) = (self.st.place(start), self.st.place(start + len));
        let topic = self.topic();
        topic.select(start, end);
        topic.scroll_to(start);
    }

    fn load_link(&self, address: &str) {
        *self.st.followed.borrow_mut() = directory_of(address);
    }

    fn followed(&self) -> String {
        self.st.followed.borrow().clone()
    }

    fn contents_add(&self, parent: Option<&str>, key: &str, label: &str) {
        let tree = self.tree();
        let p = parent.and_then(|p| self.st.items.borrow().get(p).copied());
        if let Some(item) = tree.add(p, label) {
            self.st.items.borrow_mut().insert(key.to_owned(), item);
            self.st.keys.borrow_mut().insert(item, key.to_owned());
        }
        // Groups are open, as FLTK's tree has them.
        if let Some(p) = p {
            tree.expand(p, true);
        }
    }

    fn contents_select(&self, key: &str) {
        let item = self.st.items.borrow().get(key).copied();
        if let Some(item) = item {
            let tree = self.tree();
            tree.select(item);
            tree.ensure_visible(item);
        }
    }

    fn query(&self) -> String {
        self.hwnd().item(QUERY).text()
    }

    fn set_query(&self, text: &str) {
        self.hwnd().item(QUERY).set_text(text);
    }

    fn set_results(&self, titles: &[&str]) {
        *self.st.titles.borrow_mut() = titles.iter().map(|t| (*t).to_owned()).collect();
        let results = self.results();
        results.select(None);
        results.set_row_count(titles.len());
        results.redraw_visible();
    }

    fn result_selected(&self) -> Option<usize> {
        self.results().selected()
    }

    fn status(&self) -> String {
        self.hwnd().item(STATUS).text()
    }

    fn set_status(&self, text: &str, status: Status) {
        self.st.status.set(status);
        let line = self.hwnd().item(STATUS);
        line.set_text(text);
        // Drawn again for the colour, should only that have changed.
        line.redraw();
    }

    fn set_can_go(&self, back: bool, forward: bool) {
        self.st.can_go.set((back, forward));
        self.hwnd().item(BACK).set_enabled(back);
        self.hwnd().item(FORWARD).set_enabled(forward);
    }

    fn can_go(&self) -> (bool, bool) {
        self.st.can_go.get()
    }

    fn select_tab(&self, tab: usize) {
        Tabs::of(self.hwnd().item(TABS)).select(tab);
        self.st.show_page(self.hwnd(), tab);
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

/// Makes the Help window, not shown, centred on the main monitor; its
/// controls tell `on` what they are asked.
pub(super) fn build(on: Rc<dyn Fn(Act)>) -> Box<dyn View> {
    let st = Rc::new(State {
        on,
        fonts: RefCell::new(Vec::new()),
        query_label: Cell::new(None),
        items: RefCell::new(HashMap::new()),
        keys: RefCell::new(HashMap::new()),
        titles: RefCell::new(Vec::new()),
        doc: RefCell::new(Doc::default()),
        places: RefCell::new(Vec::new()),
        followed: RefCell::new(String::new()),
        can_go: Cell::new((false, false)),
        status: Cell::new(Status::Neutral),
    });
    let dpi = qsa_win32::metrics::system_dpi();
    let hwnd = Window::create(
        WindowOptions {
            title: "Help",
            size: Some((scale(W, dpi), scale(H, dpi))),
            menu: None,
            owner: None,
            dialog_keys: true,
        },
        Rc::new(Handle(st.clone())),
    )
    .expect("the Help window can be made");
    let r = hwnd.client_rect();
    st.layout(hwnd, r.width, r.height);
    qsa_ui::native::centre(hwnd, None);
    Box::new(NativeView {
        st,
        owner: Native(hwnd),
    })
}
