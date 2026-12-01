// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Session Manager: the session files (display, `.qsd`, and printer,
//! `.qsp`) in the Sessions folder and any other folders the user adds, with
//! New, Start, Edit, Copy, Rename, Delete, Add folder, Remove folder and
//! Refresh. A Type column and icon tell the kinds apart, and the list can
//! show one kind only.
//!
//! - It is a window of the one `qsaccess` process; each session it starts
//!   opens in a window of its own.
//! - Several rows can be selected, of either kind; Start opens them all,
//!   each in its own window. A double-click starts one.
//! - A click on a column header sorts by it; another click reverses.
//! - The folders are looked at every five seconds, and the list follows
//!   files added, changed or removed by anything else.
//!
//! What the window does is [`Manager`]'s on every platform; what shows it
//! is a [`View`]: on Windows a window of the common controls
//! (`manager_win`), elsewhere FLTK's ([`FltkView`]).

use qsa_ui::Owner;
use qsa_ui::chan;
#[cfg(not(windows))]
use qsa_ui::chan::Emit;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime};

#[cfg(not(windows))]
use fltk::button::Button;
#[cfg(not(windows))]
use fltk::prelude::*;
#[cfg(not(windows))]
use fltk::window::Window;
use qsa_config::qsd::{self, SessionFile};
use qsa_config::qsp::{self, PrinterFile};
use qsa_config::settings::same_path;
use qsa_msg::{Message, id};
#[cfg(not(windows))]
use qsa_ui::controls;
#[cfg(not(windows))]
use qsa_ui::controls::Switch;
use qsa_ui::listtable::Cell as LCell;
#[cfg(not(windows))]
use qsa_ui::listtable::ListTable;
use qsa_ui::statusbar::Status;
#[cfg(not(windows))]
use qsa_ui::statusbar::StatusLine;
#[cfg(not(windows))]
use qsa_ui::theme;
#[cfg(not(windows))]
use qsa_ui::theme::colors;
use qsa_ui::{Glyph, InputBox, MessageBox};

use crate::app::Shared;
use crate::session::props;
use crate::{files, localtime};

/// Window width.
pub const W: i32 = 860;
/// Window height.
pub const H: i32 = 440;
/// How often the folders are looked at.
pub const POLL: Duration = Duration::from_secs(5);

/// Column titles and widths.
pub const COLUMNS: [(&str, i32); 7] = [
    ("Title", 160),
    ("Type", 64),
    ("System", 120),
    ("Screen size", 78),
    ("Device name", 86),
    ("Last used", 112),
    ("Location", 120),
];

/// The Last used column, which sorts by time.
const LAST_USED: usize = 5;

/// A session file of either kind.
#[derive(Clone, Debug)]
pub enum Doc {
    Display(SessionFile),
    Printer(PrinterFile),
}

impl Doc {
    /// Reads a display or printer session file, by its extension.
    pub fn load(path: &Path) -> Result<Doc, String> {
        if is_printer(path) {
            PrinterFile::load(path).map(Doc::Printer)
        } else {
            SessionFile::load(path).map(Doc::Display)
        }
        .map_err(|e| e.to_string())
    }

    pub fn display_title(&self, path: Option<&Path>) -> String {
        match self {
            Doc::Display(f) => f.display_title(path),
            Doc::Printer(f) => f.display_title(path),
        }
    }

    pub fn set_title(&mut self, title: String) {
        match self {
            Doc::Display(f) => f.session.title = title,
            Doc::Printer(f) => f.printer.title = title,
        }
    }

    pub fn title_field(&self) -> &str {
        match self {
            Doc::Display(f) => &f.session.title,
            Doc::Printer(f) => &f.printer.title,
        }
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        match self {
            Doc::Display(f) => f.save(path),
            Doc::Printer(f) => f.save(path),
        }
    }
}

/// Whether `path` names a printer session file.
fn is_printer(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(qsp::EXTENSION))
}

/// What the list shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    All,
    Display,
    Printer,
}

impl Filter {
    pub const CHOICES: [(Filter, &str); 3] = [
        (Filter::All, "All sessions"),
        (Filter::Display, "Display sessions"),
        (Filter::Printer, "Printer sessions"),
    ];

    fn admits(self, e: &Entry) -> bool {
        match self {
            Filter::All => true,
            Filter::Display => !e.printer(),
            Filter::Printer => e.printer(),
        }
    }
}

