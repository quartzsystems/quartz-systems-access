// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The untrusted-certificate dialog: the certificate a system presented,
//! and the choice to trust it for that system alone. There is no way to
//! ignore verification.
//!
//! On Windows it is a dialog of the common controls (`native`); elsewhere
//! FLTK's.

#[cfg(not(windows))]
use fltk::enums::Align;
#[cfg(not(windows))]
use fltk::enums::FrameType;
#[cfg(not(windows))]
use fltk::frame::Frame;
#[cfg(not(windows))]
use fltk::prelude::*;
#[cfg(not(windows))]
use fltk::window::Window;
use qsa_net::x509::CertInfo;
use qsa_ui::Owner;
#[cfg(not(windows))]
use qsa_ui::chan;
#[cfg(not(windows))]
use qsa_ui::chan::Emit;
#[cfg(not(windows))]
use qsa_ui::controls;
#[cfg(not(windows))]
use qsa_ui::glyph::{self, Glyph, Size};
#[cfg(not(windows))]
use qsa_ui::propdialog::center_on;
#[cfg(not(windows))]
use qsa_ui::theme;
#[cfg(not(windows))]
use qsa_ui::theme::colors;

pub const W: i32 = 520;
pub const H: i32 = 330;

/// Builds the FLTK dialog without showing it. `true` arrives on the receiver
/// for Trust for this system, `false` for Cancel.
#[cfg(not(windows))]
pub fn build(system: &str, reason: &str, info: &CertInfo) -> (Window, chan::Receiver<bool>) {
    let (tx, rx) = chan::channel::<bool>();
    let m = 12;
    let mut win = Window::new(0, 0, W, H, None);
    crate::help::attach(&mut win, crate::help::topic::CERTIFICATE_MANAGEMENT);
    win.set_label("Certificate Not Trusted");
    win.set_color(colors::FACE);
    win.make_modal(true);
    let mut icon = Frame::new(m, m, 32, 32, None);
    icon.set_image(Some(glyph::image(Glyph::Cross, Size::Large)));
    let tx0 = m + 44;
    let msg = qsa_msg::message(qsa_msg::id::CERT_UNTRUSTED, &[system, reason]);
    let mut head = Frame::new(tx0, m, W - tx0 - m, 20, None);
    head.set_label(&format!("{} ({})", msg.text, msg.id));
    head.set_align(Align::Left | Align::Inside);
    head.set_label_font(theme::UI_FONT_BOLD);
    head.set_label_size(theme::UI_SIZE);
    let mut why = Frame::new(tx0, m + 22, W - tx0 - m, 34, None);
    why.set_label(&format!("Reason: {reason}"));
    why.set_align(Align::Left | Align::Inside | Align::Top | Align::Wrap);
    why.set_label_size(theme::UI_SIZE);

    let mut y = m + 64;
    let lw = 120;
    let vw = W - 2 * m - lw;
    let fp_two = fingerprint(info, "\n");
    for (label, value, lines) in [
        ("Subject:", info.subject.as_str(), 1),
        ("Issuer:", info.issuer.as_str(), 1),
        ("Valid from:", info.not_before.as_str(), 1),
        ("Valid to:", info.not_after.as_str(), 1),
        ("SHA-256:", fp_two.as_str(), 2),
    ] {
        let h = 18 * lines + 4;
        controls::label(m, y, lw, 20, label);
        let mut v = Frame::new(m + lw, y, vw, h, None);
        v.set_frame(FrameType::FlatBox);
        v.set_color(colors::FACE);
        v.set_label(value);
        v.set_align(Align::Left | Align::Inside | Align::Top | Align::Clip);
        v.set_label_size(theme::UI_SIZE);
        if label == "SHA-256:" {
            v.set_label_font(theme::MONO_FONT);
            v.set_label_size(theme::MONO_SIZE);
        }
        y += h + 6;
    }
    let mut note = Frame::new(m, y + 2, W - 2 * m, 34, None);
    note.set_label(NOTE);
    note.set_align(Align::Left | Align::Inside | Align::Top | Align::Wrap);
    note.set_label_size(theme::UI_SIZE);

    let bh = theme::BUTTON_H;
    let tw = 150;
    let mut trust = controls::button(
        W - 2 * m - tw - theme::BUTTON_W + m / 2,
        H - m - bh,
        tw,
        bh,
        "Trust for this system",
    );
    trust.emit_to(tx, true);
    let mut cancel = controls::default_button(
        W - m - theme::BUTTON_W,
        H - m - bh,
        theme::BUTTON_W,
        bh,
        "Cancel",
    );
    cancel.emit_to(tx, false);
    win.end();
    win.set_callback(move |_| tx.send(false));
    (win, rx)
}

