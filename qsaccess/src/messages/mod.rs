// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Messages (the main window's General group): a system's message queues
//! over its QAP session (version 6's `Messages` service).
//!
//! - Queue: My messages (`*Own`), System operator (`QSYSOPR`, offered only
//!   when the profile may read it), and Other queue... (library and name).
//! - The list is the queue newest first, 100 messages a page, with
//!   Previous and Next: Sent, Type ("Sender copy" for a sender's copy),
//!   Severity, ID, the first-level text, From user and From job, inquiries
//!   waiting for a reply in bold. A column heading sorts the page shown.
//!   While the queue is watched, new messages come in at the top as they
//!   arrive, and a reply marks what it answers as answered.
//! - The detail pane shows the selected message whole: its text, its
//!   second-level text as sent, who sent it, and its reply once answered.
//!   A reply leads to the message it answers; an answered inquiry or
//!   sender's copy to its reply.
//! - Reply: the reply field and Reply, for an inquiry waiting; an empty
//!   reply sends the message's default. A reply the message does not take
//!   shows the system's message (`CPF2420`) as it was sent.
//! - Remove the selected messages, or every answered and informational
//!   message on the queue, each after a confirmation with the count;
//!   inquiries not answered yet need a confirmation of their own, which
//!   says their senders get no reply.
//! - A double-click on a message, or Details..., shows it as the system
//!   sent it, as everywhere else.
//!
//! Before QAP version 6 Messages is not offered (`QAD5001`). The network
//! never runs on the GUI thread: a page is listed on a thread of its own,
//! which holds the shared client only to send.
//!
//! What the window does is [`MessagesWindow`]'s on every platform; what
//! shows it is a [`View`]: on Windows a window of the common controls
//! (`window_win`), elsewhere FLTK's ([`FltkView`]).

pub mod arrived;
#[cfg(windows)]
mod arrived_win;
pub mod model;
pub mod options;
pub mod send;
#[cfg(windows)]
mod send_win;
pub mod watching;
#[cfg(windows)]
mod window_win;

use qsa_ui::Owner;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc;

#[cfg(not(windows))]
use fltk::button::Button;
#[cfg(not(windows))]
use fltk::enums::Align;
#[cfg(not(windows))]
use fltk::enums::CallbackTrigger;
#[cfg(not(windows))]
use fltk::enums::FrameType;
#[cfg(not(windows))]
use fltk::enums::Key as KeyCode;
#[cfg(not(windows))]
use fltk::enums::Shortcut;
#[cfg(not(windows))]
use fltk::frame::Frame;
#[cfg(not(windows))]
use fltk::input::Input;
#[cfg(not(windows))]
use fltk::menu::Choice;
#[cfg(not(windows))]
use fltk::menu::MenuFlag;
#[cfg(not(windows))]
use fltk::prelude::*;
#[cfg(not(windows))]
use fltk::text::TextBuffer;
#[cfg(not(windows))]
use fltk::text::TextDisplay;
#[cfg(not(windows))]
use fltk::text::WrapMode;
#[cfg(not(windows))]
use fltk::window::Window;
use qap_client::messages::{PAGE, needs_reply};
use qap_client::proto::Op;
use qap_client::proto::ops::messages::{Key, ListMessages, Messages, Queue, QueuedMessage};
use qap_client::spool::Paging;
use qap_client::{Error, WatchEvent};
use qsa_config::System;
use qsa_msg::{Message, id};
use qsa_ui::MessageBox;
use qsa_ui::Status;
#[cfg(not(windows))]
use qsa_ui::StatusBar;
use qsa_ui::chan;
#[cfg(not(windows))]
use qsa_ui::chan::Emit;
#[cfg(not(windows))]
use qsa_ui::chan::MenuEmit;
#[cfg(not(windows))]
use qsa_ui::controls;
use qsa_ui::inputbox::InputBox;
#[cfg(not(windows))]
use qsa_ui::listtable::ListTable;
use qsa_ui::msgdetails::{self, SystemMessage};
#[cfg(not(windows))]
use qsa_ui::sampler::MENU_H;
#[cfg(not(windows))]
use qsa_ui::sampler::menu_bar;
#[cfg(not(windows))]
use qsa_ui::theme;
#[cfg(not(windows))]
use qsa_ui::theme::colors;

use crate::app::Shared;
use crate::qap::{self, Handle, lock};

use model::Link;

/// What the main window and messages call this function.
pub const FUNCTION: &str = "Messages";

/// Window width and height.
pub const W: i32 = 960;
pub const H: i32 = 640;

/// How often the window looks at its workers.
const POLL: f64 = 0.1;

/// Messages per request when the whole queue is looked through.
const WHOLE_PAGE: u32 = 500;

/// Keys per `RemoveMessages`: well under a frame.
const REMOVE_BATCH: usize = 1000;

