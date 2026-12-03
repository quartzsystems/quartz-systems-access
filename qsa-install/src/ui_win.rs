// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The installer's windows on Windows: the wizard as a window of the common
//! controls, with a white header band over its pages as Windows setups have
//! it, and the Uninstall and Repair dialog as a dialog of them.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use qsa_ui::Owner;
use qsa_ui::chan::Sender;
use qsa_ui::native::Native;
use qsa_win32::controls::{self, Progress};
use qsa_win32::metrics::scale;
use qsa_win32::{
    Colour, DialogTemplate, Event, Font, Handler, Hwnd, Rect, Reply, Window, WindowOptions, code,
    id,
};

use crate::manifest::Scope;
use crate::ui::{Act, Choices, H, HEADER_H, Texts, W, WizardView};

const HEADER: u16 = 100;
const WELCOME: u16 = 101;
const LICENCE: u16 = 102;
const ACCEPT: u16 = 103;
const DECLINE: u16 = 104;
const JUST_ME: u16 = 105;
const JUST_ME_NOTE: u16 = 106;
const ALL_USERS: u16 = 107;
const ALL_USERS_NOTE: u16 = 108;
const LOCATION_NOTE: u16 = 109;
const DIR: u16 = 110;
const BROWSE: u16 = 111;
const START_MENU: u16 = 112;
const DESKTOP: u16 = 113;
const ASSOC: u16 = 114;
const SUMMARY: u16 = 115;
const PROGRESS_TEXT: u16 = 116;
const FINISH: u16 = 117;
const LAUNCH: u16 = 118;
const BACK: u16 = 119;
const NEXT: u16 = 120;
const CANCEL: u16 = 121;

/// Each page's controls.
const PAGES: [&[u16]; 8] = [
    &[WELCOME],
    &[LICENCE, ACCEPT, DECLINE],
    &[JUST_ME, JUST_ME_NOTE, ALL_USERS, ALL_USERS_NOTE],
    &[LOCATION_NOTE, DIR, BROWSE],
    &[START_MENU, DESKTOP, ASSOC],
    &[SUMMARY],
    &[PROGRESS_TEXT],
    &[FINISH, LAUNCH],
];
/// The page the progress bar is on.
const PROGRESS_PAGE: usize = 6;

/// An edit control's text: its line ends are CR LF.
fn crlf(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\n', "\r\n")
}

struct State {
    tx: Sender<Act>,
    fonts: RefCell<Vec<Font>>,
    /// The header's title and subtitle.
    header: RefCell<(String, String)>,
    progress: Cell<Option<Progress>>,
    rule: Cell<Option<Hwnd>>,
    /// Set while the folder is set from here, so that it is not taken for
    /// typing.
    setting_dir: Cell<bool>,
}

impl State {
    fn create(&self, w: Hwnd, t: &Texts) {
        let dpi = w.dpi();
        controls::drawing(w, HEADER);
        controls::wrapped_text(w, WELCOME).set_text(&t.welcome);
        controls::text_view(w, LICENCE).set_text(&crlf(&t.licence));
        controls::radio_button(w, ACCEPT, "I &accept the licence terms", true);
        controls::radio_button(w, DECLINE, "I &do not accept the licence terms", false);
        controls::set_checked(w.item(DECLINE), true);
        controls::radio_button(w, JUST_ME, "&Just me", true);
        controls::wrapped_text(w, JUST_ME_NOTE).set_text(t.just_me);
        controls::radio_button(w, ALL_USERS, "&All users", false);
        controls::wrapped_text(w, ALL_USERS_NOTE).set_text(t.all_users);
        controls::wrapped_text(w, LOCATION_NOTE).set_text(
            "Setup will install QS/400 Access for Desktop in this folder. To use another, \
             type it or select Browse.",
        );
        controls::edit(w, DIR, false);
        controls::button(w, BROWSE, "B&rowse...", false);
        controls::check_box(w, START_MENU, &t.start_menu.replace('&', "&&"));
        controls::check_box(w, DESKTOP, "A shortcut on the &desktop");
        controls::check_box(
            w,
            ASSOC,
            "&Open .qsd, .qsp, .qkm, .qsm and .qdx files with QS/400 Access for Desktop",
        );
        controls::text_view(w, SUMMARY);
        controls::status_text(w, PROGRESS_TEXT, "Preparing");
        self.progress.set(Some(Progress::create(w)));
        controls::text_view(w, FINISH);
        controls::check_box(w, LAUNCH, "&Start QS/400 Access for Desktop");
        controls::set_checked(w.item(LAUNCH), true);
        self.rule.set(Some(controls::rule(w)));
        controls::button(w, BACK, "< &Back", false);
        controls::button(w, NEXT, "&Next >", true);
        controls::button(w, CANCEL, "Cancel", false);
        let font = Font::message(dpi);
        w.set_font_all(&font);
        *self.fonts.borrow_mut() = vec![font, Font::bold(dpi)];
    }

