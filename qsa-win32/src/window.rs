// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Windows, and the routing of their messages to Rust.
//!
//! A [`Window`] is a top-level window of one window class, registered
//! here. Its messages are turned into [`Event`]s and given to the
//! [`Handler`] held for that window; what the handler does not handle goes
//! to the default window procedure, so that everything a handler does not
//! care about behaves as it does in any other program. Dialogs made from
//! a [`crate::DialogTemplate`] get their events the same way, through the
//! dialog manager.
//!
//! A handler is called with `&self`. Win32 calls a window back while it is
//! already in a call: a handler that shows a dialog is still on the stack
//! when the timer of the window behind the dialog fires. A handler
//! therefore keeps its state in cells and must not hold a borrow across
//! anything that runs a message loop.
//!
//! The only state outside the windows themselves is what Win32 requires:
//! the window class, the registered wake message, and for each thread the
//! list of its windows that take dialog navigation.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::OnceLock;

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    COLOR_BTNFACE, COLOR_WINDOW, GetSysColorBrush, HBRUSH, HDC, HFONT, InvalidateRect,
    SelectObject, SetBkColor, SetBkMode, SetTextColor, TRANSPARENT, UpdateWindow,
};
use windows::Win32::UI::Controls::{
    CDDS_ITEMPREPAINT, CDDS_PREPAINT, CDDS_SUBITEM, CDIS_SELECTED, CDRF_DODEFAULT, CDRF_NEWFONT,
    CDRF_NOTIFYITEMDRAW, CDRF_NOTIFYSUBITEMDRAW, CLR_DEFAULT, DRAWITEMSTRUCT, LVIF_IMAGE,
    LVIF_STATE, LVIF_TEXT, LVIS_SELECTED, LVIS_STATEIMAGEMASK, LVM_GETITEMSTATE, LVN_COLUMNCLICK,
    LVN_GETDISPINFOW, LVN_GETINFOTIPW, LVN_ITEMCHANGED, LVN_KEYDOWN, NM_CLICK, NM_CUSTOMDRAW,
    NM_DBLCLK, NM_RETURN, NMHDR, NMITEMACTIVATE, NMLISTVIEW, NMLVCUSTOMDRAW, NMLVDISPINFOW,
    NMLVGETINFOTIPW, NMLVKEYDOWN, NMMOUSE, NMTBGETINFOTIPW, NMTVCUSTOMDRAW, PROPSHEETPAGEW,
    PSN_APPLY, PSNRET_INVALID, PSNRET_INVALID_NOCHANGEPAGE, PSNRET_NOERROR, TBN_GETINFOTIPW,
    TCN_SELCHANGE,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetFocus, IsWindowEnabled, SetFocus,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CS_DBLCLKS, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DestroyWindow,
    EnumChildWindows, GWLP_USERDATA, GetClassNameW, GetClientRect, GetDlgCtrlID, GetDlgItem,
    GetParent, GetWindowLongPtrW, GetWindowPlacement, GetWindowRect, GetWindowTextLengthW,
    GetWindowTextW, HICON, HMENU, IDC_ARROW, IMAGE_ICON, IsWindow, IsWindowVisible, KillTimer,
    LR_DEFAULTSIZE, LR_SHARED, LoadCursorW, LoadImageW, MF_POPUP, MINMAXINFO, PostMessageW,
    RegisterClassExW, RegisterWindowMessageW, SIZE_MINIMIZED, SW_HIDE, SW_SHOW, SWP_NOACTIVATE,
    SWP_NOZORDER, SendMessageW, SetForegroundWindow, SetMenu, SetTimer, SetWindowLongPtrW,
    SetWindowPlacement, SetWindowPos, SetWindowTextW, ShowWindow, WINDOW_EX_STYLE,
    WINDOW_LONG_PTR_INDEX, WINDOW_STYLE, WINDOWPLACEMENT, WM_CLOSE, WM_COMMAND, WM_CONTEXTMENU,
    WM_CREATE, WM_CTLCOLORSTATIC, WM_DESTROY, WM_DPICHANGED, WM_DRAWITEM, WM_GETFONT,
    WM_GETMINMAXINFO, WM_HELP, WM_INITDIALOG, WM_MENUSELECT, WM_NCCREATE, WM_NCDESTROY, WM_NOTIFY,
    WM_SETFONT, WM_SETTINGCHANGE, WM_SIZE, WM_SYSCOLORCHANGE, WM_THEMECHANGED, WM_TIMER,
    WNDCLASSEXW, WS_CHILD, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
};
use windows::core::{BOOL, PCWSTR, w};

use crate::canvas::Canvas;
use crate::font::Font;
use crate::menu::Menu;
use crate::util::{copy_to_buffer, from_wide, hiword, instance, loword, pcwstr, wide};

/// The name of the window class every [`Window`] is of.
const CLASS_NAME: PCWSTR = w!("QuartzSystems.QSAccess.Window");

/// The number of the icon group a program's resource file holds its icon
/// as; see `glyph::windows_res`.
const ICON_RESOURCE: usize = 1;

/// Where a dialog keeps its result for a notification.
const DWLP_MSGRESULT: WINDOW_LONG_PTR_INDEX = WINDOW_LONG_PTR_INDEX(0);

/// Where a dialog keeps a pointer of its owner's: here, its handler. The
/// offset is that of 64-bit Windows, the only one this program is built for on Windows.
const DWLP_USER: WINDOW_LONG_PTR_INDEX = WINDOW_LONG_PTR_INDEX(16);

/// Identifiers the dialog manager gives meaning to.
pub mod id {
    /// The default button of a dialog; also what Enter sends.
    pub const OK: u16 = 1;
    /// The cancel button of a dialog; also what Escape and closing send.
    pub const CANCEL: u16 = 2;
    /// A task dialog's Yes button.
    pub const YES: u16 = 6;
    /// A task dialog's No button.
    pub const NO: u16 = 7;
    /// A task dialog's Close button.
    pub const CLOSE: u16 = 8;
}

/// The notification codes of [`super::Event::Command`].
pub mod code {
    /// A menu item was chosen.
    pub const MENU: u16 = 0;
    /// An accelerator was pressed.
    pub const ACCELERATOR: u16 = 1;
    /// A button, check box or radio button was clicked.
    pub const CLICKED: u16 = 0;
    /// The selection of a combo box changed.
    pub const COMBO_SELECTION: u16 = 1;
    /// The text of an editable combo box changed.
    pub const COMBO_EDIT: u16 = 5;
    /// The text of an edit control changed.
    pub const EDIT_CHANGE: u16 = 0x0300;
    /// The entry chosen in a list box changed.
    pub const LIST_SELECTED: u16 = 1;
    /// An entry of a list box was double-clicked.
    pub const LIST_DOUBLE_CLICK: u16 = 2;
}

/// A rectangle in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Rect {
    /// The left edge.
    pub x: i32,
    /// The top edge.
    pub y: i32,
    /// The width.
    pub width: i32,
    /// The height.
    pub height: i32,
}

impl Rect {
    /// A rectangle from its top left corner and its size.
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    /// The rectangle with `margin` taken off every side. It does not go
    /// below nothing.
    pub fn inset(self, margin: i32) -> Rect {
        self.inset_by(margin, margin, margin, margin)
    }

    /// The rectangle with a margin taken off each side.
    pub fn inset_by(self, left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect {
            x: self.x + left,
            y: self.y + top,
            width: (self.width - left - right).max(0),
            height: (self.height - top - bottom).max(0),
        }
    }

    pub(crate) fn from_rect(rect: RECT) -> Rect {
        Rect {
            x: rect.left,
            y: rect.top,
            width: rect.right - rect.left,
            height: rect.bottom - rect.top,
        }
    }
}

/// A colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Colour {
    /// Red.
    pub r: u8,
    /// Green.
    pub g: u8,
    /// Blue.
    pub b: u8,
}

impl Colour {
    /// A colour from its parts.
    pub const fn rgb(r: u8, g: u8, b: u8) -> Colour {
        Colour { r, g, b }
    }

    pub(crate) fn from_colorref(value: u32) -> Colour {
        Colour {
            r: value as u8,
            g: (value >> 8) as u8,
            b: (value >> 16) as u8,
        }
    }

    pub(crate) fn colorref(self) -> COLORREF {
        COLORREF(u32::from(self.r) | (u32::from(self.g) << 8) | (u32::from(self.b) << 16))
    }
}

/// What a cell of a list view shows. The handler fills it in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CellText {
    /// The text.
    pub text: String,
    /// The image at the start of the row, as an index into the list's
    /// image list. Only the first column has one.
    pub image: Option<usize>,
}

/// What the highlight in a menu is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuHighlight {
    /// A command, by its id.
    Item(u16),
    /// A submenu or a separator: nothing with an id.
    Other,
    /// The menu has closed.
    Closed,
}

