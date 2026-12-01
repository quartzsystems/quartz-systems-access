// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Help: the topics, and the window that shows them.
//!
//! - The topics are the Markdown files in `help/`, made into HTML and plain
//!   text when the program is built (`build/help.rs`) and kept in the
//!   binary. Nothing is read from disk, no browser is opened and no
//!   network is used.
//! - [`show`] opens a topic: **Help > Help Topics**, F1 in a window
//!   ([`attach`]) and a dialog's Help button all come here. Code names a
//!   topic by its constant in [`topic`], which the build makes from the
//!   topics there are, so a topic that does not exist cannot be asked for.
//! - The window has Contents (the topics as a tree) and Search (plain
//!   substring match over titles and text) on the left, the topic in
//!   FLTK's help view on the right, and Back, Forward, Home and Print
//!   above. Print writes the topic as a PDF through `qsa-print`.
//! - While a modal dialog is open, Help opens as a modal window over it
//!   (a window that is not modal would not take the keyboard or the mouse
//!   until the dialog closed).

pub mod doc;
pub mod print;
#[cfg(windows)]
mod win;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::OnceLock;

#[cfg(not(windows))]
use fltk::app;
#[cfg(not(windows))]
use fltk::enums::Align;
#[cfg(not(windows))]
use fltk::enums::CallbackTrigger;
#[cfg(not(windows))]
use fltk::enums::Event;
#[cfg(not(windows))]
use fltk::enums::FrameType;
#[cfg(not(windows))]
use fltk::enums::Key;
#[cfg(not(windows))]
use fltk::enums::Shortcut;
#[cfg(not(windows))]
use fltk::frame::Frame;
#[cfg(not(windows))]
use fltk::input::Input;
#[cfg(not(windows))]
use fltk::misc::HelpView;
#[cfg(not(windows))]
use fltk::prelude::*;
#[cfg(not(windows))]
use fltk::tree::Tree;
#[cfg(not(windows))]
use fltk::tree::TreeReason;
#[cfg(not(windows))]
use fltk::tree::TreeSelect;
#[cfg(not(windows))]
use fltk::window::Window;
use qsa_ui::Glyph;
use qsa_ui::MessageBox;
use qsa_ui::Owner;
#[cfg(not(windows))]
use qsa_ui::Tabs;
#[cfg(not(windows))]
use qsa_ui::controls;
#[cfg(not(windows))]
use qsa_ui::controls::Switch;
#[cfg(not(windows))]
use qsa_ui::listtable::Cell as ListCell;
#[cfg(not(windows))]
use qsa_ui::listtable::ListTable;
#[cfg(not(windows))]
use qsa_ui::propdialog::center_on;
#[cfg(not(windows))]
use qsa_ui::propdialog::show_placed;
use qsa_ui::statusbar::Status;
#[cfg(not(windows))]
use qsa_ui::statusbar::StatusLine;
#[cfg(not(windows))]
use qsa_ui::theme;
#[cfg(not(windows))]
use qsa_ui::theme::colors;

use crate::files;

/// One topic.
#[derive(Debug)]
pub struct Topic {
    /// Its name: the Markdown file's, without `.md`.
    pub slug: &'static str,
    pub title: &'static str,
    /// The heading Contents lists it under; empty for none.
    pub group: &'static str,
    /// The topic for the help view. `@@` in a link's address stands for
    /// the number [`Viewer`] gives each showing.
    pub html: &'static str,
    /// The topic as plain text, 80 columns wide: a heading's line starts
    /// with [`HEADING`], a line that must not be wrapped again with
    /// [`FIXED`].
    pub text: &'static str,
    /// The anchors a link may go to: its headings', and each message ID's
    /// in the messages reference.
    pub anchors: &'static [&'static str],
}

include!(concat!(env!("OUT_DIR"), "/help.rs"));

/// Starts a heading's line in [`Topic::text`].
pub const HEADING: char = '\u{1}';
/// Starts a line of [`Topic::text`] that is laid out already.
pub const FIXED: char = '\u{2}';

/// The topic Home shows.
pub const HOME: &str = topic::GETTING_STARTED;

/// The path the help view is given for a link to another topic:
/// `/qsa-help/<showing>/<topic>/<anchor or ->/x`.
const LINK_ROOT: &str = "/qsa-help/";

/// The topic named `slug`.
pub fn find(slug: &str) -> Option<&'static Topic> {
    TOPICS.iter().find(|t| t.slug == slug)
}

/// A heading's anchor, and a link's fragment as it is matched: lower case,
/// each run of other characters one hyphen, none at the ends.
pub fn anchor(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_owned()
}

/// Lower case, the layout marks gone and every run of white space one
/// space: how titles, text and what is searched for are compared.
fn folded(text: &str) -> String {
    let plain: String = text
        .chars()
        .filter(|c| *c != HEADING && *c != FIXED)
        .collect();
    plain
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Each topic's title and text as Search compares them.
fn search_index() -> &'static [(String, String)] {
    static INDEX: OnceLock<Vec<(String, String)>> = OnceLock::new();
    INDEX.get_or_init(|| {
        TOPICS
            .iter()
            .map(|t| (folded(t.title), folded(t.text)))
            .collect()
    })
}