/// One session file in a listed folder.
#[derive(Clone, Debug)]
pub struct Entry {
    pub path: PathBuf,
    pub folder: PathBuf,
    /// The file, or why it could not be read.
    pub file: Result<Doc, String>,
    pub last_used: Option<i64>,
}

impl Entry {
    /// The title shown: the file's, else its name.
    pub fn title(&self) -> String {
        match &self.file {
            Ok(f) => f.display_title(Some(&self.path)),
            Err(_) => self
                .path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default(),
        }
    }

    /// Whether it is a printer session.
    pub fn printer(&self) -> bool {
        is_printer(&self.path)
    }

    /// The text of each column.
    pub fn columns(&self) -> [String; 7] {
        let (system, size, device) = match &self.file {
            Ok(Doc::Display(f)) => (
                f.system.name.clone(),
                f.session.screen_size.label().to_owned(),
                f.session.device_name.clone(),
            ),
            Ok(Doc::Printer(f)) => (
                f.system.name.clone(),
                String::new(),
                f.printer.device_name.clone(),
            ),
            Err(_) => ("(cannot be read)".to_owned(), String::new(), String::new()),
        };
        [
            self.title(),
            if self.printer() { "Printer" } else { "Display" }.to_owned(),
            system,
            size,
            device,
            self.last_used.map(localtime::format).unwrap_or_default(),
            self.folder.display().to_string(),
        ]
    }

    fn cells(&self) -> Vec<LCell> {
        let mut out: Vec<LCell> = self.columns().into_iter().map(LCell::from).collect();
        if self.file.is_err() {
            out[2].status = Status::Error;
        }
        out
    }

    /// The row's icon.
    fn glyph(&self) -> Glyph {
        if self.printer() {
            Glyph::Printer
        } else {
            Glyph::Terminal
        }
    }
}

/// The folders listed: the Sessions folder first, then the ones added.
pub fn folders(state: &Shared) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = qsa_config::store::default_sessions_dir()
        .into_iter()
        .collect();
    for d in &state.borrow().settings.session_folders {
        if !out.iter().any(|o| same_path(o, d)) {
            out.push(d.clone());
        }
    }
    out
}

/// The session files of both kinds directly in `dir`, sorted.
fn session_files(dir: &Path) -> Vec<PathBuf> {
    let mut v = qsd::files_in(dir);
    v.extend(qsp::files_in(dir));
    v.sort();
    v
}

/// Reads every session file in `folders`.
pub fn scan(folders: &[PathBuf], state: &Shared) -> Vec<Entry> {
    let st = state.borrow();
    let mut out = Vec::new();
    for folder in folders {
        for path in session_files(folder) {
            out.push(Entry {
                file: Doc::load(&path),
                last_used: st.settings.last_used(&path),
                folder: folder.clone(),
                path,
            });
        }
    }
    out
}

/// What the folders hold, to notice changes: each file, its size and when
/// it was changed.
type Signature = Vec<(PathBuf, u64, Option<SystemTime>)>;

fn signature(folders: &[PathBuf]) -> Signature {
    folders
        .iter()
        .flat_map(|d| session_files(d))
        .map(|p| {
            let meta = std::fs::metadata(&p).ok();
            let len = meta.as_ref().map_or(0, |m| m.len());
            let modified = meta.and_then(|m| m.modified().ok());
            (p, len, modified)
        })
        .collect()
}

/// Sorts by column `col`, ascending or not. Text sorts without regard to
/// case; Last used sorts by time, sessions never used last.
pub fn sort(entries: &mut [Entry], col: usize, ascending: bool) {
    use std::cmp::Ordering;
    let order = |o: Ordering| if ascending { o } else { o.reverse() };
    entries.sort_by(|a, b| {
        let o = if col == LAST_USED {
            match (a.last_used, b.last_used) {
                (Some(x), Some(y)) => order(x.cmp(&y)),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => Ordering::Equal,
            }
        } else {
            let (x, y) = (&a.columns()[col], &b.columns()[col]);
            order(x.to_lowercase().cmp(&y.to_lowercase()))
        };
        o.then_with(|| a.path.cmp(&b.path))
    });
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Req {
    /// The selection changed.
    Selected,
    New,
    Start,
    Edit,
    Copy,
    Rename,
    Delete,
    AddFolder,
    RemoveFolder,
    Refresh,
    Sort(usize),
    Filter,
    Close,
}

/// The buttons that are on or off together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Group {
    /// On with any selection: Start, Copy, Delete.
    Any,
    /// On with exactly one readable file: Edit, Rename.
    One,
    /// On with a removable folder selected: Remove Folder.
    Folder,
}

