// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The task pane on Windows: a surface painted as the FLTK pane
//! (`qsa_ui::TaskPane`) is, for which no stock control exists.
//!
//! - On the window colour, inside a sunken edge: a row left for the window
//!   to put a field in, with its label; rules across the pane; and groups
//!   of links.
//! - A group is a box with a tinted band for its title. The band opens and
//!   closes the group: a click, or Enter or Space when it has the focus.
//! - A link is a row with a small bullet. Under the pointer, or with the
//!   focus, its text is on the selection colour. A click, Enter or Space
//!   runs it. A dimmed link is drawn in the disabled text colour and is
//!   not highlighted, and still runs, so that what it runs can say why it
//!   is not available.
//! - Tab and Shift+Tab, and the arrow keys, Home and End, move through the
//!   bands and links; Tab past either end goes on to the window's next
//!   control.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;

use qsa_ui::theme::{self, colors};
use qsa_win32::metrics::{self, scale};
use qsa_win32::{Canvas, Colour, Font, Hwnd, KeyInput, Mouse, Painter, Rect, SurfaceHandler};

// Sizes at 96 DPI, as the FLTK pane's.
/// Padding inside the pane, and the gap between its sections.
const PAD: i32 = 8;
/// The height of the row left for the window's field.
const FIELD_H: i32 = 23;
/// The width of the field's label.
const LABEL_W: i32 = 48;
/// The height of a rule.
const RULE_H: i32 = 2;
/// The height of a group's band.
const HEADER_H: i32 = 19;
/// The height of a link's row.
const LINK_H: i32 = 16;
/// The space above the first link of a group and under its last.
const LINK_PAD: i32 = 3;

// Virtual key codes.
const VK_TAB: u16 = 0x09;
const VK_RETURN: u16 = 0x0D;
const VK_SHIFT: u16 = 0x10;
const VK_SPACE: u16 = 0x20;
const VK_END: u16 = 0x23;
const VK_HOME: u16 = 0x24;
const VK_UP: u16 = 0x26;
const VK_DOWN: u16 = 0x28;

/// A section of the pane.
pub enum Section {
    /// A rule across the pane, dividing what is above from what is below.
    Rule,
    /// A group: its title, and its links, each the command it sends and
    /// its text.
    Group(String, Vec<(u16, String)>),
}

/// What the focus or the pointer can be on: a group's band, or a link of a
/// group. A group is named by its place among the sections.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Item {
    Header(usize),
    Link(usize, usize),
}

/// Something the pane draws, with where it is from the top of the pane.
enum Part<'a> {
    Rule {
        top: i32,
    },
    /// The box around a group.
    Frame {
        top: i32,
        bottom: i32,
    },
    Header {
        item: Item,
        title: &'a str,
        collapsed: bool,
        top: i32,
        bottom: i32,
    },
    Link {
        item: Item,
        id: u16,
        text: &'a str,
        top: i32,
        bottom: i32,
    },
}

/// The pane's colours: the desktop's, and the program's own for what the
/// desktop has no colour for. With a high-contrast theme on, all of them
/// are the desktop's.
struct Palette {
    background: Colour,
    text: Colour,
    rule: Colour,
    border: Colour,
    header: Colour,
    box_edge: Colour,
    bullet: Colour,
    link: Colour,
    dimmed: Colour,
    hover: Colour,
    hover_text: Colour,
}

impl Palette {
    fn now() -> Palette {
        let own = |c: colors::Color| {
            let (r, g, b) = c.to_rgb();
            Colour::rgb(r, g, b)
        };
        let text = metrics::window_text();
        let background = metrics::window_background();
        let high_contrast = metrics::high_contrast();
        let pick = |c: colors::Color, system: Colour| if high_contrast { system } else { own(c) };
        Palette {
            background,
            text,
            rule: pick(colors::TASK_RULE, text),
            border: pick(colors::BORDER_LIGHT, text),
            header: pick(colors::TASK_HEADER, background),
            box_edge: pick(colors::FIELD_BORDER, text),
            bullet: pick(colors::BULLET, text),
            link: pick(colors::LINK, metrics::hot_light()),
            dimmed: metrics::gray_text(),
            hover: metrics::highlight(),
            hover_text: metrics::highlight_text(),
        }
    }
}

