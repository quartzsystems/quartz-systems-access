// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The Change Password dialog. Before sign-on (after an expired password)
//! it changes the password and signs on; signed on, it changes the session's
//! own profile's password only, so the user ID is fixed. The system's
//! password rules decide; a refusal, including one from a password
//! validation program (CPF22C6), is shown exactly as the system sent it.
//!
//! On Windows the dialog is one of the common controls ([`native`]);
//! elsewhere it is drawn with FLTK ([`build`]). A press of OK does the
//! same with either ([`attempt`]).

#[cfg(not(windows))]
use fltk::input::Input;
#[cfg(not(windows))]
use fltk::input::SecretInput;
#[cfg(not(windows))]
use fltk::prelude::*;
#[cfg(not(windows))]
use fltk::window::Window;
use qap_client::{Error, Secret};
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
pub const W: i32 = 400;
/// Dialog height.
pub const H: i32 = 224;

#[cfg(not(windows))]
/// The dialog's widgets.
pub struct ChangePasswordDialog {
    pub window: Window,
    pub user: Input,
    pub old: SecretInput,
    pub new: SecretInput,
    pub confirm: SecretInput,
    pub status: StatusLine,
}

/// The dialog's fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    User,
    Old,
    New,
    Confirm,
}

/// What a press of OK reads from the dialog and shows in it.
trait Form {
    /// What a field holds.
    fn get(&self, f: Field) -> String;
    /// Empties a field.
    fn clear(&self, f: Field);
    /// Puts the focus in a field.
    fn focus(&self, f: Field);
    /// Shows a line under the fields.
    fn set_status(&self, text: &str, status: Shown);
    /// The dialog, as the owner of what it opens.
    fn owner(&self) -> &dyn Owner;
}

#[cfg(not(windows))]
impl ChangePasswordDialog {
    fn input(&self, f: Field) -> Box<dyn InputExt> {
        match f {
            Field::User => Box::new(self.user.clone()),
            Field::Old => Box::new(self.old.clone()),
            Field::New => Box::new(self.new.clone()),
            Field::Confirm => Box::new(self.confirm.clone()),
        }
    }
}

#[cfg(not(windows))]
impl Form for ChangePasswordDialog {
    fn get(&self, f: Field) -> String {
        self.input(f).value()
    }

    fn clear(&self, f: Field) {
        self.input(f).set_value("");
    }

    fn focus(&self, f: Field) {
        let _ = self.input(f).take_focus();
    }

    fn set_status(&self, text: &str, status: Shown) {
        self.status.clone().set(text, status);
    }

    fn owner(&self) -> &dyn Owner {
        &self.window
    }
}

#[cfg(not(windows))]
/// Builds the dialog for `system`. `fixed` keeps the user ID as given (a
/// signed-on session's own profile). It is not shown. `true` arrives for
/// OK, `false` for Cancel.
pub fn build(
    system: &str,
    user: &str,
    fixed: bool,
) -> (ChangePasswordDialog, chan::Receiver<bool>) {
    let (tx, rx) = chan::channel::<bool>();
    let m = 12;
    let lw = 150;
    let fw = 180;
    let fh = theme::FIELD_H;
    let (bw, bh) = (theme::BUTTON_W, theme::BUTTON_H);
    let mut window = Window::new(0, 0, W, H, None);
    crate::help::attach(&mut window, crate::help::topic::SIGNING_ON);
    window.set_label(&format!("Change Password - {system}"));
    window.set_color(colors::FACE);
    window.make_modal(true);

    let mut y = m;
    controls::label(m, y, lw, fh, "System:");
    let mut name = controls::label(m + lw, y, W - 2 * m - lw, fh, system);
    name.set_label_font(theme::UI_FONT_BOLD);
    y += fh + 8;
    controls::label(m, y, lw, fh, "User ID:");
    let mut user_field = controls::field(m + lw, y, fw, fh);
    user_field.set_maximum_size(128);
    user_field.set_value(user);
    if fixed {
        user_field.set_readonly(true);
        user_field.set_color(colors::FACE);
    }
    let mut row = |label: &str| {
        y += fh + 7;
        controls::label(m, y, lw, fh, label);
        let mut f = controls::secret_field(m + lw, y, fw, fh);
        f.set_maximum_size(128);
        f
    };
    let old = row("Current password:");
    let new = row("New password:");
    let confirm = row("Confirm new password:");
    y += fh + 12;
    let status = StatusLine::new(m, y, W - 2 * m, bh);

    let mut ok = controls::default_button(W - m - 2 * bw - 6, H - m - bh, bw, bh, "OK");
    ok.emit_to(tx, true);
    let mut cancel = controls::button(W - m - bw, H - m - bh, bw, bh, "Cancel");
    cancel.emit_to(tx, false);
    window.end();
    window.set_callback(move |_| tx.send(false));
    (
        ChangePasswordDialog {
            window,
            user: user_field,
            old,
            new,
            confirm,
            status,
        },
        rx,
    )
}

