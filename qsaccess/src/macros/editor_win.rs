// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The Macro editor on Windows: a window of the common controls with the
//! FLTK window's parts, behind the same [`View`], and the Step dialog as a
//! dialog of them. Save is the default button; Escape is Close.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use qsa_config::keymap::FUNCTIONS;
use qsa_config::qsm::Step;
use qsa_config::settings::ScreenSize;
use qsa_ui::Owner;
use qsa_ui::chan::Sender;
use qsa_ui::listtable::Cell as LCell;
use qsa_ui::native::Native;
use qsa_ui::statusbar::Status;
use qsa_ui::{Glyph, MessageBox};
use qsa_win32::controls::{self, Combo};
use qsa_win32::metrics::scale;
use qsa_win32::units::{MARGIN, TEXT_HEIGHT};
use qsa_win32::{
    Align, Colour, Column, DialogTemplate, Event, Font, Handler, Hwnd, ListView, Rect, Reply,
    Window, WindowOptions, code, id,
};

use super::editor::{
    Fields, H, HIDDEN_KINDS, KEY_KINDS, KINDS, POSITION_KINDS, Req, TEXT_KINDS, TIME_KINDS, View, W,
};

const NAME: u16 = 100;
const DESCRIPTION: u16 = 101;
const SIZE: u16 = 102;
const LIST: u16 = 103;
const ADD: u16 = 104;
const EDIT: u16 = 105;
const REMOVE: u16 = 106;
const UP: u16 = 107;
const DOWN: u16 = 108;
const STATUS: u16 = 109;
const SAVE_AS: u16 = 110;
const SAVE: u16 = id::OK;
const CLOSE: u16 = id::CANCEL;

/// The buttons for one step: on only while a step is selected.
const ONE: [u16; 4] = [EDIT, REMOVE, UP, DOWN];

struct State {
    tx: Sender<Req>,
    font: RefCell<Option<Font>>,
    rows: RefCell<Vec<Vec<String>>>,
    labels: RefCell<Vec<Hwnd>>,
    status: Cell<Status>,
}

impl State {
    fn create(&self, w: Hwnd, name: &str, description: &str, wide: bool) {
        let labels = ["&Name:", "&Description:", "Screen si&ze:"]
            .map(|t| controls::label(w, t))
            .to_vec();
        *self.labels.borrow_mut() = labels;
        controls::edit(w, NAME, false);
        controls::edit(w, DESCRIPTION, false);
        let size = Combo::drop_list(w, SIZE);
        size.add("24 x 80");
        size.add("27 x 132");
        size.select(Some(usize::from(wide)));
        w.item(NAME).set_text(name);
        w.item(DESCRIPTION).set_text(description);
        let list = ListView::create(w, LIST);
        let dpi = w.dpi();
        list.set_columns(&[
            Column::new("#", scale(34, dpi), Align::Left),
            Column::new("Step", scale(380, dpi), Align::Left),
        ]);
        for (id, text) in [
            (ADD, "&Add..."),
            (EDIT, "&Edit..."),
            (REMOVE, "Re&move"),
            (UP, "Move &Up"),
            (DOWN, "Move Do&wn"),
            (SAVE_AS, "Save &As..."),
            (CLOSE, "Close"),
        ] {
            controls::button(w, id, text, false);
        }
        controls::button(w, SAVE, "&Save", true);
        controls::status_text(w, STATUS, "");
        let font = Font::message(dpi);
        w.set_font_all(&font);
        *self.font.borrow_mut() = Some(font);
    }

