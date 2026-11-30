// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Session Properties on Windows: a property sheet of the common controls
//! with the FLTK dialog's pages, General and Hotspots, editing a [`Props`]
//! draft that each page writes into as its fields change. OK checks the
//! draft as the FLTK dialog's OK does; a value it cannot take opens
//! General and says why.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use qsa_config::Systems;
use qsa_config::qsd::{HOTSPOT_FUNCTION_KEYS, HOTSPOT_PAGING};
use qsa_config::settings::{ColorMap, ScreenSize, check_device};
use qsa_ui::Owner;
use qsa_ui::native::{Native, Page};
use qsa_win32::controls::{self, Combo};
use qsa_win32::units::{FIELD_HEIGHT, MARGIN, TEXT_HEIGHT};
use qsa_win32::{DialogTemplate, Event, Handler, Hwnd, Reply, code};

use super::props::{AUTO_SIGN_ON, Props};
use super::start::CCSIDS;

const PAGE: (i16, i16) = (252, 210);

const TITLE: u16 = 100;
const SYSTEM: u16 = 101;
const SIZE: u16 = 102;
const CCSID: u16 = 103;
const DEVICE: u16 = 104;
const TLS: u16 = 105;
const AUTO_SIGN: u16 = 106;
const WHY: u16 = 107;
const COLOUR: u16 = 108;
const AUTO_CONNECT: u16 = 109;
const HOT_ON: u16 = 120;
const HOT_FKEYS: u16 = 121;
const HOT_PAGING: u16 = 122;

const SIZES: [(ScreenSize, &str); 2] = [
    (ScreenSize::S24x80, "24 x 80"),
    (ScreenSize::S27x132, "27 x 132"),
];
const COLOURS: [(ColorMap, &str); 2] = [
    (ColorMap::Console, "QS/400 console (green on black)"),
    (ColorMap::BlackOnWhite, "Black on white"),
];

/// What the sheet edits, and what it needs to show it.
struct Draft {
    props: RefCell<Props>,
    /// The System list: the configured systems, and the session's own
    /// system first when it is not one of them.
    names: Vec<String>,
    qap_version: Option<u16>,
    result: RefCell<Option<Props>>,
}

impl Draft {
    fn new(p: &Props, systems: &Systems, qap_version: Option<u16>) -> Rc<Draft> {
        let mut names: Vec<String> = systems.iter().map(|s| s.name.clone()).collect();
        if !p.system.is_empty() && !systems.contains(&p.system) {
            names.insert(0, p.system.clone());
        }
        Rc::new(Draft {
            props: RefCell::new(p.clone()),
            names,
            qap_version,
            result: RefCell::new(None),
        })
    }

    /// The draft as the dialog's answer, or what is wrong with it.
    fn read(&self) -> Result<Props, String> {
        let mut p = self.props.borrow().clone();
        if p.system.is_empty() {
            return Err("Select a system.".to_owned());
        }
        p.title = p.title.trim().to_owned();
        p.device = check_device(&p.device)?;
        // Only when it can be used.
        p.auto_sign_on &= self.blocked(p.tls).is_none();
        Ok(p)
    }

    /// Why automatic sign-on cannot be used, if it cannot.
    fn blocked(&self, tls: bool) -> Option<qsa_msg::Message> {
        let system = self.props.borrow().system.clone();
        crate::qap::auto_sign_on_blocked(&system, tls, self.qap_version)
    }
}

fn general() -> DialogTemplate {
    let (w, h) = PAGE;
    let lw = 60;
    let fx = MARGIN + lw;
    let fw = w - fx - MARGIN;
    let row = |i: i16| MARGIN + i * 18;
    DialogTemplate::new("", w, h)
        .label(MARGIN, row(0) + 3, lw, TEXT_HEIGHT, "&Title:")
        .edit(TITLE, fx, row(0) + 1, fw, FIELD_HEIGHT)
        .label(MARGIN, row(1) + 3, lw, TEXT_HEIGHT, "&System:")
        .combo(SYSTEM, fx, row(1) + 1, fw, 120)
        .label(MARGIN, row(2) + 3, lw, TEXT_HEIGHT, "Screen si&ze:")
        .combo(SIZE, fx, row(2) + 1, 70, 60)
        .label(MARGIN, row(3) + 3, lw, TEXT_HEIGHT, "&CCSID:")
        .combo(CCSID, fx, row(3) + 1, fw, 120)
        .label(MARGIN, row(4) + 3, lw, TEXT_HEIGHT, "&Device name:")
        .edit(DEVICE, fx, row(4) + 1, 70, FIELD_HEIGHT)
        .label(fx + 76, row(4) + 3, fw - 76, TEXT_HEIGHT, "(optional)")
        .check_box(TLS, fx, row(5) + 3, fw, 10, "Use T&LS")
        .check_box(
            AUTO_SIGN,
            fx,
            row(6) + 2,
            fw,
            10,
            &AUTO_SIGN_ON.replace('&', "&&"),
        )
        .note(WHY, fx + 12, row(6) + 14, fw - 12, 2 * TEXT_HEIGHT, "")
        .label(MARGIN, row(8) + 3, lw, TEXT_HEIGHT, "Colour &map:")
        .combo(COLOUR, fx, row(8) + 1, fw, 60)
        .check_box(
            AUTO_CONNECT,
            fx,
            row(9) + 3,
            fw,
            10,
            "Co&nnect when the session opens",
        )
        .label(
            MARGIN,
            row(10) + 6,
            w - 2 * MARGIN,
            2 * TEXT_HEIGHT + 2,
            "Changes to the system, screen size, CCSID, device name and TLS take effect at \
             the next connection.",
        )
}