/// The dialog as a screenshot view: on Windows the dialog of the common
/// controls, elsewhere the FLTK window.
pub fn view(system: &str, user: &str, fixed: bool) -> qsa_ui::goldens::View {
    #[cfg(windows)]
    {
        native::view(system, user, fixed)
    }
    #[cfg(not(windows))]
    {
        build(system, user, fixed).0.window.into()
    }
}

/// Changes a password on `system`. Signed on, it is the session's own
/// profile's; otherwise `user`'s, signing on as well. `old` fills in the
/// current password (after an expired password at sign-on). True once
/// changed.
pub fn run(
    parent: Option<&dyn Owner>,
    state: &Shared,
    system: &str,
    user: Option<&str>,
    old: Option<Secret>,
) -> bool {
    let Some(sys) = state.borrow().systems.get(system).cloned() else {
        msgdetails::show_message(
            parent,
            &qsa_msg::message(id::SYSTEM_NOT_CONFIGURED, &[system]),
        );
        return false;
    };
    let profile = qap::signed_on(state, &sys.name);
    let user = profile
        .clone()
        .or(user.map(str::to_owned))
        .unwrap_or_else(|| sys.default_user.clone());
    #[cfg(windows)]
    return native::run(parent, state, &sys, &user, profile.is_some(), old);
    #[cfg(not(windows))]
    run_fltk(parent, state, &sys, &user, profile.is_some(), old)
}

#[cfg(not(windows))]
fn run_fltk(
    parent: Option<&dyn Owner>,
    state: &Shared,
    sys: &System,
    user: &str,
    fixed: bool,
    old: Option<Secret>,
) -> bool {
    let (mut d, rx) = build(&sys.name, user, fixed);
    if let Some(old) = &old {
        d.old.set_value(old.expose());
    }
    drop(old);
    center_on(&mut d.window, parent);
    show_placed(&mut d.window);
    let _ = if d.user.value().is_empty() {
        d.user.take_focus()
    } else if d.old.value().is_empty() {
        d.old.take_focus()
    } else {
        d.new.take_focus()
    };
    while d.window.shown() {
        qsa_ui::rt::wait();
        match rx.recv() {
            Some(false) => d.window.hide(),
            Some(true) if attempt(&d, state, sys.clone()) => {
                d.window.hide();
                return true;
            }
            _ => {}
        }
    }
    for f in [Field::Old, Field::New, Field::Confirm] {
        d.clear(f);
    }
    false
}

