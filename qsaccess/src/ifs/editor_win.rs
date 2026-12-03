// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The IFS editor on Windows: a window of the common controls with the
//! FLTK window's menus, text and status bar, behind the same [`View`], and
//! Find as a dialog of them that acts on the text while it is up.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use qsa_msg::Message;
use qsa_ui::Owner;
use qsa_ui::chan::Sender;
use qsa_ui::native::Native;
use qsa_win32::controls::{self, EditCommand};
use qsa_win32::metrics::{self, scale};
use qsa_win32::units::{BUTTON_HEIGHT, MARGIN, TEXT_HEIGHT};
use qsa_win32::{
    Accelerators, Canvas, Colour, DialogTemplate, Event, Font, Handler, Hwnd, Key, Menu, MenuItem,
    Rect, Reply, StatusBar, Window, WindowOptions, code, id,
};

use super::editor::{Act, FindAct, FindFields, H, View, W};

const NOTICE: u16 = 100;
const EDITOR: u16 = 101;
const STATUS: u16 = 102;
/// The notice band's colour, FLTK's.
const NOTICE_BACK: Colour = Colour::rgb(0xFF, 0xF4, 0xCE);
/// Menu commands.
const COMMANDS: [(u16, Act); 12] = [
    (200, Act::Save),
    (201, Act::SaveAs),
    (202, Act::Reload),
    (203, Act::Close),
    (204, Act::Undo),
    (205, Act::Cut),
    (206, Act::Copy),
    (207, Act::Paste),
    (208, Act::SelectAll),
    (209, Act::Find),
    (210, Act::FindNext),
    (211, Act::Replace),
];

/// The face of the text, as Run Command's.
const MONO_FACE: &str = "Cascadia Mono";

fn id_of(a: Act) -> u16 {
    COMMANDS
        .iter()
        .find(|(_, x)| *x == a)
        .map_or(0, |(i, _)| *i)
}

fn menu(read_only: bool) -> Menu {
    let item = |a: Act, text: &str| MenuItem::command(id_of(a), text);
    let bar = Menu::bar(&[
        MenuItem::submenu(
            "&File",
            vec![
                item(Act::Save, "&Save\tCtrl+S"),
                item(Act::SaveAs, "Save &As...\tCtrl+Shift+S"),
                MenuItem::Separator,
                item(Act::Reload, "&Reload"),
                MenuItem::Separator,
                item(Act::Close, "&Close\tCtrl+W"),
            ],
        ),
        MenuItem::submenu(
            "&Edit",
            vec![
                item(Act::Undo, "&Undo\tCtrl+Z"),
                MenuItem::Separator,
                item(Act::Cut, "Cu&t\tCtrl+X"),
                item(Act::Copy, "&Copy\tCtrl+C"),
                item(Act::Paste, "&Paste\tCtrl+V"),
                MenuItem::Separator,
                item(Act::SelectAll, "Select &All\tCtrl+A"),
                MenuItem::Separator,
                item(Act::Find, "&Find...\tCtrl+F"),
                item(Act::FindNext, "Find &Next\tF3"),
                item(Act::Replace, "R&eplace...\tCtrl+H"),
            ],
        ),
    ]);
    if read_only {
        for a in [Act::Save, Act::Replace] {
            bar.set_enabled(id_of(a), false);
        }
    }
    bar
}

struct State {
    tx: Sender<Act>,
    read_only: bool,
    fonts: RefCell<Vec<Font>>,
    status: Cell<Option<StatusBar>>,
}

