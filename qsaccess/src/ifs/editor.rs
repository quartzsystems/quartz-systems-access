// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The Integrated File System's text editor (Edit on a text file), and
//! Open, which hands a read-only copy to this computer's default
//! application.
//!
//! - The file is read on the session's shared connection with `as_ccsid`
//!   1208, so the system converts it from its own CCSID, and shown in the
//!   system-output font with the line and column on the status bar.
//! - Save looks at the file first: when it changed on the system since it
//!   was opened, `QAD8011` offers Overwrite, Reload or Cancel. On QAP
//!   version 6 that is `Stat`'s change counter, read at open and compared
//!   before the save, of the link's target for a symbolic link (`Stat` does
//!   not follow links); before version 6, `GetInfo`'s last-change time
//!   ([`ifs::Stamp`]). The text then goes back as UTF-8 (`data_ccsid` 1208)
//!   with `Replace`, then `Append` for the rest, and the file keeps its
//!   CCSID.
//! - Save As writes to a new path in a CCSID chosen for it; Reload reads
//!   the system's file again; Find and Replace work on the text shown.
//! - A file over 8 MiB, or a binary one (CCSID 65535, or NUL bytes in its
//!   first 8 KiB), opens read-only with `QAD8013`, a binary one read as
//!   stored. Over 64 MiB the editor refuses with `QAD8012` and offers
//!   Download.
//!
//! What the editor does is [`Editor`]'s on every platform, Find and Replace
//! too; what shows it is a [`View`] of its text: on Windows a window of the
//! common controls (`editor_win`), elsewhere FLTK's ([`FltkView`]).

use qsa_ui::Owner;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

#[cfg(not(windows))]
use fltk::app;
#[cfg(not(windows))]
use fltk::enums::Align;
#[cfg(not(windows))]
use fltk::enums::Color;
#[cfg(not(windows))]
use fltk::enums::FrameType;
#[cfg(not(windows))]
use fltk::enums::Key;
#[cfg(not(windows))]
use fltk::enums::Shortcut;
#[cfg(not(windows))]
use fltk::frame::Frame;
#[cfg(not(windows))]
use fltk::menu::MenuFlag;
#[cfg(not(windows))]
use fltk::prelude::*;
#[cfg(not(windows))]
use fltk::text::TextBuffer;
#[cfg(not(windows))]
use fltk::text::TextEditor;
#[cfg(not(windows))]
use fltk::window::Window;
use qap_client::ifs::{self, Files, ReadOptions, Stamp, WriteOptions};
use qap_client::proto::Op;
use qap_client::proto::ops::ifs::{Entry, WriteMode};
use qap_client::{Client, Error, Status as QapStatus};
use qsa_config::System;
use qsa_msg::{Message, id};
use qsa_ui::MessageBox;
#[cfg(not(windows))]
use qsa_ui::Status;
use qsa_ui::chan;
#[cfg(not(windows))]
use qsa_ui::chan::MenuEmit;
#[cfg(not(windows))]
use qsa_ui::controls;
use qsa_ui::inputbox::InputBox;
use qsa_ui::msgdetails;
#[cfg(not(windows))]
use qsa_ui::sampler::MENU_H;
#[cfg(not(windows))]
use qsa_ui::sampler::menu_bar;
#[cfg(not(windows))]
use qsa_ui::statusbar::StatusBar;
#[cfg(not(windows))]
use qsa_ui::theme;
#[cfg(not(windows))]
use qsa_ui::theme::colors;

use crate::qap::{self, Handle};

/// Over this, a file opens read-only.
pub const READ_ONLY_OVER: u64 = 8 << 20;
/// Over this, the editor does not open a file.
pub const EDIT_MAX: u64 = 64 << 20;
/// The bytes looked at for NULs.
pub const SNIFF: u64 = 8 * 1024;

/// Window width and height.
pub const W: i32 = 860;
pub const H: i32 = 620;

/// What reading a file for the editor found.
#[derive(Debug)]
pub enum Loaded {
    /// The text, the file's entry, what a save checks it against, and why
    /// it is read-only, if it is. A link's entry and stamp are its
    /// target's.
    Text {
        text: String,
        entry: Entry,
        stamp: Stamp,
        read_only: Option<Message>,
    },
    /// Too large to edit: `QAD8012`.
    TooLarge(Message),
}

/// Whether a file is binary: tagged 65535, or NUL bytes in `head`.
pub fn is_binary(ccsid: u16, head: &[u8]) -> bool {
    ccsid == ifs::BINARY || head.contains(&0)
}

