// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The Start 5250 Printer dialog: system, printer device (required),
//! message queue and library, CCSID, where output goes, and TLS. On Windows
//! it is a dialog of the common controls ([`native`]); elsewhere it is
//! drawn with FLTK ([`build`]). Both check the fields with [`Fields::read`].

#[cfg(not(windows))]
use fltk::button::CheckButton;
#[cfg(not(windows))]
use fltk::input::Input;
#[cfg(not(windows))]
use fltk::menu::Choice;
#[cfg(not(windows))]
use fltk::prelude::*;
#[cfg(not(windows))]
use fltk::window::Window;
use qsa_config::qsp::{PrinterFile, Target};
use qsa_config::settings::check_device;
use qsa_ui::Owner;
#[cfg(not(windows))]
use qsa_ui::chan;
#[cfg(not(windows))]
use qsa_ui::chan::Emit;
#[cfg(not(windows))]
use qsa_ui::controls;
#[cfg(not(windows))]
use qsa_ui::propdialog::center_on;
#[cfg(not(windows))]
use qsa_ui::statusbar::Status;
#[cfg(not(windows))]
use qsa_ui::statusbar::StatusLine;
#[cfg(not(windows))]
use qsa_ui::theme;
#[cfg(not(windows))]
use qsa_ui::theme::colors;

use crate::app::Shared;
use crate::session::start::CCSIDS;

pub const W: i32 = 420;
pub const H: i32 = 318;

/// The output choices, in the order shown.
pub const TARGETS: &[(Target, &str)] = &[
    (Target::Pdf, "PDF files"),
    (Target::Printer, "System printer"),
    (Target::Both, "PDF files and system printer"),
];

/// The fields as typed and chosen.
pub(crate) struct Fields {
    pub system: Option<String>,
    pub device: String,
    pub msgq: String,
    pub msgq_lib: String,
    /// Places in [`CCSIDS`] and [`TARGETS`].
    pub ccsid: usize,
    pub target: usize,
    pub tls: bool,
}

impl Fields {
    /// The session the fields describe, or what is wrong with them.
    pub(crate) fn read(&self, state: &Shared) -> Result<PrinterFile, String> {
        let name = self.system.clone().ok_or("Select a system.")?;
        if self.device.trim().is_empty() {
            return Err(qsa_msg::message(qsa_msg::id::PRINTER_DEVICE_REQUIRED, &[]).text);
        }
        let device = check_device(&self.device)?;
        let msgq = check_device(&self.msgq).map_err(|_| "Message queue must be 1 to 10 letters, digits, #, $, @ or _, starting with a letter, #, $ or @.".to_owned())?;
        let lib = check_device(&self.msgq_lib).map_err(|_| "Library must be 1 to 10 letters, digits, #, $, @ or _, starting with a letter, #, $ or @.".to_owned())?;
        let st = state.borrow();
        let system = st.systems.get(&name).ok_or("Select a system.")?;
        let mut f = PrinterFile::new(system, &device);
        f.system.tls = self.tls;
        if f.system.tls != system.use_tls {
            f.system.telnet_port = if f.system.tls {
                system.ports.telnet_tls
            } else {
                system.ports.telnet
            };
        }
        f.printer.message_queue = msgq;
        f.printer.message_queue_library = lib;
        f.printer.ccsid = CCSIDS.get(self.ccsid).map_or(37, |(c, _)| *c);
        f.output.target = TARGETS.get(self.target).map_or(Target::Pdf, |(t, _)| *t);
        Ok(f)
    }
}

/// The systems to list, and the one to choose first.
pub(crate) fn systems(state: &Shared, system: Option<&str>) -> (Vec<String>, Option<usize>) {
    let st = state.borrow();
    let names: Vec<String> = st.systems.iter().map(|s| s.name.clone()).collect();
    let want = system
        .map(str::to_owned)
        .unwrap_or_else(|| st.settings.last_system.clone());
    let first = names
        .iter()
        .position(|n| n.eq_ignore_ascii_case(&want))
        .or(if names.is_empty() { None } else { Some(0) });
    (names, first)
}

