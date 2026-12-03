// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The list view, in report mode with the rows held by the program.
//!
//! The control is `SysListView32` in owner-data mode: it is told how many
//! rows there are and asks for the text of each cell as it draws it
//! ([`crate::Event::ListCell`]), so a row that changes is redrawn by
//! saying which row, and nothing is copied into the control. Full-row
//! select and double buffering are on and grid lines are off. The only
//! custom drawing is the colour of a cell's text
//! ([`crate::Event::ListCellColour`]).
//!
//! The last column reaches the right edge of the list, as a list drawn by
//! any toolkit has no empty header after its columns: it takes whatever
//! width the columns before it leave, wider or narrower than it was given,
//! as the program's lists did before they were the common controls, so a
//! list shows no horizontal scroll bar unless those columns alone are
//! wider than it.

use windows::Win32::Foundation::RECT;
use windows::Win32::UI::Controls::{
    HDF_SORTDOWN, HDF_SORTUP, HDI_FORMAT, HDITEMW, HDM_GETITEMW, HDM_SETITEMW,
    LIST_VIEW_ITEM_STATE_FLAGS, LVCF_FMT, LVCF_SUBITEM, LVCF_TEXT, LVCF_WIDTH, LVCFMT_LEFT,
    LVCFMT_RIGHT, LVCOLUMNW, LVIS_FOCUSED, LVIS_SELECTED, LVITEMW, LVM_DELETECOLUMN,
    LVM_ENSUREVISIBLE, LVM_GETCOLUMNWIDTH, LVM_GETCOUNTPERPAGE, LVM_GETHEADER, LVM_GETITEMCOUNT,
    LVM_GETITEMRECT, LVM_GETITEMTEXTW, LVM_GETNEXTITEM, LVM_GETTOPINDEX, LVM_INSERTCOLUMNW,
    LVM_REDRAWITEMS, LVM_SCROLL, LVM_SETCOLUMNWIDTH, LVM_SETEXTENDEDLISTVIEWSTYLE,
    LVM_SETIMAGELIST, LVM_SETITEMCOUNT, LVM_SETITEMSTATE, LVNI_SELECTED, LVS_EX_DOUBLEBUFFER,
    LVS_EX_FULLROWSELECT, LVS_OWNERDATA, LVS_REPORT, LVS_SHOWSELALWAYS, LVS_SINGLESEL,
    LVSICF_NOINVALIDATEALL, LVSICF_NOSCROLL, LVSIL_SMALL, WC_LISTVIEWW,
};
use windows::Win32::UI::Controls::{LVN_COLUMNCLICK, NMHDR, NMLISTVIEW};
use windows::Win32::UI::WindowsAndMessaging::{WM_NOTIFY, WS_BORDER, WS_TABSTOP};
use windows::core::{PWSTR, w};

use crate::imagelist::ImageList;
use crate::util::wide;
use crate::window::{Hwnd, Rect, Window};

pub use crate::window::CellText as Cell;

/// How the text of a column is set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    /// To the left: text.
    Left,
    /// To the right: numbers.
    Right,
}

/// Which way a column is sorted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    /// Smallest first: the arrow points up.
    Ascending,
    /// Largest first: the arrow points down.
    Descending,
}

/// A column of a list view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    /// The text of the header.
    pub title: String,
    /// The width in pixels.
    pub width: i32,
    /// How the text is set.
    pub align: Align,
}

impl Column {
    /// A column.
    pub fn new(title: &str, width: i32, align: Align) -> Column {
        Column {
            title: title.to_string(),
            width,
            align,
        }
    }
}

/// A list view. A handle on the control: copying it copies the handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ListView(pub(crate) Hwnd);

impl ListView {
    /// Makes a list view in `parent`, with no columns and no rows.
    pub fn create(parent: Hwnd, id: u16) -> ListView {
        ListView::create_with(parent, id, LVS_SINGLESEL)
    }

    /// As [`ListView::create`], with any number of rows selected at once
    /// (Ctrl and Shift with a click, as everywhere).
    pub fn create_multi(parent: Hwnd, id: u16) -> ListView {
        ListView::create_with(parent, id, 0)
    }

    fn create_with(parent: Hwnd, id: u16, single: u32) -> ListView {
        let style = LVS_REPORT | LVS_OWNERDATA | single | LVS_SHOWSELALWAYS;
        let list = Window::control(
            parent,
            WC_LISTVIEWW,
            "",
            style | WS_TABSTOP.0 | WS_BORDER.0,
            0,
            id,
        );
        ListView(list).prepare();
        ListView(list)
    }