/// What menus, buttons and the list ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmd {
    QueueChanged,
    Refresh,
    Previous,
    Next,
    Sort(usize),
    Selected,
    Details,
    Reply,
    Remove,
    RemoveAnswered,
    Link,
    Send,
    Options,
    Close,
    About,
    /// Help > Help Topics.
    HelpTopics,
}

/// What the logic asks of the window.
pub(crate) trait View {
    fn owner(&self) -> &dyn Owner;
    fn shown(&self) -> bool;
    /// Shows it over `parent`, where it was made.
    fn show(&self, parent: Option<&dyn Owner>);
    /// Brings it forward.
    fn raise(&self);
    fn hide(&self);
    /// The queue selector's entries, `at` chosen.
    fn set_queues(&self, entries: &[String], at: usize);
    fn queue_index(&self) -> usize;
    /// The page's rows, and which are bold.
    fn set_rows(&self, rows: Vec<Vec<qsa_ui::listtable::Cell>>, bold: Vec<bool>);
    fn select_rows(&self, rows: &[usize]);
    /// Scrolls the list so that `row` is in view (at the top, if it can).
    fn scroll_to(&self, row: usize);
    fn selected_rows(&self) -> Vec<usize>;
    fn selected(&self) -> Option<usize>;
    fn set_sort(&self, sort: Option<(usize, bool)>);
    fn set_paging(&self, text: &str, previous: bool, next: bool);
    fn set_detail(&self, text: &str);
    /// The link to a message's reply or inquiry, or none.
    fn set_link(&self, label: Option<&str>);
    /// Reply on or off; off, its field is emptied.
    fn set_reply_enabled(&self, on: bool);
    fn reply(&self) -> String;
    fn clear_reply(&self);
    fn set_message(&self, text: &str);
    fn set_status(&self, text: &str, status: Status);
    fn view(&self) -> qsa_ui::goldens::View;
}

/// The window drawn with FLTK (every platform but Windows).
#[cfg(not(windows))]
pub(crate) struct FltkView {
    window: Window,
    queue: Choice,
    list: ListTable,
    paging: Frame,
    previous: Button,
    next: Button,
    detail_text: TextBuffer,
    link: Button,
    reply: Input,
    reply_button: Button,
    status: StatusBar,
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

    fn raise(&self) {
        self.window.clone().show();
    }

    fn hide(&self) {
        self.window.clone().hide();
    }

    fn set_queues(&self, entries: &[String], at: usize) {
        let mut c = self.queue.clone();
        c.clear();
        for e in entries {
            c.add_choice(&e.replace('/', "\\/"));
        }
        c.set_value(at as i32);
    }

    fn queue_index(&self) -> usize {
        usize::try_from(self.queue.value()).unwrap_or(0)
    }

    fn set_rows(&self, rows: Vec<Vec<qsa_ui::listtable::Cell>>, bold: Vec<bool>) {
        let mut list = self.list.clone();
        list.set_rows(rows);
        list.set_bold(bold);
    }

    fn select_rows(&self, rows: &[usize]) {
        self.list.clone().select_rows(rows);
    }

    fn scroll_to(&self, row: usize) {
        self.list.table().clone().set_row_position(row as i32);
    }

    fn selected_rows(&self) -> Vec<usize> {
        self.list.selected_rows()
    }

    fn selected(&self) -> Option<usize> {
        self.list.selected()
    }

    fn set_sort(&self, sort: Option<(usize, bool)>) {
        self.list.clone().set_sort(sort);
    }

    fn set_paging(&self, text: &str, previous: bool, next: bool) {
        self.paging.clone().set_label(text);
        for (b, on) in [(&self.previous, previous), (&self.next, next)] {
            let mut b = b.clone();
            if on {
                b.activate();
            } else {
                b.deactivate();
            }
        }
        self.window.clone().redraw();
    }

    fn set_detail(&self, text: &str) {
        self.detail_text.clone().set_text(text);
    }

    fn set_link(&self, label: Option<&str>) {
        let mut link = self.link.clone();
        match label {
            Some(l) => {
                link.set_label(l);
                link.show();
            }
            None => link.hide(),
        }
    }

    fn set_reply_enabled(&self, on: bool) {
        let mut reply = self.reply.clone();
        let mut button = self.reply_button.clone();
        if on {
            reply.activate();
            button.activate();
        } else {
            reply.set_value("");
            reply.deactivate();
            button.deactivate();
        }
    }

    fn reply(&self) -> String {
        self.reply.value()
    }

