// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The Sign On dialog: a user ID and password for a system's QAP server.
//! The system's checks are the 5250 sign-on display's, and so are its
//! messages, which are shown as the system sent them. An expired password
//! leads to Change Password. The password is never saved, and the field is
//! cleared as soon as it is read.
//!
//! On Windows the dialog is one of the common controls ([`native`]);
//! elsewhere it is drawn with FLTK ([`build`]). A press of Sign On does the
//! same with either ([`attempt`]).

#[cfg(not(windows))]
use fltk::input::Input;
#[cfg(not(windows))]
use fltk::input::SecretInput;
#[cfg(not(windows))]
use fltk::prelude::*;
#[cfg(not(windows))]
use fltk::window::Window;
use qap_client::{Error, Secret, Status};
use qsa_config::System;
use qsa_msg::id;
use qsa_net::{ConnectError, TlsError};
use qsa_ui::Owner;
#[cfg(not(windows))]
use qsa_ui::chan;
#[cfg(not(windows))]
use qsa_ui::chan::Emit;
#[cfg(not(windows))]
use qsa_ui::controls;
use qsa_ui::msgdetails;
#[cfg(not(windows))]
use qsa_ui::propdialog::{center_on, show_placed};
use qsa_ui::statusbar::Status as Shown;
#[cfg(not(windows))]
use qsa_ui::statusbar::StatusLine;
#[cfg(not(windows))]
use qsa_ui::theme;
#[cfg(not(windows))]
use qsa_ui::theme::colors;

use crate::app::Shared;
use crate::qap;

/// Dialog width.
pub const W: i32 = 380;
/// Dialog height.
pub const H: i32 = 168;

#[cfg(not(windows))]
/// The dialog's widgets.
pub struct SignOnDialog {
    pub window: Window,
    pub user: Input,
    pub password: SecretInput,
    pub status: StatusLine,
}

/// What a press of Sign On reads from the dialog and shows in it.
trait Form {
    /// The user ID as typed.
    fn user(&self) -> String;
    /// The password as typed; the field is cleared.
    fn take_password(&self) -> String;
    /// Shows a line under the fields.
    fn set_status(&self, text: &str, status: Shown);
    /// The dialog, as the owner of what it opens.
    fn owner(&self) -> &dyn Owner;
}

#[cfg(not(windows))]
impl Form for SignOnDialog {
    fn user(&self) -> String {
        self.user.value()
    }

    fn take_password(&self) -> String {
        let p = self.password.value();
        self.password.clone().set_value("");
        p
    }

    fn set_status(&self, text: &str, status: Shown) {
        self.status.clone().set(text, status);
    }

    fn owner(&self) -> &dyn Owner {
        &self.window
    }
}

#[cfg(not(windows))]
/// Builds the dialog for `system`, the user ID filled in with `user`. It is
/// not shown. `true` arrives for Sign On, `false` for Cancel.
pub fn build(system: &str, user: &str) -> (SignOnDialog, chan::Receiver<bool>) {
    let (tx, rx) = chan::channel::<bool>();
    let m = 12;
    let lw = 76;
    let fh = theme::FIELD_H;
    let (bw, bh) = (theme::BUTTON_W, theme::BUTTON_H);
    let mut window = Window::new(0, 0, W, H, None);
    crate::help::attach(&mut window, crate::help::topic::SIGNING_ON);
    window.set_label(&format!("Sign On - {system}"));
    window.set_color(colors::FACE);
    window.make_modal(true);

    let mut y = m;
    controls::label(m, y, lw, fh, "System:");
    let mut name = controls::label(m + lw, y, W - 2 * m - lw, fh, system);
    name.set_label_font(theme::UI_FONT_BOLD);
    y += fh + 8;
    controls::label(m, y, lw, fh, "User ID:");
    let mut user_field = controls::field(m + lw, y, 180, fh);
    user_field.set_maximum_size(128);
    user_field.set_value(user);
    y += fh + 7;
    controls::label(m, y, lw, fh, "Password:");
    let mut password = controls::secret_field(m + lw, y, 180, fh);
    password.set_maximum_size(128);
    y += fh + 12;
    let status = StatusLine::new(m, y, W - 2 * m, bh);

    let mut ok = controls::default_button(W - m - 2 * bw - 6, H - m - bh, bw, bh, "Sign On");
    ok.emit_to(tx, true);
    let mut cancel = controls::button(W - m - bw, H - m - bh, bw, bh, "Cancel");
    cancel.emit_to(tx, false);
    window.end();
    window.set_callback(move |_| tx.send(false));
    (
        SignOnDialog {
            window,
            user: user_field,
            password,
            status,
        },
        rx,
    )
}

