// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The spooled file viewer on Windows: a window of the common controls
//! with the FLTK window's parts, behind the same [`View`]. The page is
//! drawn as FLTK draws it, in Courier Prime, on a surface in a panel that
//! scrolls both ways. Enter in the page number goes there, in Find finds;
//! Page Up and Page Down turn the page, Ctrl+Home and Ctrl+End go to the
//! first and last, F3 finds the next match, Ctrl+C copies the page's text
//! (in a field, Ctrl+C and Ctrl+Home and End are the field's).

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::OnceLock;

use qsa_print::font::{self as pfont, Face};
use qsa_ui::Owner;
use qsa_ui::chan::Sender;
use qsa_ui::native::Native;
use qsa_ui::statusbar::Status;
use qsa_win32::controls::{self, Combo};
use qsa_win32::metrics::scale;
use qsa_win32::{
    Accelerators, Canvas, Colour, Event, Font, Handler, Hwnd, Key, Rect, Reply, StatusBar, Window,
    WindowOptions, code, id,
};

use super::viewer::{Cmd, Drawn, H, PAD, View, W};

const FIRST: u16 = 100;
const PREVIOUS: u16 = 101;
const PAGE: u16 = 102;
const OF: u16 = 103;
const NEXT: u16 = 104;
const LAST: u16 = 105;
const ZOOM: u16 = 107;
const FIND: u16 = 109;
const FIND_NEXT: u16 = 110;
const PANEL: u16 = 111;
const AREA: u16 = 112;
const SAVE_PDF: u16 = 113;
const SAVE_TEXT: u16 = 114;
const PRINT: u16 = 115;
const COPY: u16 = 116;
const CANCEL: u16 = 117;
const CLOSE: u16 = 118;
const STATUS: u16 = 119;
/// Keys' commands.
const KEY_FIRST: u16 = 200;
const KEY_LAST: u16 = 201;
const KEY_PREVIOUS: u16 = 202;
const KEY_NEXT: u16 = 203;
const KEY_FIND_NEXT: u16 = 204;
const KEY_COPY: u16 = 205;

/// EN_SETFOCUS and EN_KILLFOCUS.
const EDIT_FOCUS: u16 = 0x0100;
const EDIT_BLUR: u16 = 0x0200;

/// The print faces' family, as their files name it.
const FAMILY: &str = "Courier Prime";

/// Makes the print faces ones the program can draw with, once.
fn add_faces() {
    static DONE: OnceLock<()> = OnceLock::new();
    DONE.get_or_init(|| {
        for face in [Face::Regular, Face::Bold, Face::Italic] {
            if !Font::add_private(face.bytes()) {
                crate::log!("viewer font: {face:?} was not taken");
            }
        }
    });
}

/// The keys of the page; in a field, the keys it has a use for are its.
fn keys(in_field: bool) -> Accelerators {
    let mut keys = vec![
        (Key::PageUp, KEY_PREVIOUS),
        (Key::PageDown, KEY_NEXT),
        (Key::Function(3), KEY_FIND_NEXT),
    ];
    if !in_field {
        keys.extend([
            (Key::CtrlHome, KEY_FIRST),
            (Key::CtrlEnd, KEY_LAST),
            (Key::Ctrl('c'), KEY_COPY),
        ]);
    }
    Accelerators::new(&keys)
}

struct State {
    tx: Sender<Cmd>,
    font: RefCell<Option<Font>>,
    /// The print fonts made, by face and size in pixels.
    print_fonts: RefCell<Vec<((Face, i32), Font)>>,
    drawn: RefCell<Drawn>,
    labels: Cell<Option<(Hwnd, Hwnd)>>,
    panel: Cell<Option<Hwnd>>,
    status: Cell<Option<StatusBar>>,
}

impl State {
    fn create(&self, w: Hwnd) {
        for (id, text) in [(FIRST, "&First"), (PREVIOUS, "&Previous")] {
            controls::button(w, id, text, false);
        }
        controls::edit(w, PAGE, false);
        controls::status_text(w, OF, "");
        for (id, text) in [(NEXT, "&Next"), (LAST, "&Last")] {
            controls::button(w, id, text, false);
        }
        let zl = controls::label(w, "&Zoom:");
        let zoom = Combo::drop_list(w, ZOOM);
        zoom.add("Fit Width");
        zoom.add("100 %");
        zoom.select(Some(0));
        let fl = controls::label(w, "F&ind:");
        self.labels.set(Some((zl, fl)));
        controls::edit(w, FIND, false);
        controls::button(w, FIND_NEXT, "Find Ne&xt", false);
        for (id, text) in [
            (SAVE_PDF, "Save as &PDF..."),
            (SAVE_TEXT, "Save as &Text..."),
            (PRINT, "P&rint..."),
            (COPY, "&Copy"),
            (CANCEL, "Cancel Reading"),
            (CLOSE, "Close"),
        ] {
            controls::button(w, id, text, false);
        }
        w.item(CANCEL).set_visible(false);
        self.status.set(Some(StatusBar::create(w, STATUS)));
        let font = Font::message(w.dpi());
        w.set_font_all(&font);
        *self.font.borrow_mut() = Some(font);
        qsa_win32::set_accelerators(w, keys(false));
    }