fn hotspots() -> DialogTemplate {
    let (w, h) = PAGE;
    let gw = w - 2 * MARGIN;
    DialogTemplate::new("", w, h)
        .check_box(
            HOT_ON,
            MARGIN,
            MARGIN,
            gw,
            10,
            "&Act on text clicked on the screen",
        )
        .group(MARGIN, MARGIN + 16, gw, 46, "Kinds of text")
        .check_box(
            HOT_FKEYS,
            MARGIN + 7,
            MARGIN + 30,
            gw - 14,
            10,
            "&Function keys, such as F3=Exit: send the key",
        )
        .check_box(
            HOT_PAGING,
            MARGIN + 7,
            MARGIN + 46,
            gw - 14,
            10,
            "&More... and Bottom: page down or up",
        )
        .label(
            MARGIN,
            MARGIN + 70,
            gw,
            3 * TEXT_HEIGHT + 2,
            "Only protected text on the screen is looked at, never what is in an input \
             field. The pointer becomes a hand over text that can be clicked.",
        )
}

struct PageHandler {
    general: bool,
    draft: Rc<Draft>,
    filling: Cell<bool>,
}

impl PageHandler {
    /// Automatic sign-on on or off, with the reason when it is off.
    fn auto_sign_on(&self, page: Hwnd) {
        let blocked = self.draft.blocked(self.draft.props.borrow().tls);
        page.item(AUTO_SIGN).set_enabled(blocked.is_none());
        page.item(WHY)
            .set_text(&blocked.map(|m| m.to_string()).unwrap_or_default());
    }

    fn kinds_enabled(&self, page: Hwnd) {
        let on = self.draft.props.borrow().hotspots.enabled;
        page.item(HOT_FKEYS).set_enabled(on);
        page.item(HOT_PAGING).set_enabled(on);
    }

    fn fill(&self, page: Hwnd) {
        let p = self.draft.props.borrow().clone();
        if self.general {
            page.item(TITLE).set_text(&p.title);
            let system = Combo::of(page.item(SYSTEM));
            for n in &self.draft.names {
                system.add(n);
            }
            system.select(
                self.draft
                    .names
                    .iter()
                    .position(|n| n.eq_ignore_ascii_case(&p.system)),
            );
            let size = Combo::of(page.item(SIZE));
            for (_, l) in SIZES {
                size.add(l);
            }
            size.select(SIZES.iter().position(|(s, _)| *s == p.size));
            let ccsid = Combo::of(page.item(CCSID));
            for (_, name) in CCSIDS {
                ccsid.add(name);
            }
            ccsid.select(Some(
                CCSIDS.iter().position(|(c, _)| *c == p.ccsid).unwrap_or(0),
            ));
            page.item(DEVICE).set_text(&p.device);
            controls::set_checked(page.item(TLS), p.tls);
            controls::set_checked(page.item(AUTO_SIGN), p.auto_sign_on);
            let colour = Combo::of(page.item(COLOUR));
            for (_, l) in COLOURS {
                colour.add(l);
            }
            colour.select(COLOURS.iter().position(|(c, _)| *c == p.color));
            controls::set_checked(page.item(AUTO_CONNECT), p.auto_connect);
            self.auto_sign_on(page);
        } else {
            controls::set_checked(page.item(HOT_ON), p.hotspots.enabled);
            let has = |k: &str| p.hotspots.kinds.iter().any(|x| x == k);
            controls::set_checked(page.item(HOT_FKEYS), has(HOTSPOT_FUNCTION_KEYS));
            controls::set_checked(page.item(HOT_PAGING), has(HOTSPOT_PAGING));
            self.kinds_enabled(page);
        }
    }