/// The dialog's widgets.
#[cfg(not(windows))]
pub struct StartDialog {
    pub window: Window,
    system: Choice,
    device: Input,
    msgq: Input,
    msgq_lib: Input,
    ccsid: Choice,
    target: Choice,
    tls: CheckButton,
    status: StatusLine,
}

#[cfg(not(windows))]
impl StartDialog {
    /// The session the fields describe, or what is wrong with them.
    fn read(&self, state: &Shared) -> Result<PrinterFile, String> {
        Fields {
            system: self.system.choice(),
            device: self.device.value(),
            msgq: self.msgq.value(),
            msgq_lib: self.msgq_lib.value(),
            ccsid: self.ccsid.value().max(0) as usize,
            target: self.target.value().max(0) as usize,
            tls: self.tls.is_checked(),
        }
        .read(state)
    }
}

#[cfg(not(windows))]
fn build_with(state: &Shared, system: Option<&str>) -> (StartDialog, chan::Receiver<bool>) {
    let (tx, rx) = chan::channel::<bool>();
    let m = 12;
    let (lw, fh) = (124, theme::FIELD_H);
    let fw = W - 2 * m - lw;
    let mut window = Window::new(0, 0, W, H, None);
    crate::help::attach(&mut window, crate::help::topic::PRINTER_5250);
    window.set_label("Start 5250 Printer");
    window.set_color(colors::FACE);
    window.make_modal(true);
    let mut y = m;
    let row = |y: &mut i32, label: &str| {
        controls::label(m, *y, lw, fh, label);
        let at = *y;
        *y += fh + 10;
        at
    };
    let at = row(&mut y, "System:");
    let mut sys = controls::combo(m + lw, at, fw, fh);
    let at = row(&mut y, "Device name:");
    let device = controls::field(m + lw, at, 120, fh);
    controls::label(m + lw + 128, at, fw - 128, fh, "(required)");
    let at = row(&mut y, "Message queue:");
    let mut msgq = controls::field(m + lw, at, 120, fh);
    msgq.set_value("QSYSOPR");
    let at = row(&mut y, "Library:");
    let mut msgq_lib = controls::field(m + lw, at, 120, fh);
    msgq_lib.set_value("QSYS");
    let at = row(&mut y, "CCSID:");
    let mut ccsid = controls::combo(m + lw, at, fw, fh);
    for (_, name) in CCSIDS {
        ccsid.add_choice(name);
    }
    ccsid.set_value(0);
    let at = row(&mut y, "Output:");
    let mut target = controls::combo(m + lw, at, fw, fh);
    for (_, name) in TARGETS {
        target.add_choice(name);
    }
    target.set_value(0);
    let at = row(&mut y, "");
    let tls = controls::check(m + lw, at, fw, fh, "Use TLS");

    let bh = theme::BUTTON_H;
    let bw = theme::BUTTON_W;
    let status = StatusLine::new(m, H - m - bh - bh - 10, W - 2 * m, bh);
    let mut ok = controls::default_button(W - 2 * m - 2 * bw + m / 2, H - m - bh, bw, bh, "Start");
    ok.emit_to(tx, true);
    let mut cancel = controls::button(W - m - bw, H - m - bh, bw, bh, "Cancel");
    cancel.emit_to(tx, false);
    window.end();
    window.set_callback(move |_| tx.send(false));

    {
        let (names, first) = systems(state, system);
        for n in &names {
            sys.add_choice(n);
        }
        sys.set_value(first.map_or(-1, |i| i as i32));
        let st = state.borrow();
        if let Some(s) = sys.choice().and_then(|n| st.systems.get(&n)) {
            tls.set_checked(s.use_tls);
        }
    }
    {
        let state = state.clone();
        let tls = tls.clone();
        sys.set_callback(move |c| {
            if let Some(s) = c
                .choice()
                .and_then(|n| state.borrow().systems.get(&n).cloned())
            {
                tls.set_checked(s.use_tls);
            }
        });
    }
    (
        StartDialog {
            window,
            system: sys,
            device,
            msgq,
            msgq_lib,
            ccsid,
            target,
            tls,
            status,
        },
        rx,
    )
}

#[cfg(not(windows))]
/// Builds the dialog without showing it (for screenshots).
pub fn build(state: &Shared, system: Option<&str>) -> StartDialog {
    build_with(state, system).0
}

