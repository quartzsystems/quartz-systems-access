// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The system properties dialog on Windows: a property sheet of the common
//! controls with the FLTK dialog's pages, General, Connection, Ports and
//! Security, and the same rules ([`super::tab_for`], `Systems::check`).
//!
//! A sheet creates a page only when it is first shown, so the pages do not
//! hold the values: a [`Draft`] does, and each page writes into it as its
//! fields change. OK asks each page that was shown to apply; the first
//! checks the whole draft, and on a bad value shows the page that holds it
//! and says what is wrong, leaving the sheet open.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use qsa_config::system::{PORT_FIELDS, Ports};
use qsa_config::{AddressLookup, CaCertificate, Invalid, System, Systems};
use qsa_ui::Owner;
use qsa_ui::native::{Native, Page};
use qsa_win32::controls::{self, Combo};
use qsa_win32::{
    Align, Colour, Column, DialogTemplate, Event, Font, Handler, Hwnd, ListView, Rect, Reply, code,
};

use super::{
    Changed, LOOKUPS, SIGN_ON_NOTE, TAB_CONNECTION, TAB_GENERAL, TAB_PORTS, add_certificate,
    port_rows, tab_for, tell,
};
use crate::certs::model::{self, Entry, What};

/// A horizontal length of the FLTK dialogs, in pixels at 96 DPI, as dialog
/// units of the message font, rounded. Segoe UI 9 pt has base units of 7
/// by 15 pixels, and a dialog unit is a quarter of the one and an eighth
/// of the other, so the sheets keep the FLTK layout at any DPI.
pub(crate) const fn dx(px: i32) -> i16 {
    ((px * 8 + 7) / 14) as i16
}

/// A vertical length of the FLTK dialogs, in pixels, as dialog units; see
/// [`dx`].
pub(crate) const fn dy(px: i32) -> i16 {
    ((px * 16 + 15) / 30) as i16
}

/// The size of a page, in dialog units, of a sheet whose FLTK dialog is
/// `w` by `h` pixels: the sheet's tabs, margins and buttons take 20 pixels
/// across and 69 down, as `PropertyDialog`'s do, so the sheet's client
/// area is the FLTK dialog's size.
pub(crate) const fn page_size(w: i32, h: i32) -> (i16, i16) {
    (dx(w - 20), dy(h - 69))
}

/// Where the FLTK page's content starts, in pixels from the page's corner:
/// its padding.
pub(crate) const PAD: i32 = 10;

/// The height of a field and of a line of text, in pixels, as FLTK has
/// them.
pub(crate) const FIELD_PX: i32 = 21;
pub(crate) const TEXT_PX: i32 = 15;
/// How far a label sits below the top of the field beside it, in pixels:
/// FLTK centres it on the field.
pub(crate) const LABEL_DROP: i32 = 3;
/// How far in from its frame FLTK draws a label's text, in pixels: a
/// label's static control starts this far to the right.
pub(crate) const INSET: i32 = 3;

/// The size of each page, in dialog units.
const PAGE: (i16, i16) = page_size(super::W, super::H);

/// What the sheet is editing: the values of every page, whether or not it
/// has been shown.
pub(super) struct Draft {
    name: RefCell<String>,
    description: RefCell<String>,
    use_tls: Cell<bool>,
    default_user: RefCell<String>,
    lookup: Cell<usize>,
    fixed_ip: RefCell<String>,
    /// Each port field (its index in `PORT_FIELDS`) and its text.
    ports: RefCell<Vec<(usize, String)>>,
    pub(super) cas: Rc<RefCell<Vec<CaCertificate>>>,
    /// The certificates in `cas`, row for row as the Security page lists
    /// them.
    entries: RefCell<Vec<Entry>>,
    /// The Security page, once it has been shown.
    security: Cell<Option<Hwnd>>,
    pub(super) changed: Changed,
    trusted_for: Vec<String>,
    systems: Systems,
    old_name: Option<String>,
    /// What OK saves, once the draft has passed.
    result: RefCell<Option<System>>,
}

