// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Certificate Management on Windows: a window of the common controls with
//! the FLTK window's tabs, list and buttons, behind the same [`View`]; View
//! and the choice of systems are dialogs of them. Close is the default
//! button and Escape presses it too.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use qsa_ui::Owner;
use qsa_ui::chan::Sender;
use qsa_ui::listtable::Cell as ListCell;
use qsa_ui::native::Native;
use qsa_ui::statusbar::Status;
use qsa_win32::controls::{self, Tabs};
use qsa_win32::metrics::scale;

use crate::properties::native::{FIELD_PX, INSET, TEXT_PX, dx, dy};
use qsa_win32::{
    Align, CheckList, Colour, Column, DialogTemplate, Event, Font, Handler, Hwnd, ListView, Rect,
    Reply, Window, WindowOptions, code, id,
};

use super::model::Certificate;
use super::{
    COLUMNS, FINGERPRINT_COLUMN, FUNCTION, H, Req, SystemsDialog, View, W, this_computer_text,
    view_lines,
};

const TABS: u16 = 100;
const LIST: u16 = 101;
const VIEW: u16 = 102;
const IMPORT: u16 = 103;
const EXPORT: u16 = 104;
const TRUSTED_FOR: u16 = 105;
const REMOVE: u16 = 106;
const THIS_COMPUTER: u16 = 107;
const STATUS: u16 = 108;
const HELP: u16 = 109;
const CLOSE: u16 = id::OK;

/// The controls of the Certificates tab, and of This computer.
const CERTIFICATES_PAGE: [u16; 6] = [LIST, VIEW, IMPORT, EXPORT, TRUSTED_FOR, REMOVE];
const COMPUTER_PAGE: [u16; 1] = [THIS_COMPUTER];

/// The face of the fingerprint and serial number, as Run Command's.
const MONO_FACE: &str = "Cascadia Mono";

/// A row as the list shows it: each cell's text and status.
type Row = Vec<(String, Status)>;

struct State {
    tx: Sender<Req>,
    font: RefCell<Option<Font>>,
    /// The fingerprint column's font.
    mono: RefCell<Option<Font>>,
    rows: RefCell<Vec<Row>>,
    status: Cell<Status>,
    store: usize,
}

impl State {
    fn create(&self, w: Hwnd) {
        let tabs = Tabs::create(w, TABS);
        tabs.add("Certificates");
        tabs.add("This computer");
        tabs.select(0);
        let list = ListView::create(w, LIST);
        let dpi = w.dpi();
        // The last column takes what is left of the list's width as the
        // window opens; set once, as the list is made, so that its heading
        // is drawn whole.
        let used: i32 = COLUMNS[..5].iter().map(|c| c.1).sum();
        let list_w = W - 2 * 10 - 95 - 8 - 2 * 10;
        let mut columns = COLUMNS;
        columns[5].1 = (list_w - 24 - used).max(columns[5].1);
        list.set_columns(
            &columns
                .iter()
                .map(|(t, px)| Column::new(t, scale(*px, dpi), Align::Left))
                .collect::<Vec<_>>(),
        );
        for (id, text) in [
            (VIEW, "&View..."),
            (IMPORT, "&Import..."),
            (EXPORT, "&Export..."),
            (TRUSTED_FOR, "&Trusted for..."),
            (REMOVE, "&Remove"),
            (HELP, "&Help"),
        ] {
            controls::button(w, id, text, false);
        }
        controls::button(w, CLOSE, "Close", true);
        controls::wrapped_text(w, THIS_COMPUTER).set_text(&this_computer_text(self.store));
        controls::status_text(w, STATUS, "");
        let font = Font::message(dpi);
        w.set_font_all(&font);
        *self.font.borrow_mut() = Some(font);
        // The fingerprint is system output, in its font, as in View.
        let mono = Font::with_face(dpi, MONO_FACE);
        list.set_column_font(FINGERPRINT_COLUMN, &mono);
        *self.mono.borrow_mut() = Some(mono);
        show_page(w, 0);

        Tabs::of(w.item(TABS)).send_to_back();
    }