/// The dialog as a screenshot view: on Windows the dialog of the common
/// controls, elsewhere the FLTK window.
pub fn view(system: &str, user: &str) -> qsa_ui::goldens::View {
    #[cfg(windows)]
    {
        native::view(system, user)
    }
    #[cfg(not(windows))]
    {
        build(system, user).0.window.into()
    }
}

/// Asks for a user ID and password and signs on to `system`. True once
/// signed on (here or through Change Password).
pub fn run(parent: Option<&dyn Owner>, state: &Shared, system: &str) -> bool {
    let Some(sys) = state.borrow().systems.get(system).cloned() else {
        msgdetails::show_message(
            parent,
            &qsa_msg::message(id::SYSTEM_NOT_CONFIGURED, &[system]),
        );
        return false;
    };
    #[cfg(windows)]
    let signed_on = native::run(parent, state, &sys);
    #[cfg(not(windows))]
    let signed_on = run_fltk(parent, state, &sys);
    if signed_on {
        // A resume after this one is news; the sign-on is not.
        state.borrow_mut().qap.resumed(&sys.name);
        crate::qap::warn_expiry(parent, state, &sys.name);
    }
    signed_on
}

#[cfg(not(windows))]
fn run_fltk(parent: Option<&dyn Owner>, state: &Shared, sys: &System) -> bool {
    let (mut d, rx) = build(&sys.name, &sys.default_user);
    center_on(&mut d.window, parent);
    show_placed(&mut d.window);
    let _ = if d.user.value().is_empty() {
        d.user.take_focus()
    } else {
        d.password.take_focus()
    };
    while d.window.shown() {
        qsa_ui::rt::wait();
        match rx.recv() {
            Some(false) => d.window.hide(),
            Some(true) => {
                if attempt(&d, state, sys.clone()) {
                    d.window.hide();
                    return true;
                }
                let _ = d.password.take_focus();
            }
            None => {}
        }
    }
    false
}

/// One press of Sign On; true when signed on.
fn attempt(d: &dyn Form, state: &Shared, mut sys: System) -> bool {
    let user = d.user().trim().to_owned();
    if user.is_empty() {
        d.set_status("User ID is required.", Shown::Error);
        return false;
    }
    let password = Secret::new(d.take_password());
    let port = sys.ports.qap.to_string();
    let m = qsa_msg::message(id::CONNECTING, &[&sys.name, &port]);
    d.set_status(&m.to_string(), Shown::Neutral);
    loop {
        let h = qap::client(state, &sys);
        let r = qap::busy(|| {
            qap::lock(&h)
                .sign_on(&user, &password)
                .map(|p| p.profile.clone())
        });
        let e = match r {
            Ok(profile) => {
                let m = qsa_msg::message(id::SIGNON_OK, &[&sys.name, &profile]);
                crate::log!("{m}");
                d.set_status(&m.to_string(), Shown::Neutral);
                return true;
            }
            Err(e) => e,
        };
        let parent = Some(d.owner());
        match e {
            Error::Connect(ConnectError::Tls(TlsError::Untrusted {
                reason,
                certificate,
                info,
            })) => {
                if crate::trust::ask_and_trust(
                    parent,
                    state,
                    &sys.name,
                    &reason,
                    &info,
                    &certificate,
                    |m| d.set_status(&m.to_string(), Shown::Neutral),
                ) {
                    // Connect again, trusting the certificate now.
                    if let Some(s) = state.borrow().systems.get(&sys.name) {
                        sys = s.clone();
                    }
                    continue;
                }
                let m = qsa_msg::message(id::CERT_UNTRUSTED, &[&sys.name, &reason]);
                d.set_status(&m.to_string(), Shown::Error);
                return false;
            }
            e if e.status() == Some(Status::PasswordExpired) => {
                let m = qsa_msg::message(id::PASSWORD_EXPIRED, &[&user, &sys.name]);
                crate::log!("{m}");
                d.set_status(&m.to_string(), Shown::Error);
                let buttons = ["Change Password...", "Cancel"];
                let choice = match e.server_message() {
                    Some(sm) => {
                        msgdetails::ask_system_message(parent, Some(&m), &qap::shown(sm), &buttons)
                    }
                    None => msgdetails::ask_message(parent, &m, &buttons),
                };
                return choice == 0
                    && crate::chgpwd::run(parent, state, &sys.name, Some(&user), Some(password));
            }
            e => {
                let x = qap::explain(&sys, &e);
                crate::log!("{}", x.message);
                d.set_status(&x.line(), Shown::Error);
                qap::show(parent, &x);
                return false;
            }
        }
    }
}

