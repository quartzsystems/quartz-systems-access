// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Load Keyboard Map: where a `.qkm` file opened on its own goes. It is
//! copied into an open session (kept when that session is saved), or made
//! the map new sessions start from. On Windows the dialog is one of the
//! common controls ([`native`]); elsewhere it is drawn with FLTK
//! ([`build`]).

use qsa_ui::Owner;
#[cfg(not(windows))]
use qsa_ui::chan;
#[cfg(not(windows))]
use qsa_ui::chan::Emit;
use std::path::Path;
use std::rc::Rc;

#[cfg(not(windows))]
use fltk::prelude::*;
#[cfg(not(windows))]
use fltk::window::Window;
use qsa_config::qkm::KeymapFile;
use qsa_config::qsd::KeymapOverrides;
#[cfg(not(windows))]
use qsa_ui::controls;
use qsa_ui::listtable::Cell;
#[cfg(not(windows))]
use qsa_ui::listtable::ListTable;
use qsa_ui::msgdetails;
#[cfg(not(windows))]
use qsa_ui::propdialog::center_on;
#[cfg(not(windows))]
use qsa_ui::theme;
#[cfg(not(windows))]
use qsa_ui::theme::colors;

use super::window::SessionWindow;
use crate::app::Shared;

pub const W: i32 = 420;
pub const H: i32 = 300;

/// Where the map goes.
#[derive(Clone)]
pub enum Target {
    Session(Rc<SessionWindow>),
    NewSessions,
}

#[cfg(not(windows))]
/// The dialog's widgets.
pub struct LoadMapDialog {
    pub window: Window,
    pub list: ListTable,
}

/// The rows: each open session, then new sessions.
pub fn rows(sessions: &[(String, String)]) -> Vec<Vec<Cell>> {
    let mut out: Vec<Vec<Cell>> = sessions
        .iter()
        .map(|(t, s)| vec![Cell::from(t.as_str()), Cell::from(s.as_str())])
        .collect();
    out.push(vec![
        Cell::from("New sessions"),
        Cell::from("(the map new sessions start with)"),
    ]);
    out
}

#[cfg(not(windows))]
fn build_with(file: &Path, sessions: &[(String, String)]) -> (LoadMapDialog, chan::Receiver<bool>) {
    let (tx, rx) = chan::channel::<bool>();
    let m = 10;
    let bh = theme::BUTTON_H;
    let bw = theme::BUTTON_W;
    let mut window = Window::new(0, 0, W, H, None);
    crate::help::attach(&mut window, crate::help::topic::DISPLAY_5250);
    window.set_label("Load Keyboard Map");
    window.set_color(colors::FACE);
    window.make_modal(true);
    let mut l = controls::label(m, m, W - 2 * m, 34, &prompt(file));
    l.set_align(fltk::enums::Align::Left | fltk::enums::Align::Inside | fltk::enums::Align::Wrap);
    let mut list = ListTable::new(
        m,
        m + 40,
        W - 2 * m,
        H - 3 * m - bh - 40,
        &[("Session", 170), ("System", W - 2 * m - 170 - 20)],
    );
    let mut ok = controls::default_button(W - 2 * m - 2 * bw + m / 2, H - m - bh, bw, bh, "OK");
    ok.emit_to(tx, true);
    let mut cancel = controls::button(W - m - bw, H - m - bh, bw, bh, "Cancel");
    cancel.emit_to(tx, false);
    window.end();
    window.set_callback(move |_| tx.send(false));
    list.set_rows(rows(sessions));
    list.select(Some(0));
    list.on_activate(move |sel| {
        if sel.is_some() {
            tx.send(true);
        }
    });
    (LoadMapDialog { window, list }, rx)
}

#[cfg(not(windows))]
/// Builds the dialog without showing it (for screenshots).
pub fn build(file: &Path, sessions: &[(String, String)]) -> LoadMapDialog {
    build_with(file, sessions).0
}