    fn clear_reply(&self) {
        self.reply.clone().set_value("");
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

/// A look through the whole queue for a link's message: its place,
/// newest first, when it is there.
type Finding = mpsc::Receiver<Result<Option<u32>, Error>>;

/// What the window keeps.
struct St {
    system: System,
    state: Option<Shared>,
    handle: Option<Handle>,
    /// The signed-on profile, for `Own`'s name.
    profile: String,
    /// The selector's queues, in order; "Other queue..." follows them.
    queues: Vec<Queue>,
    queue: Queue,
    paging: Paging,
    /// The page shown, in the order shown.
    msgs: Vec<QueuedMessage>,
    sort: Option<(usize, bool)>,
    listing: Option<mpsc::Receiver<Result<Messages, Error>>>,
    /// List again once the request in flight is done.
    again: bool,
    /// Select where this leads once the page is in.
    select_after: Option<Link>,
    /// A link's message being looked for in the whole queue: its place,
    /// newest first.
    finding: Option<(Link, Finding)>,
}

/// One Messages window.
pub struct MessagesWindow {
    view: Box<dyn View>,
    rx: chan::Receiver<Cmd>,
    st: RefCell<St>,
    /// The messages selected before a refill, by key.
    keep: RefCell<Vec<Key>>,
}

thread_local! {
    static WINDOWS: RefCell<Vec<Rc<MessagesWindow>>> = const { RefCell::new(Vec::new()) };
    static TICKING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Why Messages is not available for `system`, if it is not: `QAD5001`
/// when its QAP version has no `Messages` service. A version not known does
/// not stop it: opening it finds out.
pub fn blocked(system: &str, version: Option<u16>) -> Option<Message> {
    let op = Op::ListMessages;
    match version {
        Some(v) if v < op.since() => Some(qap::version_needed(FUNCTION, system, op, v)),
        _ => None,
    }
}

/// The FLTK window for `system`; its menus and controls send `tx` their
/// commands.
#[cfg(not(windows))]
fn build_fltk(system: &str, tx: chan::Sender<Cmd>) -> FltkView {
    let mut window = Window::new(0, 0, W, H, None);
    window.set_label(&format!("{FUNCTION} - {system}"));
    window.set_icon(Some(qsa_ui::glyph::app_icon()));
    window.set_color(colors::FACE);
    window.size_range(640, 440, 0, 0);

    let mut menu = menu_bar(0, 0, W);
    let n = MenuFlag::Normal;
    let d = MenuFlag::MenuDivider;
    let mut add = |p: &str, sc: Shortcut, c: Cmd, f: MenuFlag| {
        menu.add_emit_to(p, sc, f, tx, c);
    };
    add("&File/&Send Message...", Shortcut::Ctrl | 'n', Cmd::Send, d);
    add("&File/&Close", Shortcut::Ctrl | 'w', Cmd::Close, n);
    add(
        "&View/&Refresh",
        Shortcut::None | KeyCode::F5,
        Cmd::Refresh,
        n,
    );
    add("&Messages/&Details...", Shortcut::None, Cmd::Details, d);
    add("&Messages/Re&ply", Shortcut::Ctrl | 'r', Cmd::Reply, n);
    add(
        "&Messages/&Remove",
        Shortcut::None | KeyCode::Delete,
        Cmd::Remove,
        n,
    );
    add(
        "&Messages/Remove All &Answered and Informational...",
        Shortcut::None,
        Cmd::RemoveAnswered,
        d,
    );
    add("&Messages/&Options...", Shortcut::None, Cmd::Options, n);
    add(
        "&Help/&Help Topics",
        Shortcut::None | KeyCode::F1,
        Cmd::HelpTopics,
        n,
    );
    add("&Help/&About...", Shortcut::None, Cmd::About, n);

    let (m, fh) = (8, theme::FIELD_H);
    let (bw, bh) = (theme::BUTTON_W, theme::BUTTON_H);
    let top = MENU_H + 8;
    let mut l = controls::label(m, top, 50, fh, "Queue:");
    l.set_align(Align::Left | Align::Inside);
    let mut queue = controls::combo(m + 50, top, 280, fh);
    queue.set_callback(move |_| tx.send(Cmd::QueueChanged));

    let status_y = H - StatusBar::HEIGHT;
    let reply_y = status_y - 8 - bh;
    let detail_h = 150;
    let detail_y = reply_y - 6 - detail_h;
    let py = detail_y - 8 - bh;
    let ly = top + fh + 8;
    let lh = py - 4 - ly;

    let mut list = ListTable::new(m - 2, ly, W - 2 * m + 4, lh, &model::COLUMNS);
    list.set_multi(true);
    list.on_select(move |_| tx.send(Cmd::Selected));
    list.on_activate(move |r| {
        if r.is_some() {
            tx.send(Cmd::Details);
        }
    });
    list.on_header_click(move |c| tx.send(Cmd::Sort(c)));

    let mut previous = controls::button(m, py, bw, bh, "Previous");
    previous.emit_to(tx, Cmd::Previous);
    let mut next = controls::button(m + bw + 6, py, bw, bh, "Next");
    next.emit_to(tx, Cmd::Next);
    let mut paging = Frame::new(m + 2 * bw + 18, py, 320, bh, None);
    paging.set_align(Align::Left | Align::Inside);
    paging.set_label_size(theme::UI_SIZE);

    let detail_text = TextBuffer::default();
    let mut detail = TextDisplay::new(m, detail_y, W - 2 * m, detail_h, None);
    detail.set_buffer(Some(detail_text.clone()));
    detail.set_frame(FrameType::BorderBox);
    detail.set_text_font(theme::UI_FONT);
    detail.set_text_size(theme::UI_SIZE);
    detail.wrap_mode(WrapMode::AtBounds, 0);

    let link_w = 220;
    let mut link = controls::button(m, reply_y, link_w, bh, "");
    link.emit_to(tx, Cmd::Link);
    link.hide();
    let rw = 260;
    let rx_ = W - m - bw - 6 - rw;
    let mut rl = controls::label(rx_ - 156, reply_y, 150, bh, "Reply (empty for default):");
    rl.set_align(Align::Right | Align::Inside);
    let mut reply = controls::field(rx_, reply_y + (bh - fh) / 2, rw, fh);
    reply.set_trigger(CallbackTrigger::EnterKeyAlways);
    reply.set_callback(move |_| tx.send(Cmd::Reply));
    let mut reply_button = controls::button(W - m - bw, reply_y, bw, bh, "Reply");
    reply_button.emit_to(tx, Cmd::Reply);
    reply.deactivate();
    reply_button.deactivate();

    let status = StatusBar::new(0, status_y, W);
    window.resizable(list.table());
    window.end();
    window.set_callback(move |_| tx.send(Cmd::Close));
    let _ = (menu, detail);
    FltkView {
        window,
        queue,
        list,
        paging,
        previous,
        next,
        detail_text,
        link,
        reply,
        reply_button,
        status,
    }
}

impl MessagesWindow {
    /// The window for `system` as `profile`, offering `QSYSOPR` when
    /// `operator`; not shown and not listing (screenshots use it so).
    pub fn build(system: &System, profile: &str, operator: bool) -> Rc<MessagesWindow> {
        let (tx, rx) = chan::channel::<Cmd>();
        #[cfg(windows)]
        let view: Box<dyn View> = window_win::build(&system.name, tx);
        #[cfg(not(windows))]
        let view: Box<dyn View> = Box::new(build_fltk(&system.name, tx));
        let mut queues = vec![Queue::Own];
        if operator {
            queues.push(Queue::SystemOperator);
        }
        let win = Rc::new(MessagesWindow {
            view,
            rx,
            keep: RefCell::new(Vec::new()),
            st: RefCell::new(St {
                system: system.clone(),
                state: None,
                handle: None,
                profile: profile.to_owned(),
                queues,
                queue: Queue::Own,
                paging: Paging::new(PAGE),
                msgs: Vec::new(),
                sort: None,
                listing: None,
                again: false,
                select_after: None,
                finding: None,
            }),
        });
        win.fill_selector();
        win
    }

    /// Shows `msgs` as the page from `start` of `total` on `queue`, without
    /// a system (screenshots), times in `sent`.
    pub fn show_messages(
        &self,
        queue: &Queue,
        start: u32,
        msgs: Vec<QueuedMessage>,
        total: u32,
        sent: &dyn Fn(i64) -> String,
    ) {
        {
            let mut st = self.st.borrow_mut();
            if !st.queues.contains(queue) {
                st.queues.push(queue.clone());
            }
            st.queue = queue.clone();
            st.paging.start = start;
            st.paging.update(total);
            st.msgs = msgs;
        }
        self.fill_selector();
        self.fill(sent);
    }

    /// Selects row `i`, scrolled into view, and shows it in the detail pane
    /// (screenshots).
    pub fn select_row(&self, i: usize, sent: &dyn Fn(i64) -> String) {
        self.view.select_rows(&[i]);
        self.view.scroll_to(i);
        self.show_detail(sent);
    }

    /// The system's name.
    pub fn system(&self) -> String {
        self.st.borrow().system.name.clone()
    }

    /// The queue shown.
    pub fn queue(&self) -> Queue {
        self.st.borrow().queue.clone()
    }

    /// The window as a screenshot view.
    pub fn view(&self) -> qsa_ui::goldens::View {
        self.view.view()
    }

    fn parent(&self) -> Option<&dyn Owner> {
        Some(self.view.owner())
    }

    fn queue_name(&self) -> String {
        let st = self.st.borrow();
        model::queue_name(&st.queue, &st.profile)
    }

    fn report(&self, text: &str) {
        crate::log!("{}: {text}", self.system());
        self.view.set_message(text);
    }

    fn fill_selector(&self) {
        let st = self.st.borrow();
        let mut entries: Vec<String> = st
            .queues
            .iter()
            .map(|q| model::queue_choice(q, &st.profile))
            .collect();
        entries.push("Other queue...".to_owned());
        let at = st.queues.iter().position(|q| *q == st.queue).unwrap_or(0);
        self.view.set_queues(&entries, at);
    }

    /// The rows from the page kept, keeping the selection by key.
    fn fill(&self, sent: &dyn Fn(i64) -> String) {
        let st = self.st.borrow();
        let rows = st.msgs.iter().map(|m| model::row(m, sent)).collect();
        self.view.set_rows(rows, model::bold(&st.msgs));
        let keep = self.keep.borrow();
        let again: Vec<usize> = st
            .msgs
            .iter()
            .enumerate()
            .filter(|(_, m)| keep.contains(&m.key))
            .map(|(i, _)| i)
            .collect();
        self.view.select_rows(&again);
        self.view.set_sort(st.sort);
        self.view.set_paging(
            &model::paging_line(&st.paging, st.msgs.len()),
            st.paging.has_previous(),
            st.paging.has_next(),
        );
        let sorted = st.sort.map(|(c, _)| model::COLUMNS[c].0);
        let line = model::list_line(
            st.paging.total,
            &model::queue_name(&st.queue, &st.profile),
            sorted,
        );
        drop(st);
        drop(keep);
        self.view.set_message(&line);
        self.show_detail(sent);
    }

    /// The messages selected, in the order shown.
    fn selected(&self) -> Vec<QueuedMessage> {
        let st = self.st.borrow();
        self.view
            .selected_rows()
            .into_iter()
            .filter_map(|i| st.msgs.get(i).cloned())
            .collect()
    }

    /// The message the detail pane, Reply and Details act on: the first
    /// selected.
    fn current(&self) -> Option<QueuedMessage> {
        let st = self.st.borrow();
        self.view.selected().and_then(|i| st.msgs.get(i).cloned())
    }

    fn keep_selection(&self) {
        *self.keep.borrow_mut() = self.selected().into_iter().map(|m| m.key).collect();
    }

    /// The detail pane, the link and Reply for the current message.
    fn show_detail(&self, sent: &dyn Fn(i64) -> String) {
        let m = self.current();
        self.view.set_detail(
            &m.as_ref()
                .map(|m| model::detail(m, sent))
                .unwrap_or_default(),
        );
        self.view
            .set_link(m.as_ref().and_then(Link::of).map(|l| l.label()));
        self.view
            .set_reply_enabled(m.as_ref().is_some_and(needs_reply));
    }

    /// Asks for the page in view, unless a request is in flight (then once
    /// it is done).
    pub fn list(&self) {
        let mut st = self.st.borrow_mut();
        let Some(h) = st.handle.clone() else { return };
        if st.listing.is_some() {
            st.again = true;
            return;
        }
        let req = ListMessages {
            queue: st.queue.clone(),
            newest_first: true,
            start: st.paging.start,
            max: st.paging.per_page,
        };
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(qap::call_unlocked(&h, Op::ListMessages, &req));
            qsa_ui::rt::awake();
        });
        st.listing = Some(rx);
    }

    /// Gives the window its waiting work; false once it is closed.
    fn pump(&self) -> bool {
        while let Some(c) = self.rx.recv() {
            self.command(c);
            if !self.view.shown() {
                return false;
            }
        }
        self.take_listing();
        self.take_finding();
        self.view.shown()
    }

    fn take_listing(&self) {
        let r = {
            let st = self.st.borrow();
            match st.listing.as_ref().map(mpsc::Receiver::try_recv) {
                Some(Ok(r)) => r,
                Some(Err(mpsc::TryRecvError::Empty)) | None => return,
                Some(Err(mpsc::TryRecvError::Disconnected)) => {
                    Err(Error::Closed(qap_client::Closed::ByClient))
                }
            }
        };
        let again = {
            let mut st = self.st.borrow_mut();
            st.listing = None;
            std::mem::take(&mut st.again)
        };
        match r {
            Ok(page) => {
                let (moved, select) = {
                    let mut st = self.st.borrow_mut();
                    let moved = st.paging.update(page.total);
                    let mut msgs = page.messages;
                    if let Some((c, asc)) = st.sort {
                        model::sort_page(&mut msgs, c, asc);
                    }
                    st.msgs = msgs;
                    (moved, st.select_after.take())
                };
                if let Some(l) = select {
                    let st = self.st.borrow();
                    *self.keep.borrow_mut() = st
                        .msgs
                        .iter()
                        .filter(|m| l.leads_to(m))
                        .map(|m| m.key)
                        .collect();
                }
                self.fill(&crate::splf::model::local_time);
                if moved || again {
                    self.list();
                }
            }
            Err(e) => {
                let x = qap::explain(&self.st.borrow().system, &e);
                self.report(&x.line());
                if x.server.is_some() && !again {
                    qap::show(self.parent(), &x);
                }
                if again {
                    self.list();
                }
            }
        }
    }

    fn take_finding(&self) {
        let (link, r) = {
            let st = self.st.borrow();
            match st.finding.as_ref().map(|(l, rx)| (*l, rx.try_recv())) {
                Some((l, Ok(r))) => (l, r),
                _ => return,
            }
        };
        self.st.borrow_mut().finding = None;
        match r {
            Ok(Some(at)) => {
                {
                    let mut st = self.st.borrow_mut();
                    st.paging.start = at / st.paging.per_page * st.paging.per_page;
                    st.sort = None;
                    st.select_after = Some(link);
                }
                self.list();
            }
            Ok(None) => self.report("That message is no longer on the queue."),
            Err(e) => {
                let x = qap::explain(&self.st.borrow().system, &e);
                self.report(&x.line());
            }
        }
    }

    /// A message the watch reported: on the first page it comes in at the
    /// top; a reply marks what it answers on the page as answered.
    pub fn arrived(&self, queue: &Queue, m: &QueuedMessage, sent: &dyn Fn(i64) -> String) {
        {
            let mut st = self.st.borrow_mut();
            if st.queue != *queue {
                return;
            }
            if let Some(k) = m.answers
                && let Some(t) = st.msgs.iter_mut().find(|x| x.key == k)
            {
                t.needs_reply = false;
                t.reply.get_or_insert_with(|| m.text.clone());
            }
            if !st.msgs.iter().any(|x| x.key == m.key) {
                st.paging.total = st.paging.total.saturating_add(1);
                if st.paging.start == 0 {
                    st.msgs.insert(0, m.clone());
                    if let Some((c, asc)) = st.sort {
                        model::sort_page(&mut st.msgs, c, asc);
                    }
                    let per = st.paging.per_page as usize;
                    st.msgs.truncate(per);
                }
            }
        }
        self.keep_selection();
        self.fill(sent);
    }

    fn command(&self, c: Cmd) {
        match c {
            Cmd::QueueChanged => self.queue_changed(),
            Cmd::Refresh => {
                self.keep_selection();
                self.list();
            }
            Cmd::Previous | Cmd::Next => {
                let moved = {
                    let mut st = self.st.borrow_mut();
                    if c == Cmd::Next {
                        st.paging.next_page()
                    } else {
                        st.paging.previous_page()
                    }
                };
                if moved {
                    self.keep.borrow_mut().clear();
                    self.view.scroll_to(0);
                    self.list();
                }
            }
            Cmd::Sort(col) => {
                self.keep_selection();
                {
                    let mut st = self.st.borrow_mut();
                    let asc = match st.sort {
                        Some((c, asc)) if c == col => !asc,
                        _ => false,
                    };
                    st.sort = Some((col, asc));
                    model::sort_page(&mut st.msgs, col, asc);
                }
                self.fill(&crate::splf::model::local_time);
            }
            Cmd::Selected => self.show_detail(&crate::splf::model::local_time),
            Cmd::Details => {
                if let Some(m) = self.current() {
                    details(self.parent(), &m);
                }
            }
            Cmd::Reply => self.reply(),
            Cmd::Remove => self.remove_selected(),
            Cmd::RemoveAnswered => self.remove_answered(),
            Cmd::Link => self.follow_link(),
            Cmd::Send => {
                let (state, system) = {
                    let st = self.st.borrow();
                    (st.state.clone(), st.system.name.clone())
                };
                if let Some(state) = state {
                    send::open(self.parent(), &state, &system, None);
                }
            }
            Cmd::Options => {
                let (state, system) = {
                    let st = self.st.borrow();
                    (st.state.clone(), st.system.name.clone())
                };
                if let Some(state) = state {
                    options::open(self.parent(), &state, &system);
                }
            }
            Cmd::Close => self.view.hide(),
            Cmd::About => crate::about::show(self.parent()),
            Cmd::HelpTopics => crate::help::show(crate::help::topic::MESSAGES),
        }
    }

    fn queue_changed(&self) {
        let at = self.view.queue_index();
        let n = self.st.borrow().queues.len();
        let q = if at < n {
            self.st.borrow().queues[at].clone()
        } else {
            let typed = InputBox::new("Other Queue", "Message queue (library/name):")
                .value("")
                .run(self.parent());
            match typed.as_deref().and_then(model::named_queue) {
                Some(q) => {
                    let mut st = self.st.borrow_mut();
                    if !st.queues.contains(&q) {
                        st.queues.push(q.clone());
                    }
                    q
                }
                None => {
                    if typed.is_some_and(|t| !t.trim().is_empty()) {
                        self.report("Type a message queue as LIBRARY/NAME.");
                    }
                    self.fill_selector();
                    return;
                }
            }
        };
        {
            let mut st = self.st.borrow_mut();
            st.queue = q;
            st.paging.start = 0;
            st.sort = None;
            st.msgs.clear();
        }
        self.keep.borrow_mut().clear();
        self.fill_selector();
        self.fill(&crate::splf::model::local_time);
        self.list();
    }

    fn handle_now(&self) -> Option<Handle> {
        self.st.borrow().handle.clone()
    }

    fn failed(&self, e: &Error) {
        let x = qap::explain(&self.st.borrow().system, e);
        self.report(&x.line());
        qap::show(self.parent(), &x);
    }

    fn reply(&self) {
        let Some(m) = self.current().filter(needs_reply) else {
            return;
        };
        let Some(h) = self.handle_now() else { return };
        let text = self.view.reply().trim().to_owned();
        let queue = self.queue();
        let key = m.key;
        let t = text.clone();
        match qap::busy(|| lock(&h).reply_message(&queue, key, &t)) {
            Ok(()) => {
                let what = if m.id.is_empty() {
                    format!("the inquiry from {}", m.from_user.trim())
                } else {
                    m.id.clone()
                };
                self.report(&qsa_msg::message(id::REPLY_SENT, &[&what]).to_string());
                {
                    let mut st = self.st.borrow_mut();
                    if let Some(x) = st.msgs.iter_mut().find(|x| x.key == key) {
                        x.needs_reply = false;
                        x.reply = Some(if text.is_empty() {
                            "(default)".into()
                        } else {
                            text
                        });
                    }
                }
                self.view.clear_reply();
                self.keep_selection();
                self.fill(&crate::splf::model::local_time);
                self.list();
            }
            Err(e) => self.failed(&e),
        }
    }

    fn remove_selected(&self) {
        let msgs = self.selected();
        if msgs.is_empty() {
            return;
        }
        let waiting = msgs.iter().filter(|m| !model::removable(m)).count();
        let q = self.queue_name();
        let asked = if waiting > 0 {
            ask_remove_waiting(self.parent(), waiting, msgs.len())
        } else {
            ask(
                self.parent(),
                "Remove",
                &format!("Remove {} from {q}?", count(msgs.len())),
            )
        };
        if asked {
            let keys: Vec<Key> = msgs.iter().map(|m| m.key).collect();
            self.remove(keys);
        }
    }

    fn remove_answered(&self) {
        let Some(h) = self.handle_now() else { return };
        let queue = self.queue();
        let found = qap::busy(|| whole_queue(&h, &queue));
        let all = match found {
            Ok(all) => all,
            Err(e) => return self.failed(&e),
        };
        let keys: Vec<Key> = all
            .iter()
            .filter(|m| model::removable(m))
            .map(|m| m.key)
            .collect();
        let q = self.queue_name();
        if keys.is_empty() {
            self.report(&format!("No answered or informational messages on {q}."));
            return;
        }
        let stay = all.len() - keys.len();
        let mut text = format!(
            "Remove {} answered and informational from {q}?",
            count(keys.len())
        );
        if stay > 0 {
            text.push_str(&format!(
                " {} waiting for a reply {} on the queue.",
                count(stay),
                if stay == 1 { "stays" } else { "stay" }
            ));
        }
        if ask(
            self.parent(),
            "Remove All Answered and Informational",
            &text,
        ) {
            self.remove(keys);
        }
    }

    /// Removes `keys` from the queue, in batches, all or none of each.
    fn remove(&self, keys: Vec<Key>) {
        let Some(h) = self.handle_now() else { return };
        let queue = self.queue();
        let n = keys.len();
        let r = qap::busy(|| {
            for batch in keys.chunks(REMOVE_BATCH) {
                lock(&h).remove_messages(&queue, batch)?;
            }
            Ok::<(), Error>(())
        });
        match r {
            Ok(()) => {
                let q = self.queue_name();
                self.report(
                    &qsa_msg::message(id::MESSAGES_REMOVED, &[&n.to_string(), &q]).to_string(),
                );
                self.keep.borrow_mut().clear();
            }
            Err(e) => self.failed(&e),
        }
        self.list();
    }

    fn follow_link(&self) {
        let Some(link) = self.current().as_ref().and_then(Link::of) else {
            return;
        };
        let at = self.st.borrow().msgs.iter().position(|m| link.leads_to(m));
        if let Some(i) = at {
            self.view.select_rows(&[i]);
            self.view.scroll_to(i);
            self.show_detail(&crate::splf::model::local_time);
            return;
        }
        let Some(h) = self.handle_now() else { return };
        let queue = self.queue();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let r = whole_queue(&h, &queue)
                .map(|all| all.iter().position(|m| link.leads_to(m)).map(|i| i as u32));
            let _ = tx.send(r);
            qsa_ui::rt::awake();
        });
        self.st.borrow_mut().finding = Some((link, rx));
        self.report("Looking for the message on the queue...");
    }
}