    /// A list view that is already there, as one made from a dialog
    /// template is. Its styles are set as [`ListView::create`] sets them.
    pub fn of(control: Hwnd) -> ListView {
        ListView(control).prepare();
        ListView(control)
    }

    /// Sets the styles and the look, once: a list that has them already
    /// is left alone. Setting the look again would have the list redraw
    /// and tell its owner, and an owner that looks at its list while it
    /// handles that would never be done.
    fn prepare(self) {
        // LVS_EX_INFOTIP: the list asks for the tip of the row the
        // pointer rests on.
        let extended = LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER | 0x0000_0400;
        /// LVM_GETEXTENDEDLISTVIEWSTYLE.
        const GET_EXTENDED: u32 = 0x1037;
        let has = self.0.send(GET_EXTENDED, 0, 0) as u32;
        if has & extended == extended {
            return;
        }
        self.0.send(
            LVM_SETEXTENDEDLISTVIEWSTYLE,
            extended as usize,
            extended as isize,
        );
        // The control's own look, not Explorer's: the selection is a solid
        // bar in the selection colour, and there are no lines between the
        // columns, as in the program's lists before they were the common
        // controls.
    }

    /// The control.
    pub fn hwnd(self) -> Hwnd {
        self.0
    }

    /// Replaces the columns.
    pub fn set_columns(self, columns: &[Column]) {
        while self.0.send(LVM_DELETECOLUMN, 0, 0) != 0 {}
        // The first column of a list view is always set to the left,
        // whatever it is asked for. A column put in ahead of it and taken
        // out again afterwards is the way to have it otherwise.
        let mut spare = LVCOLUMNW {
            mask: LVCF_WIDTH,
            cx: 0,
            ..LVCOLUMNW::default()
        };
        self.0.send(LVM_INSERTCOLUMNW, 0, (&raw mut spare) as isize);
        for (index, column) in columns.iter().enumerate() {
            let mut title = wide(&column.title);
            let mut description = LVCOLUMNW {
                mask: LVCF_FMT | LVCF_WIDTH | LVCF_TEXT | LVCF_SUBITEM,
                fmt: match column.align {
                    Align::Left => LVCFMT_LEFT,
                    Align::Right => LVCFMT_RIGHT,
                },
                cx: column.width,
                pszText: PWSTR(title.as_mut_ptr()),
                iSubItem: index as i32,
                ..LVCOLUMNW::default()
            };
            // The structure and the title it points at are valid for the
            // length of the call, which copies them.
            self.0.send(
                LVM_INSERTCOLUMNW,
                index + 1,
                (&raw mut description) as isize,
            );
        }
        self.0.send(LVM_DELETECOLUMN, 0, 0);
        if let Some(last) = columns.last() {
            set_wanted_width(self.0, last.width);
            self.fit_last_column();
        }
    }

    /// Has the last column reach the right edge of the list, from the
    /// width it was given (see the module's documentation). The list does
    /// this itself whenever its size changes.
    pub fn fit_last_column(self) {
        self.fit_last_column_to(self.0.client_rect().width);
    }

