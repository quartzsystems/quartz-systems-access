// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Run Command on Windows: a window of the common controls with the FLTK
//! window's parts, behind the same [`View`]. Its controls send the same
//! [`Request`]s down the same channel; [`crate::runcmd::open`]'s loop does
//! them, as it does FLTK's.
//!
//! - The command line is in Cascadia Mono, the system-output face. While it
//!   has the focus, Up and Down recall earlier commands; F4 prompts; Enter
//!   runs (Run is the default button); Escape closes.
//! - The window is modal, as FLTK's is: the window it was opened from is
//!   off until it closes.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use qap_client::proto::types::JobId;
use qsa_msg::Message;
use qsa_ui::Owner;
use qsa_ui::chan::{self, Sender};
use qsa_ui::native::Native;
use qsa_ui::statusbar::Status;
use qsa_win32::metrics::scale;
use qsa_win32::{
    Accelerators, Align, Colour, Column, Event, Font, Handler, Hwnd, Key, ListView, Rect, Reply,
    Window, WindowOptions, code, controls, id,
};

use crate::runcmd::{COLUMNS, H, Line, Request, View, W, job_text, rows, shown};

const COMMAND: u16 = 100;
const PROMPT: u16 = 101;
const CHECK: u16 = 102;
const CANCEL_RUN: u16 = 103;
const CLEAR: u16 = 104;
const JOB: u16 = 105;
const LIST: u16 = 106;
const STATUS: u16 = 107;
/// Accelerators while the command line has the focus.
const OLDER: u16 = 110;
const NEWER: u16 = 111;
/// F4, wherever the focus is.
const PROMPT_KEY: u16 = 112;
/// Run is the default button: Enter presses it.
const RUN: u16 = id::OK;
/// Close is Escape's.
const CLOSE: u16 = id::CANCEL;

/// The face of system output, which the program brings.
const MONO_FACE: &str = "Cascadia Mono";

struct State {
    tx: Sender<Request>,
    font: RefCell<Option<Font>>,
    mono: RefCell<Option<Font>>,
    /// The results as the list shows them: text and status, cell by cell.
    rows: RefCell<Vec<Vec<(String, Status)>>>,
    status: Cell<Status>,
    /// The "Command:" label.
    label: Cell<Option<Hwnd>>,
}

impl State {
    /// The keys of the window: F4 always, Up and Down too while the
    /// command line has the focus.
    fn keys(&self, w: Hwnd, in_command: bool) {
        let mut keys = vec![(Key::Function(4), PROMPT_KEY)];
        if in_command {
            keys.push((Key::Up, OLDER));
            keys.push((Key::Down, NEWER));
        }
        qsa_win32::set_accelerators(w, Accelerators::new(&keys));
    }

    fn create(&self, w: Hwnd) {
        self.label.set(Some(controls::label(w, "&Command:")));
        controls::edit(w, COMMAND, false);
        for (id, text) in [
            (PROMPT, "&Prompt"),
            (CHECK, "C&heck"),
            (RUN, "&Run"),
            (CANCEL_RUN, "Cance&l"),
            (CLEAR, "Cl&ear"),
        ] {
            controls::button(w, id, text, id == RUN);
        }
        controls::status_text(w, JOB, &job_text(None));
        let list = ListView::create(w, LIST);
        let dpi = w.dpi();
        list.set_columns(
            &COLUMNS
                .iter()
                .map(|(t, px)| Column::new(t, scale(*px, dpi), Align::Left))
                .collect::<Vec<_>>(),
        );
        controls::status_text(w, STATUS, "");
        controls::button(w, CLOSE, "Close", false);
        self.fonts(w);
        self.keys(w, false);
    }

    fn fonts(&self, w: Hwnd) {
        let dpi = w.dpi();
        let font = Font::message(dpi);
        let mono = Font::with_face(dpi, MONO_FACE);
        w.set_font_all(&font);
        w.item(COMMAND).set_font(&mono);
        *self.font.borrow_mut() = Some(font);
        *self.mono.borrow_mut() = Some(mono);
    }

    fn layout(&self, w: Hwnd, width: i32, height: i32) {
        let s = |v: i32| scale(v, w.dpi());
        let (m, fh, bw, bh) = (s(10), s(21), s(75), s(23));
        let lw = s(70);
        if let Some(label) = self.label.get() {
            label.set_rect(Rect::new(m, m + s(3), lw, s(16)));
        }
        w.item(COMMAND)
            .set_rect(Rect::new(m + lw, m, width - 2 * m - lw, fh));
        let by = m + fh + s(8);
        for (i, id) in [PROMPT, CHECK, RUN, CANCEL_RUN, CLEAR].iter().enumerate() {
            w.item(*id)
                .set_rect(Rect::new(m + lw + i as i32 * (bw + s(6)), by, bw, bh));
        }
        let jy = by + bh + s(10);
        w.item(JOB).set_rect(Rect::new(m, jy, width - 2 * m, s(16)));
        let ly = jy + s(20);
        let bottom = height - m - bh;
        w.item(LIST).set_rect(Rect::new(
            m,
            ly,
            width - 2 * m,
            (bottom - s(8) - ly).max(s(40)),
        ));
        w.item(STATUS)
            .set_rect(Rect::new(m, bottom + s(4), width - 3 * m - bw, s(16)));
        w.item(CLOSE)
            .set_rect(Rect::new(width - m - bw, bottom, bw, bh));
    }
}