/// The dialog on Windows: a dialog of the common controls with the same
/// fields, run by the dialog manager. Sign On is its default button (the
/// id of OK); a press runs [`attempt`] with the dialog left open, its
/// buttons off until the attempt is over.
#[cfg(windows)]
mod native {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use qsa_config::System;
    use qsa_ui::Owner;
    use qsa_ui::native::Native;
    use qsa_ui::statusbar::Status as Shown;
    use qsa_win32::units::{BUTTON_HEIGHT, BUTTON_WIDTH, FIELD_HEIGHT, GAP, MARGIN, TEXT_HEIGHT};
    use qsa_win32::{Colour, DialogTemplate, Event, Font, Handler, Hwnd, Reply, code, id};

    use super::{Form, attempt};
    use crate::app::Shared;

    const USER: u16 = 100;
    const PASSWORD: u16 = 101;
    const STATUS: u16 = 102;
    const SYSTEM: u16 = 103;

    fn template(system: &str) -> DialogTemplate {
        // The FLTK dialog's rows, 28 pixels apart, in dialog units (a
        // vertical one is about 1.9 pixels): each field centred on its
        // FLTK row, its label on the field.
        let (w, h) = (218, 90);
        let lw = 46;
        let fx = MARGIN + lw + 3;
        let by = h - MARGIN - BUTTON_HEIGHT;
        let cancel_x = w - MARGIN - BUTTON_WIDTH;
        DialogTemplate::new(&format!("Sign On - {system}"), w, h)
            .label(MARGIN, 8, lw, TEXT_HEIGHT, "System:")
            .value(SYSTEM, fx, 8, w - fx - MARGIN, TEXT_HEIGHT, system)
            .label(MARGIN, 23, lw, TEXT_HEIGHT, "&User ID:")
            .edit(USER, fx, 20, 110, FIELD_HEIGHT)
            .label(MARGIN, 38, lw, TEXT_HEIGHT, "&Password:")
            .password(PASSWORD, fx, 35, 110, FIELD_HEIGHT)
            .value(STATUS, MARGIN, 56, w - 2 * MARGIN, TEXT_HEIGHT, "")
            .default_button(
                id::OK,
                cancel_x - GAP - BUTTON_WIDTH,
                by,
                BUTTON_WIDTH,
                BUTTON_HEIGHT,
                "Sign On",
            )
            .button(
                id::CANCEL,
                cancel_x,
                by,
                BUTTON_WIDTH,
                BUTTON_HEIGHT,
                "Cancel",
            )
    }

    /// The dialog's handler: the user ID to start with, and, for a real
    /// sign-on, what [`attempt`] needs. It keeps the bold font of the
    /// system's name while the dialog is open.
    struct Dialog {
        user: String,
        bold: RefCell<Option<Font>>,
        signing_on: Option<(Shared, System)>,
        busy: Cell<bool>,
        signed_on: Cell<bool>,
        error: Cell<bool>,
    }