/// What the Session Manager's logic asks of its window.
pub(crate) trait View {
    /// The window, as the owner of what it opens.
    fn owner(&self) -> &dyn Owner;
    fn shown(&self) -> bool;
    /// Puts it on the screen and raises it.
    fn show(&self);
    fn hide(&self);
    /// Places it in the middle of `parent`, or of the main monitor.
    fn centre(&self, parent: Option<&dyn Owner>);
    /// The rows of the list, each with its icon, sorted by `sort` (the
    /// column and whether ascending), `picks` selected.
    fn set_rows(
        &self,
        rows: Vec<Vec<LCell>>,
        icons: Vec<Option<Glyph>>,
        sort: (usize, bool),
        picks: &[usize],
    );
    fn selected_rows(&self) -> Vec<usize>;
    /// The place in [`Filter::CHOICES`] chosen.
    fn filter(&self) -> usize;
    fn set_status(&self, text: &str, status: Status);
    fn set_enabled(&self, group: Group, on: bool);
    /// The window as a screenshot view.
    fn view(&self) -> qsa_ui::goldens::View;
}

/// The Session Manager window.
pub struct Manager {
    view: Box<dyn View>,
    state: Shared,
    rx: chan::Receiver<Req>,
    entries: RefCell<Vec<Entry>>,
    sort: Cell<(usize, bool)>,
    sig: RefCell<Signature>,
    polled: Cell<Instant>,
}

/// The window drawn with FLTK (every platform but Windows).
#[cfg(not(windows))]
pub struct FltkView {
    pub window: Window,
    pub list: ListTable,
    filter: fltk::menu::Choice,
    status: StatusLine,
    /// Enabled with any selection; with exactly one readable; with a
    /// removable folder selected.
    any: Vec<Switch>,
    one: Vec<Switch>,
    folder: Switch,
}

#[cfg(not(windows))]
impl View for FltkView {
    fn owner(&self) -> &dyn Owner {
        &self.window
    }

    fn shown(&self) -> bool {
        self.window.shown()
    }

    fn show(&self) {
        qsa_ui::propdialog::show_placed(&mut self.window.clone());
    }

    fn hide(&self) {
        self.window.clone().hide();
    }

    fn centre(&self, parent: Option<&dyn Owner>) {
        qsa_ui::propdialog::center_on(&mut self.window.clone(), parent);
    }

    fn set_rows(
        &self,
        rows: Vec<Vec<LCell>>,
        icons: Vec<Option<Glyph>>,
        sort: (usize, bool),
        picks: &[usize],
    ) {
        let mut list = self.list.clone();
        list.set_rows(rows);
        list.set_icons(icons);
        list.set_sort(Some(sort));
        list.select_rows(picks);
    }

    fn selected_rows(&self) -> Vec<usize> {
        self.list.selected_rows()
    }

    fn filter(&self) -> usize {
        self.filter.value().max(0) as usize
    }

    fn set_status(&self, text: &str, status: Status) {
        self.status.clone().set(text, status);
    }

    fn set_enabled(&self, group: Group, on: bool) {
        match group {
            Group::Any => self.any.iter().for_each(|s| s.set_enabled(on)),
            Group::One => self.one.iter().for_each(|s| s.set_enabled(on)),
            Group::Folder => self.folder.set_enabled(on),
        }
    }

    fn view(&self) -> qsa_ui::goldens::View {
        self.window.clone().into()
    }
}

thread_local! {
    static MANAGER: RefCell<Option<Rc<Manager>>> = const { RefCell::new(None) };
}

/// Builds the window without showing it (for screenshots).
pub fn build(state: &Shared) -> Rc<Manager> {
    let (tx, rx) = chan::channel::<Req>();
    #[cfg(windows)]
    let view: Box<dyn View> = crate::manager_win::build(tx);
    #[cfg(not(windows))]
    let view: Box<dyn View> = Box::new(build_fltk(tx));
    let mgr = Rc::new(Manager {
        view,
        state: state.clone(),
        rx,
        entries: RefCell::new(Vec::new()),
        sort: Cell::new((0, true)),
        sig: RefCell::new(Vec::new()),
        polled: Cell::new(Instant::now()),
    });
    mgr.reload(&[]);
    mgr
}