/// The whole of `path`, as stored or converted to `as_ccsid`.
fn read_all<F: Files + ?Sized>(
    f: &mut F,
    path: &str,
    as_ccsid: Option<u16>,
) -> Result<Vec<u8>, Error> {
    let mut out = Vec::new();
    ifs::read(
        |r| f.ifs_request(Op::ReadFile, r),
        path,
        ReadOptions {
            as_ccsid,
            ..ReadOptions::default()
        },
        &mut out,
        |_| {},
        &AtomicBool::new(false),
    )?;
    Ok(out)
}

/// Reads `path` for the editor: a link opens as its target. The stamp is
/// read before the data, so a change while it reads shows at the save.
pub fn load<F: Files + ?Sized>(f: &mut F, path: &str) -> Result<Loaded, Error> {
    let (_, entry, stamp) = f.checked(path)?;
    let name = ifs::file_name(path).to_owned();
    if entry.size > EDIT_MAX {
        return Ok(Loaded::TooLarge(qsa_msg::message(
            id::TOO_LARGE_TO_EDIT,
            &[&name],
        )));
    }
    let head = if entry.ccsid == ifs::BINARY {
        Vec::new()
    } else {
        f.read_file(path, 0, SNIFF, None)?.data
    };
    let not_text = qsa_msg::message(id::NOT_TEXT, &[&name]);
    if is_binary(entry.ccsid, &head) {
        // As stored, as a hex dump: a binary file converts to nothing.
        let raw = read_all(f, path, None)?;
        return Ok(Loaded::Text {
            text: hex_dump(&raw),
            entry,
            stamp,
            read_only: Some(not_text),
        });
    }
    let raw = read_all(f, path, Some(ifs::UTF8))?;
    // A NUL past the bytes looked at: shown, never saved back without it.
    let nul = raw.contains(&0);
    let text = String::from_utf8_lossy(&raw).replace('\0', "\u{2400}");
    Ok(Loaded::Text {
        text,
        read_only: (entry.size > READ_ONLY_OVER || nul).then_some(not_text),
        entry,
        stamp,
    })
}

/// `data` as a hex dump: the offset, 16 bytes in hex, and those that are
/// printable ASCII.
pub fn hex_dump(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len() * 4 + 80);
    for (i, row) in data.chunks(16).enumerate() {
        out.push_str(&format!("{:08X}  ", i * 16));
        for j in 0..16 {
            match row.get(j) {
                Some(b) => out.push_str(&format!("{b:02X} ")),
                None => out.push_str("   "),
            }
            if j == 7 {
                out.push(' ');
            }
        }
        out.push(' ');
        out.extend(row.iter().map(|&b| {
            if (0x20..0x7F).contains(&b) {
                b as char
            } else {
                '.'
            }
        }));
        out.push('\n');
    }
    out
}

/// Writes `text` to `path` as UTF-8 for the system to convert: `first` the
/// first request's mode (`Replace`, or `Create` for a new file), `ccsid`
/// that of a file made. The file's entry and stamp afterwards (a link's
/// target's).
pub fn save<F: Files + ?Sized>(
    f: &mut F,
    path: &str,
    text: &str,
    first: WriteMode,
    ccsid: u16,
) -> Result<(Entry, Stamp), Error> {
    ifs::write(
        |w| f.ifs_request(Op::WriteFile, w),
        path,
        &mut text.as_bytes(),
        WriteOptions {
            data_ccsid: Some(ifs::UTF8),
            ccsid,
            first,
            ..WriteOptions::default()
        },
        |_| {},
        &AtomicBool::new(false),
    )?;
    let (_, entry, stamp) = f.checked(path)?;
    Ok((entry, stamp))
}

/// The 1-based line and column of byte `pos` in `buf`, the column in
/// characters.
#[cfg(not(windows))]
pub fn line_column(buf: &TextBuffer, pos: i32) -> (i32, i32) {
    let start = buf.line_start(pos);
    let line = buf.count_lines(0, pos) + 1;
    let col = buf.text_range(start, pos).map_or(0, |t| t.chars().count()) as i32 + 1;
    (line, col)
}

/// What the editor's controls ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    Save,
    SaveAs,
    Reload,
    Close,
    Undo,
    Cut,
    Copy,
    Paste,
    SelectAll,
    Find,
    FindNext,
    Replace,
}

/// What Find looks for: the text, what Replace puts instead, and whether
/// the case must match.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) type FindFields = (String, String, bool);

/// What Find's buttons do (1 Find Next, 2 Replace, 3 Replace All) with
/// what it looks for.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) type FindAct = Rc<dyn Fn(u8, FindFields)>;