    fn layout(&self, w: Hwnd, width: i32, height: i32) {
        let s = |v: i32| scale(v, w.dpi());
        let (m, fh, bw, bh) = (s(8), s(21), s(75), s(23));
        let (Some(status), Some(panel), Some((zl, fl))) =
            (self.status.get(), self.panel.get(), self.labels.get())
        else {
            return;
        };
        status.place();
        let sh = status.height();
        status.set_parts(&[(width - s(260)).max(s(100)), -1]);
        let mut x = m;
        for id in [FIRST, PREVIOUS] {
            w.item(id).set_rect(Rect::new(x, m, bw, bh));
            x += bw + s(6);
        }
        w.item(PAGE).set_rect(Rect::new(x, m + s(1), s(48), fh));
        x += s(52);
        w.item(OF).set_rect(Rect::new(x, m + s(4), s(64), s(16)));
        x += s(66);
        for id in [NEXT, LAST] {
            w.item(id).set_rect(Rect::new(x, m, bw, bh));
            x += bw + s(6);
        }
        x += s(8);
        zl.set_rect(Rect::new(x, m + s(4), s(40), s(16)));
        x += s(40);
        w.item(ZOOM).set_rect(Rect::new(x, m, s(100), s(200)));
        x += s(108);
        fl.set_rect(Rect::new(x, m + s(4), s(34), s(16)));
        x += s(34);
        w.item(FIND).set_rect(Rect::new(
            x,
            m + s(1),
            (width - x - m - bw - s(6)).max(s(40)),
            fh,
        ));
        w.item(FIND_NEXT)
            .set_rect(Rect::new(width - m - bw, m, bw, bh));
        let sy = m + bh + s(8);
        let by = height - sh - s(8) - bh;
        panel.set_rect(Rect::new(0, sy, width, (by - s(8) - sy).max(s(60))));
        let mut bx = m;
        for (id, bw) in [
            (SAVE_PDF, s(100)),
            (SAVE_TEXT, s(100)),
            (PRINT, bw),
            (COPY, bw),
        ] {
            w.item(id).set_rect(Rect::new(bx, by, bw, bh));
            bx += bw + s(6);
        }
        w.item(CANCEL).set_rect(Rect::new(
            width - 2 * m - 2 * bw - s(30),
            by,
            bw + s(30),
            bh,
        ));
        w.item(CLOSE)
            .set_rect(Rect::new(width - m - bw, by, bw, bh));
        self.place_area();
    }

    /// The page surface sized for what is drawn, and the panel's ranges.
    fn place_area(&self) {
        let Some(panel) = self.panel.get() else {
            return;
        };
        let (w, h) = self.drawn.borrow().size();
        let client = panel.client_rect();
        let area = panel.item(AREA);
        area.set_rect(Rect::new(
            -panel.scroll_x(),
            -panel.scroll_pos(),
            w.max(client.width),
            h.max(client.height),
        ));
        panel.set_scroll_width(w);
        panel.set_scroll_height(h);
        // The ranges can take the bars away or bring them: the surface
        // fills what is left.
        let client = panel.client_rect();
        let r = area.client_rect();
        if r.width < client.width || r.height < client.height {
            area.set_rect(Rect::new(
                -panel.scroll_x(),
                -panel.scroll_pos(),
                w.max(client.width),
                h.max(client.height),
            ));
        }
        area.redraw();
    }

    /// The print font of `face` at `size` pixels, made once.
    fn print_font(&self, face: Face, size: i32, draw: impl FnOnce(&Font)) {
        let mut fonts = self.print_fonts.borrow_mut();
        if !fonts.iter().any(|(k, _)| *k == (face, size)) {
            let (bold, italic) = match face {
                Face::Regular => (false, false),
                Face::Bold => (true, false),
                Face::Italic => (false, true),
            };
            fonts.push(((face, size), Font::sized(FAMILY, size, bold, italic)));
        }
        if let Some((_, f)) = fonts.iter().find(|(k, _)| *k == (face, size)) {
            draw(f);
        }
    }

