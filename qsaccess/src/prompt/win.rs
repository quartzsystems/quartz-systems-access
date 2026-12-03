// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Prompt on Windows: a window of the common controls with the FLTK
//! dialog's parts, behind the same [`View`]. The parameters are in a panel
//! that scrolls; its owner is off while it is up, as for a dialog. OK is
//! the default button, Escape is Cancel, F1 asks for the help of the field
//! with the focus and F10 for the additional parameters.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use qap_client::proto::ops::command::{ParmNode, Show};
use qsa_ui::Owner;
use qsa_ui::chan::Sender;
use qsa_ui::listtable::Cell as LCell;
use qsa_ui::native::Native;
use qsa_ui::statusbar::Status;
use qsa_win32::controls::{self, Combo};
use qsa_win32::metrics::scale;
use qsa_win32::{
    Accelerators, Align, Colour, Column, Event, Font, Handler, Hwnd, Key, ListView, Rect, Reply,
    Window, WindowOptions, code, id,
};

use super::form::Form;
use super::{
    COLUMNS, FIELD_X, INDENT, KEY_X, M, MESSAGES_H, ROW, Request, View, W, choices, field_w,
    has_additional, rows_needed, shown, title,
};

const PANEL: u16 = 100;
const STRING_LABEL: u16 = 101;
const STRING: u16 = 102;
const MESSAGES: u16 = 103;
const ADDITIONAL: u16 = 104;
const SHOW_STRING: u16 = 105;
const HELP: u16 = 106;
const STATUS: u16 = 107;
/// The first id of the controls in the panel.
const FIRST_ROW_ID: u16 = 1000;

/// The face of the command string, as Run Command's.
const MONO_FACE: &str = "Cascadia Mono";

/// A field and the node and entry it gives a value for.
struct Field {
    hwnd: Hwnd,
    node: u16,
    entry: usize,
}

struct State {
    tx: Sender<Request>,
    owner: Option<Hwnd>,
    fonts: RefCell<Vec<Font>>,
    fields: RefCell<Vec<Field>>,
    /// The panel's buttons: "+" and "?".
    buttons: RefCell<Vec<(u16, Request)>>,
    messages: RefCell<Vec<Vec<(String, Status)>>>,
    status: Cell<Status>,
    panel: Cell<Option<Hwnd>>,
    /// The panel's height for the dialog's size, and whether its rows are
    /// more than it shows.
    panel_height: Cell<i32>,
}

impl State {
    /// The request for the control `id` in the panel or the window.
    fn command(&self, id: u16) -> Option<Request> {
        if let Some((_, r)) = self.buttons.borrow().iter().find(|(b, _)| *b == id) {
            return Some(*r);
        }
        Some(match id {
            id::OK => Request::Ok,
            id::CANCEL => Request::Cancel,
            ADDITIONAL => Request::Additional,
            SHOW_STRING => Request::ShowString,
            HELP => Request::Help,
            _ => return None,
        })
    }

    /// F1: the help of the field with the focus, or the command's.
    fn help(&self) {
        let focused = qsa_win32::focused();
        let node = self.fields.borrow().iter().find_map(|f| {
            // An editable combo's own field is a child of it.
            let here = focused == Some(f.hwnd) || focused.and_then(Hwnd::parent) == Some(f.hwnd);
            here.then_some(f.node)
        });
        self.tx.send(node.map_or(Request::Help, Request::NodeHelp));
    }

    fn event(&self, event: Event<'_>) -> Option<Reply> {
        match event {
            Event::Command {
                id,
                code: code::CLICKED | code::ACCELERATOR,
            } => {
                let r = self.command(id)?;
                self.tx.send(r);
                Some(Reply::Handled)
            }
            Event::Help => {
                self.help();
                Some(Reply::Handled)
            }
            _ => None,
        }
    }
}

/// Lays out the rows in the panel, as FLTK's `Rows` does.
struct Rows<'a> {
    form: &'a Form,
    panel: Hwnd,
    dpi: u32,
    y: i32,
    right: i32,
    next_id: u16,
    fields: Vec<Field>,
    buttons: Vec<(u16, Request)>,
    /// Labels of required parameters, to be bold.
    bold: Vec<Hwnd>,
}

