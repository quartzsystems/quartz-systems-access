// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! A surface: a child window that shows a picture its owner paints
//! ([`Painter::rgb`]) or draws ([`Painter::draw`]) and hands it the
//! keyboard and the mouse as they come, for a view no control draws, such
//! as a terminal's screen or a task pane.
//!
//! Every key goes to the surface first, Tab, Enter, Esc and the arrows
//! among them. A key it declines goes on to the accelerators of its window
//! ([`crate::set_accelerators`]), and Alt with a key to the menu bar, so a
//! window's shortcuts work wherever the surface does not use them.

use std::rc::Rc;
use std::sync::OnceLock;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, DIB_RGB_COLORS, EndPaint, HDC, PAINTSTRUCT,
    SetDIBitsToDevice,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
    VK_CONTROL, VK_MENU, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CS_DBLCLKS, CreateWindowExW, DefWindowProcW, GWLP_USERDATA, GetClientRect,
    GetWindowLongPtrW, HMENU, IDC_ARROW, IDC_HAND, LoadCursorW, MSG, PM_REMOVE, PeekMessageW,
    RegisterClassExW, SetCursor, SetWindowLongPtrW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CHAR,
    WM_ERASEBKGND, WM_GETDLGCODE, WM_KEYDOWN, WM_KEYUP, WM_KILLFOCUS, WM_LBUTTONDBLCLK,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCCREATE, WM_NCDESTROY, WM_PAINT, WM_SETCURSOR,
    WM_SETFOCUS, WM_SYSCHAR, WM_SYSKEYDOWN, WM_SYSKEYUP, WNDCLASSEXW, WS_CHILD, WS_CLIPSIBLINGS,
    WS_EX_CLIENTEDGE, WS_TABSTOP, WS_VISIBLE,
};
use windows::core::{PCWSTR, w};

use crate::canvas::Canvas;
use crate::util::instance;
use crate::window::Hwnd;

const CLASS_NAME: PCWSTR = w!("QuartzSystems.QSAccess.Surface");

/// WM_MOUSELEAVE.
const WM_MOUSELEAVE: u32 = 0x02A3;

/// A key going down or coming up on a surface.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyInput {
    /// The virtual key code; 0 for a character typed with no key of its
    /// own (an input method's, or Alt with the keypad's digits).
    pub vk: u16,
    /// The text the key produced, if any.
    pub text: String,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// The right-hand Ctrl or Alt, the keypad's Enter, or one of the keys
    /// between the main keys and the keypad, as Windows marks them.
    pub extended: bool,
    /// A key coming up rather than going down.
    pub up: bool,
}

/// What the mouse did on a surface, at a place in its client area.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mouse {
    /// The left button went down (the surface has taken the focus and the
    /// mouse until it comes up).
    Down {
        x: i32,
        y: i32,
    },
    Move {
        x: i32,
        y: i32,
    },
    /// The left button came up.
    Up {
        x: i32,
        y: i32,
    },
    /// The pointer left the surface.
    Leave,
}

/// Paints a surface.
pub struct Painter {
    dc: HDC,
    window: HWND,
}

impl Painter {
    /// Draws on a [`Canvas`] the size of the surface: lines, rectangles
    /// and text in the system's fonts. What `draw` paints shows, in one
    /// piece, when it returns.
    pub fn draw(&mut self, draw: impl FnOnce(&mut Canvas)) {
        let mut area = RECT::default();
        // SAFETY: `area` is valid for the call to fill. The context is the
        // one BeginPaint gave, valid until EndPaint, and the canvas is
        // dropped before this returns.
        let canvas = unsafe {
            let _ = GetClientRect(self.window, &mut area);
            Canvas::over(self.dc, area)
        };
        if let Some(mut canvas) = canvas {
            draw(&mut canvas);
        }
    }