/// The topics whose title or text contains `query` as it is typed (plain
/// substring, case and line breaks ignored): those with it in the title
/// first, each group in Contents order. An empty query finds nothing.
pub fn search(query: &str) -> Vec<&'static Topic> {
    let q = folded(query);
    if q.is_empty() {
        return Vec::new();
    }
    let index = search_index();
    let in_title = |i: &usize| index[*i].0.contains(&q);
    let in_text = |i: &usize| !index[*i].0.contains(&q) && index[*i].1.contains(&q);
    let all = 0..TOPICS.len();
    all.clone()
        .filter(in_title)
        .chain(all.filter(in_text))
        .map(|i| &TOPICS[i])
        .collect()
}

/// Where a link the help view was given leads: the topic and the anchor,
/// when `directory` (what the view says it last loaded from) is a link of
/// showing `showing`.
fn link_target(directory: &str, showing: u32) -> Option<(String, Option<String>)> {
    let tail = directory
        .replace('\\', "/")
        .rsplit_once(&format!("{LINK_ROOT}{showing}/"))?
        .1
        .to_owned();
    let mut parts = tail.split('/');
    let slug = parts.next().filter(|s| !s.is_empty())?.to_owned();
    let anchor = parts.next().filter(|a| !a.is_empty() && *a != "-");
    Some((slug, anchor.map(str::to_owned)))
}

/// A topic's HTML for showing number `showing`.
fn html_for(t: &Topic, showing: u32) -> String {
    t.html.replace("@@", &showing.to_string())
}

/// Window width.
pub const W: i32 = 1000;
/// Window height.
pub const H: i32 = 640;
/// Width of the Contents and Search side.
const SIDE_W: i32 = 340;

/// Tab indexes.
pub const TAB_CONTENTS: usize = 0;
pub const TAB_SEARCH: usize = 1;

/// A place Back or Forward returns to.
#[derive(Clone, Copy)]
struct Place {
    topic: &'static Topic,
    /// How far down the topic was scrolled, as the view counts it.
    top: i32,
}

#[derive(Default)]
struct Nav {
    current: Option<&'static Topic>,
    back: Vec<Place>,
    forward: Vec<Place>,
    /// The number of the showing on screen: it is in every link's address,
    /// so a link followed from an earlier showing is told apart.
    showing: u32,
    /// The topic on screen, as the view was given it.
    html: String,
    /// The topics Search lists.
    found: Vec<&'static Topic>,
}

/// What the controls ask for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    Back,
    Forward,
    Home,
    Print,
    /// A row of Contents was selected: its key.
    Contents(String),
    /// What Search is for changed.
    Search,
    /// A row of Search's list was selected.
    Result,
    /// A link was clicked (see [`View::followed`]).
    Link,
}

/// What the logic asks of the window. Contents' rows are named by key: a
/// topic's slug, or a group's [`group_key`].
pub(crate) trait View {
    fn owner(&self) -> &dyn Owner;
    fn shown(&self) -> bool;
    /// Shows and raises the window.
    fn show(&self);
    /// Shows the window over a modal dialog, and returns when it is closed.
    fn run_modal(&self);
    fn hide(&self);
    fn title(&self) -> String;
    fn set_title(&self, title: &str);
    /// Shows a topic's HTML, at the top.
    fn set_document(&self, html: &str);
    /// How far down the topic is scrolled.
    fn top(&self) -> i32;
    fn set_top(&self, top: i32);
    /// Scrolls to an anchor (folded by [`anchor`]).
    fn to_anchor(&self, anchor: &str);
    /// Marks the first place `text` is in the topic, and scrolls to it.
    fn find(&self, text: &str);
    /// Does what a click on a link to `address` does, but tells nobody.
    fn load_link(&self, address: &str);
    /// Where the last link clicked went, as [`link_target`] reads it.
    fn followed(&self) -> String;
    /// Adds a row to Contents, under `parent`'s.
    fn contents_add(&self, parent: Option<&str>, key: &str, label: &str);
    /// Selects a row of Contents.
    fn contents_select(&self, key: &str);
    fn query(&self) -> String;
    fn set_query(&self, text: &str);
    fn set_results(&self, titles: &[&str]);
    fn result_selected(&self) -> Option<usize>;
    fn status(&self) -> String;
    fn set_status(&self, text: &str, status: Status);
    fn set_can_go(&self, back: bool, forward: bool);
    fn can_go(&self) -> (bool, bool);
    fn select_tab(&self, tab: usize);
    fn view(&self) -> qsa_ui::goldens::View;
}

/// The key of a group's row in Contents.
fn group_key(group: &str) -> String {
    format!("group:{group}")
}

/// A tree path's item name: `/` and `\` would start a new level.
#[cfg(not(windows))]
fn tree_name(title: &str) -> String {
    title.replace('\\', "\\\\").replace('/', "\\/")
}

