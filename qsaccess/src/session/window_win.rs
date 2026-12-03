// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The 5250 Display window on Windows: a window of the common controls
//! with the FLTK window's menus, toolbar, keypad and status bar, and the
//! terminal on a surface ([`NativeTerminal`]), behind the same [`View`].
//! The terminal has every key first; one it does not use goes to the
//! menus' shortcuts.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use qsa_config::settings::ColorMap;
use qsa_ui::Owner;
use qsa_ui::chan::Sender;
use qsa_ui::console::{GLYPH_H, GLYPH_W, Look, Oia};
use qsa_ui::native::Native;
use qsa_ui::statusbar::Status;
use qsa_ui::terminal::native::NativeTerminal;
use qsa_win32::metrics::scale;
use qsa_win32::{
    Accelerators, Event, Font, Handler, Hwnd, ImageList, Key, Menu, MenuItem, Rect, Reply,
    StatusBar, ToolButton, Toolbar, Window, WindowOptions, code, controls,
};
use tn5250::screen::Screen;

use super::window::{ACTIONS, Cmd, KEYPAD, KEYPAD_W, TOOLS, TermCallbacks, View};

const TOOLBAR: u16 = 100;
const TERM: u16 = 101;
const STATUS: u16 = 102;

const OPEN: u16 = 110;
const SAVE: u16 = 111;
const SAVE_AS: u16 = 112;
const PROPERTIES: u16 = 113;
const PRINT: u16 = 114;
const CLOSE: u16 = 115;
const COPY: u16 = 116;
const PASTE: u16 = 117;
const KEYPAD_ITEM: u16 = 118;
const CONSOLE: u16 = 119;
const BLACK_ON_WHITE: u16 = 120;
const CONNECT: u16 = 121;
const DISCONNECT: u16 = 122;
const RECONNECT: u16 = 123;
const KEY_MAP: u16 = 124;
const LOAD_KEYMAP: u16 = 125;
const EXPORT_KEYMAP: u16 = 126;
const RECORD: u16 = 127;
const PLAY: u16 = 128;
const STOP: u16 = 129;
const EDIT: u16 = 130;
const HELP_TOPICS: u16 = 131;
const ABOUT: u16 = 132;
/// The Actions menu's 5250 keys, in [`ACTIONS`]' order.
const ACTION: u16 = 140;
/// The keypad's buttons, in [`KEYPAD`]'s order.
const KEYPAD_BUTTON: u16 = 200;
/// Recent Sessions' entries.
const RECENT: u16 = 1000;
/// Macro > Run's entries.
const RUN: u16 = 1100;
/// The ids that stand for an empty submenu's "(none)".
const NO_RECENT: u16 = 1099;
const NO_RUN: u16 = 1199;

/// What a command id asks for.
fn cmd_of(id: u16) -> Option<Cmd> {
    Some(match id {
        OPEN => Cmd::Open,
        SAVE => Cmd::Save,
        SAVE_AS => Cmd::SaveAs,
        PROPERTIES => Cmd::Properties,
        PRINT => Cmd::Print,
        CLOSE => Cmd::Close,
        COPY => Cmd::Copy,
        PASTE => Cmd::Paste,
        KEYPAD_ITEM => Cmd::Keypad,
        CONSOLE => Cmd::Look(ColorMap::Console),
        BLACK_ON_WHITE => Cmd::Look(ColorMap::BlackOnWhite),
        CONNECT | RECONNECT => Cmd::Connect,
        DISCONNECT => Cmd::Disconnect,
        KEY_MAP => Cmd::KeyMap,
        LOAD_KEYMAP => Cmd::LoadKeymap,
        EXPORT_KEYMAP => Cmd::ExportKeymap,
        RECORD => Cmd::MacroRecord,
        PLAY => Cmd::MacroPlay,
        STOP => Cmd::MacroStop,
        EDIT => Cmd::MacroEdit,
        HELP_TOPICS => Cmd::HelpTopics,
        ABOUT => Cmd::About,
        i if (ACTION..ACTION + ACTIONS.len() as u16).contains(&i) => {
            Cmd::Key(ACTIONS[usize::from(i - ACTION)].1)
        }
        i if (KEYPAD_BUTTON..KEYPAD_BUTTON + KEYPAD.len() as u16).contains(&i) => {
            Cmd::Key(KEYPAD[usize::from(i - KEYPAD_BUTTON)].1)
        }
        i if (RECENT..NO_RECENT).contains(&i) => Cmd::Recent(usize::from(i - RECENT)),
        i if (RUN..NO_RUN).contains(&i) => Cmd::MacroRun(usize::from(i - RUN)),
        _ => return None,
    })
}

