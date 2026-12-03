// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The printer session's Settings dialog: the device and message queue,
//! and where and how received output goes. On Windows it is a dialog of the
//! common controls ([`native`]); elsewhere it is drawn with FLTK
//! ([`build`]). Both check the fields with [`Fields::read`].

use qsa_ui::Owner;
#[cfg(not(windows))]
use std::path::PathBuf;

#[cfg(not(windows))]
use fltk::button::Button;
#[cfg(not(windows))]
use fltk::button::CheckButton;
#[cfg(not(windows))]
use fltk::input::Input;
#[cfg(not(windows))]
use fltk::menu::Choice;
#[cfg(not(windows))]
use fltk::prelude::*;
#[cfg(not(windows))]
use fltk::window::Window;
use qsa_config::qsp::{Paper, PrinterFile, Target};
use qsa_config::settings::check_device;
#[cfg(not(windows))]
use qsa_ui::chan;
#[cfg(not(windows))]
use qsa_ui::chan::Emit;
#[cfg(not(windows))]
use qsa_ui::controls;
#[cfg(not(windows))]
use qsa_ui::propdialog::center_on;
#[cfg(not(windows))]
use qsa_ui::statusbar::Status;
#[cfg(not(windows))]
use qsa_ui::statusbar::StatusLine;
#[cfg(not(windows))]
use qsa_ui::theme;
#[cfg(not(windows))]
use qsa_ui::theme::colors;

use super::start::TARGETS;

pub const W: i32 = 480;
pub const H: i32 = 470;

const PAPERS: &[(Paper, &str)] = &[
    (Paper::Letter, "Letter (8.5 x 11 in)"),
    (Paper::A4, "A4 (210 x 297 mm)"),
    (Paper::Legal, "Legal (8.5 x 14 in)"),
];

/// The fields as typed and chosen.
pub(crate) struct Fields {
    pub device: String,
    pub msgq: String,
    pub msgq_lib: String,
    pub title: String,
    /// Places in [`TARGETS`] and [`PAPERS`].
    pub target: usize,
    pub folder: String,
    pub file_name: String,
    pub paper: usize,
    pub margins: String,
    /// The system printer: empty for the default.
    pub printer: String,
    pub open_when_done: bool,
    pub also_text: bool,
    pub auto_connect: bool,
}

impl Fields {
    /// `base` with the fields' values, or what is wrong with them.
    pub(crate) fn read(&self, base: &PrinterFile) -> Result<PrinterFile, String> {
        let mut f = base.clone();
        if self.device.trim().is_empty() {
            return Err(qsa_msg::message(qsa_msg::id::PRINTER_DEVICE_REQUIRED, &[]).text);
        }
        f.printer.device_name = check_device(&self.device)?;
        let name_err = |what: &str| {
            format!(
                "{what} must be 1 to 10 letters, digits, #, $, @ or _, starting with a letter, #, $ or @."
            )
        };
        f.printer.message_queue =
            check_device(&self.msgq).map_err(|_| name_err("Message queue"))?;
        f.printer.message_queue_library =
            check_device(&self.msgq_lib).map_err(|_| name_err("Library"))?;
        f.printer.title = self.title.trim().to_owned();
        f.output.target = TARGETS.get(self.target).map_or(Target::Pdf, |(t, _)| *t);
        f.output.pdf_folder = self.folder.trim().to_owned();
        f.output.file_name = self.file_name.trim().to_owned();
        f.output.paper = PAPERS.get(self.paper).map_or(Paper::Letter, |(p, _)| *p);
        let m = self.margins.trim();
        f.output.margins = if m.is_empty() {
            None
        } else {
            match m.trim_end_matches("in").trim().parse::<f64>() {
                Ok(v) if (0.0..=2.0).contains(&v) => Some(v),
                _ => {
                    return Err(
                        "Margins must be a number of inches from 0 to 2, or empty for the default."
                            .into(),
                    );
                }
            }
        };
        f.output.system_printer = self.printer.clone();
        f.output.open_pdf_when_done = self.open_when_done;
        f.output.also_save_text = self.also_text;
        f.session.auto_connect = self.auto_connect;
        f.validate().map_err(|e| e.to_string())?;
        Ok(f)
    }
}

/// What the dialog's buttons ask for.
#[cfg(not(windows))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Ok,
    Cancel,
    Browse,
    PrintSetup,
}