/// The window drawn with FLTK; its controls send `tx` their requests.
#[cfg(not(windows))]
fn build_fltk(tx: chan::Sender<Req>) -> FltkView {
    let m = 10;
    let bw = theme::BUTTON_W + 14;
    let bh = theme::BUTTON_H;
    let mut window = Window::new(0, 0, W, H, None);
    crate::help::attach(&mut window, crate::help::topic::SESSION_MANAGER);
    window.set_label("Session Manager");
    window.set_color(colors::FACE);
    window.size_range(560, 320, 0, 0);

    let lw = W - 3 * m - bw;
    let fh = theme::FIELD_H;
    controls::label(m, m, 44, fh, "Show:");
    let mut filter = controls::combo(m + 44, m, 170, fh);
    for (_, name) in Filter::CHOICES {
        filter.add_choice(name);
    }
    filter.set_value(0);
    filter.emit_to(tx, Req::Filter);
    let top = m + fh + 6;
    let lh = H - top - m - bh - 8;
    let mut list = ListTable::new(m, top, lw, lh, &COLUMNS);
    list.set_multi(true);
    let bx = m + lw + m;
    let mut buttons = fltk::group::Group::new(bx, m, bw, lh, None);
    let mut y = m;
    let mut button = |label: &str, r: Req, gap: i32| -> Button {
        let mut b = controls::button(bx, y, bw, bh, label);
        b.emit_to(tx, r);
        y += bh + gap;
        b
    };
    button("New...", Req::New, 6);
    let mut start = button("Start", Req::Start, 6);
    let mut edit = button("Edit...", Req::Edit, 6);
    let mut copy = button("Copy", Req::Copy, 6);
    let mut rename = button("Rename...", Req::Rename, 6);
    let mut delete = button("Delete", Req::Delete, 18);
    button("Add Folder...", Req::AddFolder, 6);
    let mut remove = button("Remove Folder", Req::RemoveFolder, 18);
    button("Refresh", Req::Refresh, 6);
    buttons.end();
    buttons.make_resizable(false);
    let status = StatusLine::new(m, H - m - bh, W - 3 * m - bw, bh);
    let mut close = controls::default_button(bx, H - m - bh, bw, bh, "Close");
    close.emit_to(tx, Req::Close);
    window.end();
    window.resizable(list.table());
    window.set_callback(move |_| tx.send(Req::Close));
    list.on_header_click(move |c| tx.send(Req::Sort(c)));
    list.on_activate(move |sel| {
        if sel.is_some() {
            tx.send(Req::Start);
        }
    });

    let any = vec![
        Switch::for_button(&mut start),
        Switch::for_button(&mut copy),
        Switch::for_button(&mut delete),
    ];
    let one = vec![
        Switch::for_button(&mut edit),
        Switch::for_button(&mut rename),
    ];
    let folder = Switch::for_button(&mut remove);
    list.on_select(move |_| tx.send(Req::Selected));
    FltkView {
        window,
        list,
        filter,
        status,
        any,
        one,
        folder,
    }
}

/// Shows Session Manager, building it the first time, and raises it.
pub fn open(state: &Shared, parent: Option<&dyn Owner>) {
    let existing = MANAGER.with(|m| m.borrow().clone());
    let mgr = match existing {
        Some(m) => m,
        None => {
            let _ = files::sessions_dir();
            let m = build(state);
            m.view.centre(parent);
            MANAGER.with(|slot| *slot.borrow_mut() = Some(m.clone()));
            // Wakes the event loop so that [`pump`] can look at the folders.
            qsa_ui::rt::every(POLL.as_secs_f64(), move || {
                let mut again = false;
                if shown() {
                    again = true;
                }
                again
            });
            m
        }
    };
    mgr.view.show();
}

/// Closes Session Manager if it is open.
pub fn close() {
    if let Some(m) = MANAGER.with(|m| m.borrow_mut().take()) {
        m.view.hide();
    }
}

/// Whether Session Manager is open.
pub fn shown() -> bool {
    MANAGER.with(|m| m.borrow().as_ref().is_some_and(|m| m.view.shown()))
}

/// Handles Session Manager's requests, and looks at the folders when it is
/// time. Called by the main loop after each wait.
pub fn pump() {
    let Some(mgr) = MANAGER.with(|m| m.borrow().clone()) else {
        return;
    };
    while let Some(r) = mgr.rx.recv() {
        mgr.handle(r);
    }
    if !mgr.view.shown() {
        MANAGER.with(|m| *m.borrow_mut() = None);
        return;
    }
    if mgr.polled.get().elapsed() >= POLL {
        mgr.poll();
    }
}

impl Manager {
    /// The window as a screenshot view.
    pub fn view(&self) -> qsa_ui::goldens::View {
        self.view.view()
    }