    fn layout(&self, w: Hwnd, width: i32, height: i32) {
        let s = |v: i32| scale(v, w.dpi());
        let (m, bh, bw, sbw) = (s(10), s(23), s(95), s(75));
        let tabs = Tabs::of(w.item(TABS));
        let area = Rect::new(m, m, width - 2 * m, height - 3 * m - bh);
        tabs.hwnd().set_rect(area);
        let page = tabs.page_rect(area);
        // A margin inside the page.
        let page = Rect::new(
            page.x + s(6),
            page.y + s(6),
            page.width - 2 * s(6),
            page.height - 2 * s(6),
        );
        let lw = page.width - bw - s(8);
        w.item(LIST)
            .set_rect(Rect::new(page.x, page.y, lw, page.height));
        let bx = page.x + lw + s(8);
        let mut y = page.y;
        for (id, gap) in [
            (VIEW, 6),
            (IMPORT, 6),
            (EXPORT, 18),
            (TRUSTED_FOR, 6),
            (REMOVE, 6),
        ] {
            w.item(id).set_rect(Rect::new(bx, y, bw, bh));
            y += bh + s(gap);
        }
        w.item(THIS_COMPUTER).set_rect(Rect::new(
            page.x,
            page.y,
            page.width.min(s(620)),
            page.height,
        ));
        let by = height - m - bh;
        let help_x = width - m - sbw;
        let close_x = help_x - s(6) - sbw;
        w.item(HELP).set_rect(Rect::new(help_x, by, sbw, bh));
        w.item(CLOSE).set_rect(Rect::new(close_x, by, sbw, bh));
        w.item(STATUS)
            .set_rect(Rect::new(m, by + s(4), close_x - 2 * m, s(16)));
    }
}

/// Shows the controls of tab `tab` and hides the other's.
fn show_page(w: Hwnd, tab: usize) {
    for id in CERTIFICATES_PAGE {
        w.item(id).set_visible(tab == 0);
    }
    for id in COMPUTER_PAGE {
        w.item(id).set_visible(tab == 1);
    }
}

struct Handle(Rc<State>);