    /// [`Self::fit_last_column`] to a client area `client` pixels wide:
    /// the list's own, or the one it is about to have.
    fn fit_last_column_to(self, client: i32) {
        let count = self.column_count();
        let Some(last) = count.checked_sub(1) else {
            return;
        };
        // Only a list whose columns the program set is fitted.
        if wanted_width(self.0).is_none() {
            return;
        }
        let others: i32 = (0..last).map(|c| self.column_width(c)).sum();
        let mut room = client;
        // Room is left for the vertical scroll bar the rows are about to
        // need, which the list shows without being resized.
        // SAFETY: reading a window's style takes any handle.
        let style = unsafe {
            windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                self.0.0,
                windows::Win32::UI::WindowsAndMessaging::GWL_STYLE,
            )
        };
        let has_bar = style & windows::Win32::UI::WindowsAndMessaging::WS_VSCROLL.0 as isize != 0;
        let across = style & windows::Win32::UI::WindowsAndMessaging::WS_HSCROLL.0 as isize != 0;
        let per_page = self.0.send(LVM_GETCOUNTPERPAGE, 0, 0).max(0) as usize;
        if !has_bar && self.row_count() > per_page {
            room -= crate::metrics::scroll_bar_width();
        }
        if room <= 0 {
            return;
        }
        // As in the program's lists before the common controls, the last
        // column takes what is left, wider or narrower than it was given,
        // so there is no scroll bar across: only columns before it that
        // fill the list alone push it past the edge.
        let width = (room - others).max(crate::metrics::scale(24, self.0.dpi()));
        if across {
            // The list keeps a scroll bar across it that it put up while
            // it was narrower (as it is made, at no width) until a
            // column's width changes with it there: a pixel less first
            // has it look again.
            self.0.send(LVM_SETCOLUMNWIDTH, last, (width - 1) as isize);
            self.0.send(LVM_SETCOLUMNWIDTH, last, width as isize);
        } else if self.column_width(last) != width {
            self.0.send(LVM_SETCOLUMNWIDTH, last, width as isize);
        }
    }

    /// The width of a column in pixels.
    pub fn column_width(self, column: usize) -> i32 {
        self.0.send(LVM_GETCOLUMNWIDTH, column, 0) as i32
    }

    /// Sets the width of a column in pixels. The last column is fitted to
    /// the list from it.
    pub fn set_column_width(self, column: usize, width: i32) {
        self.0.send(LVM_SETCOLUMNWIDTH, column, width as isize);
        if column + 1 == self.column_count() {
            set_wanted_width(self.0, width);
        }
        self.fit_last_column();
    }

    /// How many columns there are.
    pub fn column_count(self) -> usize {
        /// `HDM_GETITEMCOUNT`.
        const HDM_GETITEMCOUNT: u32 = 0x1200;
        self.header().send(HDM_GETITEMCOUNT, 0, 0).max(0) as usize
    }

    fn header(self) -> Hwnd {
        Hwnd::from_raw(self.0.send(LVM_GETHEADER, 0, 0))
    }

    /// Shows the sort arrow in the header of one column, or of none.
    pub fn set_sort_arrow(self, sorted: Option<(usize, Sort)>) {
        let header = self.header();
        for column in 0..self.column_count() {
            let mut item = HDITEMW {
                mask: HDI_FORMAT,
                ..HDITEMW::default()
            };
            // The structure is valid for the call to fill.
            header.send(HDM_GETITEMW, column, (&raw mut item) as isize);
            item.fmt.0 &= !(HDF_SORTUP.0 | HDF_SORTDOWN.0);
            match sorted {
                Some((sorted_column, Sort::Ascending)) if sorted_column == column => {
                    item.fmt.0 |= HDF_SORTUP.0;
                }
                Some((sorted_column, Sort::Descending)) if sorted_column == column => {
                    item.fmt.0 |= HDF_SORTDOWN.0;
                }
                _ => {}
            }
            header.send(HDM_SETITEMW, column, (&raw mut item) as isize);
        }
    }

    /// Gives the list the images that rows start with. The list must
    /// outlive the control's use of it.
    pub fn set_images(self, images: &ImageList) {
        self.0
            .send(LVM_SETIMAGELIST, LVSIL_SMALL as usize, images.handle().0);
    }

    /// Says how many rows there are. The scroll position is kept, and
    /// only the rows that came or went are redrawn.
    pub fn set_row_count(self, rows: usize) {
        self.0.send(
            LVM_SETITEMCOUNT,
            rows,
            (LVSICF_NOSCROLL | LVSICF_NOINVALIDATEALL) as isize,
        );
    }

    /// How many rows the list has been told there are.
    pub fn row_count(self) -> usize {
        self.0.send(LVM_GETITEMCOUNT, 0, 0).max(0) as usize
    }

    /// Has one row drawn again: its text will be asked for.
    pub fn redraw_row(self, row: usize) {
        self.redraw_rows(row, row);
    }

    /// Has the rows from `first` to `last` drawn again.
    pub fn redraw_rows(self, first: usize, last: usize) {
        self.0.send(LVM_REDRAWITEMS, first, last as isize);
    }

    /// Has every row that is in view drawn again.
    pub fn redraw_visible(self) {
        let top = self.top_row();
        let page = self.0.send(LVM_GETCOUNTPERPAGE, 0, 0).max(0) as usize;
        self.redraw_rows(top, top + page + 1);
    }

    /// The selected row.
    pub fn selected(self) -> Option<usize> {
        let row = self
            .0
            .send(LVM_GETNEXTITEM, usize::MAX, LVNI_SELECTED as isize);
        usize::try_from(row).ok()
    }

    /// Every selected row, in order.
    pub fn selected_rows(self) -> Vec<usize> {
        let mut out = Vec::new();
        let mut from = usize::MAX;
        loop {
            let row = self.0.send(LVM_GETNEXTITEM, from, LVNI_SELECTED as isize);
            let Ok(row) = usize::try_from(row) else {
                return out;
            };
            out.push(row);
            from = row;
        }
    }

    /// Selects exactly `rows`, the first of them focused and in view.
    pub fn select_rows(self, rows: &[usize]) {
        self.select(rows.first().copied());
        let selected = LIST_VIEW_ITEM_STATE_FLAGS(LVIS_SELECTED.0);
        let mut item = LVITEMW {
            stateMask: selected,
            state: selected,
            ..LVITEMW::default()
        };
        for row in rows.iter().skip(1) {
            // The structure is valid for the length of the call.
            self.0
                .send(LVM_SETITEMSTATE, *row, (&raw mut item) as isize);
        }
        if let Some(first) = rows.first() {
            self.ensure_visible(*first);
        }
    }

    /// Selects a row and gives it the focus within the list, or with
    /// `None` clears the selection.
    pub fn select(self, row: Option<usize>) {
        let selected_and_focused = LIST_VIEW_ITEM_STATE_FLAGS(LVIS_SELECTED.0 | LVIS_FOCUSED.0);
        let mut item = LVITEMW {
            stateMask: selected_and_focused,
            ..LVITEMW::default()
        };
        // Clear every row, then set the one. The structure is valid for
        // the length of each call.
        self.0
            .send(LVM_SETITEMSTATE, usize::MAX, (&raw mut item) as isize);
        if let Some(row) = row {
            item.state = selected_and_focused;
            self.0.send(LVM_SETITEMSTATE, row, (&raw mut item) as isize);
        }
    }

    /// Tells the window the list is in that a column header was clicked,
    /// as the list does when one is. For tests, which have no pointer.
    pub fn click_column(self, column: usize) {
        let Some(parent) = self.0.parent() else {
            return;
        };
        let notification = NMLISTVIEW {
            hdr: NMHDR {
                hwndFrom: self.0.0,
                idFrom: self.0.control_id(),
                code: LVN_COLUMNCLICK,
            },
            iItem: -1,
            iSubItem: column as i32,
            ..NMLISTVIEW::default()
        };
        // The structure is valid for the length of the call.
        parent.send(
            WM_NOTIFY,
            notification.hdr.idFrom,
            (&raw const notification) as isize,
        );
    }

    /// Scrolls so that a row is in view.
    pub fn ensure_visible(self, row: usize) {
        self.0.send(LVM_ENSUREVISIBLE, row, 0);
    }

    /// The first row in view.
    pub fn top_row(self) -> usize {
        self.0.send(LVM_GETTOPINDEX, 0, 0).max(0) as usize
    }

    /// Scrolls so that `row` is the first row in view, as far as the
    /// number of rows allows.
    pub fn set_top_row(self, row: usize) {
        let mut bounds = RECT::default();
        // The rectangle is valid for the call to fill. The height of one
        // row is what a scroll is measured in.
        if self.0.send(LVM_GETITEMRECT, 0, (&raw mut bounds) as isize) == 0 {
            return;
        }
        let row_height = (bounds.bottom - bounds.top).max(1) as isize;
        let delta = row as isize - self.top_row() as isize;
        self.0.send(LVM_SCROLL, 0, delta * row_height);
    }

    /// The text of a cell, as the list shows it: the list asks its owner
    /// for it, as it does when it draws. For exporting what is shown, and
    /// for tests.
    pub fn cell_text(self, row: usize, column: usize) -> String {
        let mut buffer = [0u16; 512];
        let mut item = LVITEMW {
            iSubItem: column as i32,
            pszText: PWSTR(buffer.as_mut_ptr()),
            cchTextMax: buffer.len() as i32,
            ..LVITEMW::default()
        };
        // The structure and the buffer it points at are valid for the
        // length of the call, which writes at most `cchTextMax` units.
        self.0.send(LVM_GETITEMTEXTW, row, (&raw mut item) as isize);
        crate::util::from_wide(&buffer)
    }

    /// The rectangle of a row on the screen, for placing a context menu
    /// asked for from the keyboard.
    pub fn row_screen_rect(self, row: usize) -> Option<Rect> {
        let mut bounds = RECT::default();
        if self
            .0
            .send(LVM_GETITEMRECT, row, (&raw mut bounds) as isize)
            == 0
        {
            return None;
        }
        let origin = self.0.screen_rect();
        let mut rect = Rect::from_rect(bounds);
        rect.x += origin.x;
        rect.y += origin.y;
        Some(rect)
    }

    /// Draws the cells of `column` in `font`: a column of system output,
    /// such as a fingerprint, in the face the program shows it in. One
    /// column of a list can have a font of its own. The font must outlive
    /// the list.
    pub fn set_column_font(self, column: usize, font: &crate::Font) {
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::UI::WindowsAndMessaging::SetPropW;
        // SAFETY: the handle is a control and the names are literals; the
        // values are a number and a font handle, kept as they are.
        unsafe {
            let _ = SetPropW(self.0.0, FONT_COLUMN, Some(HANDLE((column + 1) as *mut _)));
            let _ = SetPropW(self.0.0, COLUMN_FONT, Some(HANDLE(font.handle().0)));
        }
        self.0.redraw();
    }
}

