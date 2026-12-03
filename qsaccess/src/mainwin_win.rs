// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The main window on Windows: a window of the common controls with the
//! FLTK window's parts. Its menu bar, toolbar, task pane and status bar
//! send [`Action`]s down the same channel; [`crate::mainwin::Ui`] does
//! them.
//!
//! - The toolbar is the tasks' pictures; each one's name is its tip.
//! - The task pane ([`crate::taskpane_win`]) is painted as the FLTK
//!   window's is: the System list, then the groups of tasks, each a box
//!   that opens and closes under its title, with its tasks as links. A
//!   task the system's QAP version cannot do is dimmed.
//! - The welcome panel is painted: the program's icon, the product name in
//!   the heading font, the version, and the text under it, wrapped.
//! - The status bar has the message, the indicator (Messages waiting: a
//!   click opens Messages) and the system's status.
//! - Closing the window hides it; the program ends when nothing is open.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;

use qsa_ui::Owner;
use qsa_ui::Status;
use qsa_ui::chan;
use qsa_ui::native::Native;
use qsa_win32::controls::{self, Combo};
use qsa_win32::metrics::{self, scale};
use qsa_win32::{
    Accelerators, Event, Font, Handler, Hwnd, ImageList, Key, Menu, MenuItem, Rect, Reply,
    StatusBar, ToolButton, Toolbar, Window, WindowOptions, code,
};

use crate::taskpane_win::{Section, TaskPane};

use crate::mainwin::{
    ACTION_TASKS, Action, H, MainView, PANE_W, TASK_GROUPS, TOOL_TASKS, TOOLBAR_TASKS, Task, W,
    WELCOME, glyph_of,
};
use crate::{PRODUCT, VERSION};

// Commands of the menus, the accelerators and the toolbar.
const OPEN: u16 = 1001;
const EXIT: u16 = 1002;
const CUT: u16 = 1003;
const COPY: u16 = 1004;
const PASTE: u16 = 1005;
const REFRESH: u16 = 1006;
const SIGN_ON: u16 = 1007;
const CHANGE_PASSWORD: u16 = 1008;
const SIGN_OFF: u16 = 1009;
const HELP: u16 = 1010;
const ABOUT: u16 = 1011;
const NO_RECENT: u16 = 1012;
/// A task's command: this and the task's place in [`ALL_TASKS`]. The task
/// pane's links send the same.
const TASK: u16 = 1100;
/// A recent session's command: this and its place in the list.
const RECENT: u16 = 1200;

// The window's controls.
const TOOLBAR: u16 = 50;
const SYSTEM: u16 = 60;
const SYSTEMS_BUTTON: u16 = 61;
const WELCOME_PANEL: u16 = 62;
const PANE: u16 = 63;
const STATUS: u16 = 70;

/// Every task, in the order their ids follow.
const ALL_TASKS: [Task; 14] = [
    Task::DataTransfer,
    Task::Display5250,
    Task::Printer5250,
    Task::IntegratedFileSystem,
    Task::Messages,
    Task::PrinterOutput,
    Task::RunCommand,
    Task::Schemas,
    Task::RunSql,
    Task::Console5250,
    Task::ControlPanel,
    Task::SystemConfigurations,
    Task::SessionManager,
    Task::CertificateManagement,
];

fn task_id(task: Task) -> u16 {
    TASK + ALL_TASKS.iter().position(|t| *t == task).unwrap_or(0) as u16
}

fn task_of(id: u16) -> Option<Task> {
    id.checked_sub(TASK)
        .and_then(|i| ALL_TASKS.get(usize::from(i)).copied())
}

