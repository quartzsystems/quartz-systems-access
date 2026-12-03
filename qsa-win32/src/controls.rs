// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The small controls: group box, static text, edit, button, check box,
//! radio button, combo box, progress bar, tab control and up-down control.
//!
//! Each is the stock window class with the styles a stock program gives
//! it. A control is made with no size; the window that owns it places it.
//! In a dialog made from a template the controls are already there, and
//! the typed wrappers are put on them with `of`.

use windows::Win32::Foundation::RECT;
use windows::Win32::UI::Controls::{
    PBM_GETPOS, PBM_SETPOS, PBM_SETRANGE32, PROGRESS_CLASSW, TCIF_TEXT, TCITEMW, TCM_ADJUSTRECT,
    TCM_GETCURSEL, TCM_INSERTITEMW, TCM_SETCURSEL, UDM_SETBUDDY, UDM_SETRANGE32, UDS_ALIGNRIGHT,
    UDS_ARROWKEYS, UDS_NOTHOUSANDS, UDS_SETBUDDYINT, UPDOWN_CLASSW, WC_TABCONTROLW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BM_GETCHECK, BM_SETCHECK, BS_AUTOCHECKBOX, BS_AUTORADIOBUTTON, BS_DEFPUSHBUTTON, BS_GROUPBOX,
    BS_PUSHBUTTON, CB_ADDSTRING, CB_GETCOUNT, CB_GETCURSEL, CB_GETLBTEXT, CB_GETLBTEXTLEN,
    CB_RESETCONTENT, CB_SETCURSEL, CBS_AUTOHSCROLL, CBS_DROPDOWN, CBS_DROPDOWNLIST, ES_AUTOHSCROLL,
    ES_AUTOVSCROLL, ES_MULTILINE, ES_NUMBER, ES_WANTRETURN, WS_CLIPSIBLINGS, WS_EX_CLIENTEDGE,
    WS_GROUP, WS_TABSTOP, WS_VSCROLL,
};
use windows::core::{PWSTR, w};

use crate::util::{from_wide, wide};
use crate::window::{Hwnd, Rect, Window};

/// Static control styles. They are numbers of the `STATIC` class that the
/// `windows` crate keeps among the system services.
const SS_LEFT: u32 = 0x0000;
const SS_RIGHT: u32 = 0x0002;
const SS_NOPREFIX: u32 = 0x0080;
const SS_ENDELLIPSIS: u32 = 0x4000;

/// A control with no id of its own: nothing is ever asked of it by id.
const NO_ID: u16 = 0xFFFF;

/// A group box: a frame with a title, around other controls.
pub fn group_box(parent: Hwnd, text: &str) -> Hwnd {
    Window::control(parent, w!("BUTTON"), text, BS_GROUPBOX as u32, 0, NO_ID)
}

/// Static text that names the control after it: an ampersand marks its
/// mnemonic, which moves the focus to that control.
pub fn label(parent: Hwnd, text: &str) -> Hwnd {
    Window::control(parent, w!("STATIC"), text, SS_LEFT, 0, NO_ID)
}

/// Static text that shows a value: nothing in it is a mnemonic, and text
/// too long for it ends in an ellipsis.
pub fn value(parent: Hwnd, text: &str, right_aligned: bool) -> Hwnd {
    let align = if right_aligned { SS_RIGHT } else { SS_LEFT };
    Window::control(
        parent,
        w!("STATIC"),
        text,
        align | SS_NOPREFIX | SS_ENDELLIPSIS,
        0,
        NO_ID,
    )
}

/// Static text the program sets and finds again by `id`: a status line, a
/// job line. Nothing in it is a mnemonic, and text too long for it ends in
/// an ellipsis.
pub fn status_text(parent: Hwnd, id: u16, text: &str) -> Hwnd {
    Window::control(
        parent,
        w!("STATIC"),
        text,
        SS_LEFT | SS_NOPREFIX | SS_ENDELLIPSIS,
        0,
        id,
    )
}

/// Text that wraps at word breaks, taken as written (`&` underlines
/// nothing).
pub fn wrapped_text(parent: Hwnd, id: u16) -> Hwnd {
    Window::control(parent, w!("STATIC"), "", SS_LEFT | SS_NOPREFIX, 0, id)
}