/// Something that happened to a window.
#[derive(Debug)]
pub enum Event<'a> {
    /// The window has been created and has no children yet.
    Create,
    /// The dialog has been created, with its controls.
    InitDialog,
    /// The user asked to close the window. Not handled, the window is
    /// destroyed.
    Close,
    /// The window is being destroyed.
    Destroy,
    /// The window itself took the keyboard focus (as a window that is not
    /// a dialog does when it is activated): it may pass it to a control.
    Focus,
    /// The client area has a new size.
    Size {
        /// The width of the client area in pixels.
        width: i32,
        /// The height of the client area in pixels.
        height: i32,
        /// The window was minimised.
        minimized: bool,
    },
    /// The window has moved to a monitor of another scaling. The window
    /// has already been moved to the rectangle Windows suggests; what is
    /// left is to make the fonts again and lay out the controls.
    DpiChanged {
        /// The new DPI.
        dpi: u32,
    },
    /// A menu item was chosen, an accelerator pressed, or a control has
    /// something to say. `code` is one of [`code`].
    Command {
        /// The id of the menu item or control.
        id: u16,
        /// What happened.
        code: u16,
    },
    /// A timer of the window fired.
    Timer {
        /// The id the timer was started with.
        id: usize,
    },
    /// A [`crate::UiSender`] for this window has something in its queue.
    Wake,
    /// The highlight in the window's menu moved.
    MenuSelect(MenuHighlight),
    /// The user asked for a context menu.
    ContextMenu {
        /// The control the request is for.
        source: Hwnd,
        /// Where, in screen coordinates, or `None` when the request came
        /// from the keyboard.
        position: Option<(i32, i32)>,
    },
    /// A list view asks what a cell shows.
    ListCell {
        /// The id of the list view.
        id: u16,
        /// The row.
        row: usize,
        /// The column.
        column: usize,
        /// What to fill in.
        cell: &'a mut CellText,
    },
    /// A list view asks what colour the text of a cell is. Left as it is,
    /// the colour is the control's own.
    ListCellColour {
        /// The id of the list view.
        id: u16,
        /// The row.
        row: usize,
        /// The column.
        column: usize,
        /// What to fill in.
        colour: &'a mut Option<Colour>,
    },
    /// The selection of a tree view changed.
    TreeSelection {
        /// The id of the tree view.
        id: u16,
        /// The item selected now.
        item: crate::TreeItem,
    },
    /// An item of a tree view is about to open: what goes under it can be
    /// read now.
    TreeExpanding {
        /// The id of the tree view.
        id: u16,
        /// The item opening.
        item: crate::TreeItem,
    },
    /// An item of a tree view was double-clicked, or Enter was pressed on
    /// it.
    TreeActivate {
        /// The id of the tree view.
        id: u16,
    },
    /// A list view was clicked: the row (none below the last) and the
    /// column.
    ListClick {
        /// The id of the list view.
        id: u16,
        /// The row.
        row: Option<usize>,
        /// The column.
        column: usize,
    },
    /// A static control, radio button or check box asks whether it sits on
    /// a surface of the window colour (a tab's page) rather than the face
    /// colour. Left as it is, it does not.
    StaticBackground {
        /// The control.
        control: Hwnd,
        /// What to fill in.
        window: &'a mut bool,
    },
    /// Files were dropped on the window from the desktop's file manager
    /// (after [`Hwnd::accept_files`]).
    FilesDropped {
        /// Their paths.
        paths: &'a [std::path::PathBuf],
    },
    /// A link in a rich edit control's document was clicked.
    Link {
        /// The id of the control.
        id: u16,
        /// Where in the document the link starts.
        at: usize,
    },
    /// A list view asks whether a row is drawn in bold. Left as it is, it
    /// is not.
    ListRowBold {
        /// The id of the list view.
        id: u16,
        /// The row.
        row: usize,
        /// What to fill in.
        bold: &'a mut bool,
    },
    /// The user asked for help: F1 in the window or a dialog of it.
    Help,
    /// A part of a status bar was clicked.
    StatusClick {
        /// The id of the status bar.
        id: u16,
        /// The part, from the left, from 0.
        part: usize,
    },
    /// A static control (a label, a value, a status line) is about to be
    /// drawn: give it a colour of its own for its text, or leave it as it
    /// is for the system's. A colour is given up for the system's text
    /// colour when a high-contrast theme is on.
    StaticColour {
        /// The id of the control.
        id: u16,
        /// What to fill in.
        colour: &'a mut Option<Colour>,
    },
    /// A column header of a list view was clicked.
    ListColumnClick {
        /// The id of the list view.
        id: u16,
        /// The column.
        column: usize,
    },
    /// A row of a list view was double-clicked.
    ListActivate {
        /// The id of the list view.
        id: u16,
        /// The row.
        row: usize,
    },
    /// The selection of a list view changed.
    ListSelection {
        /// The id of the list view.
        id: u16,
    },
    /// A key was pressed in a list view.
    ListKey {
        /// The id of the list view.
        id: u16,
        /// The virtual key code.
        key: u16,
    },
    /// The box of a row of a [`crate::CheckList`] was checked or
    /// cleared, by the user or by the program.
    ListCheck {
        /// The id of the list.
        id: u16,
        /// The row.
        row: usize,
        /// Whether the box is checked now.
        checked: bool,
    },
    /// A list view asks for the tip of a row: what is shown while the
    /// pointer rests on it. Left empty, there is no tip.
    ListTip {
        /// The id of the list view.
        id: u16,
        /// The row.
        row: usize,
        /// What to fill in.
        text: &'a mut String,
    },
    /// A toolbar asks for the tip of a button.
    ToolTip {
        /// The command id of the button.
        id: u16,
        /// What to fill in.
        text: &'a mut String,
    },
    /// A control made with [`crate::DialogTemplate::canvas`] is to be
    /// painted. What the handler paints shows when it returns.
    Draw {
        /// The id of the control.
        id: u16,
        /// What to paint on.
        canvas: &'a mut Canvas,
    },
    /// The tab of a tab control changed.
    TabChanged {
        /// The id of the tab control.
        id: u16,
    },
    /// A page of a property sheet is asked to apply what it holds: OK or
    /// Apply was pressed. Answer [`Reply::Value`] of 1 to refuse, which
    /// keeps the sheet open and shows this page, or of 2 to refuse and
    /// leave the sheet on the page it shows (after the handler chose one
    /// with [`Hwnd::select_page`]).
    Apply,
    /// The window asks for its smallest size, in pixels.
    MinSize(&'a mut (i32, i32)),
    /// A system setting, colour or theme changed.
    SettingsChanged,
}

/// What a handler says about an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
    /// Not handled: Windows does what it does by default.
    Default,
    /// Handled.
    Handled,
    /// Handled, with a result for the message.
    Value(isize),
}

/// Takes the events of a window or a dialog.
pub trait Handler {
    /// Something happened to `window`.
    fn event(&self, window: Hwnd, event: Event<'_>) -> Reply;
}

/// A window handle: a top-level window, a dialog or a control. Copying it
/// copies the handle, not the window. It is not `Send`: a window belongs
/// to the thread that made it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hwnd(pub(crate) HWND);

impl Hwnd {
    /// The handle as a number, for a [`crate::UiSender`] and for tests.
    pub fn raw(self) -> isize {
        self.0.0 as isize
    }

    /// The window with this handle number. Nothing is checked: a number
    /// that is not a window gives a handle on which every call fails
    /// harmlessly.
    pub fn from_raw(raw: isize) -> Hwnd {
        Hwnd(HWND(raw as *mut _))
    }

    /// Lets files be dropped on the window from the desktop's file manager:
    /// they come as [`Event::FilesDropped`].
    pub fn accept_files(self) {
        // SAFETY: the call takes any handle.
        unsafe { windows::Win32::UI::Shell::DragAcceptFiles(self.0, true) };
    }

    /// Whether the window is minimised.
    pub fn minimised(self) -> bool {
        use windows::Win32::UI::WindowsAndMessaging::IsIconic;
        // SAFETY: the call takes any handle.
        unsafe { IsIconic(self.0) }.as_bool()
    }

    /// Shows the window without taking the focus from the one that has
    /// it.
    pub fn show_no_activate(self) {
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNOACTIVATE;
        // SAFETY: the call takes any handle.
        unsafe {
            let _ = ShowWindow(self.0, SW_SHOWNOACTIVATE);
        }
    }

    /// Asks for the window to be looked at without bringing it forward:
    /// its taskbar button flashes until it is.
    pub fn flash(self) {
        use windows::Win32::UI::WindowsAndMessaging::{
            FLASHW_TIMERNOFG, FLASHW_TRAY, FLASHWINFO, FlashWindowEx,
        };
        let info = FLASHWINFO {
            cbSize: size_of::<FLASHWINFO>() as u32,
            hwnd: self.0,
            dwFlags: FLASHW_TRAY | FLASHW_TIMERNOFG,
            uCount: 0,
            dwTimeout: 0,
        };
        // SAFETY: `info` is a whole FLASHWINFO with its size filled in.
        unsafe {
            let _ = FlashWindowEx(&info);
        }
    }

    /// The top-level window this one is in (itself, for a top-level one).
    pub fn root(self) -> Hwnd {
        use windows::Win32::UI::WindowsAndMessaging::{GA_ROOT, GetAncestor};
        // SAFETY: the call takes any handle; for one that is not a window
        // it gives none, and the handle itself is kept.
        let root = unsafe { GetAncestor(self.0, GA_ROOT) };
        if root.is_invalid() { self } else { Hwnd(root) }
    }

    /// Whether the window still exists.
    pub fn exists(self) -> bool {
        // SAFETY: the call takes any value and says whether it is a
        // window.
        unsafe { IsWindow(Some(self.0)) }.as_bool()
    }

    pub(crate) fn send(self, message: u32, wparam: usize, lparam: isize) -> isize {
        // SAFETY: sending a message is sound for any handle; what the
        // parameters must point at depends on the message, and each caller
        // in this crate passes what its message documents.
        unsafe { SendMessageW(self.0, message, Some(WPARAM(wparam)), Some(LPARAM(lparam))) }.0
    }

    /// The id of a control: the one it was made with.
    pub fn id(self) -> u16 {
        u16::try_from(self.control_id()).unwrap_or(0)
    }

    /// The id of a control: the one it was made with.
    pub(crate) fn control_id(self) -> usize {
        // SAFETY: the call takes any handle and returns a number.
        unsafe { GetDlgCtrlID(self.0) }.max(0) as usize
    }

    /// The control of a dialog or window with this id. A handle on which
    /// every call fails harmlessly if there is none.
    pub fn item(self, id: u16) -> Hwnd {
        // SAFETY: the call takes any handle and id and returns a handle or
        // an error.
        Hwnd(unsafe { GetDlgItem(Some(self.0), i32::from(id)) }.unwrap_or_default())
    }

    /// The window's parent or owner.
    pub fn parent(self) -> Option<Hwnd> {
        // SAFETY: the call takes any handle.
        unsafe { GetParent(self.0) }.ok().map(Hwnd)
    }

    /// The window's text: a title, a label, or what an edit control holds.
    pub fn text(self) -> String {
        // SAFETY: the call takes any handle and returns a length.
        let length = unsafe { GetWindowTextLengthW(self.0) }.max(0) as usize;
        let mut buffer = vec![0u16; length + 1];
        // SAFETY: the buffer is as long as the slice says.
        let copied = unsafe { GetWindowTextW(self.0, &mut buffer) }.max(0) as usize;
        from_wide(&buffer[..copied.min(length)])
    }

    /// Sets the window's text.
    pub fn set_text(self, text: &str) {
        let text = wide(text);
        // SAFETY: `text` is terminated UTF-16 that outlives the call.
        unsafe {
            let _ = SetWindowTextW(self.0, pcwstr(&text));
        }
    }

    /// Sets the window's text if it is not that already, so that a label
    /// that is set every second does not flicker.
    pub fn set_text_if_changed(self, text: &str) {
        if self.text() != text {
            self.set_text(text);
        }
    }

    /// Enables or disables the window.
    pub fn set_enabled(self, enabled: bool) {
        // SAFETY: the call takes any handle.
        unsafe {
            let _ = EnableWindow(self.0, enabled);
        }
    }

    /// Whether the window is enabled.
    pub fn enabled(self) -> bool {
        // SAFETY: the call takes any handle.
        unsafe { IsWindowEnabled(self.0) }.as_bool()
    }

    /// Shows or hides the window.
    pub fn set_visible(self, visible: bool) {
        // SAFETY: the call takes any handle.
        unsafe {
            let _ = ShowWindow(self.0, if visible { SW_SHOW } else { SW_HIDE });
        }
    }

    /// Whether the window is shown.
    pub fn visible(self) -> bool {
        // SAFETY: the call takes any handle.
        unsafe { IsWindowVisible(self.0) }.as_bool()
    }

    /// Gives the window the keyboard focus.
    pub fn focus(self) {
        // SAFETY: the call takes any handle.
        unsafe {
            let _ = SetFocus(Some(self.0));
        }
    }