impl Rows<'_> {
    fn s(&self, v: i32) -> i32 {
        scale(v, self.dpi)
    }

    fn id(&mut self) -> u16 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn text(&mut self, x: i32, w: i32, text: &str) -> Hwnd {
        let id = self.id();
        let h = controls::status_text(self.panel, id, text);
        h.set_rect(Rect::new(x, self.y + self.s(3), w, self.s(16)));
        h
    }

    fn row(&mut self, n: &ParmNode, entry: usize, depth: i32, labelled: bool, plus: bool) {
        let form = self.form;
        let x0 = self.s(8);
        let indent = self.s(depth * INDENT);
        let rh = self.s(ROW - 5);
        let kids: Vec<&ParmNode> = form
            .children(n.index)
            .filter(|k| k.show != Show::Never)
            .collect();
        if labelled {
            let text = if n.prompt.is_empty() {
                &n.keyword
            } else {
                &n.prompt
            };
            let l = self.text(x0 + indent, self.s(KEY_X - 6) - indent, text);
            if n.required {
                self.bold.push(l);
            }
            if !n.keyword.is_empty() {
                let k = self.text(x0 + self.s(KEY_X), self.s(FIELD_X - KEY_X - 4), &n.keyword);
                // Grey, as FLTK's keyword is.
                k.set_enabled(false);
            }
        }
        // A single value, or a group whose special values stand for all of it.
        let own = kids.is_empty() || !n.special_values.is_empty();
        let fx = x0 + self.s(FIELD_X);
        let mut after = fx;
        if own {
            let list = choices(n);
            let value = form.value(n.index, entry);
            let id = self.id();
            let hwnd = if list.is_empty() {
                let w = self.s(field_w(n, false));
                let e = controls::edit(self.panel, id, false);
                e.set_rect(Rect::new(fx, self.y, w, rh));
                e.set_text(&value);
                after = fx + w;
                e
            } else {
                let w = self.s(field_w(n, true));
                let c = Combo::editable(self.panel, id);
                for v in &list {
                    c.add(v);
                }
                // Sized first: a combo box selects its text when resized,
                // and setting the text leaves it unselected.
                c.hwnd().set_rect(Rect::new(fx, self.y, w, self.s(200)));
                c.set_text(&value);
                after = fx + w;
                c.hwnd()
            };
            self.fields.push(Field {
                hwnd,
                node: n.index,
                entry,
            });
        }
        if plus {
            let id = self.id();
            let b = controls::button(self.panel, id, "+", false);
            b.set_rect(Rect::new(after + self.s(4), self.y, self.s(22), rh));
            self.buttons.push((id, Request::Add(n.index)));
        }
        let id = self.id();
        let q = controls::button(self.panel, id, "?", false);
        q.set_rect(Rect::new(self.right - self.s(22), self.y, self.s(22), rh));
        self.buttons.push((id, Request::NodeHelp(n.index)));
        self.y += self.s(ROW);
        for k in kids {
            self.row(k, entry, depth + 1, true, false);
        }
    }
}

/// The window's handler.
struct Top {
    st: Rc<State>,
}

impl Handler for Top {
    fn event(&self, w: Hwnd, event: Event<'_>) -> Reply {
        let st = &self.st;
        match event {
            Event::Close => {
                st.tx.send(Request::Cancel);
                Reply::Handled
            }
            Event::Command {
                id: ADDITIONAL,
                code: code::ACCELERATOR,
            } if !w.item(ADDITIONAL).enabled() => Reply::Handled,
            Event::ListCell {
                id: MESSAGES,
                row,
                column,
                cell,
            } => {
                if let Some(c) = st.messages.borrow().get(row).and_then(|r| r.get(column)) {
                    cell.text.clone_from(&c.0);
                }
                Reply::Handled
            }
            Event::ListCellColour {
                id: MESSAGES,
                row,
                column,
                colour,
            } => {
                if let Some(c) = st.messages.borrow().get(row).and_then(|r| r.get(column))
                    && c.1 != Status::Neutral
                {
                    let (r, g, b) = c.1.color().to_rgb();
                    *colour = Some(qsa_win32::metrics::chosen(Colour::rgb(r, g, b)));
                }
                Reply::Handled
            }
            Event::ListActivate { id: MESSAGES, .. } => {
                st.tx.send(Request::Details);
                Reply::Handled
            }
            Event::StaticColour { id: STATUS, colour } if st.status.get() != Status::Neutral => {
                let (r, g, b) = st.status.get().color().to_rgb();
                *colour = Some(Colour::rgb(r, g, b));
                Reply::Handled
            }
            other => st.event(other).unwrap_or(Reply::Default),
        }
    }
}

