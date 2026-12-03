// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Run SQL on Windows: a window of the common controls with the FLTK
//! window's menus, options row, script editor, result tabs and status bar,
//! behind the same [`View`], and History as a dialog of them. Run is the
//! default button; Enter in the schema sets it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use qsa_ui::Owner;
use qsa_ui::chan::Sender;
use qsa_ui::listtable::Cell as LCell;
use qsa_ui::native::Native;
use qsa_ui::statusbar::Status;
use qsa_win32::controls::{self, Combo, Tabs};
use qsa_win32::metrics::scale;
use qsa_win32::units::{BUTTON_HEIGHT, BUTTON_WIDTH, GAP, MARGIN};
use qsa_win32::{
    Accelerators, Align, Colour, Column, DialogTemplate, Event, Font, Handler, Hwnd, Key, ListView,
    Menu, MenuItem, Rect, Reply, StatusBar, Window, WindowOptions, code, id,
};

use super::{Act, Buttons, COMMIT_LEVELS, H, MESSAGE_COLUMNS, NAMINGS, ResultColumn, View, W};

const RUN: u16 = id::OK;
const RUN_ALL: u16 = 100;
const CANCEL: u16 = 101;
const SCHEMA: u16 = 102;
const NAMING: u16 = 103;
const LEVEL: u16 = 104;
const COMMIT: u16 = 105;
const ROLLBACK: u16 = 106;
const EDITOR: u16 = 107;
const TABS: u16 = 108;
const MESSAGES: u16 = 109;
const STATUS: u16 = 110;
/// A result's controls: its list, Fetch More, Fetch All and its line,
/// from here, ten ids each.
const RESULTS: u16 = 1000;
/// Menu commands.
const NEW: u16 = 200;
const OPEN: u16 = 201;
const SAVE: u16 = 202;
const SAVE_AS: u16 = 203;
const CLOSE: u16 = 204;
const COPY_CELL: u16 = 205;
const COPY_ROW: u16 = 206;
const RUN_STATEMENT: u16 = 207;
const RUN_SELECTED: u16 = 208;
const RUN_ALL_MENU: u16 = 209;
const STOP_ON_ERROR: u16 = 210;
const CANCEL_MENU: u16 = 211;
const HISTORY: u16 = 212;
const FETCH_MORE: u16 = 213;
const FETCH_ALL: u16 = 214;
const EXPORT: u16 = 215;
const CLEAR: u16 = 216;
const BIT_DATA: u16 = 217;
/// File > Recent Scripts, from here.
const RECENT: u16 = 300;

/// The face of the script, as Run Command's.
const MONO_FACE: &str = "Cascadia Mono";

/// The ids of result `r`'s list, Fetch More, Fetch All and line.
fn result_ids(r: usize) -> (u16, u16, u16, u16) {
    let base = RESULTS + 10 * r as u16;
    (base, base + 1, base + 2, base + 3)
}

/// The result an id belongs to, and which of its controls it is.
fn result_of(id: u16) -> Option<(usize, u16)> {
    (id >= RESULTS).then(|| (usize::from((id - RESULTS) / 10), (id - RESULTS) % 10))
}

/// A row as a list shows it: each cell's text and status.
type Row = Vec<(String, Status)>;

fn rows_of(cells: Vec<Vec<LCell>>) -> Vec<Row> {
    cells
        .into_iter()
        .map(|r| r.into_iter().map(|c| (c.text, c.status)).collect())
        .collect()
}

/// What the menu shows that changes: the recent scripts, Stop at First
/// Error and the CCSID 65535 item.
#[derive(Default)]
struct MenuState {
    recent: Vec<String>,
    stop_on_error: bool,
    bit_data: bool,
    ccsid: u16,
}