    /// Moves the keyboard focus from this control to the next one of its
    /// window that Tab stops at, or with `backwards` the one before: for a
    /// control that takes Tab itself and is done with it.
    pub fn focus_next(self, backwards: bool) {
        use windows::Win32::UI::WindowsAndMessaging::{GA_ROOT, GetAncestor, GetNextDlgTabItem};
        // SAFETY: the calls take any handles; with none found the focus
        // stays where it is.
        unsafe {
            let top = GetAncestor(self.0, GA_ROOT);
            if let Ok(next) = GetNextDlgTabItem(top, Some(self.0), backwards)
                && next != self.0
            {
                let _ = SetFocus(Some(next));
            }
        }
    }

    /// Brings the window to the front.
    pub fn bring_to_front(self) {
        // SAFETY: the call takes any handle.
        unsafe {
            let _ = SetForegroundWindow(self.0);
        }
    }

    /// Moves and sizes the window. For a control the rectangle is in its
    /// parent's client area; for a top-level window it is on the screen.
    pub fn set_rect(self, rect: Rect) {
        // SAFETY: the call takes any handle and plain numbers.
        unsafe {
            let _ = SetWindowPos(
                self.0,
                None,
                rect.x,
                rect.y,
                rect.width,
                rect.height,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    /// Makes a top-level window one that cannot be resized or maximised:
    /// no sizing border and no Maximize button, as a dialog has.
    pub fn set_fixed_size(self) {
        use windows::Win32::UI::WindowsAndMessaging::{
            GWL_STYLE, SWP_FRAMECHANGED, SWP_NOMOVE, SWP_NOSIZE, WS_MAXIMIZEBOX, WS_THICKFRAME,
        };
        // SAFETY: changing a window's own style; the frame is redrawn for
        // it.
        unsafe {
            let style = GetWindowLongPtrW(self.0, GWL_STYLE);
            let fixed = style & !((WS_THICKFRAME.0 | WS_MAXIMIZEBOX.0) as isize);
            SetWindowLongPtrW(self.0, GWL_STYLE, fixed);
            let _ = SetWindowPos(
                self.0,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
            );
        }
    }

    /// Sizes the window so that its client area is `width` by `height`
    /// pixels, with its menu bar, where it is.
    pub fn set_client_size(self, width: i32, height: i32) {
        let outer = self.screen_rect();
        let inner = self.client_rect();
        let w = width + (outer.width - inner.width);
        let h = height + (outer.height - inner.height);
        self.set_rect(Rect::new(outer.x, outer.y, w, h));
        // A menu bar that wraps to another line at the new width takes
        // from the client area: once more makes up for it.
        let inner = self.client_rect();
        if inner.height != height {
            let outer = self.screen_rect();
            self.set_rect(Rect::new(
                outer.x,
                outer.y,
                outer.width,
                outer.height + height - inner.height,
            ));
        }
    }

    /// The client area: its size, with the origin at zero.
    pub fn client_rect(self) -> Rect {
        let mut rect = RECT::default();
        // SAFETY: `rect` is valid for the call to fill.
        unsafe {
            let _ = GetClientRect(self.0, &mut rect);
        }
        Rect::from_rect(rect)
    }

    /// The window's rectangle on the screen.
    pub fn screen_rect(self) -> Rect {
        let mut rect = RECT::default();
        // SAFETY: `rect` is valid for the call to fill.
        unsafe {
            let _ = GetWindowRect(self.0, &mut rect);
        }
        Rect::from_rect(rect)
    }

    /// Says how tall the contents of a panel ([`Window::panel`]) are: its
    /// scroll bar lets them all be seen, and is off while they fit.
    pub fn set_scroll_height(self, height: i32) {
        use windows::Win32::UI::Controls::SetScrollInfo;
        use windows::Win32::UI::WindowsAndMessaging::{SB_VERT, SCROLLINFO, SIF_PAGE, SIF_RANGE};
        let before = self.scroll_pos();
        let info = SCROLLINFO {
            cbSize: size_of::<SCROLLINFO>() as u32,
            fMask: SIF_RANGE | SIF_PAGE,
            nMin: 0,
            nMax: (height - 1).max(0),
            nPage: self.client_rect().height.max(0) as u32,
            ..SCROLLINFO::default()
        };
        // SAFETY: `info` is a whole SCROLLINFO with its size filled in.
        unsafe { SetScrollInfo(self.0, SB_VERT, &info, true) };
        // A shorter range can move the position: the controls follow it.
        let after = self.scroll_pos();
        if after != before {
            self.scroll_children(before - after);
        }
    }

    /// Says how wide the contents of a panel made with
    /// [`Window::panel_both_ways`] are: its bar across lets them all be
    /// seen, and is off while they fit.
    pub fn set_scroll_width(self, width: i32) {
        use windows::Win32::UI::Controls::SetScrollInfo;
        use windows::Win32::UI::WindowsAndMessaging::{SB_HORZ, SCROLLINFO, SIF_PAGE, SIF_RANGE};
        let before = self.scroll_x();
        let info = SCROLLINFO {
            cbSize: size_of::<SCROLLINFO>() as u32,
            fMask: SIF_RANGE | SIF_PAGE,
            nMin: 0,
            nMax: (width - 1).max(0),
            nPage: self.client_rect().width.max(0) as u32,
            ..SCROLLINFO::default()
        };
        // SAFETY: `info` is a whole SCROLLINFO with its size filled in.
        unsafe { SetScrollInfo(self.0, SB_HORZ, &info, true) };
        let after = self.scroll_x();
        if after != before {
            self.scroll_children_by(before - after, 0);
        }
    }

    /// How far a panel is scrolled across, in pixels.
    pub fn scroll_x(self) -> i32 {
        self.scroll_info_of(windows::Win32::UI::WindowsAndMessaging::SB_HORZ)
            .nPos
    }

    /// Scrolls a panel across to `pos` pixels from the left of its
    /// contents, or as near as they go.
    pub fn scroll_x_to(self, pos: i32) {
        use windows::Win32::UI::Controls::SetScrollInfo;
        use windows::Win32::UI::WindowsAndMessaging::{SB_HORZ, SCROLLINFO, SIF_POS};
        let info = self.scroll_info_of(SB_HORZ);
        let last = (info.nMax - info.nPage as i32 + 1).max(0);
        let pos = pos.clamp(0, last);
        if pos == info.nPos {
            return;
        }
        let set = SCROLLINFO {
            cbSize: size_of::<SCROLLINFO>() as u32,
            fMask: SIF_POS,
            nPos: pos,
            ..SCROLLINFO::default()
        };
        // SAFETY: `set` is a whole SCROLLINFO with its size filled in.
        unsafe { SetScrollInfo(self.0, SB_HORZ, &set, true) };
        self.scroll_children_by(info.nPos - pos, 0);
    }

    /// How far a panel is scrolled, in pixels.
    pub fn scroll_pos(self) -> i32 {
        self.scroll_info().nPos
    }

    /// Scrolls a panel to `pos` pixels from the top of its contents, or as
    /// near as they go.
    pub fn scroll_to(self, pos: i32) {
        use windows::Win32::UI::Controls::SetScrollInfo;
        use windows::Win32::UI::WindowsAndMessaging::{SB_VERT, SCROLLINFO, SIF_POS};
        let info = self.scroll_info();
        let last = (info.nMax - info.nPage as i32 + 1).max(0);
        let pos = pos.clamp(0, last);
        if pos == info.nPos {
            return;
        }
        let set = SCROLLINFO {
            cbSize: size_of::<SCROLLINFO>() as u32,
            fMask: SIF_POS,
            nPos: pos,
            ..SCROLLINFO::default()
        };
        // SAFETY: `set` is a whole SCROLLINFO with its size filled in.
        unsafe { SetScrollInfo(self.0, SB_VERT, &set, true) };
        self.scroll_children(info.nPos - pos);
    }

    /// Scrolls a panel so that `child`, a control in it, is all in view.
    pub fn scroll_into_view(self, child: Hwnd) {
        let (panel, at) = (self.screen_rect(), child.screen_rect());
        let page = self.client_rect().height;
        // The client area's top on the screen: the frame's border is above it.
        let border = (panel.height - page) / 2;
        let top = at.y - (panel.y + border);
        let pos = self.scroll_pos();
        if top < 0 {
            self.scroll_to(pos + top);
        } else if top + at.height > page {
            self.scroll_to(pos + top + at.height - page);
        }
    }

    fn scroll_info(self) -> windows::Win32::UI::WindowsAndMessaging::SCROLLINFO {
        self.scroll_info_of(windows::Win32::UI::WindowsAndMessaging::SB_VERT)
    }

    fn scroll_info_of(
        self,
        bar: windows::Win32::UI::WindowsAndMessaging::SCROLLBAR_CONSTANTS,
    ) -> windows::Win32::UI::WindowsAndMessaging::SCROLLINFO {
        use windows::Win32::UI::WindowsAndMessaging::{GetScrollInfo, SCROLLINFO, SIF_ALL};
        let mut info = SCROLLINFO {
            cbSize: size_of::<SCROLLINFO>() as u32,
            fMask: SIF_ALL,
            ..SCROLLINFO::default()
        };
        // SAFETY: `info` is a whole SCROLLINFO with its size filled in; a
        // window with no scroll bar leaves it as it is.
        let _ = unsafe { GetScrollInfo(self.0, bar, &mut info) };
        info
    }

    /// Moves the controls in the window `dy` pixels down, and the picture
    /// with them.
    fn scroll_children(self, dy: i32) {
        self.scroll_children_by(0, dy);
    }

    /// Moves the controls in the window `dx` pixels right and `dy` down,
    /// and the picture with them.
    fn scroll_children_by(self, dx: i32, dy: i32) {
        use windows::Win32::UI::WindowsAndMessaging::{
            SW_ERASE, SW_INVALIDATE, SW_SCROLLCHILDREN, ScrollWindowEx,
        };
        // SAFETY: the call takes any handle and no rectangles.
        unsafe {
            ScrollWindowEx(
                self.0,
                dx,
                dy,
                None,
                None,
                None,
                None,
                SW_SCROLLCHILDREN | SW_INVALIDATE | SW_ERASE,
            );
        }
    }

    /// The DPI of the monitor the window is on.
    pub fn dpi(self) -> u32 {
        // SAFETY: the call takes any handle; for one that is not a window
        // it returns 0.
        match unsafe { GetDpiForWindow(self.0) } {
            0 => crate::metrics::BASE_DPI,
            dpi => dpi,
        }
    }

    /// Gives the window a font. The font must outlive the window's use of
    /// it: set another before dropping this one.
    pub fn set_font(self, font: &Font) {
        self.send(WM_SETFONT, font.handle().0 as usize, 1);
    }

    /// Gives the window and every control inside it a font.
    pub fn set_font_all(self, font: &Font) {
        unsafe extern "system" fn each(child: HWND, font: LPARAM) -> BOOL {
            // SAFETY: called by EnumChildWindows with a child window; the
            // parameter is the font handle passed below.
            unsafe {
                SendMessageW(
                    child,
                    WM_SETFONT,
                    Some(WPARAM(font.0 as usize)),
                    Some(LPARAM(1)),
                )
            };
            true.into()
        }
        self.set_font(font);
        // SAFETY: `each` matches the callback the call wants, and the
        // parameter is a plain number.
        unsafe {
            let _ = EnumChildWindows(Some(self.0), Some(each), LPARAM(font.handle().0 as isize));
        }
    }

    /// Has the window drawn again.
    pub fn redraw(self) {
        // SAFETY: the calls take any handle.
        unsafe {
            let _ = InvalidateRect(Some(self.0), None, true);
            let _ = UpdateWindow(self.0);
        }
    }

    /// Starts a timer that fires every `milliseconds`, or changes the one
    /// with this id.
    pub fn set_timer(self, id: usize, milliseconds: u32) {
        // SAFETY: the call takes any handle; with no callback the timer
        // posts WM_TIMER to the window.
        unsafe {
            SetTimer(Some(self.0), id, milliseconds, None);
        }
    }

    /// Stops a timer.
    pub fn kill_timer(self, id: usize) {
        // SAFETY: the call takes any handle and id.
        unsafe {
            let _ = KillTimer(Some(self.0), id);
        }
    }

    /// Sends the window a command, as choosing a menu item or pressing a
    /// button with that id does. It arrives after this returns.
    pub fn command(self, id: u16) {
        // SAFETY: posting a message is sound for any handle; this one
        // carries no pointers.
        unsafe {
            let _ = PostMessageW(Some(self.0), WM_COMMAND, WPARAM(usize::from(id)), LPARAM(0));
        }
    }

    /// Sends the window a command with a code, as a control with that
    /// id does when something happens in it: one of [`code`]. It arrives
    /// after this returns.
    pub fn command_code(self, id: u16, code: u16) {
        let wparam = (usize::from(code) << 16) | usize::from(id);
        // SAFETY: posting a message is sound for any handle; this one
        // carries no pointers.
        unsafe {
            let _ = PostMessageW(Some(self.0), WM_COMMAND, WPARAM(wparam), LPARAM(0));
        }
    }

    /// Asks the window to close, as the close button does.
    pub fn close(self) {
        // SAFETY: posting a message is sound for any handle.
        unsafe {
            let _ = PostMessageW(Some(self.0), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }

    /// Destroys the window.
    pub fn destroy(self) {
        // SAFETY: the call takes any handle; destroying a window of
        // another thread fails harmlessly.
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }

    /// Sets or replaces the window's menu bar. The window owns the menu
    /// from now on.
    pub fn set_menu(self, menu: Menu) {
        // SAFETY: the menu handle is valid, and ownership passes to the
        // window, which destroys the menu with itself.
        unsafe {
            let _ = SetMenu(self.0, Some(menu.into_handle()));
        }
    }

    /// The window's placement: where it is when restored, and whether it
    /// is maximised. As bytes, to be saved and given back.
    pub fn placement(self) -> Vec<u8> {
        let mut placement = WINDOWPLACEMENT {
            length: size_of::<WINDOWPLACEMENT>() as u32,
            ..WINDOWPLACEMENT::default()
        };
        // SAFETY: `placement` has its length filled in and is valid for
        // the call to fill.
        if unsafe { GetWindowPlacement(self.0, &mut placement) }.is_err() {
            return Vec::new();
        }
        // SAFETY: WINDOWPLACEMENT is plain numbers with no padding that
        // matters; its bytes are read, not interpreted.
        let bytes = unsafe {
            std::slice::from_raw_parts(
                (&raw const placement).cast::<u8>(),
                size_of::<WINDOWPLACEMENT>(),
            )
        };
        bytes.to_vec()
    }

    /// Puts the window where a saved placement says, if the bytes are a
    /// placement. Windows moves a placement that is off every monitor
    /// back onto one. Returns whether the placement was used.
    pub fn set_placement(self, bytes: &[u8]) -> bool {
        if bytes.len() != size_of::<WINDOWPLACEMENT>() {
            return false;
        }
        let mut placement = WINDOWPLACEMENT::default();
        // SAFETY: the source is exactly as long as the structure, which
        // is plain numbers: any bytes are a valid value of it.
        unsafe {
            std::ptr::copy_nonoverlapping(
                bytes.as_ptr(),
                (&raw mut placement).cast::<u8>(),
                size_of::<WINDOWPLACEMENT>(),
            );
        }
        if placement.length != size_of::<WINDOWPLACEMENT>() as u32 {
            return false;
        }
        // SAFETY: `placement` is a whole WINDOWPLACEMENT with its length
        // checked.
        unsafe { SetWindowPlacement(self.0, &placement) }.is_ok()
    }

    /// Puts the program's icon, at the size of a large icon, in an icon
    /// control: one made with [`crate::DialogTemplate::icon`]. A program
    /// with no icon in its resources shows none.
    pub fn show_program_icon(self) {
        /// STM_SETICON: gives a static control of the icon style its icon.
        const STM_SETICON: u32 = 0x0170;
        if let Some(icon) = program_icon(false) {
            // The icon is shared with the window class and is not the
            // control's to destroy.
            self.send(STM_SETICON, icon.0 as usize, 0);
        }
    }

    /// Puts the system's error icon (a red cross), at the size of a large
    /// icon, in an icon control made with [`crate::DialogTemplate::icon`].
    pub fn show_error_icon(self) {
        use windows::Win32::UI::WindowsAndMessaging::{IDI_ERROR, LoadIconW};
        /// STM_SETICON: gives a static control of the icon style its icon.
        const STM_SETICON: u32 = 0x0170;
        // SAFETY: a stock icon is loaded with no module.
        if let Ok(icon) = unsafe { LoadIconW(None, IDI_ERROR) } {
            // A stock icon is shared and never destroyed.
            self.send(STM_SETICON, icon.0 as usize, 0);
        }
    }

    /// The name of the window's class.
    pub fn class_name(self) -> String {
        let mut buffer = [0u16; 128];
        // SAFETY: the buffer is as long as the slice says.
        let length = unsafe { GetClassNameW(self.0, &mut buffer) }.max(0) as usize;
        from_wide(&buffer[..length.min(buffer.len())])
    }
}

/// The window or control of this thread that has the keyboard focus.
pub fn focused() -> Option<Hwnd> {
    // SAFETY: the call takes nothing and returns a handle or null.
    let window = unsafe { GetFocus() };
    (!window.is_invalid()).then_some(Hwnd(window))
}

/// How a top-level window is made.
pub struct WindowOptions<'a> {
    /// The title.
    pub title: &'a str,
    /// The size of the window's client area (inside its frame and under
    /// its menu bar) in pixels, or `None` for the size Windows picks.
    pub size: Option<(i32, i32)>,
    /// The menu bar.
    pub menu: Option<Menu>,
    /// The window this one belongs to: it stays above it and is closed
    /// with it.
    pub owner: Option<Hwnd>,
    /// Whether the window takes part in dialog navigation: Tab, the arrow
    /// keys, mnemonics, Enter and Escape.
    pub dialog_keys: bool,
}

/// A top-level window.
pub struct Window;

/// The message a [`crate::UiSender`] posts to wake its window.
pub(crate) fn wake_message() -> u32 {
    static MESSAGE: OnceLock<u32> = OnceLock::new();
    // SAFETY: the name is a terminated wide literal. Registering the same
    // name twice gives the same number.
    *MESSAGE.get_or_init(|| unsafe { RegisterWindowMessageW(w!("QuartzSystems.QSAccess.Wake")) })
}

thread_local! {
    /// The windows of this thread that take dialog navigation, for the
    /// message loop.
    static DIALOG_WINDOWS: RefCell<Vec<HWND>> = const { RefCell::new(Vec::new()) };
    /// The panels of this thread in the window colour
    /// ([`Window::white_panel`]).
    static WHITE_PANELS: RefCell<Vec<HWND>> = const { RefCell::new(Vec::new()) };
}

/// Whether a window is a panel in the window colour.
fn is_white_panel(window: HWND) -> bool {
    WHITE_PANELS.with(|panels| panels.borrow().contains(&window))
}

/// Adds a window to the ones the message loop offers keys to for dialog
/// navigation.
pub(crate) fn add_dialog_window(window: HWND) {
    DIALOG_WINDOWS.with(|windows| windows.borrow_mut().push(window));
}

fn remove_dialog_window(window: HWND) {
    DIALOG_WINDOWS.with(|windows| windows.borrow_mut().retain(|w| *w != window));
    WHITE_PANELS.with(|panels| panels.borrow_mut().retain(|w| *w != window));
    crate::app::remove_accelerators(window);
}

/// The windows of this thread that take dialog navigation.
pub(crate) fn dialog_windows() -> Vec<HWND> {
    DIALOG_WINDOWS.with(|windows| windows.borrow().clone())
}

/// The program's icon at the size Windows wants for `small` or large
/// icons, from the resource file, if the program has one.
fn program_icon(small: bool) -> Option<HICON> {
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXICON, SM_CXSMICON};
    // SAFETY: the calls take an index and return a number.
    let size = unsafe { GetSystemMetrics(if small { SM_CXSMICON } else { SM_CXICON }) };
    program_icon_sized(size)
}

/// The program's icon at `size` pixels square, from the resource file, if
/// the program has one. Shared: not to be destroyed.
pub(crate) fn program_icon_sized(size: i32) -> Option<HICON> {
    // SAFETY: the name is an integer resource id, which this form of
    // pointer is how Win32 spells; the handle is shared and not to be
    // destroyed.
    let icon = unsafe {
        LoadImageW(
            Some(instance()),
            PCWSTR(ICON_RESOURCE as *const u16),
            IMAGE_ICON,
            size,
            size,
            LR_SHARED
                | if size == 0 {
                    LR_DEFAULTSIZE
                } else {
                    Default::default()
                },
        )
    };
    icon.ok().map(|handle| HICON(handle.0))
}

/// Registers the window class, once.
fn register_class() {
    static REGISTERED: OnceLock<u16> = OnceLock::new();
    REGISTERED.get_or_init(|| {
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            // Double clicks are wanted by the controls inside, not by the
            // window, but a class without the style swallows them.
            style: CS_DBLCLKS,
            lpfnWndProc: Some(window_proc),
            hInstance: instance(),
            hIcon: program_icon(false).unwrap_or_default(),
            hIconSm: program_icon(true).unwrap_or_default(),
            // SAFETY: loading a stock cursor takes no instance.
            hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
            // The face colour, as a dialog has: the window is a surface
            // for controls. A system colour index plus one is how a class
            // names a system colour as its background.
            hbrBackground: HBRUSH((COLOR_BTNFACE.0 + 1) as usize as *mut _),
            lpszClassName: CLASS_NAME,
            ..WNDCLASSEXW::default()
        };
        // SAFETY: `class` is a whole WNDCLASSEXW whose strings are
        // literals and whose procedure lives for the whole program.
        unsafe { RegisterClassExW(&class) }
    });
}

impl Window {
    /// Makes a top-level window, not yet shown. Its events go to
    /// `handler`, starting with [`Event::Create`] before this returns.
    pub fn create(options: WindowOptions<'_>, handler: Rc<dyn Handler>) -> Option<Hwnd> {
        register_class();
        let title = wide(options.title);
        let (width, height) = options.size.unwrap_or((CW_USEDEFAULT, CW_USEDEFAULT));
        // The window procedure takes this over at WM_NCCREATE and frees it
        // at WM_NCDESTROY.
        let state = Box::into_raw(Box::new(handler));
        // SAFETY: the class is registered, the strings are terminated and
        // outlive the call, and `state` is a valid pointer that the window
        // procedure takes ownership of.
        let created = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                CLASS_NAME,
                pcwstr(&title),
                // Not WS_CLIPCHILDREN: a group box does not paint its own
                // inside and counts on its parent having painted there,
                // as the parent of a dialog's group boxes does.
                WS_OVERLAPPEDWINDOW,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                width,
                height,
                options.owner.map(|owner| owner.0),
                options.menu.map(Menu::into_handle),
                Some(instance()),
                Some(state.cast()),
            )
        };
        match created {
            Ok(window) => {
                if options.dialog_keys {
                    add_dialog_window(window);
                }
                // The size asked for is the client area's, as a window
                // drawn by any toolkit is given its size: the frame and
                // the menu bar go around it.
                if let Some((width, height)) = options.size {
                    Hwnd(window).set_client_size(width, height);
                }
                Some(Hwnd(window))
            }
            Err(_) => {
                // If the window got as far as WM_NCCREATE it has freed the
                // state at WM_NCDESTROY; if it did not, nothing has, and
                // which it was cannot be told from here. Leaking one
                // pointer when a window cannot be made is the safe side.
                None
            }
        }
    }