/// "1 message", "3 messages".
fn count(n: usize) -> String {
    if n == 1 {
        "1 message".into()
    } else {
        format!("{n} messages")
    }
}

fn ask(parent: Option<&dyn Owner>, title: &str, text: &str) -> bool {
    MessageBox::new(title, text)
        .buttons(&["Remove", "Cancel"], 1, 1)
        .run(parent)
        == 0
}

/// The confirmation of its own for removing inquiries not answered yet.
pub fn remove_waiting_box(waiting: usize, of: usize) -> MessageBox {
    let what = if waiting == of {
        if waiting == 1 {
            "The message is an inquiry".to_owned()
        } else {
            format!("All {waiting} messages are inquiries")
        }
    } else {
        format!("{waiting} of the {of} messages are inquiries")
    };
    MessageBox::new(
        "Remove Unanswered Inquiries",
        &format!(
            "{what} not answered yet. Their senders get no reply: a program waiting for one \
             goes on waiting until it ends some other way. Remove them anyway?"
        ),
    )
    .buttons(&["Remove", "Cancel"], 1, 1)
}

fn ask_remove_waiting(parent: Option<&dyn Owner>, waiting: usize, of: usize) -> bool {
    remove_waiting_box(waiting, of).run(parent) == 0
}

/// A message's Details, as the system sent it.
pub fn details(parent: Option<&dyn Owner>, m: &QueuedMessage) {
    let id = if m.id.is_empty() {
        model::type_word(m.kind)
    } else {
        m.id.as_str()
    };
    msgdetails::show_system_message(
        parent,
        None,
        &SystemMessage {
            id,
            severity: m.severity,
            text: &m.text,
            help: &m.help,
        },
    );
}