struct Handle(Rc<State>);

impl Handler for Handle {
    fn event(&self, w: Hwnd, event: Event<'_>) -> Reply {
        let st = &self.0;
        let send = |r: Request| st.tx.send(r);
        match event {
            Event::Create => {
                st.create(w);
                Reply::Default
            }
            Event::Size { width, height, .. } => {
                st.layout(w, width, height);
                Reply::Handled
            }
            Event::DpiChanged { .. } => {
                st.fonts(w);
                let r = w.client_rect();
                st.layout(w, r.width, r.height);
                Reply::Handled
            }
            Event::MinSize(size) => {
                *size = (scale(520, w.dpi()), scale(300, w.dpi()));
                Reply::Handled
            }
            Event::Command { id: COMMAND, code } => {
                // EN_SETFOCUS and EN_KILLFOCUS: Up and Down are the
                // command line's only while it has the focus.
                match code {
                    0x0100 => st.keys(w, true),
                    0x0200 => st.keys(w, false),
                    _ => {}
                }
                Reply::Default
            }
            Event::Command { id, code } if code == code::CLICKED || code == code::ACCELERATOR => {
                let r = match id {
                    PROMPT | PROMPT_KEY => Request::Prompt,
                    CHECK => Request::Check,
                    RUN => Request::Run,
                    CANCEL_RUN => Request::Cancel,
                    CLEAR => Request::Clear,
                    CLOSE => Request::Close,
                    OLDER => Request::Older,
                    NEWER => Request::Newer,
                    _ => return Reply::Default,
                };
                send(r);
                Reply::Handled
            }
            Event::Close => {
                send(Request::Close);
                Reply::Handled
            }
            Event::ListCell {
                id: LIST,
                row,
                column,
                cell,
            } => {
                if let Some(c) = st.rows.borrow().get(row).and_then(|r| r.get(column)) {
                    cell.text.clone_from(&c.0);
                }
                Reply::Handled
            }
            Event::ListCellColour {
                id: LIST,
                row,
                column,
                colour,
            } => {
                let bad = st
                    .rows
                    .borrow()
                    .get(row)
                    .and_then(|r| r.get(column))
                    .is_some_and(|c| c.1 == Status::Error);
                if bad {
                    let (r, g, b) = Status::Error.color().to_rgb();
                    *colour = Some(qsa_win32::metrics::chosen(Colour::rgb(r, g, b)));
                }
                Reply::Handled
            }
            Event::ListActivate { id: LIST, .. } => {
                send(Request::Details);
                Reply::Handled
            }
            Event::StaticColour { id: STATUS, colour } if st.status.get() != Status::Neutral => {
                let (r, g, b) = st.status.get().color().to_rgb();
                *colour = Some(Colour::rgb(r, g, b));
                Reply::Handled
            }
            Event::Help => {
                crate::help::show(crate::help::topic::RUN_COMMAND);
                Reply::Handled
            }
            _ => Reply::Default,
        }
    }
}

/// The window, and the one it was opened from, which is off while it is
/// open.
struct NativeView {
    st: Rc<State>,
    owner: Native,
    parent: Option<Hwnd>,
    closed: Cell<bool>,
}

impl NativeView {
    fn hwnd(&self) -> Hwnd {
        self.owner.0
    }
}

impl View for NativeView {
    fn owner(&self) -> &dyn Owner {
        &self.owner
    }

    fn shown(&self) -> bool {
        !self.closed.get() && self.hwnd().exists() && self.hwnd().visible()
    }

    fn close(&self) {
        if self.closed.replace(true) {
            return;
        }
        // The owner on again before this goes, so it is the one that
        // takes the focus back.
        if let Some(p) = self.parent {
            p.set_enabled(true);
        }
        self.hwnd().destroy();
        qsa_ui::native::after_modal();
    }

    fn command(&self) -> String {
        self.hwnd().item(COMMAND).text()
    }

    fn set_command(&self, text: &str) {
        self.hwnd().item(COMMAND).set_text(text);
    }

    fn focus_command(&self) {
        self.hwnd().item(COMMAND).focus();
    }

    fn set_title(&self, text: &str) {
        self.hwnd().set_text(text);
    }

    fn set_job(&self, text: &str) {
        self.hwnd().item(JOB).set_text(text);
    }

