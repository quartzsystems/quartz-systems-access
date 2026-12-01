// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The installer's windows, in the program's own look: the install wizard
//! (Welcome, Licence, Install for, Location, Options, Ready, Progress,
//! Finish), and the Uninstall and Repair dialogs.

use qsa_ui::Owner;
use qsa_ui::chan;
#[cfg(not(windows))]
use qsa_ui::chan::Emit;
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

#[cfg(not(windows))]
use fltk::button::Button;
#[cfg(not(windows))]
use fltk::button::CheckButton;
#[cfg(not(windows))]
use fltk::button::RadioRoundButton;
#[cfg(not(windows))]
use fltk::enums::Align;
#[cfg(not(windows))]
use fltk::enums::FrameType;
#[cfg(not(windows))]
use fltk::frame::Frame;
#[cfg(not(windows))]
use fltk::group::Group;
#[cfg(not(windows))]
use fltk::input::Input;
#[cfg(not(windows))]
use fltk::misc::Progress;
#[cfg(not(windows))]
use fltk::prelude::*;
#[cfg(not(windows))]
use fltk::text::TextBuffer;
#[cfg(not(windows))]
use fltk::text::TextDisplay;
#[cfg(not(windows))]
use fltk::window::Window;
#[cfg(not(windows))]
use qsa_ui::controls;
#[cfg(not(windows))]
use qsa_ui::controls::Switch;
#[cfg(not(windows))]
use qsa_ui::glyph;
use qsa_ui::glyph::Glyph;
#[cfg(not(windows))]
use qsa_ui::glyph::Size;
#[cfg(not(windows))]
use qsa_ui::propdialog::center_on;
#[cfg(not(windows))]
use qsa_ui::theme;
#[cfg(not(windows))]
use qsa_ui::theme::colors;
use qsa_ui::{MessageBox, msgdetails};

use crate::install::{self, Report};
use crate::manifest::{Manifest, Scope};
use crate::plan::{self, Options};

/// Window width.
pub const W: i32 = 500;
/// Window height.
pub const H: i32 = 380;
pub(crate) const HEADER_H: i32 = 58;

/// The pages, in order: their names (for screenshots), titles and
/// subtitles.
pub const PAGES: [(&str, &str, &str); 8] = [
    (
        "welcome",
        "Welcome",
        concat!(
            "This installs QS/400 Access for Desktop V",
            env!("CARGO_PKG_VERSION_MAJOR"),
            "R",
            env!("CARGO_PKG_VERSION_MINOR"),
            "M",
            env!("CARGO_PKG_VERSION_PATCH"),
            " on this computer."
        ),
    ),
    (
        "licence",
        "Licence Agreement",
        "Read the licence terms before you install.",
    ),
    (
        "install-for",
        "Install For",
        "Choose who can use QS/400 Access for Desktop on this computer.",
    ),
    (
        "location",
        "Install Location",
        "Choose the folder to install the program in.",
    ),
    (
        "options",
        "Shortcuts and File Types",
        "Choose what Setup adds to this computer.",
    ),
    (
        "ready",
        "Ready to Install",
        "Check your choices, then select Install.",
    ),
    (
        "progress",
        "Installing",
        "Please wait while QS/400 Access for Desktop is installed.",
    ),
    ("finish", "Setup Complete", ""),
];

const PAGE_READY: usize = 5;
const PAGE_PROGRESS: usize = 6;
const PAGE_FINISH: usize = 7;

/// The project's MIT licence, as hard-wrapped in the file.
const LICENSE_FILE: &str = include_str!("../../LICENSE");

/// The licence page's text: [`LICENSE_FILE`] with each paragraph on one
/// line, so the text box wraps it to its own width.
pub fn licence() -> String {
    LICENSE_FILE
        .replace('\r', "")
        .split("\n\n")
        .map(|p| p.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// What happened, for the Finish page.
#[derive(Debug)]
pub enum Outcome {
    Done(Report),
    Failed(String, Option<qsa_msg::Message>),
}

/// Messages from the worker thread.
enum FromWork {
    Progress(f32, String),
    Finished(Outcome),
}

/// What the wizard's controls ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    Back,
    Next,
    Cancel,
    /// The licence was accepted, or declined.
    Accept(bool),
    /// Just me or All users was chosen.
    Scope(Scope),
    /// The folder was typed in.
    DirEdited,
    Browse,
}

/// What the pages hold that the user chooses.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Choices {
    pub accepted: bool,
    pub all_users: bool,
    pub dir: String,
    pub start_menu: bool,
    pub desktop: bool,
    pub assoc: bool,
    pub launch: bool,
}