/// The window drawn with FLTK (every platform but Windows).
#[cfg(not(windows))]
struct FltkView {
    window: Window,
    tabs: Tabs,
    tree: Tree,
    query: Input,
    results: ListTable,
    view: HelpView,
    status: StatusLine,
    back: Switch,
    forward: Switch,
    /// Contents' rows: the tree's path for each key.
    paths: Rc<RefCell<Vec<(String, String)>>>,
}

#[cfg(not(windows))]
fn build_fltk(on: Rc<dyn Fn(Act)>) -> FltkView {
    let m = 8;
    let bh = theme::BUTTON_H;
    let bw = theme::BUTTON_W;
    let mut window = Window::new(0, 0, W, H, None);
    window.set_label("Help");
    window.set_icon(Some(qsa_ui::glyph::app_icon()));
    window.set_color(colors::FACE);
    window.size_range(640, 400, 0, 0);

    // Back, Forward, Home and Print.
    let mut x = m;
    let mut tool = |label: &str, tip: &str, gap: i32, act: Act| {
        let mut b = controls::button(x, m, bw, bh, label);
        b.set_tooltip(tip);
        let on = on.clone();
        b.set_callback(move |_| on(act.clone()));
        x += bw + gap;
        b
    };
    let mut back = tool("Back", "The topic shown before this one", 4, Act::Back);
    let mut forward = tool("Forward", "The topic Back was selected in", 4, Act::Forward);
    tool("Home", "The first topic", 14, Act::Home);
    tool("Print...", "Write this topic to a PDF file", 0, Act::Print);
    let mut filler = Frame::new(x, m, W - x - m, bh, None);
    filler.set_frame(FrameType::NoBox);

    let top = m + bh + 8;
    let bottom = H - m - bh - 4;
    let mut tabs = Tabs::new(m, top, SIDE_W, bottom - top);
    let mut tree = None;
    tabs.add_page("Contents", |r| {
        let mut t = Tree::new(r.x - 6, r.y - 6, r.w + 12, r.h + 12, None);
        t.set_frame(FrameType::FlatBox);
        t.set_color(colors::WINDOW);
        t.set_select_mode(TreeSelect::Single);
        t.set_item_label_font(theme::UI_FONT);
        t.set_item_label_size(theme::UI_SIZE);
        t.set_show_root(false);
        tree = Some(t);
    });
    let mut search = None;
    tabs.add_page("Search", |r| {
        let fh = theme::FIELD_H;
        let mut l = controls::label(r.x, r.y, r.w, 18, "Search for:");
        l.set_align(Align::Left | Align::Inside);
        let mut q = controls::field(r.x, r.y + 20, r.w, fh);
        q.set_trigger(CallbackTrigger::Changed);
        q.set_tooltip("Topics whose title or text contains exactly this");
        let ly = r.y + 20 + fh + 8;
        let list = ListTable::new(r.x, ly, r.w, r.y + r.h - ly, &[("Topic", r.w - 4)]);
        search = Some((q, list));
    });
    let mut tree = tree.expect("the Contents page is built");
    let (mut query, mut results) = search.expect("the Search page is built");

    let vx = m + SIDE_W + 6;
    let mut view = HelpView::new(vx, top, W - vx - m, bottom - top, None);
    view.set_frame(FrameType::DownBox);
    view.set_color(colors::WINDOW);
    view.set_text_font(theme::UI_FONT);
    view.set_text_size(theme::UI_SIZE + 1);
    view.set_text_color(colors::TEXT);
    view.set_selection_color(colors::SELECTION);

    let status = StatusLine::new(m, H - m - bh, W - 3 * m - bw, bh);
    let mut close = controls::default_button(W - m - bw, H - m - bh, bw, bh, "Close");
    window.end();
    window.resizable(&view);
    let mut wc = window.clone();
    close.set_callback(move |_| wc.hide());

    let paths: Rc<RefCell<Vec<(String, String)>>> = Rc::default();
    {
        let on = on.clone();
        let paths = paths.clone();
        tree.set_callback(move |t| {
            if t.callback_reason() != TreeReason::Selected {
                return;
            }
            let Some(path) = t.callback_item().and_then(|i| t.item_pathname(&i).ok()) else {
                return;
            };
            let key = paths
                .borrow()
                .iter()
                .find(|(_, p)| *p == path)
                .map(|(k, _)| k.clone());
            if let Some(key) = key {
                on(Act::Contents(key));
            }
        });
    }
    let o = on.clone();
    query.set_callback(move |_| o(Act::Search));
    let o = on.clone();
    results.on_select(move |_| o(Act::Result));
    // A link was clicked if the view, once it has handled the release,
    // says it tried to load one of this showing's addresses.
    let o = on.clone();
    view.handle(move |_, ev| {
        if ev == Event::Released {
            let o = o.clone();
            app::add_timeout3(0.0, move |_| o(Act::Link));
        }
        false
    });
    // F1 in Help is Help on Help: Home.
    let o = on;
    window.handle(move |_, ev| {
        if is_f1(ev) {
            o(Act::Home);
            return true;
        }
        false
    });
    center_on(&mut window, None);

    FltkView {
        window,
        tabs,
        tree,
        query,
        results,
        view,
        status,
        back: Switch::for_button(&mut back),
        forward: Switch::for_button(&mut forward),
        paths,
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

    fn show(&self) {
        show_placed(&mut self.window.clone());
    }

    fn run_modal(&self) {
        let mut w = self.window.clone();
        w.make_modal(true);
        show_placed(&mut w);
        while w.shown() {
            qsa_ui::rt::wait();
        }
    }

    fn hide(&self) {
        self.window.clone().hide();
    }

    fn title(&self) -> String {
        self.window.label()
    }

    fn set_title(&self, title: &str) {
        self.window.clone().set_label(title);
    }

    fn set_document(&self, html: &str) {
        let mut view = self.view.clone();
        view.set_value(html);
        view.set_top_line(0);
        view.set_left_line(0);
    }

    fn top(&self) -> i32 {
        self.view.top_line()
    }

    fn set_top(&self, top: i32) {
        self.view.clone().set_top_line(top);
    }

    fn to_anchor(&self, anchor: &str) {
        self.view.clone().set_top_line_string(anchor);
    }

    fn find(&self, text: &str) {
        let _ = self.view.find(text, 0);
    }

    fn load_link(&self, address: &str) {
        let _ = self.view.clone().load(address);
    }

    fn followed(&self) -> String {
        self.view.directory().to_string_lossy().into_owned()
    }

    fn contents_add(&self, parent: Option<&str>, key: &str, label: &str) {
        let path = {
            let paths = self.paths.borrow();
            match parent.and_then(|p| paths.iter().find(|(k, _)| k == p)) {
                Some((_, p)) => format!("{p}/{}", tree_name(label)),
                None => tree_name(label),
            }
        };
        self.tree.clone().add(&path);
        self.paths.borrow_mut().push((key.to_owned(), path));
        self.tree.clone().redraw();
    }

    fn contents_select(&self, key: &str) {
        let path = self
            .paths
            .borrow()
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, p)| p.clone());
        let mut tree = self.tree.clone();
        if let Some(item) = path.and_then(|p| tree.find_item(&p)) {
            let _ = tree.select_only(&item, false);
            tree.redraw();
        }
    }

    fn query(&self) -> String {
        self.query.value()
    }

    fn set_query(&self, text: &str) {
        self.query.clone().set_value(text);
    }

    fn set_results(&self, titles: &[&str]) {
        let rows = titles.iter().map(|t| vec![ListCell::from(*t)]).collect();
        self.results.clone().set_rows(rows);
    }

    fn result_selected(&self) -> Option<usize> {
        self.results.selected()
    }

    fn status(&self) -> String {
        self.status.text()
    }

    fn set_status(&self, text: &str, status: Status) {
        self.status.clone().set(text, status);
    }

    fn set_can_go(&self, back: bool, forward: bool) {
        self.back.set_enabled(back);
        self.forward.set_enabled(forward);
    }

    fn can_go(&self) -> (bool, bool) {
        (self.back.is_enabled(), self.forward.is_enabled())
    }

    fn select_tab(&self, tab: usize) {
        self.tabs.clone().select(tab);
    }

    fn view(&self) -> qsa_ui::goldens::View {
        self.window.clone().into()
    }
}

