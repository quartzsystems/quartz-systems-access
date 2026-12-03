// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The status bar: `msctls_statusbar32`, with parts and a size grip. A
//! part can have its text in a colour of its own
//! ([`StatusBar::set_text_coloured`]), which the bar's window draws.

use std::cell::RefCell;
use std::collections::HashMap;

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Gdi::{
    DT_END_ELLIPSIS, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DrawTextW, HFONT, SelectObject,
    SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::UI::Controls::{
    DRAWITEMSTRUCT, SB_SETPARTS, SB_SETTEXTW, SB_SIMPLE, SB_SIMPLEID, SBARS_SIZEGRIP,
    SBT_NOBORDERS, SBT_OWNERDRAW, STATUSCLASSNAMEW,
};
use windows::Win32::UI::WindowsAndMessaging::{WM_GETFONT, WM_SIZE};

use crate::util::wide;
use crate::window::{Colour, Hwnd, Window};

thread_local! {
    /// The parts drawn in a colour of their own: by the bar's handle and
    /// the part, the text and its colour.
    static COLOURED: RefCell<HashMap<(isize, usize), (String, Colour)>> =
        RefCell::new(HashMap::new());
}

/// Draws a part of a status bar that has a colour of its own, for the
/// `WM_DRAWITEM` its window was sent: `false` when the item is not one.
pub(crate) fn draw_part(item: &DRAWITEMSTRUCT) -> bool {
    let bar = item.hwndItem.0 as isize;
    let part = item.itemID as usize;
    let Some((text, colour)) = COLOURED.with(|c| c.borrow().get(&(bar, part)).cloned()) else {
        return false;
    };
    let mut units: Vec<u16> = text.encode_utf16().collect();
    let dpi = Hwnd(item.hwndItem).dpi();
    let mut area: RECT = item.rcItem;
    // The bar leaves this much before the text of a part it draws itself.
    area.left += crate::metrics::scale(3, dpi);
    if units.is_empty() {
        return true;
    }
    // SAFETY: the context is the one Windows gave for the item, valid
    // while the message is answered; the bar's font is its own and only
    // selected here; the text and rectangle outlive the call.
    unsafe {
        let font = HFONT(Hwnd(item.hwndItem).send(WM_GETFONT, 0, 0) as *mut _);
        let before = (!font.is_invalid()).then(|| SelectObject(item.hDC, font.into()));
        SetBkMode(item.hDC, TRANSPARENT);
        SetTextColor(item.hDC, crate::metrics::chosen(colour).colorref());
        DrawTextW(
            item.hDC,
            &mut units,
            &mut area,
            DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
        );
        if let Some(before) = before {
            SelectObject(item.hDC, before);
        }
    }
    true
}

/// A status bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatusBar(Hwnd);

impl StatusBar {
    /// A status bar along the bottom of `parent`, with a size grip.
    pub fn create(parent: Hwnd, id: u16) -> StatusBar {
        StatusBar(Window::control(
            parent,
            STATUSCLASSNAMEW,
            "",
            SBARS_SIZEGRIP,
            0,
            id,
        ))
    }

    /// The control.
    pub fn hwnd(self) -> Hwnd {
        self.0
    }

    /// Has the bar place itself along the bottom of its parent, which it
    /// does by itself when told that the size changed. Call when the
    /// parent is resized.
    pub fn place(self) {
        self.0.send(WM_SIZE, 0, 0);
    }

    /// The height of the bar in pixels, whether or not it is shown.
    pub fn height(self) -> i32 {
        self.0.screen_rect().height
    }

    /// Divides the bar into parts, each given by where its right edge is,
    /// in pixels from the left of the bar. The last may be -1, for the
    /// rest of the bar.
    pub fn set_parts(self, right_edges: &[i32]) {
        // The slice is valid for the length of the call, which copies it.
        self.0.send(
            SB_SETPARTS,
            right_edges.len(),
            right_edges.as_ptr() as isize,
        );
    }

    /// Sets the text of a part, in the bar's own colour.
    pub fn set_text(self, part: usize, text: &str) {
        COLOURED.with(|c| c.borrow_mut().remove(&(self.0.raw(), part)));
        let text = wide(text);
        // The text is terminated UTF-16 that outlives the call, which
        // copies it.
        self.0
            .send(SB_SETTEXTW, part & 0xFF, text.as_ptr() as isize);
    }

    /// Sets the text of a part in `colour`, or with `None` in the bar's
    /// own colour. Under a high-contrast theme the colour is the system's
    /// text colour.
    pub fn set_text_coloured(self, part: usize, text: &str, colour: Option<Colour>) {
        let Some(colour) = colour else {
            self.set_text(part, text);
            return;
        };
        COLOURED.with(|c| {
            c.borrow_mut()
                .insert((self.0.raw(), part), (text.to_owned(), colour))
        });
        // The bar keeps the data of a part it does not draw itself; its
        // window draws this one, from what is kept above.
        self.0
            .send(SB_SETTEXTW, (part & 0xFF) | SBT_OWNERDRAW as usize, 0);
        self.0.redraw();
    }

    /// The text of a part, as the program set it.
    pub fn text(self, part: usize) -> String {
        use windows::Win32::UI::Controls::{SB_GETTEXTLENGTHW, SB_GETTEXTW};
        if let Some((text, _)) = COLOURED.with(|c| c.borrow().get(&(self.0.raw(), part)).cloned()) {
            return text;
        }
        let length = (self.0.send(SB_GETTEXTLENGTHW, part, 0) & 0xFFFF) as usize;
        let mut buffer = vec![0u16; length + 1];
        // The buffer is one longer than the length the bar just gave.
        self.0.send(SB_GETTEXTW, part, buffer.as_mut_ptr() as isize);
        crate::util::from_wide(&buffer)
    }

    /// Shows one line of text across the whole bar in place of its parts,
    /// or with `None` shows the parts again. This is how a status bar
    /// describes the menu command under the highlight.
    pub fn set_simple(self, text: Option<&str>) {
        match text {
            Some(text) => {
                let text = wide(text);
                self.0.send(SB_SIMPLE, 1, 0);
                self.0.send(
                    SB_SETTEXTW,
                    (SB_SIMPLEID | SBT_NOBORDERS) as usize,
                    text.as_ptr() as isize,
                );
            }
            None => {
                self.0.send(SB_SIMPLE, 0, 0);
            }
        }
    }
}