/// The menu bar, with the recent sessions.
fn menu(recent: &[PathBuf]) -> Vec<MenuItem> {
    let recent_items = if recent.is_empty() {
        vec![MenuItem::command(NO_RECENT, "(none)")]
    } else {
        recent
            .iter()
            .enumerate()
            .map(|(i, p)| MenuItem::command(RECENT + i as u16, &crate::recent::native_label(i, p)))
            .collect()
    };
    let mut actions = vec![
        MenuItem::command(SIGN_ON, "Sign &On..."),
        MenuItem::command(CHANGE_PASSWORD, "&Change Password..."),
        MenuItem::command(SIGN_OFF, "Sign O&ff"),
        MenuItem::Separator,
    ];
    actions.extend(
        ACTION_TASKS
            .iter()
            .map(|t| MenuItem::command(task_id(*t), &format!("{}...", t.label()))),
    );
    vec![
        MenuItem::submenu(
            "&File",
            vec![
                MenuItem::command(OPEN, "&Open...\tCtrl+O"),
                MenuItem::submenu("Recent Se&ssions", recent_items),
                MenuItem::Separator,
                MenuItem::command(EXIT, "E&xit\tAlt+F4"),
            ],
        ),
        MenuItem::submenu(
            "&Edit",
            vec![
                MenuItem::command(CUT, "Cu&t"),
                MenuItem::command(COPY, "&Copy"),
                MenuItem::command(PASTE, "&Paste"),
            ],
        ),
        MenuItem::submenu("&View", vec![MenuItem::command(REFRESH, "&Refresh\tF5")]),
        MenuItem::submenu("&Actions", actions),
        MenuItem::submenu(
            "&Tools",
            TOOL_TASKS
                .iter()
                .map(|t| MenuItem::command(task_id(*t), &format!("{}...", t.label())))
                .collect(),
        ),
        MenuItem::submenu(
            "&Help",
            vec![
                MenuItem::command(HELP, "&Help Topics\tF1"),
                MenuItem::command(ABOUT, &format!("&About {PRODUCT}...")),
            ],
        ),
    ]
}

/// The window's state, shared by its handler and the view.
struct Main {
    tx: chan::Sender<Action>,
    window: Cell<Option<Hwnd>>,
    toolbar: Cell<Option<Toolbar>>,
    status: Cell<Option<StatusBar>>,
    font: RefCell<Option<Font>>,
    heading: RefCell<Option<Font>>,
    /// The toolbar's images; the toolbar draws from them while it lives.
    images: RefCell<Option<ImageList>>,
    /// The System Configurations button's picture, and the welcome
    /// panel's: the system unit, small and large, for the window's DPI.
    small_system: RefCell<Option<ImageList>>,
    large_system: RefCell<Option<ImageList>>,
    /// The task pane. The System list and its button lie over its first
    /// row.
    pane: Rc<TaskPane>,
    dimmed: RefCell<HashSet<Task>>,
    indicator: RefCell<Option<String>>,
    /// Message, indicator, status: as the status bar shows them.
    parts: RefCell<[String; 3]>,
    /// What the status part says: its colour.
    status_kind: Cell<Status>,
}

/// The task pane's sections: a rule under the System list, then the
/// groups.
fn sections() -> Vec<Section> {
    let mut sections = vec![Section::Rule];
    for (title, tasks) in TASK_GROUPS {
        sections.push(match title {
            Some(title) => Section::Group(
                (*title).to_owned(),
                tasks
                    .iter()
                    .map(|task| (task_id(*task), task.label().to_owned()))
                    .collect(),
            ),
            None => Section::Rule,
        });
    }
    sections
}

impl Main {
    fn hwnd(&self) -> Hwnd {
        self.window.get().unwrap_or(Hwnd::from_raw(0))
    }

    fn send(&self, a: Action) {
        self.tx.send(a);
    }

    /// Makes the children, once the window exists.
    fn create(&self, w: Hwnd) {
        self.window.set(Some(w));
        let dpi = w.dpi();
        let mut images = ImageList::new(scale(16, dpi));
        for task in TOOLBAR_TASKS {
            images.add(&qsa_glyph::rgba_px(glyph_of(task), scale(16, dpi) as usize));
        }
        // Pictures only: a button's name is its tip.
        let buttons: Vec<ToolButton> = TOOLBAR_TASKS
            .iter()
            .enumerate()
            .map(|(i, task)| ToolButton::new(task_id(*task), "", i))
            .collect();
        self.toolbar
            .set(Some(Toolbar::create(w, TOOLBAR, &images, &buttons)));
        *self.images.borrow_mut() = Some(images);

        // The System list and its button are made before the pane they
        // lie over, which puts them above it.
        Combo::drop_list(w, SYSTEM);
        controls::button(w, SYSTEMS_BUTTON, "", false);
        self.pane.create(w, PANE);
        controls::canvas(w, WELCOME_PANEL);
        self.status.set(Some(StatusBar::create(w, STATUS)));
        qsa_win32::set_accelerators(
            w,
            Accelerators::new(&[
                (Key::Ctrl('O'), OPEN),
                (Key::Function(5), REFRESH),
                (Key::Function(1), HELP),
            ]),
        );
        self.fonts(w);
        self.disable_edit(w);
    }