/// The printers to offer, or why there are none.
fn system_printers() -> Result<Vec<String>, String> {
    #[cfg(windows)]
    {
        Ok(qsa_print::gdi::printers())
    }
    #[cfg(not(windows))]
    {
        qsa_print::cups::printers().map_err(|e| e.to_string())
    }
}

/// The dialog's widgets.
#[cfg(not(windows))]
pub struct SettingsDialog {
    pub window: Window,
    device: Input,
    msgq: Input,
    msgq_lib: Input,
    title: Input,
    target: Choice,
    folder: Input,
    file_name: Input,
    paper: Choice,
    margins: Input,
    printer: Choice,
    printers: Vec<String>,
    open_when_done: CheckButton,
    also_text: CheckButton,
    auto_connect: CheckButton,
    status: StatusLine,
}

#[cfg(not(windows))]
impl SettingsDialog {
    fn read(&self, base: &PrinterFile) -> Result<PrinterFile, String> {
        Fields {
            device: self.device.value(),
            msgq: self.msgq.value(),
            msgq_lib: self.msgq_lib.value(),
            title: self.title.value(),
            target: self.target.value().max(0) as usize,
            folder: self.folder.value(),
            file_name: self.file_name.value(),
            paper: self.paper.value().max(0) as usize,
            margins: self.margins.value(),
            printer: match self.printer.value() {
                i if i >= 1 => self
                    .printers
                    .get(i as usize - 1)
                    .cloned()
                    .unwrap_or_default(),
                _ => String::new(),
            },
            open_when_done: self.open_when_done.is_checked(),
            also_text: self.also_text.is_checked(),
            auto_connect: self.auto_connect.is_checked(),
        }
        .read(base)
    }

    fn select_printer(&mut self, name: &str) {
        if !self.printers.iter().any(|p| p == name) {
            self.printers.push(name.to_owned());
            self.printer.add_choice(&name.replace('/', "\\/"));
        }
        let i = self.printers.iter().position(|p| p == name).unwrap_or(0);
        self.printer.set_value(i as i32 + 1);
    }
}

