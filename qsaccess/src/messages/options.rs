// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Messages > Options, per system, kept in `settings.toml` (`[messages]`):
//!
//! - My messages: always watched while signed on; what an arrival does
//!   (Inquiries only, the default, All messages, or None).
//! - System operator (`QSYSOPR`): watched only when chosen, off by
//!   default, and offered only when the profile may read it (a
//!   `ListMessages` of one message answers that); what an arrival does.
//!
//! OK applies the choice to the session at once: `QSYSOPR` watched or no
//! longer watched.
//!
//! On Windows the dialog is one of the common controls ([`native`]);
//! elsewhere it is drawn with FLTK ([`OptionsDialog`]).

#[cfg(not(windows))]
use fltk::button::CheckButton;
#[cfg(not(windows))]
use fltk::enums::Align;
#[cfg(not(windows))]
use fltk::menu::Choice;
#[cfg(not(windows))]
use fltk::prelude::*;
#[cfg(not(windows))]
use fltk::window::Window;
use qap_client::proto::ops::messages::Queue;
#[cfg(not(windows))]
use qsa_config::settings::Arrival;
use qsa_config::settings::MessageOptions;
use qsa_ui::Owner;
#[cfg(not(windows))]
use qsa_ui::chan;
#[cfg(not(windows))]
use qsa_ui::chan::Emit;
#[cfg(not(windows))]
use qsa_ui::controls;
#[cfg(not(windows))]
use qsa_ui::groupbox;
#[cfg(not(windows))]
use qsa_ui::theme;
#[cfg(not(windows))]
use qsa_ui::theme::colors;

use crate::app::Shared;
use crate::qap::{self, lock};

/// Dialog width and height.
pub const W: i32 = 440;
pub const H: i32 = 286;

#[cfg(not(windows))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Operator,
    Ok,
    Cancel,
}

#[cfg(not(windows))]
/// The dialog.
pub struct OptionsDialog {
    pub window: Window,
    pub own: Choice,
    pub operator: CheckButton,
    pub operator_arrival: Choice,
    rx: chan::Receiver<Act>,
    /// Whether the profile may read `QSYSOPR`.
    authorized: bool,
}

#[cfg(not(windows))]
fn arrival_choice(x: i32, y: i32, w: i32, value: Arrival) -> Choice {
    let mut c = controls::combo(x, y, w, theme::FIELD_H);
    for a in Arrival::ALL {
        c.add_choice(a.label());
    }
    let at = Arrival::ALL.iter().position(|a| *a == value).unwrap_or(0);
    c.set_value(at as i32);
    c
}

#[cfg(not(windows))]
fn arrival_of(c: &Choice) -> Arrival {
    usize::try_from(c.value())
        .ok()
        .and_then(|i| Arrival::ALL.get(i).copied())
        .unwrap_or_default()
}

#[cfg(not(windows))]
impl OptionsDialog {
    /// The dialog for `system` as `profile` with `o`; `QSYSOPR` offered
    /// when `authorized`. Not shown (screenshots use it so).
    pub fn build(
        system: &str,
        profile: &str,
        o: MessageOptions,
        authorized: bool,
    ) -> OptionsDialog {
        let (tx, rx) = chan::channel::<Act>();
        let m = 12;
        let fh = theme::FIELD_H;
        let (bw, bh) = (theme::BUTTON_W, theme::BUTTON_H);
        let mut window = Window::new(0, 0, W, H, None);
        crate::help::attach(&mut window, crate::help::topic::MESSAGES);
        window.set_label(&format!("Messages Options - {system}"));
        window.set_color(colors::FACE);
        window.make_modal(true);
        let (cs, ct) = (groupbox::CONTENT_SIDE, groupbox::CONTENT_TOP);
        let lw = 170;
        let cw = W - 2 * m - 2 * cs - lw;

        let mut y = m;
        let gh = ct + fh + 12;
        let g = groupbox::group_box(m, y, W - 2 * m, gh, &format!("My messages ({profile})"));
        let mut l = controls::label(m + cs, y + ct, lw, fh, "When a message arrives:");
        l.set_align(Align::Left | Align::Inside);
        let own = arrival_choice(m + cs + lw, y + ct, cw, o.own_arrival);
        g.end();
        y += gh + 8;

        let gh = ct + 3 * fh + 28;
        let g = groupbox::group_box(m, y, W - 2 * m, gh, "System operator (QSYSOPR)");
        let mut operator = controls::check(
            m + cs,
            y + ct,
            W - 2 * m - 2 * cs,
            fh,
            "Watch the system operator's messages",
        );
        operator.set_value(o.operator && authorized);
        operator.emit_to(tx, Act::Operator);
        let mut l = controls::label(m + cs, y + ct + fh + 8, lw, fh, "When a message arrives:");
        l.set_align(Align::Left | Align::Inside);
        let operator_arrival = arrival_choice(m + cs + lw, y + ct + fh + 8, cw, o.operator_arrival);
        let mut note = controls::label(m + cs, y + ct + 2 * fh + 16, W - 2 * m - 2 * cs, fh, "");
        note.set_align(Align::Left | Align::Inside);
        if !authorized {
            note.set_label("Your user profile may not display QSYSOPR's messages.");
            operator.deactivate();
        }
        g.end();

        let mut ok = controls::default_button(W - m - 2 * bw - 6, H - m - bh, bw, bh, "OK");
        ok.emit_to(tx, Act::Ok);
        let mut cancel = controls::button(W - m - bw, H - m - bh, bw, bh, "Cancel");
        cancel.emit_to(tx, Act::Cancel);
        window.end();
        window.set_callback(move |_| tx.send(Act::Cancel));
        let d = OptionsDialog {
            window,
            own,
            operator,
            operator_arrival,
            rx,
            authorized,
        };
        d.operator_changed();
        d
    }