    fn layout(&self, w: Hwnd) {
        let s = |v: i32| scale(v, w.dpi());
        let (width, height) = (s(W), s(H));
        w.item(HEADER)
            .set_rect(Rect::new(0, 0, width, s(HEADER_H) + 1));
        let (px, py, pw, ph) = (
            s(24),
            s(HEADER_H + 14),
            s(W - 48),
            s(H - HEADER_H - 14 - 56),
        );
        let r = |id: u16, x: i32, y: i32, cw: i32, ch: i32| {
            w.item(id).set_rect(Rect::new(px + x, py + y, cw, ch));
        };
        r(WELCOME, 0, 0, pw, ph);
        r(LICENCE, 0, 0, pw, ph - s(54));
        r(ACCEPT, 0, ph - s(46), pw, s(20));
        r(DECLINE, 0, ph - s(24), pw, s(20));
        r(JUST_ME, 0, 0, pw, s(20));
        r(JUST_ME_NOTE, s(20), s(22), pw - s(20), s(34));
        r(ALL_USERS, 0, s(66), pw, s(20));
        r(ALL_USERS_NOTE, s(20), s(88), pw - s(20), s(34));
        r(LOCATION_NOTE, 0, 0, pw, s(34));
        let (bw, bh) = (s(75), s(23));
        r(DIR, 0, s(44), pw - bw - s(8), s(21));
        r(BROWSE, pw - bw, s(43), bw, bh);
        r(START_MENU, 0, 0, pw, s(20));
        r(DESKTOP, 0, s(26), pw, s(20));
        r(ASSOC, 0, s(52), pw, s(20));
        r(SUMMARY, 0, 0, pw, ph);
        r(PROGRESS_TEXT, 0, s(10), pw, s(18));
        if let Some(p) = self.progress.get() {
            p.hwnd().set_rect(Rect::new(px, py + s(36), pw, s(18)));
        }
        r(FINISH, 0, 0, pw, ph - s(30));
        r(LAUNCH, 0, ph - s(22), pw, s(20));
        if let Some(rule) = self.rule.get() {
            rule.set_rect(Rect::new(0, height - s(46), width, s(2)));
        }
        let by = height - s(12) - bh;
        w.item(BACK)
            .set_rect(Rect::new(width - s(12) - 3 * bw - s(24), by, bw, bh));
        w.item(NEXT)
            .set_rect(Rect::new(width - s(12) - 2 * bw - s(12), by, bw, bh));
        w.item(CANCEL)
            .set_rect(Rect::new(width - s(12) - bw, by, bw, bh));
    }

    fn show_page(&self, w: Hwnd, page: usize) {
        for (i, ids) in PAGES.iter().enumerate() {
            for id in *ids {
                w.item(*id).set_visible(i == page);
            }
        }
        if let Some(p) = self.progress.get() {
            p.hwnd().set_visible(page == PROGRESS_PAGE);
        }
    }
}

struct Handle(Rc<State>, Rc<Texts>);

impl Handler for Handle {
    fn event(&self, w: Hwnd, event: Event<'_>) -> Reply {
        let st = &self.0;
        match event {
            Event::Create => {
                st.create(w, &self.1);
                Reply::Default
            }
            Event::Draw { id: HEADER, canvas } => {
                let dpi = w.dpi();
                let s = |v: i32| scale(v, dpi);
                let width = canvas.width();
                canvas.fill(Colour::window());
                let (title, subtitle) = st.header.borrow().clone();
                let fonts = st.fonts.borrow();
                if let [font, bold] = fonts.as_slice() {
                    canvas.text(
                        (s(16), s(10), width - s(64), s(28)),
                        &title,
                        bold,
                        Colour::window_text(),
                        false,
                    );
                    canvas.text(
                        (s(30), s(29), width - s(64), s(HEADER_H)),
                        &subtitle,
                        font,
                        Colour::window_text(),
                        true,
                    );
                }
                canvas.program_icon(width - s(48), s(13), s(32));
                let h = canvas.height();
                canvas.rect(0, h - 1, width, h, Colour::rgb(0xA0, 0xA0, 0xA0));
                Reply::Handled
            }
            Event::Command {
                id: DIR,
                code: code::EDIT_CHANGE,
            } => {
                if !st.setting_dir.get() {
                    st.tx.send(Act::DirEdited);
                }
                Reply::Handled
            }
            Event::Command {
                id,
                code: code::CLICKED,
            } => {
                let a = match id {
                    BACK => Act::Back,
                    NEXT | id::OK => Act::Next,
                    CANCEL | id::CANCEL => Act::Cancel,
                    ACCEPT => Act::Accept(true),
                    DECLINE => Act::Accept(false),
                    JUST_ME => Act::Scope(Scope::User),
                    ALL_USERS => Act::Scope(Scope::Machine),
                    BROWSE => Act::Browse,
                    _ => return Reply::Default,
                };
                st.tx.send(a);
                Reply::Handled
            }
            Event::Close => {
                st.tx.send(Act::Cancel);
                Reply::Handled
            }
            _ => Reply::Default,
        }
    }
}