/// One press of OK; true when changed.
fn attempt(d: &dyn Form, state: &Shared, mut sys: System) -> bool {
    let user = d.get(Field::User).trim().to_owned();
    if user.is_empty() {
        d.set_status("User ID is required.", Shown::Error);
        return false;
    }
    let old = Secret::new(d.get(Field::Old));
    let new = Secret::new(d.get(Field::New));
    let confirm = Secret::new(d.get(Field::Confirm));
    d.clear(Field::New);
    d.clear(Field::Confirm);
    if new != confirm {
        let m = qsa_msg::message(id::PASSWORDS_DIFFER, &[]);
        d.set_status(&m.to_string(), Shown::Error);
        d.focus(Field::New);
        return false;
    }
    drop(confirm);
    d.clear(Field::Old);
    loop {
        let h = qap::client(state, &sys);
        let r = qap::busy(|| qap::lock(&h).change_password(&user, &old, &new).map(|_| ()));
        let e = match r {
            Ok(()) => {
                let m = qsa_msg::message(id::PASSWORD_CHANGED, &[&user, &sys.name]);
                crate::log!("{m}");
                d.set_status(&m.to_string(), Shown::Neutral);
                return true;
            }
            // A signed-on session stays signed on whatever the answer.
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
                    if let Some(s) = state.borrow().systems.get(&sys.name) {
                        sys = s.clone();
                    }
                    continue;
                }
                let m = qsa_msg::message(id::CERT_UNTRUSTED, &[&sys.name, &reason]);
                d.set_status(&m.to_string(), Shown::Error);
                return false;
            }
            e => {
                let x = qap::explain(&sys, &e);
                d.set_status(&x.line(), Shown::Error);
                qap::show(parent, &x);
                return false;
            }
        }
    }
}

/// The dialog on Windows: a dialog of the common controls with the same
/// fields, run by the dialog manager. A press of OK runs [`attempt`] with
/// the dialog left open, its buttons off until the attempt is over.
#[cfg(windows)]
mod native {
    use std::cell::Cell;
    use std::rc::Rc;

    use qap_client::Secret;
    use qsa_config::System;
    use qsa_ui::Owner;
    use qsa_ui::native::Native;
    use qsa_ui::statusbar::Status as Shown;
    use qsa_win32::units::{FIELD_HEIGHT, MARGIN, TEXT_HEIGHT};
    use qsa_win32::{Colour, DialogTemplate, Event, Font, Handler, Hwnd, Reply, code, id};

    use super::{Field, Form, attempt};
    use crate::app::Shared;

    const USER: u16 = 100;
    const OLD: u16 = 101;
    const NEW: u16 = 102;
    const CONFIRM: u16 = 103;
    const STATUS: u16 = 104;
    const SYSTEM: u16 = 105;

    fn id_of(f: Field) -> u16 {
        match f {
            Field::User => USER,
            Field::Old => OLD,
            Field::New => NEW,
            Field::Confirm => CONFIRM,
        }
    }

    fn template(system: &str, fixed: bool) -> DialogTemplate {
        // The FLTK dialog's rows, 28 pixels apart, in dialog units (a
        // vertical one is about 1.9 pixels): each field centred on its
        // FLTK row, its label on the field.
        let (w, h) = (230, 120);
        let lw = 86;
        let fx = MARGIN + lw + 3;
        let fw = 110;
        let t = DialogTemplate::new(&format!("Change Password - {system}"), w, h)
            .label(MARGIN, 8, lw, TEXT_HEIGHT, "System:")
            .value(SYSTEM, fx, 8, w - fx - MARGIN, TEXT_HEIGHT, system)
            .label(MARGIN, 23, lw, TEXT_HEIGHT, "&User ID:");
        let t = if fixed {
            t.read_only(USER, fx, 20, fw, FIELD_HEIGHT)
        } else {
            t.edit(USER, fx, 20, fw, FIELD_HEIGHT)
        };
        t.label(MARGIN, 38, lw, TEXT_HEIGHT, "&Current password:")
            .password(OLD, fx, 35, fw, FIELD_HEIGHT)
            .label(MARGIN, 53, lw, TEXT_HEIGHT, "&New password:")
            .password(NEW, fx, 50, fw, FIELD_HEIGHT)
            .label(MARGIN, 68, lw, TEXT_HEIGHT, "C&onfirm new password:")
            .password(CONFIRM, fx, 65, fw, FIELD_HEIGHT)
            .value(STATUS, MARGIN, 86, w - 2 * MARGIN, TEXT_HEIGHT, "")
            .ok_cancel()
    }