/// Runs the dialog over `parent`; on Start, the new printer session.
pub fn run(
    parent: Option<&dyn Owner>,
    state: &Shared,
    system: Option<&str>,
) -> Option<PrinterFile> {
    #[cfg(windows)]
    return native::run(parent, state, system);
    #[cfg(not(windows))]
    run_fltk(parent, state, system)
}

/// The dialog as a screenshot view: on Windows the dialog of the common
/// controls, elsewhere the FLTK window.
pub fn view(state: &Shared, system: Option<&str>) -> qsa_ui::goldens::View {
    #[cfg(windows)]
    {
        native::view(state, system)
    }
    #[cfg(not(windows))]
    {
        build(state, system).window.into()
    }
}

#[cfg(not(windows))]
fn run_fltk(
    parent: Option<&dyn Owner>,
    state: &Shared,
    system: Option<&str>,
) -> Option<PrinterFile> {
    let (mut d, rx) = build_with(state, system);
    center_on(&mut d.window, parent);
    d.window.show();
    while d.window.shown() {
        qsa_ui::rt::wait();
        match rx.recv() {
            Some(true) => match d.read(state) {
                Ok(f) => {
                    d.window.hide();
                    return Some(f);
                }
                Err(e) => d.status.set(&e, Status::Error),
            },
            Some(false) => d.window.hide(),
            None => {}
        }
    }
    None
}

/// The dialog on Windows: a dialog of the common controls with the same
/// fields. Choosing a system sets TLS from its configuration.
#[cfg(windows)]
mod native {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use qsa_config::qsp::PrinterFile;
    use qsa_ui::Owner;
    use qsa_win32::controls::{self, Combo};
    use qsa_win32::units::{BUTTON_HEIGHT, BUTTON_WIDTH, FIELD_HEIGHT, GAP, MARGIN, TEXT_HEIGHT};
    use qsa_win32::{Colour, DialogTemplate, Event, Handler, Hwnd, Reply, code, id};

    use super::{Fields, TARGETS, systems};
    use crate::app::Shared;
    use crate::session::start::CCSIDS;

    const SYSTEM: u16 = 100;
    const DEVICE: u16 = 101;
    const MSGQ: u16 = 102;
    const LIB: u16 = 103;
    const CCSID: u16 = 104;
    const TARGET: u16 = 105;
    const TLS: u16 = 106;
    const STATUS: u16 = 107;