/// The task pane.
pub struct TaskPane {
    label: String,
    sections: Vec<Section>,
    /// Runs a link: given the command it sends.
    run: Box<dyn Fn(u16)>,
    hwnd: Cell<Option<Hwnd>>,
    font: RefCell<Option<Font>>,
    /// The groups that are closed, by their place among the sections.
    collapsed: RefCell<HashSet<usize>>,
    /// The links that are dimmed, by their commands.
    dimmed: RefCell<HashSet<u16>>,
    /// What the pointer is on.
    hot: Cell<Option<Item>>,
    /// What the mouse button went down on.
    pressed: Cell<Option<Item>>,
    /// What has the focus when the pane does.
    current: Cell<Option<Item>>,
    focused: Cell<bool>,
}

impl TaskPane {
    /// A pane of `sections` under a row for a field named by `label`. A
    /// link that is run gives `run` its command.
    pub fn new(label: &str, sections: Vec<Section>, run: impl Fn(u16) + 'static) -> Rc<TaskPane> {
        Rc::new(TaskPane {
            label: label.to_owned(),
            sections,
            run: Box::new(run),
            hwnd: Cell::new(None),
            font: RefCell::new(None),
            collapsed: RefCell::new(HashSet::new()),
            dimmed: RefCell::new(HashSet::new()),
            hot: Cell::new(None),
            pressed: Cell::new(None),
            current: Cell::new(None),
            focused: Cell::new(false),
        })
    }

    /// Makes the pane's control in `parent`. The controls that go over it
    /// (the field of its first row) are made before it.
    pub fn create(self: &Rc<TaskPane>, parent: Hwnd, id: u16) -> Option<Hwnd> {
        let hwnd = qsa_win32::sunken_surface(parent, id, self.clone())?;
        self.hwnd.set(Some(hwnd));
        Some(hwnd)
    }

    /// The font the pane draws its text in: the message font for its
    /// window's DPI.
    pub fn set_font(&self, font: Font) {
        *self.font.borrow_mut() = Some(font);
        self.redraw();
    }

    /// Dims the link that sends `id`, or makes it a link again.
    pub fn set_dimmed(&self, id: u16, dimmed: bool) {
        let changed = if dimmed {
            self.dimmed.borrow_mut().insert(id)
        } else {
            self.dimmed.borrow_mut().remove(&id)
        };
        if changed {
            self.redraw();
        }
    }

    /// Where the field of the first row goes, beside its label, in the
    /// pane's client area of `width` pixels at `dpi`.
    pub fn field_rect(dpi: u32, width: i32) -> Rect {
        let s = |v: i32| scale(v, dpi);
        Rect::new(
            s(PAD) + s(LABEL_W),
            s(PAD),
            (width - 2 * s(PAD) - s(LABEL_W)).max(0),
            s(FIELD_H),
        )
    }

    fn redraw(&self) {
        if let Some(hwnd) = self.hwnd.get() {
            hwnd.redraw();
        }
    }