/// What the logic asks of the window. Places in the text are byte offsets
/// in [`View::text`], whose lines end in `\n`.
pub(crate) trait View {
    fn owner(&self) -> &dyn Owner;
    fn shown(&self) -> bool;
    fn show(&self, parent: Option<&dyn Owner>);
    fn hide(&self);
    fn set_title(&self, text: &str);
    fn text(&self) -> String;
    fn set_text(&self, text: &str);
    fn cursor(&self) -> usize;
    /// The selection, when there is one.
    fn selection(&self) -> Option<(usize, usize)>;
    /// Selects from `start` to `end`, the cursor at the end, in view.
    fn select(&self, start: usize, end: usize);
    /// Puts `with` in place of the text from `start` to `end`.
    fn replace(&self, start: usize, end: usize, with: &str);
    /// The cursor's line and column, from 1, the column in characters.
    fn cursor_line_col(&self) -> (usize, usize);
    /// Whether the text was changed since [`View::set_clean`].
    fn changed(&self) -> bool;
    fn set_clean(&self);
    fn undo(&self);
    fn cut(&self);
    fn copy(&self);
    fn paste(&self);
    fn select_all(&self);
    fn focus(&self);
    fn set_message(&self, text: &str);
    fn set_status(&self, text: &str);
    fn view(&self) -> qsa_ui::goldens::View;
}

/// The window drawn with FLTK (every platform but Windows).
#[cfg(not(windows))]
pub(crate) struct FltkView {
    window: Window,
    editor: TextEditor,
    buf: TextBuffer,
    status: StatusBar,
    dirty: Rc<Cell<bool>>,
}

#[cfg(not(windows))]
impl View for FltkView {
    fn owner(&self) -> &dyn Owner {
        &self.window
    }

    fn shown(&self) -> bool {
        self.window.shown()
    }

    fn show(&self, parent: Option<&dyn Owner>) {
        let mut win = self.window.clone();
        qsa_ui::propdialog::center_on(&mut win, parent);
        qsa_ui::propdialog::show_placed(&mut win);
    }

    fn hide(&self) {
        self.window.clone().hide();
    }

    fn set_title(&self, text: &str) {
        self.window.clone().set_label(text);
    }

    fn text(&self) -> String {
        self.buf.text()
    }

    fn set_text(&self, text: &str) {
        self.buf.clone().set_text(text);
    }

    fn cursor(&self) -> usize {
        usize::try_from(self.editor.insert_position()).unwrap_or(0)
    }

    fn selection(&self) -> Option<(usize, usize)> {
        self.buf
            .selection_position()
            .filter(|(a, b)| a != b)
            .map(|(a, b)| (a.max(0) as usize, b.max(0) as usize))
    }

    fn select(&self, start: usize, end: usize) {
        self.buf.clone().select(start as i32, end as i32);
        let mut ed = self.editor.clone();
        ed.set_insert_position(end as i32);
        ed.show_insert_position();
    }

    fn replace(&self, start: usize, end: usize, with: &str) {
        self.buf.clone().replace(start as i32, end as i32, with);
    }

    fn cursor_line_col(&self) -> (usize, usize) {
        let (l, c) = line_column(&self.buf, self.editor.insert_position());
        (l.max(1) as usize, c.max(1) as usize)
    }

    fn changed(&self) -> bool {
        self.dirty.get()
    }

    fn set_clean(&self) {
        self.dirty.set(false);
    }

    fn undo(&self) {
        self.editor.clone().undo();
    }

    fn cut(&self) {
        self.editor.cut();
    }

    fn copy(&self) {
        self.editor.copy();
    }

    fn paste(&self) {
        self.editor.paste();
    }

    fn select_all(&self) {
        let n = self.buf.length();
        self.buf.clone().select(0, n);
    }

    fn focus(&self) {
        let _ = self.editor.clone().take_focus();
    }

    fn set_message(&self, text: &str) {
        self.status.clone().set_message(text);
    }

    fn set_status(&self, text: &str) {
        self.status.clone().set_status(text, Status::Neutral);
    }

    fn view(&self) -> qsa_ui::goldens::View {
        self.window.clone().into()
    }
}