/// The texts the pages show that do not change.
#[derive(Clone)]
pub(crate) struct Texts {
    pub title: String,
    pub welcome: String,
    pub licence: String,
    pub just_me: &'static str,
    pub all_users: &'static str,
    pub start_menu: &'static str,
}

/// What the wizard's logic asks of its window.
pub(crate) trait WizardView {
    fn owner(&self) -> &dyn Owner;
    fn shown(&self) -> bool;
    /// Centres the window on the main monitor and shows it.
    fn show(&self);
    fn hide(&self);
    fn title(&self) -> String;
    /// Shows page `i` under `title` and `subtitle`, with Back on or off,
    /// Next's label and whether it is on, and Cancel shown or not.
    #[allow(clippy::too_many_arguments)]
    fn set_page(
        &self,
        i: usize,
        title: &str,
        subtitle: &str,
        back: bool,
        next: &str,
        next_on: bool,
        cancel: bool,
    );
    fn set_header_title(&self, title: &str);
    fn set_next_enabled(&self, on: bool);
    fn choices(&self) -> Choices;
    fn set_choices(&self, c: &Choices);
    fn set_dir(&self, dir: &str);
    fn set_summary(&self, text: &str);
    fn set_progress(&self, fraction: f32, text: &str);
    /// The Finish page's text, and whether Start is offered.
    fn set_finish(&self, text: &str, launch: bool);
    fn view(&self) -> qsa_ui::goldens::View;
}

/// The wizard drawn with FLTK (every platform but Windows).
#[cfg(not(windows))]
struct FltkWizard {
    window: Window,
    title: Frame,
    subtitle: Frame,
    pages: Vec<Group>,
    next: Button,
    cancel: Button,
    back_sw: Switch,
    next_sw: Switch,
    accept: RadioRoundButton,
    just_me: RadioRoundButton,
    all_users: RadioRoundButton,
    dir: Input,
    start_menu: CheckButton,
    desktop: CheckButton,
    assoc: CheckButton,
    summary: TextBuffer,
    progress: Progress,
    progress_text: Frame,
    finish_text: TextBuffer,
    launch: CheckButton,
}