    fn operator_changed(&self) {
        let mut c = self.operator_arrival.clone();
        if self.operator.value() && self.authorized {
            c.activate();
        } else {
            c.deactivate();
        }
    }

    /// What the dialog shows now.
    pub fn options(&self) -> MessageOptions {
        MessageOptions {
            own_arrival: arrival_of(&self.own),
            operator: self.operator.value() && self.authorized,
            operator_arrival: arrival_of(&self.operator_arrival),
        }
    }

    /// Runs the dialog; the options chosen with OK.
    pub fn run(&self, parent: Option<&dyn Owner>) -> Option<MessageOptions> {
        let mut win = self.window.clone();
        qsa_ui::propdialog::center_on(&mut win, parent);
        qsa_ui::propdialog::show_placed(&mut win);
        while win.shown() {
            if !qsa_ui::rt::wait_for(0.05) {
                return None;
            }
            while let Some(a) = self.rx.recv() {
                match a {
                    Act::Operator => self.operator_changed(),
                    Act::Ok => {
                        win.hide();
                        return Some(self.options());
                    }
                    Act::Cancel => {
                        win.hide();
                        return None;
                    }
                }
            }
        }
        None
    }
}

/// The dialog for `system` as `profile` with `o`, `QSYSOPR` offered when
/// `authorized`, as a screenshot view: on Windows the dialog of the common
/// controls, elsewhere the FLTK window.
pub fn view(
    system: &str,
    profile: &str,
    o: MessageOptions,
    authorized: bool,
) -> qsa_ui::goldens::View {
    #[cfg(windows)]
    {
        native::view(system, profile, o, authorized)
    }
    #[cfg(not(windows))]
    {
        OptionsDialog::build(system, profile, o, authorized)
            .window
            .into()
    }
}

/// Messages > Options for `system`: asks whether the profile may read
/// `QSYSOPR`, shows the dialog, and with OK keeps the options and watches
/// `QSYSOPR` or stops.
pub fn open(parent: Option<&dyn Owner>, state: &Shared, system: &str) {
    let Some(h) = state.borrow_mut().qap.signed_on_client(system) else {
        return;
    };
    let authorized = match qap::busy(|| lock(&h).may_read_queue(&Queue::SystemOperator)) {
        Ok(may) => may,
        Err(e) => {
            crate::log!("QSYSOPR on {system}: {e}");
            false
        }
    };
    let profile = qap::signed_on(state, system).unwrap_or_default();
    let before = state.borrow().settings.messages.for_system(system);
    #[cfg(windows)]
    let after = native::run(parent, system, &profile, before, authorized);
    #[cfg(not(windows))]
    let after = OptionsDialog::build(system, &profile, before, authorized).run(parent);
    let Some(after) = after else {
        return;
    };
    {
        let mut st = state.borrow_mut();
        st.settings.messages.set(system, after);
        if let Err(e) = st.save_settings() {
            crate::log!("settings not saved: {e}");
        }
    }
    if after.operator != before.operator {
        super::watching::operator(parent, state, system, after.operator);
    }
}

/// The dialog on Windows: a dialog of the common controls with the same
/// two groups.
#[cfg(windows)]
mod native {
    use std::cell::RefCell;
    use std::rc::Rc;