    fn set_lines(&self, lines: &[Line]) {
        let r: Vec<Vec<(String, Status)>> = rows(lines)
            .into_iter()
            .map(|cells| cells.into_iter().map(|c| (c.text, c.status)).collect())
            .collect();
        let n = r.len();
        *self.st.rows.borrow_mut() = r;
        let list = ListView::of(self.hwnd().item(LIST));
        list.set_row_count(n);
        if n > 0 {
            list.ensure_visible(n - 1);
        }
        list.redraw_visible();
    }

    fn selected(&self) -> Option<usize> {
        ListView::of(self.hwnd().item(LIST)).selected()
    }

    fn set_status(&self, text: &str, status: Status) {
        self.st.status.set(status);
        self.hwnd().item(STATUS).set_text(text);
    }

    fn running(&self, on: bool) {
        for id in [PROMPT, CHECK, RUN, CLEAR] {
            self.hwnd().item(id).set_enabled(!on);
        }
        self.hwnd().item(CANCEL_RUN).set_enabled(on);
    }

    fn disable(&self) {
        for id in [PROMPT, CHECK, RUN, CANCEL_RUN, CLEAR, COMMAND] {
            self.hwnd().item(id).set_enabled(false);
        }
    }

    fn session_off(&self) {
        self.hwnd().item(RUN).set_enabled(false);
        self.hwnd().item(CHECK).set_enabled(false);
    }
}

impl Drop for NativeView {
    fn drop(&mut self) {
        self.close();
    }
}

/// Makes the window for `system`, not shown, owned by `parent`.
fn make(parent: Option<Hwnd>, system: &str, tx: Sender<Request>) -> NativeView {
    let st = Rc::new(State {
        tx,
        font: RefCell::new(None),
        mono: RefCell::new(None),
        rows: RefCell::new(Vec::new()),
        status: Cell::new(Status::Neutral),
        label: Cell::new(None),
    });
    let dpi = qsa_win32::metrics::system_dpi();
    let hwnd = Window::create(
        WindowOptions {
            title: &format!("Run Command - {system}"),
            size: Some((scale(W, dpi), scale(H, dpi))),
            menu: None,
            owner: parent,
            dialog_keys: true,
        },
        Rc::new(Handle(st.clone())),
    )
    .expect("the Run Command window can be made");
    let r = hwnd.client_rect();
    st.layout(hwnd, r.width, r.height);
    let v = NativeView {
        st,
        owner: Native(hwnd),
        parent,
        closed: Cell::new(false),
    };
    v.running(false);
    v
}

/// Places `w` in the middle of `over`, or of the main monitor.
fn centre(w: Hwnd, over: Option<Hwnd>) {
    let r = w.screen_rect();
    let (x, y) = match over {
        Some(o) => {
            let o = o.screen_rect();
            (
                o.x + (o.width - r.width) / 2,
                o.y + (o.height - r.height) / 2,
            )
        }
        None => {
            let (sx, sy, sw, sh) = qsa_ui::propdialog::work_area();
            let f = f64::from(fltk::app::screen_scale(0));
            let p = |v: i32| (f64::from(v) * f).round() as i32;
            (
                p(sx) + (p(sw) - r.width) / 2,
                p(sy) + (p(sh) - r.height) / 2,
            )
        }
    };
    w.set_rect(Rect::new(x.max(0), y.max(0), r.width, r.height));
}

/// Opens the window for `system` over `parent`, which is off while it is
/// open, and gives its requests.
pub fn open(parent: Option<&dyn Owner>, system: &str) -> (Box<dyn View>, chan::Receiver<Request>) {
    let (tx, rx) = chan::channel::<Request>();
    let owner = qsa_ui::native::owner(parent);
    let v = make(owner, system, tx);
    centre(v.hwnd(), owner);
    if let Some(p) = owner {
        p.set_enabled(false);
    }
    v.hwnd().set_visible(true);
    v.hwnd().bring_to_front();
    (Box::new(v), rx)
}

/// The window for `system` showing `command`, `lines` and the status a run
/// left, as a screenshot view.
pub fn view(
    system: &str,
    command: &str,
    job: Option<&JobId>,
    lines: &[Line],
    status: Option<&Message>,
) -> qsa_ui::goldens::View {
    let (system, command) = (system.to_owned(), command.to_owned());
    let (job, lines, status) = (job.cloned(), lines.to_vec(), status.cloned());
    qsa_ui::goldens::View::image(move || {
        let (tx, _rx) = chan::channel::<Request>();
        let v = make(None, &system, tx);
        v.set_command(&command);
        v.set_job(&job_text(job.as_ref()));
        v.set_lines(&lines);
        if let Some(m) = &status {
            v.set_status(&m.to_string(), shown(m));
        }
        centre(v.hwnd(), None);
        v.hwnd().set_visible(true);
        for _ in 0..10 {
            let _ = fltk::app::wait_for(0.03);
        }
        let picture = qsa_win32::capture(v.hwnd());
        drop(v);
        picture
            .map(|p| qsa_ui::native::to_rgb(&p))
            .unwrap_or(qsa_ui::snapshot::Rgb {
                w: 1,
                h: 1,
                px: vec![0, 0, 0],
            })
    })
}