    /// Makes a panel: a child window of `parent` that holds controls, made
    /// as their parent, and scrolls them when they are taller than it is
    /// ([`Hwnd::set_scroll_height`]). The wheel scrolls it, and so does
    /// moving the focus to a field out of view. Tab goes through the
    /// controls in it as through the window's own. Its events, and those of
    /// the controls in it, go to `handler`, starting with [`Event::Create`].
    pub fn panel(parent: Hwnd, id: u16, handler: Rc<dyn Handler>) -> Option<Hwnd> {
        use windows::Win32::UI::WindowsAndMessaging::{
            WS_EX_CLIENTEDGE, WS_EX_CONTROLPARENT, WS_VSCROLL,
        };
        register_class();
        // The window procedure takes this over at WM_NCCREATE and frees it
        // at WM_NCDESTROY.
        let state = Box::into_raw(Box::new(handler));
        // SAFETY: as in `create`; for a child window the menu parameter is
        // its id.
        let created = unsafe {
            CreateWindowExW(
                WS_EX_CONTROLPARENT | WS_EX_CLIENTEDGE,
                CLASS_NAME,
                PCWSTR::null(),
                WS_CHILD | WS_VISIBLE | WS_VSCROLL,
                0,
                0,
                0,
                0,
                Some(parent.0),
                Some(HMENU(usize::from(id) as *mut _)),
                Some(instance()),
                Some(state.cast()),
            )
        };
        created.ok().map(Hwnd)
    }