fn menu(m: &MenuState) -> Menu {
    let mut file = vec![
        MenuItem::command(NEW, "&New\tCtrl+N"),
        MenuItem::command(OPEN, "&Open...\tCtrl+O"),
        MenuItem::command(SAVE, "&Save\tCtrl+S"),
        MenuItem::command(SAVE_AS, "Save &As..."),
        MenuItem::Separator,
    ];
    if !m.recent.is_empty() {
        let items = m
            .recent
            .iter()
            .enumerate()
            .map(|(n, p)| {
                MenuItem::command(
                    RECENT + n as u16,
                    &format!("&{} {}", n + 1, p.replace('&', "&&")),
                )
            })
            .collect();
        file.push(MenuItem::submenu("Recent &Scripts", items));
        file.push(MenuItem::Separator);
    }
    file.push(MenuItem::command(CLOSE, "&Close\tAlt+F4"));
    let bits = if m.ccsid == 0 {
        "Show CCSID 65535 Data as &Text".to_owned()
    } else {
        format!("Show CCSID 65535 Data as &Text (CCSID {})", m.ccsid)
    };
    let bar = Menu::bar(&[
        MenuItem::submenu("&File", file),
        MenuItem::submenu(
            "&Edit",
            vec![
                MenuItem::command(COPY_CELL, "Copy &Cell\tCtrl+Shift+C"),
                MenuItem::command(COPY_ROW, "Copy &Row\tCtrl+Shift+R"),
            ],
        ),
        MenuItem::submenu(
            "&Run",
            vec![
                MenuItem::command(RUN_STATEMENT, "Run &Statement\tCtrl+Enter"),
                MenuItem::command(RUN_SELECTED, "Run S&elected\tCtrl+Shift+Enter"),
                MenuItem::command(RUN_ALL_MENU, "Run &All\tF5"),
                MenuItem::Separator,
                MenuItem::command(STOP_ON_ERROR, "Stop at &First Error"),
                MenuItem::Separator,
                MenuItem::command(CANCEL_MENU, "&Cancel"),
                MenuItem::Separator,
                MenuItem::command(HISTORY, "&History...\tCtrl+H"),
            ],
        ),
        MenuItem::submenu(
            "Re&sults",
            vec![
                MenuItem::command(FETCH_MORE, "Fetch &More"),
                MenuItem::command(FETCH_ALL, "Fetch &All"),
                MenuItem::Separator,
                MenuItem::command(EXPORT, "&Export...\tCtrl+E"),
                MenuItem::Separator,
                MenuItem::command(CLEAR, "&Clear Results"),
            ],
        ),
        MenuItem::submenu("&Options", vec![MenuItem::command(BIT_DATA, &bits)]),
    ]);
    bar.set_checked(STOP_ON_ERROR, m.stop_on_error);
    bar.set_checked(BIT_DATA, m.bit_data);
    bar
}

/// A menu command's action.
fn menu_act(id: u16) -> Option<Act> {
    Some(match id {
        NEW => Act::New,
        OPEN => Act::Open,
        SAVE => Act::Save,
        SAVE_AS => Act::SaveAs,
        CLOSE => Act::Close,
        COPY_CELL => Act::CopyCell,
        COPY_ROW => Act::CopyRow,
        RUN_STATEMENT => Act::RunStatement,
        RUN_SELECTED => Act::RunSelected,
        RUN_ALL_MENU | RUN_ALL => Act::RunAll,
        STOP_ON_ERROR => Act::StopOnError,
        CANCEL_MENU | CANCEL => Act::Cancel,
        HISTORY => Act::History,
        FETCH_MORE => Act::FetchMore,
        FETCH_ALL => Act::FetchAll,
        EXPORT => Act::Export,
        CLEAR => Act::Clear,
        BIT_DATA => Act::BitData,
        COMMIT => Act::Commit,
        ROLLBACK => Act::Rollback,
        id if (RECENT..RECENT + 20).contains(&id) => Act::Recent(usize::from(id - RECENT)),
        _ => return None,
    })
}

/// A result's page: its rows, the column last clicked and whether it is
/// complete.
#[derive(Default)]
struct Result {
    rows: Vec<Row>,
    column: usize,
}

struct State {
    tx: Sender<Act>,
    fonts: RefCell<Vec<Font>>,
    labels: RefCell<Vec<Hwnd>>,
    status: Cell<Option<StatusBar>>,
    messages: RefCell<Vec<Row>>,
    results: RefCell<Vec<Result>>,
    menu: RefCell<MenuState>,
    message: RefCell<String>,
}