/// Every message of `queue`, newest first, holding the client only to
/// send each page.
pub fn whole_queue(h: &Handle, queue: &Queue) -> Result<Vec<QueuedMessage>, Error> {
    let mut all = Vec::new();
    loop {
        let req = ListMessages {
            queue: queue.clone(),
            newest_first: true,
            start: u32::try_from(all.len()).unwrap_or(u32::MAX),
            max: WHOLE_PAGE,
        };
        let page: Messages = qap::call_unlocked(h, Op::ListMessages, &req)?;
        let n = page.messages.len();
        all.extend(page.messages);
        if n == 0 || all.len() >= page.total as usize {
            return Ok(all);
        }
    }
}

/// Opens Messages for `system`, signing on first when this program has no
/// session on it. An open window for the system comes to the front.
pub fn open(parent: Option<&dyn Owner>, state: &Shared, system: &str) {
    let existing = WINDOWS.with(|v| {
        v.borrow()
            .iter()
            .find(|w| w.view.shown() && w.system().eq_ignore_ascii_case(system))
            .cloned()
    });
    if let Some(w) = existing {
        w.view.raise();
        return;
    }
    let Some(sys) = state.borrow().systems.get(system).cloned() else {
        return;
    };
    let Some(h) = qap::session(parent, state, &sys.name) else {
        return;
    };
    let unsupported = h.try_lock().ok().and_then(|mut c| {
        let has = c.version().unwrap_or(1);
        c.supports(Op::ListMessages).err().map(|_| has)
    });
    if let Some(has) = unsupported {
        let m = qap::version_needed(FUNCTION, &sys.name, Op::ListMessages, has);
        crate::log!("{m}");
        msgdetails::show_message(parent, &m);
        return;
    }
    let operator = match qap::busy(|| lock(&h).may_read_queue(&Queue::SystemOperator)) {
        Ok(may) => may,
        Err(e) => {
            crate::log!("QSYSOPR on {}: {e}", sys.name);
            false
        }
    };
    let profile = qap::signed_on(state, &sys.name).unwrap_or_default();
    let w = MessagesWindow::build(&sys, &profile, operator);
    {
        let mut st = w.st.borrow_mut();
        st.state = Some(state.clone());
        st.handle = Some(h);
    }
    w.view.show(parent);
    w.view
        .set_status(&format!("{}: {profile}", sys.name), Status::Active);
    w.list();
    WINDOWS.with(|v| v.borrow_mut().push(w));
    tick();
}