    /// A panel ([`Window::panel`]) that scrolls across too, for contents
    /// wider than it is ([`Hwnd::set_scroll_width`]).
    pub fn panel_both_ways(parent: Hwnd, id: u16, handler: Rc<dyn Handler>) -> Option<Hwnd> {
        use windows::Win32::UI::WindowsAndMessaging::WS_HSCROLL;
        let panel = Window::panel(parent, id, handler)?;
        // SAFETY: changing a window's own style; the frame is redrawn with
        // the bar below.
        unsafe {
            use windows::Win32::UI::WindowsAndMessaging::{
                GWL_STYLE, SWP_FRAMECHANGED, SWP_NOMOVE, SWP_NOSIZE,
            };
            let style = GetWindowLongPtrW(panel.0, GWL_STYLE);
            SetWindowLongPtrW(panel.0, GWL_STYLE, style | WS_HSCROLL.0 as isize);
            let _ = SetWindowPos(
                panel.0,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
            );
        }
        Some(panel)
    }

    /// A panel ([`Window::panel`]) in the window colour with a thin border,
    /// as a list is: for rows of fields that read as one form. Its static
    /// text, check boxes and radio buttons are on the window colour too.
    pub fn white_panel(parent: Hwnd, id: u16, handler: Rc<dyn Handler>) -> Option<Hwnd> {
        use windows::Win32::UI::WindowsAndMessaging::{
            GWL_EXSTYLE, GWL_STYLE, SWP_FRAMECHANGED, SWP_NOMOVE, SWP_NOSIZE, WS_BORDER,
            WS_EX_CLIENTEDGE,
        };
        let panel = Window::panel(parent, id, handler)?;
        WHITE_PANELS.with(|panels| panels.borrow_mut().push(panel.0));
        // SAFETY: changing a window's own styles; the frame is redrawn with
        // the thin border in place of the sunken one.
        unsafe {
            let ex = GetWindowLongPtrW(panel.0, GWL_EXSTYLE);
            SetWindowLongPtrW(panel.0, GWL_EXSTYLE, ex & !(WS_EX_CLIENTEDGE.0 as isize));
            let style = GetWindowLongPtrW(panel.0, GWL_STYLE);
            SetWindowLongPtrW(panel.0, GWL_STYLE, style | WS_BORDER.0 as isize);
            let _ = SetWindowPos(
                panel.0,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
            );
        }
        Some(panel)
    }

    /// Makes a control: a child window of a system class.
    pub(crate) fn control(
        parent: Hwnd,
        class: PCWSTR,
        text: &str,
        style: u32,
        ex_style: u32,
        id: u16,
    ) -> Hwnd {
        let text = wide(text);
        // SAFETY: the class is a terminated wide string of a class the
        // system or the common controls registered, the text is terminated
        // and outlives the call, and for a child window the menu parameter
        // is its id.
        let created = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(ex_style),
                class,
                pcwstr(&text),
                WINDOW_STYLE(style) | WS_CHILD | WS_VISIBLE,
                0,
                0,
                0,
                0,
                Some(parent.0),
                Some(HMENU(usize::from(id) as *mut _)),
                Some(instance()),
                None,
            )
        };
        Hwnd(created.unwrap_or_default())
    }
}

/// The handler of a window, from where the window keeps it.
///
/// # Safety
///
/// `index` must be where this crate put a `Box<Rc<dyn Handler>>` for the
/// window, or hold zero.
unsafe fn handler_of(window: HWND, index: WINDOW_LONG_PTR_INDEX) -> Option<Rc<dyn Handler>> {
    // SAFETY: reading a window's own data is sound for any handle.
    let pointer = unsafe { GetWindowLongPtrW(window, index) } as *const Rc<dyn Handler>;
    if pointer.is_null() {
        return None;
    }
    // SAFETY: by the contract of this function the pointer is a live
    // `Rc<dyn Handler>`. It is cloned, so that the handler outlives the
    // call even if the window is destroyed during it.
    Some(unsafe { (*pointer).clone() })
}

/// Frees the handler a window keeps.
///
/// # Safety
///
/// As [`handler_of`], and the window must not use the handler again.
unsafe fn free_handler(window: HWND, index: WINDOW_LONG_PTR_INDEX) {
    // SAFETY: as in `handler_of`; the slot is cleared first, so that
    // nothing can read the pointer after it is freed.
    unsafe {
        let pointer = SetWindowLongPtrW(window, index, 0) as *mut Rc<dyn Handler>;
        if !pointer.is_null() {
            drop(Box::from_raw(pointer));
        }
    }
}

/// The window procedure of [`Window`].
unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_NCCREATE {
        // SAFETY: for this message `lparam` points at the CREATESTRUCTW of
        // the CreateWindowExW call, whose parameter is the boxed handler.
        unsafe {
            let create = lparam.0 as *const CREATESTRUCTW;
            SetWindowLongPtrW(window, GWLP_USERDATA, (*create).lpCreateParams as isize);
        }
    }
    if message == WM_NCDESTROY {
        remove_dialog_window(window);
        // SAFETY: this is the last message a window gets.
        unsafe { free_handler(window, GWLP_USERDATA) };
    }
    if let Some(result) = scroll_panel(window, message, wparam, lparam) {
        return LRESULT(result);
    }
    if message == windows::Win32::UI::WindowsAndMessaging::WM_ERASEBKGND && is_white_panel(window) {
        let mut area = RECT::default();
        // SAFETY: for this message `wparam` is the device context to fill,
        // valid while the message is answered; the brush is the system's.
        unsafe {
            let _ = GetClientRect(window, &mut area);
            windows::Win32::Graphics::Gdi::FillRect(
                HDC(wparam.0 as *mut _),
                &area,
                GetSysColorBrush(COLOR_WINDOW),
            );
        }
        return LRESULT(1);
    }
    // SAFETY: GWLP_USERDATA is where WM_NCCREATE put the handler.
    let handled = match unsafe { handler_of(window, GWLP_USERDATA) } {
        Some(handler) => dispatch(&*handler, window, message, wparam, lparam, false),
        None => None,
    };
    match handled {
        Some(result) => LRESULT(result),
        // SAFETY: the parameters are the ones this procedure was given.
        None => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}

