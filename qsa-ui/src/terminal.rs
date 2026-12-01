// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The 5250 display widget: the cell grid drawn as the QS/400 service
//! console draws it ([`crate::console`]), with the status line below.
//!
//! The widget keeps its own RGB back buffer at device resolution. An update
//! re-rasterizes only the cells that changed and redraws only the scanlines
//! they cover. On a resize the largest integer scale that fits is chosen and
//! the grid is centred on the background colour; nothing is ever smoothed or
//! stretched. On a desktop scaled above 100 % the buffer is drawn as one
//! full-resolution image, so FLTK maps its pixels one to one.
//!
//! The mouse selects a rectangle of cells; a click without a drag reports the
//! cell. Keys go to the callback given to [`TerminalView::on_key`].

use crate::console::{self, Canvas, GLYPH_H, Layout, Look, Oia, Paint};
use crate::keys::{Key, Shortcut};
use tn5250::screen::Screen;

/// A key as the toolkit reported it, for the keyboard map.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyPress {
    pub key: Key,
    /// Text the key produced, if any.
    pub text: String,
    pub state: Shortcut,
    /// A key coming up rather than going down.
    pub up: bool,
}

type KeyCb = Box<dyn FnMut(&KeyPress) -> bool>;
type ClickCb = Box<dyn FnMut(usize, usize)>;
type HoverCb = Box<dyn FnMut(Option<(usize, usize)>) -> bool>;
type PasteCb = Box<dyn FnMut(&str)>;

struct Inner {
    rows: usize,
    cols: usize,
    cells: Vec<Paint>,
    status: Vec<Paint>,
    look: Look,
    /// What the canvas holds, to find the damaged cells.
    drawn: Vec<Paint>,
    drawn_status: Vec<Paint>,
    drawn_look: Option<Look>,
    canvas: Canvas,
    layout: Option<Layout>,
    /// Device scale the canvas was made for.
    device: f32,
    /// Scanlines changed since the last draw.
    dirty: Option<(usize, usize)>,
    selection: Option<((usize, usize), (usize, usize))>,
    anchor: Option<(usize, usize)>,
    dragged: bool,
    on_key: Option<KeyCb>,
    on_click: Option<ClickCb>,
    on_hover: Option<HoverCb>,
    /// Whether the hand pointer is showing (FLTK's widget; the surface on
    /// Windows keeps its own).
    #[cfg_attr(windows, allow(dead_code))]
    hand: bool,
    /// Text pasted (FLTK's widget; on Windows the window reads the
    /// clipboard itself).
    #[cfg_attr(windows, allow(dead_code))]
    on_paste: Option<PasteCb>,
}

impl Inner {
    fn new() -> Inner {
        Inner {
            rows: 24,
            cols: 80,
            cells: vec![Paint::text(' ', console::Color::Green); 24 * 80],
            status: vec![Paint::text(' ', console::Color::Green); 80],
            look: Look::default(),
            drawn: Vec::new(),
            drawn_status: Vec::new(),
            drawn_look: None,
            canvas: Canvas::new(1, 1, 0),
            layout: None,
            device: 1.0,
            dirty: None,
            selection: None,
            anchor: None,
            dragged: false,
            on_key: None,
            on_click: None,
            on_hover: None,
            hand: false,
            on_paste: None,
        }
    }

    /// Takes the screen's cells and status line. A change of size (24×80
    /// to 27×132 or back) drops the selection; the next update lays the
    /// grid out afresh: the largest whole scale that fits, centred.
    fn set_screen(&mut self, s: &Screen, oia: &Oia, cursor: bool) {
        let (rows, cols) = (s.rows(), s.cols());
        let mut cells = Vec::with_capacity(rows * cols);
        for r in 0..rows {
            for c in 0..cols {
                let mut p = Paint::of(s.cell(r, c));
                p.cursor = cursor && s.addr(r, c) == s.cursor;
                cells.push(p);
            }
        }
        if (self.rows, self.cols) != (rows, cols) {
            self.selection = None;
        }
        self.rows = rows;
        self.cols = cols;
        self.cells = cells;
        self.status = console::oia_cells(oia, cols);
    }

    fn selected(&self, r: usize, c: usize) -> bool {
        self.selection.is_some_and(|((r0, c0), (r1, c1))| {
            (r0.min(r1)..=r0.max(r1)).contains(&r) && (c0.min(c1)..=c0.max(c1)).contains(&c)
        })
    }

