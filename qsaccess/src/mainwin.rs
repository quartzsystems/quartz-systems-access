// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The main window: menu bar, toolbar, task pane with the system selector,
//! a welcome panel, and the status bar.
//!
//! What the window does is [`Ui`]'s, on every platform. What it shows is a
//! [`MainView`]: on Windows a window of the common controls
//! (`mainwin_win`), elsewhere an FLTK window ([`FltkView`]).

use qsa_ui::Owner;
use qsa_ui::chan;
#[cfg(not(windows))]
use qsa_ui::chan::MenuEmit;
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

#[cfg(not(windows))]
use fltk::draw;
#[cfg(not(windows))]
use fltk::enums::{Align, FrameType, Key, Shortcut};
#[cfg(not(windows))]
use fltk::menu::{Choice, MenuBar, MenuFlag};
#[cfg(not(windows))]
use fltk::prelude::*;
#[cfg(not(windows))]
use fltk::widget::Widget;
#[cfg(not(windows))]
use fltk::window::Window;
use qsa_ui::Status;
#[cfg(not(windows))]
use qsa_ui::chan::Emit;
#[cfg(not(windows))]
use qsa_ui::glyph::{self, Glyph, Size};
use qsa_ui::msgdetails;
#[cfg(not(windows))]
use qsa_ui::sampler::{MENU_H, menu_bar};
#[cfg(not(windows))]
use qsa_ui::theme::{self, colors};
#[cfg(not(windows))]
use qsa_ui::{StatusBar, TaskPane, Toolbar, controls};

use crate::app::Shared;
#[cfg(not(windows))]
use crate::{PRODUCT, VERSION};
use crate::{about, files};

/// Path of the Recent Sessions submenu.
#[cfg(not(windows))]
const RECENT_MENU: &str = "&File/Recent Se&ssions";

/// Default width of the main window.
pub const W: i32 = 980;
/// Default height of the main window.
pub const H: i32 = 660;
/// Width of the task pane.
pub const PANE_W: i32 = 268;

/// The welcome panel's text under the title and version.
pub const WELCOME: &str = "The task pane on the left gathers the most common tasks for using \
    and managing a QS/400 system. Choose the system to work with in the System list at the \
    top of the pane, then select a task: click it, or move to it with the Tab and arrow keys \
    and press Enter.\n\n\
    To get started, add a system configuration for each QS/400 system you use. Select \
    System Configurations in the Management group.";

/// What a task entry does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Task {
    DataTransfer,
    Display5250,
    Printer5250,
    IntegratedFileSystem,
    Messages,
    PrinterOutput,
    RunCommand,
    Schemas,
    RunSql,
    Console5250,
    ControlPanel,
    SystemConfigurations,
    SessionManager,
    CertificateManagement,
}

impl Task {
    /// The label shown in menus and the task pane.
    pub fn label(self) -> &'static str {
        match self {
            Task::DataTransfer => "Data Transfer",
            Task::Display5250 => "5250 Display",
            Task::Printer5250 => "5250 Printer",
            Task::IntegratedFileSystem => "Integrated File System",
            Task::Messages => crate::messages::FUNCTION,
            Task::PrinterOutput => "Printer Output",
            Task::RunCommand => "Run Command",
            Task::Schemas => "Schemas",
            Task::RunSql => "Run SQL",
            Task::Console5250 => "5250 Console",
            Task::ControlPanel => "Control Panel",
            Task::SystemConfigurations => "System Configurations",
            Task::SessionManager => "Session Manager",
            Task::CertificateManagement => crate::certs::FUNCTION,
        }
    }
}