    /// The dialog as [`attempt`] sees it.
    struct Open<'a> {
        dialog: Native,
        error: &'a Cell<bool>,
    }

    impl Form for Open<'_> {
        fn user(&self) -> String {
            self.dialog.0.item(USER).text()
        }

        fn take_password(&self) -> String {
            let field = self.dialog.0.item(PASSWORD);
            let p = field.text();
            field.set_text("");
            p
        }

        fn set_status(&self, text: &str, status: Shown) {
            self.error.set(status == Shown::Error);
            self.dialog.0.item(STATUS).set_text(text);
        }

        fn owner(&self) -> &dyn Owner {
            &self.dialog
        }
    }

    impl Handler for Dialog {
        fn event(&self, dialog: Hwnd, event: Event<'_>) -> Reply {
            match event {
                Event::InitDialog => {
                    // The system's name is in bold, as in the FLTK dialog.
                    let bold = Font::bold(dialog.dpi());
                    dialog.item(SYSTEM).set_font(&bold);
                    *self.bold.borrow_mut() = Some(bold);
                    dialog.item(USER).set_text(&self.user);
                    if self.user.is_empty() {
                        dialog.item(USER).focus();
                    } else {
                        dialog.item(PASSWORD).focus();
                    }
                    Reply::Handled
                }
                Event::Command {
                    id: id::OK,
                    code: code::CLICKED,
                } => {
                    let Some((state, sys)) = &self.signing_on else {
                        return Reply::Default;
                    };
                    // A press while an attempt runs (the dialog still takes
                    // input while the system is asked) does nothing.
                    if self.busy.replace(true) {
                        return Reply::Handled;
                    }
                    for b in [id::OK, id::CANCEL] {
                        dialog.item(b).set_enabled(false);
                    }
                    let form = Open {
                        dialog: Native(dialog),
                        error: &self.error,
                    };
                    let ok = attempt(&form, state, sys.clone());
                    for b in [id::OK, id::CANCEL] {
                        dialog.item(b).set_enabled(true);
                    }
                    self.busy.set(false);
                    if ok {
                        self.signed_on.set(true);
                        dialog.end_dialog(id::OK);
                    } else {
                        dialog.item(PASSWORD).focus();
                    }
                    Reply::Handled
                }
                Event::Command { id: id::CANCEL, .. } | Event::Close if self.busy.get() => {
                    Reply::Handled
                }
                Event::StaticColour { id: STATUS, colour } if self.error.get() => {
                    let (r, g, b) = qsa_ui::theme::colors::STATUS_ERROR.to_rgb();
                    *colour = Some(Colour::rgb(r, g, b));
                    Reply::Handled
                }
                Event::Help => {
                    crate::help::show(crate::help::topic::SIGNING_ON);
                    Reply::Handled
                }
                _ => Reply::Default,
            }
        }
    }

    pub fn run(parent: Option<&dyn Owner>, state: &Shared, sys: &System) -> bool {
        let h = Rc::new(Dialog {
            user: sys.default_user.clone(),
            bold: RefCell::new(None),
            signing_on: Some((state.clone(), sys.clone())),
            busy: Cell::new(false),
            signed_on: Cell::new(false),
            error: Cell::new(false),
        });
        qsa_ui::native::modal(&template(&sys.name), parent, h.clone());
        h.signed_on.get()
    }

    pub fn view(system: &str, user: &str) -> qsa_ui::goldens::View {
        let template = template(system);
        let user = user.to_owned();
        qsa_ui::goldens::View::image(move || {
            let h = Rc::new(Dialog {
                user,
                bold: RefCell::new(None),
                signing_on: None,
                busy: Cell::new(false),
                signed_on: Cell::new(false),
                error: Cell::new(false),
            });
            qsa_ui::native::capture_modal(&template, h)
        })
    }
}