    /// Copies a picture of `width` by `height` pixels, three bytes to a
    /// pixel (red, green, blue), row by row from the top, to `(x, y)`.
    pub fn rgb(&mut self, px: &[u8], width: usize, height: usize, x: i32, y: i32) {
        if width == 0 || height == 0 || px.len() < width * height * 3 {
            return;
        }
        let bgrx: Vec<u8> = px[..width * height * 3]
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|[r, g, b]| [*b, *g, *r, 0])
            .collect();
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                // Negative: the rows go from the top down.
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..BITMAPINFOHEADER::default()
            },
            ..BITMAPINFO::default()
        };
        // SAFETY: the context is the one BeginPaint gave, valid until
        // EndPaint; the pixels are `width` by `height` of four bytes, as
        // the header says, and outlive the call, which copies them.
        unsafe {
            SetDIBitsToDevice(
                self.dc,
                x,
                y,
                width as u32,
                height as u32,
                0,
                0,
                0,
                height as u32,
                bgrx.as_ptr().cast(),
                &info,
                DIB_RGB_COLORS,
            );
        }
    }
}

/// What a surface does.
pub trait SurfaceHandler {
    /// Paints the surface (its whole client area; Windows clips to what
    /// needs it).
    fn paint(&self, surface: Hwnd, painter: &mut Painter);
    /// A key: `true` when it was used, `false` to let the window's
    /// shortcuts have it.
    fn key(&self, surface: Hwnd, key: &KeyInput) -> bool;
    /// The mouse. For [`Mouse::Move`], `true` shows the hand pointer.
    fn mouse(&self, surface: Hwnd, mouse: Mouse) -> bool;
    /// The surface took the focus, or lost it.
    fn focus(&self, _surface: Hwnd, _focused: bool) {}
}

fn register_class() {
    static REGISTERED: OnceLock<u16> = OnceLock::new();
    REGISTERED.get_or_init(|| {
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(surface_proc),
            hInstance: instance(),
            // SAFETY: loading a stock cursor takes no instance.
            hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
            lpszClassName: CLASS_NAME,
            ..WNDCLASSEXW::default()
        };
        // SAFETY: `class` is a whole WNDCLASSEXW whose strings are literals
        // and whose procedure lives for the whole program.
        unsafe { RegisterClassExW(&class) }
    });
}

/// What a surface keeps: its handler, and whether the hand pointer shows.
struct Kept {
    handler: Rc<dyn SurfaceHandler>,
    hand: bool,
    /// Whether Windows is telling it when the pointer leaves.
    tracking: bool,
}

/// Makes a surface in `parent`. Its events go to `handler`.
pub fn surface(parent: Hwnd, id: u16, handler: Rc<dyn SurfaceHandler>) -> Option<Hwnd> {
    make(parent, id, handler, WINDOW_EX_STYLE(0), WINDOW_STYLE(0))
}

/// Makes a surface with a sunken edge that controls of its window may lie
/// over: it does not paint where they are. Make those controls first, so
/// that they are above it.
pub fn sunken_surface(parent: Hwnd, id: u16, handler: Rc<dyn SurfaceHandler>) -> Option<Hwnd> {
    make(parent, id, handler, WS_EX_CLIENTEDGE, WS_CLIPSIBLINGS)
}

fn make(
    parent: Hwnd,
    id: u16,
    handler: Rc<dyn SurfaceHandler>,
    ex_style: WINDOW_EX_STYLE,
    style: WINDOW_STYLE,
) -> Option<Hwnd> {
    register_class();
    let kept = Box::into_raw(Box::new(Kept {
        handler,
        hand: false,
        tracking: false,
    }));
    // SAFETY: the class is registered; the procedure takes the box over at
    // WM_NCCREATE and frees it at WM_NCDESTROY. For a child window the
    // menu parameter is its id.
    let created = unsafe {
        CreateWindowExW(
            ex_style,
            CLASS_NAME,
            PCWSTR::null(),
            style | WS_CHILD | WS_VISIBLE | WS_TABSTOP,
            0,
            0,
            0,
            0,
            Some(parent.0),
            Some(HMENU(usize::from(id) as *mut _)),
            Some(instance()),
            Some(kept.cast()),
        )
    };
    created.ok().map(Hwnd)
}

/// Whether `window` is a surface.
pub(crate) fn is_surface(window: HWND) -> bool {
    Hwnd(window).class_name() == "QuartzSystems.QSAccess.Surface"
}