#[cfg(not(windows))]
fn build_fltk(t: &Texts, tx: chan::Sender<Act>) -> FltkWizard {
    let mut window = Window::new(0, 0, W, H, None);
    window.set_label(&t.title);
    window.set_icon(Some(glyph::app_icon()));
    window.set_color(colors::FACE);
    window.make_modal(false);

    // Header band.
    let mut band = Frame::new(0, 0, W, HEADER_H, None);
    band.set_frame(FrameType::FlatBox);
    band.set_color(colors::WINDOW);
    let mut title = Frame::new(16, 8, W - 80, 20, None);
    title.set_label_font(theme::UI_FONT_BOLD);
    title.set_label_size(theme::UI_SIZE);
    title.set_align(Align::Left | Align::Inside);
    let mut subtitle = Frame::new(30, 28, W - 94, 24, None);
    subtitle.set_label_size(theme::UI_SIZE);
    subtitle.set_align(Align::Left | Align::Top | Align::Inside | Align::Wrap);
    let mut icon = Frame::new(W - 48, 13, 32, 32, None);
    icon.set_image(Some(glyph::image(Glyph::Terminal, Size::Large)));
    let mut rule = Frame::new(0, HEADER_H, W, 1, None);
    rule.set_frame(FrameType::FlatBox);
    rule.set_color(colors::BORDER_LIGHT);

    let (px, py, pw, ph) = (24, HEADER_H + 14, W - 48, H - HEADER_H - 14 - 56);
    let mut pages = Vec::new();
    let mut page = |build: &mut dyn FnMut()| {
        let g = Group::new(px, py, pw, ph, None);
        build();
        g.end();
        pages.push(g);
    };

    // Welcome.
    page(&mut || {
        para(px, py, pw, ph, &t.welcome);
    });

    // Licence.
    let mut accept = None;
    page(&mut || {
        let _ = text_box(px, py, pw, ph - 54, &t.licence);
        let g = Group::new(px, py + ph - 48, pw, 48, None);
        let a = controls::radio(px, py + ph - 46, pw, 20, "I accept the licence terms");
        let mut d = controls::radio(
            px,
            py + ph - 24,
            pw,
            20,
            "I do not accept the licence terms",
        );
        d.set_value(true);
        g.end();
        accept = Some((a, d));
    });
    let (mut accept, mut decline) = accept.expect("licence page");

    // Install for.
    let mut scope = None;
    page(&mut || {
        let g = Group::new(px, py, pw, ph, None);
        let mut me = controls::radio(px, py, pw, 20, "Just me");
        para(px + 20, py + 22, pw - 20, 34, t.just_me);
        let all = controls::radio(px, py + 66, pw, 20, "All users");
        para(px + 20, py + 88, pw - 20, 34, t.all_users);
        g.end();
        me.set_value(true);
        scope = Some((me, all));
    });
    let (mut just_me, mut all_users) = scope.expect("scope page");

    // Location.
    let mut loc = None;
    page(&mut || {
        para(
            px,
            py,
            pw,
            34,
            "Setup will install QS/400 Access for Desktop in this folder. To use another, type it or select Browse.",
        );
        let mut dir = controls::field(px, py + 44, pw - theme::BUTTON_W - 8, theme::FIELD_H);
        dir.set_value(&plan::default_dir(Scope::User).display().to_string());
        let b = controls::button(
            px + pw - theme::BUTTON_W,
            py + 44,
            theme::BUTTON_W,
            theme::BUTTON_H,
            "Browse...",
        );
        loc = Some((dir, b));
    });
    let (mut dir, mut browse) = loc.expect("location page");

    // Options.
    let mut opt = None;
    page(&mut || {
        let a = controls::check(px, py, pw, 20, t.start_menu);
        a.set_checked(true);
        let b = controls::check(px, py + 26, pw, 20, "A shortcut on the desktop");
        b.set_checked(true);
        let c = controls::check(
            px,
            py + 52,
            pw,
            20,
            "Open .qsd, .qsp, .qkm, .qsm and .qdx files with QS/400 Access for Desktop",
        );
        c.set_checked(true);
        opt = Some((a, b, c));
    });
    let (start_menu, desktop, assoc) = opt.expect("options page");

    // Ready.
    let mut ready = None;
    page(&mut || {
        ready = Some(text_box(px, py, pw, ph, "").1);
    });
    let summary = ready.expect("ready page");

    // Progress.
    let mut prog = None;
    page(&mut || {
        let t = controls::label(px, py + 10, pw, 20, "Preparing");
        let mut p = Progress::new(px, py + 36, pw, 18, None);
        p.set_frame(FrameType::DownBox);
        p.set_color(colors::WINDOW);
        p.set_selection_color(colors::SELECTION);
        p.set_minimum(0.0);
        p.set_maximum(1.0);
        prog = Some((p, t));
    });
    let (progress, progress_text) = prog.expect("progress page");

    // Finish.
    let mut fin = None;
    page(&mut || {
        let (_, buf) = text_box(px, py, pw, ph - 30, "");
        let l = controls::check(px, py + ph - 22, pw, 20, "Start QS/400 Access for Desktop");
        l.set_checked(true);
        fin = Some((buf, l));
    });
    let (finish_text, launch) = fin.expect("finish page");

    // Buttons.
    let mut sep = Frame::new(0, H - 46, W, 1, None);
    sep.set_frame(FrameType::FlatBox);
    sep.set_color(colors::BORDER_LIGHT);
    let (bw, bh) = (theme::BUTTON_W, theme::BUTTON_H);
    let by = H - 12 - bh;
    let mut back = controls::button(W - 12 - 3 * bw - 24, by, bw, bh, "< Back");
    let mut next = controls::default_button(W - 12 - 2 * bw - 12, by, bw, bh, "Next >");
    let mut cancel = controls::button(W - 12 - bw, by, bw, bh, "Cancel");
    window.end();
    let back_sw = Switch::for_button(&mut back);
    let next_sw = Switch::for_button(&mut next);
    back.emit_to(tx, Act::Back);
    next.emit_to(tx, Act::Next);
    cancel.emit_to(tx, Act::Cancel);
    window.set_callback(move |_| tx.send(Act::Cancel));
    accept.emit_to(tx, Act::Accept(true));
    decline.emit_to(tx, Act::Accept(false));
    just_me.emit_to(tx, Act::Scope(Scope::User));
    all_users.emit_to(tx, Act::Scope(Scope::Machine));
    dir.set_trigger(fltk::enums::CallbackTrigger::Changed);
    dir.emit_to(tx, Act::DirEdited);
    browse.emit_to(tx, Act::Browse);
    FltkWizard {
        window,
        title,
        subtitle,
        pages,
        next,
        cancel,
        back_sw,
        next_sw,
        accept,
        just_me,
        all_users,
        dir,
        start_menu,
        desktop,
        assoc,
        summary,
        progress,
        progress_text,
        finish_text,
        launch,
    }
}