/// What `system`'s watches reported, for its Messages windows and Send
/// Message dialogs.
pub fn watch_events(system: &str, events: &[WatchEvent]) {
    send::watch_events(system, events);
    let windows: Vec<Rc<MessagesWindow>> = WINDOWS.with(|v| {
        v.borrow()
            .iter()
            .filter(|w| w.view.shown() && w.system().eq_ignore_ascii_case(system))
            .cloned()
            .collect()
    });
    for w in windows {
        for e in events {
            if let WatchEvent::Arrived { queue, message, .. } = e {
                w.arrived(queue, message, &crate::splf::model::local_time);
            }
        }
    }
}

fn tick() {
    if TICKING.with(|t| t.replace(true)) {
        return;
    }
    qsa_ui::rt::every(POLL, move || {
        let mut again = false;
        pump();
        if any_open() {
            again = true;
        } else {
            TICKING.with(|t| t.set(false));
        }
        again
    });
}

/// Gives every Messages window its waiting work and forgets closed ones.
pub fn pump() {
    let windows: Vec<Rc<MessagesWindow>> = WINDOWS.with(|v| v.borrow().clone());
    let open: Vec<bool> = windows.iter().map(|w| w.pump()).collect();
    send::pump();
    arrived::pump();
    WINDOWS.with(|v| {
        let mut i = 0;
        v.borrow_mut().retain(|_| {
            let keep = open.get(i).copied().unwrap_or(true);
            i += 1;
            keep
        });
    });
}

/// Whether any Messages window, Send Message dialog or Message Arrived is
/// open.
pub fn any_open() -> bool {
    WINDOWS.with(|v| v.borrow().iter().any(|w| w.view.shown()))
        || send::any_open()
        || arrived::any_open()
}