    /// Everything under the first row, from the top down.
    fn parts(&self, dpi: u32) -> Vec<Part<'_>> {
        let s = |v: i32| scale(v, dpi);
        let collapsed = self.collapsed.borrow();
        let mut parts = Vec::new();
        let mut y = s(PAD) + s(FIELD_H) + s(PAD);
        for (place, section) in self.sections.iter().enumerate() {
            match section {
                Section::Rule => {
                    parts.push(Part::Rule { top: y });
                    y += s(RULE_H) + s(PAD);
                }
                Section::Group(title, links) => {
                    let closed = collapsed.contains(&place);
                    let top = y;
                    let header_bottom = top + s(HEADER_H);
                    let mut rows = Vec::new();
                    let mut bottom = header_bottom;
                    if !closed && !links.is_empty() {
                        let mut row = header_bottom + s(LINK_PAD);
                        for (index, (id, text)) in links.iter().enumerate() {
                            rows.push(Part::Link {
                                item: Item::Link(place, index),
                                id: *id,
                                text,
                                top: row,
                                bottom: row + s(LINK_H),
                            });
                            row += s(LINK_H);
                        }
                        bottom = row + s(LINK_PAD);
                    }
                    parts.push(Part::Frame { top, bottom });
                    parts.push(Part::Header {
                        item: Item::Header(place),
                        title,
                        collapsed: closed,
                        top,
                        bottom: header_bottom,
                    });
                    parts.extend(rows);
                    y = bottom + s(PAD);
                }
            }
        }
        parts
    }

    /// The bands and the links that show, in order: what the focus moves
    /// through.
    fn items(&self, dpi: u32) -> Vec<Item> {
        self.parts(dpi)
            .iter()
            .filter_map(|part| match part {
                Part::Header { item, .. } | Part::Link { item, .. } => Some(*item),
                _ => None,
            })
            .collect()
    }

    /// What is at a place in the pane's client area.
    fn hit(&self, surface: Hwnd, x: i32, y: i32) -> Option<Item> {
        let dpi = surface.dpi();
        let pad = scale(PAD, dpi);
        if x < pad || x >= surface.client_rect().width - pad {
            return None;
        }
        self.parts(dpi).iter().find_map(|part| match part {
            Part::Header {
                item, top, bottom, ..
            }
            | Part::Link {
                item, top, bottom, ..
            } if (*top..*bottom).contains(&y) => Some(*item),
            _ => None,
        })
    }

    /// Opens a closed group, or closes an open one.
    fn toggle(&self, place: usize) {
        let mut collapsed = self.collapsed.borrow_mut();
        if !collapsed.remove(&place) {
            collapsed.insert(place);
        }
    }

    /// Does what `item` is for: a band opens or closes its group, a link
    /// runs.
    fn activate(&self, item: Item) {
        match item {
            Item::Header(place) => {
                self.toggle(place);
                self.redraw();
            }
            Item::Link(place, index) => {
                let id = match self.sections.get(place) {
                    Some(Section::Group(_, links)) => links.get(index).map(|(id, _)| *id),
                    _ => None,
                };
                if let Some(id) = id {
                    (self.run)(id);
                }
            }
        }
    }

    fn draw(&self, canvas: &mut Canvas, dpi: u32) {
        let s = |v: i32| scale(v, dpi);
        let palette = Palette::now();
        canvas.fill(palette.background);
        let font = self.font.borrow();
        let Some(font) = font.as_ref() else {
            return;
        };
        let (left, right) = (s(PAD), canvas.width() - s(PAD));
        let line = s(1).max(1);
        let text_h = canvas.text_size("Ag", font).1;
        // A line of text, in the middle of a row from `top` to `bottom`.
        let centred = |top: i32, bottom: i32| top + (bottom - top - text_h) / 2;

        let y = centred(s(PAD), s(PAD) + s(FIELD_H));
        canvas.text(
            (left, y, left + s(LABEL_W), y + text_h),
            &self.label,
            font,
            palette.text,
            false,
        );

        let outline = |canvas: &mut Canvas, top: i32, bottom: i32, colour: Colour| {
            canvas.rect(left, top, right, top + line, colour);
            canvas.rect(left, bottom - line, right, bottom, colour);
            canvas.rect(left, top, left + line, bottom, colour);
            canvas.rect(right - line, top, right, bottom, colour);
        };
        let focus = self.current.get().filter(|_| self.focused.get());
        let hot = self.hot.get();
        let dimmed = self.dimmed.borrow();
        for part in self.parts(dpi) {
            match part {
                Part::Rule { top } => {
                    canvas.rect(0, top, canvas.width(), top + s(RULE_H), palette.rule);
                }
                Part::Frame { top, bottom } => outline(canvas, top, bottom, palette.border),
                Part::Header {
                    item,
                    title,
                    collapsed,
                    top,
                    bottom,
                } => {
                    canvas.rect(left, top, right, bottom, palette.header);
                    outline(canvas, top, bottom, palette.border);
                    // The box that says whether the group is open: a minus
                    // when it is, a plus when it is closed.
                    let size = s(9);
                    let (bx, by) = (left + s(5), top + (bottom - top - size) / 2);
                    canvas.rect(bx, by, bx + size, by + size, palette.box_edge);
                    canvas.rect(
                        bx + line,
                        by + line,
                        bx + size - line,
                        by + size - line,
                        palette.background,
                    );
                    let middle = (size - line) / 2;
                    canvas.rect(
                        bx + 2 * line,
                        by + middle,
                        bx + size - 2 * line,
                        by + middle + line,
                        palette.text,
                    );
                    if collapsed {
                        canvas.rect(
                            bx + middle,
                            by + 2 * line,
                            bx + middle + line,
                            by + size - 2 * line,
                            palette.text,
                        );
                    }
                    let tx = left + s(20);
                    let ty = centred(top, bottom);
                    canvas.text(
                        (tx, ty, right - s(4), ty + text_h),
                        title,
                        font,
                        palette.text,
                        false,
                    );
                    if focus == Some(item) {
                        let tw = canvas.text_size(title, font).0.min(right - s(4) - tx);
                        canvas.focus_rect(tx - s(2), top + s(2), tx + tw + s(2), bottom - s(2));
                    }
                }
                Part::Link {
                    item,
                    id,
                    text,
                    top,
                    bottom,
                } => {
                    let row_left = left + line;
                    let dot = s(4);
                    let (dx, dy) = (row_left + s(15), top + (bottom - top - dot) / 2);
                    canvas.rect(dx, dy, dx + dot, dy + dot, palette.bullet);
                    let tx = row_left + s(24);
                    let limit = right - line - s(2);
                    let tw = canvas.text_size(text, font).0.min(limit - tx);
                    let is_dimmed = dimmed.contains(&id);
                    let lit = !is_dimmed && (hot == Some(item) || focus == Some(item));
                    let colour = if lit {
                        canvas.rect(tx - s(2), top, tx + tw + s(2), bottom, palette.hover);
                        palette.hover_text
                    } else if is_dimmed {
                        palette.dimmed
                    } else {
                        palette.link
                    };
                    let ty = centred(top, bottom);
                    canvas.text((tx, ty, limit, ty + text_h), text, font, colour, false);
                    if focus == Some(item) {
                        canvas.focus_rect(tx - s(2), top, tx + tw + s(2), bottom);
                    }
                }
            }
        }
    }
}