    /// The selected entries.
    fn selected(&self) -> Vec<Entry> {
        let e = self.entries.borrow();
        self.view
            .selected_rows()
            .into_iter()
            .filter_map(|i| e.get(i).cloned())
            .collect()
    }

    fn update_buttons(&self) {
        let sel = self.selected();
        self.view.set_enabled(Group::Any, !sel.is_empty());
        let one = sel.len() == 1 && sel[0].file.is_ok();
        self.view.set_enabled(Group::One, one);
        let default = qsa_config::store::default_sessions_dir();
        let removable = !sel.is_empty()
            && sel
                .iter()
                .all(|e| default.as_deref().is_none_or(|d| !same_path(d, &e.folder)));
        self.view.set_enabled(Group::Folder, removable);
    }

    /// Reads the folders again and redraws, keeping the selection (by path)
    /// or selecting `select`.
    fn reload(&self, select: &[PathBuf]) {
        let keep: Vec<PathBuf> = if select.is_empty() {
            self.selected().into_iter().map(|e| e.path).collect()
        } else {
            select.to_vec()
        };
        let dirs = folders(&self.state);
        let entries = scan(&dirs, &self.state);
        *self.sig.borrow_mut() = signature(&dirs);
        self.polled.set(Instant::now());
        self.show(entries, &keep, dirs.len());
    }

    /// Shows `entries` (sorted here), selecting those in `keep`.
    pub fn show(&self, mut entries: Vec<Entry>, keep: &[PathBuf], folder_count: usize) {
        let filter = Filter::CHOICES
            .get(self.view.filter())
            .map_or(Filter::All, |(f, _)| *f);
        entries.retain(|e| filter.admits(e));
        let (col, asc) = self.sort.get();
        sort(&mut entries, col, asc);
        let rows: Vec<Vec<LCell>> = entries.iter().map(Entry::cells).collect();
        let icons: Vec<Option<Glyph>> = entries.iter().map(|e| Some(e.glyph())).collect();
        let picks: Vec<usize> = entries
            .iter()
            .enumerate()
            .filter(|(_, e)| keep.iter().any(|k| same_path(k, &e.path)))
            .map(|(i, _)| i)
            .collect();
        let n = entries.len();
        *self.entries.borrow_mut() = entries;
        self.view.set_rows(rows, icons, (col, asc), &picks);
        self.update_buttons();
        let text = format!(
            "{n} session{} in {folder_count} folder{}",
            if n == 1 { "" } else { "s" },
            if folder_count == 1 { "" } else { "s" }
        );
        self.view.set_status(&text, Status::Neutral);
    }

    /// Reloads if anything in the folders has changed.
    fn poll(&self) {
        self.polled.set(Instant::now());
        let now = signature(&folders(&self.state));
        if *self.sig.borrow() != now {
            self.reload(&[]);
        }
    }

    fn report(&self, m: &Message) {
        crate::log!("{m}");
        let s = if m.kind() == qsa_msg::Kind::Error {
            Status::Error
        } else {
            Status::Neutral
        };
        self.view.set_status(&m.to_string(), s);
    }

    fn error(&self, text: &str) {
        crate::log!("Session Manager: {text}");
        self.view.set_status(text, Status::Error);
        MessageBox::new("Session Manager", text)
            .glyph(Glyph::Cross)
            .run(Some(self.view.owner()));
    }

    fn save_settings(&self) {
        if let Err(e) = self.state.borrow().save_settings() {
            crate::log!("settings not saved: {e}");
        }
    }

    fn handle(&self, r: Req) {
        match r {
            Req::New => self.new_session(),
            Req::Start => self.start(),
            Req::Edit => self.edit(),
            Req::Copy => self.copy(),
            Req::Rename => self.rename(),
            Req::Delete => self.delete(),
            Req::AddFolder => self.add_folder(),
            Req::RemoveFolder => self.remove_folder(),
            Req::Refresh => self.reload(&[]),
            Req::Sort(c) => {
                let (col, asc) = self.sort.get();
                self.sort.set((c, if col == c { !asc } else { true }));
                self.reload(&[]);
            }
            Req::Filter => self.reload(&[]),
            Req::Close => self.view.hide(),
            Req::Selected => self.update_buttons(),
        }
    }

    /// Opens every selected session, each in the window for its kind.
    fn start(&self) {
        let sel = self.selected();
        for e in &sel {
            if e.printer() {
                crate::printer::open_file(&self.state, &e.path, Some(self.view.owner()));
            } else {
                crate::session::open_file(&self.state, &e.path, Some(self.view.owner()));
            }
        }
        if !sel.is_empty() {
            self.reload(&[]);
        }
    }