struct NativeWizard {
    st: Rc<State>,
    owner: Native,
}

impl NativeWizard {
    fn hwnd(&self) -> Hwnd {
        self.owner.0
    }

    fn checked(&self, id: u16) -> bool {
        controls::checked(self.hwnd().item(id))
    }
}

impl WizardView for NativeWizard {
    fn owner(&self) -> &dyn Owner {
        &self.owner
    }

    fn shown(&self) -> bool {
        self.hwnd().exists() && self.hwnd().visible()
    }

    fn show(&self) {
        qsa_ui::native::centre(self.hwnd(), None);
        self.hwnd().set_visible(true);
        self.hwnd().bring_to_front();
    }

    fn hide(&self) {
        self.hwnd().set_visible(false);
    }

    fn title(&self) -> String {
        self.hwnd().text()
    }

    fn set_page(
        &self,
        i: usize,
        title: &str,
        subtitle: &str,
        back: bool,
        next: &str,
        next_on: bool,
        cancel: bool,
    ) {
        let w = self.hwnd();
        *self.st.header.borrow_mut() = (title.to_owned(), subtitle.to_owned());
        w.item(HEADER).redraw();
        self.st.show_page(w, i);
        w.item(BACK).set_enabled(back);
        let next = match next {
            "Next >" => "&Next >",
            "Install" => "&Install",
            "Finish" => "&Finish",
            other => other,
        };
        w.item(NEXT).set_text(next);
        w.item(NEXT).set_enabled(next_on);
        w.item(CANCEL).set_visible(cancel);
    }

    fn set_header_title(&self, title: &str) {
        self.st.header.borrow_mut().0 = title.to_owned();
        self.hwnd().item(HEADER).redraw();
    }

    fn set_next_enabled(&self, on: bool) {
        self.hwnd().item(NEXT).set_enabled(on);
    }

    fn choices(&self) -> Choices {
        Choices {
            accepted: self.checked(ACCEPT),
            all_users: self.checked(ALL_USERS),
            dir: self.hwnd().item(DIR).text(),
            start_menu: self.checked(START_MENU),
            desktop: self.checked(DESKTOP),
            assoc: self.checked(ASSOC),
            launch: self.checked(LAUNCH),
        }
    }

    fn set_choices(&self, c: &Choices) {
        let w = self.hwnd();
        controls::set_checked(w.item(ALL_USERS), c.all_users);
        controls::set_checked(w.item(JUST_ME), !c.all_users);
        self.set_dir(&c.dir);
        controls::set_checked(w.item(START_MENU), c.start_menu);
        controls::set_checked(w.item(DESKTOP), c.desktop);
        controls::set_checked(w.item(ASSOC), c.assoc);
    }

    fn set_dir(&self, dir: &str) {
        self.st.setting_dir.set(true);
        self.hwnd().item(DIR).set_text(dir);
        self.st.setting_dir.set(false);
    }

    fn set_summary(&self, text: &str) {
        self.hwnd().item(SUMMARY).set_text(&crlf(text));
    }

    fn set_progress(&self, fraction: f32, text: &str) {
        if let Some(p) = self.st.progress.get() {
            p.set_percent((fraction.clamp(0.0, 1.0) * 100.0).round() as u32);
        }
        self.hwnd().item(PROGRESS_TEXT).set_text(text);
    }

    fn set_finish(&self, text: &str, launch: bool) {
        let w = self.hwnd();
        w.item(FINISH).set_text(&crlf(text));
        if !launch {
            controls::set_checked(w.item(LAUNCH), false);
            w.item(LAUNCH).set_visible(false);
        }
    }

    fn view(&self) -> qsa_ui::goldens::View {
        qsa_ui::native::window_view(self.hwnd())
    }
}

impl Drop for NativeWizard {
    fn drop(&mut self) {
        self.hwnd().destroy();
    }
}