/// A single-line edit control. With `digits_only` it takes digits only.
pub fn edit(parent: Hwnd, id: u16, digits_only: bool) -> Hwnd {
    let digits = if digits_only { ES_NUMBER as u32 } else { 0 };
    Window::control(
        parent,
        w!("EDIT"),
        "",
        ES_AUTOHSCROLL as u32 | digits | WS_TABSTOP.0,
        WS_EX_CLIENTEDGE.0,
        id,
    )
}

/// An edit control's selection, in UTF-16 units of its text: where it
/// starts and ends (the same, with nothing selected, at the caret).
pub fn edit_selection(edit: Hwnd) -> (usize, usize) {
    /// EM_GETSEL.
    const GET_SEL: u32 = 0x00B0;
    let (mut start, mut end) = (0u32, 0u32);
    // The two places are valid for the call to write.
    edit.send(GET_SEL, (&raw mut start) as usize, (&raw mut end) as isize);
    (start as usize, end as usize)
}

/// Selects from `start` to `end`, in UTF-16 units of an edit control's
/// text, and scrolls the caret into view.
pub fn edit_set_selection(edit: Hwnd, start: usize, end: usize) {
    /// EM_SETSEL and EM_SCROLLCARET.
    const SET_SEL: u32 = 0x00B1;
    const SCROLL_CARET: u32 = 0x00B7;
    edit.send(SET_SEL, start, end as isize);
    edit.send(SCROLL_CARET, 0, 0);
}

/// Puts `text` in place of an edit control's selection, or at its caret.
pub fn edit_replace_selection(edit: Hwnd, text: &str) {
    /// EM_REPLACESEL; with TRUE the change can be undone.
    const REPLACE_SEL: u32 = 0x00C2;
    let text = wide(text);
    // The text is terminated and valid for the call, which copies it.
    edit.send(REPLACE_SEL, 1, text.as_ptr() as isize);
}

/// What an edit control can be asked to do to its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditCommand {
    Undo,
    Cut,
    Copy,
    Paste,
    SelectAll,
}

/// Has an edit control do `what`, as its own menu would.
pub fn edit_command(edit: Hwnd, what: EditCommand) {
    /// EM_UNDO, WM_CUT, WM_COPY and WM_PASTE.
    const UNDO: u32 = 0x00C7;
    const CUT: u32 = 0x0300;
    const COPY: u32 = 0x0301;
    const PASTE: u32 = 0x0302;
    match what {
        EditCommand::Undo => {
            edit.send(UNDO, 0, 0);
        }
        EditCommand::Cut => {
            edit.send(CUT, 0, 0);
        }
        EditCommand::Copy => {
            edit.send(COPY, 0, 0);
        }
        EditCommand::Paste => {
            edit.send(PASTE, 0, 0);
        }
        EditCommand::SelectAll => edit_set_selection(edit, 0, usize::MAX >> 1),
    }
}

/// Whether an edit control's text was changed since it was set, or since
/// [`edit_set_modified`] said it was not.
pub fn edit_modified(edit: Hwnd) -> bool {
    /// EM_GETMODIFY.
    const GET_MODIFY: u32 = 0x00B8;
    edit.send(GET_MODIFY, 0, 0) != 0
}

/// Says whether an edit control's text is changed.
pub fn edit_set_modified(edit: Hwnd, modified: bool) {
    /// EM_SETMODIFY.
    const SET_MODIFY: u32 = 0x00B9;
    edit.send(SET_MODIFY, usize::from(modified), 0);
}

/// Makes an edit control's text one to read, select and copy only, or one
/// to change again.
pub fn edit_set_read_only(edit: Hwnd, read_only: bool) {
    /// EM_SETREADONLY.
    const SET_READ_ONLY: u32 = 0x00CF;
    edit.send(SET_READ_ONLY, usize::from(read_only), 0);
}

/// The line and column of an edit control's caret, from 1.
pub fn edit_caret(edit: Hwnd) -> (usize, usize) {
    /// EM_LINEFROMCHAR and EM_LINEINDEX.
    const LINE_FROM_CHAR: u32 = 0x00C9;
    const LINE_INDEX: u32 = 0x00BB;
    let (_, caret) = edit_selection(edit);
    let line = edit.send(LINE_FROM_CHAR, caret, 0).max(0) as usize;
    let start = edit.send(LINE_INDEX, line, 0).max(0) as usize;
    (line + 1, caret.saturating_sub(start) + 1)
}