/// What the dialog says above the list.
fn prompt(file: &Path) -> String {
    let name = file.file_name().map_or_else(
        || file.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    format!("Copy the keyboard map in {name} into:")
}

/// The dialog as a screenshot view: on Windows the dialog of the common
/// controls, elsewhere the FLTK window.
pub fn view(file: &Path, sessions: &[(String, String)]) -> qsa_ui::goldens::View {
    #[cfg(windows)]
    {
        native::view(file, sessions)
    }
    #[cfg(not(windows))]
    {
        build(file, sessions).window.into()
    }
}

/// Asks where the map goes: the row chosen (a session's, or the last for
/// new sessions), or `None`.
#[cfg(not(windows))]
fn choose(path: &Path, sessions: &[(String, String)], parent: Option<&dyn Owner>) -> Option<usize> {
    let (mut d, rx) = build_with(path, sessions);
    center_on(&mut d.window, parent);
    d.window.show();
    while d.window.shown() {
        qsa_ui::rt::wait();
        match rx.recv() {
            Some(true) => {
                if let Some(i) = d.list.selected() {
                    d.window.hide();
                    return Some(i);
                }
            }
            Some(false) => d.window.hide(),
            None => {}
        }
    }
    None
}

/// Reads `path` and asks where its map goes, then puts it there.
pub fn run(state: &Shared, path: &Path, parent: Option<&dyn Owner>) {
    let file = match KeymapFile::load(path) {
        Ok(f) => f,
        Err(e) => {
            let m = e.message(path);
            crate::log!("{m}");
            msgdetails::show_message(parent, &m);
            return;
        }
    };
    let open = super::windows();
    let rows_in: Vec<(String, String)> =
        open.iter().map(|s| (s.title(), s.system_name())).collect();
    #[cfg(windows)]
    let chosen = native::choose(path, &rows_in, parent);
    #[cfg(not(windows))]
    let chosen = choose(path, &rows_in, parent);
    let target = chosen.map(|i| match open.get(i) {
        Some(s) => Target::Session(s.clone()),
        None => Target::NewSessions,
    });
    match target {
        Some(Target::Session(s)) => {
            s.load_keymap(file.map, path);
            s.show();
        }
        Some(Target::NewSessions) => {
            let mut st = state.borrow_mut();
            st.settings.new_session_keymap = Some(KeymapOverrides::from_map(&file.map));
            if let Err(e) = st.save_settings() {
                crate::log!("settings not saved: {e}");
            }
            drop(st);
            let m = qsa_msg::message(qsa_msg::id::KEYMAP_LOADED, &[&path.display().to_string()]);
            crate::log!("{m}");
            msgdetails::show_message(parent, &m);
        }
        None => {}
    }
}

/// The dialog on Windows: a dialog of the common controls with the same
/// list.
#[cfg(windows)]
mod native {
    use std::cell::Cell;
    use std::path::Path;
    use std::rc::Rc;

    use qsa_ui::Owner;
    use qsa_win32::units::MARGIN;
    use qsa_win32::{
        Align, Column, DialogTemplate, Event, Handler, Hwnd, ListView, Rect, Reply, code, id,
    };

    use super::{prompt, rows};

    const LIST: u16 = 100;

    fn template(file: &Path) -> DialogTemplate {
        let (w, h) = (240, 160);
        let lw = w - 2 * MARGIN;
        DialogTemplate::new("Load Keyboard Map", w, h)
            .note(0xFFFF, MARGIN, MARGIN, lw, 18, &prompt(file))
            .list_view(LIST, MARGIN, MARGIN + 22, lw, h - 3 * MARGIN - 14 - 22)
            .ok_cancel()
    }

    struct Dialog {
        rows: Vec<[String; 2]>,
        chosen: Cell<Option<usize>>,
    }

    impl Handler for Dialog {
        fn event(&self, d: Hwnd, event: Event<'_>) -> Reply {
            let list = ListView::of(d.item(LIST));
            match event {
                Event::InitDialog => {
                    let px = |w: i32| d.dialog_units(Rect::new(0, 0, w, 8)).width;
                    list.set_columns(&[
                        Column::new("Session", px(96), Align::Left),
                        Column::new("System", px(120), Align::Left),
                    ]);
                    list.set_row_count(self.rows.len());
                    list.select(Some(0));
                    Reply::Default
                }
                Event::ListCell {
                    id: LIST,
                    row,
                    column,
                    cell,
                } => {
                    if let Some(r) = self.rows.get(row) {
                        cell.text = r[column.min(1)].clone();
                    }
                    Reply::Handled
                }
                Event::ListActivate { id: LIST, row } => {
                    self.chosen.set(Some(row));
                    d.end_dialog(id::OK);
                    Reply::Handled
                }
                Event::Command {
                    id: id::OK,
                    code: code::CLICKED,
                } => {
                    if let Some(i) = list.selected() {
                        self.chosen.set(Some(i));
                        d.end_dialog(id::OK);
                    }
                    Reply::Handled
                }
                Event::Help => {
                    crate::help::show(crate::help::topic::DISPLAY_5250);
                    Reply::Handled
                }
                _ => Reply::Default,
            }
        }
    }

    fn dialog(sessions: &[(String, String)]) -> Rc<Dialog> {
        let rows = rows(sessions)
            .into_iter()
            .map(|r| {
                let mut t = r.into_iter().map(|c| c.text);
                [t.next().unwrap_or_default(), t.next().unwrap_or_default()]
            })
            .collect();
        Rc::new(Dialog {
            rows,
            chosen: Cell::new(None),
        })
    }

    pub fn choose(
        path: &Path,
        sessions: &[(String, String)],
        parent: Option<&dyn Owner>,
    ) -> Option<usize> {
        let d = dialog(sessions);
        qsa_ui::native::modal(&template(path), parent, d.clone());
        d.chosen.get()
    }

    pub fn view(file: &Path, sessions: &[(String, String)]) -> qsa_ui::goldens::View {
        let d = dialog(sessions);
        let file = file.to_owned();
        qsa_ui::goldens::View::image(move || qsa_ui::native::capture_modal(&template(&file), d))
    }
}