/// The panel's handler: its controls' commands and F1.
struct PanelHandler {
    st: Rc<State>,
}

impl Handler for PanelHandler {
    fn event(&self, _w: Hwnd, event: Event<'_>) -> Reply {
        self.st.event(event).unwrap_or(Reply::Default)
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
}

impl View for NativeView {
    fn owner(&self) -> &dyn Owner {
        &self.owner
    }

    fn shown(&self) -> bool {
        self.hwnd().exists() && self.hwnd().visible()
    }

    fn show(&self) {
        if let Some(o) = self.st.owner {
            o.set_enabled(false);
        }
        self.hwnd().set_visible(true);
        self.hwnd().bring_to_front();
    }

    fn hide(&self) {
        // The owner on again before this goes, so it is the one that
        // takes the focus back.
        if let Some(o) = self.st.owner {
            o.set_enabled(true);
        }
        self.hwnd().set_visible(false);
    }

    fn position(&self) -> (i32, i32) {
        let r = self.hwnd().screen_rect();
        (r.x, r.y)
    }

    fn values(&self) -> Vec<(u16, usize, String)> {
        self.st
            .fields
            .borrow()
            .iter()
            .map(|f| (f.node, f.entry, f.hwnd.text()))
            .collect()
    }

    fn string(&self) -> String {
        self.hwnd().item(STRING).text()
    }

    fn set_string(&self, text: &str) {
        self.hwnd().item(STRING).set_text(text);
    }

    fn set_messages(&self, rows: Vec<Vec<LCell>>) {
        let r: Vec<Vec<(String, Status)>> = rows
            .into_iter()
            .map(|cells| cells.into_iter().map(|c| (c.text, c.status)).collect())
            .collect();
        let n = r.len();
        *self.st.messages.borrow_mut() = r;
        let list = ListView::of(self.hwnd().item(MESSAGES));
        list.set_row_count(n);
        list.redraw_visible();
    }

    fn selected_message(&self) -> Option<usize> {
        ListView::of(self.hwnd().item(MESSAGES)).selected()
    }

    fn set_status(&self, text: &str, status: Status) {
        self.st.status.set(status);
        self.hwnd().item(STATUS).set_text(text);
    }