/// The FLTK window, `read_only` with `notice` above the text; its menus
/// send `tx` their actions.
#[cfg(not(windows))]
fn build_fltk(text: &str, notice: Option<&Message>, tx: chan::Sender<Act>) -> FltkView {
    let mut window = Window::new(0, 0, W, H, None);
    crate::help::attach(&mut window, crate::help::topic::INTEGRATED_FILE_SYSTEM);
    window.set_color(colors::FACE);
    window.set_icon(Some(qsa_ui::glyph::app_icon()));
    window.size_range(400, 300, 0, 0);
    let mut menu = menu_bar(0, 0, W);
    let read_only = notice.is_some();
    {
        let n = MenuFlag::Normal;
        let d = MenuFlag::MenuDivider;
        let ro = if read_only { MenuFlag::Inactive } else { n };
        let mut add = |p: &str, sc: Shortcut, a: Act, f: MenuFlag| {
            menu.add_emit_to(p, sc, f, tx, a);
        };
        add("&File/&Save", Shortcut::Ctrl | 's', Act::Save, ro);
        add(
            "&File/Save &As...",
            Shortcut::Ctrl | Shortcut::Shift | 's',
            Act::SaveAs,
            d,
        );
        add("&File/&Reload", Shortcut::None, Act::Reload, d);
        add("&File/&Close", Shortcut::Ctrl | 'w', Act::Close, n);
        add("&Edit/&Undo", Shortcut::Ctrl | 'z', Act::Undo, d);
        add("&Edit/Cu&t", Shortcut::Ctrl | 'x', Act::Cut, n);
        add("&Edit/&Copy", Shortcut::Ctrl | 'c', Act::Copy, n);
        add("&Edit/&Paste", Shortcut::Ctrl | 'v', Act::Paste, d);
        add("&Edit/Select &All", Shortcut::Ctrl | 'a', Act::SelectAll, d);
        add("&Edit/&Find...", Shortcut::Ctrl | 'f', Act::Find, n);
        add(
            "&Edit/Find &Next",
            Shortcut::None | Key::F3,
            Act::FindNext,
            n,
        );
        add("&Edit/R&eplace...", Shortcut::Ctrl | 'h', Act::Replace, ro);
    }
    let nh = if read_only { 26 } else { 0 };
    let mut notice_frame = Frame::new(0, MENU_H, W, nh, None);
    notice_frame.set_frame(FrameType::FlatBox);
    notice_frame.set_color(Color::from_rgb(0xFF, 0xF4, 0xCE));
    notice_frame.set_align(Align::Left | Align::Inside);
    notice_frame.set_label_font(theme::UI_FONT);
    notice_frame.set_label_size(theme::UI_SIZE);
    if let Some(m) = notice {
        notice_frame.set_label(&format!("  {m}"));
    } else {
        notice_frame.hide();
    }
    let mut buf = TextBuffer::default();
    buf.set_text(text);
    let mut editor = TextEditor::new(0, MENU_H + nh, W, H - MENU_H - nh - StatusBar::HEIGHT, None);
    editor.set_buffer(Some(buf.clone()));
    editor.set_text_font(theme::MONO_FONT);
    editor.set_text_size(theme::MONO_SIZE);
    editor.set_frame(FrameType::BorderBox);
    editor.set_linenumber_width(0);
    if read_only {
        // Shown, selectable and copied from, never changed.
        editor.handle(|_, ev| {
            ev == fltk::enums::Event::KeyDown && {
                let k = app::event_key();
                let ctrl = app::event_state().contains(Shortcut::Ctrl);
                !(ctrl
                    || matches!(
                        k,
                        Key::Left
                            | Key::Right
                            | Key::Up
                            | Key::Down
                            | Key::Home
                            | Key::End
                            | Key::PageUp
                            | Key::PageDown
                    ))
            }
        });
    }
    let status = StatusBar::new(0, H - StatusBar::HEIGHT, W);
    window.resizable(&editor);
    window.end();
    window.set_callback(move |_| tx.send(Act::Close));
    let dirty = Rc::new(Cell::new(false));
    {
        let d = Rc::clone(&dirty);
        buf.add_modify_callback(move |_, inserted, deleted, _, _| {
            if inserted > 0 || deleted > 0 {
                d.set(true);
            }
        });
    }
    FltkView {
        window,
        editor,
        buf,
        status,
        dirty,
    }
}

/// Where `what` is in `text` from byte `from` on: as it is with `case`,
/// else in any case of its ASCII letters.
pub fn search(text: &str, from: usize, what: &str, case: bool) -> Option<usize> {
    if what.is_empty() || from > text.len() {
        return None;
    }
    let (t, w) = (text.as_bytes(), what.as_bytes());
    (from..=t.len().checked_sub(w.len())?).find(|&i| {
        text.is_char_boundary(i)
            && if case {
                &t[i..i + w.len()] == w
            } else {
                t[i..i + w.len()].eq_ignore_ascii_case(w)
            }
    })
}

/// One editor window.
pub struct Editor {
    view: Box<dyn View>,
    rx: chan::Receiver<Act>,
    sys: System,
    h: Option<Handle>,
    path: RefCell<String>,
    entry: RefCell<Entry>,
    /// What the file was when read or saved last, for the save's check.
    stamp: Cell<Option<Stamp>>,
    read_only: bool,
    /// Whether the title says the text is changed.
    titled_dirty: Cell<bool>,
    /// The last place shown on the status bar.
    shown_at: Cell<(usize, usize)>,
    find: RefCell<(String, String, bool)>,
    /// The editor itself, for Find's dialog to act on while it is up.
    me: RefCell<std::rc::Weak<Editor>>,
}