    fn template() -> DialogTemplate {
        let (w, h) = (240, 170);
        let lw = 70;
        let fx = MARGIN + lw;
        let fw = w - fx - MARGIN;
        let row = |i: i16| MARGIN + i * 18;
        let by = h - MARGIN - BUTTON_HEIGHT;
        let cancel_x = w - MARGIN - BUTTON_WIDTH;
        DialogTemplate::new("Start 5250 Printer", w, h)
            .label(MARGIN, row(0) + 3, lw, TEXT_HEIGHT, "&System:")
            .combo(SYSTEM, fx, row(0) + 1, fw, 120)
            .label(MARGIN, row(1) + 3, lw, TEXT_HEIGHT, "&Device name:")
            .edit(DEVICE, fx, row(1) + 1, 70, FIELD_HEIGHT)
            .label(fx + 76, row(1) + 3, fw - 76, TEXT_HEIGHT, "(required)")
            .label(MARGIN, row(2) + 3, lw, TEXT_HEIGHT, "&Message queue:")
            .edit(MSGQ, fx, row(2) + 1, 70, FIELD_HEIGHT)
            .label(MARGIN, row(3) + 3, lw, TEXT_HEIGHT, "Li&brary:")
            .edit(LIB, fx, row(3) + 1, 70, FIELD_HEIGHT)
            .label(MARGIN, row(4) + 3, lw, TEXT_HEIGHT, "&CCSID:")
            .combo(CCSID, fx, row(4) + 1, fw, 120)
            .label(MARGIN, row(5) + 3, lw, TEXT_HEIGHT, "&Output:")
            .combo(TARGET, fx, row(5) + 1, fw, 60)
            .check_box(TLS, fx, row(6) + 3, fw, 10, "Use T&LS")
            .note(
                STATUS,
                MARGIN,
                by - TEXT_HEIGHT - 6,
                w - 2 * MARGIN,
                TEXT_HEIGHT,
                "",
            )
            .default_button(
                id::OK,
                cancel_x - GAP - BUTTON_WIDTH,
                by,
                BUTTON_WIDTH,
                BUTTON_HEIGHT,
                "Start",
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

    struct Dialog {
        state: Shared,
        names: Vec<String>,
        first: Option<usize>,
        started: RefCell<Option<PrinterFile>>,
        error: Cell<bool>,
    }

    impl Dialog {
        fn system(&self, d: Hwnd) -> Option<String> {
            Combo::of(d.item(SYSTEM))
                .selected()
                .and_then(|i| self.names.get(i).cloned())
        }

        /// TLS as the chosen system's configuration has it.
        fn tls_for_system(&self, d: Hwnd) {
            let tls = self
                .system(d)
                .and_then(|n| self.state.borrow().systems.get(&n).map(|s| s.use_tls));
            if let Some(tls) = tls {
                controls::set_checked(d.item(TLS), tls);
            }
        }

        fn fields(&self, d: Hwnd) -> Fields {
            let chosen = |id: u16| Combo::of(d.item(id)).selected().unwrap_or(0);
            Fields {
                system: self.system(d),
                device: d.item(DEVICE).text(),
                msgq: d.item(MSGQ).text(),
                msgq_lib: d.item(LIB).text(),
                ccsid: chosen(CCSID),
                target: chosen(TARGET),
                tls: controls::checked(d.item(TLS)),
            }
        }
    }

    impl Handler for Dialog {
        fn event(&self, d: Hwnd, event: Event<'_>) -> Reply {
            match event {
                Event::InitDialog => {
                    let sys = Combo::of(d.item(SYSTEM));
                    for n in &self.names {
                        sys.add(n);
                    }
                    sys.select(self.first);
                    d.item(MSGQ).set_text("QSYSOPR");
                    d.item(LIB).set_text("QSYS");
                    let ccsid = Combo::of(d.item(CCSID));
                    for (_, name) in CCSIDS {
                        ccsid.add(name);
                    }
                    ccsid.select(Some(0));
                    let target = Combo::of(d.item(TARGET));
                    for (_, name) in TARGETS {
                        target.add(name);
                    }
                    target.select(Some(0));
                    self.tls_for_system(d);
                    Reply::Default
                }
                Event::Command {
                    id: SYSTEM,
                    code: code::COMBO_SELECTION,
                } => {
                    self.tls_for_system(d);
                    Reply::Handled
                }
                Event::Command {
                    id: id::OK,
                    code: code::CLICKED,
                } => {
                    match self.fields(d).read(&self.state) {
                        Ok(f) => {
                            *self.started.borrow_mut() = Some(f);
                            d.end_dialog(id::OK);
                        }
                        Err(e) => {
                            self.error.set(true);
                            d.item(STATUS).set_text(&e);
                        }
                    }
                    Reply::Handled
                }
                Event::StaticColour { id: STATUS, colour } if self.error.get() => {
                    let (r, g, b) = qsa_ui::theme::colors::STATUS_ERROR.to_rgb();
                    *colour = Some(Colour::rgb(r, g, b));
                    Reply::Handled
                }
                Event::Help => {
                    crate::help::show(crate::help::topic::PRINTER_5250);
                    Reply::Handled
                }
                _ => Reply::Default,
            }
        }
    }

    fn dialog(state: &Shared, system: Option<&str>) -> Rc<Dialog> {
        let (names, first) = systems(state, system);
        Rc::new(Dialog {
            state: state.clone(),
            names,
            first,
            started: RefCell::new(None),
            error: Cell::new(false),
        })
    }

    pub fn run(
        parent: Option<&dyn Owner>,
        state: &Shared,
        system: Option<&str>,
    ) -> Option<PrinterFile> {
        let d = dialog(state, system);
        qsa_ui::native::modal(&template(), parent, d.clone());
        d.started.borrow_mut().take()
    }

    pub fn view(state: &Shared, system: Option<&str>) -> qsa_ui::goldens::View {
        let d = dialog(state, system);
        qsa_ui::goldens::View::image(move || qsa_ui::native::capture_modal(&template(), d))
    }
}