    /// The fonts for the window's DPI, on every control.
    fn fonts(&self, w: Hwnd) {
        let dpi = w.dpi();
        let font = Font::message(dpi);
        w.set_font_all(&font);
        *self.font.borrow_mut() = Some(font);
        self.pane.set_font(Font::message(dpi));
        // The system unit, as the FLTK window shows it on the System
        // Configurations button and in the welcome panel.
        let glyph = |size: i32| {
            let mut list = ImageList::new(size);
            list.add(&qsa_glyph::rgba_px(qsa_glyph::Glyph::System, size as usize));
            list
        };
        let small = glyph(scale(16, dpi));
        controls::set_button_images(w.item(SYSTEMS_BUTTON), &small);
        *self.small_system.borrow_mut() = Some(small);
        *self.large_system.borrow_mut() = Some(glyph(scale(32, dpi)));
        *self.heading.borrow_mut() = Some(Font::heading(dpi));
    }

    /// The Edit menu's entries are there, as in every window's, and
    /// dimmed: the main window has nothing to cut, copy or paste.
    fn disable_edit(&self, w: Hwnd) {
        if let Some(m) = Menu::of_window(w) {
            for id in [CUT, COPY, PASTE, NO_RECENT] {
                m.set_enabled(id, false);
            }
        }
    }

    fn layout(&self, w: Hwnd, width: i32, height: i32) {
        let dpi = w.dpi();
        let s = |v: i32| scale(v, dpi);
        let (Some(toolbar), Some(status)) = (self.toolbar.get(), self.status.get()) else {
            return;
        };
        let th = toolbar.size().1;
        toolbar.hwnd().set_rect(Rect::new(0, 0, width, th));
        status.place();
        let sh = status.height();
        self.place_parts(width);

        let top = th + s(4);
        let bottom = height - sh - s(4);
        let ph = (bottom - top).max(s(40));
        // The task pane, and over its first row the System list and its
        // button, beside the label the pane draws.
        let pane = w.item(PANE);
        let (px, pw) = (s(4), s(PANE_W));
        pane.set_rect(Rect::new(px, top, pw, ph));
        let inside = pane.client_rect().width;
        let edge = (pw - inside) / 2;
        let field = TaskPane::field_rect(dpi, inside);
        let (fx, fy) = (px + edge + field.x, top + edge + field.y);
        let bw = s(26);
        w.item(SYSTEM)
            .set_rect(Rect::new(fx, fy, field.width - bw - s(4), s(300)));
        w.item(SYSTEMS_BUTTON)
            .set_rect(Rect::new(fx + field.width - bw, fy, bw, field.height));
        pane.redraw();
        let wx = px + pw + s(4);
        w.item(WELCOME_PANEL)
            .set_rect(Rect::new(wx, top, (width - wx - s(4)).max(s(40)), ph));
        w.item(WELCOME_PANEL).redraw();
    }

    /// The status bar's parts: the message, the indicator (only while
    /// there is one, as the FLTK bar shows it), and the system's status.
    fn place_parts(&self, width: i32) {
        let Some(status) = self.status.get() else {
            return;
        };
        let dpi = self.hwnd().dpi();
        // FLTK's widths (`StatusBar::INDICATOR_W`, `STATUS_W`), and the
        // status part also holds the size grip.
        let (ind, st) = (scale(152, dpi), scale(180 + 16, dpi));
        if self.indicator.borrow().is_some() {
            status.set_parts(&[(width - ind - st).max(scale(100, dpi)), width - st, -1]);
        } else {
            status.set_parts(&[(width - st).max(scale(100, dpi)), width - st, -1]);
        }
        self.show_parts();
    }

    fn show_parts(&self) {
        let Some(status) = self.status.get() else {
            return;
        };
        let colour = qsa_ui::native::status_colour(self.status_kind.get());
        for (i, t) in self.parts.borrow().iter().enumerate() {
            status.set_text_coloured(i, t, if i == 2 { colour } else { None });
        }
    }

    fn paint_welcome(&self, canvas: &mut qsa_win32::Canvas) {
        let dpi = self.hwnd().dpi();
        let s = |v: i32| scale(v, dpi);
        canvas.fill(metrics::window_background());
        if let Some(images) = self.large_system.borrow().as_ref() {
            canvas.image(images, 0, s(16), s(16));
        }
        let (tx, tw) = (s(60), canvas.width() - s(80));
        let text = metrics::window_text();
        if let Some(f) = self.heading.borrow().as_ref() {
            canvas.text(
                (tx, s(14), tx + tw, s(40)),
                &format!("Welcome to {PRODUCT}"),
                f,
                text,
                false,
            );
        }
        if let Some(f) = self.font.borrow().as_ref() {
            canvas.text(
                (tx, s(40), tx + tw, s(58)),
                &format!("Version {VERSION}"),
                f,
                text,
                false,
            );
            canvas.text(
                (tx, s(68), tx + tw, canvas.height() - s(16)),
                WELCOME,
                f,
                text,
                true,
            );
        }
    }

