// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! An entry's Properties on Windows: a property sheet of the common
//! controls with the FLTK dialog's one page. A new name renames the entry
//! when OK is chosen; the system's refusal is shown and the sheet stays
//! open.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use qap_client::Files;
use qap_client::ifs::join;
use qsa_config::System;
use qsa_ui::Owner;
use qsa_ui::native::{Native, Page};
use qsa_win32::{DialogTemplate, Event, Handler, Hwnd, Reply};

use super::model::Row;
use super::props::{AUTHORITIES, H, W, fields};
use crate::properties::native::{FIELD_PX, INSET, LABEL_DROP, PAD, TEXT_PX, dx, dy, page_size};
use crate::qap::{self, Handle};

const NAME: u16 = 100;
const NOTE: u16 = 101;

/// The page, laid out as the FLTK dialog's is (`props::build`), in its
/// pixels from the page's corner, turned into dialog units.
fn template(row: &Row) -> DialogTemplate {
    let (w, h) = page_size(W, H);
    // The FLTK page's content: its width, and the label and value columns.
    let rw = W - 18 - 2 * PAD;
    let (lx, vx, lw) = (PAD + 12, PAD + 100, 88);
    let vw = rw - 112;
    let mut y = PAD + 14;
    let mut t = DialogTemplate::new("", w, h)
        .label(
            dx(lx + INSET),
            dy(y + LABEL_DROP),
            dx(lw - INSET),
            dy(TEXT_PX),
            "&Name:",
        )
        .edit(NAME, dx(vx), dy(y), dx(vw), dy(FIELD_PX));
    y += FIELD_PX + 12;
    // The rows are an even pitch apart in dialog units: each row's place
    // turned into them on its own rounds unevenly.
    let first = dy(y + LABEL_DROP);
    let pitch = dy(FIELD_PX + 4);
    let rows = fields(row);
    for (i, (label, value)) in rows.iter().enumerate() {
        let ry = first + pitch * i as i16;
        t = t
            .label(
                dx(lx + INSET),
                ry,
                dx(lw - INSET),
                dy(TEXT_PX),
                &qsa_ui::native::literal(label),
            )
            .value(
                0xFFFF,
                dx(vx + INSET),
                ry,
                dx(vw - INSET),
                dy(TEXT_PX),
                value,
            );
    }
    y += (FIELD_PX + 4) * rows.len() as i32;
    t.note(
        NOTE,
        dx(lx + INSET),
        dy(y + 10),
        dx(rw - 24 - INSET),
        dy(48),
        AUTHORITIES,
    )
}

struct General {
    name: String,
    /// For a real Properties: what renames it, and the new path once it is.
    renaming: Option<(Handle, System, String)>,
    renamed: RefCell<Option<String>>,
    done: Cell<bool>,
}

impl General {
    fn apply(&self, page: Hwnd) -> Reply {
        let Some((h, sys, path)) = &self.renaming else {
            return Reply::Default;
        };
        if self.done.get() {
            return Reply::Default;
        }
        let new = page.item(NAME).text().trim().to_owned();
        if new.is_empty() || new == self.name {
            self.done.set(true);
            return Reply::Default;
        }
        let refused = if new.contains('/') {
            Some("A name has no / in it.".to_owned())
        } else {
            let to = join(qap_client::ifs::parent(path), &new);
            let (from, t) = (path.clone(), to.clone());
            match qap::busy(|| qap::lock(h).rename(&from, &t, false)) {
                Ok(()) => {
                    *self.renamed.borrow_mut() = Some(to);
                    None
                }
                Err(e) => Some(qap::explain(sys, &e).line()),
            }
        };
        match refused {
            None => {
                self.done.set(true);
                Reply::Default
            }
            Some(text) => {
                let sheet = page.parent().map(Native);
                qsa_ui::MessageBox::new("Properties", &text)
                    .glyph(qsa_ui::Glyph::Cross)
                    .run(sheet.as_ref().map(|n| n as &dyn Owner));
                page.item(NAME).focus();
                Reply::Value(1)
            }
        }
    }
}

impl Handler for General {
    fn event(&self, page: Hwnd, event: Event<'_>) -> Reply {
        match event {
            Event::InitDialog => {
                page.item(NAME).set_text(&self.name);
                // The note is grey: a disabled static, on the page's own
                // background.
                page.item(NOTE).set_enabled(false);
                Reply::Default
            }
            Event::Command { id: NAME, code } if code == qsa_win32::code::EDIT_CHANGE => {
                page.page_changed();
                Reply::Default
            }
            Event::Apply => self.apply(page),
            Event::Help => {
                crate::help::show(crate::help::topic::INTEGRATED_FILE_SYSTEM);
                Reply::Handled
            }
            _ => Reply::Default,
        }
    }
}

fn pages(row: &Row, renaming: Option<(Handle, System, String)>) -> (Vec<Page>, Rc<General>) {
    let g = Rc::new(General {
        name: row.entry.name.clone(),
        renaming,
        renamed: RefCell::new(None),
        done: Cell::new(false),
    });
    let h: Rc<dyn Handler> = g.clone();
    (vec![("General".to_owned(), template(row), h)], g)
}

fn title(row: &Row) -> String {
    format!("Properties - {}", row.entry.name)
}

/// Shows `row`'s Properties; the new path when OK renamed it.
pub fn run(parent: Option<&dyn Owner>, h: &Handle, sys: &System, row: &Row) -> Option<String> {
    let (pages, g) = pages(row, Some((h.clone(), sys.clone(), row.path.clone())));
    if qsa_ui::native::sheet(parent, &title(row), pages, 0) {
        g.renamed.borrow_mut().take()
    } else {
        None
    }
}

/// `row`'s Properties as a screenshot view.
pub fn view(row: &Row) -> qsa_ui::goldens::View {
    let row = row.clone();
    qsa_ui::goldens::View::image(move || {
        let (pages, _) = pages(&row, None);
        qsa_ui::native::capture_sheet(&title(&row), pages, 0)
    })
}