impl Draft {
    pub(super) fn new(systems: &Systems, initial: &System, old_name: Option<&str>) -> Rc<Draft> {
        let mut ports = Vec::new();
        for (_, plain, tls) in port_rows() {
            for i in [plain, tls].into_iter().flatten() {
                ports.push((i, (PORT_FIELDS[i].get)(&initial.ports).to_string()));
            }
        }
        let d = Rc::new(Draft {
            name: RefCell::new(initial.name.clone()),
            description: RefCell::new(initial.description.clone()),
            use_tls: Cell::new(initial.use_tls),
            default_user: RefCell::new(initial.default_user.clone()),
            lookup: Cell::new(
                LOOKUPS
                    .iter()
                    .position(|(l, _)| *l == initial.address_lookup)
                    .unwrap_or(0),
            ),
            fixed_ip: RefCell::new(initial.fixed_ip.clone()),
            ports: RefCell::new(ports),
            cas: Rc::new(RefCell::new(initial.ca_certificates.clone())),
            entries: RefCell::new(Vec::new()),
            security: Cell::new(None),
            changed: Rc::default(),
            trusted_for: Some(initial.name.trim().to_owned())
                .filter(|n| !n.is_empty())
                .into_iter()
                .collect(),
            systems: systems.clone(),
            old_name: old_name.map(str::to_owned),
            result: RefCell::new(None),
        });
        d.refill();
        d
    }

    /// The draft as a system, or the page to show and what is wrong.
    fn read(&self) -> Result<System, (usize, String)> {
        let mut s = System {
            name: self.name.borrow().trim().to_owned(),
            description: self.description.borrow().trim().to_owned(),
            use_tls: self.use_tls.get(),
            default_user: self.default_user.borrow().trim().to_owned(),
            fixed_ip: self.fixed_ip.borrow().trim().to_owned(),
            ca_certificates: self.cas.borrow().clone(),
            ..System::default()
        };
        s.address_lookup = LOOKUPS
            .get(self.lookup.get())
            .map_or(AddressLookup::Always, |(l, _)| *l);
        for (i, text) in self.ports.borrow().iter() {
            let field = &PORT_FIELDS[*i];
            match text.trim().parse::<u16>() {
                Ok(v) if v > 0 => (field.set)(&mut s.ports, v),
                _ => return Err((TAB_PORTS, Invalid::PortZero(field.label).to_string())),
            }
        }
        self.systems
            .check(self.old_name.as_deref(), &s)
            .map_err(|e| (tab_for(&e), e.to_string()))?;
        Ok(s)
    }

    /// Reads the certificates of the CA list again and redraws the
    /// Security page's list, if it is there.
    pub(super) fn refill(&self) {
        let found = model::entries(
            &[(String::new(), self.cas.borrow().clone())],
            &model::read_file,
        );
        let n = found.len();
        *self.entries.borrow_mut() = found;
        if let Some(page) = self.security.get() {
            let list = ListView::of(page.item(LIST));
            list.set_row_count(n);
            list.redraw_visible();
            buttons(page, &self.entries.borrow(), list.selected());
        }
    }

    /// OK on a page: checks the draft once for every page. On a bad value,
    /// shows its page and says why, and keeps the sheet open.
    fn apply(&self, page: Hwnd) -> Reply {
        if self.result.borrow().is_some() {
            return Reply::Default;
        }
        match self.read() {
            Ok(s) => {
                *self.result.borrow_mut() = Some(s);
                Reply::Default
            }
            Err((tab, text)) => {
                let sheet = page.parent();
                if let Some(sheet) = sheet {
                    sheet.select_page(tab);
                }
                qsa_ui::MessageBox::new("System Properties", &text)
                    .glyph(qsa_ui::Glyph::Cross)
                    .run(sheet.map(Native).as_ref().map(|n| n as &dyn Owner));
                Reply::Value(2)
            }
        }
    }
}

// The pages' controls.
const NAME: u16 = 100;
const DESCRIPTION: u16 = 101;
const USE_TLS: u16 = 102;
const DEFAULT_USER: u16 = 110;
const LOOKUP: u16 = 111;
const FIXED_IP: u16 = 112;
const RESET: u16 = 120;
/// The first port field; field `i` of `PORT_FIELDS` is this plus `i`.
const PORT: u16 = 130;
const LIST: u16 = 150;
const ADD: u16 = 151;
const REMOVE: u16 = 152;
const VIEW: u16 = 153;