    fn command(&self, id: u16, code: u16) {
        let action = match (id, code) {
            (SYSTEM, code::COMBO_SELECTION) => Action::SystemChanged,
            (SYSTEM, _) => return,
            (SYSTEMS_BUTTON, code::CLICKED) => Action::Task(Task::SystemConfigurations),
            (OPEN, _) => Action::Open,
            (EXIT, _) => Action::Exit,
            (REFRESH, _) => Action::Refresh,
            (SIGN_ON, _) => Action::SignOn,
            (CHANGE_PASSWORD, _) => Action::ChangePassword,
            (SIGN_OFF, _) => Action::SignOff,
            (HELP, _) => Action::Help,
            (ABOUT, _) => Action::About,
            (id, _) if id >= RECENT => Action::Recent(usize::from(id - RECENT)),
            (id, _) => match task_of(id) {
                Some(t) => Action::Task(t),
                None => return,
            },
        };
        self.send(action);
    }
}

struct MainHandler(Rc<Main>);

impl Handler for MainHandler {
    fn event(&self, w: Hwnd, event: Event<'_>) -> Reply {
        let m = &self.0;
        match event {
            Event::Create => {
                m.create(w);
                Reply::Default
            }
            Event::Size { width, height, .. } => {
                m.layout(w, width, height);
                Reply::Handled
            }
            Event::DpiChanged { .. } => {
                m.fonts(w);
                let r = w.client_rect();
                m.layout(w, r.width, r.height);
                Reply::Handled
            }
            Event::MinSize(size) => {
                *size = (scale(640, w.dpi()), scale(420, w.dpi()));
                Reply::Handled
            }
            Event::Command { id, code } => {
                m.command(id, code);
                Reply::Handled
            }
            Event::StatusClick {
                id: STATUS,
                part: 1,
            } => {
                if m.indicator.borrow().is_some() {
                    m.send(Action::Task(Task::Messages));
                }
                Reply::Handled
            }
            Event::Draw {
                id: WELCOME_PANEL,
                canvas,
            } => {
                m.paint_welcome(canvas);
                Reply::Handled
            }
            Event::ToolTip { id, text } => {
                if let Some(task) = task_of(id) {
                    *text = task.label().to_owned();
                }
                Reply::Handled
            }
            Event::Close => {
                w.set_visible(false);
                Reply::Handled
            }
            Event::Help => {
                m.send(Action::Help);
                Reply::Handled
            }
            _ => Reply::Default,
        }
    }
}

/// The view [`crate::mainwin::Ui`] works through.
struct NativeView {
    main: Rc<Main>,
    owner: Native,
}

/// Makes the main window, not shown.
pub fn build(tx: chan::Sender<Action>) -> Rc<dyn MainView> {
    let pane = TaskPane::new("System:", sections(), move |id| {
        if let Some(task) = task_of(id) {
            tx.send(Action::Task(task));
        }
    });
    let main = Rc::new(Main {
        tx,
        window: Cell::new(None),
        toolbar: Cell::new(None),
        status: Cell::new(None),
        font: RefCell::new(None),
        heading: RefCell::new(None),
        images: RefCell::new(None),
        small_system: RefCell::new(None),
        large_system: RefCell::new(None),
        pane,
        dimmed: RefCell::new(HashSet::new()),
        indicator: RefCell::new(None),
        parts: RefCell::new(Default::default()),
        status_kind: Cell::new(Status::Neutral),
    });
    let dpi = metrics::system_dpi();
    let hwnd = Window::create(
        WindowOptions {
            title: PRODUCT,
            size: Some((scale(W, dpi), scale(H, dpi))),
            menu: Some(Menu::bar(&menu(&[]))),
            owner: None,
            dialog_keys: true,
        },
        Rc::new(MainHandler(main.clone())),
    )
    .expect("the main window can be made");
    main.window.set(Some(hwnd));
    main.disable_edit(hwnd);
    let r = hwnd.client_rect();
    main.layout(hwnd, r.width, r.height);
    Rc::new(NativeView {
        main,
        owner: Native(hwnd),
    })
}