/// Makes the wizard, not shown, with the pages' texts `t`; its controls
/// send `tx` what they ask for.
pub(crate) fn build(t: &Texts, tx: Sender<Act>) -> Box<dyn WizardView> {
    let st = Rc::new(State {
        tx,
        fonts: RefCell::new(Vec::new()),
        header: RefCell::new((String::new(), String::new())),
        progress: Cell::new(None),
        rule: Cell::new(None),
        setting_dir: Cell::new(false),
    });
    let texts = Rc::new(t.clone());
    let hwnd = Window::create(
        WindowOptions {
            title: &t.title,
            size: None,
            menu: None,
            owner: None,
            dialog_keys: true,
        },
        Rc::new(Handle(st.clone(), texts)),
    )
    .expect("the Setup window can be made");
    hwnd.set_fixed_size();
    let dpi = hwnd.dpi();
    hwnd.set_client_size(scale(W, dpi), scale(H, dpi));
    st.layout(hwnd);
    Box::new(NativeWizard {
        st,
        owner: Native(hwnd),
    })
}

const REMOVE_SETTINGS: u16 = 100;
const ICON: u16 = 101;

/// A horizontal length of the FLTK dialog, in pixels at 96 DPI, as dialog
/// units of the message font (Segoe UI 9 pt: a dialog unit is 7/4 pixels
/// across and 15/8 down), rounded.
const fn dx(px: i32) -> i16 {
    ((px * 8 + 7) / 14) as i16
}

/// A vertical length of the FLTK dialog, in pixels, as dialog units.
const fn dy(px: i32) -> i16 {
    ((px * 16 + 15) / 30) as i16
}

/// The Uninstall (or Repair) dialog, saying `text`: laid out as the FLTK
/// one is (`ui::build_uninstall_with`), in its pixels turned into dialog
/// units.
fn uninstall_template(title: &str, text: &str, repair: bool) -> DialogTemplate {
    let (w, h, m) = (440, 232, 14);
    let (bw, bh) = (75, 23);
    // The text beside the 32-pixel icon; FLTK draws it 3 pixels in.
    let x = m + 32 + 12;
    let tw = w - 3 * m - 32;
    let inset = 3;
    let by = h - m - bh;
    let mut t = DialogTemplate::new(title, dx(w), dy(h))
        .icon(ICON, dx(m), dy(m))
        .label(
            dx(x + inset),
            dy(m + inset),
            dx(tw - 2 * inset),
            dy(110 - inset),
            &qsa_ui::native::literal(text),
        );
    if !repair {
        t = t.check_box(
            REMOVE_SETTINGS,
            dx(x),
            dy(by - 34),
            dx(tw),
            dy(20),
            "Also &remove my settings",
        );
    }
    t.default_button(
        id::OK,
        dx(w - m - 2 * bw - 6),
        dy(by),
        dx(bw),
        dy(bh),
        if repair { "&Repair" } else { "&Uninstall" },
    )
    .button(id::CANCEL, dx(w - m - bw), dy(by), dx(bw), dy(bh), "Cancel")
}

/// The dialog's handler: whether Also remove my settings was ticked when
/// it closed.
struct Uninstall {
    remove_settings: Cell<bool>,
}

impl Handler for Uninstall {
    fn event(&self, d: Hwnd, event: Event<'_>) -> Reply {
        match event {
            Event::InitDialog => {
                d.item(ICON).show_program_icon();
                Reply::Default
            }
            Event::Command {
                id: id::OK,
                code: code::CLICKED,
            } => {
                self.remove_settings
                    .set(controls::checked(d.item(REMOVE_SETTINGS)));
                d.end_dialog(id::OK);
                Reply::Handled
            }
            _ => Reply::Default,
        }
    }
}

/// Asks to confirm an uninstall (or repair) with `text`. `Some(remove
/// settings)` to go ahead.
pub(crate) fn confirm_uninstall(title: &str, text: &str, repair: bool) -> Option<bool> {
    let h = Rc::new(Uninstall {
        remove_settings: Cell::new(false),
    });
    let r = qsa_ui::native::modal(&uninstall_template(title, text, repair), None, h.clone());
    (r == id::OK).then(|| h.remove_settings.get())
}

/// The dialog as a screenshot view.
pub(crate) fn uninstall_view(title: &str, text: &str, repair: bool) -> qsa_ui::goldens::View {
    let t = uninstall_template(title, text, repair);
    let h = Rc::new(Uninstall {
        remove_settings: Cell::new(false),
    });
    qsa_ui::goldens::View::image(move || qsa_ui::native::capture_modal(&t, h))
}