#[cfg(not(windows))]
impl WizardView for FltkWizard {
    fn owner(&self) -> &dyn Owner {
        &self.window
    }

    fn shown(&self) -> bool {
        self.window.shown()
    }

    fn show(&self) {
        let mut w = self.window.clone();
        center_on(&mut w, None);
        qsa_ui::propdialog::show_placed(&mut w);
    }

    fn hide(&self) {
        self.window.clone().hide();
    }

    fn title(&self) -> String {
        self.window.label()
    }

    fn set_page(
        &self,
        i: usize,
        title: &str,
        subtitle: &str,
        back: bool,
        next: &str,
        next_on: bool,
        cancel: bool,
    ) {
        for (n, g) in self.pages.iter().enumerate() {
            let mut g = g.clone();
            if n == i {
                g.show();
            } else {
                g.hide();
            }
        }
        self.title.clone().set_label(title);
        self.subtitle.clone().set_label(subtitle);
        self.back_sw.set_enabled(back);
        self.next.clone().set_label(next);
        self.next_sw.set_enabled(next_on);
        let mut c = self.cancel.clone();
        if cancel {
            c.show();
        } else {
            c.hide();
        }
        self.window.clone().redraw();
    }

    fn set_header_title(&self, title: &str) {
        self.title.clone().set_label(title);
    }

    fn set_next_enabled(&self, on: bool) {
        self.next_sw.set_enabled(on);
    }

    fn choices(&self) -> Choices {
        Choices {
            accepted: self.accept.value(),
            all_users: self.all_users.value(),
            dir: self.dir.value(),
            start_menu: self.start_menu.is_checked(),
            desktop: self.desktop.is_checked(),
            assoc: self.assoc.is_checked(),
            launch: self.launch.is_checked(),
        }
    }

    fn set_choices(&self, c: &Choices) {
        self.all_users.clone().set_value(c.all_users);
        self.just_me.clone().set_value(!c.all_users);
        self.dir.clone().set_value(&c.dir);
        self.start_menu.set_checked(c.start_menu);
        self.desktop.set_checked(c.desktop);
        self.assoc.set_checked(c.assoc);
    }

    fn set_dir(&self, dir: &str) {
        self.dir.clone().set_value(dir);
    }

    fn set_summary(&self, text: &str) {
        self.summary.clone().set_text(text);
    }

    fn set_progress(&self, fraction: f32, text: &str) {
        self.progress.clone().set_value(f64::from(fraction));
        self.progress_text.clone().set_label(text);
    }

    fn set_finish(&self, text: &str, launch: bool) {
        self.finish_text.clone().set_text(text);
        if !launch {
            self.launch.set_checked(false);
            self.launch.clone().hide();
        }
    }

    fn view(&self) -> qsa_ui::goldens::View {
        self.window.clone().into()
    }
}

#[cfg(not(windows))]
fn text_box(x: i32, y: i32, w: i32, h: i32, text: &str) -> (TextDisplay, TextBuffer) {
    let mut buf = TextBuffer::default();
    buf.set_text(text);
    let mut d = TextDisplay::new(x, y, w, h, None);
    d.set_buffer(buf.clone());
    d.set_frame(FrameType::DownBox);
    d.set_color(colors::WINDOW);
    d.set_text_font(theme::UI_FONT);
    d.set_text_size(theme::UI_SIZE);
    d.wrap_mode(fltk::text::WrapMode::AtBounds, 0);
    d.set_scrollbar_size(16);
    (d, buf)
}

#[cfg(not(windows))]
fn para(x: i32, y: i32, w: i32, h: i32, text: &str) -> Frame {
    let mut f = controls::label(x, y, w, h, text);
    f.set_align(Align::Left | Align::Top | Align::Inside | Align::Wrap);
    f
}