    use qsa_config::settings::{Arrival, MessageOptions};
    use qsa_ui::Owner;
    use qsa_win32::controls::{self, Combo};
    use qsa_win32::units::{MARGIN, TEXT_HEIGHT};
    use qsa_win32::{DialogTemplate, Event, Handler, Hwnd, Reply, code, id};

    const OWN: u16 = 100;
    const OPERATOR: u16 = 101;
    const OPERATOR_ARRIVAL: u16 = 102;
    const NOTE: u16 = 103;

    fn template(system: &str, profile: &str) -> DialogTemplate {
        let (w, h) = (252, 150);
        let gw = w - 2 * MARGIN;
        let x = MARGIN + 7;
        let lw = 96;
        let cw = gw - 14 - lw;
        DialogTemplate::new(&format!("Messages Options - {system}"), w, h)
            .group(
                MARGIN,
                MARGIN,
                gw,
                32,
                &format!("My messages ({profile})").replace('&', "&&"),
            )
            .label(x, MARGIN + 15, lw, TEXT_HEIGHT, "&When a message arrives:")
            .combo(OWN, x + lw, MARGIN + 13, cw, 60)
            .group(MARGIN, MARGIN + 38, gw, 66, "System operator (QSYSOPR)")
            .check_box(
                OPERATOR,
                x,
                MARGIN + 52,
                gw - 14,
                10,
                "W&atch the system operator's messages",
            )
            .label(x, MARGIN + 69, lw, TEXT_HEIGHT, "Wh&en a message arrives:")
            .combo(OPERATOR_ARRIVAL, x + lw, MARGIN + 67, cw, 60)
            .note(NOTE, x, MARGIN + 87, gw - 14, TEXT_HEIGHT, "")
            .ok_cancel()
    }

    struct Dialog {
        start: MessageOptions,
        authorized: bool,
        chosen: RefCell<Option<MessageOptions>>,
    }

    fn arrival(d: Hwnd, id: u16) -> Arrival {
        Combo::of(d.item(id))
            .selected()
            .and_then(|i| Arrival::ALL.get(i).copied())
            .unwrap_or_default()
    }

    impl Dialog {
        fn operator_changed(&self, d: Hwnd) {
            let on = controls::checked(d.item(OPERATOR)) && self.authorized;
            d.item(OPERATOR_ARRIVAL).set_enabled(on);
        }
    }

    impl Handler for Dialog {
        fn event(&self, d: Hwnd, event: Event<'_>) -> Reply {
            match event {
                Event::InitDialog => {
                    for (id, value) in [
                        (OWN, self.start.own_arrival),
                        (OPERATOR_ARRIVAL, self.start.operator_arrival),
                    ] {
                        let c = Combo::of(d.item(id));
                        for a in Arrival::ALL {
                            c.add(a.label());
                        }
                        c.select(Some(
                            Arrival::ALL.iter().position(|a| *a == value).unwrap_or(0),
                        ));
                    }
                    controls::set_checked(d.item(OPERATOR), self.start.operator && self.authorized);
                    if !self.authorized {
                        d.item(NOTE)
                            .set_text("Your user profile may not display QSYSOPR's messages.");
                        d.item(OPERATOR).set_enabled(false);
                    }
                    self.operator_changed(d);
                    Reply::Default
                }
                Event::Command {
                    id: OPERATOR,
                    code: code::CLICKED,
                } => {
                    self.operator_changed(d);
                    Reply::Handled
                }
                Event::Command {
                    id: id::OK,
                    code: code::CLICKED,
                } => {
                    *self.chosen.borrow_mut() = Some(MessageOptions {
                        own_arrival: arrival(d, OWN),
                        operator: controls::checked(d.item(OPERATOR)) && self.authorized,
                        operator_arrival: arrival(d, OPERATOR_ARRIVAL),
                    });
                    d.end_dialog(id::OK);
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

    fn dialog(o: MessageOptions, authorized: bool) -> Rc<Dialog> {
        Rc::new(Dialog {
            start: o,
            authorized,
            chosen: RefCell::new(None),
        })
    }

    pub fn run(
        parent: Option<&dyn Owner>,
        system: &str,
        profile: &str,
        o: MessageOptions,
        authorized: bool,
    ) -> Option<MessageOptions> {
        let d = dialog(o, authorized);
        qsa_ui::native::modal(&template(system, profile), parent, d.clone());
        d.chosen.borrow_mut().take()
    }

    pub fn view(
        system: &str,
        profile: &str,
        o: MessageOptions,
        authorized: bool,
    ) -> qsa_ui::goldens::View {
        let d = dialog(o, authorized);
        let t = template(system, profile);
        qsa_ui::goldens::View::image(move || qsa_ui::native::capture_modal(&t, d))
    }
}