/// The task pane, group by group. A `None` group is a dividing rule.
pub const TASK_GROUPS: &[(Option<&str>, &[Task])] = &[
    (
        Some("General"),
        &[
            Task::DataTransfer,
            Task::Display5250,
            Task::Printer5250,
            Task::IntegratedFileSystem,
            Task::Messages,
            Task::PrinterOutput,
            Task::RunCommand,
        ],
    ),
    (Some("Database"), &[Task::Schemas, Task::RunSql]),
    (Some("Console"), &[Task::Console5250, Task::ControlPanel]),
    (None, &[]),
    (
        Some("Management"),
        &[
            Task::SystemConfigurations,
            Task::SessionManager,
            Task::CertificateManagement,
        ],
    ),
];

/// The tasks of the Actions menu, in order.
pub const ACTION_TASKS: [Task; 8] = [
    Task::Display5250,
    Task::Printer5250,
    Task::DataTransfer,
    Task::IntegratedFileSystem,
    Task::Messages,
    Task::PrinterOutput,
    Task::RunSql,
    Task::RunCommand,
];

/// The tasks of the Tools menu, in order.
pub const TOOL_TASKS: [Task; 3] = [
    Task::SystemConfigurations,
    Task::SessionManager,
    Task::CertificateManagement,
];

/// The toolbar's tasks, in order; a separator after the first.
pub const TOOLBAR_TASKS: [Task; 6] = [
    Task::SystemConfigurations,
    Task::Display5250,
    Task::DataTransfer,
    Task::IntegratedFileSystem,
    Task::PrinterOutput,
    Task::RunSql,
];