impl State {
    fn create(&self, w: Hwnd, notice: Option<&Message>) {
        let dpi = w.dpi();
        // A band the window paints, as FLTK's flat box: its text is kept
        // as the control's, for what reads the window.
        let n = controls::drawing(w, NOTICE);
        n.set_text(&notice.map(|m| m.to_string()).unwrap_or_default());
        n.set_visible(notice.is_some());
        controls::multiline_edit(w, EDITOR, 64 * 1024 * 1024);
        if self.read_only {
            controls::edit_set_read_only(w.item(EDITOR), true);
        }
        self.status.set(Some(StatusBar::create(w, STATUS)));
        let font = Font::message(dpi);
        w.set_font_all(&font);
        let mono = Font::with_face(dpi, MONO_FACE);
        w.item(EDITOR).set_font(&mono);
        *self.fonts.borrow_mut() = vec![font, mono];
        let mut keys = vec![
            (Key::CtrlShift('s'), id_of(Act::SaveAs)),
            (Key::Ctrl('w'), id_of(Act::Close)),
            (Key::Ctrl('f'), id_of(Act::Find)),
            (Key::Function(3), id_of(Act::FindNext)),
        ];
        if !self.read_only {
            keys.push((Key::Ctrl('s'), id_of(Act::Save)));
            keys.push((Key::Ctrl('h'), id_of(Act::Replace)));
        }
        qsa_win32::set_accelerators(w, Accelerators::new(&keys));
    }

    fn layout(&self, w: Hwnd, width: i32, height: i32) {
        let Some(status) = self.status.get() else {
            return;
        };
        status.place();
        let sh = status.height();
        status.set_parts(&[(width - scale(240, w.dpi())).max(scale(100, w.dpi())), -1]);
        let nh = if self.read_only {
            scale(26, w.dpi())
        } else {
            0
        };
        w.item(NOTICE).set_rect(Rect::new(0, 0, width, nh));
        w.item(EDITOR)
            .set_rect(Rect::new(0, nh, width, (height - nh - sh).max(0)));
    }

    /// Paints the notice band as FLTK's: pale yellow, its text in black
    /// at the left, two spaces in, in the middle of the band's height.
    fn paint_notice(&self, w: Hwnd, canvas: &mut Canvas) {
        canvas.fill(metrics::chosen(NOTICE_BACK));
        let fonts = self.fonts.borrow();
        let Some(font) = fonts.first() else {
            return;
        };
        let (width, height) = (canvas.width(), canvas.height());
        let top = ((height - font.height()) / 2).max(0);
        canvas.text(
            (scale(6, w.dpi()), top, width, height),
            &w.item(NOTICE).text(),
            font,
            metrics::chosen(Colour::rgb(0, 0, 0)),
            false,
        );
    }
}

struct Handle {
    st: Rc<State>,
    notice: Option<Message>,
}

impl Handler for Handle {
    fn event(&self, w: Hwnd, event: Event<'_>) -> Reply {
        let st = &self.st;
        match event {
            Event::Create => {
                st.create(w, self.notice.as_ref());
                Reply::Default
            }
            Event::Size { width, height, .. } => {
                st.layout(w, width, height);
                Reply::Handled
            }
            Event::MinSize(size) => {
                *size = (scale(400, w.dpi()), scale(300, w.dpi()));
                Reply::Handled
            }
            Event::Draw { id: NOTICE, canvas } => {
                st.paint_notice(w, canvas);
                Reply::Handled
            }
            Event::Command {
                id,
                code: code::CLICKED | code::ACCELERATOR,
            } => {
                let a = match id {
                    id::CANCEL => Act::Close,
                    id => match COMMANDS.iter().find(|(i, _)| *i == id) {
                        Some((_, a)) => *a,
                        None => return Reply::Default,
                    },
                };
                st.tx.send(a);
                Reply::Handled
            }
            Event::Close => {
                st.tx.send(Act::Close);
                Reply::Handled
            }
            Event::Help => {
                crate::help::show(crate::help::topic::INTEGRATED_FILE_SYSTEM);
                Reply::Handled
            }
            _ => Reply::Default,
        }
    }
}

/// The UTF-16 place in an edit control's text, whose lines end in CR LF,
/// of byte `byte` in `text`, whose lines end in LF.
fn unit_of(text: &str, byte: usize) -> usize {
    let head = text.get(..byte.min(text.len())).unwrap_or(text);
    head.encode_utf16().count() + head.matches('\n').count()
}