    fn edited(&self, page: Hwnd, id: u16) {
        let checked = || controls::checked(page.item(id));
        let chosen = || Combo::of(page.item(id)).selected();
        {
            let mut p = self.draft.props.borrow_mut();
            match id {
                TITLE => p.title = page.item(TITLE).text(),
                SYSTEM => {
                    if let Some(n) = chosen().and_then(|i| self.draft.names.get(i)) {
                        p.system = n.clone();
                    }
                }
                SIZE => p.size = chosen().map_or(ScreenSize::S24x80, |i| SIZES[i % 2].0),
                CCSID => p.ccsid = chosen().and_then(|i| CCSIDS.get(i)).map_or(37, |(c, _)| *c),
                DEVICE => p.device = page.item(DEVICE).text(),
                TLS => p.tls = checked(),
                AUTO_SIGN => p.auto_sign_on = checked(),
                COLOUR => p.color = chosen().map_or(ColorMap::Console, |i| COLOURS[i % 2].0),
                AUTO_CONNECT => p.auto_connect = checked(),
                HOT_ON => p.hotspots.enabled = checked(),
                HOT_FKEYS => p.hotspots.set(HOTSPOT_FUNCTION_KEYS, checked()),
                HOT_PAGING => p.hotspots.set(HOTSPOT_PAGING, checked()),
                _ => return,
            }
        }
        match id {
            TLS | SYSTEM => self.auto_sign_on(page),
            HOT_ON => self.kinds_enabled(page),
            _ => {}
        }
        self.draft.result.borrow_mut().take();
        page.page_changed();
    }

    fn apply(&self, page: Hwnd) -> Reply {
        if self.draft.result.borrow().is_some() {
            return Reply::Default;
        }
        match self.draft.read() {
            Ok(p) => {
                *self.draft.result.borrow_mut() = Some(p);
                Reply::Default
            }
            Err(text) => {
                let sheet = page.parent();
                if let Some(sheet) = sheet {
                    sheet.select_page(0);
                }
                qsa_ui::MessageBox::new("Session Properties", &text)
                    .glyph(qsa_ui::Glyph::Cross)
                    .run(sheet.map(Native).as_ref().map(|n| n as &dyn Owner));
                Reply::Value(2)
            }
        }
    }
}

impl Handler for PageHandler {
    fn event(&self, page: Hwnd, event: Event<'_>) -> Reply {
        match event {
            Event::InitDialog => {
                self.filling.set(true);
                self.fill(page);
                self.filling.set(false);
                Reply::Default
            }
            Event::Command { id, code } if !self.filling.get() => {
                if matches!(
                    code,
                    code::EDIT_CHANGE | code::COMBO_SELECTION | code::CLICKED
                ) {
                    self.edited(page, id);
                }
                Reply::Default
            }
            // The reason automatic sign-on is off is in the disabled text's
            // colour, as the box above it is.
            Event::StaticColour { id: WHY, colour } => {
                *colour = Some(qsa_win32::metrics::gray_text());
                Reply::Handled
            }
            Event::Apply => self.apply(page),
            Event::Help => {
                crate::help::show(crate::help::topic::DISPLAY_5250);
                Reply::Handled
            }
            _ => Reply::Default,
        }
    }
}

fn pages(draft: &Rc<Draft>) -> Vec<Page> {
    [
        ("General", general(), true),
        ("Hotspots", hotspots(), false),
    ]
    .into_iter()
    .map(|(title, template, general)| {
        let h: Rc<dyn Handler> = Rc::new(PageHandler {
            general,
            draft: draft.clone(),
            filling: Cell::new(false),
        });
        (title.to_owned(), template, h)
    })
    .collect()
}

/// Runs the sheet; `Some` with the new values on OK.
pub fn edit(
    parent: Option<&dyn Owner>,
    title: &str,
    p: &Props,
    systems: &Systems,
    qap_version: Option<u16>,
) -> Option<Props> {
    let draft = Draft::new(p, systems, qap_version);
    if qsa_ui::native::sheet(parent, title, pages(&draft), 0) {
        draft.result.borrow_mut().take()
    } else {
        None
    }
}

/// The sheet open on page `tab`, as a screenshot view.
pub fn view(
    title: &str,
    p: &Props,
    systems: &Systems,
    qap_version: Option<u16>,
    tab: usize,
) -> qsa_ui::goldens::View {
    let draft = Draft::new(p, systems, qap_version);
    let title = title.to_owned();
    qsa_ui::goldens::View::image(move || qsa_ui::native::capture_sheet(&title, pages(&draft), tab))
}