impl SurfaceHandler for TaskPane {
    fn paint(&self, surface: Hwnd, painter: &mut Painter) {
        let dpi = surface.dpi();
        painter.draw(|canvas| self.draw(canvas, dpi));
    }

    fn key(&self, surface: Hwnd, key: &KeyInput) -> bool {
        if key.up || key.ctrl || key.alt {
            return false;
        }
        let items = self.items(surface.dpi());
        let at = self
            .current
            .get()
            .and_then(|current| items.iter().position(|item| *item == current));
        let last = items.len().checked_sub(1);
        let to = |place: Option<usize>| {
            if let Some(item) = place.and_then(|p| items.get(p)) {
                self.current.set(Some(*item));
                self.redraw();
            }
        };
        match key.vk {
            VK_TAB => {
                let next = if key.shift {
                    at.and_then(|place| place.checked_sub(1))
                } else {
                    Some(at.map_or(0, |place| place + 1)).filter(|place| *place < items.len())
                };
                match next {
                    Some(_) => to(next),
                    // Past either end: on to the window's next control.
                    None => surface.focus_next(key.shift),
                }
                true
            }
            VK_DOWN => {
                to(at.map_or(Some(0), |place| Some(place + 1).min(last)));
                true
            }
            VK_UP => {
                to(Some(at.map_or(0, |place| place.saturating_sub(1))));
                true
            }
            VK_HOME => {
                to(Some(0));
                true
            }
            VK_END => {
                to(last);
                true
            }
            VK_RETURN | VK_SPACE => match at {
                Some(place) => {
                    self.activate(items[place]);
                    true
                }
                None => false,
            },
            _ => false,
        }
    }

    fn mouse(&self, surface: Hwnd, mouse: Mouse) -> bool {
        match mouse {
            Mouse::Move { x, y } => {
                let over = self.hit(surface, x, y);
                let hot = over.filter(|_| theme::hover_effects());
                if self.hot.replace(hot) != hot {
                    self.redraw();
                }
                matches!(over, Some(Item::Link(..)))
            }
            Mouse::Down { x, y } => {
                let over = self.hit(surface, x, y);
                self.pressed.set(over);
                if over.is_some() {
                    self.current.set(over);
                }
                match over {
                    // A band answers as the button goes down.
                    Some(item @ Item::Header(_)) => self.activate(item),
                    _ => self.redraw(),
                }
                false
            }
            Mouse::Up { x, y } => {
                let pressed = self.pressed.take();
                if let Some(item @ Item::Link(..)) = pressed
                    && self.hit(surface, x, y) == pressed
                {
                    self.activate(item);
                }
                false
            }
            Mouse::Leave => {
                if self.hot.take().is_some() {
                    self.redraw();
                }
                false
            }
        }
    }

    fn focus(&self, surface: Hwnd, focused: bool) {
        self.focused.set(focused);
        // Tab brings the focus to the first of the pane, Shift and Tab to
        // its last; a click leaves it for what was clicked.
        if focused && qsa_win32::key_is_down(VK_TAB) {
            let items = self.items(surface.dpi());
            let item = if qsa_win32::key_is_down(VK_SHIFT) {
                items.last()
            } else {
                items.first()
            };
            self.current.set(item.copied());
        }
        self.redraw();
    }
}