impl NativeView {
    fn hwnd(&self) -> Hwnd {
        self.owner.0
    }

    fn set_part(&self, i: usize, text: &str) {
        self.main.parts.borrow_mut()[i] = text.to_owned();
        self.main.show_parts();
    }
}

impl MainView for NativeView {
    fn owner(&self) -> &dyn Owner {
        &self.owner
    }

    fn shown(&self) -> bool {
        self.hwnd().exists() && self.hwnd().visible()
    }

    fn show(&self) {
        self.hwnd().set_visible(true);
        self.hwnd().bring_to_front();
    }

    fn hide(&self) {
        self.hwnd().set_visible(false);
    }

    /// The size is the client area's, as the FLTK window's is, so that
    /// a size saved by either fits the other.
    fn geometry(&self) -> (i32, i32, i32, i32) {
        let r = self.hwnd().screen_rect();
        let c = self.hwnd().client_rect();
        let dpi = self.hwnd().dpi();
        let u = |v: i32| metrics::unscale(v, dpi);
        (r.x, r.y, u(c.width), u(c.height))
    }

    fn set_size(&self, w: i32, h: i32) {
        let dpi = self.hwnd().dpi();
        self.hwnd().set_client_size(scale(w, dpi), scale(h, dpi));
    }

    fn centre(&self) {
        // The main monitor's work area, in pixels.
        let a = qsa_win32::runtime::work_area();
        let (sx, sy, sw, sh) = (a.x, a.y, a.width, a.height);
        let r = self.hwnd().screen_rect();
        let x = sx + ((sw - r.width) / 2).max(0);
        let y = sy + ((sh - r.height) / 2).max(0);
        self.hwnd().set_rect(Rect::new(x, y, r.width, r.height));
    }

    fn set_systems(&self, names: &[String], index: Option<usize>) {
        let c = Combo::of(self.hwnd().item(SYSTEM));
        c.clear();
        for n in names {
            c.add(n);
        }
        c.select(index);
    }

    fn chosen_system(&self) -> Option<String> {
        let c = Combo::of(self.hwnd().item(SYSTEM));
        c.selected().map(|i| c.entry(i))
    }

    fn set_message(&self, text: &str) {
        self.set_part(0, text);
    }

    fn set_status(&self, text: &str, status: Status) {
        self.main.parts.borrow_mut()[2] = text.to_owned();
        self.main.status_kind.set(status);
        self.main.show_parts();
    }

    fn indicator(&self) -> Option<String> {
        self.main.indicator.borrow().clone()
    }

    fn set_indicator(&self, text: Option<&str>) {
        *self.main.indicator.borrow_mut() = text.map(str::to_owned);
        self.main.parts.borrow_mut()[1] = text.unwrap_or_default().to_owned();
        self.main.place_parts(self.hwnd().client_rect().width);
    }

    fn set_dimmed(&self, task: Task, why: Option<&str>) {
        {
            let mut d = self.main.dimmed.borrow_mut();
            if why.is_some() {
                d.insert(task);
            } else {
                d.remove(&task);
            }
        }
        self.main.pane.set_dimmed(task_id(task), why.is_some());
    }

    fn dimmed(&self, task: Task) -> bool {
        self.main.dimmed.borrow().contains(&task)
    }

    fn set_recent(&self, list: &[PathBuf]) {
        self.hwnd().set_menu(Menu::bar(&menu(list)));
        self.main.disable_edit(self.hwnd());
        Menu::redraw_bar(self.hwnd());
    }

    fn choose(&self, items: &[&'static str]) -> Option<usize> {
        let entries: Vec<MenuItem> = items
            .iter()
            .enumerate()
            .map(|(i, l)| MenuItem::command(1 + i as u16, l))
            .collect();
        let chosen = Menu::popup(&entries).choose(self.hwnd(), None)?;
        qsa_ui::native::after_modal();
        Some(usize::from(chosen) - 1)
    }

    fn view(&self) -> qsa_ui::goldens::View {
        let w = self.hwnd();
        qsa_ui::goldens::View::image(move || {
            w.set_visible(true);
            for _ in 0..10 {
                let _ = qsa_ui::rt::wait_for(0.03);
            }
            let picture = qsa_win32::capture(w);
            w.set_visible(false);
            picture
                .map(|p| qsa_ui::native::to_rgb(&p))
                .unwrap_or(qsa_ui::snapshot::Rgb {
                    w: 1,
                    h: 1,
                    px: vec![0, 0, 0],
                })
        })
    }
}