impl Handler for Handle {
    fn event(&self, w: Hwnd, event: Event<'_>) -> Reply {
        let st = &self.0;
        let send = |r: Req| st.tx.send(r);
        match event {
            Event::Create => {
                st.create(w);
                Reply::Default
            }
            Event::Size { width, height, .. } => {
                st.layout(w, width, height);
                Reply::Handled
            }
            Event::MinSize(size) => {
                *size = (scale(640, w.dpi()), scale(320, w.dpi()));
                Reply::Handled
            }
            Event::StaticBackground { control, window } => {
                *window = control == w.item(THIS_COMPUTER);
                Reply::Handled
            }
            Event::TabChanged { id: TABS } => {
                show_page(w, Tabs::of(w.item(TABS)).selected().unwrap_or(0));
                Reply::Handled
            }
            Event::Command {
                id,
                code: code::CLICKED,
            } => {
                let r = match id {
                    VIEW => Req::View,
                    IMPORT => Req::Import,
                    EXPORT => Req::Export,
                    TRUSTED_FOR => Req::TrustedFor,
                    REMOVE => Req::Remove,
                    CLOSE | id::CANCEL => Req::Close,
                    HELP => {
                        crate::help::show(crate::help::topic::CERTIFICATE_MANAGEMENT);
                        return Reply::Handled;
                    }
                    _ => return Reply::Default,
                };
                send(r);
                Reply::Handled
            }
            Event::Close => {
                send(Req::Close);
                Reply::Handled
            }
            Event::ListCell {
                id: LIST,
                row,
                column,
                cell,
            } => {
                if let Some(c) = st.rows.borrow().get(row).and_then(|r| r.get(column)) {
                    cell.text.clone_from(&c.0);
                }
                Reply::Handled
            }
            Event::ListCellColour {
                id: LIST,
                row,
                column,
                colour,
            } => {
                if let Some(c) = st.rows.borrow().get(row).and_then(|r| r.get(column))
                    && c.1 != Status::Neutral
                {
                    let (r, g, b) = c.1.color().to_rgb();
                    *colour = Some(qsa_win32::metrics::chosen(Colour::rgb(r, g, b)));
                }
                Reply::Handled
            }
            Event::ListSelection { id: LIST } => {
                send(Req::Selected);
                Reply::Handled
            }
            Event::ListActivate { id: LIST, .. } => {
                send(Req::View);
                Reply::Handled
            }
            Event::StaticColour { id: STATUS, colour } if st.status.get() != Status::Neutral => {
                let (r, g, b) = st.status.get().color().to_rgb();
                *colour = Some(Colour::rgb(r, g, b));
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

struct NativeView {
    st: Rc<State>,
    owner: Native,
}

impl NativeView {
    fn hwnd(&self) -> Hwnd {
        self.owner.0
    }

    fn list(&self) -> ListView {
        ListView::of(self.hwnd().item(LIST))
    }
}

impl View for NativeView {
    fn owner(&self) -> &dyn Owner {
        &self.owner
    }

    fn shown(&self) -> bool {
        self.hwnd().exists() && self.hwnd().visible()
    }

    fn centre(&self, parent: Option<&dyn Owner>) {
        qsa_ui::native::centre(self.hwnd(), parent);
    }

    fn show(&self) {
        self.hwnd().set_visible(true);
        self.hwnd().bring_to_front();
    }

    fn hide(&self) {
        self.hwnd().set_visible(false);
    }

    fn set_rows(&self, rows: Vec<Vec<ListCell>>) {
        let r: Vec<Row> = rows
            .into_iter()
            .map(|cells| cells.into_iter().map(|c| (c.text, c.status)).collect())
            .collect();
        let n = r.len();
        *self.st.rows.borrow_mut() = r;
        self.list().set_row_count(n);
        self.list().redraw_visible();
    }

    fn selected(&self) -> Option<usize> {
        self.list().selected()
    }

    fn select(&self, row: Option<usize>) {
        self.list().select(row);
    }

    fn set_buttons(&self, certificate: bool, row: bool) {
        for id in [VIEW, EXPORT, TRUSTED_FOR] {
            self.hwnd().item(id).set_enabled(certificate);
        }
        self.hwnd().item(REMOVE).set_enabled(row);
    }

    fn set_status(&self, text: &str, status: Status) {
        self.st.status.set(status);
        self.hwnd().item(STATUS).set_text(text);
    }

    fn select_tab(&self, tab: usize) {
        Tabs::of(self.hwnd().item(TABS)).select(tab);
        show_page(self.hwnd(), tab);
    }

    fn view(&self) -> qsa_ui::goldens::View {
        qsa_ui::native::window_view(self.hwnd())
    }
}

impl Drop for NativeView {
    fn drop(&mut self) {
        self.hwnd().destroy();
    }
}

/// Makes the window saying the operating system's store supplies `store`
/// certificates, not shown; its controls send `tx` their requests.
pub fn build(store: usize, tx: Sender<Req>) -> Box<dyn View> {
    let st = Rc::new(State {
        tx,
        font: RefCell::new(None),
        mono: RefCell::new(None),
        rows: RefCell::new(Vec::new()),
        status: Cell::new(Status::Neutral),
        store,
    });
    let dpi = qsa_win32::metrics::system_dpi();
    let hwnd = Window::create(
        WindowOptions {
            title: FUNCTION,
            size: Some((scale(W, dpi), scale(H, dpi))),
            menu: None,
            owner: None,
            dialog_keys: true,
        },
        Rc::new(Handle(st.clone())),
    )
    .expect("the Certificate Management window can be made");
    let r = hwnd.client_rect();
    st.layout(hwnd, r.width, r.height);
    Box::new(NativeView {
        st,
        owner: Native(hwnd),
    })
}

// ---------------------------------------------------------------------
// View.

const PEM: u16 = 200;
const COPY: u16 = 201;
/// The first id of View's values.
const FIRST_VALUE: u16 = 210;

/// View, laid out as the FLTK dialog is (`view_dialog`), in its pixels
/// turned into dialog units.
fn view_template(c: &Certificate, systems: &[String], now: i64) -> (DialogTemplate, ViewHandler) {
    let (w, h, m) = (580, 566, 12);
    let lw = 130;
    let vw = w - 2 * m - lw;
    let mut t = DialogTemplate::new(&format!("View Certificate - {}", c.name()), dx(w), dy(h));
    let mut y = m;
    let mut mono = Vec::new();
    let mut error = None;
    for (i, l) in view_lines(c, systems, now).into_iter().enumerate() {
        let id = FIRST_VALUE + i as u16;
        // 18 pixels a line and 2 over; 4 between rows.
        let rh = 18 * l.lines + 2;
        let value = l.value.replace('\n', "\r\n");
        t = t.label(
            dx(m + INSET),
            dy(y + 1),
            dx(lw - INSET),
            dy(TEXT_PX),
            l.label,
        );
        let (vx, vy, vww) = (dx(m + lw + INSET), dy(y + 1), dx(vw - INSET));
        t = if l.lines == 1 {
            t.value(id, vx, vy, vww, dy(TEXT_PX), &value)
        } else {
            t.note(id, vx, vy, vww, dy(rh), &value)
        };
        if l.mono {
            mono.push(id);
        }
        if l.error {
            error = Some(id);
        }
        y += rh + 4;
    }
    let (bw, bh) = (75, 23);
    let by = h - m - bh;
    let t = t
        .text_view(PEM, dx(m), dy(y + 4), dx(w - 2 * m), dy(by - 8 - (y + 4)))
        .button(
            COPY,
            dx(w - m - 2 * bw - 6),
            dy(by),
            dx(bw),
            dy(bh),
            "&Copy",
        )
        .default_button(id::CANCEL, dx(w - m - bw), dy(by), dx(bw), dy(bh), "Close");
    let pem = c.pem().replace("\r\n", "\n").replace('\n', "\r\n");
    (
        t,
        ViewHandler {
            mono,
            error,
            pem,
            text: super::view_text(c, systems, now),
            fonts: RefCell::new(Vec::new()),
        },
    )
}

/// Takes the scroll bar off a text view whose text all shows, as FLTK's
/// text display shows none then.
fn scroll_bar_if_needed(edit: Hwnd) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_STYLE, GetWindowLongPtrW, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        SWP_NOZORDER, SendMessageW, SetWindowLongPtrW, SetWindowPos, WS_VSCROLL,
    };
    /// EM_GETLINECOUNT, EM_LINEINDEX and EM_POSFROMCHAR.
    const LINE_COUNT: u32 = 0x00BA;
    const LINE_INDEX: u32 = 0x00BB;
    const POS_FROM_CHAR: u32 = 0x00D6;
    let h = edit.raw() as windows_sys::Win32::Foundation::HWND;
    // SAFETY: the handle is the dialog's edit control, alive for the calls;
    // the messages take and give plain numbers.
    unsafe {
        let lines = SendMessageW(h, LINE_COUNT, 0, 0) as i32;
        let second = SendMessageW(h, LINE_INDEX, 1, 0);
        if lines < 2 || second < 0 {
            return;
        }
        // A multi-line edit control gives a character's place as x in the
        // low word and y in the high.
        let top = |at: usize| i32::from((SendMessageW(h, POS_FROM_CHAR, at, 0) >> 16) as i16);
        let (y0, y1) = (top(0), top(second as usize));
        if y0 + lines * (y1 - y0) > edit.client_rect().height {
            return;
        }
        let style = GetWindowLongPtrW(h, GWL_STYLE);
        SetWindowLongPtrW(h, GWL_STYLE, style & !(WS_VSCROLL as isize));
        SetWindowPos(
            h,
            std::ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

/// View's handler.
struct ViewHandler {
    /// The values in the system-output font, and the one shown as an error.
    mono: Vec<u16>,
    error: Option<u16>,
    pem: String,
    /// What Copy puts on the clipboard.
    text: String,
    fonts: RefCell<Vec<Font>>,
}

impl Handler for ViewHandler {
    fn event(&self, d: Hwnd, event: Event<'_>) -> Reply {
        match event {
            Event::InitDialog => {
                let mono = Font::with_face(d.dpi(), MONO_FACE);
                for id in &self.mono {
                    d.item(*id).set_font(&mono);
                }
                d.item(PEM).set_font(&mono);
                d.item(PEM).set_text(&self.pem);
                scroll_bar_if_needed(d.item(PEM));
                self.fonts.borrow_mut().push(mono);
                d.item(id::CANCEL).focus();
                Reply::Handled
            }
            Event::Command {
                id: COPY,
                code: code::CLICKED,
            } => {
                qsa_ui::rt::copy(&self.text);
                Reply::Handled
            }
            Event::StaticColour { id, colour } if Some(id) == self.error => {
                let (r, g, b) = Status::Error.color().to_rgb();
                *colour = Some(Colour::rgb(r, g, b));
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

pub fn show_view(parent: Option<&dyn Owner>, c: &Certificate, systems: &[String], now: i64) {
    let (t, h) = view_template(c, systems, now);
    qsa_ui::native::modal(&t, parent, Rc::new(h));
}

pub fn view_view(c: &Certificate, systems: &[String], now: i64) -> qsa_ui::goldens::View {
    let (t, h) = view_template(c, systems, now);
    qsa_ui::goldens::View::image(move || qsa_ui::native::capture_modal(&t, Rc::new(h)))
}

// ---------------------------------------------------------------------
// The choice of systems.

const INTRO: u16 = 300;
const SYSTEMS: u16 = 301;
const SYSTEMS_STATUS: u16 = 302;
const ALL: u16 = 303;
const NONE: u16 = 304;

/// The choice of systems, laid out as the FLTK dialog is
/// (`FltkSystems::build`), in its pixels turned into dialog units.
fn systems_template(d: &SystemsDialog) -> DialogTemplate {
    let (m, w) = (12, 400);
    let row = FIELD_PX + 1;
    let shown = (d.systems.len() as i32).clamp(4, 10);
    let list_h = shown * row + 6;
    let (intro_h, status_h) = (34, 18);
    let (bw, bh) = (75, 23);
    let h = m + intro_h + 4 + list_h + 4 + status_h + 4 + bh + m;
    let ly = m + intro_h + 4;
    let by = h - m - bh;
    let inset = INSET;
    let button = |t: DialogTemplate, id: u16, x: i32, text: &str| {
        t.button(id, dx(x), dy(by), dx(bw), dy(bh), text)
    };
    let mut t = DialogTemplate::new(&d.title, dx(w), dy(h))
        .note(
            INTRO,
            dx(m + inset),
            dy(m),
            dx(w - 2 * m - 2 * inset),
            dy(intro_h),
            &d.intro,
        )
        .check_list(SYSTEMS, dx(m), dy(ly), dx(w - 2 * m), dy(list_h))
        .note(
            SYSTEMS_STATUS,
            dx(m + inset),
            dy(ly + list_h + 4 + 1),
            dx(w - 2 * m - 2 * inset),
            dy(TEXT_PX),
            "",
        );
    t = button(t, ALL, m, "Select &All");
    t = button(t, NONE, m + bw + 6, "C&lear All");
    t.default_button(id::OK, dx(w - m - 2 * bw - 6), dy(by), dx(bw), dy(bh), "OK")
        .button(id::CANCEL, dx(w - m - bw), dy(by), dx(bw), dy(bh), "Cancel")
}

/// Takes the column header off a list view: the FLTK list of systems is a
/// column of check boxes with no heading.
fn hide_header(list: Hwnd) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_STYLE, GetWindowLongPtrW, SetWindowLongPtrW,
    };
    /// LVS_NOCOLUMNHEADER.
    const NO_COLUMN_HEADER: isize = 0x4000;
    let h = list.raw() as windows_sys::Win32::Foundation::HWND;
    // SAFETY: the handle is the dialog's list view, alive for the calls; a
    // list view takes this style at any time and hides its header.
    unsafe {
        let style = GetWindowLongPtrW(h, GWL_STYLE);
        SetWindowLongPtrW(h, GWL_STYLE, style | NO_COLUMN_HEADER);
    }
}

/// The choice of systems' handler.
struct Systems {
    systems: Vec<(String, bool)>,
    need_one: bool,
    error: Cell<bool>,
    chosen: RefCell<Option<Vec<String>>>,
}

impl Handler for Systems {
    fn event(&self, d: Hwnd, event: Event<'_>) -> Reply {
        let list = CheckList::of(d.item(SYSTEMS));
        match event {
            Event::InitDialog => {
                hide_header(list.hwnd());
                let width = list.hwnd().client_rect().width - scale(4, d.dpi());
                list.set_columns(&[Column::new("System", width, Align::Left)]);
                for (name, on) in &self.systems {
                    list.add_row(std::slice::from_ref(name), *on);
                }
                Reply::Default
            }
            Event::Command {
                id: id @ (ALL | NONE),
                code: code::CLICKED,
            } => {
                for row in 0..list.row_count() {
                    list.set_checked(row, id == ALL);
                }
                Reply::Handled
            }
            Event::Command {
                id: id::OK,
                code: code::CLICKED,
            } => {
                let ticked: Vec<String> = (0..list.row_count())
                    .filter(|&r| list.checked(r))
                    .filter_map(|r| self.systems.get(r).map(|(n, _)| n.clone()))
                    .collect();
                if self.need_one && ticked.is_empty() {
                    self.error.set(true);
                    d.item(SYSTEMS_STATUS)
                        .set_text("Select at least one system.");
                    return Reply::Handled;
                }
                *self.chosen.borrow_mut() = Some(ticked);
                d.end_dialog(id::OK);
                Reply::Handled
            }
            Event::StaticColour {
                id: SYSTEMS_STATUS,
                colour,
            } if self.error.get() => {
                let (r, g, b) = Status::Error.color().to_rgb();
                *colour = Some(Colour::rgb(r, g, b));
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

fn systems(d: &SystemsDialog, need_one: bool) -> Rc<Systems> {
    Rc::new(Systems {
        systems: d.systems.clone(),
        need_one,
        error: Cell::new(false),
        chosen: RefCell::new(None),
    })
}

pub fn run_systems(
    d: &SystemsDialog,
    parent: Option<&dyn Owner>,
    need_one: bool,
) -> Option<Vec<String>> {
    let h = systems(d, need_one);
    qsa_ui::native::modal(&systems_template(d), parent, h.clone());
    h.chosen.borrow_mut().take()
}

pub fn systems_view(d: &SystemsDialog) -> qsa_ui::goldens::View {
    let t = systems_template(d);
    let h = systems(d, false);
    qsa_ui::goldens::View::image(move || qsa_ui::native::capture_modal(&t, h))
}