impl Editor {
    /// The window for `path` with `text`, `notice` saying why it is
    /// read-only; not shown, without a connection (screenshots), until
    /// [`open`] gives it one.
    pub fn build(
        sys: &System,
        path: &str,
        text: &str,
        entry: Entry,
        notice: Option<&Message>,
    ) -> Editor {
        let (tx, rx) = chan::channel::<Act>();
        #[cfg(windows)]
        let view: Box<dyn View> = super::editor_win::build(text, notice, tx);
        #[cfg(not(windows))]
        let view: Box<dyn View> = Box::new(build_fltk(text, notice, tx));
        view.set_clean();
        let e = Editor {
            view,
            rx,
            sys: sys.clone(),
            h: None,
            path: RefCell::new(path.to_owned()),
            entry: RefCell::new(entry),
            stamp: Cell::new(None),
            read_only: notice.is_some(),
            titled_dirty: Cell::new(false),
            shown_at: Cell::new((0, 0)),
            find: RefCell::new((String::new(), String::new(), false)),
            me: RefCell::new(std::rc::Weak::new()),
        };
        e.title();
        e.place();
        e
    }

    /// The window as a screenshot view; the window stays for the capture,
    /// which is taken later.
    pub fn into_view(self) -> qsa_ui::goldens::View {
        let v = self.view.view();
        std::mem::forget(self);
        v
    }

    fn parent(&self) -> Option<&dyn Owner> {
        Some(self.view.owner())
    }

    fn dirty(&self) -> bool {
        self.view.changed()
    }

    fn title(&self) {
        let p = self.path.borrow();
        let dirty = self.dirty();
        self.titled_dirty.set(dirty);
        let star = if dirty { "*" } else { "" };
        let ro = if self.read_only { " (read-only)" } else { "" };
        self.view.set_title(&format!(
            "{star}{p}{ro} - {} - {}",
            super::FUNCTION,
            self.sys.name
        ));
    }

    /// The line and column on the status bar.
    fn place(&self) {
        let at = self.view.cursor_line_col();
        if at == self.shown_at.get() {
            return;
        }
        self.shown_at.set(at);
        let (l, c) = at;
        let e = self.entry.borrow();
        self.view
            .set_status(&format!("Ln {l}, Col {c}    CCSID {}", e.ccsid));
    }

    fn report(&self, text: &str) {
        self.view.set_message(text);
    }

    fn call<T: Send>(&self, f: impl FnOnce(&mut Client) -> T + Send) -> Option<T> {
        let h = self.h.as_ref()?;
        Some(qap::busy(|| f(&mut qap::lock(h))))
    }

    fn failed(&self, e: &Error) {
        let x = qap::explain(&self.sys, e);
        self.report(&x.line());
        qap::show(self.parent(), &x);
    }

    fn pump(&self) -> bool {
        while let Some(a) = self.rx.recv() {
            self.act(a);
            if !self.view.shown() {
                return false;
            }
        }
        self.place();
        if self.titled_dirty.get() != self.dirty() {
            self.title();
        }
        self.view.shown()
    }

    fn act(&self, a: Act) {
        match a {
            Act::Save => {
                self.save();
            }
            Act::SaveAs => {
                self.save_as();
            }
            Act::Reload => {
                if self.dirty() && !self.ask_discard() {
                    return;
                }
                self.reload();
            }
            Act::Close => {
                if self.dirty() && !self.read_only {
                    let path = self.path.borrow().clone();
                    match MessageBox::new(
                        "Edit",
                        &format!("Save the changes to {path} on the system?"),
                    )
                    .buttons(&["Save", "Don't Save", "Cancel"], 0, 2)
                    .run(self.parent())
                    {
                        0 if !self.save() => return,
                        0 | 1 => {}
                        _ => return,
                    }
                }
                self.view.hide();
            }
            Act::Undo => self.view.undo(),
            Act::Cut => self.view.cut(),
            Act::Copy => self.view.copy(),
            Act::Paste => self.view.paste(),
            Act::SelectAll => self.view.select_all(),
            Act::Find => self.find_dialog(false),
            Act::Replace => self.find_dialog(true),
            Act::FindNext => {
                if !self.find_next() {
                    self.find_dialog(false);
                }
            }
        }
    }

    fn ask_discard(&self) -> bool {
        MessageBox::new(
            "Edit",
            "Your changes are not saved. Read the system's file again and lose them?",
        )
        .buttons(&["Reload", "Cancel"], 1, 1)
        .run(self.parent())
            == 0
    }