/// The window properties that keep the column of a list with a font of its
/// own (plus one, so that none is 0) and the font.
const FONT_COLUMN: windows::core::PCWSTR = w!("QsaFontColumn");
const COLUMN_FONT: windows::core::PCWSTR = w!("QsaColumnFont");

/// The font [`ListView::set_column_font`] gave `column` of `list`, if any.
pub(crate) fn column_font(
    list: Hwnd,
    column: usize,
) -> Option<windows::Win32::Graphics::Gdi::HFONT> {
    use windows::Win32::UI::WindowsAndMessaging::GetPropW;
    // SAFETY: the handle is a control and the names are literals.
    let (which, font) = unsafe { (GetPropW(list.0, FONT_COLUMN), GetPropW(list.0, COLUMN_FONT)) };
    (which.0 as usize == column + 1 && !font.is_invalid())
        .then_some(windows::Win32::Graphics::Gdi::HFONT(font.0))
}

/// The id the list views' subclass is set with.
const FIT_SUBCLASS: usize = 0x5153_4C56;

/// The width the program gave a list's last column, kept with the list
/// (in its subclass's data), which also fits the column when the list's
/// size changes.
fn set_wanted_width(list: Hwnd, width: i32) {
    use windows::Win32::UI::Shell::SetWindowSubclass;
    // SAFETY: the procedure lives for the whole program and is removed
    // when the list is destroyed; setting it again with the same id only
    // changes its data.
    unsafe {
        let _ = SetWindowSubclass(list.0, Some(fit_proc), FIT_SUBCLASS, width.max(0) as usize);
    }
}