/// The Help window.
pub struct Viewer {
    view: Box<dyn View>,
    nav: RefCell<Nav>,
    /// Set while the logic changes Contents or Search's list, so that what
    /// the controls say of it is not taken for a choice.
    selecting: Cell<bool>,
}

/// Builds the Help window, showing Home. It is not shown.
pub fn build() -> Rc<Viewer> {
    let viewer = Rc::new_cyclic(|me: &std::rc::Weak<Viewer>| {
        let me = me.clone();
        let on: Rc<dyn Fn(Act)> = Rc::new(move |a| {
            if let Some(v) = me.upgrade() {
                v.act(a);
            }
        });
        #[cfg(windows)]
        let view = win::build(on);
        #[cfg(not(windows))]
        let view: Box<dyn View> = Box::new(build_fltk(on));
        Viewer {
            view,
            nav: RefCell::new(Nav::default()),
            selecting: Cell::new(false),
        }
    });
    viewer.fill_contents();
    viewer.go(HOME, None);
    viewer
}

impl Viewer {
    fn act(&self, a: Act) {
        match a {
            Act::Back => self.go_back(),
            Act::Forward => self.go_forward(),
            Act::Home => self.go_home(),
            Act::Print => self.print(),
            Act::Contents(key) => self.contents_chosen(&key),
            Act::Search => self.search_now(),
            Act::Result => self.result_chosen(),
            Act::Link => self.link_followed(),
        }
    }

