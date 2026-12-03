// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! A control the program paints: a static control that is drawn by its
//! owner, and the [`Canvas`] it is drawn on.
//!
//! It is for what no stock control shows: a welcome panel, a task pane.
//! A [`crate::surface`] paints on one too ([`crate::Painter::draw`]).
//! Everything is painted on a bitmap in memory and copied to the screen in
//! one piece when the canvas is dropped, so that a picture that changes
//! does not flicker.

use windows::Win32::Foundation::{COLORREF, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    BitBlt, COLOR_GRAYTEXT, COLOR_WINDOW, COLOR_WINDOWTEXT, CreateCompatibleBitmap,
    CreateCompatibleDC, CreatePen, CreateSolidBrush, DT_END_ELLIPSIS, DT_NOPREFIX, DT_SINGLELINE,
    DT_WORDBREAK, DeleteDC, DeleteObject, DrawTextW, FillRect, GetSysColor, HBITMAP, HDC, HGDIOBJ,
    PS_SOLID, Polyline, SRCCOPY, SYS_COLOR_INDEX, SelectObject, SetBkMode, SetTextColor,
    TRANSPARENT,
};
use windows::Win32::UI::Controls::DRAWITEMSTRUCT;
use windows::Win32::UI::WindowsAndMessaging::{DI_NORMAL, DrawIconEx};

use crate::window::Colour;

impl Colour {
    fn system(index: SYS_COLOR_INDEX) -> Colour {
        // SAFETY: the call takes a plain number and returns one.
        Colour::from_colorref(unsafe { GetSysColor(index) })
    }

    /// The background of a window that shows something to read: white,
    /// unless the user has it otherwise.
    pub fn window() -> Colour {
        Colour::system(COLOR_WINDOW)
    }

    /// The colour of text in a window.
    pub fn window_text() -> Colour {
        Colour::system(COLOR_WINDOWTEXT)
    }

    /// The colour of text that is greyed.
    pub fn gray_text() -> Colour {
        Colour::system(COLOR_GRAYTEXT)
    }

    /// The colour of a dialog's or a button's face.
    pub fn face() -> Colour {
        Colour::system(windows::Win32::Graphics::Gdi::COLOR_BTNFACE)
    }
}

/// What a control that is drawn by its owner is painted on, in pixels
/// from its top left corner. What is painted shows when the canvas is
/// dropped.
#[derive(Debug)]
pub struct Canvas {
    target: HDC,
    area: RECT,
    memory: HDC,
    bitmap: HBITMAP,
    /// What the memory context had selected before the bitmap.
    before: HGDIOBJ,
}

impl Canvas {
    /// The canvas of a `WM_DRAWITEM`: `None` if no bitmap could be made,
    /// in which case nothing is painted.
    pub(crate) fn of(item: &DRAWITEMSTRUCT) -> Option<Canvas> {
        // SAFETY: `item.hDC` is the device context Windows gave for the
        // control, valid for the message, which the canvas does not
        // outlive.
        unsafe { Canvas::over(item.hDC, item.rcItem) }
    }

    /// A canvas over `area` of a device context: `None` if no bitmap
    /// could be made, in which case nothing is painted.
    ///
    /// # Safety
    ///
    /// `target` must be a device context that is valid until the canvas
    /// is dropped.
    pub(crate) unsafe fn over(target: HDC, area: RECT) -> Option<Canvas> {
        let (width, height) = (area.right - area.left, area.bottom - area.top);
        if width <= 0 || height <= 0 {
            return None;
        }
        // SAFETY: by the contract of this function `target` is valid.
        // What is made here is released in `drop`, or here if making the
        // rest of it fails.
        unsafe {
            let memory = CreateCompatibleDC(Some(target));
            if memory.is_invalid() {
                return None;
            }
            let bitmap = CreateCompatibleBitmap(target, width, height);
            if bitmap.is_invalid() {
                let _ = DeleteDC(memory);
                return None;
            }
            let before = SelectObject(memory, bitmap.into());
            Some(Canvas {
                target,
                area,
                memory,
                bitmap,
                before,
            })
        }
    }

    /// The width in pixels.
    pub fn width(&self) -> i32 {
        self.area.right - self.area.left
    }