    /// Reads the system's file again.
    fn reload(&self) {
        let path = self.path.borrow().clone();
        match self.call(move |c| load(c, &path)) {
            Some(Ok(Loaded::Text {
                text, entry, stamp, ..
            })) => {
                let pos = self.view.cursor().min(text.len());
                let pos = (0..=pos)
                    .rev()
                    .find(|&i| text.is_char_boundary(i))
                    .unwrap_or(0);
                self.view.set_text(&text);
                self.view.select(pos, pos);
                *self.entry.borrow_mut() = entry;
                self.stamp.set(Some(stamp));
                self.view.set_clean();
                self.title();
                self.report("Read again from the system.");
            }
            Some(Ok(Loaded::TooLarge(m))) => {
                self.report(&m.to_string());
                msgdetails::show_message(self.parent(), &m);
            }
            Some(Err(e)) => self.failed(&e),
            None => {}
        }
    }

    /// Saves to the file it came from; true when saved.
    fn save(&self) -> bool {
        if self.read_only {
            return false;
        }
        let path = self.path.borrow().clone();
        let opened = self.stamp.get();
        let p = path.clone();
        let now = match self.call(move |c| c.checked(&p)) {
            Some(Ok((_, _, s))) => Some(s),
            Some(Err(e)) if e.status() == Some(QapStatus::NotFound) => None,
            Some(Err(e)) => {
                self.failed(&e);
                return false;
            }
            None => return false,
        };
        if now.is_some_and(|s| Some(s) != opened) {
            let m = qsa_msg::message(id::CHANGED_ON_SYSTEM, &[&path]);
            crate::log!("{m}");
            match changed_prompt(&m).run(self.parent()) {
                0 => {}
                1 => {
                    self.reload();
                    return false;
                }
                _ => return false,
            }
        }
        let text = self.view.text();
        let ccsid = self.entry.borrow().ccsid;
        let mode = if now.is_some() {
            WriteMode::Replace
        } else {
            WriteMode::Create
        };
        let p = path.clone();
        match self.call(move |c| save(c, &p, &text, mode, ccsid)) {
            Some(Ok((e, s))) => {
                let size = e.size;
                *self.entry.borrow_mut() = e;
                self.stamp.set(Some(s));
                self.view.set_clean();
                self.title();
                self.report(&format!(
                    "Saved {path}: {} in CCSID {ccsid}.",
                    super::model::bytes_text(size)
                ));
                true
            }
            Some(Err(e)) => {
                self.failed(&e);
                false
            }
            None => false,
        }
    }

    /// Saves to a new path, in a CCSID chosen for it; the editor goes on
    /// with that file.
    fn save_as(&self) -> bool {
        let cur = self.path.borrow().clone();
        let Some(path) = InputBox::new("Save As", "Path on the system:")
            .value(&cur)
            .run(self.parent())
        else {
            return false;
        };
        let path = super::normal(path.trim());
        let ccsid_now = self.entry.borrow().ccsid;
        let default = if ccsid_now == ifs::BINARY {
            ifs::UTF8
        } else {
            ccsid_now
        };
        let Some(ccsid) = InputBox::new("Save As", "CCSID of the new file (1208 for UTF-8):")
            .value(&default.to_string())
            .run(self.parent())
            .and_then(|s| super::queue::ccsid_of(&s))
        else {
            return false;
        };
        let text = self.view.text();
        let (p, t) = (path.clone(), text.clone());
        let r = match self.call(move |c| save(c, &p, &t, WriteMode::Create, ccsid)) {
            Some(Err(e)) if e.status() == Some(QapStatus::Exists) => {
                let m = qsa_msg::message(
                    id::ALREADY_EXISTS,
                    &[ifs::file_name(&path), ifs::parent(&path)],
                );
                if msgdetails::ask_message(self.parent(), &m, &["Replace", "Cancel"]) != 0 {
                    return false;
                }
                let p = path.clone();
                self.call(move |c| save(c, &p, &text, WriteMode::Replace, ccsid))
            }
            r => r,
        };
        match r {
            Some(Ok((e, s))) => {
                *self.path.borrow_mut() = path.clone();
                *self.entry.borrow_mut() = e;
                self.stamp.set(Some(s));
                self.view.set_clean();
                self.shown_at.set((0, 0));
                self.title();
                self.report(&format!("Saved as {path}."));
                true
            }
            Some(Err(e)) => {
                self.failed(&e);
                false
            }
            None => false,
        }
    }

    /// Selects the next match of what Find looks for, from the cursor,
    /// round to the start; false when there is none.
    fn find_next(&self) -> bool {
        let (what, _, case) = self.find.borrow().clone();
        if what.is_empty() {
            return false;
        }
        let text = self.view.text();
        let from = self.view.cursor();
        let hit = search(&text, from, &what, case).or_else(|| search(&text, 0, &what, case));
        match hit {
            Some(at) => {
                self.view.select(at, at + what.len());
                true
            }
            None => {
                self.report(&format!("\"{what}\" is not in the text."));
                true
            }
        }
    }