/// What the main window's logic asks of what shows it.
pub trait MainView {
    /// The window, as the owner of a dialog: always given, shown or not
    /// (a window not shown centres a dialog on the screen).
    fn owner(&self) -> &dyn Owner;
    /// Whether the window is on the screen.
    fn shown(&self) -> bool;
    /// Puts the window on the screen where it was placed, and raises it.
    fn show(&self);
    /// Takes the window off the screen.
    fn hide(&self);
    /// Where the window is and its size, as settings keep them.
    fn geometry(&self) -> (i32, i32, i32, i32);
    /// Gives the window a size, before it is shown.
    fn set_size(&self, w: i32, h: i32);
    /// Places the window in the middle of the main monitor.
    fn centre(&self);
    /// Fills the System list, `index` chosen.
    fn set_systems(&self, names: &[String], index: Option<usize>);
    /// The system chosen in the System list.
    fn chosen_system(&self) -> Option<String>;
    /// The status bar's message.
    fn set_message(&self, text: &str);
    /// The status bar's status part.
    fn set_status(&self, text: &str, status: Status);
    /// The status bar's indicator, if shown.
    fn indicator(&self) -> Option<String>;
    /// Shows or hides the indicator.
    fn set_indicator(&self, text: Option<&str>);
    /// Dims a task's link, with why, or makes it usable again.
    fn set_dimmed(&self, task: Task, why: Option<&str>);
    /// Whether a task's link is dimmed.
    fn dimmed(&self, task: Task) -> bool;
    /// The Recent Sessions submenu: the sessions, newest first.
    fn set_recent(&self, list: &[PathBuf]);
    /// A menu of `items` at the pointer; the index of the one chosen.
    fn choose(&self, items: &[&'static str]) -> Option<usize>;
    /// The window as a screenshot view.
    fn view(&self) -> qsa_ui::goldens::View;
}

/// The main window: what it does, and what shows it.
#[derive(Clone)]
pub struct Ui {
    pub state: Shared,
    tx: chan::Sender<Action>,
    /// The recent sessions generation the menu shows.
    recent_gen: Rc<Cell<Option<u64>>>,
    view: Rc<dyn MainView>,
}

impl Ui {
    /// Runs a task.
    pub fn run(&self, task: Task) {
        match task {
            Task::SystemConfigurations => crate::sysconfig::open(self),
            Task::SessionManager => crate::manager::open(&self.state, self.parent()),
            Task::CertificateManagement => crate::certs::open(self.parent(), &self.state),
            Task::Display5250 => {
                if self.state.borrow().systems.is_empty() {
                    crate::sysconfig::open(self);
                }
                let system = self.selected_system();
                crate::session::start(self.owner(), &self.state, system.as_deref());
            }
            Task::Printer5250 => {
                if self.state.borrow().systems.is_empty() {
                    crate::sysconfig::open(self);
                }
                let system = self.selected_system();
                crate::printer::start(self.owner(), &self.state, system.as_deref());
            }
            Task::PrinterOutput => {
                if self.state.borrow().systems.is_empty() {
                    crate::sysconfig::open(self);
                }
                if let Some(system) = self.selected_system() {
                    crate::splf::open(self.parent(), &self.state, &system, None);
                    self.refresh_systems();
                }
            }
            Task::RunCommand => {
                if self.state.borrow().systems.is_empty() {
                    crate::sysconfig::open(self);
                }
                if let Some(system) = self.selected_system() {
                    crate::runcmd::open(self.parent(), &self.state, &system);
                    self.refresh_systems();
                }
            }
            Task::DataTransfer => {
                if self.state.borrow().systems.is_empty() {
                    crate::sysconfig::open(self);
                }
                if let Some(system) = self.selected_system() {
                    // Which way: a menu at the pointer.
                    let items = ["Transfer from System...", "Transfer to System..."];
                    match self.view.choose(&items) {
                        Some(0) => {
                            crate::transfer::download::open(
                                self.parent(),
                                &self.state,
                                &system,
                                None,
                            );
                        }
                        Some(1) => {
                            crate::transfer::upload::open(
                                self.parent(),
                                &self.state,
                                &system,
                                None,
                            );
                        }
                        _ => {}
                    }
                    self.refresh_systems();
                }
            }
            Task::Schemas => {
                if self.state.borrow().systems.is_empty() {
                    crate::sysconfig::open(self);
                }
                if let Some(system) = self.selected_system() {
                    crate::schemas::open(self.parent(), &self.state, &system);
                    self.refresh_systems();
                }
            }
            Task::RunSql => {
                if self.state.borrow().systems.is_empty() {
                    crate::sysconfig::open(self);
                }
                if let Some(system) = self.selected_system() {
                    crate::runsql::open(self.parent(), &self.state, &system, None, false, 0);
                    self.refresh_systems();
                }
            }
            Task::IntegratedFileSystem => {
                if self.state.borrow().systems.is_empty() {
                    crate::sysconfig::open(self);
                }
                if let Some(system) = self.selected_system() {
                    crate::ifs::open(self.parent(), &self.state, &system);
                    self.refresh_systems();
                }
            }
            Task::Messages => {
                if self.state.borrow().systems.is_empty() {
                    crate::sysconfig::open(self);
                }
                if let Some(system) = self.selected_system() {
                    crate::messages::open(self.parent(), &self.state, &system);
                    self.refresh_systems();
                }
            }
            // Not part of this release.
            Task::Console5250 | Task::ControlPanel => self.not_available(),
        }
    }

    /// Reports `QAD0001` in the status bar and a message box.
    pub fn not_available(&self) {
        let m = qsa_msg::message(qsa_msg::id::NOT_AVAILABLE, &[]);
        self.report(&m);
        msgdetails::show_message(Some(self.owner()), &m);
    }

    /// Shows a message in the status bar.
    pub fn report(&self, m: &qsa_msg::Message) {
        self.view.set_message(&m.to_string());
    }

    /// Refills the system selector from the configured systems, keeping the
    /// selection where possible.
    pub fn refresh_systems(&self) {
        let st = self.state.borrow();
        let wanted = self
            .view
            .chosen_system()
            .filter(|n| st.systems.contains(n))
            .unwrap_or_else(|| st.settings.last_system.clone());
        let names: Vec<String> = st.systems.iter().map(|s| s.name.clone()).collect();
        let index = st
            .systems
            .iter()
            .position(|s| s.name.eq_ignore_ascii_case(&wanted))
            .or(if st.systems.is_empty() { None } else { Some(0) });
        self.view.set_systems(&names, index);
        match index {
            Some(i) => {
                let name = names[i].clone();
                drop(st);
                self.dim_tasks(&name);
                match crate::qap::signed_on(&self.state, &name) {
                    Some(p) => self
                        .view
                        .set_status(&format!("{name}: Signed on as {p}"), Status::Active),
                    None => self
                        .view
                        .set_status(&format!("{name}: Not connected"), Status::Error),
                }
                // The inquiries waiting, while the system has message watches.
                let waiting = crate::messages::watching::waiting(&self.state, &name)
                    .map(crate::messages::watching::indicator_text);
                if self.view.indicator() != waiting {
                    self.view.set_indicator(waiting.as_deref());
                }
            }
            None => {
                self.view
                    .set_status("No system configured", Status::Neutral);
                self.view.set_indicator(None);
            }
        }
    }

    /// Dims the task pane's links for `system` whose services the QAP
    /// version this process last agreed with it does not have, with
    /// `QAD5001` as the reason; a version not known yet leaves them as
    /// they are.
    fn dim_tasks(&self, system: &str) {
        let version = crate::qap::version_of(&self.state, system, false);
        let text = |m: Option<qsa_msg::Message>| m.map(|m| m.to_string());
        self.view.set_dimmed(
            Task::PrinterOutput,
            text(crate::qap::printer_output_blocked(system, version)).as_deref(),
        );
        for task in [Task::DataTransfer, Task::Schemas, Task::RunSql] {
            self.view.set_dimmed(
                task,
                text(crate::runsql::sql_blocked(task.label(), system, version)).as_deref(),
            );
        }
        self.view.set_dimmed(
            Task::IntegratedFileSystem,
            text(crate::ifs::blocked(system, version)).as_deref(),
        );
        self.view.set_dimmed(
            Task::Messages,
            text(crate::messages::blocked(system, version)).as_deref(),
        );
    }

    /// Whether the task pane's Messages is dimmed.
    pub fn messages_dimmed(&self) -> bool {
        self.view.dimmed(Task::Messages)
    }

    /// Whether the task pane's Integrated File System is dimmed.
    pub fn ifs_dimmed(&self) -> bool {
        self.view.dimmed(Task::IntegratedFileSystem)
    }

    /// Whether the task pane's link for `task` (Data Transfer, Schemas or
    /// Run SQL) is dimmed.
    pub fn sql_task_dimmed(&self, task: Task) -> bool {
        self.view.dimmed(task)
    }

    /// Whether the task pane's Printer Output is dimmed.
    pub fn printer_output_dimmed(&self) -> bool {
        self.view.dimmed(Task::PrinterOutput)
    }

    /// The selected system's name.
    pub fn selected_system(&self) -> Option<String> {
        self.view.chosen_system()
    }

    /// Redraws the Recent Sessions submenu if the list has changed.
    pub fn refresh_recent(&self) {
        let (gen_now, list) = {
            let st = self.state.borrow();
            (st.recent_gen, st.settings.recent_sessions.clone())
        };
        if self.recent_gen.get() == Some(gen_now) {
            return;
        }
        self.recent_gen.set(Some(gen_now));
        self.view.set_recent(&list);
    }

    /// The window, as the owner of a dialog, shown or not.
    pub fn owner(&self) -> &dyn Owner {
        self.view.owner()
    }

    /// The window to put dialogs over: this one if it is shown.
    pub fn parent(&self) -> Option<&dyn Owner> {
        self.view.shown().then_some(self.view.owner())
    }

    /// Whether the window is on the screen.
    pub fn shown(&self) -> bool {
        self.view.shown()
    }

    /// Puts the window on the screen where it was placed, and raises it.
    pub fn show(&self) {
        self.view.show();
    }

    /// Takes the window off the screen.
    pub fn hide(&self) {
        self.view.hide();
    }

    /// Where the window is and its size, as settings keep them.
    pub fn geometry(&self) -> (i32, i32, i32, i32) {
        self.view.geometry()
    }

    /// Gives the window a size, before it is shown.
    pub fn set_size(&self, w: i32, h: i32) {
        self.view.set_size(w, h);
    }

    /// Places the window in the middle of the main monitor.
    pub fn centre(&self) {
        self.view.centre();
    }

    /// Shows or hides the status bar's indicator (for screenshots).
    pub fn set_indicator(&self, text: Option<&str>) {
        self.view.set_indicator(text);
    }

    /// The window as a screenshot view.
    pub fn view(&self) -> qsa_ui::goldens::View {
        self.view.view()
    }
}

/// Everything the main window can be asked to do. Menus, the toolbar and
/// the task pane send these through a channel; [`Ui::handle`] does them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Task(Task),
    Open,
    Recent(usize),
    Help,
    Refresh,
    About,
    Exit,
    SystemChanged,
    SignOn,
    ChangePassword,
    SignOff,
}

impl Ui {
    /// Does one action.
    pub fn handle(&self, action: Action) {
        match action {
            Action::Task(t) => self.run(t),
            Action::Open => {
                if let Some(p) =
                    files::choose_open_in(&files::sessions_dir(), "Open", files::ANY_PATTERN)
                {
                    crate::open::open_path(&self.state, &p, self.parent());
                }
            }
            Action::Recent(i) => {
                let p = self.state.borrow().settings.recent_sessions.get(i).cloned();
                if let Some(p) = p {
                    crate::open::open_path(&self.state, &p, self.parent());
                }
            }
            Action::Help => crate::help::show(crate::help::HOME),
            Action::Refresh => reload(self),
            Action::About => about::show(Some(self.owner())),
            Action::Exit => self.view.hide(),
            Action::SystemChanged => {
                if let Some(name) = self.view.chosen_system() {
                    self.state.borrow_mut().settings.last_system = name;
                }
                self.refresh_systems();
            }
            Action::SignOn | Action::ChangePassword | Action::SignOff => self.qap(action),
        }
    }