/// The command id of a toolbar button's command.
fn tool_id(c: Cmd) -> u16 {
    match c {
        Cmd::Connect => CONNECT,
        Cmd::Disconnect => DISCONNECT,
        Cmd::Copy => COPY,
        Cmd::Paste => PASTE,
        Cmd::Print => PRINT,
        Cmd::Keypad => KEYPAD_ITEM,
        _ => KEY_MAP,
    }
}

/// What the menus show that changes.
#[derive(Clone, Default)]
struct MenuState {
    recent: Vec<PathBuf>,
    macros: Vec<String>,
    recording: bool,
    keypad: bool,
    color: Option<ColorMap>,
}

fn menu(m: &MenuState) -> Menu {
    let recent = if m.recent.is_empty() {
        vec![MenuItem::command(NO_RECENT, "(none)")]
    } else {
        m.recent
            .iter()
            .enumerate()
            .take(usize::from(NO_RECENT - RECENT))
            .map(|(i, p)| MenuItem::command(RECENT + i as u16, &crate::recent::native_label(i, p)))
            .collect()
    };
    let run = if m.macros.is_empty() {
        vec![MenuItem::command(NO_RUN, "(none)")]
    } else {
        m.macros
            .iter()
            .enumerate()
            .take(usize::from(NO_RUN - RUN))
            .map(|(i, name)| {
                MenuItem::command(
                    RUN + i as u16,
                    &format!("&{} {}", i + 1, name.replace('&', "&&")),
                )
            })
            .collect()
    };
    let mut actions: Vec<MenuItem> = ACTIONS
        .iter()
        .enumerate()
        .map(|(i, (label, _))| MenuItem::command(ACTION + i as u16, label))
        .collect();
    actions.extend([
        MenuItem::Separator,
        MenuItem::command(KEY_MAP, "&Keyboard Map..."),
        MenuItem::command(LOAD_KEYMAP, "&Load Keyboard Map..."),
        MenuItem::command(EXPORT_KEYMAP, "E&xport Keyboard Map..."),
    ]);
    let bar = Menu::bar(&[
        MenuItem::submenu(
            "&File",
            vec![
                MenuItem::command(OPEN, "&Open Session...\tCtrl+O"),
                MenuItem::command(SAVE, "&Save Session\tCtrl+S"),
                MenuItem::command(SAVE_AS, "Save Session &As..."),
                MenuItem::submenu("Recent Se&ssions", recent),
                MenuItem::command(PROPERTIES, "P&roperties..."),
                MenuItem::Separator,
                MenuItem::command(PRINT, "&Print Screen\tCtrl+P"),
                MenuItem::Separator,
                MenuItem::command(CLOSE, "&Close\tAlt+F4"),
            ],
        ),
        MenuItem::submenu(
            "&Edit",
            vec![
                MenuItem::command(COPY, "&Copy\tCtrl+C"),
                MenuItem::command(PASTE, "&Paste\tCtrl+V"),
            ],
        ),
        MenuItem::submenu(
            "&View",
            vec![
                MenuItem::command(KEYPAD_ITEM, "&Keypad"),
                MenuItem::submenu(
                    "Colour &Map",
                    vec![
                        MenuItem::command(CONSOLE, "QS/400 &console"),
                        MenuItem::command(BLACK_ON_WHITE, "&Black on white"),
                    ],
                ),
            ],
        ),
        MenuItem::submenu(
            "&Communication",
            vec![
                MenuItem::command(CONNECT, "&Connect"),
                MenuItem::command(DISCONNECT, "&Disconnect"),
                MenuItem::command(RECONNECT, "&Reconnect"),
            ],
        ),
        MenuItem::submenu("&Actions", actions),
        MenuItem::submenu(
            "&Macro",
            vec![
                MenuItem::command(
                    RECORD,
                    if m.recording {
                        "Stop &Recording"
                    } else {
                        "&Record..."
                    },
                ),
                MenuItem::command(PLAY, "&Play..."),
                MenuItem::command(STOP, "&Stop"),
                MenuItem::Separator,
                MenuItem::command(EDIT, "&Edit..."),
                MenuItem::Separator,
                MenuItem::submenu("R&un", run),
            ],
        ),
        MenuItem::submenu(
            "&Help",
            vec![
                MenuItem::command(HELP_TOPICS, "&Help Topics"),
                MenuItem::command(ABOUT, "&About QS/400 Access for Desktop..."),
            ],
        ),
    ]);
    bar.set_enabled(NO_RECENT, false);
    bar.set_enabled(NO_RUN, false);
    bar.set_checked(KEYPAD_ITEM, m.keypad);
    if let Some(c) = m.color {
        let chosen = match c {
            ColorMap::Console => CONSOLE,
            ColorMap::BlackOnWhite => BLACK_ON_WHITE,
        };
        bar.set_radio(CONSOLE, BLACK_ON_WHITE, chosen);
    }
    bar
}