    /// What Find's dialog asked for: 1 Find Next, 2 Replace, 3 Replace All.
    fn find_action(&self, n: u8) {
        match n {
            1 => {
                self.find_next();
            }
            2 => self.replace_one(),
            3 => {
                let n = self.replace_all();
                self.report(&format!("{n} replaced."));
            }
            _ => {}
        }
    }

    /// Find, or Find and Replace.
    fn find_dialog(&self, replace: bool) {
        #[cfg(windows)]
        {
            let me = self.me.borrow().clone();
            let act: FindAct = Rc::new(move |n, fields| {
                if let Some(e) = me.upgrade() {
                    *e.find.borrow_mut() = fields;
                    e.find_action(n);
                }
            });
            let start = self.find.borrow().clone();
            let last = super::editor_win::find_dialog(self.parent(), replace, start, act);
            *self.find.borrow_mut() = last;
        }
        #[cfg(not(windows))]
        self.find_dialog_fltk(replace);
    }

    #[cfg(not(windows))]
    fn find_dialog_fltk(&self, replace: bool) {
        let (what, with, case) = self.find.borrow().clone();
        let (w, h) = (420, if replace { 150 } else { 118 });
        let mut win = Window::new(0, 0, w, h, None);
        crate::help::attach(&mut win, crate::help::topic::INTEGRATED_FILE_SYSTEM);
        win.set_label(if replace { "Replace" } else { "Find" });
        win.set_color(colors::FACE);
        win.make_modal(true);
        let fh = theme::FIELD_H;
        let l = controls::label(12, 12, 90, fh, "Find what:");
        let _ = l;
        let mut find = controls::field(102, 12, 200, fh);
        find.set_value(&what);
        let mut repl = controls::field(102, 44, 200, fh);
        repl.set_value(&with);
        if replace {
            controls::label(12, 44, 90, fh, "Replace with:");
        } else {
            repl.hide();
        }
        let case_b = controls::check(12, h - 64, 200, 20, "Match case");
        case_b.set_checked(case);
        let (bw, bh) = (100, theme::BUTTON_H);
        let chosen = Rc::new(Cell::new(0u8));
        let mut buttons = vec![("Find Next", 1u8)];
        if replace {
            buttons.push(("Replace", 2));
            buttons.push(("Replace All", 3));
        }
        buttons.push(("Close", 9));
        for (i, (label, n)) in buttons.iter().enumerate() {
            let mut b = if i == 0 {
                controls::default_button(w - bw - 12, 12 + i as i32 * (bh + 4), bw, bh, label)
            } else {
                controls::button(w - bw - 12, 12 + i as i32 * (bh + 4), bw, bh, label)
            };
            let c = Rc::clone(&chosen);
            let n = *n;
            b.set_callback(move |_| c.set(n));
        }
        win.end();
        {
            let c = Rc::clone(&chosen);
            win.set_callback(move |_| c.set(9));
        }
        qsa_ui::propdialog::center_on(&mut win, self.parent());
        win.show();
        loop {
            chosen.set(0);
            while chosen.get() == 0 && win.shown() {
                qsa_ui::rt::wait();
            }
            *self.find.borrow_mut() = (find.value(), repl.value(), case_b.is_checked());
            match chosen.get() {
                n @ 1..=3 => self.find_action(n),
                _ => break,
            }
        }
        win.hide();
    }

    /// Replaces the selection when it is a match, then finds the next.
    fn replace_one(&self) {
        let (what, with, case) = self.find.borrow().clone();
        if let Some((s, e)) = self.view.selection() {
            let text = self.view.text();
            let sel = text.get(s..e).unwrap_or_default();
            let same = if case {
                sel == what
            } else {
                sel.to_lowercase() == what.to_lowercase()
            };
            if same {
                self.view.replace(s, e, &with);
                let at = s + with.len();
                self.view.select(at, at);
            }
        }
        self.find_next();
    }

    /// Replaces every match; how many.
    fn replace_all(&self) -> usize {
        let (what, with, case) = self.find.borrow().clone();
        if what.is_empty() {
            return 0;
        }
        let text = self.view.text();
        let mut hits = Vec::new();
        let mut at = 0;
        while let Some(hit) = search(&text, at, &what, case) {
            hits.push(hit);
            at = hit + what.len();
        }
        // From the last, so that the places before stay where they are.
        for &hit in hits.iter().rev() {
            self.view.replace(hit, hit + what.len(), &with);
        }
        hits.len()
    }
}

/// `QAD8011` with Overwrite, Reload and Cancel.
pub fn changed_prompt(m: &Message) -> MessageBox {
    msgdetails::ask_message_box(m, &["Overwrite", "Reload", "Cancel"])
}

thread_local! {
    static EDITORS: RefCell<Vec<Rc<Editor>>> = const { RefCell::new(Vec::new()) };
}

/// What an Edit asked for that the window does: download a file too
/// large to edit.
pub enum Asked {
    Nothing,
    Download,
}

