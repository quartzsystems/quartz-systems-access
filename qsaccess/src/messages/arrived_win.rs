// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Message Arrived on Windows: a window of the common controls with the
//! FLTK window's parts, behind the same [`View`]. It opens without taking
//! the focus and flashes its taskbar button; Close is the default button,
//! and Enter in the reply presses Reply.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use qsa_ui::Owner;
use qsa_ui::chan::Sender;
use qsa_ui::native::Native;
use qsa_ui::statusbar::Status;
use qsa_win32::controls;
use qsa_win32::metrics::scale;
use qsa_win32::{Colour, Event, Font, Handler, Hwnd, Rect, Reply, Window, WindowOptions, code, id};

use super::arrived::{Act, H, View, W};

const HEADER: u16 = 100;
const FROM: u16 = 101;
const TEXT: u16 = 102;
const HELP: u16 = 103;
const REPLY_LABEL: u16 = 104;
const REPLY: u16 = 105;
const REPLY_BUTTON: u16 = 106;
const STATUS: u16 = 107;
const PREVIOUS: u16 = 108;
const NEXT: u16 = 109;
const POSITION: u16 = 110;
const OPEN: u16 = 111;
const CLOSE: u16 = id::OK;

struct State {
    tx: Sender<Act>,
    font: RefCell<Option<Font>>,
    bold: RefCell<Option<Font>>,
    status: Cell<Status>,
}

impl State {
    fn create(&self, w: Hwnd) {
        controls::status_text(w, HEADER, "");
        controls::status_text(w, FROM, "");
        controls::wrapped_text(w, TEXT);
        controls::text_view(w, HELP);
        controls::status_text(w, REPLY_LABEL, "");
        controls::edit(w, REPLY, false);
        controls::button(w, REPLY_BUTTON, "&Reply", false);
        controls::status_text(w, STATUS, "");
        controls::button(w, PREVIOUS, "&Previous", false);
        controls::button(w, NEXT, "&Next", false);
        controls::status_text(w, POSITION, "");
        controls::button(w, OPEN, "&Open Messages", false);
        controls::button(w, CLOSE, "Close", true);
        let dpi = w.dpi();
        let font = Font::message(dpi);
        let bold = Font::bold(dpi);
        w.set_font_all(&font);
        w.item(HEADER).set_font(&bold);
        w.item(TEXT).set_font(&bold);
        *self.font.borrow_mut() = Some(font);
        *self.bold.borrow_mut() = Some(bold);
    }

