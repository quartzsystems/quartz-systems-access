// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Showing `QAD` messages: a small message box with a Details... button, and
//! the message details dialog with Message, Cause and Recovery, in that order.
//!
//! A message the system sent ([`SystemMessage`]) is shown as it came: its
//! first-level text in the box, its second-level text in the details dialog,
//! neither reworded nor split.

use crate::owner::Owner;
#[cfg(not(windows))]
use fltk::app;
#[cfg(not(windows))]
use fltk::draw;
#[cfg(not(windows))]
use fltk::enums::{Align, FrameType};
#[cfg(not(windows))]
use fltk::frame::Frame;
#[cfg(not(windows))]
use fltk::prelude::*;
#[cfg(not(windows))]
use fltk::window::Window;
use qsa_msg::{Kind, Message};

#[cfg(not(windows))]
use crate::controls;
use crate::glyph::Glyph;
#[cfg(not(windows))]
use crate::groupbox::{self, CONTENT_SIDE, CONTENT_TOP};
use crate::msgbox::MessageBox;
#[cfg(not(windows))]
use crate::propdialog::center_on;
#[cfg(not(windows))]
use crate::theme::{self, colors};

#[cfg(not(windows))]
/// Width of the details dialog.
pub const DETAILS_W: i32 = 460;

/// What opens the reference entry of one of this program's own messages.
static MESSAGE_HELP: std::sync::OnceLock<fn(&str)> = std::sync::OnceLock::new();

/// Makes the message ID in the details dialog of this program's own
/// messages (`QAD` and four digits) a link: selecting it calls `open` with
/// the ID, for the application to show the message in its Help. Until this
/// is called, and for a system's messages, the ID is plain text.
pub fn set_message_help(open: fn(&str)) {
    let _ = MESSAGE_HELP.set(open);
}

/// Whether `id` is one of this program's own message IDs.
fn is_own(id: &str) -> bool {
    id.strip_prefix("QAD")
        .is_some_and(|d| d.len() == 4 && d.bytes().all(|b| b.is_ascii_digit()))
}

/// The glyph shown beside a message of this kind, if any.
pub fn glyph_for(m: &Message) -> Option<Glyph> {
    match m.kind() {
        Kind::Information | Kind::Warning => None,
        Kind::Error => Some(Glyph::Cross),
    }
}

#[cfg(not(windows))]
/// Builds the details dialog for `m`. It is not shown.
pub fn details_window(m: &Message) -> Window {
    details(
        &m.id,
        m.severity,
        &[
            ("Message", &m.text),
            ("Cause", &m.cause),
            ("Recovery", &m.recovery),
        ],
    )
}

/// A message from the system (a QS/400 message ID such as `CPF1107`), with
/// its text already substituted by the system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SystemMessage<'a> {
    pub id: &'a str,
    pub severity: u8,
    /// First level.
    pub text: &'a str,
    /// Second level, as the system sent it.
    pub help: &'a str,
}

#[cfg(not(windows))]
/// Builds the details dialog for a system's message: its first and second
/// level as sent. It is not shown.
pub fn system_details_window(m: &SystemMessage) -> Window {
    details(
        m.id,
        m.severity,
        &[("Message", m.text), ("Help", system_help(m))],
    )
}