fn kept<'a>(window: HWND) -> Option<&'a mut Kept> {
    // SAFETY: GWLP_USERDATA holds the box WM_NCCREATE put there, until
    // WM_NCDESTROY clears it; the window procedure runs on one thread.
    unsafe { (GetWindowLongPtrW(window, GWLP_USERDATA) as *mut Kept).as_mut() }
}

fn down(vk: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY) -> bool {
    // SAFETY: reading the keyboard's state takes no pointers.
    unsafe { GetKeyState(i32::from(vk.0)) < 0 }
}

fn point(lparam: LPARAM) -> (i32, i32) {
    (
        i32::from(lparam.0 as u16 as i16),
        i32::from((lparam.0 >> 16) as u16 as i16),
    )
}

/// The characters typed with the key now going down: the WM_CHAR (or
/// WM_SYSCHAR) TranslateMessage posted for it, taken off the queue so
/// that key and text come as one, as FLTK gives them.
fn text_for(window: HWND, sys: bool) -> (String, Option<MSG>) {
    let kind = if sys { WM_SYSCHAR } else { WM_CHAR };
    let mut msg = MSG::default();
    let mut units = Vec::new();
    let mut first = None;
    // SAFETY: peeking this window's own messages of one kind.
    while unsafe { PeekMessageW(&mut msg, Some(window), kind, kind, PM_REMOVE) }.as_bool() {
        units.push(msg.wParam.0 as u16);
        first.get_or_insert(msg);
        // A character outside the first plane comes as two.
        if !(0xD800..0xDC00).contains(&(msg.wParam.0 as u16)) {
            break;
        }
    }
    (String::from_utf16_lossy(&units), first)
}