/// Edit: opens `path` in an editor, reading it on `h`'s shared connection.
pub fn open(parent: Option<&dyn Owner>, h: &Handle, sys: &System, path: &str) -> Asked {
    let p = path.to_owned();
    let loaded = qap::busy(|| load(&mut *qap::lock(h), &p));
    let (text, entry, stamp, notice) = match loaded {
        Ok(Loaded::Text {
            text,
            entry,
            stamp,
            read_only,
        }) => (text, entry, stamp, read_only),
        Ok(Loaded::TooLarge(m)) => {
            crate::log!("{m}");
            return match msgdetails::ask_message(parent, &m, &["Download...", "Cancel"]) {
                0 => Asked::Download,
                _ => Asked::Nothing,
            };
        }
        Err(e) => {
            qap::show(parent, &qap::explain(sys, &e));
            return Asked::Nothing;
        }
    };
    if let Some(m) = &notice {
        crate::log!("{m}");
    }
    let mut e = Editor::build(sys, path, &text, entry, notice.as_ref());
    e.h = Some(h.clone());
    e.stamp.set(Some(stamp));
    let e = Rc::new(e);
    *e.me.borrow_mut() = Rc::downgrade(&e);
    e.view.show(parent);
    e.view.focus();
    EDITORS.with(|v| v.borrow_mut().push(e));
    tick();
    Asked::Nothing
}

fn tick() {
    thread_local! { static TICKING: Cell<bool> = const { Cell::new(false) }; }
    if TICKING.with(|t| t.replace(true)) {
        return;
    }
    qsa_ui::rt::every(0.05, move || {
        let mut again = false;
        let editors: Vec<Rc<Editor>> = EDITORS.with(|v| v.borrow().clone());
        let open: Vec<bool> = editors.iter().map(|e| e.pump()).collect();
        EDITORS.with(|v| {
            let mut i = 0;
            v.borrow_mut().retain(|_| {
                let keep = open.get(i).copied().unwrap_or(true);
                i += 1;
                keep
            });
        });
        if EDITORS.with(|v| !v.borrow().is_empty()) {
            again = true;
        } else {
            TICKING.with(|t| t.set(false));
        }
        again
    });
}

/// Whether any editor is open.
pub fn any_open() -> bool {
    EDITORS.with(|v| v.borrow().iter().any(|e| e.view.shown()))
}

/// Open: a read-only copy of `path` in this process's temporary folder,
/// handed to the desktop's default application; removed when the program
/// ends. The copy's path.
pub fn open_copy(h: &Handle, path: &str) -> Result<PathBuf, String> {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let dir = crate::splf::output::temporary_dir()
        .join("ifs")
        .join(SEQ.fetch_add(1, Ordering::SeqCst).to_string());
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let local = dir.join(ifs::file_name(path));
    let p = path.to_owned();
    let l = local.clone();
    qap::busy(move || {
        let mut file = std::fs::File::create(&l).map_err(|e| e.to_string())?;
        let mut c = qap::lock(h);
        ifs::read(
            |r| c.request(Op::ReadFile, r),
            &p,
            ReadOptions::default(),
            &mut file,
            |_| {},
            &AtomicBool::new(false),
        )
        .map_err(|e| match e.server_message() {
            Some(m) => format!("{}: {}", m.id, m.text),
            None => e.to_string(),
        })?;
        drop(file);
        let mut perm = std::fs::metadata(&l)
            .map_err(|e| e.to_string())?
            .permissions();
        perm.set_readonly(true);
        std::fs::set_permissions(&l, perm).map_err(|e| e.to_string())
    })?;
    crate::shell::open(&local);
    Ok(local)
}

#[cfg(test)]
mod tests {
    #[cfg_attr(windows, allow(unused_imports))]
    use super::*;

    #[cfg(not(windows))]
    #[test]
    fn binary_files_and_places() {
        assert!(is_binary(65535, b"text"));
        assert!(is_binary(1208, b"a\0b"));
        assert!(!is_binary(37, b"\xC1\xC2"));
        assert_eq!(
            hex_dump(&[0x00, 0x0E, 0xFF, 0x0F, 0x41, 0x80, 0xC1]),
            "00000000  00 0E FF 0F 41 80 C1                              ....A..\n"
        );
        assert_eq!(
            hex_dump(&[b'a'; 17]).lines().nth(1).unwrap(),
            "00000010  61                                                a"
        );
        let mut b = TextBuffer::default();
        b.set_text("ab\nc\u{e4}d\n");
        assert_eq!(line_column(&b, 0), (1, 1));
        assert_eq!(line_column(&b, 3), (2, 1));
        // After c and the two bytes of ä: column 3 in characters.
        assert_eq!(line_column(&b, 6), (2, 3));
    }
}