    /// Sign On, Change Password and Sign Off, for the selected system.
    fn qap(&self, action: Action) {
        if self.state.borrow().systems.is_empty() {
            crate::sysconfig::open(self);
        }
        let Some(system) = self.selected_system() else {
            return;
        };
        let signed_on = crate::qap::signed_on(&self.state, &system);
        match action {
            Action::SignOn => match signed_on {
                Some(p) => self.report(&qsa_msg::message(qsa_msg::id::SIGNON_OK, &[&system, &p])),
                None => {
                    if crate::signon::run(self.parent(), &self.state, &system)
                        && let Some(p) = crate::qap::signed_on(&self.state, &system)
                    {
                        self.report(&qsa_msg::message(qsa_msg::id::SIGNON_OK, &[&system, &p]));
                    }
                }
            },
            Action::ChangePassword => {
                if crate::chgpwd::run(self.parent(), &self.state, &system, None, None) {
                    let user = crate::qap::signed_on(&self.state, &system).unwrap_or_default();
                    self.report(&qsa_msg::message(
                        qsa_msg::id::PASSWORD_CHANGED,
                        &[&user, &system],
                    ));
                }
            }
            _ => crate::qap::sign_off(self, &system),
        }
        self.refresh_systems();
    }
}

/// Builds the main window. It is not shown. Actions arrive on the receiver.
pub fn build(state: Shared) -> (Ui, chan::Receiver<Action>) {
    let (tx, rx) = chan::channel::<Action>();
    #[cfg(windows)]
    let view: Rc<dyn MainView> = crate::mainwin_win::build(tx);
    #[cfg(not(windows))]
    let view: Rc<dyn MainView> = Rc::new(FltkView::build(tx));
    view.set_message("Ready");
    let ui = Ui {
        state,
        tx,
        recent_gen: Rc::new(Cell::new(None)),
        view,
    };
    ui.refresh_systems();
    ui.refresh_recent();
    (ui, rx)
}

impl Ui {
    /// Sends an action, as the menus do.
    pub fn send(&self, a: Action) {
        self.tx.send(a);
    }
}

/// Reloads systems from disk (View > Refresh).
pub fn reload(ui: &Ui) {
    {
        let mut st = ui.state.borrow_mut();
        if let Some(dir) = st.dir.clone() {
            let (systems, err) = dir.load_systems();
            if err.is_none() {
                st.systems = systems;
            }
        }
    }
    ui.refresh_systems();
    ui.view.set_message("Ready");
}

/// Reports files that could not be read at start-up.
pub fn report_startup_errors(ui: &Ui) {
    let messages = std::mem::take(&mut ui.state.borrow_mut().startup_messages);
    for m in messages {
        ui.report(&m);
    }
    let errors = std::mem::take(&mut ui.state.borrow_mut().startup_errors);
    for e in errors {
        let m = e.message();
        crate::log!("{m}");
        ui.report(&m);
        msgdetails::show_message(Some(ui.owner()), &m);
    }
}

/// The main window drawn with FLTK (every platform but Windows).
#[cfg(not(windows))]
pub struct FltkView {
    pub window: Window,
    status: StatusBar,
    system: Choice,
    menu: MenuBar,
    tx: chan::Sender<Action>,
    /// Each task's link in the task pane.
    links: Vec<(Task, Widget)>,
}

#[cfg(not(windows))]
fn welcome_panel(x: i32, y: i32, w: i32, h: i32) -> Widget {
    let mut p = Widget::new(x, y, w, h, None);
    let mut icon = Some(glyph::image(Glyph::System, Size::Large));
    p.draw(move |p| {
        let (x, y, w, h) = (p.x(), p.y(), p.w(), p.h());
        draw::draw_box(FrameType::DownBox, x, y, w, h, colors::WINDOW);
        draw::push_clip(x + 1, y + 1, w - 2, h - 2);
        if let Some(img) = icon.as_mut() {
            img.draw(x + 16, y + 16, 32, 32);
        }
        let tx = x + 60;
        let tw = w - 60 - 20;
        draw::set_draw_color(colors::TEXT);
        draw::set_font(theme::UI_FONT_BOLD, 16);
        draw::draw_text2(
            &format!("Welcome to {PRODUCT}"),
            tx,
            y + 14,
            tw,
            22,
            Align::Left,
        );
        draw::set_font(theme::UI_FONT, theme::UI_SIZE);
        draw::draw_text2(
            &format!("Version {VERSION}"),
            tx,
            y + 36,
            tw,
            16,
            Align::Left,
        );
        draw::draw_text2(
            WELCOME,
            tx,
            y + 64,
            tw,
            h - 80,
            Align::Left | Align::Top | Align::Wrap,
        );
        draw::pop_clip();
    });
    p
}

#[cfg(not(windows))]
impl FltkView {
    fn build(tx: chan::Sender<Action>) -> FltkView {
        let (w, h) = (W, H);
        let mut window = Window::new(0, 0, w, h, None);
        window.set_label(PRODUCT);
        window.set_icon(Some(glyph::app_icon()));
        window.set_color(colors::FACE);
        window.size_range(640, 420, 0, 0);

        // Menus.
        let mut menu = menu_bar(0, 0, w);
        let add = |menu: &mut fltk::menu::MenuBar, path: &str, sc: Shortcut, a: Action| {
            menu.add_emit_to(path, sc, MenuFlag::Normal, tx, a);
        };
        add(
            &mut menu,
            "&File/&Open...",
            Shortcut::Ctrl | 'o',
            Action::Open,
        );
        menu.add_emit_to(
            &format!("{RECENT_MENU}/(none)"),
            Shortcut::None,
            MenuFlag::Inactive,
            tx,
            Action::Recent(0),
        );
        if let Some(mut item) = menu.find_item(RECENT_MENU) {
            // set_flag replaces every flag, so the submenu's own is given
            // again: without it this is a plain item and its entries fall
            // into File.
            item.set_flag(MenuFlag::Submenu | MenuFlag::MenuDivider);
        }
        add(
            &mut menu,
            "&File/E&xit",
            Shortcut::Alt | Key::F4,
            Action::Exit,
        );
        // The main window has nothing to cut, copy or paste: the entries
        // are there, as in every window's Edit menu, and dimmed.
        for path in ["&Edit/Cu&t", "&Edit/&Copy", "&Edit/&Paste"] {
            menu.add_emit_to(
                path,
                Shortcut::None,
                MenuFlag::Inactive,
                tx,
                Action::Refresh,
            );
        }
        add(
            &mut menu,
            "&View/&Refresh",
            Shortcut::None | Key::F5,
            Action::Refresh,
        );
        add(
            &mut menu,
            "&Actions/Sign &On...",
            Shortcut::None,
            Action::SignOn,
        );
        add(
            &mut menu,
            "&Actions/&Change Password...",
            Shortcut::None,
            Action::ChangePassword,
        );
        add(
            &mut menu,
            "&Actions/Sign O&ff",
            Shortcut::None,
            Action::SignOff,
        );
        if let Some(mut item) = menu.find_item("&Actions/Sign O&ff") {
            item.set_flag(MenuFlag::MenuDivider);
        }
        for task in ACTION_TASKS {
            let path = format!("&Actions/{}...", task.label());
            add(&mut menu, &path, Shortcut::None, Action::Task(task));
        }
        for task in TOOL_TASKS {
            let path = format!("&Tools/{}...", task.label());
            add(&mut menu, &path, Shortcut::None, Action::Task(task));
        }
        add(
            &mut menu,
            "&Help/&Help Topics",
            Shortcut::None | Key::F1,
            Action::Help,
        );
        let about = format!("&Help/&About {PRODUCT}...");
        add(&mut menu, &about, Shortcut::None, Action::About);

        // Toolbar.
        let mut tb = Toolbar::new(0, MENU_H, w);
        for task in TOOLBAR_TASKS {
            tb.add(glyph_of(task), task.label(), move || {
                tx.send(Action::Task(task))
            });
            if task == Task::SystemConfigurations {
                tb.separator();
            }
        }
        tb.end();

        // Task pane: system selector, then the task groups.
        let top = MENU_H + Toolbar::HEIGHT + 4;
        let bottom = h - StatusBar::HEIGHT - 4;
        let mut pane = TaskPane::new(4, top, PANE_W, bottom - top);
        let mut system = None;
        pane.add_row(theme::FIELD_H, |x, y, w| {
            let lw = 48;
            let bw = 26;
            let l = controls::label(x, y, lw, theme::FIELD_H, "System:");
            let mut c = controls::combo(x + lw, y, w - lw - bw - 4, theme::FIELD_H);
            c.emit_to(tx, Action::SystemChanged);
            let mut b = controls::button(x + w - bw, y, bw, theme::FIELD_H, "");
            b.set_image(Some(glyph::image(Glyph::System, Size::Small)));
            b.set_align(Align::Center | Align::Inside | Align::ImageBackdrop);
            b.set_tooltip("System Configurations");
            b.emit_to(tx, Action::Task(Task::SystemConfigurations));
            system = Some(c.clone());
            vec![l.as_base_widget(), c.as_base_widget(), b.as_base_widget()]
        });
        let system = system.expect("system row is built");
        let mut links = Vec::new();
        pane.add_rule();
        for (title, tasks) in TASK_GROUPS {
            match title {
                Some(t) => {
                    pane.add_group(t);
                    for task in *tasks {
                        let task = *task;
                        let link =
                            pane.add_link(None, task.label(), move || tx.send(Action::Task(task)));
                        links.push((task, link));
                    }
                }
                None => pane.add_rule(),
            }
        }
        pane.end();

        let panel = welcome_panel(PANE_W + 8, top, w - PANE_W - 12, bottom - top);
        let mut status = StatusBar::new(0, h - StatusBar::HEIGHT, w);
        window.end();
        window.resizable(&panel);
        status.on_indicator(move || tx.send(Action::Task(Task::Messages)));
        FltkView {
            window,
            status,
            system,
            menu,
            tx,
            links,
        }
    }