/// The byte in the LF text of UTF-16 place `unit` in the CR LF one.
fn byte_of(raw: &str, unit: usize) -> usize {
    let units: Vec<u16> = raw.encode_utf16().collect();
    String::from_utf16_lossy(&units[..unit.min(units.len())])
        .replace("\r\n", "\n")
        .len()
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

    fn status(&self, part: usize, text: &str) {
        if let Some(s) = self.st.status.get() {
            s.set_text(part, text);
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

    fn set_title(&self, text: &str) {
        self.hwnd().set_text(text);
    }

    fn text(&self) -> String {
        self.editor().text().replace("\r\n", "\n")
    }

    fn set_text(&self, text: &str) {
        let t = text.replace("\r\n", "\n").replace('\n', "\r\n");
        self.editor().set_text(&t);
    }

    fn cursor(&self) -> usize {
        let (_, caret) = controls::edit_selection(self.editor());
        byte_of(&self.editor().text(), caret)
    }

    fn selection(&self) -> Option<(usize, usize)> {
        let (a, b) = controls::edit_selection(self.editor());
        let raw = self.editor().text();
        (a != b).then(|| (byte_of(&raw, a), byte_of(&raw, b)))
    }

    fn select(&self, start: usize, end: usize) {
        let text = self.text();
        controls::edit_set_selection(self.editor(), unit_of(&text, start), unit_of(&text, end));
    }

    fn replace(&self, start: usize, end: usize, with: &str) {
        self.select(start, end);
        let w = with.replace("\r\n", "\n").replace('\n', "\r\n");
        controls::edit_replace_selection(self.editor(), &w);
    }

    fn cursor_line_col(&self) -> (usize, usize) {
        controls::edit_caret(self.editor())
    }

    fn changed(&self) -> bool {
        controls::edit_modified(self.editor())
    }

    fn set_clean(&self) {
        controls::edit_set_modified(self.editor(), false);
    }

    fn undo(&self) {
        controls::edit_command(self.editor(), EditCommand::Undo);
    }

    fn cut(&self) {
        controls::edit_command(self.editor(), EditCommand::Cut);
    }

    fn copy(&self) {
        controls::edit_command(self.editor(), EditCommand::Copy);
    }

    fn paste(&self) {
        controls::edit_command(self.editor(), EditCommand::Paste);
    }

    fn select_all(&self) {
        controls::edit_command(self.editor(), EditCommand::SelectAll);
    }

    fn focus(&self) {
        self.editor().focus();
    }

    fn set_message(&self, text: &str) {
        self.status(0, text);
    }

    fn set_status(&self, text: &str) {
        self.status(1, text);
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

/// Makes the editor with `text`, read-only with `notice` above it, not
/// shown; its menus send `tx` their actions.
pub fn build(text: &str, notice: Option<&Message>, tx: Sender<Act>) -> Box<dyn View> {
    let st = Rc::new(State {
        tx,
        read_only: notice.is_some(),
        fonts: RefCell::new(Vec::new()),
        status: Cell::new(None),
    });
    let dpi = qsa_win32::metrics::system_dpi();
    let hwnd = Window::create(
        WindowOptions {
            title: "",
            size: Some((scale(W, dpi), scale(H, dpi))),
            menu: Some(menu(notice.is_some())),
            owner: None,
            dialog_keys: true,
        },
        Rc::new(Handle {
            st: st.clone(),
            notice: notice.cloned(),
        }),
    )
    .expect("the editor window can be made");
    let r = hwnd.client_rect();
    st.layout(hwnd, r.width, r.height);
    let v = NativeView {
        st,
        owner: Native(hwnd),
    };
    v.set_text(text);
    Box::new(v)
}

// ---------------------------------------------------------------------
// Find.

const FIND_WHAT: u16 = 300;
const REPLACE_WITH: u16 = 301;
const MATCH_CASE: u16 = 302;
const REPLACE: u16 = 303;
const REPLACE_ALL: u16 = 304;

/// Find's handler: what it looks for, and what to do with it.
struct Find {
    fields: RefCell<FindFields>,
    act: FindAct,
}

impl Find {
    fn read(&self, d: Hwnd) -> FindFields {
        let f = (
            d.item(FIND_WHAT).text(),
            d.item(REPLACE_WITH).text(),
            controls::checked(d.item(MATCH_CASE)),
        );
        self.fields.borrow_mut().clone_from(&f);
        f
    }
}

impl Handler for Find {
    fn event(&self, d: Hwnd, event: Event<'_>) -> Reply {
        match event {
            Event::InitDialog => {
                let (what, with, case) = self.fields.borrow().clone();
                d.item(FIND_WHAT).set_text(&what);
                d.item(REPLACE_WITH).set_text(&with);
                controls::set_checked(d.item(MATCH_CASE), case);
                Reply::Default
            }
            Event::Command {
                id: id @ (id::OK | REPLACE | REPLACE_ALL),
                code: code::CLICKED,
            } => {
                let f = self.read(d);
                let n = match id {
                    id::OK => 1,
                    REPLACE => 2,
                    _ => 3,
                };
                (self.act)(n, f);
                Reply::Handled
            }
            Event::Command {
                id: id::CANCEL,
                code: code::CLICKED,
            } => {
                self.read(d);
                d.end_dialog(id::CANCEL);
                Reply::Handled
            }
            Event::Help => {
                crate::help::show(crate::help::topic::INTEGRATED_FILE_SYSTEM);
                Reply::Handled
            }
            _ => Reply::Default,
        }
    }
}

/// Find, or Find and Replace, over `parent`, starting from `fields` (what,
/// with what, match case); `act` does what its buttons ask (1 Find Next, 2
/// Replace, 3 Replace All) while it is up. What it looked for last.
pub fn find_dialog(
    parent: Option<&dyn Owner>,
    replace: bool,
    fields: FindFields,
    act: FindAct,
) -> FindFields {
    let (w, bw) = (240, 60);
    let lw = 54;
    let fw = w - 3 * MARGIN - bw - lw;
    let bx = w - MARGIN - bw;
    let rows = if replace { 4 } else { 2 };
    let h = MARGIN + rows * (BUTTON_HEIGHT + 3) + 16;
    let mut t = DialogTemplate::new(if replace { "Replace" } else { "Find" }, w, h)
        .label(MARGIN, MARGIN + 2, lw, TEXT_HEIGHT, "Find &what:")
        .edit(FIND_WHAT, MARGIN + lw, MARGIN, fw, 12);
    t = if replace {
        t.label(MARGIN, MARGIN + 20, lw, TEXT_HEIGHT, "Re&place with:")
            .edit(REPLACE_WITH, MARGIN + lw, MARGIN + 18, fw, 12)
    } else {
        // There, for the handler, but not shown.
        t.edit(REPLACE_WITH, -100, -100, 1, 1)
    };
    t = t
        .check_box(MATCH_CASE, MARGIN, h - MARGIN - 10, 100, 10, "Match &case")
        .default_button(id::OK, bx, MARGIN, bw, BUTTON_HEIGHT, "Find &Next");
    let mut y = MARGIN + BUTTON_HEIGHT + 3;
    if replace {
        t = t
            .button(REPLACE, bx, y, bw, BUTTON_HEIGHT, "&Replace")
            .button(
                REPLACE_ALL,
                bx,
                y + BUTTON_HEIGHT + 3,
                bw,
                BUTTON_HEIGHT,
                "Replace &All",
            );
        y += 2 * (BUTTON_HEIGHT + 3);
    }
    t = t.button(id::CANCEL, bx, y, bw, BUTTON_HEIGHT, "Close");
    let d = Rc::new(Find {
        fields: RefCell::new(fields),
        act,
    });
    qsa_ui::native::modal(&t, parent, d.clone());
    d.fields.borrow().clone()
}
