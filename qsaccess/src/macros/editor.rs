// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The Macro editor: the macro's name, description and screen size, and a
//! table of its steps with Add, Edit, Remove, Move Up and Move Down. A
//! step that waits for text can take its row and column from a click on a
//! live session's screen.
//!
//! What the editor does is [`Editor`]'s on every platform; what shows it
//! is a [`View`], and the Step dialog is run by [`edit_step`]: on Windows
//! with the common controls (`editor_win`), elsewhere with FLTK.

use qsa_ui::Owner;
use qsa_ui::chan;
#[cfg(not(windows))]
use qsa_ui::chan::Emit;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

#[cfg(not(windows))]
use fltk::button::Button;
#[cfg(not(windows))]
use fltk::button::CheckButton;
#[cfg(not(windows))]
use fltk::input::Input;
#[cfg(not(windows))]
use fltk::input::IntInput;
#[cfg(not(windows))]
use fltk::menu::Choice;
#[cfg(not(windows))]
use fltk::prelude::*;
#[cfg(not(windows))]
use fltk::window::Window;
use qsa_config::keymap::FUNCTIONS;
use qsa_config::qsm::{Action, DEFAULT_TIMEOUT_MS, MacroFile, Step};
use qsa_config::settings::ScreenSize;
#[cfg(not(windows))]
use qsa_ui::controls;
#[cfg(not(windows))]
use qsa_ui::controls::Switch;
use qsa_ui::listtable::Cell;
#[cfg(not(windows))]
use qsa_ui::listtable::ListTable;
#[cfg(not(windows))]
use qsa_ui::propdialog::center_on;
use qsa_ui::statusbar::Status;
#[cfg(not(windows))]
use qsa_ui::statusbar::StatusLine;
#[cfg(not(windows))]
use qsa_ui::theme;
#[cfg(not(windows))]
use qsa_ui::theme::colors;
use qsa_ui::{Glyph, MessageBox};

use crate::files;

/// Window width.
pub const W: i32 = 560;
/// Window height.
pub const H: i32 = 440;