    /// Brings the canvas up to date for a `w` by `h` device-pixel area,
    /// painting only what changed.
    fn update(&mut self, w: usize, h: usize, device: f32) {
        let fresh = Layout::fit(w, h, self.rows, self.cols, 1);
        let full = self.layout != Some(fresh)
            || self.canvas.w != w
            || self.canvas.h != h
            || self.drawn_look != Some(self.look)
            || self.device != device
            || self.drawn.len() != self.cells.len();
        let sel: Vec<Paint> = self
            .cells
            .iter()
            .enumerate()
            .map(|(i, p)| Paint {
                selected: self.selected(i / self.cols, i % self.cols),
                ..*p
            })
            .collect();
        let l = fresh;
        let band = GLYPH_H * l.scale;
        if full {
            self.canvas = Canvas::new(w, h, self.look.scheme.background());
            console::render(&mut self.canvas, l, &sel, Some(&self.status), self.look);
            self.dirty = Some((0, h));
        } else {
            let mut lo = usize::MAX;
            let mut hi = 0;
            for (i, (p, old)) in sel.iter().zip(&self.drawn).enumerate() {
                if p != old {
                    let (r, c) = (i / l.cols, i % l.cols);
                    let (x, y) = l.cell_xy(r, c);
                    console::paint_cell(&mut self.canvas, x, y, l.scale, *p, self.look);
                    lo = lo.min(y);
                    hi = hi.max(y + band);
                }
            }
            for (c, (p, old)) in self.status.iter().zip(&self.drawn_status).enumerate() {
                if p != old {
                    let (x, y) = l.cell_xy(l.rows, c);
                    console::paint_cell(&mut self.canvas, x, y, l.scale, *p, self.look);
                    lo = lo.min(y);
                    hi = hi.max(y + band);
                }
            }
            if lo < hi {
                let (a, b) = self.dirty.unwrap_or((lo, hi));
                self.dirty = Some((a.min(lo), b.max(hi).min(h)));
            }
        }
        self.drawn = sel;
        self.drawn_status = self.status.clone();
        self.drawn_look = Some(self.look);
        self.layout = Some(l);
        self.device = device;
    }
}

/// A rectangle of screen text, one line per row, trailing blanks dropped.
pub fn block_text(s: &Screen, r0: usize, c0: usize, r1: usize, c1: usize) -> String {
    let rows = s.text_rows();
    let mut out = Vec::new();
    for row in rows.iter().take(r1.min(s.rows() - 1) + 1).skip(r0) {
        let line: String = row
            .chars()
            .skip(c0)
            .take(c1.min(s.cols() - 1) + 1 - c0)
            .collect();
        out.push(line.trim_end().to_owned());
    }
    out.join("\n")
}

#[cfg(windows)]
#[path = "terminal_win.rs"]
pub mod native;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::console::{GLYPH_H, GLYPH_W};
    use tn5250::negotiate::ScreenSize;

    fn oia() -> Oia {
        Oia {
            system: "SYS".into(),
            state: "Connected".into(),
            keyboard: None,
            insert: false,
            message_waiting: false,
            tls: false,
            cursor: (1, 1),
        }
    }

    fn screen(size: ScreenSize, text: &str) -> Screen {
        let mut s = Screen::new(size, tn5250::codepage::default_page());
        s.clear(size);
        for (c, ch) in text.chars().enumerate() {
            let b = s.page().to_byte(ch).unwrap_or(0x40);
            let a = s.addr(0, c);
            s.set_byte(a, b);
        }
        s.recompute_attrs();
        s
    }

    /// Whether every pixel outside the grid and status line is background.
    fn outside_is_background(inner: &Inner, bg: u32) -> bool {
        let l = inner.layout.unwrap();
        let (gw, gh) = (l.cols * GLYPH_W * l.scale, (l.rows + 1) * GLYPH_H * l.scale);
        let rgb = [(bg >> 16) as u8, (bg >> 8) as u8, bg as u8];
        let c = &inner.canvas;
        (0..c.h).all(|y| {
            (0..c.w).all(|x| {
                let inside = x >= l.x0 && x < l.x0 + gw && y >= l.y0 && y < l.y0 + gh;
                inside || c.px[(y * c.w + x) * 3..][..3] == rgb
            })
        })
    }

    #[test]
    fn switching_screen_sizes_rescales_and_recentres_cleanly() {
        // A widget sized for 24 x 80 at scale 2: 27 x 132 needs scale 1.
        let (w, h) = (80 * GLYPH_W * 2 + 40, 25 * GLYPH_H * 2 + 30);
        let mut inner = Inner::new();
        let bg = inner.look.scheme.background();
        inner.set_screen(&screen(ScreenSize::S24x80, "NARROW"), &oia(), false);
        inner.update(w, h, 1.0);
        let narrow = (inner.layout.unwrap(), inner.canvas.px.clone());
        assert_eq!(narrow.0.scale, 2);
        assert_eq!(narrow.0.x0, 20);
        assert!(outside_is_background(&inner, bg));

        inner.set_screen(&screen(ScreenSize::S27x132, "WIDE"), &oia(), false);
        inner.update(w, h, 1.0);
        let l = inner.layout.unwrap();
        assert_eq!((l.rows, l.cols, l.scale), (27, 132, 1));
        assert_eq!(l.x0, (w - 132 * GLYPH_W) / 2, "centred across");
        assert_eq!(l.y0, (h - 28 * GLYPH_H) / 2, "centred down");
        assert!(
            outside_is_background(&inner, bg),
            "nothing of the narrow screen is left"
        );

        // And back: the same picture as the first time, to the pixel.
        inner.set_screen(&screen(ScreenSize::S24x80, "NARROW"), &oia(), false);
        inner.update(w, h, 1.0);
        assert_eq!(inner.layout.unwrap(), narrow.0);
        assert!(inner.canvas.px == narrow.1, "switching back is exact");
    }
}

#[cfg(not(windows))]
#[path = "terminal_fltk.rs"]
mod view;
#[cfg(not(windows))]
pub use view::*;