/// The menus' shortcuts, for the keys the terminal does not use.
fn keys() -> Accelerators {
    Accelerators::new(&[
        (Key::Ctrl('o'), OPEN),
        (Key::Ctrl('s'), SAVE),
        (Key::Ctrl('p'), PRINT),
        (Key::Ctrl('c'), COPY),
        (Key::Ctrl('v'), PASTE),
    ])
}

struct State {
    tx: Sender<Cmd>,
    fonts: RefCell<Vec<Font>>,
    images: RefCell<Option<ImageList>>,
    toolbar: Cell<Option<Toolbar>>,
    status: Cell<Option<StatusBar>>,
    term: RefCell<Option<NativeTerminal>>,
    keypad: Cell<bool>,
    menu: RefCell<MenuState>,
}

impl State {
    fn create(&self, w: Hwnd) {
        let dpi = w.dpi();
        let mut images = ImageList::new(scale(16, dpi));
        let mut buttons = Vec::new();
        for t in TOOLS {
            match t {
                Some((g, _, c)) => {
                    let i = images
                        .add(&qsa_glyph::rgba_px(g, scale(16, dpi) as usize))
                        .unwrap_or(0);
                    buttons.push(ToolButton::new(tool_id(c), "", i));
                }
                None => buttons.push(ToolButton::Separator),
            }
        }
        self.toolbar
            .set(Some(Toolbar::create(w, TOOLBAR, &images, &buttons)));
        *self.images.borrow_mut() = Some(images);
        *self.term.borrow_mut() = Some(NativeTerminal::create(w, TERM));
        for (i, (label, _)) in KEYPAD.iter().enumerate() {
            let b = controls::button(w, KEYPAD_BUTTON + i as u16, label, false);
            b.set_visible(false);
        }
        self.status.set(Some(StatusBar::create(w, STATUS)));
        let font = Font::message(dpi);
        w.set_font_all(&font);
        *self.fonts.borrow_mut() = vec![font];
        qsa_win32::set_accelerators(w, keys());
    }

    fn term(&self) -> NativeTerminal {
        self.term
            .borrow()
            .clone()
            .expect("the terminal is made with the window")
    }

    /// The toolbar's and the status bar's heights.
    fn chrome(&self) -> (i32, i32) {
        let th = self.toolbar.get().map_or(0, |t| t.size().1);
        let sh = self.status.get().map_or(0, StatusBar::height);
        (th, sh)
    }