/// The note under the certificate.
const NOTE: &str = "Compare the fingerprint with the one shown on the system. Trusting adds the \
                    certificate to this system's CA list only.";

/// The fingerprint on two lines broken by `newline`.
fn fingerprint(info: &CertInfo, newline: &str) -> String {
    let fp = info.sha256.split(':').collect::<Vec<_>>();
    let half = 16.min(fp.len());
    format!("{}{newline}{}", fp[..half].join(":"), fp[half..].join(":"))
}

/// The dialog as a screenshot view.
pub fn view(system: &str, reason: &str, info: &CertInfo) -> qsa_ui::goldens::View {
    #[cfg(windows)]
    return native::view(system, reason, info);
    #[cfg(not(windows))]
    build(system, reason, info).0.into()
}

/// Shows the dialog; `true` if the user chose to trust the certificate.
pub fn ask(parent: Option<&dyn Owner>, system: &str, reason: &str, info: &CertInfo) -> bool {
    #[cfg(windows)]
    return native::ask(parent, system, reason, info);
    #[cfg(not(windows))]
    ask_fltk(parent, system, reason, info)
}

#[cfg(not(windows))]
fn ask_fltk(parent: Option<&dyn Owner>, system: &str, reason: &str, info: &CertInfo) -> bool {
    let (mut win, rx) = build(system, reason, info);
    center_on(&mut win, parent);
    win.show();
    while win.shown() {
        qsa_ui::rt::wait();
        if let Some(answer) = rx.recv() {
            win.hide();
            return answer;
        }
    }
    false
}

#[cfg(windows)]
mod native {
    use std::cell::RefCell;
    use std::rc::Rc;

    use qsa_net::x509::CertInfo;
    use qsa_ui::Owner;
    use qsa_win32::{DialogTemplate, Event, Font, Handler, Hwnd, ImageList, Reply, id, metrics};

    use super::{H, W};
    use crate::properties::native::{INSET, TEXT_PX, dx, dy};

    const ICON: u16 = 100;
    const HEAD: u16 = 101;
    const FINGERPRINT: u16 = 102;
    /// Static text set once, never looked up.
    const STATIC: u16 = 0xFFFF;

    /// The face of the fingerprint, as Run Command's.
    const MONO_FACE: &str = "Cascadia Mono";

    /// The size of the glyph, in pixels at 96 DPI, as FLTK's large glyphs.
    const GLYPH_PX: i32 = 32;