    fn view(&self) -> qsa_ui::goldens::View {
        qsa_ui::native::window_view(self.hwnd())
    }
}

impl Drop for NativeView {
    fn drop(&mut self) {
        if self.shown() {
            self.hide();
        }
        self.hwnd().destroy();
    }
}

/// The tallest the dialog may be: the main monitor's work area, in pixels.
fn screen_height() -> i32 {
    qsa_win32::runtime::work_area().height
}

/// Makes the dialog for `form` over `parent`, at `at` on the screen
/// (centred when `None`), with the additional parameters shown when
/// `additional`; not shown. Its controls send `tx` their requests.
pub fn build(
    form: &Form,
    additional: bool,
    tx: Sender<Request>,
    at: Option<(i32, i32)>,
    parent: Option<&dyn Owner>,
) -> Box<dyn View> {
    let owner = qsa_ui::native::owner(parent);
    let st = Rc::new(State {
        tx,
        owner,
        fonts: RefCell::new(Vec::new()),
        fields: RefCell::new(Vec::new()),
        buttons: RefCell::new(Vec::new()),
        messages: RefCell::new(Vec::new()),
        status: Cell::new(Status::Neutral),
        panel: Cell::new(None),
        panel_height: Cell::new(0),
    });
    let dpi = qsa_win32::metrics::system_dpi();
    let s = |v: i32| scale(v, dpi);
    let (bh, fh) = (s(23), s(21));
    let footer = s(8) + fh + s(6) + s(MESSAGES_H) + s(8) + bh + s(6) + bh + s(M);
    let want = rows_needed(form, additional).max(1) * s(ROW) + s(12);
    let panel_h = want.min((screen_height() - s(120) - footer - s(M)).max(3 * s(ROW)));
    st.panel_height.set(panel_h);
    let client_h = s(M) + panel_h + footer;
    let hwnd = Window::create(
        WindowOptions {
            title: &title(&form.def),
            size: Some((s(W), client_h)),
            menu: None,
            owner,
            dialog_keys: true,
        },
        Rc::new(Top { st: st.clone() }),
    )
    .expect("the Prompt window can be made");
    // The size given is the client area's: the frame goes round it.
    let frame = hwnd.screen_rect();
    let client = hwnd.client_rect();
    let (fw, fh_) = (
        frame.width - client.width + s(W),
        frame.height - client.height + client_h,
    );
    hwnd.set_rect(Rect::new(frame.x, frame.y, fw, fh_));

    let panel = Window::white_panel(hwnd, PANEL, Rc::new(PanelHandler { st: st.clone() }))
        .expect("the Prompt panel can be made");
    st.panel.set(Some(panel));
    let width = s(W) - 2 * s(M);
    panel.set_rect(Rect::new(s(M), s(M), width, panel_h));
    // The rows come to `want` high: the scroll bar, if any, is there
    // before they are laid out, so that they leave room for it.
    panel.set_scroll_height(if want > panel_h { want } else { 0 });
    let mut rows = Rows {
        form,
        panel,
        dpi,
        y: s(6),
        right: panel.client_rect().width - s(2),
        next_id: FIRST_ROW_ID,
        fields: Vec::new(),
        buttons: Vec::new(),
        bold: Vec::new(),
    };
    let mut header = None;
    for p in form.parameters().filter(|p| shown(p, additional)) {
        if p.show == Show::Additional && header.is_none() {
            header = Some(rows.text(s(8), s(300), "Additional Parameters"));
            rows.y += s(ROW);
        }
        let n = form.entries(p.index);
        for e in 0..n {
            let plus = e + 1 == n && form.can_add(p.index);
            rows.row(p, e, 0, e == 0, plus);
        }
    }
    let (fields, buttons, bold) = (rows.fields, rows.buttons, rows.bold);
    *st.fields.borrow_mut() = fields;
    *st.buttons.borrow_mut() = buttons;

    let mut y = s(M) + panel_h + s(8);
    let label = controls::status_text(hwnd, STRING_LABEL, "Command string:");
    label.set_rect(Rect::new(s(M), y + s(3), s(110), s(16)));
    let string = controls::read_only_edit(hwnd, STRING);
    string.set_rect(Rect::new(s(M) + s(110), y, width - s(110), fh));
    y += fh + s(6);
    let list = ListView::create(hwnd, MESSAGES);
    list.set_columns(
        &COLUMNS
            .iter()
            .map(|(t, px)| Column::new(t, s(*px), Align::Left))
            .collect::<Vec<_>>(),
    );
    list.hwnd()
        .set_rect(Rect::new(s(M), y, width, s(MESSAGES_H)));
    y += s(MESSAGES_H) + s(8);
    let bw = s(75);
    let more = controls::button(
        hwnd,
        ADDITIONAL,
        if additional {
            "Hide A&dditional (F10)"
        } else {
            "A&dditional Parameters (F10)"
        },
        false,
    );
    more.set_rect(Rect::new(s(M), y, s(170), bh));
    more.set_enabled(has_additional(form));
    let show = controls::button(hwnd, SHOW_STRING, "Show Command &String", false);
    show.set_rect(Rect::new(s(M) + s(176), y, s(150), bh));
    let mut x = s(W) - s(M) - 3 * bw - s(12);
    for (id, text, default) in [
        (id::OK, "OK", true),
        (id::CANCEL, "Cancel", false),
        (HELP, "&Help", false),
    ] {
        let b = controls::button(hwnd, id, text, default);
        b.set_rect(Rect::new(x, y, bw, bh));
        x += bw + s(6);
    }
    y += bh + s(6);
    let status = controls::status_text(hwnd, STATUS, "");
    status.set_rect(Rect::new(s(M), y + s(4), width, s(16)));

    let font = Font::message(dpi);
    hwnd.set_font_all(&font);
    let bold_font = Font::bold(dpi);
    for l in bold.iter().chain(header.iter()) {
        l.set_font(&bold_font);
    }
    let mono = Font::with_face(dpi, MONO_FACE);
    string.set_font(&mono);
    *st.fonts.borrow_mut() = vec![font, bold_font, mono];
    qsa_win32::set_accelerators(hwnd, Accelerators::new(&[(Key::Function(10), ADDITIONAL)]));
    match at {
        Some((x, y)) => {
            let r = hwnd.screen_rect();
            hwnd.set_rect(Rect::new(x, y, r.width, r.height));
        }
        None => qsa_ui::native::centre(hwnd, parent),
    }
    if let Some(f) = st.fields.borrow().first() {
        f.hwnd.focus();
    }
    Box::new(NativeView {
        st,
        owner: Native(hwnd),
    })
}