/// The width and height of a page's content, in pixels, as FLTK lays it
/// out: the page inside its padding.
const CONTENT: (i32, i32) = (super::W - 18 - 2 * PAD, super::H - 69 - 2 * PAD);

/// FLTK's button size, in pixels.
const BUTTON_PX: (i32, i32) = (75, 23);

/// The inset of a group box's content from its top and its sides, in
/// pixels, as FLTK's group boxes have it.
pub(crate) const GROUP_TOP: i32 = 20;
pub(crate) const GROUP_SIDE: i32 = 10;

// The pages are laid out as the FLTK dialog's are, in its pixels from the
// page's corner (`PAD` and on), and turned into dialog units.

fn general() -> DialogTemplate {
    let (w, h) = PAGE;
    let (rw, _) = CONTENT;
    let lw = 90;
    let fx = PAD + lw;
    let fw = rw - lw;
    DialogTemplate::new("", w, h)
        .label(
            dx(PAD + INSET),
            dy(PAD + LABEL_DROP),
            dx(lw - INSET),
            dy(TEXT_PX),
            "System &name:",
        )
        .edit(NAME, dx(fx), dy(PAD), dx(fw), dy(FIELD_PX))
        .label(
            dx(PAD + INSET),
            dy(PAD + 28 + LABEL_DROP),
            dx(lw - INSET),
            dy(TEXT_PX),
            "&Description:",
        )
        .edit(DESCRIPTION, dx(fx), dy(PAD + 28), dx(fw), dy(FIELD_PX))
        .check_box(
            USE_TLS,
            dx(fx),
            dy(PAD + 58),
            dx(220),
            dy(FIELD_PX),
            "&Use TLS for all connections",
        )
}

fn connection() -> DialogTemplate {
    let (w, h) = PAGE;
    let (rw, _) = CONTENT;
    let fh = FIELD_PX;
    let x = PAD + GROUP_SIDE;
    // Sign-on: the user ID, and the note of three lines under it.
    let gh = GROUP_TOP + 28 + 3 * 16 + 10;
    let y = PAD + GROUP_TOP;
    // Address, below it.
    let ay = PAD + gh + 10;
    let lw = 120;
    DialogTemplate::new("", w, h)
        .group(dx(PAD), dy(PAD), dx(rw), dy(gh), "Sign-on")
        .label(
            dx(x + INSET),
            dy(y + LABEL_DROP),
            dx(100 - INSET),
            dy(TEXT_PX),
            "Default &user ID:",
        )
        .edit(DEFAULT_USER, dx(x + 100), dy(y), dx(150), dy(fh))
        .label(
            dx(x + INSET),
            dy(y + 28),
            dx(rw - 2 * GROUP_SIDE - INSET),
            dy(3 * 16),
            SIGN_ON_NOTE,
        )
        .group(
            dx(PAD),
            dy(ay),
            dx(rw),
            dy(GROUP_TOP + 2 * 28 + 6),
            "Address",
        )
        .label(
            dx(x + INSET),
            dy(ay + GROUP_TOP + LABEL_DROP),
            dx(lw - INSET),
            dy(TEXT_PX),
            "&Look up address:",
        )
        .combo(LOOKUP, dx(x + lw), dy(ay + GROUP_TOP), dx(110), 60)
        .label(
            dx(x + INSET),
            dy(ay + GROUP_TOP + 28 + LABEL_DROP),
            dx(lw - INSET),
            dy(TEXT_PX),
            "&Fixed IP address:",
        )
        .edit(
            FIXED_IP,
            dx(x + lw),
            dy(ay + GROUP_TOP + 28),
            dx(160),
            dy(fh),
        )
}

// The Ports page's column heads, which are bold.
const HEAD_SERVICE: u16 = 160;
const HEAD_PORT: u16 = 161;
const HEAD_TLS: u16 = 162;