    /// Asks which kind of session to make, then makes it.
    fn new_session(&self) {
        let kind = MessageBox::new("New Session", "Which kind of session do you want to make?")
            .buttons(&["Display...", "Printer...", "Cancel"], 0, 2)
            .run(Some(self.view.owner()));
        match kind {
            0 => self.new_display(),
            1 => self.new_printer(),
            _ => {}
        }
    }

    fn new_printer(&self) {
        if self.state.borrow().systems.is_empty() {
            self.error("Add a system in System Configurations before making a session.");
            return;
        }
        let system = self.state.borrow().settings.last_system.clone();
        let Some(f) =
            crate::printer::start::run(Some(self.view.owner()), &self.state, Some(&system))
        else {
            return;
        };
        let name = files::file_name_for(&f.display_title(None), qsp::EXTENSION);
        let Some(path) = files::choose_save_in(
            &files::sessions_dir(),
            "Save New Printer Session",
            files::PRINTER_PATTERN,
            &name,
        ) else {
            return;
        };
        let path = files::with_extension(path, qsp::EXTENSION);
        if path.exists() && !self.confirm_replace(&path) {
            return;
        }
        self.write(&Doc::Printer(f), &path);
        self.reload(std::slice::from_ref(&path));
    }

    fn new_display(&self) {
        let (system, keymap, systems) = {
            let st = self.state.borrow();
            let sys = st
                .systems
                .get(&st.settings.last_system)
                .or_else(|| st.systems.iter().next())
                .cloned();
            (
                sys,
                st.settings.new_session_keymap.clone(),
                st.systems.clone(),
            )
        };
        let Some(system) = system else {
            self.error("Add a system in System Configurations before making a session.");
            return;
        };
        let mut f = SessionFile::new(&system);
        f.keymap = keymap;
        let version = crate::qap::version_of(&self.state, &system.name, false);
        let Some(p) = props::edit(
            Some(self.view.owner()),
            "New Session",
            &props::Props::from_file(&f),
            &systems,
            version,
        ) else {
            return;
        };
        p.apply(&mut f, &systems);
        let name = files::file_name_for(&f.display_title(None), qsd::EXTENSION);
        let Some(path) = files::choose_save_in(
            &files::sessions_dir(),
            "Save New Session",
            files::DISPLAY_PATTERN,
            &name,
        ) else {
            return;
        };
        let path = files::with_extension(path, qsd::EXTENSION);
        if path.exists() && !self.confirm_replace(&path) {
            return;
        }
        self.write(&Doc::Display(f), &path);
        self.reload(std::slice::from_ref(&path));
    }

    fn confirm_replace(&self, path: &Path) -> bool {
        MessageBox::new(
            "Session Manager",
            &format!("{} already exists. Replace it?", path.display()),
        )
        .buttons(&["Replace", "Cancel"], 1, 1)
        .run(Some(self.view.owner()))
            == 0
    }

    /// Writes a session file and reports `QAD2004`.
    fn write(&self, f: &Doc, path: &Path) -> bool {
        match f.save(path) {
            Ok(()) => {
                self.report(&qsa_msg::message(
                    id::SESSION_SAVED,
                    &[&path.display().to_string()],
                ));
                true
            }
            Err(e) => {
                self.error(&format!("{} could not be written: {e}", path.display()));
                false
            }
        }
    }

    fn edit(&self) {
        let sel = self.selected();
        let [e] = sel.as_slice() else { return };
        let mut f = match &e.file {
            Ok(Doc::Display(f)) => f.clone(),
            Ok(Doc::Printer(f)) => {
                if let Some(changed) = crate::printer::settings::run(Some(self.view.owner()), f) {
                    self.write(&Doc::Printer(changed), &e.path);
                    self.reload(&[]);
                }
                return;
            }
            Err(why) => {
                self.error(why);
                return;
            }
        };
        let systems = self.state.borrow().systems.clone();
        let title = format!("Session Properties - {}", e.title());
        let version = crate::qap::version_of(&self.state, &f.system.name, f.system.tls);
        let Some(p) = props::edit(
            Some(self.view.owner()),
            &title,
            &props::Props::from_file(&f),
            &systems,
            version,
        ) else {
            return;
        };
        p.apply(&mut f, &systems);
        self.write(&Doc::Display(f), &e.path);
        self.reload(&[]);
    }