/// The install wizard.
pub struct Wizard {
    view: Box<dyn WizardView>,
    rx: chan::Receiver<Act>,
    page: Cell<usize>,
    /// The folder was typed or browsed to: choosing a scope leaves it.
    dir_edited: Cell<bool>,
    existing: Option<Manifest>,
}

/// What the Options page calls the start menu entries here.
fn start_menu_label() -> &'static str {
    if cfg!(windows) {
        "Start menu shortcuts (Quartz Systems folder)"
    } else {
        "Applications menu entries"
    }
}

impl Wizard {
    /// Builds the wizard, without showing it. `existing` is an install to
    /// upgrade.
    pub fn build(existing: Option<Manifest>) -> Wizard {
        let upgrade = existing.as_ref().map(|m| {
            format!(
                "Release {} is installed in {}. Setup will upgrade it to {}. Your settings, \
                 system configurations and session files are kept.\n\n",
                m.release,
                m.dir.display(),
                crate::RELEASE
            )
        });
        let texts = Texts {
            title: format!("{} Setup", crate::PRODUCT),
            welcome: format!(
                "{}Setup will guide you through installing {}.\n\n\
                 Select Next to continue.",
                upgrade.unwrap_or_default(),
                crate::PRODUCT
            ),
            licence: licence(),
            just_me: if cfg!(windows) {
                "In your own folders, for your account only. No administrator rights are needed."
            } else {
                "In your home folder, for your account only."
            },
            all_users: if cfg!(windows) {
                "In Program Files, for everyone who uses this computer. Windows asks for administrator rights."
            } else {
                "In /opt, for everyone who uses this computer. Setup must be run as root."
            },
            start_menu: start_menu_label(),
        };
        let (tx, rx) = chan::channel::<Act>();
        #[cfg(windows)]
        let view = crate::ui_win::build(&texts, tx);
        #[cfg(not(windows))]
        let view: Box<dyn WizardView> = Box::new(build_fltk(&texts, tx));
        let w = Wizard {
            view,
            rx,
            page: Cell::new(0),
            dir_edited: Cell::new(false),
            existing,
        };
        let mut c = Choices {
            accepted: false,
            all_users: false,
            dir: plan::default_dir(Scope::User).display().to_string(),
            start_menu: true,
            desktop: true,
            assoc: true,
            launch: true,
        };
        if let Some(m) = &w.existing {
            c.all_users = m.scope == Scope::Machine;
            c.dir = m.dir.display().to_string();
            c.start_menu = m.start_menu;
            c.desktop = m.desktop_shortcut;
            c.assoc = m.associations;
            w.dir_edited.set(true);
        }
        w.view.set_choices(&c);
        w.show_page(0);
        w
    }

    /// The window as a screenshot view.
    pub fn view(&self) -> qsa_ui::goldens::View {
        self.view.view()
    }

    /// Shows page `i`.
    pub fn show_page(&self, i: usize) {
        self.page.set(i);
        let (_, t, s) = PAGES[i];
        let next = match i {
            PAGE_READY => "Install",
            PAGE_FINISH => "Finish",
            _ => "Next >",
        };
        let accepted = self.view.choices().accepted;
        if i == PAGE_READY {
            self.view.set_summary(&self.summary_text());
        }
        self.view.set_page(
            i,
            t,
            s,
            i > 0 && i < PAGE_PROGRESS,
            next,
            i != PAGE_PROGRESS && (i != 1 || accepted),
            i != PAGE_FINISH && i != PAGE_PROGRESS,
        );
    }

    /// Sets the install folder shown on the Location page.
    pub fn set_location(&self, dir: &Path) {
        self.view.set_dir(&dir.display().to_string());
        self.dir_edited.set(true);
    }

    /// Sets how far the Progress page shows the install has got.
    pub fn set_progress(&self, fraction: f32, text: &str) {
        self.view.set_progress(fraction, text);
    }

    /// The choices made.
    pub fn options(&self) -> Options {
        let c = self.view.choices();
        let scope = if c.all_users {
            Scope::Machine
        } else {
            Scope::User
        };
        Options {
            scope,
            dir: PathBuf::from(c.dir.trim()),
            start_menu: c.start_menu,
            desktop_shortcut: c.desktop,
            associations: c.assoc,
        }
    }