fn ports() -> DialogTemplate {
    let (w, h) = PAGE;
    let (rw, rh) = CONTENT;
    let fh = FIELD_PX;
    let (c1, c2, c3) = (PAD, PAD + 150, PAD + 230);
    // A head is 18 pixels high in FLTK, its text centred.
    let head_y = dy(PAD + 2);
    let mut t = DialogTemplate::new("", w, h)
        .value(
            HEAD_SERVICE,
            dx(c1 + INSET),
            head_y,
            dx(80 - INSET),
            dy(TEXT_PX),
            "Service",
        )
        .value(
            HEAD_PORT,
            dx(c2 + INSET),
            head_y,
            dx(80 - INSET),
            dy(TEXT_PX),
            "Port",
        )
        .value(
            HEAD_TLS,
            dx(c3 + INSET),
            head_y,
            dx(80 - INSET),
            dy(TEXT_PX),
            "TLS port",
        );
    let mut y = PAD + 22;
    for (service, plain, tls) in port_rows() {
        t = t.label(
            dx(c1 + INSET),
            dy(y + LABEL_DROP),
            dx(140 - INSET),
            dy(TEXT_PX),
            service,
        );
        for (x, idx) in [(c2, plain), (c3, tls)] {
            if let Some(i) = idx {
                t = t.number(PORT + i as u16, dx(x), dy(y), dx(64), dy(fh));
            }
        }
        y += fh + 3;
    }
    let (bw, bh) = (120, BUTTON_PX.1);
    t.label(
        dx(c1 + INSET),
        dy(y + 6),
        dx(rw - INSET),
        dy(2 * 18),
        "QAP always uses TLS. 5250 sessions use the Telnet TLS port\r\nwhen Use TLS for all \
         connections is selected.",
    )
    .button(
        RESET,
        dx(PAD + rw - bw),
        dy(PAD + rh - bh),
        dx(bw),
        dy(bh),
        "&Reset to defaults",
    )
}

fn security() -> DialogTemplate {
    let (w, h) = PAGE;
    let (rw, rh) = CONTENT;
    let (bw, bh) = BUTTON_PX;
    let lw = rw - bw - 8;
    let ly = PAD + 22;
    let bx = PAD + lw + 8;
    DialogTemplate::new("", w, h)
        .label(
            dx(PAD + INSET),
            dy(PAD + 2),
            dx(rw - INSET),
            dy(TEXT_PX),
            "&Trusted CA certificates:",
        )
        .list_view(LIST, dx(PAD), dy(ly), dx(lw), dy(rh - 22))
        .button(ADD, dx(bx), dy(ly), dx(bw), dy(bh), "&Add...")
        .button(REMOVE, dx(bx), dy(ly + 29), dx(bw), dy(bh), "&Remove")
        .button(VIEW, dx(bx), dy(ly + 58), dx(bw), dy(bh), "&View...")
}

/// Remove and View as the selection allows.
fn buttons(page: Hwnd, entries: &[Entry], selected: Option<usize>) {
    let entry = selected.and_then(|i| entries.get(i));
    page.item(REMOVE).set_enabled(entry.is_some());
    page.item(VIEW)
        .set_enabled(entry.is_some_and(|e| e.certificate().is_some()));
}

/// One page of the sheet: which, and the draft it edits.
struct PageHandler {
    tab: usize,
    draft: Rc<Draft>,
    /// While the page fills its fields, their change notifications are
    /// not edits.
    filling: Cell<bool>,
    /// The Ports page's column heads' font, while the page is open.
    bold: RefCell<Option<Font>>,
}