/// The rows of the step table.
pub fn rows(m: &MacroFile) -> Vec<Vec<Cell>> {
    m.steps
        .iter()
        .enumerate()
        .map(|(i, s)| {
            vec![
                Cell::from((i + 1).to_string()),
                Cell::from(s.action.describe()),
            ]
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Req {
    Add,
    Edit,
    Remove,
    Up,
    Down,
    Save,
    SaveAs,
    Close,
}

/// What the logic asks of the window.
pub(crate) trait View {
    fn owner(&self) -> &dyn Owner;
    fn shown(&self) -> bool;
    fn show(&self, parent: Option<&dyn Owner>);
    fn hide(&self);
    fn set_title(&self, text: &str);
    fn name(&self) -> String;
    fn set_name(&self, text: &str);
    fn description(&self) -> String;
    /// Whether 27 x 132 is chosen (else 24 x 80).
    fn wide(&self) -> bool;
    fn set_rows(&self, rows: Vec<Vec<Cell>>);
    fn selected(&self) -> Option<usize>;
    /// Selects `row`; the buttons for one step are on when there is one.
    fn select(&self, row: Option<usize>);
    fn set_status(&self, text: &str, status: Status);
    fn view(&self) -> qsa_ui::goldens::View;
}

/// One Macro editor window.
pub struct Editor {
    view: Box<dyn View>,
    rx: chan::Receiver<Req>,
    file: RefCell<Option<PathBuf>>,
    doc: RefCell<MacroFile>,
    /// The macro as it was opened or last saved: what Close compares with.
    saved: RefCell<MacroFile>,
}

/// The editor drawn with FLTK (every platform but Windows).
#[cfg(not(windows))]
struct FltkView {
    window: Window,
    list: ListTable,
    name: Input,
    description: Input,
    size: Choice,
    status: StatusLine,
    one: Vec<Switch>,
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
        let mut w = self.window.clone();
        center_on(&mut w, parent);
        qsa_ui::propdialog::show_placed(&mut w);
    }

    fn hide(&self) {
        self.window.clone().hide();
    }

    fn set_title(&self, text: &str) {
        self.window.clone().set_label(text);
    }

    fn name(&self) -> String {
        self.name.value()
    }

    fn set_name(&self, text: &str) {
        self.name.clone().set_value(text);
    }

    fn description(&self) -> String {
        self.description.value()
    }

    fn wide(&self) -> bool {
        self.size.value() == 1
    }

    fn set_rows(&self, rows: Vec<Vec<Cell>>) {
        self.list.clone().set_rows(rows);
    }

    fn selected(&self) -> Option<usize> {
        self.list.selected()
    }

    fn select(&self, row: Option<usize>) {
        self.list.clone().select(row);
        for s in &self.one {
            s.set_enabled(row.is_some());
        }
    }

    fn set_status(&self, text: &str, status: Status) {
        self.status.clone().set(text, status);
    }

    fn view(&self) -> qsa_ui::goldens::View {
        self.window.clone().into()
    }
}

thread_local! {
    static EDITORS: RefCell<Vec<Rc<Editor>>> = const { RefCell::new(Vec::new()) };
}

fn title_for(m: &MacroFile, file: Option<&Path>) -> String {
    format!("Macro Editor - {}", m.display_name(file))
}

/// Builds an editor for `m` without showing it.
pub fn build(m: MacroFile, file: Option<PathBuf>) -> Rc<Editor> {
    let (tx, rx) = chan::channel::<Req>();
    let title = title_for(&m, file.as_deref());
    #[cfg(windows)]
    let view: Box<dyn View> = super::editor_win::build(&title, &m, tx);
    #[cfg(not(windows))]
    let view: Box<dyn View> = Box::new(build_fltk(&title, &m, tx));
    view.set_rows(rows(&m));
    view.select(if m.steps.is_empty() { None } else { Some(0) });
    let editor = Rc::new(Editor {
        view,
        rx,
        file: RefCell::new(file),
        saved: RefCell::new(m.clone()),
        doc: RefCell::new(m),
    });
    // As the fields give it back, so that an untouched macro compares equal.
    let shown = editor.current();
    *editor.saved.borrow_mut() = shown;
    editor
}

/// The FLTK editor titled `title` with `m`'s name, description and size;
/// its controls send `tx` their requests.
#[cfg(not(windows))]
fn build_fltk(title: &str, m: &MacroFile, tx: chan::Sender<Req>) -> FltkView {
    let mm = 10;
    let fh = theme::FIELD_H;
    let bw = theme::BUTTON_W + 10;
    let bh = theme::BUTTON_H;
    let mut window = Window::new(0, 0, W, H, None);
    crate::help::attach(&mut window, crate::help::topic::DISPLAY_5250);
    window.set_label(title);
    window.set_color(colors::FACE);
    window.size_range(460, 320, 0, 0);
    let lw = 86;
    let fw = W - 2 * mm - lw;
    controls::label(mm, mm, lw, fh, "Name:");
    let mut name = controls::field(mm + lw, mm, fw, fh);
    name.set_value(&m.info.name);
    controls::label(mm, mm + fh + 6, lw, fh, "Description:");
    let mut description = controls::field(mm + lw, mm + fh + 6, fw, fh);
    description.set_value(&m.info.description);
    controls::label(mm, mm + 2 * (fh + 6), lw, fh, "Screen size:");
    let mut size = controls::combo(mm + lw, mm + 2 * (fh + 6), 110, fh);
    size.add_choice("24 x 80|27 x 132");
    size.set_value(i32::from(m.info.screen_size == ScreenSize::S27x132));

    let top = mm + 3 * (fh + 6) + 4;
    let listw = W - 3 * mm - bw;
    let listh = H - top - mm - bh - 8;
    let mut list = ListTable::new(
        mm,
        top,
        listw,
        listh,
        &[("#", 34), ("Step", listw - 34 - 20)],
    );
    let bx = mm + listw + mm;
    let mut buttons = fltk::group::Group::new(bx, top, bw, listh, None);
    let mut y = top;
    let mut button = |label: &str, r: Req, gap: i32| -> Button {
        let mut b = controls::button(bx, y, bw, bh, label);
        b.emit_to(tx, r);
        y += bh + gap;
        b
    };
    button("Add...", Req::Add, 6);
    let mut edit = button("Edit...", Req::Edit, 6);
    let mut remove = button("Remove", Req::Remove, 18);
    let mut up = button("Move Up", Req::Up, 6);
    let mut down = button("Move Down", Req::Down, 6);
    buttons.end();
    buttons.make_resizable(false);
    let status = StatusLine::new(mm, H - mm - bh, W - 4 * mm - 3 * bw, bh);
    let mut save = controls::default_button(W - 3 * bw - 2 * 6 - mm, H - mm - bh, bw, bh, "Save");
    save.emit_to(tx, Req::Save);
    let mut save_as = controls::button(W - 2 * bw - 6 - mm, H - mm - bh, bw, bh, "Save As...");
    save_as.emit_to(tx, Req::SaveAs);
    let mut close = controls::button(W - bw - mm, H - mm - bh, bw, bh, "Close");
    close.emit_to(tx, Req::Close);
    window.end();
    window.resizable(list.table());
    window.set_callback(move |_| tx.send(Req::Close));
    list.on_activate(move |sel| {
        if sel.is_some() {
            tx.send(Req::Edit);
        }
    });
    let one = vec![
        Switch::for_button(&mut edit),
        Switch::for_button(&mut remove),
        Switch::for_button(&mut up),
        Switch::for_button(&mut down),
    ];
    {
        let one = one.clone();
        list.on_select(move |sel| {
            for s in &one {
                s.set_enabled(sel.is_some());
            }
        });
    }
    FltkView {
        window,
        list,
        name,
        description,
        size,
        status,
        one,
    }
}

/// Opens a macro file in a new editor window.
pub fn open(path: &Path, parent: Option<&dyn Owner>) {
    match MacroFile::load(path) {
        Ok(m) => show(m, Some(path.to_owned()), parent),
        Err(e) => {
            let m = e.message(path);
            crate::log!("{m}");
            qsa_ui::msgdetails::show_message(parent, &m);
        }
    }
}

/// Shows an editor for `m`.
pub fn show(m: MacroFile, file: Option<PathBuf>, parent: Option<&dyn Owner>) {
    let e = build(m, file);
    e.view.show(parent);
    EDITORS.with(|v| v.borrow_mut().push(e));
}

/// Handles every editor's requests; forgets closed ones. Called by the main
/// loop after each wait.
pub fn pump() {
    let all: Vec<Rc<Editor>> = EDITORS.with(|v| v.borrow().clone());
    for e in &all {
        while let Some(r) = e.rx.recv() {
            e.handle(r);
        }
    }
    EDITORS.with(|v| v.borrow_mut().retain(|e| e.view.shown()));
}

/// Closes every editor without asking: the program was told to quit.
/// Unsaved changes are lost.
pub fn close_all() {
    for e in EDITORS.with(|v| v.borrow_mut().drain(..).collect::<Vec<_>>()) {
        e.view.hide();
    }
}

/// Whether any editor is open.
pub fn any_open() -> bool {
    EDITORS.with(|v| v.borrow().iter().any(|e| e.view.shown()))
}

impl Editor {
    fn current(&self) -> MacroFile {
        let mut m = self.doc.borrow().clone();
        m.info.name = self.view.name().trim().to_owned();
        m.info.description = self.view.description().trim().to_owned();
        m.info.screen_size = if self.view.wide() {
            ScreenSize::S27x132
        } else {
            ScreenSize::S24x80
        };
        m
    }

    fn refill(&self, select: Option<usize>) {
        let m = self.doc.borrow().clone();
        self.view.set_rows(rows(&m));
        self.view.select(select.filter(|&i| i < m.steps.len()));
    }

    fn handle(&self, r: Req) {
        let sel = self.view.selected();
        match r {
            Req::Add => {
                let size = self.current().info.screen_size;
                let blank = Step::new(Action::WaitUnlock {
                    timeout_ms: DEFAULT_TIMEOUT_MS,
                });
                if let Some(step) = edit_step(self.view.owner(), "Add Step", &blank, size) {
                    let at = sel.map_or(self.doc.borrow().steps.len(), |i| i + 1);
                    self.doc.borrow_mut().steps.insert(at, step);
                    self.refill(Some(at));
                }
            }
            Req::Edit => {
                let Some(i) = sel else { return };
                let size = self.current().info.screen_size;
                let old = self.doc.borrow().steps[i].clone();
                if let Some(step) = edit_step(self.view.owner(), "Edit Step", &old, size) {
                    self.doc.borrow_mut().steps[i] = step;
                    self.refill(Some(i));
                }
            }
            Req::Remove => {
                let Some(i) = sel else { return };
                self.doc.borrow_mut().steps.remove(i);
                let n = self.doc.borrow().steps.len();
                self.refill(if n == 0 { None } else { Some(i.min(n - 1)) });
            }
            Req::Up => {
                if let Some(i) = sel.filter(|&i| i > 0) {
                    self.doc.borrow_mut().steps.swap(i - 1, i);
                    self.refill(Some(i - 1));
                }
            }
            Req::Down => {
                let n = self.doc.borrow().steps.len();
                if let Some(i) = sel.filter(|&i| i + 1 < n) {
                    self.doc.borrow_mut().steps.swap(i, i + 1);
                    self.refill(Some(i + 1));
                }
            }
            Req::Save => {
                self.save();
            }
            Req::SaveAs => {
                self.save_as();
            }
            Req::Close => self.close(),
        }
    }

    /// Types `name` into the Name field.
    pub fn set_name(&self, name: &str) {
        self.view.set_name(name);
    }

    /// Selects step `i` (screenshots).
    pub fn select(&self, i: usize) {
        self.view.select(Some(i));
    }

    /// The editor as a screenshot view.
    pub fn view(&self) -> qsa_ui::goldens::View {
        self.view.view()
    }

    /// Whether the macro differs from what was opened or last saved. A
    /// macro that has no file yet (one just recorded, or new) is unsaved as
    /// soon as it has a step.
    pub fn changed(&self) -> bool {
        let now = self.current();
        let never_saved = self.file.borrow().is_none() && !now.steps.is_empty();
        never_saved || now != *self.saved.borrow()
    }

    /// Close: asks first when there are unsaved changes. Save that fails
    /// or is cancelled leaves the editor open.
    fn close(&self) {
        if self.changed() {
            let name = self.current().display_name(self.file.borrow().as_deref());
            match unsaved_box(&name).run(Some(self.view.owner())) {
                0 => {
                    if !self.save() {
                        return;
                    }
                }
                1 => {}
                _ => return,
            }
        }
        self.view.hide();
    }

    /// Save: to the macro's file, or Save As for one that has none. True
    /// when it was saved.
    fn save(&self) -> bool {
        let file = self.file.borrow().clone();
        match file {
            Some(p) => self.save_to(&p),
            None => self.save_as(),
        }
    }

    fn save_as(&self) -> bool {
        let m = self.current();
        let name = files::file_name_for(&m.display_name(None), qsa_config::qsm::EXTENSION);
        let dir = self
            .file
            .borrow()
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_owned)
            .unwrap_or_else(files::sessions_dir);
        let Some(p) = files::choose_save_in(&dir, "Save Macro As", files::MACRO_PATTERN, &name)
        else {
            return false;
        };
        self.save_to(&files::with_extension(p, qsa_config::qsm::EXTENSION))
    }

    fn save_to(&self, path: &Path) -> bool {
        let m = self.current();
        for (i, s) in m.steps.iter().enumerate() {
            if let Err(e) = MacroFile::check_step(s, m.info.screen_size) {
                self.view
                    .set_status(&format!("Step {}: {e}.", i + 1), Status::Error);
                self.view.select(Some(i));
                return false;
            }
        }
        match m.save(path) {
            Ok(()) => {
                *self.doc.borrow_mut() = m.clone();
                *self.saved.borrow_mut() = m.clone();
                *self.file.borrow_mut() = Some(path.to_owned());
                self.view.set_title(&title_for(&m, Some(path)));
                self.view
                    .set_status(&format!("Saved to {}.", path.display()), Status::Neutral);
                crate::log!("macro saved to {}", path.display());
                true
            }
            Err(e) => {
                MessageBox::new(
                    "Macro Editor",
                    &format!("{} could not be written: {e}", path.display()),
                )
                .glyph(Glyph::Cross)
                .run(Some(self.view.owner()));
                false
            }
        }
    }
}

/// What Close asks when the macro has unsaved changes: Save, Don't Save or
/// Cancel (which is also Escape).
pub fn unsaved_box(name: &str) -> MessageBox {
    MessageBox::new(
        "Macro Editor",
        &format!("Save the changes to {name}?\n\nIf you do not save them, they are lost."),
    )
    .buttons(&["Save", "Don't Save", "Cancel"], 0, 2)
}

/// The kinds of step, in the order the Step dialog lists them.
pub(crate) const KINDS: [&str; 6] = [
    "Type text",
    "Press a key",
    "Wait for the keyboard",
    "Wait for text on the screen",
    "Pause",
    "Ask for a value",
];

/// Which fields each kind of step uses, by the kind's place in [`KINDS`]:
/// the text, the key, the row and column, the time and Hide.
pub(crate) const TEXT_KINDS: &[usize] = &[0, 3, 5];
pub(crate) const KEY_KINDS: &[usize] = &[1];
pub(crate) const POSITION_KINDS: &[usize] = &[3];
pub(crate) const TIME_KINDS: &[usize] = &[2, 3, 4];
pub(crate) const HIDDEN_KINDS: &[usize] = &[5];

fn kind_of(a: &Action) -> usize {
    match a {
        Action::Type { .. } => 0,
        Action::Key { .. } => 1,
        Action::WaitUnlock { .. } => 2,
        Action::WaitText { .. } => 3,
        Action::Pause { .. } => 4,
        Action::Prompt { .. } => 5,
    }
}

/// What the Step dialog's fields hold, as typed.
#[derive(Clone, Debug, Default)]
pub(crate) struct Fields {
    pub kind: usize,
    pub text: String,
    /// The key's place in [`FUNCTIONS`].
    pub key: usize,
    pub row: String,
    pub col: String,
    pub ms: String,
    pub hidden: bool,
}

impl Fields {
    /// The fields for `step`.
    pub fn of(step: &Step) -> Fields {
        let mut f = Fields {
            kind: kind_of(&step.action),
            hidden: true,
            ..Fields::default()
        };
        match &step.action {
            Action::Type { text } => f.text.clone_from(text),
            Action::Key { key } => {
                f.key = FUNCTIONS.iter().position(|(n, _)| n == key).unwrap_or(0);
            }
            Action::WaitUnlock { timeout_ms } => f.ms = timeout_ms.to_string(),
            Action::WaitText {
                row,
                col,
                text,
                timeout_ms,
            } => {
                f.row = row.to_string();
                f.col = col.to_string();
                f.text.clone_from(text);
                f.ms = timeout_ms.to_string();
            }
            Action::Pause { ms } => f.ms = ms.to_string(),
            Action::Prompt { label, hidden } => {
                f.text.clone_from(label);
                f.hidden = *hidden;
            }
        }
        if f.ms.is_empty() {
            f.ms = DEFAULT_TIMEOUT_MS.to_string();
        }
        f
    }

    /// The step entered, or what is wrong with it.
    pub fn read(&self, extra: &qsa_config::doc::Extra) -> Result<Step, String> {
        let num = |v: &str, what: &str| -> Result<u32, String> {
            v.trim()
                .parse::<u32>()
                .map_err(|_| format!("Enter a whole number for {what}."))
        };
        let action = match self.kind {
            0 => Action::Type {
                text: self.text.clone(),
            },
            1 => Action::Key {
                key: FUNCTIONS
                    .get(self.key)
                    .map_or("Enter", |(n, _)| n)
                    .to_owned(),
            },
            2 => Action::WaitUnlock {
                timeout_ms: num(&self.ms, "the time")?,
            },
            3 => Action::WaitText {
                row: num(&self.row, "the row")?.min(255) as u8,
                col: num(&self.col, "the column")?.min(255) as u8,
                text: self.text.clone(),
                timeout_ms: num(&self.ms, "the time")?,
            },
            4 => Action::Pause {
                ms: num(&self.ms, "the time")?,
            },
            _ => Action::Prompt {
                label: self.text.trim().to_owned(),
                hidden: self.hidden,
            },
        };
        Ok(Step {
            action,
            extra: extra.clone(),
        })
    }

    /// The step entered, checked for a screen of `size`; what is wrong with
    /// it as a sentence otherwise.
    pub fn checked(
        &self,
        extra: &qsa_config::doc::Extra,
        size: ScreenSize,
    ) -> Result<Step, String> {
        self.read(extra).and_then(|s| {
            MacroFile::check_step(&s, size).map(|()| s).map_err(|e| {
                let mut e = e;
                if let Some(c) = e.get_mut(0..1) {
                    c.make_ascii_uppercase();
                }
                format!("{e}.")
            })
        })
    }

    /// A position picked from a session's screen, and the word there when
    /// the text is empty.
    pub fn picked(&mut self, row: usize, col: usize, word: &str) {
        self.row = row.to_string();
        self.col = col.to_string();
        if self.text.is_empty() {
            word.clone_into(&mut self.text);
        }
    }
}

/// The FLTK Step dialog's fields.
#[derive(Clone)]
#[cfg(not(windows))]
struct StepForm {
    kind: Choice,
    text: Input,
    key: Choice,
    row: IntInput,
    col: IntInput,
    ms: IntInput,
    hidden: CheckButton,
    switches: Vec<(Switch, &'static [usize])>,
    pick: Switch,
}

#[cfg(not(windows))]
fn int_field(x: i32, y: i32, w: i32) -> IntInput {
    let mut i = IntInput::new(x, y, w, theme::FIELD_H, None);
    i.set_frame(fltk::enums::FrameType::DownBox);
    i.set_color(colors::WINDOW);
    i.set_text_size(theme::UI_SIZE);
    i.set_selection_color(colors::SELECTION);
    i
}

#[cfg(not(windows))]
impl StepForm {
    fn show_kind(&self) {
        let k = self.kind.value().max(0) as usize;
        for (s, kinds) in &self.switches {
            s.set_enabled(kinds.contains(&k));
        }
        self.pick.set_enabled(POSITION_KINDS.contains(&k));
    }

    fn fields(&self) -> Fields {
        Fields {
            kind: self.kind.value().max(0) as usize,
            text: self.text.value(),
            key: self.key.value().max(0) as usize,
            row: self.row.value(),
            col: self.col.value(),
            ms: self.ms.value(),
            hidden: self.hidden.is_checked(),
        }
    }

    fn set_position(&self, f: &Fields) {
        self.row.clone().set_value(&f.row);
        self.col.clone().set_value(&f.col);
        self.text.clone().set_value(&f.text);
    }
}

/// Builds the FLTK Step dialog for `step` without showing it.
#[cfg(not(windows))]
fn build_step(title: &str, step: &Step) -> (Window, StepForm, chan::Receiver<u8>) {
    let (tx, rx) = chan::channel::<u8>();
    let (w, h) = (430, 270);
    let m = 12;
    let fh = theme::FIELD_H;
    let lw = 104;
    let fw = w - 2 * m - lw;
    let f = Fields::of(step);
    let mut win = Window::new(0, 0, w, h, None);
    crate::help::attach(&mut win, crate::help::topic::DISPLAY_5250);
    win.set_label(title);
    win.set_color(colors::FACE);
    win.make_modal(true);
    let mut y = m;
    let mut row = |label: &str| {
        controls::label(m, y, lw, fh, label);
        let at = y;
        y += fh + 8;
        at
    };
    let at = row("Step:");
    let mut kind = controls::combo(m + lw, at, fw, fh);
    for k in KINDS {
        kind.add_choice(k);
    }
    kind.set_value(f.kind as i32);
    let at = row("Text or label:");
    let mut text = controls::field(m + lw, at, fw, fh);
    text.set_value(&f.text);
    let at = row("Key:");
    let mut key = controls::combo(m + lw, at, fw, fh);
    for (_, label) in FUNCTIONS {
        key.add_choice(&label.replace('/', "\\/"));
    }
    key.set_value(f.key as i32);
    let at = row("Row, column:");
    let mut r = int_field(m + lw, at, 50);
    r.set_value(&f.row);
    let mut c = int_field(m + lw + 56, at, 50);
    c.set_value(&f.col);
    let mut pick = controls::button(m + lw + 116, at, fw - 116, fh, "Pick from Screen...");
    pick.emit_to(tx, 2);
    let at = row("Time (ms):");
    let mut ms = int_field(m + lw, at, 90);
    ms.set_value(&f.ms);
    let at = row("");
    let mut hidden = controls::check(m + lw, at, fw, fh, "Hide what is typed");
    hidden.set_checked(f.hidden);
    let bw = theme::BUTTON_W;
    let bh = theme::BUTTON_H;
    let mut ok = controls::default_button(w - m - 2 * bw - 6, h - m - bh, bw, bh, "OK");
    ok.emit_to(tx, 1);
    let mut cancel = controls::button(w - m - bw, h - m - bh, bw, bh, "Cancel");
    cancel.emit_to(tx, 0);
    win.end();
    win.set_callback(move |_| tx.send(0));
    let form = StepForm {
        switches: vec![
            (Switch::for_input(&mut text), TEXT_KINDS),
            (Switch::for_choice(&mut key), KEY_KINDS),
            (Switch::for_input(&mut r), POSITION_KINDS),
            (Switch::for_input(&mut c), POSITION_KINDS),
            (Switch::for_input(&mut ms), TIME_KINDS),
            (Switch::for_button(&mut hidden), HIDDEN_KINDS),
        ],
        pick: Switch::for_button(&mut pick),
        kind: kind.clone(),
        text,
        key,
        row: r,
        col: c,
        ms,
        hidden,
    };
    form.show_kind();
    {
        let f = form.clone();
        kind.set_callback(move |_| f.show_kind());
    }
    (win, form, rx)
}

/// The Step dialog for `step` titled `title`, as a screenshot view.
pub fn step_view(title: &str, step: &Step) -> qsa_ui::goldens::View {
    #[cfg(windows)]
    return super::editor_win::step_view(title, step);
    #[cfg(not(windows))]
    build_step(title, step).0.into()
}

/// Runs the Step dialog over `parent`. `Some` with the step on OK.
fn edit_step(parent: &dyn Owner, title: &str, step: &Step, size: ScreenSize) -> Option<Step> {
    #[cfg(windows)]
    return super::editor_win::edit_step(parent, title, step, size);
    #[cfg(not(windows))]
    edit_step_fltk(parent, title, step, size)
}

#[cfg(not(windows))]
fn edit_step_fltk(parent: &dyn Owner, title: &str, step: &Step, size: ScreenSize) -> Option<Step> {
    let (mut win, form, rx) = build_step(title, step);
    center_on(&mut win, Some(parent));
    win.show();
    while win.shown() {
        qsa_ui::rt::wait();
        match rx.recv() {
            Some(1) => match form.fields().checked(&step.extra, size) {
                Ok(s) => {
                    win.hide();
                    return Some(s);
                }
                Err(e) => {
                    MessageBox::new(title, &e)
                        .glyph(Glyph::Cross)
                        .run(Some(&win));
                }
            },
            Some(2) => {
                win.hide();
                if let Some((r, c, word)) = crate::session::pick_position(Some(parent)) {
                    let mut f = form.fields();
                    f.picked(r, c, &word);
                    form.set_position(&f);
                }
                win.show();
            }
            Some(_) => win.hide(),
            None => {}
        }
    }
    None
}