    fn layout(&self, w: Hwnd, width: i32, height: i32) {
        let s = |v: i32| scale(v, w.dpi());
        let (Some(toolbar), Some(status)) = (self.toolbar.get(), self.status.get()) else {
            return;
        };
        let th = toolbar.size().1;
        toolbar.hwnd().set_rect(Rect::new(0, 0, width, th));
        status.place();
        let sh = status.height();
        status.set_parts(&[(width - s(260)).max(s(100)), -1]);
        let kw = if self.keypad.get() { s(KEYPAD_W) } else { 0 };
        let body = (height - th - sh).max(1);
        if let Some(t) = self.term.borrow().as_ref() {
            t.hwnd()
                .set_rect(Rect::new(0, th, (width - kw).max(1), body));
        }
        let kx = width - kw;
        for i in 0..KEYPAD.len() {
            let (col, row) = ((i % 3) as i32, (i / 3) as i32);
            let gap = if i >= 24 { 8 } else { 0 };
            w.item(KEYPAD_BUTTON + i as u16).set_rect(Rect::new(
                kx + s(4 + col * 58),
                th + s(4 + row * 26 + gap),
                s(54),
                s(22),
            ));
        }
    }

    fn set_menu(&self, w: Hwnd) {
        let m = self.menu.borrow().clone();
        w.set_menu(menu(&m));
        Menu::redraw_bar(w);
    }
}

struct Handle(Rc<State>);

impl Handler for Handle {
    fn event(&self, w: Hwnd, event: Event<'_>) -> Reply {
        let st = &self.0;
        match event {
            Event::Create => {
                st.create(w);
                Reply::Default
            }
            Event::Size { width, height, .. } => {
                st.layout(w, width, height);
                Reply::Handled
            }
            Event::MinSize(size) => {
                *size = (scale(320, w.dpi()), scale(240, w.dpi()));
                Reply::Handled
            }
            Event::Focus => {
                if let Some(t) = st.term.borrow().as_ref() {
                    t.hwnd().focus();
                }
                Reply::Handled
            }
            Event::Command {
                id,
                code: code::CLICKED | code::ACCELERATOR,
            } => match cmd_of(id) {
                Some(c) => {
                    st.tx.send(c);
                    Reply::Handled
                }
                None => Reply::Default,
            },
            Event::Close => {
                st.tx.send(Cmd::Close);
                Reply::Handled
            }
            Event::ToolTip { id, text } => {
                if let Some(Some((_, tip, _))) = TOOLS
                    .iter()
                    .find(|t| t.is_some_and(|(_, _, c)| tool_id(c) == id))
                {
                    *text = (*tip).to_owned();
                }
                Reply::Handled
            }
            _ => Reply::Default,
        }
    }
}

struct NativeView {
    st: Rc<State>,
    owner: Native,
}

impl NativeView {
    fn hwnd(&self) -> Hwnd {
        self.owner.0
    }

    /// Pixels to the program's units on the monitor at `(x, y)`.
    fn scale_at(x: i32, y: i32) -> f64 {
        qsa_ui::rt::scale_at(x, y)
    }
}

impl View for NativeView {
    fn owner(&self) -> &dyn Owner {
        &self.owner
    }

    fn shown(&self) -> bool {
        self.hwnd().exists() && self.hwnd().visible()
    }

    fn show(&self) {
        self.hwnd().set_visible(true);
        self.hwnd().bring_to_front();
    }

    fn hide(&self) {
        self.hwnd().set_visible(false);
    }

    fn set_title(&self, title: &str) {
        self.hwnd().set_text(title);
    }

    fn rect(&self) -> (i32, i32, i32, i32) {
        self.owner.rect()
    }

    fn set_rect(&self, x: i32, y: i32, w: i32, h: i32) {
        let f = Self::scale_at(x, y);
        let p = |v: i32| (f64::from(v) * f).round() as i32;
        self.hwnd().set_rect(Rect::new(p(x), p(y), p(w), p(h)));
    }

    fn centre_on(&self, parent: Option<&dyn Owner>) {
        qsa_ui::native::centre(self.hwnd(), parent);
    }

    fn set_keypad(&self, on: bool, widen: bool) {
        let w = self.hwnd();
        self.st.keypad.set(on);
        for i in 0..KEYPAD.len() {
            w.item(KEYPAD_BUTTON + i as u16).set_visible(on);
        }
        self.st.menu.borrow_mut().keypad = on;
        self.st.set_menu(w);
        let r = w.client_rect();
        if widen {
            // The terminal keeps its width; the window widens for the keypad.
            let kw = scale(KEYPAD_W, w.dpi());
            w.set_client_size(r.width + if on { kw } else { -kw }, r.height);
        }
        let r = w.client_rect();
        self.st.layout(w, r.width, r.height);
    }