    /// The dialog, laid out as the FLTK one is (`build`), in its pixels
    /// turned into dialog units.
    fn template(system: &str, reason: &str, info: &CertInfo) -> DialogTemplate {
        let (w, h, m) = (W, H, 12);
        // The text beside the glyph, which FLTK draws 3 pixels in.
        let tx = m + GLYPH_PX + 12;
        let tw = w - tx - m;
        let msg = qsa_msg::message(qsa_msg::id::CERT_UNTRUSTED, &[system, reason]);
        let mut t = DialogTemplate::new("Certificate Not Trusted", dx(w), dy(h))
            .rule(ICON, dx(m), dy(m), dx(GLYPH_PX), dy(GLYPH_PX))
            .value(
                HEAD,
                dx(tx + INSET),
                dy(m + 2),
                dx(tw - 2 * INSET),
                dy(TEXT_PX + 1),
                &format!("{} ({})", msg.text, msg.id),
            )
            .note(
                STATIC,
                dx(tx + INSET),
                dy(m + 22),
                dx(tw - 2 * INSET),
                dy(34),
                &format!("Reason: {reason}"),
            );
        let lw = 120;
        let vw = w - 2 * m - lw;
        let mut y = m + 64;
        for (label, value) in [
            ("Subject:", info.subject.as_str()),
            ("Issuer:", info.issuer.as_str()),
            ("Valid from:", info.not_before.as_str()),
            ("Valid to:", info.not_after.as_str()),
        ] {
            // A line of 18 pixels and 4 over, and 6 between rows.
            t = t
                .label(dx(m + INSET), dy(y + 2), dx(lw - INSET), dy(TEXT_PX), label)
                .value(
                    STATIC,
                    dx(m + lw + INSET),
                    dy(y + 2),
                    dx(vw - INSET),
                    dy(TEXT_PX),
                    value,
                );
            y += 18 + 4 + 6;
        }
        let fh = 2 * 18 + 4;
        t = t
            .label(
                dx(m + INSET),
                dy(y + 2),
                dx(lw - INSET),
                dy(TEXT_PX),
                "SHA-256:",
            )
            .note(
                FINGERPRINT,
                dx(m + lw + INSET),
                dy(y + 2),
                dx(vw - INSET),
                dy(fh),
                &super::fingerprint(info, "\r\n"),
            );
        y += fh + 6;
        let (bw, bh, trust_w) = (75, 23, 150);
        let by = h - m - bh;
        t.note(
            STATIC,
            dx(m + INSET),
            dy(y + 2),
            dx(w - 2 * m - 2 * INSET),
            dy(34),
            super::NOTE,
        )
        .button(
            id::OK,
            dx(w - 2 * m - trust_w - bw + m / 2),
            dy(by),
            dx(trust_w),
            dy(bh),
            "&Trust for this system",
        )
        .default_button(id::CANCEL, dx(w - m - bw), dy(by), dx(bw), dy(bh), "Cancel")
    }

    /// Keeps the fonts it gives the controls for as long as they are shown.
    struct Dialog {
        fonts: RefCell<Vec<Font>>,
        /// The red cross FLTK shows, drawn as the message boxes draw it.
        glyph: RefCell<Option<ImageList>>,
    }

    impl Handler for Dialog {
        fn event(&self, d: Hwnd, event: Event<'_>) -> Reply {
            match event {
                Event::InitDialog => {
                    let dpi = d.dpi();
                    let size = metrics::scale(GLYPH_PX, dpi);
                    let mut list = ImageList::new(size);
                    let _ = list.add(&qsa_glyph::rgba_px(qsa_glyph::Glyph::Cross, size as usize));
                    *self.glyph.borrow_mut() = Some(list);
                    let bold = Font::bold(dpi);
                    let mono = Font::with_face(dpi, MONO_FACE);
                    d.item(HEAD).set_font(&bold);
                    d.item(FINGERPRINT).set_font(&mono);
                    *self.fonts.borrow_mut() = vec![bold, mono];
                    // Cancel, the default, has the focus.
                    d.item(id::CANCEL).focus();
                    Reply::Handled
                }
                Event::Draw { id: ICON, canvas } => {
                    canvas.fill(metrics::face());
                    if let Some(list) = &*self.glyph.borrow() {
                        canvas.image(list, 0, 0, 0);
                    }
                    Reply::Handled
                }
                Event::Help => {
                    crate::help::show(crate::help::topic::CERTIFICATE_MANAGEMENT);
                    Reply::Handled
                }
                _ => Reply::Default,
            }
        }
    }

    fn dialog() -> Rc<Dialog> {
        Rc::new(Dialog {
            fonts: RefCell::new(Vec::new()),
            glyph: RefCell::new(None),
        })
    }

    pub fn ask(parent: Option<&dyn Owner>, system: &str, reason: &str, info: &CertInfo) -> bool {
        let t = template(system, reason, info);
        qsa_ui::native::modal(&t, parent, dialog()) == id::OK
    }

    pub fn view(system: &str, reason: &str, info: &CertInfo) -> qsa_ui::goldens::View {
        let t = template(system, reason, info);
        qsa_ui::goldens::View::image(move || qsa_ui::native::capture_modal(&t, dialog()))
    }
}
