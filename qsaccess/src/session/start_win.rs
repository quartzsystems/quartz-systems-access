// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Start 5250 Display on Windows: a dialog of the common controls with the
//! FLTK dialog's fields. Choosing another system shows its last values;
//! Start checks the values and keeps them for the system.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use qsa_config::settings::{ColorMap, ScreenSize, check_device};
use qsa_ui::Owner;
use qsa_win32::controls::{self, Combo};
use qsa_win32::units::{BUTTON_HEIGHT, BUTTON_WIDTH, FIELD_HEIGHT, GAP, MARGIN, TEXT_HEIGHT};
use qsa_win32::{Colour, DialogTemplate, Event, Handler, Hwnd, Reply, code, id};

use super::start::{CCSIDS, StartOptions, options_for, remember};
use crate::app::Shared;

const SYSTEM: u16 = 100;
const SIZE: u16 = 101;
const CCSID: u16 = 102;
const DEVICE: u16 = 103;
const TLS: u16 = 104;
const COLOUR: u16 = 105;
const STATUS: u16 = 106;

const SIZES: [ScreenSize; 2] = [ScreenSize::S24x80, ScreenSize::S27x132];
const COLOURS: [(ColorMap, &str); 2] = [
    (ColorMap::Console, "QS/400 console (green on black)"),
    (ColorMap::BlackOnWhite, "Black on white"),
];

fn template() -> DialogTemplate {
    let (w, h) = (230, 150);
    let lw = 62;
    let fx = MARGIN + lw;
    let fw = w - fx - MARGIN;
    let row = |i: i16| MARGIN + i * 18;
    let by = h - MARGIN - BUTTON_HEIGHT;
    let cancel_x = w - MARGIN - BUTTON_WIDTH;
    DialogTemplate::new("Start 5250 Display", w, h)
        .label(MARGIN, row(0) + 3, lw, TEXT_HEIGHT, "&System:")
        .combo(SYSTEM, fx, row(0) + 1, fw, 120)
        .label(MARGIN, row(1) + 3, lw, TEXT_HEIGHT, "Screen si&ze:")
        .combo(SIZE, fx, row(1) + 1, 70, 60)
        .label(MARGIN, row(2) + 3, lw, TEXT_HEIGHT, "&CCSID:")
        .combo(CCSID, fx, row(2) + 1, fw, 120)
        .label(MARGIN, row(3) + 3, lw, TEXT_HEIGHT, "&Device name:")
        .edit(DEVICE, fx, row(3) + 1, 70, FIELD_HEIGHT)
        .label(fx + 76, row(3) + 3, fw - 76, TEXT_HEIGHT, "(optional)")
        .check_box(TLS, fx, row(4) + 3, fw, 10, "Use T&LS")
        .label(MARGIN, row(5) + 3, lw, TEXT_HEIGHT, "Colour &map:")
        .combo(COLOUR, fx, row(5) + 1, fw, 60)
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
    chosen: RefCell<Option<StartOptions>>,
    error: Cell<bool>,
}

impl Dialog {
    fn show(&self, d: Hwnd, o: &StartOptions) {
        Combo::of(d.item(SIZE)).select(SIZES.iter().position(|s| *s == o.size));
        Combo::of(d.item(CCSID)).select(Some(
            CCSIDS.iter().position(|(c, _)| *c == o.ccsid).unwrap_or(0),
        ));
        d.item(DEVICE).set_text(&o.device);
        controls::set_checked(d.item(TLS), o.tls);
        Combo::of(d.item(COLOUR)).select(COLOURS.iter().position(|(c, _)| *c == o.color));
    }

    fn system(&self, d: Hwnd) -> Option<String> {
        Combo::of(d.item(SYSTEM))
            .selected()
            .and_then(|i| self.names.get(i).cloned())
    }

    fn read(&self, d: Hwnd) -> Result<StartOptions, String> {
        let system = self.system(d).ok_or("Select a system.")?;
        let chosen = |id: u16| Combo::of(d.item(id)).selected().unwrap_or(0);
        Ok(StartOptions {
            system,
            size: SIZES[chosen(SIZE) % 2],
            ccsid: CCSIDS.get(chosen(CCSID)).map_or(37, |(c, _)| *c),
            device: check_device(&d.item(DEVICE).text())?,
            tls: controls::checked(d.item(TLS)),
            color: COLOURS[chosen(COLOUR) % 2].0,
            auto_sign_on: false,
        })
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
                let size = Combo::of(d.item(SIZE));
                size.add("24 x 80");
                size.add("27 x 132");
                let ccsid = Combo::of(d.item(CCSID));
                for (_, name) in CCSIDS {
                    ccsid.add(name);
                }
                let colour = Combo::of(d.item(COLOUR));
                for (_, l) in COLOURS {
                    colour.add(l);
                }
                if let Some(name) = self.system(d) {
                    self.show(d, &options_for(&self.state, &name));
                }
                Reply::Default
            }
            Event::Command {
                id: SYSTEM,
                code: code::COMBO_SELECTION,
            } => {
                if let Some(name) = self.system(d) {
                    self.show(d, &options_for(&self.state, &name));
                }
                Reply::Handled
            }
            Event::Command {
                id: id::OK,
                code: code::CLICKED,
            } => {
                match self.read(d) {
                    Ok(o) => {
                        remember(&self.state, &o);
                        *self.chosen.borrow_mut() = Some(o);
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
                crate::help::show(crate::help::topic::DISPLAY_5250);
                Reply::Handled
            }
            _ => Reply::Default,
        }
    }
}

fn dialog(state: &Shared, system: Option<&str>) -> Rc<Dialog> {
    let st = state.borrow();
    let names: Vec<String> = st.systems.iter().map(|s| s.name.clone()).collect();
    let want = system
        .map(str::to_owned)
        .unwrap_or_else(|| st.settings.last_system.clone());
    let first = names
        .iter()
        .position(|n| n.eq_ignore_ascii_case(&want))
        .or(if names.is_empty() { None } else { Some(0) });
    drop(st);
    Rc::new(Dialog {
        state: state.clone(),
        names,
        first,
        chosen: RefCell::new(None),
        error: Cell::new(false),
    })
}

/// Runs the dialog; the options on Start.
pub fn run(
    parent: Option<&dyn Owner>,
    state: &Shared,
    system: Option<&str>,
) -> Option<StartOptions> {
    let d = dialog(state, system);
    qsa_ui::native::modal(&template(), parent, d.clone());
    d.chosen.borrow_mut().take()
}

/// The dialog as a screenshot view.
pub fn view(state: &Shared, system: Option<&str>) -> qsa_ui::goldens::View {
    let d = dialog(state, system);
    qsa_ui::goldens::View::image(move || qsa_ui::native::capture_modal(&template(), d))
}