/// A single-line field to read, select and copy, not change.
pub fn read_only_edit(parent: Hwnd, id: u16) -> Hwnd {
    /// ES_READONLY.
    const READ_ONLY: u32 = 0x0800;
    Window::control(
        parent,
        w!("EDIT"),
        "",
        ES_AUTOHSCROLL as u32 | READ_ONLY | WS_TABSTOP.0,
        WS_EX_CLIENTEDGE.0,
        id,
    )
}

/// A link: text that does something when clicked, or when it has the focus
/// and Enter or Space is pressed. Its handler is sent
/// [`crate::Event::Command`] with the id and [`crate::code::CLICKED`].
pub fn link(parent: Hwnd, id: u16, text: &str) -> Hwnd {
    let marked = format!("<a>{}</a>", text.replace('<', "&lt;").replace('>', "&gt;"));
    Window::control(parent, w!("SysLink"), &marked, WS_TABSTOP.0, 0, id)
}

/// An etched line across the width it is given: a rule between groups.
pub fn rule(parent: Hwnd) -> Hwnd {
    /// SS_ETCHEDHORZ: a static control drawn as a sunken line.
    const SS_ETCHEDHORZ: u32 = 0x0010;
    Window::control(parent, w!("STATIC"), "", SS_ETCHEDHORZ, 0, id_none())
}

/// A control the program paints, with no edge: as [`canvas`], for a
/// surface inside something that has one, as a page inside a panel.
pub fn drawing(parent: Hwnd, id: u16) -> Hwnd {
    /// SS_OWNERDRAW: the parent draws the control.
    const SS_OWNERDRAW: u32 = 0x000D;
    Window::control(parent, w!("STATIC"), "", SS_OWNERDRAW, 0, id)
}

/// A control the program paints, with a sunken edge: its window is sent
/// [`crate::Event::Draw`] with the id whenever it is to be painted.
pub fn canvas(parent: Hwnd, id: u16) -> Hwnd {
    /// SS_OWNERDRAW: the parent draws the control.
    const SS_OWNERDRAW: u32 = 0x000D;
    Window::control(
        parent,
        w!("STATIC"),
        "",
        SS_OWNERDRAW,
        WS_EX_CLIENTEDGE.0,
        id,
    )
}

/// The id of a control nothing asks for by its id.
fn id_none() -> u16 {
    0xFFFF
}

