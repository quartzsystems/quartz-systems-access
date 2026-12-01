// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Help on Windows: a window of the common controls with the FLTK window's
//! buttons, Contents and Search tabs and status line, behind the same
//! [`View`]. The topic is shown in a rich edit control, made from its HTML
//! by [`super::doc`]; a click on a link is reported as FLTK's help view
//! reports one, by where it went.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use fltk::app;
use qsa_ui::Owner;
use qsa_ui::native::Native;
use qsa_ui::statusbar::Status;
use qsa_win32::controls::{self, Tabs};
use qsa_win32::metrics::scale;
use qsa_win32::{
    Align, Column, Event, Font, Handler, Hwnd, ListView, Rect, Reply, RichEdit, Run, TreeItem,
    TreeView, Window, WindowOptions, code, id,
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
    /// Where the last link clicked went.
    followed: RefCell<String>,
    can_go: Cell<(bool, bool)>,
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

    /// Where anchor `a` is in the topic.
    fn anchor_at(&self, a: &str) -> Option<usize> {
        self.doc
            .borrow()
            .anchors
            .iter()
            .find(|(name, _)| anchor(name) == a)
            .map(|(_, at)| *at)
    }

    /// A link at `at` was clicked: one in the topic is gone to here, one
    /// to another topic is reported.
    fn link(&self, w: Hwnd, at: usize) {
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
            app::wait();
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
        let runs: Vec<Run> = d
            .runs
            .iter()
            .map(|r| Run {
                text: r.text.clone(),
                bold: r.bold,
                italic: r.italic,
                mono: r.mono,
                link: r.link,
                points: r.points,
                tabs: r.tabs.clone(),
            })
            .collect();
        *self.st.doc.borrow_mut() = d;
        self.topic().set_runs(&runs, MONO_FACE);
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
        let topic = self.topic();
        topic.select(start, start + len);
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

    fn set_status(&self, text: &str, _status: Status) {
        self.hwnd().item(STATUS).set_text(text);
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
        followed: RefCell::new(String::new()),
        can_go: Cell::new((false, false)),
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