    /// A free path for a copy of `path`: `name (copy).qsd`, then
    /// `name (copy 2).qsd` ... (`.qsp` for a printer session).
    fn copy_path(path: &Path) -> PathBuf {
        let dir = path.parent().unwrap_or(Path::new("."));
        let ext = if is_printer(path) {
            qsp::EXTENSION
        } else {
            qsd::EXTENSION
        };
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut n = 1;
        loop {
            let suffix = if n == 1 {
                " (copy)".to_owned()
            } else {
                format!(" (copy {n})")
            };
            let p = dir.join(format!("{stem}{suffix}.{ext}"));
            if !p.exists() {
                return p;
            }
            n += 1;
        }
    }

    fn copy(&self) {
        let mut made = Vec::new();
        for e in self.selected() {
            let Ok(mut f) = e.file.clone() else {
                self.error(&format!(
                    "{} cannot be read, so it was not copied.",
                    e.path.display()
                ));
                continue;
            };
            let title = f.title_field().trim().to_owned();
            if !title.is_empty() {
                f.set_title(format!("{title} (copy)"));
            }
            let to = Manager::copy_path(&e.path);
            if self.write(&f, &to) {
                made.push(to);
            }
        }
        self.reload(&made);
    }

    fn rename(&self) {
        let sel = self.selected();
        let [e] = sel.as_slice() else { return };
        let Ok(mut f) = e.file.clone() else { return };
        let Some(title) = InputBox::new("Rename Session", "New title:")
            .value(&e.title())
            .run(Some(self.view.owner()))
        else {
            return;
        };
        let title = title.trim().to_owned();
        if title.is_empty() {
            return;
        }
        let ext = if e.printer() {
            qsp::EXTENSION
        } else {
            qsd::EXTENSION
        };
        let to = e.folder.join(files::file_name_for(&title, ext));
        if to.exists() && !same_path(&to, &e.path) {
            self.error(&format!(
                "{} already exists. Choose another title.",
                to.display()
            ));
            return;
        }
        f.set_title(title);
        if !self.write(&f, &e.path) {
            return;
        }
        if to != e.path
            && let Err(err) = std::fs::rename(&e.path, &to)
        {
            self.error(&format!("{} could not be renamed: {err}", e.path.display()));
            self.reload(&[]);
            return;
        }
        {
            let mut st = self.state.borrow_mut();
            st.settings.moved(&e.path, Some(&to));
            st.recent_gen += 1;
        }
        self.save_settings();
        self.reload(std::slice::from_ref(&to));
    }

    fn delete(&self) {
        let sel = self.selected();
        if sel.is_empty() {
            return;
        }
        let what = match sel.as_slice() {
            [one] => format!("the session file {}", one.path.display()),
            many => format!("{} session files", many.len()),
        };
        let answer = MessageBox::new(
            "Delete Session",
            &format!("Delete {what}? This cannot be undone."),
        )
        .glyph(Glyph::Cross)
        .buttons(&["Delete", "Cancel"], 1, 1)
        .run(Some(self.view.owner()));
        if answer != 0 {
            return;
        }
        for e in &sel {
            match std::fs::remove_file(&e.path) {
                Ok(()) => {
                    crate::log!("session file {} deleted", e.path.display());
                    let mut st = self.state.borrow_mut();
                    st.settings.moved(&e.path, None);
                    st.recent_gen += 1;
                }
                Err(err) => {
                    self.error(&format!("{} could not be deleted: {err}", e.path.display()))
                }
            }
        }
        self.save_settings();
        self.reload(&[]);
    }

    fn add_folder(&self) {
        let Some(dir) = files::choose_folder(&files::sessions_dir(), "Add Folder") else {
            return;
        };
        let dir = std::path::absolute(&dir).unwrap_or(dir);
        if folders(&self.state).iter().any(|d| same_path(d, &dir)) {
            self.view.set_status(
                &format!("{} is already listed.", dir.display()),
                Status::Neutral,
            );
            return;
        }
        self.state.borrow_mut().settings.add_session_folder(&dir);
        self.save_settings();
        self.reload(&[]);
        self.report(&qsa_msg::message(
            id::FOLDER_ADDED,
            &[&dir.display().to_string()],
        ));
    }