/// What a panel ([`Window::panel`]) does of itself: scrolls for its scroll
/// bar and the wheel, and brings a field into view as it takes the focus.
/// `Some` with the result for a message it took; the rest go on to the
/// handler.
fn scroll_panel(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<isize> {
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_STYLE, SB_BOTTOM, SB_LINEDOWN, SB_LINEUP, SB_PAGEDOWN, SB_PAGEUP, SB_THUMBTRACK,
        SB_TOP, WM_COMMAND, WM_MOUSEWHEEL, WM_VSCROLL, WS_CHILD, WS_VSCROLL,
    };
    /// EN_SETFOCUS and CBN_SETFOCUS: a field or a combo took the focus.
    const EDIT_FOCUS: u16 = 0x0100;
    const COMBO_FOCUS: u16 = 3;
    if message == windows::Win32::UI::WindowsAndMessaging::WM_HSCROLL && lparam.0 == 0 {
        use windows::Win32::UI::WindowsAndMessaging::{
            SB_LINELEFT, SB_LINERIGHT, SB_PAGELEFT, SB_PAGERIGHT, SB_THUMBTRACK,
        };
        let panel = Hwnd(window);
        let line = crate::metrics::scale(20, panel.dpi());
        let page = panel.client_rect().width;
        let pos = panel.scroll_x();
        let request = i32::from(loword(wparam.0));
        let to = match request {
            r if r == SB_LINELEFT.0 => pos - line,
            r if r == SB_LINERIGHT.0 => pos + line,
            r if r == SB_PAGELEFT.0 => pos - page,
            r if r == SB_PAGERIGHT.0 => pos + page,
            r if r == SB_THUMBTRACK.0 => {
                panel
                    .scroll_info_of(windows::Win32::UI::WindowsAndMessaging::SB_HORZ)
                    .nTrackPos
            }
            _ => pos,
        };
        panel.scroll_x_to(to);
        return Some(0);
    }
    if !matches!(message, WM_VSCROLL | WM_MOUSEWHEEL | WM_COMMAND) {
        return None;
    }
    // SAFETY: reading a window's own style is sound for any handle.
    let style = unsafe { GetWindowLongPtrW(window, GWL_STYLE) } as u32;
    if style & (WS_CHILD.0 | WS_VSCROLL.0) != WS_CHILD.0 | WS_VSCROLL.0 {
        return None;
    }
    let panel = Hwnd(window);
    let line = crate::metrics::scale(20, panel.dpi());
    let page = panel.client_rect().height;
    let pos = panel.scroll_pos();
    match message {
        WM_VSCROLL if lparam.0 == 0 => {
            let request = i32::from(loword(wparam.0));
            let to = match request {
                r if r == SB_LINEUP.0 => pos - line,
                r if r == SB_LINEDOWN.0 => pos + line,
                r if r == SB_PAGEUP.0 => pos - page,
                r if r == SB_PAGEDOWN.0 => pos + page,
                r if r == SB_TOP.0 => 0,
                r if r == SB_BOTTOM.0 => i32::MAX,
                r if r == SB_THUMBTRACK.0 => panel.scroll_info().nTrackPos,
                _ => pos,
            };
            panel.scroll_to(to);
            Some(0)
        }
        WM_MOUSEWHEEL => {
            let delta = i32::from(hiword(wparam.0) as i16);
            panel.scroll_to(pos - delta * 3 * line / 120);
            Some(0)
        }
        WM_COMMAND => {
            let code = hiword(wparam.0);
            if (code == EDIT_FOCUS || code == COMBO_FOCUS) && lparam.0 != 0 {
                panel.scroll_into_view(Hwnd(HWND(lparam.0 as *mut _)));
            }
            // The handler hears of it too.
            None
        }
        _ => None,
    }
}

/// A brush of the colour of a tab's page as the theme draws it: made once
/// and kept. Without a theme, the window colour's.
fn page_brush() -> HBRUSH {
    use windows::Win32::Graphics::Gdi::{
        COLOR_WINDOW, CreateCompatibleBitmap, CreateCompatibleDC, CreateSolidBrush, DeleteDC,
        DeleteObject, GetDC, GetPixel, ReleaseDC,
    };
    use windows::Win32::UI::Controls::{CloseThemeData, DrawThemeBackground, OpenThemeData};
    thread_local! {
        static PAGE: std::cell::Cell<Option<isize>> = const { std::cell::Cell::new(None) };
    }
    if let Some(b) = PAGE.with(std::cell::Cell::get) {
        return HBRUSH(b as *mut _);
    }
    /// TABP_PANE: the page part of a tab control.
    const PANE: i32 = 9;
    // SAFETY: the contexts, bitmap and theme are made, used and released
    // here; the brush made is kept for the program's life.
    let brush = unsafe {
        let theme = OpenThemeData(None, w!("TAB"));
        if theme.is_invalid() {
            GetSysColorBrush(COLOR_WINDOW)
        } else {
            let screen = GetDC(None);
            let memory = CreateCompatibleDC(Some(screen));
            let bitmap = CreateCompatibleBitmap(screen, 16, 16);
            let before = SelectObject(memory, bitmap.into());
            let area = RECT {
                left: 0,
                top: 0,
                right: 16,
                bottom: 16,
            };
            let _ = DrawThemeBackground(theme, memory, PANE, 0, &area, None);
            let colour = GetPixel(memory, 8, 8);
            SelectObject(memory, before);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(memory);
            ReleaseDC(None, screen);
            let _ = CloseThemeData(theme);
            CreateSolidBrush(colour)
        }
    };
    PAGE.with(|p| p.set(Some(brush.0 as isize)));
    brush
}

/// The bold message font at `dpi`, for the bold rows of list views: made
/// once for each DPI and kept.
/// A list view's selected row in the selection colour whether or not the
/// list has the focus, as the program's lists showed it before they were
/// the common controls (the control greys it without the focus): the row
/// is drawn as not selected, in the selection's colours.
fn selected_in_highlight(draw: &mut NMLVCUSTOMDRAW, list: Hwnd) {
    let row = draw.nmcd.dwItemSpec;
    let selected = list.send(LVM_GETITEMSTATE, row, LVIS_SELECTED.0 as isize) != 0;
    if selected {
        draw.nmcd.uItemState.0 &= !CDIS_SELECTED.0;
        draw.clrText = crate::metrics::highlight_text().colorref();
        draw.clrTextBk = crate::metrics::highlight().colorref();
    } else {
        draw.clrTextBk = COLORREF(CLR_DEFAULT as u32);
    }
}

fn bold_font(dpi: u32) -> HFONT {
    thread_local! {
        static BOLD: RefCell<Vec<(u32, Font)>> = const { RefCell::new(Vec::new()) };
    }
    BOLD.with(|b| {
        let mut b = b.borrow_mut();
        if let Some((_, f)) = b.iter().find(|(d, _)| *d == dpi) {
            return f.handle();
        }
        let f = Font::bold(dpi);
        let h = f.handle();
        b.push((dpi, f));
        h
    })
}

/// The dialog procedure of the dialogs this crate shows. The parameter a
/// dialog is created with is its boxed handler.
pub(crate) unsafe extern "system" fn dialog_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> isize {
    // SAFETY: the parameters are the ones the dialog manager gave.
    unsafe { dialog_message(window, message, wparam, lparam, false) }
}

/// The dialog procedure of the pages of a property sheet. The parameter a
/// page is created with is its `PROPSHEETPAGEW`, whose own parameter is
/// the handler, which the sheet owns.
pub(crate) unsafe extern "system" fn page_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> isize {
    // SAFETY: the parameters are the ones the dialog manager gave.
    unsafe { dialog_message(window, message, wparam, lparam, true) }
}

/// One message of a dialog or a page.
///
/// # Safety
///
/// The parameters must be those of a call of a dialog procedure, for a
/// dialog created with [`dialog_proc`] or a page created with
/// [`page_proc`], as `page` says.
unsafe fn dialog_message(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    page: bool,
) -> isize {
    if message == WM_INITDIALOG {
        let state = if page {
            // SAFETY: for a page the parameter of this message points at
            // the PROPSHEETPAGEW the page was described with.
            unsafe { (*(lparam.0 as *const PROPSHEETPAGEW)).lParam.0 }
        } else {
            lparam.0
        };
        // SAFETY: storing a number in the dialog's own data.
        unsafe { SetWindowLongPtrW(window, DWLP_USER, state) };
    }
    if message == WM_NCDESTROY {
        remove_dialog_window(window);
        if page {
            // The sheet owns the handler of a page, because a page that
            // is never looked at is never created or destroyed. The page
            // only forgets it.
            // SAFETY: storing a number in the dialog's own data.
            unsafe { SetWindowLongPtrW(window, DWLP_USER, 0) };
        } else {
            // SAFETY: this is the last message a dialog gets.
            unsafe { free_handler(window, DWLP_USER) };
        }
        return 0;
    }
    // SAFETY: DWLP_USER is where WM_INITDIALOG put the handler.
    let Some(handler) = (unsafe { handler_of(window, DWLP_USER) }) else {
        return 0;
    };
    if message == WM_INITDIALOG {
        // The dialog's text boxes of several lines show their scroll bars
        // only when they need them, as the ones made in code do.
        unsafe extern "system" fn each(child: HWND, _: LPARAM) -> windows::core::BOOL {
            /// ES_MULTILINE.
            const MULTILINE: isize = 0x0004;
            // SAFETY: reading a window's style takes any handle.
            let style = unsafe {
                GetWindowLongPtrW(child, windows::Win32::UI::WindowsAndMessaging::GWL_STYLE)
            };
            if style & MULTILINE != 0
                && style & windows::Win32::UI::WindowsAndMessaging::WS_VSCROLL.0 as isize != 0
                && Hwnd(child).class_name().eq_ignore_ascii_case("Edit")
            {
                crate::controls::scroll_bar_when_needed(Hwnd(child));
            }
            true.into()
        }
        // SAFETY: `each` matches the callback the call wants.
        unsafe {
            let _ = EnumChildWindows(Some(window), Some(each), LPARAM(0));
        }
    }
    let result = dispatch(&*handler, window, message, wparam, lparam, true);
    if message == WM_INITDIALOG {
        if !page {
            Hwnd(window).centre_on_owner();
        }
        // The result says whether the dialog manager sets the focus: it
        // does unless the handler set it itself.
        return result.unwrap_or(1);
    }
    match result {
        // The colour messages are the exception: the brush is the
        // procedure's own result.
        Some(brush) if message == WM_CTLCOLORSTATIC => brush,
        // A dialog procedure says whether it handled the message; the
        // result of the message itself goes in the dialog's data.
        Some(result) => {
            // SAFETY: storing a number in the dialog's own data.
            unsafe { SetWindowLongPtrW(window, DWLP_MSGRESULT, result) };
            1
        }
        None => {
            // OK and Cancel that the handler left alone end the dialog.
            // In a page they belong to the sheet.
            let button = loword(wparam.0);
            let pressed = message == WM_COMMAND && hiword(wparam.0) == code::CLICKED;
            if pressed && !page && (button == id::OK || button == id::CANCEL) {
                Hwnd(window).end_dialog(button);
                return 1;
            }
            0
        }
    }
}

/// Whether a window is one the message loop offers keys to for dialog
/// navigation: the main window or a modeless dialog, and not a modal one.
pub(crate) fn is_dialog_window(window: HWND) -> bool {
    DIALOG_WINDOWS.with(|windows| windows.borrow().contains(&window))
}