impl PageHandler {
    fn fill(&self, page: Hwnd) {
        let d = &self.draft;
        match self.tab {
            TAB_GENERAL => {
                page.item(NAME).set_text(&d.name.borrow());
                page.item(DESCRIPTION).set_text(&d.description.borrow());
                controls::set_checked(page.item(USE_TLS), d.use_tls.get());
            }
            TAB_CONNECTION => {
                page.item(DEFAULT_USER).set_text(&d.default_user.borrow());
                let lookup = Combo::of(page.item(LOOKUP));
                for (_, l) in LOOKUPS {
                    lookup.add(l);
                }
                lookup.select(Some(d.lookup.get()));
                page.item(FIXED_IP).set_text(&d.fixed_ip.borrow());
                self.fixed_ip_enabled(page);
            }
            TAB_PORTS => {
                for (i, text) in d.ports.borrow().iter() {
                    page.item(PORT + *i as u16).set_text(text);
                }
                let bold = Font::bold(page.dpi());
                for id in [HEAD_SERVICE, HEAD_PORT, HEAD_TLS] {
                    page.item(id).set_font(&bold);
                }
                *self.bold.borrow_mut() = Some(bold);
            }
            _ => {
                let list = ListView::of(page.item(LIST));
                let (rw, _) = CONTENT;
                let lw = rw - BUTTON_PX.0 - 8;
                let width = page
                    .dialog_units(Rect::new(0, 0, i32::from(dx(lw)), 8))
                    .width;
                let date = page
                    .dialog_units(Rect::new(0, 0, i32::from(dx(150)), 8))
                    .width;
                list.set_columns(&[
                    Column::new("Certificate", width - date - 4, Align::Left),
                    Column::new("Valid to", date, Align::Left),
                ]);
                d.security.set(Some(page));
                d.refill();
            }
        }
    }

    fn fixed_ip_enabled(&self, page: Hwnd) {
        let never =
            LOOKUPS.get(self.draft.lookup.get()).map(|(l, _)| *l) == Some(AddressLookup::Never);
        page.item(FIXED_IP).set_enabled(never);
    }

    /// A field changed: into the draft with it.
    fn edited(&self, page: Hwnd, id: u16) {
        let d = &self.draft;
        let text = || page.item(id).text();
        match id {
            NAME => *d.name.borrow_mut() = text(),
            DESCRIPTION => *d.description.borrow_mut() = text(),
            USE_TLS => d.use_tls.set(controls::checked(page.item(USE_TLS))),
            DEFAULT_USER => *d.default_user.borrow_mut() = text(),
            LOOKUP => {
                d.lookup
                    .set(Combo::of(page.item(LOOKUP)).selected().unwrap_or(0));
                self.fixed_ip_enabled(page);
            }
            FIXED_IP => *d.fixed_ip.borrow_mut() = text(),
            id if id >= PORT && usize::from(id - PORT) < PORT_FIELDS.len() => {
                let i = usize::from(id - PORT);
                let t = text();
                if let Some(p) = d.ports.borrow_mut().iter_mut().find(|(f, _)| *f == i) {
                    p.1 = t;
                }
            }
            _ => return,
        }
        // Something to save: a new check, and Apply.
        d.result.borrow_mut().take();
        page.page_changed();
    }

    fn command(&self, page: Hwnd, id: u16) {
        let d = &self.draft;
        let owner = page.parent().map(Native);
        let owner = owner.as_ref().map(|n| n as &dyn Owner);
        match id {
            RESET => {
                let defaults = Ports::default();
                for (i, _) in d.ports.borrow().iter() {
                    page.item(PORT + *i as u16)
                        .set_text(&(PORT_FIELDS[*i].get)(&defaults).to_string());
                }
            }
            ADD => {
                if add_certificate(owner, &mut d.cas.borrow_mut()) {
                    d.refill();
                    tell(&d.changed);
                    page.page_changed();
                }
            }
            REMOVE => {
                let row = ListView::of(page.item(LIST)).selected();
                let entry = row.and_then(|i| d.entries.borrow().get(i).cloned());
                if let Some(e) = entry {
                    model::remove_entry(&mut d.cas.borrow_mut(), &e, &model::read_file);
                    d.refill();
                    tell(&d.changed);
                    page.page_changed();
                }
            }
            VIEW => self.view(ListView::of(page.item(LIST)).selected(), owner),
            _ => {}
        }
    }