    fn remove_folder(&self) {
        let sel = self.selected();
        let mut removed = Vec::new();
        {
            let mut st = self.state.borrow_mut();
            for e in &sel {
                let before = st.settings.session_folders.len();
                st.settings
                    .session_folders
                    .retain(|d| !same_path(d, &e.folder));
                if st.settings.session_folders.len() != before {
                    removed.push(e.folder.clone());
                }
            }
        }
        if removed.is_empty() {
            self.view
                .set_status("The Sessions folder is always listed.", Status::Error);
            return;
        }
        self.save_settings();
        for d in &removed {
            crate::log!("folder {} removed from Session Manager", d.display());
        }
        self.reload(&[]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qsa_config::System;

    fn entry(title: &str, sys: &str, used: Option<i64>) -> Entry {
        let mut f = SessionFile::new(&System::new(sys));
        f.session.title = title.into();
        Entry {
            path: PathBuf::from(format!("/s/{title}.qsd")),
            folder: PathBuf::from("/s"),
            file: Ok(Doc::Display(f)),
            last_used: used,
        }
    }

    #[test]
    fn sorts_by_any_column_and_puts_unused_last() {
        let mut v = vec![
            entry("b", "sys2", Some(5)),
            entry("A", "sys3", None),
            entry("c", "sys1", Some(9)),
        ];
        sort(&mut v, 0, true);
        let titles: Vec<String> = v.iter().map(Entry::title).collect();
        assert_eq!(titles, ["A", "b", "c"]);
        sort(&mut v, 0, false);
        assert_eq!(v[0].title(), "c");
        sort(&mut v, 2, true);
        assert_eq!(v[0].title(), "c");
        sort(&mut v, LAST_USED, true);
        let titles: Vec<String> = v.iter().map(Entry::title).collect();
        assert_eq!(titles, ["b", "c", "A"]);
        sort(&mut v, LAST_USED, false);
        let titles: Vec<String> = v.iter().map(Entry::title).collect();
        assert_eq!(
            titles,
            ["c", "b", "A"],
            "newest first, never used still last"
        );
    }

    #[test]
    fn copies_get_free_names() {
        let dir = std::env::temp_dir().join(format!("qsa-mgr-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("Pay.qsd");
        assert_eq!(Manager::copy_path(&p), dir.join("Pay (copy).qsd"));
        std::fs::write(dir.join("Pay (copy).qsd"), "").unwrap();
        assert_eq!(Manager::copy_path(&p), dir.join("Pay (copy 2).qsd"));
        assert_eq!(
            Manager::copy_path(&dir.join("Laser.qsp")),
            dir.join("Laser (copy).qsp")
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn unreadable_files_are_listed() {
        let e = Entry {
            path: PathBuf::from("/s/broken.qsd"),
            folder: PathBuf::from("/s"),
            file: Err("bad".into()),
            last_used: None,
        };
        let c = e.columns();
        assert_eq!(c[0], "broken");
        assert_eq!(c[1], "Display");
        assert_eq!(c[2], "(cannot be read)");
    }

    #[test]
    fn printer_sessions_are_listed_with_display_sessions() {
        let dir = std::env::temp_dir().join(format!("qsa-mgr-kinds-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sys = System::new("qs400");
        let mut d = SessionFile::new(&sys);
        d.session.title = "Payroll".into();
        d.save(&dir.join("Payroll.qsd")).unwrap();
        let mut p = PrinterFile::new(&sys, "PRT01");
        p.printer.title = "Laser".into();
        p.save(&dir.join("Laser.qsp")).unwrap();
        std::fs::write(dir.join("notes.txt"), "not a session").unwrap();
        let state = crate::app::AppState::new(
            None,
            qsa_config::Systems::new(),
            qsa_config::Settings::default(),
        )
        .shared();
        let entries = scan(std::slice::from_ref(&dir), &state);
        let rows: Vec<[String; 7]> = entries.iter().map(Entry::columns).collect();
        assert_eq!(rows.len(), 2);
        let laser = rows.iter().find(|r| r[0] == "Laser").unwrap();
        assert_eq!((laser[1].as_str(), laser[4].as_str()), ("Printer", "PRT01"));
        let payroll = rows.iter().find(|r| r[0] == "Payroll").unwrap();
        assert_eq!(payroll[1], "Display");
        let printers: Vec<&Entry> = entries
            .iter()
            .filter(|e| Filter::Printer.admits(e))
            .collect();
        assert_eq!(printers.len(), 1);
        assert_eq!(
            entries.iter().filter(|e| Filter::Display.admits(e)).count(),
            1
        );
        assert_eq!(entries.iter().filter(|e| Filter::All.admits(e)).count(), 2);
        let _ = std::fs::remove_dir_all(dir);
    }
}