    /// The height in pixels.
    pub fn height(&self) -> i32 {
        self.area.bottom - self.area.top
    }

    /// Fills the whole canvas with a colour.
    pub fn fill(&mut self, colour: Colour) {
        let whole = RECT {
            left: 0,
            top: 0,
            right: self.width(),
            bottom: self.height(),
        };
        // SAFETY: the memory context is this canvas's own; the brush is
        // made, used and deleted here.
        unsafe {
            let brush = CreateSolidBrush(colour.colorref());
            FillRect(self.memory, &whole, brush);
            let _ = DeleteObject(brush.into());
        }
    }

    /// Fills a rectangle with a colour: from `left` and `top` up to, and
    /// not with, `right` and `bottom`.
    pub fn rect(&mut self, left: i32, top: i32, right: i32, bottom: i32, colour: Colour) {
        let area = RECT {
            left,
            top,
            right,
            bottom,
        };
        // SAFETY: the memory context is this canvas's own; the brush is
        // made, used and deleted here. A rectangle that is partly or
        // wholly outside the bitmap is clipped by the system.
        unsafe {
            let brush = CreateSolidBrush(colour.colorref());
            FillRect(self.memory, &area, brush);
            let _ = DeleteObject(brush.into());
        }
    }

    /// Draws a line one pixel wide through the points, in order.
    pub fn polyline(&mut self, points: &[(i32, i32)], colour: Colour) {
        if points.len() < 2 {
            return;
        }
        let points: Vec<POINT> = points.iter().map(|(x, y)| POINT { x: *x, y: *y }).collect();
        let colour: COLORREF = colour.colorref();
        // SAFETY: the memory context is this canvas's own; the pen is
        // made, selected, taken out again and deleted here.
        unsafe {
            let pen = CreatePen(PS_SOLID, 1, colour);
            let before = SelectObject(self.memory, pen.into());
            let _ = Polyline(self.memory, &points);
            SelectObject(self.memory, before);
            let _ = DeleteObject(pen.into());
        }
    }

    /// Draws a line one pixel wide from one point to another.
    pub fn line(&mut self, from: (i32, i32), to: (i32, i32), colour: Colour) {
        self.polyline(&[from, to], colour);
    }

    /// Writes `text` in `font` and `colour` in the rectangle from `left`,
    /// `top` to `right`, `bottom`, on whatever is there. With `wrap` it
    /// breaks at words onto as many lines as fit, and a line break starts
    /// a new line; without, it is one line cut off with an ellipsis.
    /// Returns the height it took, in pixels.
    pub fn text(
        &mut self,
        area: (i32, i32, i32, i32),
        text: &str,
        font: &crate::Font,
        colour: Colour,
        wrap: bool,
    ) -> i32 {
        // No text draws nothing; an empty slice's pointer is not one
        // DrawTextW may be given.
        if text.is_empty() {
            return 0;
        }
        let (left, top, right, bottom) = area;
        let mut rect = RECT {
            left,
            top,
            right,
            bottom,
        };
        let mut units: Vec<u16> = text.encode_utf16().collect();
        let flags = DT_NOPREFIX
            | if wrap {
                DT_WORDBREAK
            } else {
                DT_SINGLELINE | DT_END_ELLIPSIS
            };
        // SAFETY: the memory context is this canvas's own; the font is
        // selected and taken out again here, and outlives the call; the
        // text and the rectangle are valid for the length of the call.
        unsafe {
            let before = SelectObject(self.memory, font.handle().into());
            SetBkMode(self.memory, TRANSPARENT);
            SetTextColor(self.memory, colour.colorref());
            let height = DrawTextW(self.memory, &mut units, &mut rect, flags);
            SelectObject(self.memory, before);
            height
        }
    }

    /// The width and height `text` takes on one line in `font`, in
    /// pixels.
    pub fn text_size(&self, text: &str, font: &crate::Font) -> (i32, i32) {
        use windows::Win32::Foundation::SIZE;
        use windows::Win32::Graphics::Gdi::GetTextExtentPoint32W;
        let units: Vec<u16> = text.encode_utf16().collect();
        let mut size = SIZE::default();
        // SAFETY: the memory context is this canvas's own; the font is
        // selected and taken out again here, and outlives the call; the
        // text and the size are valid for the length of the call. No text
        // measures as nothing wide and a line high.
        unsafe {
            let before = SelectObject(self.memory, font.handle().into());
            let _ = GetTextExtentPoint32W(self.memory, &units, &mut size);
            SelectObject(self.memory, before);
        }
        (size.cx, size.cy)
    }