#[cfg(not(windows))]
/// The details dialog: the ID and severity, then each section in a group.
fn details(id: &str, severity: u8, sections: &[(&str, &str)]) -> Window {
    let w = DETAILS_W;
    let margin = 10;
    let inner = w - 2 * margin - 2 * CONTENT_SIDE;
    // FLTK wraps the body labels this far in from their frames.
    let wrap = inner - 2 * crate::msgbox::LABEL_INSET;
    draw::set_font(theme::UI_FONT, theme::UI_SIZE);
    let section_h = |text: &str| draw::wrap_measure(text, wrap, false).1.max(14);
    let fit = |t: &str| crate::msgbox::break_long_words(t, wrap, draw::width);
    let sections: Vec<(&str, String)> = sections.iter().map(|(t, s)| (*t, fit(s))).collect();
    let heights: Vec<i32> = sections.iter().map(|(_, t)| section_h(t)).collect();
    let mut h = margin + 20 + 6;
    for sh in &heights {
        h += CONTENT_TOP + sh + 10 + 6;
    }
    h += theme::BUTTON_H + margin;

    let mut win = Window::new(0, 0, w, h, None);
    win.set_label(&format!("Message Details - {id}"));
    win.set_color(colors::FACE);
    win.make_modal(true);

    let mut y = margin;
    controls::label(margin, y, 70, 20, "Message ID:");
    match MESSAGE_HELP.get().filter(|_| is_own(id)) {
        Some(open) => {
            let open = *open;
            let mut link = controls::link(margin + 70, y, 90, 20, id);
            link.set_tooltip("Show this message in Help");
            let id = id.to_owned();
            link.set_callback(move |_| open(&id));
        }
        None => {
            let mut id = controls::label(margin + 70, y, 90, 20, id);
            id.set_label_font(theme::UI_FONT_BOLD);
        }
    }
    controls::label(margin + 180, y, 60, 20, "Severity:");
    controls::label(margin + 240, y, 40, 20, &format!("{severity:02}"));
    y += 20 + 6;

    for ((title, text), sh) in sections.iter().zip(&heights) {
        let gh = CONTENT_TOP + sh + 10;
        let g = groupbox::group_box(margin, y, w - 2 * margin, gh, title);
        let mut body = Frame::new(margin + CONTENT_SIDE, y + CONTENT_TOP, inner, *sh, None);
        body.set_frame(FrameType::NoBox);
        body.set_label(text);
        body.set_align(Align::Left | Align::Top | Align::Inside | Align::Wrap);
        body.set_label_size(theme::UI_SIZE);
        g.end();
        y += gh + 6;
    }

    let mut close = controls::default_button(
        w - margin - theme::BUTTON_W,
        h - margin - theme::BUTTON_H,
        theme::BUTTON_W,
        theme::BUTTON_H,
        "Close",
    );
    win.end();
    let mut wc = win.clone();
    close.set_callback(move |_| wc.hide());
    win
}

/// Shows the details dialog for `m` and waits until it is closed.
pub fn show_details(parent: Option<&dyn Owner>, m: &Message) {
    #[cfg(windows)]
    native::run(parent, &native::of_message(m));
    #[cfg(not(windows))]
    run_details(parent, details_window(m));
}

/// Shows the details dialog for a system's message and waits until it is
/// closed.
fn show_system_details(parent: Option<&dyn Owner>, m: &SystemMessage) {
    #[cfg(windows)]
    native::run(parent, &native::of_system(m));
    #[cfg(not(windows))]
    run_details(parent, system_details_window(m));
}

/// The details dialog for `m` as a screenshot view: on Windows the
/// dialog of the common controls, elsewhere the FLTK window.
pub fn details_view(m: &Message) -> crate::goldens::View {
    #[cfg(windows)]
    {
        native::view(native::of_message(m))
    }
    #[cfg(not(windows))]
    {
        crate::goldens::View::Fltk(details_window(m))
    }
}

/// [`details_view`] for a system's message.
pub fn system_details_view(m: &SystemMessage) -> crate::goldens::View {
    #[cfg(windows)]
    {
        native::view(native::of_system(m))
    }
    #[cfg(not(windows))]
    {
        crate::goldens::View::Fltk(system_details_window(m))
    }
}

/// The text of a system's details: its second level, or a line saying it
/// sent none.
fn system_help<'a>(m: &SystemMessage<'a>) -> &'a str {
    if m.help.trim().is_empty() {
        "The system sent no second-level text."
    } else {
        m.help
    }
}

/// The details dialog on Windows: the message ID and severity on a line,
/// then the sections in a read-only rich edit control, each heading in
/// bold, and Help (for this program's own messages, when Help is there)
/// and Close at the bottom.
#[cfg(windows)]
mod native {
    use std::rc::Rc;

    use qsa_msg::Message;
    use qsa_win32::units::{BUTTON_HEIGHT, BUTTON_WIDTH, MARGIN, TEXT_HEIGHT};
    use qsa_win32::{DialogTemplate, Event, Handler, Hwnd, Reply, RichEdit, code};