    /// Fills Contents: a row for each topic, under its group.
    fn fill_contents(&self) {
        let mut groups: Vec<&str> = Vec::new();
        self.selecting.set(true);
        for t in TOPICS {
            if t.group.is_empty() {
                self.view.contents_add(None, t.slug, t.title);
                continue;
            }
            if !groups.contains(&t.group) {
                self.view.contents_add(None, &group_key(t.group), t.group);
                groups.push(t.group);
            }
            self.view
                .contents_add(Some(&group_key(t.group)), t.slug, t.title);
        }
        self.selecting.set(false);
    }

    /// The topic on screen.
    pub fn current(&self) -> Option<&'static Topic> {
        self.nav.borrow().current
    }

    /// The topics Search lists.
    pub fn found(&self) -> Vec<&'static Topic> {
        self.nav.borrow().found.clone()
    }

    /// The text in the status line.
    pub fn status_text(&self) -> String {
        self.view.status()
    }

    /// The window's title.
    pub fn title(&self) -> String {
        self.view.title()
    }

    /// Whether Back and Forward have somewhere to go.
    pub fn can_go(&self) -> (bool, bool) {
        self.view.can_go()
    }

    /// Brings Contents ([`TAB_CONTENTS`]) or Search ([`TAB_SEARCH`]) to
    /// the front.
    pub fn select_tab(&self, tab: usize) {
        self.view.select_tab(tab);
    }

    /// The window as a screenshot view.
    pub fn view(&self) -> qsa_ui::goldens::View {
        self.view.view()
    }

    /// Shows topic `slug` (at `anchor`, a heading's or a message ID's),
    /// remembering the topic it replaces for Back. An unknown topic is
    /// reported as `QAD0050` and nothing changes.
    pub fn go(&self, slug: &str, anchor: Option<&str>) -> bool {
        let Some(t) = find(slug) else {
            let m = qsa_msg::message(qsa_msg::id::HELP_TOPIC_NOT_FOUND, &[slug]);
            crate::log!("{m}");
            self.view.set_status(&m.to_string(), Status::Error);
            return false;
        };
        {
            let mut nav = self.nav.borrow_mut();
            if let Some(from) = nav.current
                && !std::ptr::eq(from, t)
            {
                let top = self.view.top();
                nav.back.push(Place { topic: from, top });
                nav.forward.clear();
            }
        }
        self.display(t, anchor, 0);
        true
    }

    /// Puts a topic on screen.
    fn display(&self, t: &'static Topic, anchor: Option<&str>, top: i32) {
        let html = {
            let mut nav = self.nav.borrow_mut();
            nav.current = Some(t);
            nav.showing += 1;
            nav.html = html_for(t, nav.showing);
            nav.html.clone()
        };
        self.view.set_document(&html);
        match anchor.map(self::anchor).filter(|a| !a.is_empty()) {
            Some(a) => self.view.to_anchor(&a),
            None => self.view.set_top(top),
        }
        self.view.set_title(&format!("Help - {}", t.title));
        self.view.set_status("", Status::Neutral);
        self.selecting.set(true);
        self.view.contents_select(t.slug);
        self.selecting.set(false);
        let nav = self.nav.borrow();
        self.view
            .set_can_go(!nav.back.is_empty(), !nav.forward.is_empty());
    }

    /// Back: the topic shown before this one, where it was scrolled to.
    pub fn go_back(&self) {
        self.step(true);
    }

    /// Forward: the topic Back was selected in.
    pub fn go_forward(&self) {
        self.step(false);
    }

    /// Back, or Forward.
    fn step(&self, back: bool) {
        let to = {
            let mut nav = self.nav.borrow_mut();
            let here = nav.current.map(|topic| Place {
                topic,
                top: self.view.top(),
            });
            let to = if back {
                nav.back.pop()
            } else {
                nav.forward.pop()
            };
            if let (Some(_), Some(here)) = (&to, here) {
                if back {
                    nav.forward.push(here);
                } else {
                    nav.back.push(here);
                }
            }
            to
        };
        if let Some(p) = to {
            self.display(p.topic, None, p.top);
        }
    }

    /// Home: the first topic.
    pub fn go_home(&self) {
        self.go(HOME, None);
    }

    /// The addresses of the links to other topics in the topic on screen,
    /// as the view has them.
    pub fn link_addresses(&self) -> Vec<String> {
        let nav = self.nav.borrow();
        let mut out = Vec::new();
        let mut rest = nav.html.as_str();
        while let Some(i) = rest.find("href=\"") {
            rest = &rest[i + 6..];
            let Some(end) = rest.find('"') else { break };
            if rest[..end].starts_with(LINK_ROOT) {
                out.push(rest[..end].to_owned());
            }
            rest = &rest[end..];
        }
        out
    }

    /// Does what a click on a link with this address does: the view goes
    /// to it, and the topic it names is shown (see `link_followed`). For
    /// tests, which cannot click.
    pub fn click_link(&self, address: &str) {
        self.view.load_link(address);
        self.link_followed();
    }

    /// A row of Contents was selected.
    fn contents_chosen(&self, key: &str) {
        if self.selecting.get() {
            return;
        }
        // A group's own row shows nothing.
        if find(key).is_some() {
            self.go(key, None);
        }
    }

    /// Lists the topics that contain what is typed in Search.
    pub fn search_for(&self, text: &str) {
        self.selecting.set(true);
        self.view.set_query(text);
        self.selecting.set(false);
        self.search_now();
    }

    fn search_now(&self) {
        if self.selecting.get() {
            return;
        }
        let text = self.view.query();
        let found = search(&text);
        let titles: Vec<&str> = found.iter().map(|t| t.title).collect();
        let said = match (text.trim().is_empty(), found.len()) {
            (true, _) => String::new(),
            (false, 0) => format!("No topic contains \"{}\".", text.trim()),
            (false, 1) => "1 topic found.".to_owned(),
            (false, n) => format!("{n} topics found."),
        };
        self.nav.borrow_mut().found = found;
        // Filling the list clears its selection, which must not be taken
        // for a row chosen.
        self.selecting.set(true);
        self.view.set_results(&titles);
        self.selecting.set(false);
        self.view.set_status(&said, Status::Neutral);
    }

    /// A row of Search's list was selected: its topic, at the first place
    /// the text searched for is.
    fn result_chosen(&self) {
        if self.selecting.get() {
            return;
        }
        let Some(i) = self.view.result_selected() else {
            return;
        };
        let t = self.nav.borrow().found.get(i).copied();
        if let Some(t) = t
            && self.go(t.slug, None)
        {
            let q = self.view.query();
            if !q.trim().is_empty() {
                self.view.find(q.trim());
            }
        }
    }

    /// Follows the link the view was just clicked on, if it was one.
    ///
    /// FLTK's help view can follow a link to another document only by
    /// loading a file, and this build of it has no hook to give it the
    /// document instead. So a link to a topic is written as a path that
    /// names no file, with the topic in it: the view fails to load it,
    /// remembers the path as where it is, and this reads that and shows
    /// the topic. Nothing is read from disk for it, and an address the
    /// view would hand to a browser is never written (the build refuses
    /// links out of Help). The window on Windows reports a click the same
    /// way.
    fn link_followed(&self) {
        let showing = self.nav.borrow().showing;
        let directory = self.view.followed();
        if let Some((slug, anchor)) = link_target(&directory, showing) {
            self.follow(&slug, anchor.as_deref());
        }
    }

    /// Goes where a link leads, putting the topic it was in back on screen
    /// if the link's topic does not exist.
    pub fn follow(&self, slug: &str, anchor: Option<&str>) {
        if !self.go(slug, anchor)
            && let Some(t) = self.current()
        {
            let said = self.view.status();
            self.display(t, None, 0);
            self.view.set_status(&said, Status::Error);
        }
    }

    /// Print: the topic as a PDF file.
    fn print(&self) {
        let Some(t) = self.current() else { return };
        let Some(path) = files::choose_save(
            "Print Help Topic to PDF",
            "PDF files (*.pdf)\tAll Files (*)",
            &files::file_name_for(t.title, "pdf"),
        ) else {
            return;
        };
        let path = files::with_extension(path, "pdf");
        if path.exists()
            && MessageBox::new(
                "Print Help Topic to PDF",
                &format!("{} already exists.\n\nReplace it?", path.display()),
            )
            .buttons(&["Replace", "Cancel"], 1, 1)
            .run(Some(self.view.owner()))
                != 0
        {
            return;
        }
        let written = print::pdf(t)
            .map_err(|e| e.to_string())
            .and_then(|bytes| std::fs::write(&path, bytes).map_err(|e| e.to_string()));
        match written {
            Ok(()) => self.view.set_status(
                &format!("{} printed to {}.", t.title, path.display()),
                Status::Neutral,
            ),
            Err(e) => {
                let text = format!("{} could not be written: {e}", path.display());
                crate::log!("Help: {text}");
                self.view.set_status(&text, Status::Error);
                MessageBox::new("Help", &text)
                    .glyph(Glyph::Cross)
                    .run(Some(self.view.owner()));
            }
        }
    }
}