impl State {
    fn create(&self, w: Hwnd) {
        let dpi = w.dpi();
        controls::button(w, RUN, "&Run", true);
        controls::button(w, RUN_ALL, "Run A&ll", false);
        controls::button(w, CANCEL, "Ca&ncel", false);
        let mut labels = Vec::new();
        labels.push(controls::label(w, "Sc&hema:"));
        Combo::editable(w, SCHEMA);
        labels.push(controls::label(w, "Na&ming:"));
        let naming = Combo::drop_list(w, NAMING);
        for (t, _) in NAMINGS {
            naming.add(t);
        }
        naming.select(Some(0));
        labels.push(controls::label(w, "Commit le&vel:"));
        let level = Combo::drop_list(w, LEVEL);
        for (t, _) in COMMIT_LEVELS {
            level.add(t);
        }
        level.select(Some(0));
        *self.labels.borrow_mut() = labels;
        controls::button(w, COMMIT, "C&ommit", false);
        controls::button(w, ROLLBACK, "Roll&back", false);
        controls::multiline_edit(w, EDITOR, 1_000_000);
        let tabs = Tabs::create(w, TABS);
        tabs.add("Messages");
        tabs.select(0);
        let messages = ListView::create(w, MESSAGES);
        messages.set_columns(
            &MESSAGE_COLUMNS
                .iter()
                .map(|(t, px)| Column::new(t, scale(*px, dpi), Align::Left))
                .collect::<Vec<_>>(),
        );
        let status = StatusBar::create(w, STATUS);
        self.status.set(Some(status));
        tabs.send_to_back();
        let font = Font::message(dpi);
        w.set_font_all(&font);
        let mono = Font::with_face(dpi, MONO_FACE);
        w.item(EDITOR).set_font(&mono);
        *self.fonts.borrow_mut() = vec![font, mono];
        qsa_win32::set_accelerators(
            w,
            Accelerators::new(&[
                (Key::Ctrl('n'), NEW),
                (Key::Ctrl('o'), OPEN),
                (Key::Ctrl('s'), SAVE),
                (Key::Ctrl('h'), HISTORY),
                (Key::Ctrl('e'), EXPORT),
                (Key::CtrlShift('c'), COPY_CELL),
                (Key::CtrlShift('r'), COPY_ROW),
                (Key::CtrlEnter, RUN_STATEMENT),
                (Key::CtrlShiftEnter, RUN_SELECTED),
                (Key::Function(5), RUN_ALL_MENU),
            ]),
        );
    }

    fn layout(&self, w: Hwnd, width: i32, height: i32) {
        let s = |v: i32| scale(v, w.dpi());
        let (m, bw, bh) = (s(8), s(75), s(23));
        let Some(status) = self.status.get() else {
            return;
        };
        status.place();
        let sh = status.height();
        let first = status.text(1).is_empty() && status.text(2).is_empty();
        status.set_parts(&[
            (width - s(380)).max(s(100)),
            (width - s(270)).max(s(210)),
            -1,
        ]);
        // The place is set once the parts are there, at the first layout:
        // FLTK's bar starts with it.
        if first {
            status.set_text(1, "Ln 1, Col 1");
        }
        let oy = m;
        for (i, id) in [RUN, RUN_ALL, CANCEL].into_iter().enumerate() {
            w.item(id)
                .set_rect(Rect::new(m + i as i32 * (bw + s(4)), oy - s(1), bw, bh));
        }
        let mut x = m + 3 * bw + s(26);
        let labels = self.labels.borrow();
        for ((label, lw), (id, cw)) in
            labels
                .iter()
                .zip([50, 50, 80])
                .zip([(SCHEMA, 120), (NAMING, 74), (LEVEL, 120)])
        {
            label.set_rect(Rect::new(x, oy + s(3), s(lw), s(16)));
            x += s(lw);
            w.item(id).set_rect(Rect::new(x, oy, s(cw), s(300)));
            x += s(cw) + s(10);
        }
        x -= s(2);
        w.item(COMMIT).set_rect(Rect::new(x, oy - s(1), bw, bh));
        w.item(ROLLBACK)
            .set_rect(Rect::new(x + bw + s(4), oy - s(1), bw, bh));
        let ey = oy + bh + s(6);
        let eh = s(190);
        w.item(EDITOR).set_rect(Rect::new(m, ey, width - 2 * m, eh));
        fit_scroll_bar(w.item(EDITOR));
        let ty = ey + eh + s(8);
        let area = Rect::new(m, ty, width - 2 * m, (height - ty - sh - s(4)).max(s(80)));
        let tabs = Tabs::of(w.item(TABS));
        tabs.hwnd().set_rect(area);
        // A page's controls are inset in it as FLTK's tabs inset them: ten
        // pixels inside the page's one-pixel frame.
        let inner = tabs.page_rect(area);
        let pad = s(11);
        let page = Rect::new(
            area.x + pad,
            inner.y + s(8),
            (area.width - 2 * pad).max(s(40)),
            (area.y + area.height - pad - inner.y - s(8)).max(s(40)),
        );
        w.item(MESSAGES).set_rect(page);
        for r in 0..self.results.borrow().len() {
            let (list, more, all, info) = result_ids(r);
            w.item(list).set_rect(Rect::new(
                page.x,
                page.y,
                page.width,
                page.height - bh - s(6),
            ));
            let by = page.y + page.height - bh;
            w.item(more).set_rect(Rect::new(page.x, by, bw + s(10), bh));
            w.item(all)
                .set_rect(Rect::new(page.x + bw + s(16), by, bw, bh));
            w.item(info).set_rect(Rect::new(
                page.x + 2 * bw + s(30),
                by + s(4),
                (page.width - 2 * bw - s(30)).max(s(40)),
                s(16),
            ));
        }
    }