    fn set_recent(&self, list: &[PathBuf]) {
        self.st.menu.borrow_mut().recent = list.to_vec();
        self.st.set_menu(self.hwnd());
    }

    fn set_macros(&self, names: &[String]) {
        self.st.menu.borrow_mut().macros = names.to_vec();
        self.st.set_menu(self.hwnd());
    }

    fn set_recording(&self, on: bool) {
        self.st.menu.borrow_mut().recording = on;
        self.st.set_menu(self.hwnd());
    }

    fn set_color_map(&self, c: ColorMap) {
        self.st.menu.borrow_mut().color = Some(c);
        self.st.set_menu(self.hwnd());
    }

    fn show_screen(&self, s: &Screen, oia: &Oia, cursor: bool, look: Look) {
        let t = self.st.term();
        t.set_look(look);
        t.show_screen(s, oia, cursor);
    }

    fn selected_text(&self, s: &Screen) -> Option<String> {
        self.st.term().selected_text(s)
    }

    fn clear_selection(&self) {
        self.st.term().set_selection(None);
    }

    fn set_message(&self, text: &str) {
        if let Some(s) = self.st.status.get() {
            s.set_text(0, text);
        }
    }

    fn set_status(&self, text: &str, status: Status) {
        if let Some(s) = self.st.status.get() {
            s.set_text_coloured(1, text, qsa_ui::native::status_colour(status));
        }
    }

    fn focus_terminal(&self) {
        self.st.term().hwnd().focus();
    }

    fn paste(&self) -> Option<String> {
        qsa_win32::clipboard::text()
    }

    fn copy(&self, text: &str) {
        qsa_win32::clipboard::set_text(&text.replace('\n', "\r\n"));
    }

    fn beep(&self, error: bool) {
        qsa_win32::beep(error);
    }

    fn view(&self) -> qsa_ui::goldens::View {
        qsa_ui::native::window_view(self.hwnd())
    }
}

impl Drop for NativeView {
    fn drop(&mut self) {
        self.hwnd().destroy();
    }
}

/// Makes the window titled `title`, not shown, for a screen of `rows` by
/// `cols` at `zoom` times the console font's size; its menus, toolbar and
/// keypad send `tx` their commands, and its terminal tells `cbs`.
pub(super) fn build(
    title: &str,
    rows: usize,
    cols: usize,
    zoom: usize,
    tx: Sender<Cmd>,
    cbs: TermCallbacks,
) -> Box<dyn View> {
    let st = Rc::new(State {
        tx,
        fonts: RefCell::new(Vec::new()),
        images: RefCell::new(None),
        toolbar: Cell::new(None),
        status: Cell::new(None),
        term: RefCell::new(None),
        keypad: Cell::new(false),
        menu: RefCell::new(MenuState::default()),
    });
    let hwnd = Window::create(
        WindowOptions {
            title,
            size: None,
            menu: Some(menu(&MenuState::default())),
            owner: None,
            dialog_keys: false,
        },
        Rc::new(Handle(st.clone())),
    )
    .expect("the 5250 Display window can be made");
    let term = st.term();
    let TermCallbacks {
        key, click, hover, ..
    } = cbs;
    term.on_key(key);
    term.on_click(click);
    term.on_hover(hover);
    // The screen's own size at the zoom, in pixels for the window's DPI.
    let dpi = hwnd.dpi();
    let tw = scale((cols * GLYPH_W * zoom) as i32, dpi);
    let th = scale(((rows + 1) * GLYPH_H * zoom) as i32, dpi);
    let (bar, status) = st.chrome();
    hwnd.set_client_size(tw, bar + th + status);
    let r = hwnd.client_rect();
    st.layout(hwnd, r.width, r.height);
    Box::new(NativeView {
        st,
        owner: Native(hwnd),
    })
}
