// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Send Message on Windows: a window of the common controls with the FLTK
//! dialog's parts, behind the same [`View`]. Send is the default button;
//! Enter in the message starts a new line, as there.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use qsa_ui::Owner;
use qsa_ui::chan::Sender;
use qsa_ui::native::Native;
use qsa_ui::statusbar::Status;
use qsa_win32::controls;
use qsa_win32::metrics::scale;
use qsa_win32::{Colour, Event, Font, Handler, Hwnd, Rect, Reply, Window, WindowOptions, code, id};

use super::send::{Act, H, MAX_TEXT, View, W};

const TO_USER: u16 = 100;
const TO_QUEUE: u16 = 101;
const USER: u16 = 102;
const QUEUE: u16 = 103;
const TEXT: u16 = 104;
const INQUIRY: u16 = 105;
const WAITING: u16 = 106;
const REPLY: u16 = 107;
const STATUS: u16 = 108;
const SEND: u16 = id::OK;
const CLOSE: u16 = id::CANCEL;

struct State {
    tx: Sender<Act>,
    font: RefCell<Option<Font>>,
    bold: RefCell<Option<Font>>,
    group: Cell<Option<Hwnd>>,
    message_label: Cell<Option<Hwnd>>,
    status: Cell<Status>,
}

impl State {
    fn create(&self, w: Hwnd, to: Option<&str>) {
        self.group.set(Some(controls::group_box(w, "To")));
        controls::radio_button(w, TO_USER, "&User profile:", true);
        controls::radio_button(w, TO_QUEUE, "Message &queue:", false);
        controls::edit(w, USER, false);
        controls::edit(w, QUEUE, false);
        self.message_label
            .set(Some(controls::label(w, "&Message:")));
        controls::multiline_edit(w, TEXT, MAX_TEXT);
        controls::check_box(w, INQUIRY, "&Inquiry (wait for a reply)");
        controls::status_text(w, WAITING, "");
        controls::status_text(w, REPLY, "");
        controls::status_text(w, STATUS, "");
        controls::button(w, SEND, "&Send", true);
        controls::button(w, CLOSE, "Close", false);
        controls::set_checked(w.item(TO_USER), true);
        if let Some(t) = to {
            w.item(USER).set_text(t);
        }
        let dpi = w.dpi();
        let font = Font::message(dpi);
        let bold = Font::bold(dpi);
        w.set_font_all(&font);
        w.item(REPLY).set_font(&bold);
        *self.font.borrow_mut() = Some(font);
        *self.bold.borrow_mut() = Some(bold);
    }

    fn layout(&self, w: Hwnd, width: i32, height: i32) {
        let s = |v: i32| scale(v, w.dpi());
        let (m, fh, bw, bh) = (s(12), s(21), s(75), s(23));
        let gh = 2 * fh + s(38);
        if let Some(g) = self.group.get() {
            g.set_rect(Rect::new(m, m, width - 2 * m, gh));
        }
        let (gx, gy) = (m + s(10), m + s(20));
        let lw = s(120);
        w.item(TO_USER).set_rect(Rect::new(gx, gy, lw, fh));
        w.item(TO_QUEUE)
            .set_rect(Rect::new(gx, gy + fh + s(8), lw, fh));
        w.item(USER).set_rect(Rect::new(gx + lw, gy, s(140), fh));
        w.item(QUEUE).set_rect(Rect::new(
            gx + lw,
            gy + fh + s(8),
            width - 2 * m - s(20) - lw,
            fh,
        ));
        let mut y = m + gh + s(8);
        if let Some(l) = self.message_label.get() {
            l.set_rect(Rect::new(m, y + s(3), s(80), s(16)));
        }
        y += fh;
        let th = s(96);
        w.item(TEXT).set_rect(Rect::new(m, y, width - 2 * m, th));
        y += th + s(8);
        w.item(INQUIRY).set_rect(Rect::new(m, y, s(260), fh));
        y += fh + s(10);
        w.item(WAITING)
            .set_rect(Rect::new(m, y, width - 2 * m, s(16)));
        w.item(REPLY)
            .set_rect(Rect::new(m, y + fh, width - 2 * m, 2 * fh));
        let by = height - m - bh;
        w.item(STATUS).set_rect(Rect::new(
            m,
            by + s(4),
            width - 3 * m - 2 * bw - s(6),
            s(16),
        ));
        w.item(SEND)
            .set_rect(Rect::new(width - m - 2 * bw - s(6), by, bw, bh));
        w.item(CLOSE)
            .set_rect(Rect::new(width - m - bw, by, bw, bh));
    }
}

struct Handle {
    st: Rc<State>,
    to: Option<String>,
}

impl Handler for Handle {
    fn event(&self, w: Hwnd, event: Event<'_>) -> Reply {
        let st = &self.st;
        let send = |a: Act| st.tx.send(a);
        match event {
            Event::Create => {
                st.create(w, self.to.as_deref());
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
                    TO_USER | TO_QUEUE => Act::To,
                    SEND => Act::Send,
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

    fn show(&self) {
        self.hwnd().set_visible(true);
        self.hwnd().bring_to_front();
    }

    fn hide(&self) {
        self.hwnd().set_visible(false);
    }

    fn centre(&self, parent: Option<&dyn Owner>) {
        qsa_ui::native::centre(self.hwnd(), parent);
    }

    fn to_user(&self) -> bool {
        controls::checked(self.hwnd().item(TO_USER))
    }

    fn set_to_user_fields(&self, user: bool) {
        self.hwnd().item(USER).set_enabled(user);
        self.hwnd().item(QUEUE).set_enabled(!user);
    }

    fn user(&self) -> String {
        self.hwnd().item(USER).text()
    }

    fn queue(&self) -> String {
        self.hwnd().item(QUEUE).text()
    }

    fn text(&self) -> String {
        self.hwnd().item(TEXT).text()
    }

    fn set_text(&self, text: &str) {
        self.hwnd().item(TEXT).set_text(text);
    }

    fn inquiry(&self) -> bool {
        controls::checked(self.hwnd().item(INQUIRY))
    }

    fn set_inquiry(&self, on: bool) {
        controls::set_checked(self.hwnd().item(INQUIRY), on);
    }

    fn set_waiting(&self, text: &str) {
        self.hwnd().item(WAITING).set_text(text);
    }

    fn set_reply(&self, text: &str) {
        self.hwnd().item(REPLY).set_text(text);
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

/// Makes the dialog for `system`, to `to` when given, not shown; its
/// controls send `tx` their actions.
pub fn build(system: &str, to: Option<&str>, tx: Sender<Act>) -> Box<dyn View> {
    let st = Rc::new(State {
        tx,
        font: RefCell::new(None),
        bold: RefCell::new(None),
        group: Cell::new(None),
        message_label: Cell::new(None),
        status: Cell::new(Status::Neutral),
    });
    let dpi = qsa_win32::metrics::system_dpi();
    let hwnd = Window::create(
        WindowOptions {
            title: &format!("Send Message - {system}"),
            size: Some((scale(W, dpi), scale(H, dpi))),
            menu: None,
            owner: None,
            dialog_keys: true,
        },
        Rc::new(Handle {
            st: st.clone(),
            to: to.map(str::to_owned),
        }),
    )
    .expect("the Send Message window can be made");
    let r = hwnd.client_rect();
    st.layout(hwnd, r.width, r.height);
    Box::new(NativeView {
        st,
        owner: Native(hwnd),
    })
}