#[cfg(not(windows))]
fn build_with(f: &PrinterFile) -> (SettingsDialog, chan::Receiver<Act>) {
    let (tx, rx) = chan::channel::<Act>();
    let m = 12;
    let (lw, fh) = (128, theme::FIELD_H);
    let fw = W - 2 * m - lw;
    let mut window = Window::new(0, 0, W, H, None);
    crate::help::attach(&mut window, crate::help::topic::PRINTER_5250);
    window.set_label("Printer Session Settings");
    window.set_color(colors::FACE);
    window.make_modal(true);
    let mut y = m;
    let row = |y: &mut i32, label: &str| {
        controls::label(m, *y, lw, fh, label);
        let at = *y;
        *y += fh + 8;
        at
    };
    let at = row(&mut y, "Device name:");
    let mut device = controls::field(m + lw, at, 120, fh);
    device.set_value(&f.printer.device_name);
    let at = row(&mut y, "Message queue:");
    let mut msgq = controls::field(m + lw, at, 120, fh);
    msgq.set_value(&f.printer.message_queue);
    controls::label(m + lw + 128, at, fw - 128, fh, "(empty: QSYSOPR)");
    let at = row(&mut y, "Library:");
    let mut msgq_lib = controls::field(m + lw, at, 120, fh);
    msgq_lib.set_value(&f.printer.message_queue_library);
    controls::label(m + lw + 128, at, fw - 128, fh, "(empty: QSYS)");
    let at = row(&mut y, "Title:");
    let mut title = controls::field(m + lw, at, fw, fh);
    title.set_value(&f.printer.title);

    let at = row(&mut y, "Output:");
    let mut target = controls::combo(m + lw, at, fw, fh);
    for (_, name) in TARGETS {
        target.add_choice(name);
    }
    target.set_value(
        TARGETS
            .iter()
            .position(|(t, _)| *t == f.output.target)
            .unwrap_or(0) as i32,
    );
    let at = row(&mut y, "PDF folder:");
    let bw = theme::BUTTON_W;
    let mut folder = controls::field(m + lw, at, fw - bw - 6, fh);
    folder.set_value(&f.output.pdf_folder);
    if f.output.pdf_folder.trim().is_empty()
        && let Some(d) = f.pdf_folder()
    {
        folder.set_tooltip(&format!("Empty: {}", d.display()));
    }
    let mut browse = controls::button(W - m - bw, at, bw, fh, "Browse...");
    browse.emit_to(tx, Act::Browse);
    let at = row(&mut y, "File name:");
    let mut file_name = controls::field(m + lw, at, fw, fh);
    file_name.set_value(&f.output.file_name);
    file_name.set_tooltip("{device}, {date}, {time} and {seq} are filled in");
    let at = row(&mut y, "Paper:");
    let mut paper = controls::combo(m + lw, at, fw, fh);
    for (_, name) in PAPERS {
        paper.add_choice(name);
    }
    paper.set_value(
        PAPERS
            .iter()
            .position(|(p, _)| *p == f.output.paper)
            .unwrap_or(0) as i32,
    );
    let at = row(&mut y, "Margins (inches):");
    let mut margins = controls::field(m + lw, at, 60, fh);
    margins.set_value(&f.output.margins.map(|v| v.to_string()).unwrap_or_default());
    controls::label(m + lw + 68, at, fw - 68, fh, "(empty: a quarter inch)");

    let at = row(&mut y, "System printer:");
    let setup_w = if cfg!(windows) { bw + 6 } else { 0 };
    let mut printer = controls::combo(m + lw, at, fw - setup_w, fh);
    printer.add_choice("Default printer");
    let printers = match system_printers() {
        Ok(list) => {
            for p in &list {
                printer.add_choice(&p.replace('/', "\\/"));
            }
            list
        }
        Err(why) => {
            printer.deactivate();
            printer.set_tooltip(
                &qsa_msg::message(qsa_msg::id::SYSTEM_PRINTING_UNAVAILABLE, &[&why]).text,
            );
            Vec::new()
        }
    };
    printer.set_value(0);
    if cfg!(windows) {
        let mut setup: Button = controls::button(W - m - bw, at, bw, fh, "Print Setup...");
        setup.emit_to(tx, Act::PrintSetup);
    }
    let at = row(&mut y, "");
    let open_when_done = controls::check(m + lw, at, fw, fh, "Open each PDF when it is saved");
    open_when_done.set_checked(f.output.open_pdf_when_done);
    let at = row(&mut y, "");
    let also_text = controls::check(m + lw, at, fw, fh, "Also save a text file");
    also_text.set_checked(f.output.also_save_text);
    let at = row(&mut y, "");
    let auto_connect = controls::check(m + lw, at, fw, fh, "Connect when the session is opened");
    auto_connect.set_checked(f.session.auto_connect);

    let bh = theme::BUTTON_H;
    let status = StatusLine::new(m, H - m - bh - bh - 8, W - 2 * m, bh);
    let mut ok = controls::default_button(W - 2 * m - 2 * bw + m / 2, H - m - bh, bw, bh, "OK");
    ok.emit_to(tx, Act::Ok);
    let mut cancel = controls::button(W - m - bw, H - m - bh, bw, bh, "Cancel");
    cancel.emit_to(tx, Act::Cancel);
    window.end();
    window.set_callback(move |_| tx.send(Act::Cancel));
    let mut d = SettingsDialog {
        window,
        device,
        msgq,
        msgq_lib,
        title,
        target,
        folder,
        file_name,
        paper,
        margins,
        printer,
        printers,
        open_when_done,
        also_text,
        auto_connect,
        status,
    };
    if !f.output.system_printer.is_empty() {
        d.select_printer(&f.output.system_printer);
    }
    (d, rx)
}

#[cfg(not(windows))]
/// Builds the dialog without showing it (for screenshots).
pub fn build(f: &PrinterFile) -> SettingsDialog {
    build_with(f).0
}

/// Runs the dialog over `parent`; on OK, the changed session.
pub fn run(parent: Option<&dyn Owner>, f: &PrinterFile) -> Option<PrinterFile> {
    #[cfg(windows)]
    return native::run(parent, f);
    #[cfg(not(windows))]
    run_fltk(parent, f)
}

/// The dialog as a screenshot view: on Windows the dialog of the common
/// controls, elsewhere the FLTK window.
pub fn view(f: &PrinterFile) -> qsa_ui::goldens::View {
    #[cfg(windows)]
    {
        native::view(f)
    }
    #[cfg(not(windows))]
    {
        build(f).window.into()
    }
}