thread_local! {
    static WINDOW: RefCell<Option<Rc<Viewer>>> = const { RefCell::new(None) };
}

#[cfg(not(windows))]
/// Whether `ev` is F1 pressed alone.
pub fn is_f1(ev: Event) -> bool {
    matches!(ev, Event::KeyDown | Event::Shortcut)
        && app::event_key() == Key::F1
        && !app::event_state().intersects(Shortcut::Ctrl | Shortcut::Alt | Shortcut::Shift)
}

#[cfg(not(windows))]
/// Makes F1 in `window` open `topic` (a constant of [`topic`]). A window
/// with a handler of its own calls [`is_f1`] and [`show`] from it instead.
pub fn attach<W: WidgetBase + WindowExt>(window: &mut W, topic: &'static str) {
    attach_at(window, topic, None);
}

#[cfg(not(windows))]
/// [`attach`], at a heading of the topic.
pub fn attach_at<W: WidgetBase + WindowExt>(
    window: &mut W,
    topic: &'static str,
    anchor: Option<&'static str>,
) {
    window.handle(move |_, ev| {
        if is_f1(ev) {
            show_at(topic, anchor);
            return true;
        }
        false
    });
}

#[cfg(not(windows))]
/// Gives a property dialog its help: the Help button and F1 open `topic`,
/// at `anchor` when given.
pub fn for_dialog(
    d: &mut qsa_ui::PropertyDialog,
    topic: &'static str,
    anchor: Option<&'static str>,
) {
    d.on_help(move || show_at(topic, anchor));
    attach_at(&mut d.window().clone(), topic, anchor);
}