    /// Shows page `page`'s controls and hides the others'.
    fn show_page(&self, w: Hwnd, page: usize) {
        w.item(MESSAGES).set_visible(page == 0);
        for r in 0..self.results.borrow().len() {
            let (list, more, all, info) = result_ids(r);
            for id in [list, more, all, info] {
                w.item(id).set_visible(page == r + 1);
            }
        }
    }

    fn set_menu(&self, w: Hwnd) {
        w.set_menu(menu(&self.menu.borrow()));
    }
}

/// Shows the script's scroll bar only when its lines do not all fit, as
/// FLTK's editor does; an edit control's own is there always.
fn fit_scroll_bar(editor: Hwnd) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_STYLE, GetWindowLongPtrW, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        SWP_NOZORDER, SendMessageW, SetWindowLongPtrW, SetWindowPos, WS_VSCROLL,
    };
    /// EM_GETFIRSTVISIBLELINE, EM_GETLINECOUNT, EM_LINEINDEX and
    /// EM_POSFROMCHAR.
    const FIRST_VISIBLE: u32 = 0x00CE;
    const LINE_COUNT: u32 = 0x00BA;
    const LINE_INDEX: u32 = 0x00BB;
    const POS_FROM_CHAR: u32 = 0x00D6;
    if !editor.exists() {
        return;
    }
    let h = editor.raw() as *mut core::ffi::c_void;
    // SAFETY: the handle is a live edit control of this thread's, and the
    // messages take and give numbers only.
    let (first, lines, top, second) = unsafe {
        let first = SendMessageW(h, FIRST_VISIBLE, 0, 0);
        let lines = SendMessageW(h, LINE_COUNT, 0, 0);
        let at = |line: usize| {
            let index = SendMessageW(h, LINE_INDEX, line, 0);
            let pos = SendMessageW(h, POS_FROM_CHAR, index.max(0) as usize, 0);
            // -1 for a place past the text's end; the y is the high word.
            (pos != -1).then(|| i32::from(((pos as u32) >> 16) as u16 as i16))
        };
        (first, lines, at(0), at(1))
    };
    let height = editor.client_rect().height;
    let needed = first > 0
        || match (top, second) {
            (Some(a), Some(b)) if b > a => lines as i32 * (b - a) > height,
            _ => false,
        };
    // SAFETY: as above; the control's style is read and written back with
    // the scroll bar's bit changed, and its frame drawn again for it, as
    // ShowScrollBar does.
    unsafe {
        let style = GetWindowLongPtrW(h, GWL_STYLE);
        let shown = style & WS_VSCROLL as isize != 0;
        if shown != needed {
            let bit = WS_VSCROLL as isize;
            let style = if needed { style | bit } else { style & !bit };
            SetWindowLongPtrW(h, GWL_STYLE, style);
            SetWindowPos(
                h,
                core::ptr::null_mut(),
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
}

struct Handle(Rc<State>);

impl Handler for Handle {
    fn event(&self, w: Hwnd, event: Event<'_>) -> Reply {
        let st = &self.0;
        let send = |a: Act| st.tx.send(a);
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
                *size = (scale(640, w.dpi()), scale(420, w.dpi()));
                Reply::Handled
            }
            Event::StaticBackground { control, window } => {
                *window = matches!(result_of(control.id()), Some((_, 3)));
                Reply::Handled
            }
            Event::TabChanged { id: TABS } => {
                st.show_page(w, Tabs::of(w.item(TABS)).selected().unwrap_or(0));
                Reply::Handled
            }
            Event::Command {
                id: EDITOR,
                code: code::EDIT_CHANGE,
            } => {
                fit_scroll_bar(w.item(EDITOR));
                Reply::Default
            }
            Event::Command {
                id: id @ (SCHEMA | NAMING | LEVEL),
                code: code::COMBO_SELECTION,
            } => {
                send(match id {
                    SCHEMA => Act::Schema,
                    NAMING => Act::Naming,
                    _ => Act::CommitLevel,
                });
                Reply::Handled
            }
            Event::Command {
                id,
                code: code::CLICKED | code::ACCELERATOR,
            } => {
                let a = match id {
                    // Enter: in the schema it sets it; elsewhere it runs.
                    RUN if qsa_win32::focused()
                        .and_then(Hwnd::parent)
                        .is_some_and(|p| p == w.item(SCHEMA)) =>
                    {
                        Act::Schema
                    }
                    RUN => Act::RunStatement,
                    id::CANCEL => return Reply::Handled,
                    id => match result_of(id) {
                        Some((_, 1)) => Act::FetchMore,
                        Some((_, 2)) => Act::FetchAll,
                        _ => match menu_act(id) {
                            Some(a) => a,
                            None => return Reply::Default,
                        },
                    },
                };
                if a == Act::StopOnError {
                    let on = {
                        let mut m = st.menu.borrow_mut();
                        m.stop_on_error = !m.stop_on_error;
                        m.stop_on_error
                    };
                    if let Some(menu) = Menu::of_window(w) {
                        menu.set_checked(STOP_ON_ERROR, on);
                    }
                }
                send(a);
                Reply::Handled
            }
            Event::Close => {
                send(Act::Close);
                Reply::Handled
            }
            Event::ListCell {
                id,
                row,
                column,
                cell,
            } => {
                let text = if id == MESSAGES {
                    st.messages
                        .borrow()
                        .get(row)
                        .and_then(|r| r.get(column))
                        .map(|c| c.0.clone())
                } else {
                    result_of(id).and_then(|(r, _)| {
                        st.results
                            .borrow()
                            .get(r)
                            .and_then(|x| x.rows.get(row))
                            .and_then(|x| x.get(column))
                            .map(|c| c.0.clone())
                    })
                };
                if let Some(t) = text {
                    cell.text = t;
                }
                Reply::Handled
            }
            Event::ListCellColour {
                id,
                row,
                column,
                colour,
            } => {
                let status = if id == MESSAGES {
                    st.messages
                        .borrow()
                        .get(row)
                        .and_then(|r| r.get(column))
                        .map(|c| c.1)
                } else {
                    result_of(id).and_then(|(r, _)| {
                        st.results
                            .borrow()
                            .get(r)
                            .and_then(|x| x.rows.get(row))
                            .and_then(|x| x.get(column))
                            .map(|c| c.1)
                    })
                };
                if let Some(s) = status.filter(|s| *s != Status::Neutral) {
                    let (r, g, b) = s.color().to_rgb();
                    *colour = Some(qsa_win32::metrics::chosen(Colour::rgb(r, g, b)));
                }
                Reply::Handled
            }
            Event::ListClick { id, column, .. } => {
                if let Some((r, 0)) = result_of(id)
                    && let Some(x) = st.results.borrow_mut().get_mut(r)
                {
                    x.column = column;
                }
                Reply::Default
            }
            Event::ListActivate { id: MESSAGES, .. } => {
                send(Act::Details);
                Reply::Handled
            }
            Event::ContextMenu { source, position } => {
                let Some((_, 0)) = result_of(source.id()) else {
                    return Reply::Default;
                };
                if ListView::of(source).selected().is_none() {
                    return Reply::Handled;
                }
                let items = [
                    MenuItem::command(COPY_CELL, "Copy &Cell"),
                    MenuItem::command(COPY_ROW, "Copy &Row"),
                ];
                if let Some(a) = Menu::popup(&items).choose(w, position).and_then(menu_act) {
                    send(a);
                }
                Reply::Handled
            }
            Event::Help => {
                crate::help::show(crate::help::topic::RUN_SQL);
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

    fn editor(&self) -> Hwnd {
        self.hwnd().item(EDITOR)
    }

    /// The byte offset in [`View::script`] of the UTF-16 offset `unit` in
    /// the editor's own text, whose lines end in CR LF.
    fn byte_offset(&self, unit: usize) -> usize {
        let raw: Vec<u16> = self.editor().text().encode_utf16().collect();
        String::from_utf16_lossy(&raw[..unit.min(raw.len())])
            .replace("\r\n", "\n")
            .len()
    }

    fn status(&self, part: usize, text: &str) {
        if let Some(s) = self.st.status.get() {
            s.set_text(part, text);
        }
    }

    fn coloured(&self, part: usize, text: &str, status: Status) {
        if let Some(s) = self.st.status.get() {
            s.set_text_coloured(part, text, qsa_ui::native::status_colour(status));
        }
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

    fn title(&self) -> String {
        self.hwnd().text()
    }

    fn set_title(&self, text: &str) {
        self.hwnd().set_text(text);
    }

    fn script(&self) -> String {
        self.editor().text().replace("\r\n", "\n")
    }

    fn set_script(&self, text: &str) {
        let t = text.replace("\r\n", "\n").replace('\n', "\r\n");
        self.editor().set_text(&t);
        fit_scroll_bar(self.editor());
    }

    fn selection(&self) -> Option<(usize, usize)> {
        let (a, b) = controls::edit_selection(self.editor());
        (a != b).then(|| (self.byte_offset(a), self.byte_offset(b)))
    }

    fn cursor(&self) -> usize {
        let (_, caret) = controls::edit_selection(self.editor());
        self.byte_offset(caret)
    }

    fn cursor_line_col(&self) -> (usize, usize) {
        controls::edit_caret(self.editor())
    }

    fn insert(&self, text: &str) {
        let t = text.replace("\r\n", "\n").replace('\n', "\r\n");
        controls::edit_replace_selection(self.editor(), &t);
        fit_scroll_bar(self.editor());
        self.editor().focus();
    }

    fn focus_script(&self) {
        self.editor().focus();
    }

    fn set_buttons(&self, b: Buttons) {
        for (id, on) in [
            (COMMIT, b.commit),
            (ROLLBACK, b.rollback),
            (RUN, b.run),
            (CANCEL, b.cancel),
            (RUN_ALL, b.run_all),
        ] {
            self.hwnd().item(id).set_enabled(on);
        }
    }

    fn set_options(&self, level: usize, naming: usize, schema: &str) {
        Combo::of(self.hwnd().item(LEVEL)).select(Some(level));
        Combo::of(self.hwnd().item(NAMING)).select(Some(naming));
        Combo::of(self.hwnd().item(SCHEMA)).set_text(schema);
    }

    fn options(&self) -> (usize, usize, String) {
        (
            Combo::of(self.hwnd().item(LEVEL)).selected().unwrap_or(0),
            Combo::of(self.hwnd().item(NAMING)).selected().unwrap_or(0),
            Combo::of(self.hwnd().item(SCHEMA)).text(),
        )
    }

    fn set_schemas(&self, names: &[String]) {
        let c = Combo::of(self.hwnd().item(SCHEMA));
        let keep = c.text();
        c.clear();
        for n in names {
            c.add(n);
        }
        c.set_text(&keep);
    }

    fn add_message(&self, row: Vec<LCell>) {
        let mut m = self.st.messages.borrow_mut();
        m.extend(rows_of(vec![row]));
        let n = m.len();
        drop(m);
        let list = ListView::of(self.hwnd().item(MESSAGES));
        list.set_row_count(n);
        list.redraw_visible();
    }

    fn selected_message(&self) -> Option<usize> {
        ListView::of(self.hwnd().item(MESSAGES)).selected()
    }

    fn clear(&self) {
        let w = self.hwnd();
        let n = self.st.results.borrow().len();
        for r in 0..n {
            let (list, more, all, info) = result_ids(r);
            for id in [list, more, all, info] {
                w.item(id).destroy();
            }
        }
        self.st.results.borrow_mut().clear();
        let tabs = Tabs::of(w.item(TABS));
        // Every tab after Messages.
        while tabs.count() > 1 {
            tabs.remove(tabs.count() - 1);
        }
        tabs.select(0);
        self.st.show_page(w, 0);
        self.st.messages.borrow_mut().clear();
        let list = ListView::of(w.item(MESSAGES));
        list.set_row_count(0);
        list.redraw_visible();
    }

    fn add_result(&self, title: &str, columns: &[ResultColumn]) {
        let w = self.hwnd();
        let r = self.st.results.borrow().len();
        let (list, more, all, info) = result_ids(r);
        let lv = ListView::create(w, list);
        let dpi = w.dpi();
        lv.set_columns(
            &columns
                .iter()
                .map(|(t, px, _)| Column::new(t, scale(*px, dpi), Align::Left))
                .collect::<Vec<_>>(),
        );
        controls::button(w, more, "Fetch &More", false);
        controls::button(w, all, "Fetch &All", false);
        controls::status_text(w, info, "");
        if let Some(f) = self.st.fonts.borrow().first() {
            for id in [list, more, all, info] {
                w.item(id).set_font(f);
            }
        }
        self.st.results.borrow_mut().push(Result::default());
        let tabs = Tabs::of(w.item(TABS));
        tabs.add(title);
        tabs.select(r + 1);
        tabs.send_to_back();
        let c = w.client_rect();
        self.st.layout(w, c.width, c.height);
        self.st.show_page(w, r + 1);
    }

    fn append_rows(&self, result: usize, rows: Vec<Vec<LCell>>) {
        let n = {
            let mut results = self.st.results.borrow_mut();
            let Some(r) = results.get_mut(result) else {
                return;
            };
            r.rows.extend(rows_of(rows));
            r.rows.len()
        };
        let list = ListView::of(self.hwnd().item(result_ids(result).0));
        list.set_row_count(n);
        list.redraw_visible();
    }

    fn set_rows(&self, result: usize, rows: Vec<Vec<LCell>>) {
        let n = {
            let mut results = self.st.results.borrow_mut();
            let Some(r) = results.get_mut(result) else {
                return;
            };
            r.rows = rows_of(rows);
            r.rows.len()
        };
        let list = ListView::of(self.hwnd().item(result_ids(result).0));
        list.set_row_count(n);
        list.redraw_visible();
    }

    fn set_result_info(&self, result: usize, text: &str) {
        self.hwnd().item(result_ids(result).3).set_text(text);
    }

    fn set_result_title(&self, result: usize, text: &str) {
        Tabs::of(self.hwnd().item(TABS)).set_title(result + 1, text);
    }

    fn set_fetch(&self, result: usize, on: bool) {
        let (_, more, all, _) = result_ids(result);
        self.hwnd().item(more).set_enabled(on);
        self.hwnd().item(all).set_enabled(on);
    }

    fn page(&self) -> usize {
        Tabs::of(self.hwnd().item(TABS)).selected().unwrap_or(0)
    }

    fn select_page(&self, page: usize) {
        Tabs::of(self.hwnd().item(TABS)).select(page);
        self.st.show_page(self.hwnd(), page);
    }

    fn selected_row(&self, result: usize) -> Option<usize> {
        ListView::of(self.hwnd().item(result_ids(result).0)).selected()
    }

    fn clicked_column(&self, result: usize) -> usize {
        self.st.results.borrow().get(result).map_or(0, |r| r.column)
    }

    fn message_text(&self) -> String {
        self.st.message.borrow().clone()
    }

    fn set_message(&self, text: &str, status: Status) {
        text.clone_into(&mut self.st.message.borrow_mut());
        self.coloured(0, text, status);
    }

    fn set_position(&self, text: &str) {
        self.status(1, text);
    }

    fn set_status(&self, text: &str, status: Status) {
        self.coloured(2, text, status);
    }

    fn set_recent(&self, paths: &[String]) {
        self.st.menu.borrow_mut().recent = paths.to_vec();
        self.st.set_menu(self.hwnd());
    }

    fn set_bit_data(&self, on: bool, ccsid: u16) {
        {
            let mut m = self.st.menu.borrow_mut();
            m.bit_data = on;
            m.ccsid = ccsid;
        }
        self.st.set_menu(self.hwnd());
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

/// Makes the window for `system`, Stop at First Error ticked when
/// `stop_on_error`, not shown; its menus and controls send `tx` their
/// actions.
pub fn build(system: &str, stop_on_error: bool, tx: Sender<Act>) -> Box<dyn View> {
    let st = Rc::new(State {
        tx,
        fonts: RefCell::new(Vec::new()),
        labels: RefCell::new(Vec::new()),
        status: Cell::new(None),
        messages: RefCell::new(Vec::new()),
        results: RefCell::new(Vec::new()),
        menu: RefCell::new(MenuState {
            stop_on_error,
            ..MenuState::default()
        }),
        message: RefCell::new(String::new()),
    });
    let dpi = qsa_win32::metrics::system_dpi();
    let hwnd = Window::create(
        WindowOptions {
            title: &crate::qap::window_title("Run SQL", system, None),
            size: Some((scale(W, dpi), scale(H, dpi))),
            menu: Some(menu(&st.menu.borrow())),
            owner: None,
            dialog_keys: true,
        },
        Rc::new(Handle(st.clone())),
    )
    .expect("the Run SQL window can be made");
    let r = hwnd.client_rect();
    st.layout(hwnd, r.width, r.height);
    Box::new(NativeView {
        st,
        owner: Native(hwnd),
    })
}

// ---------------------------------------------------------------------
// History.

const HISTORY_LIST: u16 = 100;

/// History's handler: the statements, and the one chosen.
struct History {
    items: Vec<String>,
    chosen: Cell<Option<usize>>,
}

impl History {
    fn choose(&self, d: Hwnd) {
        self.chosen
            .set(ListView::of(d.item(HISTORY_LIST)).selected());
        d.end_dialog(id::OK);
    }
}

impl Handler for History {
    fn event(&self, d: Hwnd, event: Event<'_>) -> Reply {
        match event {
            Event::InitDialog => {
                let list = ListView::of(d.item(HISTORY_LIST));
                let width = list.hwnd().client_rect().width - scale(4, d.dpi());
                list.set_columns(&[Column::new("Statement", width, Align::Left)]);
                list.set_row_count(self.items.len());
                Reply::Default
            }
            Event::ListCell {
                id: HISTORY_LIST,
                row,
                cell,
                ..
            } => {
                if let Some(s) = self.items.get(row) {
                    cell.text = s.replace('\n', " ");
                }
                Reply::Handled
            }
            Event::ListActivate {
                id: HISTORY_LIST, ..
            }
            | Event::Command {
                id: id::OK,
                code: code::CLICKED,
            } => {
                self.choose(d);
                Reply::Handled
            }
            Event::Help => {
                crate::help::show(crate::help::topic::RUN_SQL);
                Reply::Handled
            }
            _ => Reply::Default,
        }
    }
}

/// The history list over `parent`: a statement to insert, or `None`.
pub fn history(parent: Option<&dyn Owner>, system: &str, items: &[String]) -> Option<String> {
    let (w, h) = (360, 220);
    let by = h - MARGIN - BUTTON_HEIGHT;
    let close_x = w - MARGIN - BUTTON_WIDTH;
    let t = DialogTemplate::new(&format!("History - {system}"), w, h)
        .list_view(
            HISTORY_LIST,
            MARGIN,
            MARGIN,
            w - 2 * MARGIN,
            by - GAP - MARGIN,
        )
        .default_button(
            id::OK,
            close_x - GAP - BUTTON_WIDTH,
            by,
            BUTTON_WIDTH,
            BUTTON_HEIGHT,
            "&Insert",
        )
        .button(
            id::CANCEL,
            close_x,
            by,
            BUTTON_WIDTH,
            BUTTON_HEIGHT,
            "Close",
        );
    let d = Rc::new(History {
        items: items.to_vec(),
        chosen: Cell::new(None),
    });
    qsa_ui::native::modal(&t, parent, d.clone());
    d.chosen.get().and_then(|i| items.get(i).cloned())
}