    fn link(&self, task: Task) -> Option<Widget> {
        self.links
            .iter()
            .find(|(t, _)| *t == task)
            .map(|(_, l)| l.clone())
    }
}

/// The glyph of a toolbar task.
pub fn glyph_of(task: Task) -> qsa_glyph::Glyph {
    use qsa_glyph::Glyph;
    match task {
        Task::SystemConfigurations => Glyph::System,
        Task::Display5250 => Glyph::Terminal,
        Task::DataTransfer => Glyph::Disk,
        Task::IntegratedFileSystem => Glyph::Folder,
        Task::PrinterOutput => Glyph::Printer,
        _ => Glyph::Table,
    }
}

#[cfg(not(windows))]
impl MainView for FltkView {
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

    fn geometry(&self) -> (i32, i32, i32, i32) {
        (
            self.window.x(),
            self.window.y(),
            self.window.w(),
            self.window.h(),
        )
    }

    fn set_size(&self, w: i32, h: i32) {
        self.window.clone().set_size(w, h);
    }

    fn centre(&self) {
        qsa_ui::propdialog::center_on(&mut self.window.clone(), None);
    }

    fn set_systems(&self, names: &[String], index: Option<usize>) {
        let mut c = self.system.clone();
        c.clear();
        for n in names {
            c.add_choice(n);
        }
        c.set_value(index.map_or(-1, |i| i as i32));
        c.redraw();
    }