#[cfg(not(windows))]
fn run_fltk(parent: Option<&dyn Owner>, f: &PrinterFile) -> Option<PrinterFile> {
    let (mut d, rx) = build_with(f);
    center_on(&mut d.window, parent);
    d.window.show();
    while d.window.shown() {
        qsa_ui::rt::wait();
        match rx.recv() {
            Some(Act::Ok) => match d.read(f) {
                Ok(f) => {
                    d.window.hide();
                    return Some(f);
                }
                Err(e) => d.status.set(&e, Status::Error),
            },
            Some(Act::Cancel) => d.window.hide(),
            Some(Act::Browse) => {
                let start = PathBuf::from(d.folder.value());
                let start = if start.is_dir() {
                    start
                } else {
                    f.pdf_folder().unwrap_or_else(crate::files::sessions_dir)
                };
                if let Some(dir) = crate::files::choose_folder(&start, "PDF Folder") {
                    d.folder.set_value(&dir.display().to_string());
                }
            }
            Some(Act::PrintSetup) => {
                #[cfg(windows)]
                {
                    let hwnd = d.window.raw_handle() as isize;
                    if let Some(name) = qsa_print::gdi::print_setup(hwnd) {
                        d.select_printer(&name);
                    }
                }
            }
            None => {}
        }
    }
    None
}

/// The dialog on Windows: a dialog of the common controls with the same
/// fields; Browse... picks the folder and Print Setup... the printer.
#[cfg(windows)]
mod native {
    use std::cell::{Cell, RefCell};
    use std::path::PathBuf;
    use std::rc::Rc;

    use qsa_config::qsp::PrinterFile;
    use qsa_ui::Owner;
    use qsa_win32::controls::{self, Combo};
    use qsa_win32::{Colour, DialogTemplate, Event, Handler, Hwnd, Reply, code, id};

    use super::{Fields, H, PAPERS, TARGETS, W, system_printers};
    use crate::properties::native::{FIELD_PX, INSET, LABEL_DROP, TEXT_PX, dx, dy};

    const DEVICE: u16 = 100;
    const MSGQ: u16 = 101;
    const LIB: u16 = 102;
    const TITLE: u16 = 103;
    const TARGET: u16 = 104;
    const FOLDER: u16 = 105;
    const BROWSE: u16 = 106;
    const FILE_NAME: u16 = 107;
    const PAPER: u16 = 108;
    const MARGINS: u16 = 109;
    const PRINTER: u16 = 110;
    const SETUP: u16 = 111;
    const OPEN_WHEN_DONE: u16 = 112;
    const ALSO_TEXT: u16 = 113;
    const AUTO_CONNECT: u16 = 114;
    const STATUS: u16 = 115;

    /// The dialog, laid out as the FLTK one is (`build_with`), in its
    /// pixels turned into dialog units.
    fn template() -> DialogTemplate {
        let (m, lw, fh) = (12, 128, FIELD_PX);
        let fx = m + lw;
        let fw = W - 2 * m - lw;
        let (bw, bh) = (75, 23);
        // Each row is a field high and 8 pixels apart.
        let row = |i: i32| m + i * (fh + 8);
        let label = |t: DialogTemplate, i: i32, text: &str| {
            t.label(
                dx(m + INSET),
                dy(row(i) + LABEL_DROP),
                dx(lw - INSET),
                dy(TEXT_PX),
                text,
            )
        };
        // A note after a field, 8 pixels past it.
        let after = |t: DialogTemplate, i: i32, x: i32, text: &str| {
            t.label(
                dx(x + 8 + INSET),
                dy(row(i) + LABEL_DROP),
                dx(fx + fw - x - 8 - INSET),
                dy(TEXT_PX),
                text,
            )
        };
        let field = |t: DialogTemplate, id: u16, i: i32, w: i32| {
            t.edit(id, dx(fx), dy(row(i)), dx(w), dy(fh))
        };
        let combo = |t: DialogTemplate, id: u16, i: i32, w: i32, dropped: i16| {
            t.combo(id, dx(fx), dy(row(i)), dx(w), dropped)
        };
        let side_button = |t: DialogTemplate, id: u16, i: i32, text: &str| {
            t.button(id, dx(W - m - bw), dy(row(i)), dx(bw), dy(fh), text)
        };
        let check = |t: DialogTemplate, id: u16, i: i32, text: &str| {
            t.check_box(id, dx(fx), dy(row(i)), dx(fw), dy(fh), text)
        };
        let by = H - m - bh;
        let t = DialogTemplate::new("Printer Settings", dx(W), dy(H));
        let t = field(label(t, 0, "&Device name:"), DEVICE, 0, 120);
        let t = field(label(t, 1, "&Message queue:"), MSGQ, 1, 120);
        let t = after(t, 1, fx + 120, "(empty: QSYSOPR)");
        let t = field(label(t, 2, "Li&brary:"), LIB, 2, 120);
        let t = after(t, 2, fx + 120, "(empty: QSYS)");
        let t = field(label(t, 3, "&Title:"), TITLE, 3, fw);
        let t = combo(label(t, 4, "&Output:"), TARGET, 4, fw, 60);
        let t = field(label(t, 5, "PDF &folder:"), FOLDER, 5, fw - bw - 6);
        let t = side_button(t, BROWSE, 5, "B&rowse...");
        let t = field(label(t, 6, "File &name:"), FILE_NAME, 6, fw);
        let t = combo(label(t, 7, "&Paper:"), PAPER, 7, fw, 60);
        let t = field(label(t, 8, "M&argins (inches):"), MARGINS, 8, 60);
        let t = after(t, 8, fx + 60, "(empty: a quarter inch)");
        // Print Setup... is the Windows dialog's own: FLTK has it too, on
        // Windows only.
        let t = combo(
            label(t, 9, "&System printer:"),
            PRINTER,
            9,
            fw - bw - 6,
            120,
        );
        let t = side_button(t, SETUP, 9, "Print S&etup...");
        let t = check(t, OPEN_WHEN_DONE, 10, "Open each PDF &when it is saved");
        let t = check(t, ALSO_TEXT, 11, "Also save a te&xt file");
        let t = check(t, AUTO_CONNECT, 12, "&Connect when the session is opened");
        // FLTK's status line: a button high, its text centred.
        t.note(
            STATUS,
            dx(m + INSET),
            dy(by - bh - 8 + 4),
            dx(W - 2 * m - 2 * INSET),
            dy(TEXT_PX),
            "",
        )
        .default_button(
            id::OK,
            dx(W - 2 * m - 2 * bw + m / 2),
            dy(by),
            dx(bw),
            dy(bh),
            "OK",
        )
        .button(id::CANCEL, dx(W - m - bw), dy(by), dx(bw), dy(bh), "Cancel")
    }