/// Turns a message into an event, gives it to the handler, and turns the
/// reply into the message's result. `None` means the default handling.
fn dispatch(
    handler: &dyn Handler,
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    dialog: bool,
) -> Option<isize> {
    let hwnd = Hwnd(window);
    let result = |reply: Reply, handled: isize| match reply {
        Reply::Default => None,
        Reply::Handled => Some(handled),
        Reply::Value(value) => Some(value),
    };
    match message {
        WM_CREATE => result(handler.event(hwnd, Event::Create), 0),
        WM_INITDIALOG => {
            // Handled means the handler set the focus itself.
            match handler.event(hwnd, Event::InitDialog) {
                Reply::Handled => Some(0),
                _ => Some(1),
            }
        }
        WM_CLOSE => result(handler.event(hwnd, Event::Close), 0),
        WM_DESTROY => result(handler.event(hwnd, Event::Destroy), 0),
        WM_SIZE => {
            let event = Event::Size {
                width: i32::from(loword(lparam.0 as usize)),
                height: i32::from(hiword(lparam.0 as usize)),
                minimized: wparam.0 as u32 == SIZE_MINIMIZED,
            };
            result(handler.event(hwnd, event), 0)
        }
        WM_DPICHANGED if !dialog => {
            // SAFETY: for this message `lparam` points at the rectangle
            // Windows suggests for the window at its new DPI.
            let suggested = unsafe { *(lparam.0 as *const RECT) };
            hwnd.set_rect(Rect::from_rect(suggested));
            let dpi = u32::from(loword(wparam.0));
            result(handler.event(hwnd, Event::DpiChanged { dpi }), 0)
        }
        WM_COMMAND => {
            let event = Event::Command {
                id: loword(wparam.0),
                code: hiword(wparam.0),
            };
            result(handler.event(hwnd, event), 0)
        }
        WM_TIMER => result(handler.event(hwnd, Event::Timer { id: wparam.0 }), 0),
        windows::Win32::UI::WindowsAndMessaging::WM_SETFOCUS if !dialog => {
            result(handler.event(hwnd, Event::Focus), 0)
        }
        WM_DRAWITEM => {
            // SAFETY: for this message `lparam` points at the
            // DRAWITEMSTRUCT of the control to be painted, valid until
            // the message is answered.
            let item = unsafe { &*(lparam.0 as *const DRAWITEMSTRUCT) };
            // A status bar's part in a colour of its own draws itself.
            if crate::statusbar::draw_part(item) {
                return Some(1);
            }
            let mut canvas = Canvas::of(item)?;
            let event = Event::Draw {
                id: item.CtlID as u16,
                canvas: &mut canvas,
            };
            // The canvas is copied to the screen as it goes.
            result(handler.event(hwnd, event), 1)
        }
        WM_MENUSELECT => {
            let flags = u32::from(hiword(wparam.0));
            let highlight = if flags == 0xFFFF && lparam.0 == 0 {
                MenuHighlight::Closed
            } else if flags & MF_POPUP.0 != 0 {
                MenuHighlight::Other
            } else {
                match loword(wparam.0) {
                    0 => MenuHighlight::Other,
                    id => MenuHighlight::Item(id),
                }
            };
            result(handler.event(hwnd, Event::MenuSelect(highlight)), 0)
        }
        WM_HELP => result(handler.event(hwnd, Event::Help), 1),
        WM_CTLCOLORSTATIC => {
            let control = HWND(lparam.0 as *mut _);
            // SAFETY: the call takes any handle; a static control of this
            // window has its id.
            let id = unsafe { GetDlgCtrlID(control) } as u16;
            let mut colour = None;
            handler.event(
                hwnd,
                Event::StaticColour {
                    id,
                    colour: &mut colour,
                },
            );
            // A read-only edit control of several lines (a message, a
            // certificate, a summary) is white, as one that can be typed in
            // is, rather than the face colour: its text is a document to
            // read and copy. A read-only field of one line keeps the face
            // colour, which says it is a value that cannot be changed. One
            // of several lines that is turned off is white too, its text
            // grey, as the program's were before the common controls.
            /// ES_MULTILINE.
            const MULTILINE: isize = 0x0004;
            // SAFETY: reading a window's style takes any handle.
            let multiline = unsafe {
                windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                    control,
                    windows::Win32::UI::WindowsAndMessaging::GWL_STYLE,
                )
            } & MULTILINE
                != 0;
            if multiline && Hwnd(control).class_name().eq_ignore_ascii_case("Edit") {
                let dc = HDC(wparam.0 as *mut _);
                // SAFETY: as below; the brush is the system's own.
                unsafe {
                    SetBkColor(dc, crate::metrics::window_background().colorref());
                    if !Hwnd(control).enabled() {
                        SetTextColor(dc, crate::metrics::gray_text().colorref());
                    } else if let Some(c) = colour {
                        SetTextColor(dc, crate::metrics::chosen(c).colorref());
                    }
                    return Some(GetSysColorBrush(COLOR_WINDOW).0 as isize);
                }
            }
            // Only a static control or a button (a radio button or check
            // box) takes the page's colour: a combo box keeps its own.
            let mut on_window = false;
            let static_or_button =
                matches!(Hwnd(control).class_name().as_str(), "Static" | "Button");
            if static_or_button && is_white_panel(window) {
                let dc = HDC(wparam.0 as *mut _);
                // SAFETY: as below; the brush is the system's own.
                unsafe {
                    if let Some(c) = colour {
                        SetTextColor(dc, crate::metrics::chosen(c).colorref());
                    }
                    SetBkMode(dc, TRANSPARENT);
                    return Some(GetSysColorBrush(COLOR_WINDOW).0 as isize);
                }
            }
            if static_or_button {
                handler.event(
                    hwnd,
                    Event::StaticBackground {
                        control: Hwnd(control),
                        window: &mut on_window,
                    },
                );
            }
            if colour.is_none() && !on_window {
                return None;
            }
            let dc = HDC(wparam.0 as *mut _);
            // SAFETY: for this message `wparam` is the control's device
            // context, valid while the message is answered. The brushes
            // are the system's own, which are never freed.
            unsafe {
                if let Some(c) = colour {
                    SetTextColor(dc, crate::metrics::chosen(c).colorref());
                }
                SetBkMode(dc, TRANSPARENT);
                if on_window {
                    Some(page_brush().0 as isize)
                } else {
                    Some(GetSysColorBrush(COLOR_BTNFACE).0 as isize)
                }
            }
        }
        windows::Win32::UI::WindowsAndMessaging::WM_DROPFILES => {
            use windows::Win32::UI::Shell::{DragFinish, DragQueryFileW, HDROP};
            let drop = HDROP(wparam.0 as *mut _);
            // SAFETY: for this message `wparam` is the drop's handle, valid
            // until DragFinish, which is called once, here; the buffers are
            // valid for the calls to fill.
            let paths: Vec<std::path::PathBuf> = unsafe {
                let n = DragQueryFileW(drop, u32::MAX, None);
                let paths = (0..n)
                    .map(|i| {
                        let len = DragQueryFileW(drop, i, None) as usize;
                        let mut buffer = vec![0u16; len + 1];
                        DragQueryFileW(drop, i, Some(&mut buffer));
                        std::path::PathBuf::from(String::from_utf16_lossy(&buffer[..len]))
                    })
                    .collect();
                DragFinish(drop);
                paths
            };
            result(
                handler.event(hwnd, Event::FilesDropped { paths: &paths }),
                0,
            )
        }
        WM_CONTEXTMENU => {
            let (x, y) = (
                loword(lparam.0 as usize) as i16,
                hiword(lparam.0 as usize) as i16,
            );
            let event = Event::ContextMenu {
                source: Hwnd(HWND(wparam.0 as *mut _)),
                // Minus one for both means the keyboard asked.
                position: (x != -1 || y != -1).then_some((i32::from(x), i32::from(y))),
            };
            result(handler.event(hwnd, event), 0)
        }
        WM_GETMINMAXINFO if !dialog => {
            let mut minimum = (0, 0);
            let reply = handler.event(hwnd, Event::MinSize(&mut minimum));
            if reply == Reply::Default {
                return None;
            }
            // SAFETY: for this message `lparam` points at a MINMAXINFO
            // for the handler to change.
            unsafe {
                let info = lparam.0 as *mut MINMAXINFO;
                (*info).ptMinTrackSize = POINT {
                    x: minimum.0,
                    y: minimum.1,
                };
            }
            Some(0)
        }
        WM_SETTINGCHANGE | WM_THEMECHANGED | WM_SYSCOLORCHANGE => {
            handler.event(hwnd, Event::SettingsChanged);
            // Always passed on: the controls want to hear of it too.
            None
        }
        WM_NOTIFY => notify(handler, hwnd, lparam),
        other if other == wake_message() => result(handler.event(hwnd, Event::Wake), 0),
        _ => None,
    }
}