    /// Draws the page as FLTK's `draw_page` does.
    fn draw(&self, c: &mut Canvas) {
        c.fill(Colour::rgb(0xC8, 0xC8, 0xC8));
        let v = self.drawn.borrow();
        let Some(page) = &v.page else { return };
        let s = v.scale;
        let fit = qsa_print::pdf::fit(page, qsa_print::pdf::DEFAULT_MARGIN);
        let px = |t: f64| (t * s).round() as i32;
        let (ox, oy) = (PAD, PAD);
        let (pw, ph) = (px(f64::from(page.width)), px(f64::from(page.height)));
        c.rect(
            ox + 3,
            oy + 3,
            ox + 3 + pw,
            oy + 3 + ph,
            Colour::rgb(0xA0, 0xA0, 0xA0),
        );
        let border = Colour::rgb(0x82, 0x87, 0x90);
        c.rect(ox, oy, ox + pw, oy + ph, border);
        c.rect(
            ox + 1,
            oy + 1,
            ox + pw - 1,
            oy + ph - 1,
            Colour::rgb(0xFF, 0xFF, 0xFF),
        );
        for (i, m) in v.matches.iter().enumerate() {
            let colour = if Some(i) == v.current {
                Colour::rgb(0xFF, 0x96, 0x32)
            } else {
                Colour::rgb(0xFF, 0xE8, 0x5A)
            };
            for b in m {
                let (x, y) = (ox + px(fit.x(b.x)), oy + px(fit.y(b.y)));
                c.rect(
                    x,
                    y,
                    x + px(b.w * fit.scale).max(1),
                    y + px(b.h * fit.scale).max(1),
                    colour,
                );
            }
        }
        let clip = (ox, oy, ox + pw, oy + ph);
        let black = Colour::rgb(0, 0, 0);
        for run in &page.runs {
            let size = (pfont::em(run.pitch) * fit.scale * s).round().max(1.0) as i32;
            let base = oy + px(fit.y(f64::from(run.y) + pfont::baseline(run.height, run.pitch)));
            self.print_font(Face::of(run), size, |font| {
                let mut buf = [0u8; 4];
                for (i, ch) in run.text.chars().enumerate() {
                    if ch == ' ' {
                        continue;
                    }
                    let cx = ox + px(fit.x(f64::from(run.char_x(i))));
                    c.text_at(cx, base, ch.encode_utf8(&mut buf), font, black, clip);
                }
            });
            if run.underline {
                let (below, thick) = pfont::underline(run.pitch);
                let n = run.text.chars().count();
                let x0 = ox + px(fit.x(f64::from(run.x)));
                let x1 = ox + px(fit.x(f64::from(run.char_x(n))));
                let uy = base + px(below * fit.scale);
                c.rect(
                    x0,
                    uy,
                    x0 + (x1 - x0).max(1),
                    uy + px(thick * fit.scale).max(1),
                    black,
                );
            }
        }
    }
}

/// The panel's handler: it paints the page.
struct PanelHandler {
    st: Rc<State>,
}

impl Handler for PanelHandler {
    fn event(&self, _w: Hwnd, event: Event<'_>) -> Reply {
        let st = &self.st;
        match event {
            Event::Draw { id: AREA, canvas } => {
                st.draw(canvas);
                Reply::Handled
            }
            Event::Help => {
                crate::help::show(crate::help::topic::PRINTER_OUTPUT);
                Reply::Handled
            }
            _ => Reply::Default,
        }
    }
}

struct Handle(Rc<State>);

impl Handler for Handle {
    fn event(&self, w: Hwnd, event: Event<'_>) -> Reply {
        let st = &self.0;
        let send = |c: Cmd| st.tx.send(c);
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
                *size = (scale(560, w.dpi()), scale(360, w.dpi()));
                Reply::Handled
            }
            Event::Command {
                id: ZOOM,
                code: code::COMBO_SELECTION,
            } => {
                send(Cmd::Zoom);
                Reply::Handled
            }
            Event::Command {
                id: PAGE | FIND,
                code: code @ (EDIT_FOCUS | EDIT_BLUR),
            } => {
                qsa_win32::set_accelerators(w, keys(code == EDIT_FOCUS));
                Reply::Default
            }
            Event::Command {
                id,
                code: code::CLICKED | code::ACCELERATOR,
            } => {
                let focus = qsa_win32::focused();
                let c = match id {
                    FIRST | KEY_FIRST => Cmd::First,
                    PREVIOUS | KEY_PREVIOUS => Cmd::Previous,
                    NEXT | KEY_NEXT => Cmd::Next,
                    LAST | KEY_LAST => Cmd::Last,
                    FIND_NEXT | KEY_FIND_NEXT => Cmd::FindNext,
                    SAVE_PDF => Cmd::SavePdf,
                    SAVE_TEXT => Cmd::SaveText,
                    PRINT => Cmd::Print,
                    COPY | KEY_COPY => Cmd::Copy,
                    CANCEL => Cmd::Cancel,
                    CLOSE | id::CANCEL => Cmd::Close,
                    // Enter: in the page number it goes there, in Find it
                    // finds.
                    id::OK if focus == Some(w.item(PAGE)) => Cmd::GoTo,
                    id::OK if focus == Some(w.item(FIND)) => Cmd::Find,
                    id::OK => return Reply::Handled,
                    _ => return Reply::Default,
                };
                send(c);
                Reply::Handled
            }
            Event::Close => {
                send(Cmd::Close);
                Reply::Handled
            }
            Event::Help => {
                crate::help::show(crate::help::topic::PRINTER_OUTPUT);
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
}

impl View for NativeView {
    fn owner(&self) -> &dyn Owner {
        &self.owner
    }