/// The heading of Run Command and prompting that the Prompt dialog's help
/// opens at.
pub const PROMPTING: &str = "prompting-a-command";

/// The heading of Getting started that System Configurations and System
/// Properties open at.
pub const SYSTEM_CONFIGURATIONS: &str = "system-configurations";

/// Opens Help at a topic.
pub fn show(topic: &str) {
    show_at(topic, None);
}

/// Opens Help at the messages reference's entry for message `id`.
pub fn show_message(id: &str) {
    show_at(topic::MESSAGES_REFERENCE, Some(id));
}

/// Opens Help at a topic and, when given, a heading's or message's anchor
/// in it. With a modal dialog open, Help is a modal window over it, and
/// this returns when it is closed; otherwise the one Help window is shown
/// and raised.
pub fn show_at(topic: &str, anchor: Option<&str>) {
    if qsa_ui::rt::modal_open() {
        let v = build();
        v.go(topic, anchor);
        v.view.run_modal();
        return;
    }
    let existing = WINDOW.with(|w| w.borrow().clone());
    let v = match existing {
        Some(v) => v,
        None => {
            let v = build();
            WINDOW.with(|slot| *slot.borrow_mut() = Some(v.clone()));
            v
        }
    };
    v.go(topic, anchor);
    v.view.show();
}

/// Closes Help if it is open.
pub fn close() {
    if let Some(v) = WINDOW.with(|w| w.borrow_mut().take()) {
        v.view.hide();
    }
}