/// The width kept by [`set_wanted_width`].
fn wanted_width(list: Hwnd) -> Option<i32> {
    use windows::Win32::UI::Shell::GetWindowSubclass;
    let mut data = 0usize;
    // SAFETY: `data` is valid for the call to fill.
    unsafe { GetWindowSubclass(list.0, Some(fit_proc), FIT_SUBCLASS, Some(&mut data)) }
        .as_bool()
        .then_some(data as i32)
}

unsafe extern "system" fn fit_proc(
    window: windows::Win32::Foundation::HWND,
    message: u32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
    _id: usize,
    _data: usize,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::{WM_NCDESTROY, WM_SIZE};
    // A new size is fitted to before the list takes it, so that the list
    // sets its scroll bars from columns that fit: fitted after, a scroll
    // bar across it put up for the old widths can stay.
    if message == WM_SIZE {
        let width = i32::from(crate::util::loword(lparam.0 as usize));
        ListView(Hwnd(window)).fit_last_column_to(width);
    }
    // SAFETY: the parameters are the ones this procedure was given.
    let result = unsafe { DefSubclassProc(window, message, wparam, lparam) };
    match message {
        // The rows' count decides whether the vertical bar shows.
        LVM_SETITEMCOUNT => ListView(Hwnd(window)).fit_last_column(),
        WM_NCDESTROY => {
            // SAFETY: removing this procedure from the list it is on.
            unsafe {
                let _ = RemoveWindowSubclass(window, Some(fit_proc), FIT_SUBCLASS);
            }
        }
        _ => {}
    }
    result
}