    use super::{MESSAGE_HELP, SystemMessage, is_own, system_help};
    use crate::owner::Owner;

    const TEXT: u16 = 100;
    const HELP: u16 = 101;

    /// What the dialog shows.
    pub struct Details {
        id: String,
        severity: u8,
        sections: Vec<(String, String)>,
    }

    pub fn of_message(m: &Message) -> Details {
        Details {
            id: m.id.clone(),
            severity: m.severity,
            sections: vec![
                ("Message".into(), m.text.clone()),
                ("Cause".into(), m.cause.clone()),
                ("Recovery".into(), m.recovery.clone()),
            ],
        }
    }

    pub fn of_system(m: &SystemMessage) -> Details {
        Details {
            id: m.id.to_owned(),
            severity: m.severity,
            sections: vec![
                ("Message".into(), m.text.to_owned()),
                ("Help".into(), system_help(m).to_owned()),
            ],
        }
    }

    impl Details {
        /// Whether Help is offered: for this program's own messages, once
        /// the application has said how Help opens one.
        fn help(&self) -> Option<fn(&str)> {
            MESSAGE_HELP.get().copied().filter(|_| is_own(&self.id))
        }

        fn template(&self) -> DialogTemplate {
            let (w, h) = (262, 196);
            let by = h - MARGIN - BUTTON_HEIGHT;
            let ty = MARGIN + TEXT_HEIGHT + 5;
            let t = DialogTemplate::new(&format!("Message Details - {}", self.id), w, h)
                .label(MARGIN, MARGIN, 44, TEXT_HEIGHT, "Message ID:")
                .value(0xFFFF, MARGIN + 46, MARGIN, 70, TEXT_HEIGHT, &self.id)
                .label(MARGIN + 124, MARGIN, 34, TEXT_HEIGHT, "Severity:")
                .value(
                    0xFFFF,
                    MARGIN + 160,
                    MARGIN,
                    30,
                    TEXT_HEIGHT,
                    &format!("{:02}", self.severity),
                )
                .rich_edit(TEXT, MARGIN, ty, w - 2 * MARGIN, by - 6 - ty);
            let t = if self.help().is_some() {
                t.button(HELP, MARGIN, by, BUTTON_WIDTH, BUTTON_HEIGHT, "&Help")
            } else {
                t
            };
            t.close_button()
        }

        /// The rich edit control's text: each heading in bold on its own
        /// line, its text under it, a blank line between sections.
        fn document(&self) -> Vec<(String, bool)> {
            let mut out = Vec::new();
            let last = self.sections.len().saturating_sub(1);
            for (i, (title, text)) in self.sections.iter().enumerate() {
                out.push((format!("{title}\n"), true));
                let gap = if i == last { "" } else { "\n\n" };
                out.push((format!("{}{gap}", text.trim_end()), false));
            }
            out
        }
    }

    struct Dialog {
        document: Vec<(String, bool)>,
        id: String,
        help: Option<fn(&str)>,
    }

    impl Handler for Dialog {
        fn event(&self, dialog: Hwnd, event: Event<'_>) -> Reply {
            match event {
                Event::InitDialog => {
                    let pieces: Vec<(&str, bool)> = self
                        .document
                        .iter()
                        .map(|(t, b)| (t.as_str(), *b))
                        .collect();
                    RichEdit::of(dialog.item(TEXT)).set_document(&pieces);
                    // Close has the focus, as it had in the FLTK dialog: the
                    // dialog manager would give it to the text and select
                    // all of it.
                    dialog.item(qsa_win32::id::CANCEL).focus();
                    Reply::Handled
                }
                Event::Command {
                    id: HELP,
                    code: code::CLICKED,
                } => {
                    if let Some(open) = self.help {
                        open(&self.id);
                    }
                    Reply::Handled
                }
                _ => Reply::Default,
            }
        }
    }

    fn handler(d: &Details) -> Rc<Dialog> {
        Rc::new(Dialog {
            document: d.document(),
            id: d.id.clone(),
            help: d.help(),
        })
    }

    pub fn run(parent: Option<&dyn Owner>, d: &Details) {
        crate::native::modal(&d.template(), parent, handler(d));
    }