/// Turns a notification from a control into an event.
fn notify(handler: &dyn Handler, hwnd: Hwnd, lparam: LPARAM) -> Option<isize> {
    // SAFETY: for WM_NOTIFY `lparam` points at a structure that starts
    // with an NMHDR, valid for the length of the message. Each arm below
    // reads it as the larger structure its code documents.
    let header = unsafe { &*(lparam.0 as *const NMHDR) };
    let id = header.idFrom as u16;
    let reply = |reply: Reply, handled: isize| match reply {
        Reply::Default => None,
        Reply::Handled => Some(handled),
        Reply::Value(value) => Some(value),
    };
    match header.code {
        // A link was followed: by the mouse, or by Enter or Space.
        NM_CLICK | NM_RETURN if crate::controls::is_link(Hwnd(header.hwndFrom)) => {
            let event = Event::Command {
                id,
                code: code::CLICKED,
            };
            reply(handler.event(hwnd, event), 0)
        }
        NM_CLICK if Hwnd(header.hwndFrom).class_name() == "SysListView32" => {
            // SAFETY: from a list view the structure is an NMITEMACTIVATE.
            let info = unsafe { &*(lparam.0 as *const NMITEMACTIVATE) };
            let event = Event::ListClick {
                id,
                row: usize::try_from(info.iItem).ok(),
                column: info.iSubItem.max(0) as usize,
            };
            reply(handler.event(hwnd, event), 0)
        }
        NM_CLICK if crate::controls::is_status_bar(Hwnd(header.hwndFrom)) => {
            // SAFETY: a status bar's click comes with an NMMOUSE.
            let info = unsafe { &*(lparam.0 as *const NMMOUSE) };
            let event = Event::StatusClick {
                id,
                part: info.dwItemSpec,
            };
            reply(handler.event(hwnd, event), 0)
        }
        LVN_GETDISPINFOW => {
            // SAFETY: the code says the structure is an NMLVDISPINFOW,
            // which the list view lets the receiver write to.
            let info = unsafe { &mut *(lparam.0 as *mut NMLVDISPINFOW) };
            let mut cell = CellText::default();
            handler.event(
                hwnd,
                Event::ListCell {
                    id,
                    row: info.item.iItem.max(0) as usize,
                    column: info.item.iSubItem.max(0) as usize,
                    cell: &mut cell,
                },
            );
            if info.item.mask.contains(LVIF_TEXT) {
                // SAFETY: the list view gives a buffer of `cchTextMax`
                // characters for the text.
                unsafe {
                    copy_to_buffer(
                        &cell.text,
                        info.item.pszText.0,
                        info.item.cchTextMax.max(0) as usize,
                    );
                }
            }
            if info.item.mask.contains(LVIF_IMAGE) {
                // Minus two is no image at all.
                info.item.iImage = cell.image.map_or(-2, |image| image as i32);
            }
            Some(0)
        }
        NM_CUSTOMDRAW if Hwnd(header.hwndFrom).class_name() == "SysListView32" => {
            // SAFETY: from a list view the structure is an NMLVCUSTOMDRAW,
            // which the receiver may write the colours of.
            let draw = unsafe { &mut *(lparam.0 as *mut NMLVCUSTOMDRAW) };
            let stage = draw.nmcd.dwDrawStage;
            if stage == CDDS_PREPAINT {
                Some(CDRF_NOTIFYITEMDRAW as isize)
            } else if stage == CDDS_ITEMPREPAINT {
                selected_in_highlight(draw, Hwnd(header.hwndFrom));
                Some(CDRF_NOTIFYSUBITEMDRAW as isize)
            } else if stage.0 == CDDS_ITEMPREPAINT.0 | CDDS_SUBITEM.0 {
                let mut colour = None;
                handler.event(
                    hwnd,
                    Event::ListCellColour {
                        id,
                        row: draw.nmcd.dwItemSpec,
                        column: draw.iSubItem.max(0) as usize,
                        colour: &mut colour,
                    },
                );
                // Set for every cell: the structure is carried from one
                // cell of the row to the next.
                draw.clrText = colour.map_or(COLORREF(CLR_DEFAULT as u32), Colour::colorref);
                selected_in_highlight(draw, Hwnd(header.hwndFrom));
                let mut bold = false;
                handler.event(
                    hwnd,
                    Event::ListRowBold {
                        id,
                        row: draw.nmcd.dwItemSpec,
                        bold: &mut bold,
                    },
                );
                let list = Hwnd(header.hwndFrom);
                let column_font = crate::listview::column_font(list, draw.iSubItem.max(0) as usize);
                let font = if bold {
                    bold_font(list.dpi())
                } else if let Some(font) = column_font {
                    // A column with a font of its own (`set_column_font`).
                    font
                } else {
                    // The list's own font, as WM_GETFONT gives it.
                    HFONT(list.send(WM_GETFONT, 0, 0) as *mut _)
                };
                if !font.is_invalid() {
                    // SAFETY: the device context is the one being drawn
                    // with; the font outlives the drawing (the list's own,
                    // or one kept for the program's life).
                    unsafe { SelectObject(draw.nmcd.hdc, font.into()) };
                }
                Some(CDRF_NEWFONT as isize)
            } else {
                Some(CDRF_DODEFAULT as isize)
            }
        }
        NM_CUSTOMDRAW if Hwnd(header.hwndFrom).class_name() == "SysTreeView32" => {
            // SAFETY: from a tree view the structure is an NMTVCUSTOMDRAW,
            // which the receiver may write the colours of.
            let draw = unsafe { &mut *(lparam.0 as *mut NMTVCUSTOMDRAW) };
            let stage = draw.nmcd.dwDrawStage;
            if stage == CDDS_PREPAINT {
                Some(CDRF_NOTIFYITEMDRAW as isize)
            } else {
                if stage == CDDS_ITEMPREPAINT && draw.nmcd.uItemState.0 & CDIS_SELECTED.0 != 0 {
                    // The selected item in the selection colour whether
                    // or not the tree has the focus, as the program's
                    // trees showed it before they were the common
                    // controls (the control greys it without the focus).
                    draw.clrText = crate::metrics::highlight_text().colorref();
                    draw.clrTextBk = crate::metrics::highlight().colorref();
                }
                Some(CDRF_DODEFAULT as isize)
            }
        }
        LVN_COLUMNCLICK => {
            // SAFETY: the code says the structure is an NMLISTVIEW.
            let info = unsafe { &*(lparam.0 as *const NMLISTVIEW) };
            let event = Event::ListColumnClick {
                id,
                column: info.iSubItem.max(0) as usize,
            };
            reply(handler.event(hwnd, event), 0)
        }
        NM_DBLCLK if Hwnd(header.hwndFrom).class_name() == "SysListView32" => {
            // SAFETY: from a list view the structure is an NMITEMACTIVATE.
            let info = unsafe { &*(lparam.0 as *const NMITEMACTIVATE) };
            if info.iItem < 0 {
                return None;
            }
            let event = Event::ListActivate {
                id,
                row: info.iItem as usize,
            };
            reply(handler.event(hwnd, event), 0)
        }
        NM_RETURN if Hwnd(header.hwndFrom).class_name() == "SysListView32" => {
            let row = crate::listview::ListView(Hwnd(header.hwndFrom)).selected()?;
            reply(handler.event(hwnd, Event::ListActivate { id, row }), 0)
        }
        LVN_ITEMCHANGED => {
            // SAFETY: the code says the structure is an NMLISTVIEW.
            let info = unsafe { &*(lparam.0 as *const NMLISTVIEW) };
            if !info.uChanged.contains(LVIF_STATE) {
                return None;
            }
            // The state image is the check box of a list that has them:
            // none while the row is being made, then the empty box or the
            // checked one.
            let (old_box, new_box) = (
                (info.uOldState & LVIS_STATEIMAGEMASK.0) >> 12,
                (info.uNewState & LVIS_STATEIMAGEMASK.0) >> 12,
            );
            if old_box != 0 && new_box != 0 && old_box != new_box && info.iItem >= 0 {
                let event = Event::ListCheck {
                    id,
                    row: info.iItem as usize,
                    checked: new_box == 2,
                };
                return reply(handler.event(hwnd, event), 0);
            }
            let selection = (info.uNewState ^ info.uOldState) & LVIS_SELECTED.0 != 0;
            if !selection {
                return None;
            }
            reply(handler.event(hwnd, Event::ListSelection { id }), 0)
        }
        LVN_GETINFOTIPW => {
            // SAFETY: the code says the structure is an NMLVGETINFOTIPW,
            // with a buffer for the receiver to write the tip to.
            let info = unsafe { &mut *(lparam.0 as *mut NMLVGETINFOTIPW) };
            let mut text = String::new();
            handler.event(
                hwnd,
                Event::ListTip {
                    id,
                    row: info.iItem.max(0) as usize,
                    text: &mut text,
                },
            );
            // SAFETY: the list view gives a buffer of `cchTextMax`
            // characters for the tip.
            unsafe { copy_to_buffer(&text, info.pszText.0, info.cchTextMax.max(0) as usize) };
            Some(0)
        }
        LVN_KEYDOWN => {
            // SAFETY: the code says the structure is an NMLVKEYDOWN.
            let info = unsafe { &*(lparam.0 as *const NMLVKEYDOWN) };
            reply(
                handler.event(
                    hwnd,
                    Event::ListKey {
                        id,
                        key: info.wVKey,
                    },
                ),
                0,
            )
        }
        TBN_GETINFOTIPW => {
            // SAFETY: the code says the structure is an NMTBGETINFOTIPW,
            // with a buffer for the receiver to write the tip to.
            let info = unsafe { &mut *(lparam.0 as *mut NMTBGETINFOTIPW) };
            let mut text = String::new();
            handler.event(
                hwnd,
                Event::ToolTip {
                    id: info.iItem as u16,
                    text: &mut text,
                },
            );
            // SAFETY: the toolbar gives a buffer of `cchTextMax`
            // characters for the tip.
            unsafe { copy_to_buffer(&text, info.pszText.0, info.cchTextMax.max(0) as usize) };
            Some(0)
        }
        TCN_SELCHANGE => reply(handler.event(hwnd, Event::TabChanged { id }), 0),
        code if code == windows::Win32::UI::Controls::RichEdit::EN_LINK => {
            // SAFETY: the code says the structure is an ENLINK.
            let info =
                unsafe { &*(lparam.0 as *const windows::Win32::UI::Controls::RichEdit::ENLINK) };
            if info.msg != windows::Win32::UI::WindowsAndMessaging::WM_LBUTTONUP {
                return None;
            }
            let at = info.chrg.cpMin.max(0) as usize;
            reply(handler.event(hwnd, Event::Link { id, at }), 0)
        }
        code if code == windows::Win32::UI::Controls::TVN_SELCHANGEDW => {
            // SAFETY: the code says the structure is an NMTREEVIEWW.
            let info = unsafe { &*(lparam.0 as *const windows::Win32::UI::Controls::NMTREEVIEWW) };
            let item = crate::TreeItem(info.itemNew.hItem.0);
            reply(handler.event(hwnd, Event::TreeSelection { id, item }), 0)
        }
        code if code == windows::Win32::UI::Controls::TVN_ITEMEXPANDINGW => {
            // SAFETY: the code says the structure is an NMTREEVIEWW.
            let info = unsafe { &*(lparam.0 as *const windows::Win32::UI::Controls::NMTREEVIEWW) };
            if info.action != windows::Win32::UI::Controls::TVE_EXPAND {
                return None;
            }
            let item = crate::TreeItem(info.itemNew.hItem.0);
            // Zero lets it open.
            reply(handler.event(hwnd, Event::TreeExpanding { id, item }), 0).map(|_| 0)
        }
        NM_DBLCLK | NM_RETURN if Hwnd(header.hwndFrom).class_name() == "SysTreeView32" => {
            reply(handler.event(hwnd, Event::TreeActivate { id }), 0)
        }
        PSN_APPLY => match handler.event(hwnd, Event::Apply) {
            Reply::Value(2) => Some(PSNRET_INVALID_NOCHANGEPAGE as isize),
            Reply::Value(value) if value != 0 => Some(PSNRET_INVALID as isize),
            _ => Some(PSNRET_NOERROR as isize),
        },
        // The sheet's Help button, for the page in front.
        windows::Win32::UI::Controls::PSN_HELP => reply(handler.event(hwnd, Event::Help), 0),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rectangle_is_inset_and_never_goes_below_nothing() {
        let rect = Rect::new(10, 20, 100, 50);
        assert_eq!(rect.inset(5), Rect::new(15, 25, 90, 40));
        assert_eq!(rect.inset_by(1, 2, 3, 4), Rect::new(11, 22, 96, 44));
        assert_eq!(rect.inset(60), Rect::new(70, 80, 0, 0));
        let win = RECT {
            left: 3,
            top: 4,
            right: 13,
            bottom: 24,
        };
        assert_eq!(Rect::from_rect(win), Rect::new(3, 4, 10, 20));
    }

    #[test]
    fn a_colour_is_what_windows_calls_a_colorref() {
        let colour = Colour::rgb(0x12, 0x34, 0x56);
        assert_eq!(colour.colorref().0, 0x0056_3412);
        assert_eq!(Colour::from_colorref(0x0056_3412), colour);
    }

    #[test]
    fn a_handle_that_is_not_a_window_fails_harmlessly() {
        let nothing = Hwnd::from_raw(0);
        assert!(!nothing.exists());
        assert_eq!(nothing.text(), "");
        nothing.set_text("x");
        nothing.set_enabled(false);
        assert_eq!(nothing.client_rect(), Rect::default());
        assert_eq!(nothing.dpi(), 96);
        assert!(nothing.placement().is_empty());
        assert!(!nothing.set_placement(&[0; 4]));
        assert!(!nothing.item(1).exists());
        assert!(nothing.parent().is_none());
        assert_eq!(nothing.raw(), 0);
    }
}