    /// Draws the dotted rectangle that marks the keyboard focus, from
    /// `left` and `top` up to, and not with, `right` and `bottom`, over
    /// what is there.
    pub fn focus_rect(&mut self, left: i32, top: i32, right: i32, bottom: i32) {
        use windows::Win32::Graphics::Gdi::{DrawFocusRect, SetBkColor};
        let area = RECT {
            left,
            top,
            right,
            bottom,
        };
        // SAFETY: the memory context is this canvas's own. The rectangle
        // is drawn by inverting, for which the colours are set to the
        // black on white it expects.
        unsafe {
            SetTextColor(self.memory, COLORREF(0x0000_0000));
            SetBkColor(self.memory, COLORREF(0x00FF_FFFF));
            let _ = DrawFocusRect(self.memory, &area);
        }
    }

    /// Draws `text` on one line with its baseline at `y` and its left at
    /// `x`, in `font` and `colour`, on whatever is there, kept inside
    /// `clip` (left, top, right, bottom).
    pub fn text_at(
        &mut self,
        x: i32,
        y: i32,
        text: &str,
        font: &crate::Font,
        colour: Colour,
        clip: (i32, i32, i32, i32),
    ) {
        use windows::Win32::Graphics::Gdi::{
            ETO_CLIPPED, ExtTextOutW, SetTextAlign, TA_BASELINE, TA_LEFT,
        };
        if text.is_empty() {
            return;
        }
        let units: Vec<u16> = text.encode_utf16().collect();
        let area = RECT {
            left: clip.0,
            top: clip.1,
            right: clip.2,
            bottom: clip.3,
        };
        // SAFETY: the memory context is this canvas's own; the font is
        // selected and taken out again here, and outlives the call; the
        // text and the rectangle are valid for the length of the call.
        unsafe {
            let before = SelectObject(self.memory, font.handle().into());
            SetBkMode(self.memory, TRANSPARENT);
            SetTextColor(self.memory, colour.colorref());
            let align = SetTextAlign(self.memory, TA_BASELINE | TA_LEFT);
            let _ = ExtTextOutW(
                self.memory,
                x,
                y,
                ETO_CLIPPED,
                Some(&area),
                windows::core::PCWSTR(units.as_ptr()),
                units.len() as u32,
                None,
            );
            SetTextAlign(
                self.memory,
                windows::Win32::Graphics::Gdi::TEXT_ALIGN_OPTIONS(align),
            );
            SelectObject(self.memory, before);
        }
    }

    /// Draws image `index` of `images` with its top left corner at `x`,
    /// `y`, blended over what is there.
    pub fn image(&mut self, images: &crate::ImageList, index: usize, x: i32, y: i32) {
        use windows::Win32::UI::Controls::{ILD_TRANSPARENT, ImageList_Draw};
        // SAFETY: the memory context is this canvas's own; the list is
        // valid while borrowed, and an index past its end draws nothing.
        unsafe {
            let _ = ImageList_Draw(
                images.handle(),
                index as i32,
                self.memory,
                x,
                y,
                ILD_TRANSPARENT,
            );
        }
    }

    /// Draws the program's icon, `size` pixels square, with its top left
    /// corner at `x`, `y`. A program with no icon draws none.
    pub fn program_icon(&mut self, x: i32, y: i32, size: i32) {
        let Some(icon) = crate::window::program_icon_sized(size) else {
            return;
        };
        // SAFETY: the memory context is this canvas's own; the icon is
        // the program's shared one, not drawn into or freed here.
        unsafe {
            let _ = DrawIconEx(self.memory, x, y, icon, size, size, 0, None, DI_NORMAL);
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: the contexts and the bitmap are the ones `of` was given
        // and made, and are released once, here.
        unsafe {
            let _ = BitBlt(
                self.target,
                self.area.left,
                self.area.top,
                self.width(),
                self.height(),
                Some(self.memory),
                0,
                0,
                SRCCOPY,
            );
            SelectObject(self.memory, self.before);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.memory);
        }
    }
}