    struct Dialog {
        user: String,
        /// The bold font of the system's name, while the dialog is open.
        bold: std::cell::RefCell<Option<Font>>,
        /// The current password to fill in, taken at the dialog's start.
        old: std::cell::RefCell<Option<Secret>>,
        changing: Option<(Shared, System)>,
        busy: Cell<bool>,
        changed: Cell<bool>,
        error: Cell<bool>,
    }

    /// The dialog as [`attempt`] sees it.
    struct Open<'a> {
        dialog: Native,
        error: &'a Cell<bool>,
    }

    impl Form for Open<'_> {
        fn get(&self, f: Field) -> String {
            self.dialog.0.item(id_of(f)).text()
        }

        fn clear(&self, f: Field) {
            self.dialog.0.item(id_of(f)).set_text("");
        }

        fn focus(&self, f: Field) {
            self.dialog.0.item(id_of(f)).focus();
        }

        fn set_status(&self, text: &str, status: Shown) {
            self.error.set(status == Shown::Error);
            self.dialog.0.item(STATUS).set_text(text);
        }

        fn owner(&self) -> &dyn Owner {
            &self.dialog
        }
    }

    impl Dialog {
        fn clear_passwords(&self, dialog: Hwnd) {
            for f in [OLD, NEW, CONFIRM] {
                dialog.item(f).set_text("");
            }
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
                    let old = self.old.borrow_mut().take();
                    if let Some(old) = &old {
                        dialog.item(OLD).set_text(old.expose());
                    }
                    let first = if self.user.is_empty() {
                        USER
                    } else if old.is_none() {
                        OLD
                    } else {
                        NEW
                    };
                    dialog.item(first).focus();
                    Reply::Handled
                }
                Event::Command {
                    id: id::OK,
                    code: code::CLICKED,
                } => {
                    let Some((state, sys)) = &self.changing else {
                        return Reply::Default;
                    };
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
                        self.changed.set(true);
                        dialog.end_dialog(id::OK);
                    }
                    Reply::Handled
                }
                Event::Command { id: id::CANCEL, .. } | Event::Close if self.busy.get() => {
                    Reply::Handled
                }
                Event::Command {
                    id: id::CANCEL,
                    code: code::CLICKED,
                } => {
                    self.clear_passwords(dialog);
                    Reply::Default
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

    pub fn run(
        parent: Option<&dyn Owner>,
        state: &Shared,
        sys: &System,
        user: &str,
        fixed: bool,
        old: Option<Secret>,
    ) -> bool {
        let h = Rc::new(Dialog {
            user: user.to_owned(),
            bold: std::cell::RefCell::new(None),
            old: std::cell::RefCell::new(old),
            changing: Some((state.clone(), sys.clone())),
            busy: Cell::new(false),
            changed: Cell::new(false),
            error: Cell::new(false),
        });
        qsa_ui::native::modal(&template(&sys.name, fixed), parent, h.clone());
        h.changed.get()
    }

    pub fn view(system: &str, user: &str, fixed: bool) -> qsa_ui::goldens::View {
        let template = template(system, fixed);
        let user = user.to_owned();
        qsa_ui::goldens::View::image(move || {
            let h = Rc::new(Dialog {
                user,
                bold: std::cell::RefCell::new(None),
                old: std::cell::RefCell::new(None),
                changing: None,
                busy: Cell::new(false),
                changed: Cell::new(false),
                error: Cell::new(false),
            });
            qsa_ui::native::capture_modal(&template, h)
        })
    }
}