/// Whether the Help window is open.
pub fn shown() -> bool {
    WINDOW.with(|w| w.borrow().as_ref().is_some_and(|v| v.view.shown()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every link address in a topic's HTML: (topic, anchor).
    fn links(t: &Topic) -> Vec<(String, Option<String>)> {
        let mut out = Vec::new();
        let mut rest = t.html;
        while let Some(i) = rest.find("href=\"") {
            rest = &rest[i + 6..];
            let end = rest.find('"').expect("a closed attribute");
            let href = &rest[..end];
            match href.strip_prefix('#') {
                Some(a) => out.push((t.slug.to_owned(), Some(a.to_owned()))),
                None => {
                    assert!(
                        href.starts_with(&format!("{LINK_ROOT}@@/")) && href.ends_with("/x"),
                        "{}: link {href} does not stay in Help",
                        t.slug
                    );
                    // As the view reports it once followed in showing 7.
                    let dir = href.replace("@@", "7");
                    let dir = dir.strip_suffix("/x").unwrap();
                    out.push(link_target(dir, 7).expect("a topic link"));
                }
            }
        }
        out
    }

    #[test]
    fn every_topic_named_from_code_exists() {
        // The constants are made from the topics there are; these are the
        // ones windows, dialogs and Help buttons open.
        for slug in [
            HOME,
            topic::GETTING_STARTED,
            topic::SIGNING_ON,
            topic::VERIFY_CONNECTION,
            topic::DISPLAY_5250,
            topic::PRINTER_5250,
            topic::SESSION_MANAGER,
            topic::RUN_COMMAND,
            topic::PRINTER_OUTPUT,
            topic::RUN_SQL,
            topic::SCHEMAS,
            topic::DATA_TRANSFER,
            topic::QSACCESS_RUN,
            topic::INTEGRATED_FILE_SYSTEM,
            topic::MESSAGES,
            topic::CERTIFICATE_MANAGEMENT,
            topic::INSTALLING,
            topic::KEYBOARD_REFERENCE,
            topic::MESSAGES_REFERENCE,
        ] {
            let t = find(slug).unwrap_or_else(|| panic!("no topic {slug}"));
            assert!(!t.title.is_empty() && t.html.contains("<h1>"), "{slug}");
        }
        assert_eq!(TOPICS.len(), 18);
        // And the heading System Configurations opens at.
        let start = find(topic::GETTING_STARTED).unwrap();
        assert!(start.anchors.contains(&SYSTEM_CONFIGURATIONS));
        let run = find(topic::RUN_COMMAND).unwrap();
        assert!(run.anchors.contains(&PROMPTING));
        assert!(find("no-such-topic").is_none());
    }

    #[test]
    fn every_internal_link_resolves() {
        let mut count = 0;
        for t in TOPICS {
            for (slug, a) in links(t) {
                let to = find(&slug)
                    .unwrap_or_else(|| panic!("{}: link to missing topic {slug}", t.slug));
                if let Some(a) = a {
                    assert!(
                        to.anchors.contains(&a.as_str()),
                        "{}: link to {slug}#{a}, which {slug} does not have",
                        t.slug
                    );
                }
                count += 1;
            }
        }
        assert!(count > 50, "only {count} links found");
        // No topic sends the view to a browser or to the network: every
        // link address was one of Help's own (checked in `links`), and
        // there is nothing else the view would fetch.
        for t in TOPICS {
            assert!(!t.html.contains("<img"), "{}", t.slug);
        }
    }

    #[test]
    fn every_message_is_in_the_reference_with_its_cause_and_recovery() {
        let r = find(topic::MESSAGES_REFERENCE).unwrap();
        let cat = qsa_msg::Catalogue::builtin();
        let mut n = 0;
        for id in cat.ids() {
            let d = cat.get(id).unwrap();
            assert!(r.anchors.contains(&anchor(id).as_str()), "{id}");
            assert!(
                r.html
                    .contains(&format!("<a name=\"{}\"></a><h2>{id}</h2>", anchor(id)))
            );
            let text = folded(r.text);
            for part in [&d.text, &d.cause, &d.recovery] {
                assert!(text.contains(&folded(part)), "{id}: {part}");
            }
            n += 1;
        }
        assert!(n > 130);
    }

    #[test]
    fn the_keyboard_reference_has_the_default_map() {
        let k = find(topic::KEYBOARD_REFERENCE).unwrap();
        let map = qsa_config::KeyMap::defaults();
        assert!(k.html.contains("<table border=\"1\">"));
        // A table with long rows is held to the view's width.
        let start = find(topic::GETTING_STARTED).unwrap();
        assert!(start.html.contains("<table border=\"1\" width=\"96%\">"));
        for (key, function) in &map.keys {
            let label = qsa_config::keymap::function_label(function);
            assert!(k.text.contains(key.as_str()), "{key}");
            assert!(k.html.contains(&format!(">{label}</td>")), "{label}");
        }
    }

    #[test]
    fn search_finds_a_known_phrase() {
        // A phrase of one topic's text.
        let found = search("client certificates are not used");
        let slugs: Vec<&str> = found.iter().map(|t| t.slug).collect();
        assert_eq!(slugs, [topic::CERTIFICATE_MANAGEMENT]);
        // Case and line breaks do not matter; a title match comes first.
        let found = search("  RUN   sql ");
        assert_eq!(found.first().map(|t| t.slug), Some(topic::RUN_SQL));
        assert!(found.len() > 1, "other topics mention Run SQL");
        // A message's text is found in the reference.
        let found = search("Function not yet available.");
        assert!(found.iter().any(|t| t.slug == topic::MESSAGES_REFERENCE));
        // Plain substring: no patterns, and nothing for nothing.
        assert!(search("run.*sql").is_empty());
        assert!(search("   ").is_empty());
        assert!(search("zzzz no topic says this").is_empty());
    }

    #[test]
    fn a_followed_link_is_read_from_where_the_view_says_it_is() {
        let t = |d: &str| link_target(d, 7);
        assert_eq!(
            t("/qsa-help/7/run-sql/commitment-control"),
            Some(("run-sql".into(), Some("commitment-control".into())))
        );
        assert_eq!(t("/qsa-help/7/run-sql/-"), Some(("run-sql".into(), None)));
        // As Windows may hand it back, and after an earlier link.
        assert_eq!(
            t("\\qsa-help\\6\\schemas\\-/qsa-help/7/messages/qad9001"),
            Some(("messages".into(), Some("qad9001".into())))
        );
        // A link of an earlier showing, and nothing followed yet.
        assert_eq!(t("/qsa-help/6/run-sql/-"), None);
        assert_eq!(t(""), None);
        assert_eq!(t("/qsa-help/7/"), None);
    }

    #[test]
    fn anchors_fold_as_the_build_folds_them() {
        assert_eq!(anchor("Commitment control"), "commitment-control");
        assert_eq!(anchor("QAD0040"), "qad0040");
        assert_eq!(anchor("  `.qdx` requests & runs "), "qdx-requests-runs");
        assert_eq!(folded("\u{1}Run  SQL\n\u{2}  a   b"), "run sql a b");
    }

    #[test]
    fn topics_keep_to_what_the_view_shows() {
        for t in TOPICS {
            assert!(t.html.starts_with("<html><head><title>"), "{}", t.slug);
            assert!(t.html.is_ascii(), "{}: text outside ASCII", t.slug);
            assert!(!t.text.is_empty(), "{}", t.slug);
            // Print's lines fit the page.
            for line in t.text.lines() {
                let n = line.trim_start_matches([HEADING, FIXED]).chars().count();
                assert!(n <= 100, "{}: a {n}-column line: {line}", t.slug);
            }
        }
        assert_eq!(TOPICS[0].slug, HOME);
    }
}