/// An edit control of several lines that wrap: Enter starts a new line.
/// At most `limit` characters.
pub fn multiline_edit(parent: Hwnd, id: u16, limit: usize) -> Hwnd {
    /// EM_SETLIMITTEXT.
    const SET_LIMIT: u32 = 0x00C5;
    let e = Window::control(
        parent,
        w!("EDIT"),
        "",
        (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32 | WS_VSCROLL.0 | WS_TABSTOP.0,
        WS_EX_CLIENTEDGE.0,
        id,
    );
    e.send(SET_LIMIT, limit, 0);
    scroll_bar_when_needed(e);
    e
}

/// Text of several lines to read, select and copy, not change: wrapped,
/// with a scroll bar when it is long.
pub fn text_view(parent: Hwnd, id: u16) -> Hwnd {
    /// ES_READONLY.
    const READ_ONLY: u32 = 0x0800;
    let e = Window::control(
        parent,
        w!("EDIT"),
        "",
        (ES_MULTILINE | ES_AUTOVSCROLL) as u32 | READ_ONLY | WS_VSCROLL.0 | WS_TABSTOP.0,
        WS_EX_CLIENTEDGE.0,
        id,
    );
    scroll_bar_when_needed(e);
    e
}

/// Has a multi-line edit control show its vertical scroll bar only while
/// its lines do not fit, as the program's text boxes did before they were
/// the common controls, rather than always. It is checked again whenever
/// the text or the size changes. A control made from a dialog template is
/// given this with the same call.
pub fn scroll_bar_when_needed(edit: Hwnd) {
    use windows::Win32::UI::Shell::SetWindowSubclass;
    // SAFETY: the procedure lives for the whole program and removes itself
    // when the control is destroyed.
    unsafe {
        let _ = SetWindowSubclass(edit.0, Some(scroll_bar_proc), SCROLL_SUBCLASS, 0);
    }
    fit_scroll_bar(edit);
}

/// The id the multi-line edit controls' subclass is set with.
const SCROLL_SUBCLASS: usize = 0x5153_5342;

/// Shows the vertical scroll bar of a multi-line edit control if its lines
/// do not fit, and hides it if they do.
fn fit_scroll_bar(edit: Hwnd) {
    use windows::Win32::Graphics::Gdi::{
        GetDC, GetTextMetricsW, HFONT, ReleaseDC, SelectObject, TEXTMETRICW,
    };
    use windows::Win32::UI::Controls::ShowScrollBar;
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_STYLE, GetWindowLongPtrW, SB_VERT, WM_GETFONT,
    };
    /// EM_GETLINECOUNT and EM_GETRECT.
    const GET_LINE_COUNT: u32 = 0x00BA;
    const GET_RECT: u32 = 0x00B2;
    let mut area = RECT::default();
    edit.send(GET_RECT, 0, (&raw mut area) as isize);
    let lines = edit.send(GET_LINE_COUNT, 0, 0).max(1);
    let mut metrics = TEXTMETRICW::default();
    // SAFETY: the context is the control's, released here; its font is
    // selected and taken out again; `metrics` is valid for the call.
    let line_height = unsafe {
        let dc = GetDC(Some(edit.0));
        let font = HFONT(edit.send(WM_GETFONT, 0, 0) as *mut _);
        let before = (!font.is_invalid()).then(|| SelectObject(dc, font.into()));
        let _ = GetTextMetricsW(dc, &mut metrics);
        if let Some(before) = before {
            SelectObject(dc, before);
        }
        ReleaseDC(Some(edit.0), dc);
        metrics.tmHeight.max(1)
    };
    let needed = lines * line_height as isize > (area.bottom - area.top) as isize;
    // SAFETY: reading the control's style, and showing or hiding its own
    // scroll bar, take any handle.
    unsafe {
        let shown = GetWindowLongPtrW(edit.0, GWL_STYLE) & WS_VSCROLL.0 as isize != 0;
        if shown != needed {
            let _ = ShowScrollBar(edit.0, SB_VERT, needed);
        }
    }
}

unsafe extern "system" fn scroll_bar_proc(
    window: windows::Win32::Foundation::HWND,
    message: u32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
    _id: usize,
    _data: usize,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::{
        WM_CHAR, WM_CLEAR, WM_CUT, WM_KEYDOWN, WM_NCDESTROY, WM_PASTE, WM_SETFONT, WM_SETTEXT,
        WM_SIZE,
    };
    /// EM_REPLACESEL and EM_UNDO.
    const REPLACE_SEL: u32 = 0x00C2;
    const UNDO: u32 = 0x00C7;
    // SAFETY: the parameters are the ones this procedure was given.
    let result = unsafe { DefSubclassProc(window, message, wparam, lparam) };
    match message {
        WM_SIZE | WM_SETTEXT | WM_SETFONT | WM_CHAR | WM_KEYDOWN | WM_PASTE | WM_CUT | WM_CLEAR
        | REPLACE_SEL | UNDO => fit_scroll_bar(Hwnd(window)),
        WM_NCDESTROY => {
            // SAFETY: removing this procedure from the control it is on.
            unsafe {
                let _ = RemoveWindowSubclass(window, Some(scroll_bar_proc), SCROLL_SUBCLASS);
            }
        }
        _ => {}
    }
    result
}

/// The id the editable combo boxes' subclass is set with.
const UNSELECTED_SUBCLASS: usize = 0x5153_4355;

/// An editable combo box selects all its text whenever it is resized or
/// given a font: one without the focus has the selection taken off again,
/// so a window's combo boxes do not all show their text highlighted.
unsafe extern "system" fn unselected_proc(
    window: windows::Win32::Foundation::HWND,
    message: u32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
    _id: usize,
    _data: usize,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::UI::Input::KeyboardAndMouse::GetFocus;
    use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::{
        IsChild, WM_NCDESTROY, WM_SETFONT, WM_SIZE, WM_WINDOWPOSCHANGED,
    };
    // SAFETY: the parameters are the ones this procedure was given.
    let result = unsafe { DefSubclassProc(window, message, wparam, lparam) };
    match message {
        WM_SIZE | WM_SETFONT | WM_WINDOWPOSCHANGED => {
            // SAFETY: both calls take any handles.
            let focused = unsafe {
                let focus = GetFocus();
                focus == window || IsChild(window, focus).as_bool()
            };
            if !focused {
                Combo(Hwnd(window)).unselect_text();
            }
        }
        WM_NCDESTROY => {
            // SAFETY: removing this procedure from the control it is on.
            unsafe {
                let _ = RemoveWindowSubclass(window, Some(unselected_proc), UNSELECTED_SUBCLASS);
            }
        }
        _ => {}
    }
    result
}