    pub fn view(d: Details) -> crate::goldens::View {
        crate::goldens::View::image(move || {
            crate::native::capture_modal(&d.template(), handler(&d))
        })
    }
}

#[cfg(not(windows))]
fn run_details(parent: Option<&dyn Owner>, mut win: Window) {
    center_on(&mut win, parent);
    crate::propdialog::show_placed(&mut win);
    while win.shown() {
        app::wait();
    }
}

/// The small message box for `m`: first-level text, OK and Details....
pub fn message_box(m: &Message) -> MessageBox {
    let mb = MessageBox::new(
        "QS/400 Access for Desktop",
        &format!("{}\n\nMessage ID: {}", m.text, m.id),
    )
    .buttons(&["OK", "Details..."], 0, 0);
    match glyph_for(m) {
        Some(g) => mb.glyph(g),
        None => mb,
    }
}

/// Shows the small message box for `m`. Details... opens the details dialog;
/// the box stays until OK or Escape.
pub fn show_message(parent: Option<&dyn Owner>, m: &Message) {
    while message_box(m).run(parent) == 1 {
        show_details(parent, m);
    }
}

/// The small message box for `m` with `buttons` and Details... after them.
/// Escape chooses the last of `buttons`.
pub fn ask_message_box(m: &Message, buttons: &[&str]) -> MessageBox {
    let mut labels: Vec<&str> = buttons.to_vec();
    labels.push("Details...");
    let last = buttons.len().saturating_sub(1);
    let mb = MessageBox::new(
        "QS/400 Access for Desktop",
        &format!("{}\n\nMessage ID: {}", m.text, m.id),
    )
    .buttons(&labels, 0, last);
    match glyph_for(m) {
        Some(g) => mb.glyph(g),
        None => mb,
    }
}

/// [`ask_message_box`] until one of `buttons` is chosen; its index.
pub fn ask_message(parent: Option<&dyn Owner>, m: &Message, buttons: &[&str]) -> usize {
    loop {
        let i = ask_message_box(m, buttons).run(parent);
        if i < buttons.len() {
            return i;
        }
        show_details(parent, m);
    }
}

/// The message box for a system's message: this program's own message about
/// it first when there is one (`context`), then the system's first-level text
/// and ID as sent, with `buttons` and Details... after them.
pub fn system_message_box(
    context: Option<&Message>,
    m: &SystemMessage,
    buttons: &[&str],
) -> MessageBox {
    let text = match context {
        Some(c) => format!(
            "{} ({})

{}

Message ID: {}",
            c.text, c.id, m.text, m.id
        ),
        None => format!(
            "{}

Message ID: {}",
            m.text, m.id
        ),
    };
    let mut labels: Vec<&str> = buttons.to_vec();
    labels.push("Details...");
    let last = buttons.len().saturating_sub(1);
    let mb = MessageBox::new("QS/400 Access for Desktop", &text).buttons(&labels, 0, last);
    let error = context.map_or(m.severity >= 20, |c| c.kind() == Kind::Error);
    if error { mb.glyph(Glyph::Cross) } else { mb }
}

/// Shows [`system_message_box`] until one of `buttons` is chosen (Details...
/// opens the system's second-level text) and returns its index.
pub fn ask_system_message(
    parent: Option<&dyn Owner>,
    context: Option<&Message>,
    m: &SystemMessage,
    buttons: &[&str],
) -> usize {
    loop {
        let i = system_message_box(context, m, buttons).run(parent);
        if i < buttons.len() {
            return i;
        }
        show_system_details(parent, m);
    }
}

/// Shows a system's message with OK.
pub fn show_system_message(
    parent: Option<&dyn Owner>,
    context: Option<&Message>,
    m: &SystemMessage,
) {
    ask_system_message(parent, context, m, &["OK"]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_this_programs_message_ids_link_to_help() {
        assert!(is_own("QAD0001"));
        assert!(is_own("QAD9021"));
        // A system's message, and things that only look like an ID.
        assert!(!is_own("CPF1107"));
        assert!(!is_own("QAD001"));
        assert!(!is_own("QAD00010"));
        assert!(!is_own("QADX001"));
        assert!(!is_own(""));
    }
}