    /// Puts `path` in the PDF folder field, scrolled to its end as FLTK's
    /// field shows it: the folder's own name is the part that tells.
    fn set_folder(d: Hwnd, path: &str) {
        use windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW;
        /// EM_SETSEL and EM_SCROLLCARET.
        const SET_SEL: u32 = 0x00B1;
        const SCROLL_CARET: u32 = 0x00B7;
        let field = d.item(FOLDER);
        field.set_text(path);
        let h = field.raw() as windows_sys::Win32::Foundation::HWND;
        let end = path.encode_utf16().count();
        // SAFETY: the handle is the dialog's edit control, alive for the
        // calls; the messages take plain numbers.
        unsafe {
            SendMessageW(h, SET_SEL, end, end as isize);
            SendMessageW(h, SCROLL_CARET, 0, 0);
        }
    }

    struct Dialog {
        base: PrinterFile,
        /// The system's printers; the list shows "Default printer" first.
        printers: RefCell<Vec<String>>,
        why_none: Option<String>,
        chosen: RefCell<Option<PrinterFile>>,
        error: Cell<bool>,
    }

    impl Dialog {
        fn select_printer(&self, d: Hwnd, name: &str) {
            let list = Combo::of(d.item(PRINTER));
            if !self.printers.borrow().iter().any(|p| p == name) {
                self.printers.borrow_mut().push(name.to_owned());
                list.add(name);
            }
            let i = self.printers.borrow().iter().position(|p| p == name);
            list.select(Some(i.map_or(0, |i| i + 1)));
        }

        fn fields(&self, d: Hwnd) -> Fields {
            let chosen = |id: u16| Combo::of(d.item(id)).selected().unwrap_or(0);
            let text = |id: u16| d.item(id).text();
            Fields {
                device: text(DEVICE),
                msgq: text(MSGQ),
                msgq_lib: text(LIB),
                title: text(TITLE),
                target: chosen(TARGET),
                folder: text(FOLDER),
                file_name: text(FILE_NAME),
                paper: chosen(PAPER),
                margins: text(MARGINS),
                printer: match chosen(PRINTER) {
                    0 => String::new(),
                    i => self
                        .printers
                        .borrow()
                        .get(i - 1)
                        .cloned()
                        .unwrap_or_default(),
                },
                open_when_done: controls::checked(d.item(OPEN_WHEN_DONE)),
                also_text: controls::checked(d.item(ALSO_TEXT)),
                auto_connect: controls::checked(d.item(AUTO_CONNECT)),
            }
        }