    fn layout(&self, w: Hwnd, width: i32, height: i32) {
        let s = |v: i32| scale(v, w.dpi());
        let (m, fh, bw, bh) = (s(10), s(21), s(85), s(23));
        let lw = s(86);
        let labels = self.labels.borrow();
        for (i, (l, id)) in labels.iter().zip([NAME, DESCRIPTION, SIZE]).enumerate() {
            let y = m + i as i32 * (fh + s(6));
            l.set_rect(Rect::new(m, y + s(3), lw, s(16)));
            let fw = if id == SIZE {
                s(110)
            } else {
                width - 2 * m - lw
            };
            let h = if id == SIZE { s(120) } else { fh };
            w.item(id).set_rect(Rect::new(m + lw, y, fw, h));
        }
        let top = m + 3 * (fh + s(6)) + s(4);
        let listw = width - 3 * m - bw;
        let by = height - m - bh;
        let listh = (by - s(8) - top).max(s(40));
        w.item(LIST).set_rect(Rect::new(m, top, listw, listh));
        let list = ListView::of(w.item(LIST));
        let first = list.column_width(0);
        list.set_column_width(1, (listw - first - s(24)).max(s(60)));
        let bx = m + listw + m;
        let mut y = top;
        for (id, gap) in [(ADD, 6), (EDIT, 6), (REMOVE, 18), (UP, 6), (DOWN, 6)] {
            w.item(id).set_rect(Rect::new(bx, y, bw, bh));
            y += bh + s(gap);
        }
        w.item(STATUS).set_rect(Rect::new(
            m,
            by + s(4),
            (width - 4 * m - 3 * bw).max(s(40)),
            s(16),
        ));
        w.item(SAVE)
            .set_rect(Rect::new(width - 3 * bw - 2 * s(6) - m, by, bw, bh));
        w.item(SAVE_AS)
            .set_rect(Rect::new(width - 2 * bw - s(6) - m, by, bw, bh));
        w.item(CLOSE)
            .set_rect(Rect::new(width - bw - m, by, bw, bh));
    }
}

fn set_one_enabled(w: Hwnd, on: bool) {
    for id in ONE {
        w.item(id).set_enabled(on);
    }
}

struct Handle {
    st: Rc<State>,
    name: String,
    description: String,
    wide: bool,
}