    fn layout(&self, w: Hwnd, width: i32, height: i32) {
        let s = |v: i32| scale(v, w.dpi());
        let (m, fh, bw, bh) = (s(12), s(21), s(75), s(23));
        let full = width - 2 * m;
        let mut y = m;
        w.item(HEADER).set_rect(Rect::new(m, y + s(3), full, s(16)));
        y += fh;
        w.item(FROM).set_rect(Rect::new(m, y + s(3), full, s(16)));
        y += fh + s(6);
        let th = 2 * fh;
        w.item(TEXT).set_rect(Rect::new(m, y, full, th));
        y += th + s(4);
        let by = height - m - bh;
        let status_y = by - s(8) - bh;
        let reply_y = status_y - s(8) - bh;
        w.item(HELP)
            .set_rect(Rect::new(m, y, full, (reply_y - s(8) - y).max(s(40))));
        let lw = s(160);
        w.item(REPLY_LABEL)
            .set_rect(Rect::new(m, reply_y + s(4), full - bw - s(6), s(16)));
        w.item(REPLY).set_rect(Rect::new(
            m + lw,
            reply_y + (bh - fh) / 2,
            full - lw - s(6) - bw,
            fh,
        ));
        w.item(REPLY_BUTTON)
            .set_rect(Rect::new(width - m - bw, reply_y, bw, bh));
        w.item(STATUS)
            .set_rect(Rect::new(m, status_y + s(4), full, s(16)));
        w.item(PREVIOUS).set_rect(Rect::new(m, by, bw, bh));
        w.item(NEXT).set_rect(Rect::new(m + bw + s(6), by, bw, bh));
        w.item(POSITION)
            .set_rect(Rect::new(m + 2 * bw + s(18), by + s(4), s(80), s(16)));
        let ow = bw + s(30);
        w.item(OPEN)
            .set_rect(Rect::new(width - m - bw - s(6) - ow, by, ow, bh));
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
            Event::Command {
                id,
                code: code::CLICKED,
            } => {
                let a = match id {
                    PREVIOUS => Act::Previous,
                    NEXT => Act::Next,
                    REPLY_BUTTON => Act::Reply,
                    OPEN => Act::Open,
                    // Enter in the reply answers; elsewhere it closes.
                    CLOSE if qsa_win32::focused() == Some(w.item(REPLY)) => Act::Reply,
                    CLOSE | id::CANCEL => Act::Close,
                    _ => return Reply::Default,
                };
                send(a);
                Reply::Handled
            }
            Event::Close => {
                send(Act::Close);
                Reply::Handled
            }
            Event::StaticColour { id: STATUS, colour } if st.status.get() != Status::Neutral => {
                let (r, g, b) = st.status.get().color().to_rgb();
                *colour = Some(Colour::rgb(r, g, b));
                Reply::Handled
            }
            Event::Help => {
                crate::help::show(crate::help::topic::MESSAGES);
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

    fn hide(&self) {
        self.hwnd().set_visible(false);
    }

    fn show_without_focus(&self) {
        // On the main monitor, never under the pointer.
        qsa_ui::native::centre(self.hwnd(), None);
        self.hwnd().show_no_activate();
    }

    fn ask_attention(&self) {
        self.hwnd().flash();
    }

    fn set_header(&self, text: &str) {
        self.hwnd().item(HEADER).set_text(text);
    }

    fn set_from(&self, text: &str) {
        self.hwnd().item(FROM).set_text(text);
    }

    fn set_text(&self, text: &str) {
        self.hwnd().item(TEXT).set_text(text);
    }

    fn set_help(&self, text: &str) {
        // An edit control breaks lines at CR LF only.
        let text = text.replace("\r\n", "\n").replace('\n', "\r\n");
        self.hwnd().item(HELP).set_text(&text);
    }

    fn set_reply_mode(&self, waiting: bool, label: &str) {
        let w = self.hwnd();
        w.item(REPLY_LABEL).set_text(label);
        if !waiting {
            w.item(REPLY).set_text("");
        }
        w.item(REPLY).set_visible(waiting);
        w.item(REPLY_BUTTON).set_visible(waiting);
    }

    fn reply(&self) -> String {
        self.hwnd().item(REPLY).text()
    }

    fn set_position(&self, text: &str, previous: bool, next: bool) {
        let w = self.hwnd();
        w.item(POSITION).set_text(text);
        w.item(PREVIOUS).set_enabled(previous);
        w.item(NEXT).set_enabled(next);
    }

    fn set_status(&self, text: &str, status: Status) {
        self.st.status.set(status);
        self.hwnd().item(STATUS).set_text(text);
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

/// Makes the window, empty and not shown; its controls send `tx` their
/// actions.
pub fn build(tx: Sender<Act>) -> Box<dyn View> {
    let st = Rc::new(State {
        tx,
        font: RefCell::new(None),
        bold: RefCell::new(None),
        status: Cell::new(Status::Neutral),
    });
    let dpi = qsa_win32::metrics::system_dpi();
    let hwnd = Window::create(
        WindowOptions {
            title: "Message Arrived",
            size: Some((scale(W, dpi), scale(H, dpi))),
            menu: None,
            owner: None,
            dialog_keys: true,
        },
        Rc::new(Handle(st.clone())),
    )
    .expect("the Message Arrived window can be made");
    let r = hwnd.client_rect();
    st.layout(hwnd, r.width, r.height);
    Box::new(NativeView {
        st,
        owner: Native(hwnd),
    })
}