    fn shown(&self) -> bool {
        self.hwnd().exists() && self.hwnd().visible()
    }

    fn show(&self, parent: Option<&dyn Owner>) {
        qsa_ui::native::centre(self.hwnd(), parent);
        self.hwnd().set_visible(true);
        self.hwnd().bring_to_front();
    }

    fn hide(&self) {
        self.hwnd().set_visible(false);
    }

    fn zoom(&self) -> usize {
        Combo::of(self.hwnd().item(ZOOM)).selected().unwrap_or(0)
    }

    fn set_zoom(&self, at: usize) {
        Combo::of(self.hwnd().item(ZOOM)).select(Some(at));
    }

    fn find(&self) -> String {
        self.hwnd().item(FIND).text()
    }

    fn set_find(&self, text: &str) {
        self.hwnd().item(FIND).set_text(text);
    }

    fn page_field(&self) -> String {
        self.hwnd().item(PAGE).text()
    }

    fn set_page_field(&self, page: &str, of: &str) {
        self.hwnd().item(PAGE).set_text(page);
        self.hwnd().item(OF).set_text(of);
    }

    fn area_width(&self) -> i32 {
        // As FLTK's: the panel less a scroll bar's width, whether one
        // shows or not, so that Fit Width does not change with it.
        self.st.panel.get().map_or(100, |p| {
            p.screen_rect().width - scale(4, p.dpi()) - scale(17, p.dpi())
        })
    }

    fn set_drawn(&self, drawn: Drawn) {
        *self.st.drawn.borrow_mut() = drawn;
        self.st.place_area();
    }

    fn scroll_top(&self) {
        if let Some(p) = self.st.panel.get() {
            p.scroll_to(0);
        }
    }

    fn set_saving(&self, on: bool) {
        for id in [SAVE_PDF, SAVE_TEXT, PRINT] {
            self.hwnd().item(id).set_enabled(on);
        }
    }

    fn set_cancel(&self, shown: bool) {
        self.hwnd().item(CANCEL).set_visible(shown);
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

    fn view(&self) -> qsa_ui::goldens::View {
        qsa_ui::native::window_view(self.hwnd())
    }
}

impl Drop for NativeView {
    fn drop(&mut self) {
        self.hwnd().destroy();
    }
}

/// Makes the viewer titled `title`, not shown; its controls send `tx`
/// their commands.
pub fn build(title: &str, tx: Sender<Cmd>) -> Box<dyn View> {
    add_faces();
    let st = Rc::new(State {
        tx,
        font: RefCell::new(None),
        print_fonts: RefCell::new(Vec::new()),
        drawn: RefCell::new(Drawn {
            scale: super::viewer::DPI / 1440.0,
            ..Drawn::default()
        }),
        labels: Cell::new(None),
        panel: Cell::new(None),
        status: Cell::new(None),
    });
    let dpi = qsa_win32::metrics::system_dpi();
    let hwnd = Window::create(
        WindowOptions {
            title,
            size: Some((scale(W, dpi), scale(H, dpi))),
            menu: None,
            owner: None,
            dialog_keys: true,
        },
        Rc::new(Handle(st.clone())),
    )
    .expect("the viewer window can be made");
    let panel = Window::panel_both_ways(hwnd, PANEL, Rc::new(PanelHandler { st: st.clone() }))
        .expect("the viewer's page panel can be made");
    controls::drawing(panel, AREA);
    st.panel.set(Some(panel));
    let r = hwnd.client_rect();
    st.layout(hwnd, r.width, r.height);
    Box::new(NativeView {
        st,
        owner: Native(hwnd),
    })
}