/// A push button. With `default` it is the one Enter presses.
pub fn button(parent: Hwnd, id: u16, text: &str, default: bool) -> Hwnd {
    let kind = if default {
        BS_DEFPUSHBUTTON
    } else {
        BS_PUSHBUTTON
    };
    Window::control(
        parent,
        w!("BUTTON"),
        text,
        kind as u32 | WS_TABSTOP.0,
        0,
        id,
    )
}

/// Puts the images of `images` on a push button, in its middle: a button
/// that shows a picture in place of text. The list must outlive the
/// button's use of it. The first image is the button's in every state.
pub fn set_button_images(button: Hwnd, images: &crate::ImageList) {
    use windows::Win32::UI::Controls::{
        BCM_SETIMAGELIST, BUTTON_IMAGELIST, BUTTON_IMAGELIST_ALIGN_CENTER,
    };
    let mut list = BUTTON_IMAGELIST {
        himl: images.handle(),
        margin: RECT::default(),
        uAlign: BUTTON_IMAGELIST_ALIGN_CENTER,
    };
    // The structure is valid for the call, which copies it; the list it
    // names is the caller's to keep.
    button.send(BCM_SETIMAGELIST, 0, (&raw mut list) as isize);
    button.redraw();
}

/// A check box.
pub fn check_box(parent: Hwnd, id: u16, text: &str) -> Hwnd {
    Window::control(
        parent,
        w!("BUTTON"),
        text,
        BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0,
        0,
        id,
    )
}

/// A radio button. The first of a group starts the group: the arrow keys
/// move among the buttons of one group, and Tab moves past it.
pub fn radio_button(parent: Hwnd, id: u16, text: &str, first_of_group: bool) -> Hwnd {
    let group = if first_of_group {
        WS_GROUP.0 | WS_TABSTOP.0
    } else {
        0
    };
    Window::control(
        parent,
        w!("BUTTON"),
        text,
        BS_AUTORADIOBUTTON as u32 | group,
        0,
        id,
    )
}

/// Whether a check box or radio button is checked.
pub fn checked(control: Hwnd) -> bool {
    control.send(BM_GETCHECK, 0, 0) == 1
}

/// Checks or clears a check box or radio button.
pub fn set_checked(control: Hwnd, checked: bool) {
    control.send(BM_SETCHECK, usize::from(checked), 0);
}

/// A combo box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Combo(Hwnd);

impl Combo {
    /// A drop-down list: one of its entries is chosen, and nothing can be
    /// typed.
    pub fn drop_list(parent: Hwnd, id: u16) -> Combo {
        let style = CBS_DROPDOWNLIST as u32 | WS_VSCROLL.0 | WS_TABSTOP.0;
        Combo(Window::control(parent, w!("COMBOBOX"), "", style, 0, id))
    }

    /// A drop-down with an edit field: one of its entries is chosen, or
    /// something else is typed.
    pub fn editable(parent: Hwnd, id: u16) -> Combo {
        use windows::Win32::UI::Shell::SetWindowSubclass;
        let style = CBS_DROPDOWN as u32 | CBS_AUTOHSCROLL as u32 | WS_VSCROLL.0 | WS_TABSTOP.0;
        let combo = Window::control(parent, w!("COMBOBOX"), "", style, 0, id);
        // SAFETY: the procedure lives for the whole program and takes
        // itself off when the control is destroyed.
        unsafe {
            let _ = SetWindowSubclass(combo.0, Some(unselected_proc), UNSELECTED_SUBCLASS, 0);
        }
        Combo(combo)
    }

    /// A combo box that is already there.
    pub fn of(control: Hwnd) -> Combo {
        Combo(control)
    }

    /// The control.
    pub fn hwnd(self) -> Hwnd {
        self.0
    }

    /// Adds an entry at the end.
    pub fn add(self, text: &str) {
        let text = wide(text);
        // The text is terminated UTF-16 that outlives the call, which
        // copies it.
        self.0.send(CB_ADDSTRING, 0, text.as_ptr() as isize);
    }