    fn summary_text(&self) -> String {
        let o = self.options();
        let yes = |b: bool| if b { "Yes" } else { "No" };
        format!(
            "{}\n\nInstall for:\n    {}\n\nFolder:\n    {}\n\n{}:\n    {}\n\nDesktop shortcut:\n    {}\n\nOpen .qsd, .qsp, .qkm, .qsm and .qdx files:\n    {}",
            match &self.existing {
                Some(m) => format!("Upgrade {} to {}.", m.release, crate::RELEASE),
                None => format!("Install {} {}.", crate::PRODUCT, crate::RELEASE),
            },
            match o.scope {
                Scope::User => "Just me",
                Scope::Machine => "All users",
            },
            o.dir.display(),
            start_menu_label(),
            yes(o.start_menu),
            yes(o.desktop_shortcut),
            yes(o.associations),
        )
    }

    /// Shows how an install went, on the Finish page.
    pub fn show_outcome(&self, o: &Outcome) {
        let text = match o {
            Outcome::Done(r) => {
                let mut t = r.message().text;
                if !r.warnings.is_empty() {
                    t.push_str("\n\nPlease note:\n");
                    for w in &r.warnings {
                        t.push_str(&format!("  - {w}\n"));
                    }
                }
                t
            }
            Outcome::Failed(why, m) => match m {
                Some(m) => format!("{}\n\n{}\n\nMessage ID: {}", m.text, m.recovery, m.id),
                None => format!(
                    "QS/400 Access for Desktop was not installed: {why}.\n\nNothing was left behind. The details are in the installer log."
                ),
            },
        };
        let failed = matches!(o, Outcome::Failed(..));
        self.view.set_finish(&text, !failed);
        if failed {
            self.view.set_header_title("Setup Did Not Complete");
        }
    }

    /// What the controls asked for, other than moving between pages.
    fn act(&self, a: Act) {
        match a {
            Act::Accept(on) => self.view.set_next_enabled(on),
            // A choice of scope moves the folder to that scope's default,
            // unless the user typed one.
            Act::Scope(s) => {
                if !self.dir_edited.get() {
                    self.view
                        .set_dir(&plan::default_dir(s).display().to_string());
                }
            }
            Act::DirEdited => self.dir_edited.set(true),
            Act::Browse => {
                let start = PathBuf::from(self.view.choices().dir);
                if let Some(v) = qsaccess::files::choose_folder(&start, "Install Location") {
                    self.set_location(&v);
                }
            }
            Act::Back | Act::Next | Act::Cancel => {}
        }
    }
}

/// Asks to close a running QS/400 Access for Desktop and closes it. False
/// if it is still running (the user said no, or it did not close).
pub fn close_running(parent: Option<&dyn Owner>, ask: bool) -> bool {
    if !crate::running::is_running() {
        return true;
    }
    if ask {
        let a = MessageBox::new(
            &format!("{} Setup", crate::PRODUCT),
            "QS/400 Access for Desktop is running. Setup must close it to go on.\n\n\
             Open sessions will be disconnected. Unsaved changes to session settings and macros are lost.",
        )
        .buttons(&["Close It", "Cancel"], 0, 1)
        .run(parent);
        if a != 0 {
            return false;
        }
    }
    crate::running::close()
}