        fn fill(&self, d: Hwnd) {
            let f = &self.base;
            d.item(DEVICE).set_text(&f.printer.device_name);
            d.item(MSGQ).set_text(&f.printer.message_queue);
            d.item(LIB).set_text(&f.printer.message_queue_library);
            d.item(TITLE).set_text(&f.printer.title);
            let target = Combo::of(d.item(TARGET));
            for (_, name) in TARGETS {
                target.add(name);
            }
            target.select(TARGETS.iter().position(|(t, _)| *t == f.output.target));
            set_folder(d, &f.output.pdf_folder);
            d.item(FILE_NAME).set_text(&f.output.file_name);
            let paper = Combo::of(d.item(PAPER));
            for (_, name) in PAPERS {
                paper.add(name);
            }
            paper.select(PAPERS.iter().position(|(p, _)| *p == f.output.paper));
            d.item(MARGINS)
                .set_text(&f.output.margins.map(|m| m.to_string()).unwrap_or_default());
            let printer = Combo::of(d.item(PRINTER));
            printer.add("Default printer");
            for p in self.printers.borrow().iter() {
                printer.add(p);
            }
            printer.select(Some(0));
            if let Some(why) = &self.why_none {
                d.item(PRINTER).set_enabled(false);
                d.item(STATUS).set_text(why);
            }
            if !f.output.system_printer.is_empty() {
                self.select_printer(d, &f.output.system_printer);
            }
            controls::set_checked(d.item(OPEN_WHEN_DONE), f.output.open_pdf_when_done);
            controls::set_checked(d.item(ALSO_TEXT), f.output.also_save_text);
            controls::set_checked(d.item(AUTO_CONNECT), f.session.auto_connect);
        }
    }

    impl Handler for Dialog {
        fn event(&self, d: Hwnd, event: Event<'_>) -> Reply {
            match event {
                Event::InitDialog => {
                    self.fill(d);
                    Reply::Default
                }
                Event::Command {
                    id: BROWSE,
                    code: code::CLICKED,
                } => {
                    let start = PathBuf::from(d.item(FOLDER).text());
                    let start = if start.is_dir() {
                        start
                    } else {
                        self.base
                            .pdf_folder()
                            .unwrap_or_else(crate::files::sessions_dir)
                    };
                    if let Some(dir) = crate::files::choose_folder(&start, "PDF Folder") {
                        set_folder(d, &dir.display().to_string());
                    }
                    Reply::Handled
                }
                Event::Command {
                    id: SETUP,
                    code: code::CLICKED,
                } => {
                    if let Some(name) = qsa_print::gdi::print_setup(d.raw()) {
                        self.select_printer(d, &name);
                    }
                    Reply::Handled
                }
                Event::Command {
                    id: id::OK,
                    code: code::CLICKED,
                } => {
                    match self.fields(d).read(&self.base) {
                        Ok(f) => {
                            *self.chosen.borrow_mut() = Some(f);
                            d.end_dialog(id::OK);
                        }
                        Err(e) => {
                            self.error.set(true);
                            d.item(STATUS).set_text(&e);
                        }
                    }
                    Reply::Handled
                }
                Event::StaticColour { id: STATUS, colour } if self.error.get() => {
                    let (r, g, b) = qsa_ui::theme::colors::STATUS_ERROR.to_rgb();
                    *colour = Some(Colour::rgb(r, g, b));
                    Reply::Handled
                }
                Event::Help => {
                    crate::help::show(crate::help::topic::PRINTER_5250);
                    Reply::Handled
                }
                _ => Reply::Default,
            }
        }
    }

    fn dialog(f: &PrinterFile) -> Rc<Dialog> {
        let (printers, why_none) = match system_printers() {
            Ok(list) => (list, None),
            Err(why) => (
                Vec::new(),
                Some(qsa_msg::message(qsa_msg::id::SYSTEM_PRINTING_UNAVAILABLE, &[&why]).text),
            ),
        };
        Rc::new(Dialog {
            base: f.clone(),
            printers: RefCell::new(printers),
            why_none,
            chosen: RefCell::new(None),
            error: Cell::new(false),
        })
    }

    pub fn run(parent: Option<&dyn Owner>, f: &PrinterFile) -> Option<PrinterFile> {
        let d = dialog(f);
        qsa_ui::native::modal(&template(), parent, d.clone());
        d.chosen.borrow_mut().take()
    }

    pub fn view(f: &PrinterFile) -> qsa_ui::goldens::View {
        let d = dialog(f);
        qsa_ui::goldens::View::image(move || qsa_ui::native::capture_modal(&template(), d))
    }
}