    fn view(&self, row: Option<usize>, owner: Option<&dyn Owner>) {
        let entry = row.and_then(|i| self.draft.entries.borrow().get(i).cloned());
        if let Some(c) = entry.as_ref().and_then(Entry::certificate) {
            crate::certs::show_view(owner, c, &self.draft.trusted_for);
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
                match code {
                    code::EDIT_CHANGE | code::COMBO_SELECTION => self.edited(page, id),
                    code::CLICKED if id == USE_TLS => self.edited(page, id),
                    code::CLICKED => self.command(page, id),
                    _ => {}
                }
                Reply::Default
            }
            Event::ListCell {
                id: LIST,
                row,
                column,
                cell,
            } => {
                let now = crate::certs::clock();
                if let Some(e) = self.draft.entries.borrow().get(row) {
                    cell.text = match (&e.what, column) {
                        (What::Certificate(c), 0) => c.info.subject.clone(),
                        (What::Certificate(c), _) => c.valid_to(now),
                        (What::Unreadable { path, .. }, 0) => path.display().to_string(),
                        // The reason is in Certificate Management, which has
                        // the room for it.
                        (What::Unreadable { .. }, _) => "File not readable".to_owned(),
                    };
                }
                Reply::Handled
            }
            Event::ListCellColour {
                id: LIST,
                row,
                column: 1,
                colour,
            } => {
                let now = crate::certs::clock();
                let bad = self
                    .draft
                    .entries
                    .borrow()
                    .get(row)
                    .is_some_and(|e| match &e.what {
                        What::Certificate(c) => c.validity(now) == model::Validity::Expired,
                        What::Unreadable { .. } => true,
                    });
                if bad {
                    let (r, g, b) = qsa_ui::theme::colors::STATUS_ERROR.to_rgb();
                    *colour = Some(qsa_win32::metrics::chosen(Colour::rgb(r, g, b)));
                }
                Reply::Handled
            }
            Event::ListSelection { id: LIST } => {
                buttons(
                    page,
                    &self.draft.entries.borrow(),
                    ListView::of(page.item(LIST)).selected(),
                );
                Reply::Handled
            }
            Event::ListActivate { id: LIST, row } => {
                let owner = page.parent().map(Native);
                self.view(Some(row), owner.as_ref().map(|n| n as &dyn Owner));
                Reply::Handled
            }
            Event::Apply => self.draft.apply(page),
            Event::Help => {
                crate::help::show_at(
                    crate::help::topic::GETTING_STARTED,
                    Some(crate::help::SYSTEM_CONFIGURATIONS),
                );
                Reply::Handled
            }
            _ => Reply::Default,
        }
    }
}

/// The sheet's pages, each editing `draft`.
fn pages(draft: &Rc<Draft>) -> Vec<Page> {
    [
        ("General", general()),
        ("Connection", connection()),
        ("Ports", ports()),
        ("Security", security()),
    ]
    .into_iter()
    .enumerate()
    .map(|(tab, (title, template))| {
        let h: Rc<dyn Handler> = Rc::new(PageHandler {
            tab,
            draft: draft.clone(),
            filling: Cell::new(false),
            bold: RefCell::new(None),
        });
        (title.to_owned(), template, h)
    })
    .collect()
}

/// Runs the sheet over `draft`; the system to save, or `None`.
pub(super) fn run(parent: Option<&dyn Owner>, title: &str, draft: &Rc<Draft>) -> Option<System> {
    if qsa_ui::native::sheet(parent, title, pages(draft), TAB_GENERAL) {
        draft.result.borrow_mut().take()
    } else {
        None
    }
}

/// The sheet open on page `tab`, as a screenshot view.
pub(super) fn view(title: &str, system: &System, tab: usize) -> qsa_ui::goldens::View {
    let title = title.to_owned();
    let system = system.clone();
    qsa_ui::goldens::View::image(move || {
        let draft = Draft::new(&Systems::default(), &system, Some(&system.name));
        qsa_ui::native::capture_sheet(&title, pages(&draft), tab)
    })
}

/// So the Security page is in step with Certificate Management while the
/// sheet is open.
pub(super) fn refill_of(draft: &Rc<Draft>) -> Rc<dyn Fn()> {
    let d = Rc::downgrade(draft);
    Rc::new(move || {
        if let Some(d) = d.upgrade() {
            d.refill();
        }
    })
}