    fn chosen_system(&self) -> Option<String> {
        self.system.choice()
    }

    fn set_message(&self, text: &str) {
        self.status.clone().set_message(text);
    }

    fn set_status(&self, text: &str, status: Status) {
        self.status.clone().set_status(text, status);
    }

    fn indicator(&self) -> Option<String> {
        self.status.indicator()
    }

    fn set_indicator(&self, text: Option<&str>) {
        self.status.clone().set_indicator(text);
    }

    fn set_dimmed(&self, task: Task, why: Option<&str>) {
        if let Some(mut link) = self.link(task) {
            TaskPane::set_link_dimmed(&mut link, why.is_some(), why.unwrap_or_default());
        }
    }

    fn dimmed(&self, task: Task) -> bool {
        self.link(task)
            .is_some_and(|l| l.label_color() == qsa_ui::theme::colors::DISABLED_TEXT)
    }

    fn set_recent(&self, list: &[PathBuf]) {
        let tx = self.tx;
        crate::recent::fill(&mut self.menu.clone(), RECENT_MENU, list, |m, path, i| {
            m.add_emit_to(
                path,
                Shortcut::None,
                MenuFlag::Normal,
                tx,
                Action::Recent(i),
            );
        });
    }

    fn choose(&self, items: &[&'static str]) -> Option<usize> {
        let menu = fltk::menu::MenuItem::new(items);
        let chosen = menu
            .popup(fltk::app::event_x(), fltk::app::event_y())
            .and_then(|i| i.label())?;
        items.iter().position(|l| *l == chosen)
    }

    fn view(&self) -> qsa_ui::goldens::View {
        self.window.clone().into()
    }
}