impl Handler for Handle {
    fn event(&self, w: Hwnd, event: Event<'_>) -> Reply {
        let st = &self.st;
        let send = |r: Req| st.tx.send(r);
        match event {
            Event::Create => {
                st.create(w, &self.name, &self.description, self.wide);
                Reply::Default
            }
            Event::Size { width, height, .. } => {
                st.layout(w, width, height);
                Reply::Handled
            }
            Event::MinSize(size) => {
                *size = (scale(460, w.dpi()), scale(320, w.dpi()));
                Reply::Handled
            }
            Event::Command {
                id,
                code: code::CLICKED,
            } => {
                let r = match id {
                    ADD => Req::Add,
                    EDIT => Req::Edit,
                    REMOVE => Req::Remove,
                    UP => Req::Up,
                    DOWN => Req::Down,
                    SAVE => Req::Save,
                    SAVE_AS => Req::SaveAs,
                    CLOSE => Req::Close,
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
                    cell.text.clone_from(c);
                }
                Reply::Handled
            }
            Event::ListSelection { id: LIST } => {
                set_one_enabled(w, ListView::of(w.item(LIST)).selected().is_some());
                Reply::Handled
            }
            Event::ListActivate { id: LIST, .. } => {
                send(Req::Edit);
                Reply::Handled
            }
            Event::StaticColour { id: STATUS, colour } if st.status.get() != Status::Neutral => {
                let (r, g, b) = st.status.get().color().to_rgb();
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

    fn show(&self, parent: Option<&dyn Owner>) {
        qsa_ui::native::centre(self.hwnd(), parent);
        self.hwnd().set_visible(true);
        self.hwnd().bring_to_front();
    }

    fn hide(&self) {
        self.hwnd().set_visible(false);
    }

    fn set_title(&self, text: &str) {
        self.hwnd().set_text(text);
    }

    fn name(&self) -> String {
        self.hwnd().item(NAME).text()
    }

    fn set_name(&self, text: &str) {
        self.hwnd().item(NAME).set_text(text);
    }

    fn description(&self) -> String {
        self.hwnd().item(DESCRIPTION).text()
    }

    fn wide(&self) -> bool {
        Combo::of(self.hwnd().item(SIZE)).selected() == Some(1)
    }

    fn set_rows(&self, rows: Vec<Vec<LCell>>) {
        let r: Vec<Vec<String>> = rows
            .into_iter()
            .map(|cells| cells.into_iter().map(|c| c.text).collect())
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
        if let Some(r) = row {
            self.list().ensure_visible(r);
        }
        set_one_enabled(self.hwnd(), row.is_some());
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
        self.hwnd().destroy();
    }
}

/// Makes the editor titled `title` with `m`'s name, description and size,
/// not shown; its controls send `tx` their requests.
pub fn build(title: &str, m: &qsa_config::qsm::MacroFile, tx: Sender<Req>) -> Box<dyn View> {
    let st = Rc::new(State {
        tx,
        font: RefCell::new(None),
        rows: RefCell::new(Vec::new()),
        labels: RefCell::new(Vec::new()),
        status: Cell::new(Status::Neutral),
    });
    let dpi = qsa_win32::metrics::system_dpi();
    let hwnd = Window::create(
        WindowOptions {
            title,
            size: Some((scale(W, dpi), scale(H, dpi))),
            menu: None,
            owner: None,
            dialog_keys: true,
        },
        Rc::new(Handle {
            st: st.clone(),
            name: m.info.name.clone(),
            description: m.info.description.clone(),
            wide: m.info.screen_size == ScreenSize::S27x132,
        }),
    )
    .expect("the Macro editor window can be made");
    let r = hwnd.client_rect();
    st.layout(hwnd, r.width, r.height);
    Box::new(NativeView {
        st,
        owner: Native(hwnd),
    })
}

const KIND: u16 = 200;
const TEXT: u16 = 201;
const KEY: u16 = 202;
const ROW: u16 = 203;
const COL: u16 = 204;
const PICK: u16 = 205;
const MS: u16 = 206;
const HIDDEN: u16 = 207;

fn step_template(title: &str) -> DialogTemplate {
    // FLTK's 430 by 270 pixels, its rows 29 pixels apart.
    let (w, h) = (246, 144);
    let lw = 59;
    let x = MARGIN + lw;
    let fw = w - 2 * MARGIN - lw;
    let row = |i: i16| MARGIN + i * 16;
    let label = |i: i16| row(i) + 2;
    DialogTemplate::new(title, w, h)
        .label(MARGIN, label(0), lw, TEXT_HEIGHT, "&Step:")
        .combo(KIND, x, row(0), fw, 100)
        .label(MARGIN, label(1), lw, TEXT_HEIGHT, "&Text or label:")
        .edit(TEXT, x, row(1), fw, 12)
        .label(MARGIN, label(2), lw, TEXT_HEIGHT, "&Key:")
        .combo(KEY, x, row(2), fw, 120)
        .label(MARGIN, label(3), lw, TEXT_HEIGHT, "&Row, column:")
        .number(ROW, x, row(3), 28, 12)
        .number(COL, x + 32, row(3), 28, 12)
        .button(
            PICK,
            x + 66,
            row(3) - 1,
            fw - 66,
            14,
            "&Pick from Screen...",
        )
        .label(MARGIN, label(4), lw, TEXT_HEIGHT, "Ti&me (ms):")
        .number(MS, x, row(4), 50, 12)
        .check_box(HIDDEN, x, row(5) + 1, fw, 10, "&Hide what is typed")
        .ok_cancel()
}

/// The Step dialog's handler: `fields` when it opens, and when it is left
/// for Pick from Screen.
struct StepDialog {
    title: String,
    fields: RefCell<Fields>,
    extra: qsa_config::doc::Extra,
    size: ScreenSize,
    step: RefCell<Option<Step>>,
}

impl StepDialog {
    fn read(&self, d: Hwnd) -> Fields {
        Fields {
            kind: Combo::of(d.item(KIND)).selected().unwrap_or(0),
            text: d.item(TEXT).text(),
            key: Combo::of(d.item(KEY)).selected().unwrap_or(0),
            row: d.item(ROW).text(),
            col: d.item(COL).text(),
            ms: d.item(MS).text(),
            hidden: controls::checked(d.item(HIDDEN)),
        }
    }

    fn show_kind(d: Hwnd) {
        let k = Combo::of(d.item(KIND)).selected().unwrap_or(0);
        for (ids, kinds) in [
            (&[TEXT][..], TEXT_KINDS),
            (&[KEY][..], KEY_KINDS),
            (&[ROW, COL, PICK][..], POSITION_KINDS),
            (&[MS][..], TIME_KINDS),
            (&[HIDDEN][..], HIDDEN_KINDS),
        ] {
            for id in ids {
                d.item(*id).set_enabled(kinds.contains(&k));
            }
        }
    }
}

impl Handler for StepDialog {
    fn event(&self, d: Hwnd, event: Event<'_>) -> Reply {
        match event {
            Event::InitDialog => {
                let f = self.fields.borrow();
                let kind = Combo::of(d.item(KIND));
                for k in KINDS {
                    kind.add(k);
                }
                kind.select(Some(f.kind));
                let key = Combo::of(d.item(KEY));
                for (_, label) in FUNCTIONS {
                    key.add(label);
                }
                key.select(Some(f.key));
                d.item(TEXT).set_text(&f.text);
                d.item(ROW).set_text(&f.row);
                d.item(COL).set_text(&f.col);
                d.item(MS).set_text(&f.ms);
                controls::set_checked(d.item(HIDDEN), f.hidden);
                Self::show_kind(d);
                Reply::Default
            }
            Event::Command {
                id: KIND,
                code: code::COMBO_SELECTION,
            } => {
                Self::show_kind(d);
                Reply::Handled
            }
            Event::Command {
                id: PICK,
                code: code::CLICKED,
            } => {
                *self.fields.borrow_mut() = self.read(d);
                d.end_dialog(PICK);
                Reply::Handled
            }
            Event::Command {
                id: id::OK,
                code: code::CLICKED,
            } => {
                match self.read(d).checked(&self.extra, self.size) {
                    Ok(s) => {
                        *self.step.borrow_mut() = Some(s);
                        d.end_dialog(id::OK);
                    }
                    Err(e) => {
                        MessageBox::new(&self.title, &e)
                            .glyph(Glyph::Cross)
                            .run(Some(&Native(d)));
                    }
                }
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

fn step_dialog(title: &str, fields: Fields, step: &Step, size: ScreenSize) -> Rc<StepDialog> {
    Rc::new(StepDialog {
        title: title.to_owned(),
        fields: RefCell::new(fields),
        extra: step.extra.clone(),
        size,
        step: RefCell::new(None),
    })
}

/// Runs the Step dialog over `parent`. `Some` with the step on OK. Pick
/// from Screen leaves it for the session's screen and opens it again with
/// the position picked.
pub fn edit_step(parent: &dyn Owner, title: &str, step: &Step, size: ScreenSize) -> Option<Step> {
    let t = step_template(title);
    let mut fields = Fields::of(step);
    loop {
        let d = step_dialog(title, fields, step, size);
        if qsa_ui::native::modal(&t, Some(parent), d.clone()) != PICK {
            return d.step.borrow_mut().take();
        }
        fields = d.fields.borrow().clone();
        if let Some((r, c, word)) = crate::session::pick_position(Some(parent)) {
            fields.picked(r, c, &word);
        }
    }
}

/// The Step dialog for `step` titled `title`, as a screenshot view.
pub fn step_view(title: &str, step: &Step) -> qsa_ui::goldens::View {
    let t = step_template(title);
    let d = step_dialog(title, Fields::of(step), step, ScreenSize::S24x80);
    qsa_ui::goldens::View::image(move || qsa_ui::native::capture_modal(&t, d))
}