    /// Removes every entry.
    pub fn clear(self) {
        self.0.send(CB_RESETCONTENT, 0, 0);
    }

    /// How many entries there are.
    pub fn count(self) -> usize {
        self.0.send(CB_GETCOUNT, 0, 0).max(0) as usize
    }

    /// The text of an entry.
    pub fn entry(self, index: usize) -> String {
        let length = self.0.send(CB_GETLBTEXTLEN, index, 0);
        let Ok(length) = usize::try_from(length) else {
            return String::new();
        };
        let mut buffer = vec![0u16; length + 1];
        // The buffer is one longer than the length the control just gave,
        // which is what the message asks for.
        self.0
            .send(CB_GETLBTEXT, index, buffer.as_mut_ptr() as isize);
        from_wide(&buffer)
    }

    /// The entry that is chosen.
    pub fn selected(self) -> Option<usize> {
        usize::try_from(self.0.send(CB_GETCURSEL, 0, 0)).ok()
    }

    /// Chooses an entry, or with `None` none.
    pub fn select(self, index: Option<usize>) {
        self.0.send(CB_SETCURSEL, index.unwrap_or(usize::MAX), 0);
        self.unselect_text();
    }

    /// Leaves an editable combo box's text unselected, with the caret at
    /// its start: setting the text selects all of it, which shows even
    /// while the box does not have the focus. A drop-down list has no
    /// text of its own and ignores this.
    fn unselect_text(self) {
        /// CB_SETEDITSEL: from -1, nothing is selected.
        const SET_EDIT_SEL: u32 = 0x0142;
        self.0.send(SET_EDIT_SEL, 0, 0x0000_FFFF);
    }

    /// What the combo box shows: the entry chosen, or what was typed.
    pub fn text(self) -> String {
        self.0.text()
    }

    /// Sets what an editable combo box shows.
    pub fn set_text(self, text: &str) {
        self.0.set_text(text);
        self.unselect_text();
    }
}

/// A progress bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress(Hwnd);

impl Progress {
    /// A progress bar from 0 to 100.
    pub fn create(parent: Hwnd) -> Progress {
        let bar = Window::control(parent, PROGRESS_CLASSW, "", 0, 0, NO_ID);
        bar.send(PBM_SETRANGE32, 0, 100);
        Progress(bar)
    }

    /// The progress bar of a dialog template, given its range of 0 to
    /// 100.
    pub fn of(control: Hwnd) -> Progress {
        control.send(PBM_SETRANGE32, 0, 100);
        Progress(control)
    }

    /// The control.
    pub fn hwnd(self) -> Hwnd {
        self.0
    }

    /// Sets how far along the bar is, from 0 to 100.
    pub fn set_percent(self, percent: u32) {
        let percent = percent.min(100) as usize;
        // The bar is animated when it moves; not moving it when it has not
        // changed keeps it still.
        if self.0.send(PBM_GETPOS, 0, 0) as usize != percent {
            self.0.send(PBM_SETPOS, percent, 0);
        }
    }

    /// How far along the bar is.
    pub fn percent(self) -> u32 {
        self.0.send(PBM_GETPOS, 0, 0).max(0) as u32
    }
}

/// An up-down control: the pair of arrows on the end of an edit control
/// that holds a number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UpDown(Hwnd);

impl UpDown {
    /// The styles of an up-down control that sets the number in its buddy
    /// edit control, sits inside its right end, and takes the arrow keys.
    pub(crate) const STYLE: u32 =
        UDS_SETBUDDYINT | UDS_ALIGNRIGHT | UDS_ARROWKEYS | UDS_NOTHOUSANDS;

    /// An up-down control on `buddy`, for numbers from `low` to `high`.
    pub fn create(parent: Hwnd, buddy: Hwnd, low: i32, high: i32) -> UpDown {
        let arrows = Window::control(parent, UPDOWN_CLASSW, "", UpDown::STYLE, 0, NO_ID);
        UpDown(arrows).attach(buddy, low, high);
        UpDown(arrows)
    }

    /// An up-down control that is already there.
    pub fn of(control: Hwnd) -> UpDown {
        UpDown(control)
    }