/// Offers a key the surface declined to its window's accelerators.
fn to_accelerators(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> bool {
    let msg = MSG {
        hwnd: window,
        message,
        wParam: wparam,
        lParam: lparam,
        ..MSG::default()
    };
    crate::app::accelerate(&msg)
}

unsafe extern "system" fn surface_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_NCCREATE {
        // SAFETY: for this message `lparam` points at the CREATESTRUCTW of
        // the CreateWindowExW call, whose parameter is the boxed state.
        unsafe {
            let create = lparam.0 as *const CREATESTRUCTW;
            SetWindowLongPtrW(window, GWLP_USERDATA, (*create).lpCreateParams as isize);
        }
    }
    if message == WM_NCDESTROY {
        // SAFETY: the last message a window gets; the slot is cleared
        // before the box is freed.
        unsafe {
            let p = SetWindowLongPtrW(window, GWLP_USERDATA, 0) as *mut Kept;
            if !p.is_null() {
                drop(Box::from_raw(p));
            }
        }
    }
    let Some(k) = kept(window) else {
        // SAFETY: the parameters are the ones this procedure was given.
        return unsafe { DefWindowProcW(window, message, wparam, lparam) };
    };
    // The handler is cloned so that it outlives a call that destroys the
    // window.
    let handler = k.handler.clone();
    let hwnd = Hwnd(window);
    let default = || {
        // SAFETY: the parameters are the ones this procedure was given.
        unsafe { DefWindowProcW(window, message, wparam, lparam) }
    };
    match message {
        WM_GETDLGCODE => {
            // DLGC_WANTALLKEYS | DLGC_WANTARROWS | DLGC_WANTTAB |
            // DLGC_WANTCHARS: every key is the surface's.
            LRESULT(0x0004 | 0x0001 | 0x0002 | 0x0080)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            // SAFETY: painting this window in answer to WM_PAINT; EndPaint
            // follows.
            let dc = unsafe { BeginPaint(window, &mut ps) };
            handler.paint(hwnd, &mut Painter { dc, window });
            // SAFETY: as above.
            unsafe {
                let _ = EndPaint(window, &ps);
            }
            LRESULT(0)
        }
        WM_SETFOCUS | WM_KILLFOCUS => {
            handler.focus(hwnd, message == WM_SETFOCUS);
            LRESULT(0)
        }
        WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP => {
            let up = matches!(message, WM_KEYUP | WM_SYSKEYUP);
            let sys = matches!(message, WM_SYSKEYDOWN | WM_SYSKEYUP);
            let (text, char_msg) = if up {
                (String::new(), None)
            } else {
                text_for(window, sys)
            };
            let input = KeyInput {
                vk: wparam.0 as u16,
                text,
                ctrl: down(VK_CONTROL),
                alt: down(VK_MENU),
                shift: down(VK_SHIFT),
                extended: lparam.0 & (1 << 24) != 0,
                up,
            };
            if handler.key(hwnd, &input) {
                return LRESULT(0);
            }
            if !up && to_accelerators(window, message, wparam, lparam) {
                return LRESULT(0);
            }
            let r = default();
            // Alt with a letter opens its menu: the character the key
            // made goes on as it would have.
            if let Some(c) = char_msg {
                // SAFETY: the message was this window's.
                unsafe { DefWindowProcW(window, c.message, c.wParam, c.lParam) };
            }
            r
        }
        WM_CHAR | WM_SYSCHAR => {
            // A character with no key going down before it.
            let input = KeyInput {
                vk: 0,
                text: String::from_utf16_lossy(&[wparam.0 as u16]),
                ctrl: down(VK_CONTROL),
                alt: down(VK_MENU),
                shift: down(VK_SHIFT),
                extended: false,
                up: false,
            };
            if handler.key(hwnd, &input) {
                LRESULT(0)
            } else {
                default()
            }
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            // SAFETY: the window is this thread's.
            unsafe {
                let _ = SetFocus(Some(window));
                SetCapture(window);
            }
            let (x, y) = point(lparam);
            handler.mouse(hwnd, Mouse::Down { x, y });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            // SAFETY: releasing this thread's capture.
            unsafe {
                let _ = ReleaseCapture();
            }
            let (x, y) = point(lparam);
            handler.mouse(hwnd, Mouse::Up { x, y });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if !k.tracking {
                let mut track = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: window,
                    dwHoverTime: 0,
                };
                // SAFETY: the structure is whole and names this window.
                k.tracking = unsafe { TrackMouseEvent(&mut track) }.is_ok();
            }
            let (x, y) = point(lparam);
            let hand = handler.mouse(hwnd, Mouse::Move { x, y });
            if let Some(k) = kept(window) {
                k.hand = hand;
            }
            if hand {
                set_cursor(true);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            k.tracking = false;
            k.hand = false;
            handler.mouse(hwnd, Mouse::Leave);
            LRESULT(0)
        }
        WM_SETCURSOR if k.hand && (lparam.0 & 0xFFFF) as u32 == 1 => {
            // HTCLIENT: the pointer is over the client area.
            set_cursor(true);
            LRESULT(1)
        }
        _ => default(),
    }
}

/// Whether key `vk` (a virtual key code) was down when the message now
/// being handled was sent: for a surface that takes the focus to tell
/// whether Tab, or Shift and Tab, brought it.
pub fn key_is_down(vk: u16) -> bool {
    // SAFETY: reading the keyboard's state takes no pointers.
    unsafe { GetKeyState(i32::from(vk)) < 0 }
}

/// The character on key `vk` of the keyboard layout in use, unshifted.
pub fn key_char(vk: u16) -> Option<char> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{MAPVK_VK_TO_CHAR, MapVirtualKeyW};
    // SAFETY: the call takes plain values.
    let c = unsafe { MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_CHAR) } & 0x7FFF;
    char::from_u32(c).filter(|c| *c != '\0')
}

/// Sounds the system's beep: its error sound when `error`, else its
/// default.
pub fn beep(error: bool) {
    use windows::Win32::System::Diagnostics::Debug::MessageBeep;
    use windows::Win32::UI::WindowsAndMessaging::{MB_ICONHAND, MB_OK};
    // SAFETY: the call takes a plain value.
    unsafe {
        let _ = MessageBeep(if error { MB_ICONHAND } else { MB_OK });
    }
}

fn set_cursor(hand: bool) {
    let which = if hand { IDC_HAND } else { IDC_ARROW };
    // SAFETY: a stock cursor, loaded without an instance.
    unsafe {
        if let Ok(c) = LoadCursorW(None, which) {
            SetCursor(Some(c));
        }
    }
}