/// Runs the wizard. Returns the exit code.
pub fn run_wizard(installer: &Path) -> i32 {
    let existing = plan::existing();
    let w = Wizard::build(existing);
    w.view.show();
    let (wtx, wrx) = mpsc::channel::<FromWork>();
    let mut result = crate::exit::CANCELLED;
    while w.view.shown() {
        qsa_ui::rt::wait();
        while let Ok(m) = wrx.try_recv() {
            match m {
                FromWork::Progress(f, t) => w.set_progress(f, &t),
                FromWork::Finished(o) => {
                    result = match &o {
                        Outcome::Done(_) => crate::exit::OK,
                        Outcome::Failed(_, Some(m)) if m.id == qsa_msg::id::ADMIN_NEEDED => {
                            crate::exit::NEEDS_ADMIN
                        }
                        Outcome::Failed(_, Some(m)) if m.id == qsa_msg::id::PAYLOAD_DAMAGED => {
                            crate::exit::DAMAGED
                        }
                        Outcome::Failed(..) => crate::exit::FAILED,
                    };
                    w.show_outcome(&o);
                    w.show_page(PAGE_FINISH);
                }
            }
        }
        while let Some(a) = w.rx.recv() {
            let page = w.page.get();
            match a {
                Act::Back if page > 0 && page < PAGE_PROGRESS => w.show_page(page - 1),
                Act::Next if page == PAGE_FINISH => {
                    if result == crate::exit::OK && w.view.choices().launch {
                        let exe = w.options().dir.join(crate::program_name());
                        let _ = std::process::Command::new(exe).spawn();
                    }
                    w.view.hide();
                }
                Act::Next if page == 3 => {
                    let o = w.options();
                    if o.dir.as_os_str().is_empty() || !o.dir.is_absolute() {
                        MessageBox::new(&w.view.title(), "Type the full path of a folder.")
                            .glyph(Glyph::Cross)
                            .run(Some(w.view.owner()));
                    } else {
                        w.show_page(4);
                    }
                }
                Act::Next if page == 2 => {
                    if w.view.choices().all_users && !cfg!(windows) && !plan::is_admin() {
                        let m = qsa_msg::message(qsa_msg::id::ADMIN_NEEDED, &[]);
                        msgdetails::show_message(Some(w.view.owner()), &m);
                    } else {
                        w.show_page(3);
                    }
                }
                Act::Next if page == PAGE_READY => {
                    if !close_running(Some(w.view.owner()), true) {
                        continue;
                    }
                    w.show_page(PAGE_PROGRESS);
                    let opts = w.options();
                    let installer = installer.to_owned();
                    let wtx = wtx.clone();
                    std::thread::spawn(move || {
                        let o = work(&installer, &opts, &wtx);
                        let _ = wtx.send(FromWork::Finished(o));
                        qsa_ui::rt::awake();
                    });
                }
                Act::Next if page < PAGE_READY && (page != 1 || w.view.choices().accepted) => {
                    w.show_page(page + 1);
                }
                Act::Cancel if page == PAGE_FINISH => w.view.hide(),
                Act::Cancel => {
                    let a = MessageBox::new(
                        &w.view.title(),
                        "Setup is not complete. Do you want to leave Setup?",
                    )
                    .buttons(&["Yes", "No"], 1, 1)
                    .run(Some(w.view.owner()));
                    if a == 0 {
                        w.view.hide();
                    }
                }
                other => w.act(other),
            }
        }
    }
    result
}

/// The install itself, on a worker thread.
fn work(installer: &Path, opts: &Options, tx: &mpsc::Sender<FromWork>) -> Outcome {
    let send = |f: f32, t: &str| {
        let _ = tx.send(FromWork::Progress(f, t.to_owned()));
        qsa_ui::rt::awake();
    };
    #[cfg(windows)]
    if opts.scope == Scope::Machine && !plan::is_admin() {
        send(0.0, "Waiting for administrator rights");
        let log = std::env::temp_dir().join("qsa-install-elevated.log");
        let args = crate::cli::silent_args(opts, &log);
        return match crate::windows::run_elevated(installer, &args) {
            None => Outcome::Failed(
                "administrator rights were not given".into(),
                Some(qsa_msg::message(qsa_msg::id::ADMIN_NEEDED, &[])),
            ),
            Some(0) => {
                send(1.0, "Done");
                let warnings = std::fs::read_to_string(&log)
                    .unwrap_or_default()
                    .lines()
                    .filter_map(|l| l.strip_prefix("warning: ").map(str::to_owned))
                    .collect();
                Outcome::Done(Report {
                    warnings,
                    upgraded_from: None,
                    dir: opts.dir.clone(),
                })
            }
            Some(code) => Outcome::Failed(
                format!(
                    "the installer stopped with code {code}; see {}",
                    log.display()
                ),
                (code == crate::exit::DAMAGED)
                    .then(|| qsa_msg::message(qsa_msg::id::PAYLOAD_DAMAGED, &[])),
            ),
        };
    }
    let mut p = |f: f32, t: &str| send(f, t);
    match install::install(installer, opts, &mut p) {
        Ok(r) => Outcome::Done(r),
        Err(e) => {
            let m = e.message();
            Outcome::Failed(e.to_string(), m)
        }
    }
}

/// The Uninstall or Repair dialog's title.
fn uninstall_title(repair: bool) -> String {
    if repair {
        format!("Repair {}", crate::PRODUCT)
    } else {
        format!("Uninstall {}", crate::PRODUCT)
    }
}

