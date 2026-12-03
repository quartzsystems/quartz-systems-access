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
use qsa_win32::{DialogTemplate, Event, Handler, Hwnd, Reply, code};

use super::props::{AUTO_SIGN_ON, H, Props, W};
use super::start::CCSIDS;
use crate::properties::native::{
    FIELD_PX, GROUP_SIDE, GROUP_TOP, INSET, LABEL_DROP, PAD, TEXT_PX, dx, dy, page_size,
};

const PAGE: (i16, i16) = page_size(W, H);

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

// The pages are laid out as the FLTK dialog's are (`props::build`), in its
// pixels from the page's corner (`PAD` and on), and turned into dialog
// units.

/// The width of a page's content in FLTK, in pixels.
const CONTENT_W: i32 = W - 18 - 2 * PAD;

fn general() -> DialogTemplate {
    let (w, h) = PAGE;
    let fh = FIELD_PX;
    let lw = 104;
    let fx = PAD + lw;
    let fw = CONTENT_W - lw;
    // Each row is a field high and 8 pixels apart.
    let row = |i: i32| PAD + i * (fh + 8);
    let label = |t: DialogTemplate, i: i32, text: &str| {
        t.label(
            dx(PAD + INSET),
            dy(row(i) + LABEL_DROP),
            dx(lw - INSET),
            dy(TEXT_PX),
            text,
        )
    };
    let mut t = DialogTemplate::new("", w, h);
    t = label(t, 0, "&Title:").edit(TITLE, dx(fx), dy(row(0)), dx(fw), dy(fh));
    t = label(t, 1, "&System:").combo(SYSTEM, dx(fx), dy(row(1)), dx(fw), 120);
    t = label(t, 2, "Screen si&ze:").combo(SIZE, dx(fx), dy(row(2)), dx(120), 60);
    t = label(t, 3, "&CCSID:").combo(CCSID, dx(fx), dy(row(3)), dx(fw), 120);
    t = label(t, 4, "&Device name:")
        .edit(DEVICE, dx(fx), dy(row(4)), dx(120), dy(fh))
        .label(
            dx(fx + 128 + INSET),
            dy(row(4) + LABEL_DROP),
            dx(fw - 128 - INSET),
            dy(TEXT_PX),
            "(optional)",
        );
    t = t
        .check_box(TLS, dx(fx), dy(row(5)), dx(fw), dy(fh), "Use T&LS")
        .check_box(
            AUTO_SIGN,
            dx(fx),
            dy(row(6)),
            dx(fw),
            dy(fh),
            &AUTO_SIGN_ON.replace('&', "&&"),
        )
        .note(
            WHY,
            dx(fx + 20 + INSET),
            dy(row(7) - 4),
            dx(fw - 20 - INSET),
            dy(30),
            "",
        );
    t = label(t, 8, "Colour &map:").combo(COLOUR, dx(fx), dy(row(8)), dx(fw), 60);
    t.check_box(
        AUTO_CONNECT,
        dx(fx),
        dy(row(9)),
        dx(fw),
        dy(fh),
        "Co&nnect when the session opens",
    )
    .label(
        dx(PAD + INSET),
        dy(row(10) + 6),
        dx(CONTENT_W - INSET),
        dy(34),
        "Changes to the system, screen size, CCSID, device name and TLS take effect at \
         the next connection.",
    )
}

fn hotspots() -> DialogTemplate {
    let (w, h) = PAGE;
    let fh = FIELD_PX;
    let rw = CONTENT_W;
    let gy = PAD + fh + 10;
    let x = PAD + GROUP_SIDE;
    let gw = rw - 2 * GROUP_SIDE;
    DialogTemplate::new("", w, h)
        .check_box(
            HOT_ON,
            dx(PAD),
            dy(PAD),
            dx(rw),
            dy(fh),
            "&Act on text clicked on the screen",
        )
        .group(
            dx(PAD),
            dy(gy),
            dx(rw),
            dy(GROUP_TOP + 2 * 24 + 6),
            "Kinds of text",
        )
        .check_box(
            HOT_FKEYS,
            dx(x),
            dy(gy + GROUP_TOP),
            dx(gw),
            dy(fh),
            "&Function keys, such as F3=Exit: send the key",
        )
        .check_box(
            HOT_PAGING,
            dx(x),
            dy(gy + GROUP_TOP + 24),
            dx(gw),
            dy(fh),
            "&More... and Bottom: page down or up",
        )
        .label(
            dx(PAD + INSET),
            dy(gy + GROUP_TOP + 2 * 24 + 16),
            dx(rw - INSET),
            dy(50),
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
            // The reason automatic sign-on is off is grey, as the box above
            // it is: a disabled static, on the page's own background.
            page.item(WHY).set_enabled(false);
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