    /// Attaches the control to its edit control and sets its range. The
    /// control places itself inside the edit control when this is called,
    /// so it is called again after the edit control is moved.
    pub fn attach(self, buddy: Hwnd, low: i32, high: i32) {
        self.0.send(UDM_SETBUDDY, buddy.raw() as usize, 0);
        self.0.send(UDM_SETRANGE32, low as usize, high as isize);
    }

    /// The control.
    pub fn hwnd(self) -> Hwnd {
        self.0
    }
}

/// A tab control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tabs(Hwnd);

impl Tabs {
    /// A tab control with no tabs.
    pub fn create(parent: Hwnd, id: u16) -> Tabs {
        let tabs = Window::control(
            parent,
            WC_TABCONTROLW,
            "",
            // The pages are its siblings, over it: it does not paint them out.
            WS_TABSTOP.0 | WS_CLIPSIBLINGS.0,
            0,
            id,
        );
        Tabs(tabs)
    }

    /// A tab control that is already there.
    pub fn of(control: Hwnd) -> Tabs {
        Tabs(control)
    }

    /// The control.
    pub fn hwnd(self) -> Hwnd {
        self.0
    }

    /// Adds a tab at the end.
    pub fn add(self, text: &str) {
        let mut text = wide(text);
        let mut item = TCITEMW {
            mask: TCIF_TEXT,
            pszText: PWSTR(text.as_mut_ptr()),
            ..TCITEMW::default()
        };
        // The structure and the text it points at are valid for the
        // length of the call, which copies them. An index past the end
        // adds at the end.
        self.0
            .send(TCM_INSERTITEMW, i32::MAX as usize, (&raw mut item) as isize);
    }

    /// The tab that is in front.
    pub fn selected(self) -> Option<usize> {
        usize::try_from(self.0.send(TCM_GETCURSEL, 0, 0)).ok()
    }

    /// Brings a tab to the front.
    pub fn select(self, index: usize) {
        self.0.send(TCM_SETCURSEL, index, 0);
    }

    /// Puts the tab control below every other control of its window, so
    /// that its pages' controls are drawn over it. A window calls this once
    /// it has made them: a control made later goes below the ones before.
    pub fn send_to_back(self) {
        use windows::Win32::UI::WindowsAndMessaging::{
            HWND_BOTTOM, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
        };
        // SAFETY: the call takes the control's handle and flags.
        unsafe {
            let _ = SetWindowPos(
                self.0.0,
                Some(HWND_BOTTOM),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    /// How many tabs there are.
    pub fn count(self) -> usize {
        /// TCM_GETITEMCOUNT.
        const GET_ITEM_COUNT: u32 = 0x1304;
        usize::try_from(self.0.send(GET_ITEM_COUNT, 0, 0)).unwrap_or(0)
    }

    /// Takes tab `index` away.
    pub fn remove(self, index: usize) {
        /// TCM_DELETEITEM.
        const DELETE_ITEM: u32 = 0x1308;
        self.0.send(DELETE_ITEM, index, 0);
    }

    /// Changes tab `index`'s text.
    pub fn set_title(self, index: usize, text: &str) {
        /// TCM_SETITEMW.
        const SET_ITEM: u32 = 0x133D;
        let mut text = wide(text);
        let mut item = TCITEMW {
            mask: TCIF_TEXT,
            pszText: PWSTR(text.as_mut_ptr()),
            ..TCITEMW::default()
        };
        // The structure and the text it points at are valid for the length
        // of the call, which copies them.
        self.0.send(SET_ITEM, index, (&raw mut item) as isize);
    }

    /// The part of a rectangle given to the tab control that is left for
    /// the page, inside the tabs and the frame.
    pub fn page_rect(self, control: Rect) -> Rect {
        let mut rect = RECT {
            left: control.x,
            top: control.y,
            right: control.x + control.width,
            bottom: control.y + control.height,
        };
        // The rectangle is valid for the call to change. Zero asks for
        // the display area of a window rectangle.
        self.0.send(TCM_ADJUSTRECT, 0, (&raw mut rect) as isize);
        Rect::from_rect(rect)
    }
}

/// Whether a control is a link ([`link`]).
pub(crate) fn is_link(control: Hwnd) -> bool {
    control.class_name().eq_ignore_ascii_case("SysLink")
}

/// Whether a control is a status bar.
pub(crate) fn is_status_bar(control: Hwnd) -> bool {
    control.class_name() == "msctls_statusbar32"
}