/// What the Uninstall or Repair dialog says, naming the Sessions folder as
/// `sessions`.
fn uninstall_text(dir: &Path, sessions: &str, repair: bool) -> String {
    if repair {
        format!(
            "Setup will put back the program files, shortcuts and file types of the install in {}.\n\n\
             Your settings, system configurations and session files are not changed.",
            dir.display()
        )
    } else {
        format!(
            "Setup will remove QS/400 Access for Desktop from {}, with its shortcuts and file types.\n\n\
             Your session files in {sessions} are kept, and so are your settings and system \
             configurations unless you tick Also remove my settings.",
            dir.display()
        )
    }
}

/// The Sessions folder, as the dialog names it.
fn sessions_folder() -> String {
    qsa_config::store::default_sessions_dir()
        .map(|d| d.display().to_string())
        .unwrap_or_else(|| "your Sessions folder".into())
}

/// The Uninstall dialog's widgets.
#[cfg(not(windows))]
struct UninstallDialog {
    window: Window,
    remove_settings: CheckButton,
}

/// Builds the Uninstall (or Repair) dialog, naming the Sessions folder as
/// `sessions`.
#[cfg(not(windows))]
fn build_uninstall_with(
    dir: &Path,
    sessions: &str,
    repair: bool,
) -> (UninstallDialog, chan::Receiver<bool>) {
    let (tx, rx) = chan::channel::<bool>();
    let (w, h) = (440, 232);
    let m = 14;
    let mut window = Window::new(0, 0, w, h, None);
    window.set_label(&uninstall_title(repair));
    window.set_icon(Some(glyph::app_icon()));
    window.set_color(colors::FACE);
    window.make_modal(true);
    let mut icon = Frame::new(m, m, 32, 32, None);
    icon.set_image(Some(glyph::image(Glyph::Terminal, Size::Large)));
    let text = uninstall_text(dir, sessions, repair);
    let body = qsa_ui::msgbox::break_long_words(&text, w - 3 * m - 32, |s| {
        fltk::draw::set_font(theme::UI_FONT, theme::UI_SIZE);
        fltk::draw::width(s)
    });
    para(m + 32 + 12, m, w - 3 * m - 32, 110, &body);
    let mut remove_settings = controls::check(
        m + 32 + 12,
        h - m - theme::BUTTON_H - 34,
        w - 3 * m - 32,
        20,
        "Also remove my settings",
    );
    if repair {
        remove_settings.hide();
    }
    let bw = theme::BUTTON_W;
    let bh = theme::BUTTON_H;
    let mut ok = controls::default_button(
        w - m - 2 * bw - 6,
        h - m - bh,
        bw,
        bh,
        if repair { "Repair" } else { "Uninstall" },
    );
    ok.emit_to(tx, true);
    let mut cancel = controls::button(w - m - bw, h - m - bh, bw, bh, "Cancel");
    cancel.emit_to(tx, false);
    window.end();
    window.set_callback(move |_| tx.send(false));
    (
        UninstallDialog {
            window,
            remove_settings,
        },
        rx,
    )
}

/// The Uninstall (or Repair) dialog for the install in `dir`, naming the
/// Sessions folder as `sessions`, as a screenshot view.
pub fn uninstall_view(dir: &Path, sessions: &str, repair: bool) -> qsa_ui::goldens::View {
    #[cfg(windows)]
    return crate::ui_win::uninstall_view(
        &uninstall_title(repair),
        &uninstall_text(dir, sessions, repair),
        repair,
    );
    #[cfg(not(windows))]
    build_uninstall_with(dir, sessions, repair).0.window.into()
}

/// Asks to confirm an uninstall (or repair). `Some(remove_settings)` to go
/// ahead.
pub fn confirm_uninstall(dir: &Path, repair: bool) -> Option<bool> {
    #[cfg(windows)]
    return crate::ui_win::confirm_uninstall(
        &uninstall_title(repair),
        &uninstall_text(dir, &sessions_folder(), repair),
        repair,
    );
    #[cfg(not(windows))]
    {
        let (mut d, rx) = build_uninstall_with(dir, &sessions_folder(), repair);
        center_on(&mut d.window, None);
        qsa_ui::propdialog::show_placed(&mut d.window);
        while d.window.shown() {
            qsa_ui::rt::wait();
            match rx.recv() {
                Some(true) => {
                    d.window.hide();
                    return Some(d.remove_settings.is_checked());
                }
                Some(false) => d.window.hide(),
                None => {}
            }
        }
        None
    }
}

/// Tells the user how it went.
pub fn tell(m: &qsa_msg::Message) {
    msgdetails::show_message(None, m);
}
