// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The About box. It carries the single use of the Quartz accent: a thin
//! rule under the product name. On Windows it is a dialog of the common
//! controls ([`native`]); elsewhere it is drawn with FLTK ([`build`]).

#[cfg(not(windows))]
use fltk::draw;
#[cfg(not(windows))]
use fltk::enums::Align;
#[cfg(not(windows))]
use fltk::frame::Frame;
#[cfg(not(windows))]
use fltk::prelude::*;
#[cfg(not(windows))]
use fltk::widget::Widget;
#[cfg(not(windows))]
use fltk::window::Window;
use qsa_ui::Owner;
#[cfg(not(windows))]
use qsa_ui::controls;
#[cfg(not(windows))]
use qsa_ui::glyph::{self, Glyph, Size};
#[cfg(not(windows))]
use qsa_ui::propdialog::center_on;
#[cfg(not(windows))]
use qsa_ui::theme;
#[cfg(not(windows))]
use qsa_ui::theme::colors;

#[cfg(not(windows))]
use crate::PRODUCT;
use crate::VERSION;

/// Width of the About box.
pub const W: i32 = 420;
/// Height of the About box.
pub const H: i32 = 200;

#[cfg(not(windows))]
/// Builds the About box. It is not shown.
pub fn build() -> Window {
    let mut win = Window::new(0, 0, W, H, None);
    crate::help::attach(&mut win, crate::help::topic::GETTING_STARTED);
    win.set_label(&format!("About {PRODUCT}"));
    win.set_color(colors::FACE);
    win.make_modal(true);

    let mut icon = Frame::new(16, 16, 32, 32, None);
    icon.set_image(Some(glyph::image(Glyph::System, Size::Large)));

    let x = 64;
    let mut title = Frame::new(x, 16, W - x - 16, 20, None);
    title.set_label(PRODUCT);
    title.set_label_font(theme::UI_FONT_BOLD);
    title.set_label_size(14);
    title.set_align(Align::Left | Align::Inside);

    let mut rule = Widget::new(x, 40, W - x - 16, 2, None);
    rule.draw(|r| draw::draw_rect_fill(r.x(), r.y(), r.w(), r.h(), colors::QUARTZ_ACCENT));

    let mut y = 50;
    for l in lines() {
        let mut f = controls::label(x, y, W - x - 16, 18, &l);
        f.set_label_size(theme::UI_SIZE);
        y += 18;
    }

    let mut ok = controls::default_button(
        W - 16 - theme::BUTTON_W,
        H - 12 - theme::BUTTON_H,
        theme::BUTTON_W,
        theme::BUTTON_H,
        "OK",
    );
    win.end();
    let mut w = win.clone();
    ok.set_callback(move |_| w.hide());
    win
}

/// The lines under the product name.
fn lines() -> [String; 3] {
    [
        format!("Version {VERSION}"),
        "Quartz Systems".to_owned(),
        "Copyright (C) 2026 Quartz Systems. Some rights reserved.".to_owned(),
    ]
}

/// The About box as a screenshot view: on Windows the dialog of the common
/// controls, elsewhere the FLTK window.
pub fn view() -> qsa_ui::goldens::View {
    #[cfg(windows)]
    {
        native::view()
    }
    #[cfg(not(windows))]
    {
        build().into()
    }
}

/// Shows the About box and waits until it is closed.
#[cfg(windows)]
pub fn show(parent: Option<&dyn Owner>) {
    native::show(parent);
}

/// Shows the About box and waits until it is closed.
#[cfg(not(windows))]
pub fn show(parent: Option<&dyn Owner>) {
    let mut win = build();
    center_on(&mut win, parent);
    win.show();
    while win.shown() {
        qsa_ui::rt::wait();
    }
}

/// The About box on Windows: the system glyph the FLTK box shows, the
/// product name in the heading font over the accent rule, the lines, and
/// OK.
#[cfg(windows)]
mod native {
    use std::cell::RefCell;
    use std::rc::Rc;

    use qsa_glyph::Glyph;
    use qsa_ui::Owner;
    use qsa_win32::units::{BUTTON_HEIGHT, BUTTON_WIDTH, MARGIN, TEXT_HEIGHT};
    use qsa_win32::{
        Colour, DialogTemplate, Event, Font, Handler, Hwnd, ImageList, Rect, Reply, id, metrics,
    };

    use crate::PRODUCT;

    const ICON: u16 = 100;
    const TITLE: u16 = 101;
    const RULE: u16 = 102;

    fn template() -> DialogTemplate {
        let (w, h) = (240, 100);
        let x = 38;
        let tw = w - x - MARGIN;
        let mut t = DialogTemplate::new(&format!("About {PRODUCT}"), w, h)
            .rule(ICON, 9, 9, 20, 20)
            .value(TITLE, x, 9, tw, 12, PRODUCT)
            .rule(RULE, x, 23, tw, 1);
        let mut y = 29;
        for l in super::lines() {
            t = t.value(0xFFFF, x, y, tw, TEXT_HEIGHT, &l);
            y += TEXT_HEIGHT + 2;
        }
        t.default_button(
            id::OK,
            w - MARGIN - BUTTON_WIDTH,
            h - MARGIN - BUTTON_HEIGHT,
            BUTTON_WIDTH,
            BUTTON_HEIGHT,
            "OK",
        )
    }

    /// The side of the glyph, in pixels at 96 DPI: the FLTK box's large
    /// glyph.
    const GLYPH_SIZE: i32 = 32;

    /// The dialog's handler; it keeps the heading font and the glyph while
    /// the dialog is open.
    #[derive(Default)]
    struct About {
        heading: RefCell<Option<Font>>,
        glyph: RefCell<Option<ImageList>>,
    }

    impl Handler for About {
        fn event(&self, dialog: Hwnd, event: Event<'_>) -> Reply {
            match event {
                Event::InitDialog => {
                    // The glyph is drawn at its own size in pixels, where
                    // the template puts its top left corner.
                    let size = metrics::scale(GLYPH_SIZE, dialog.dpi());
                    let mut list = ImageList::new(size);
                    let _ = list.add(&qsa_glyph::rgba_px(Glyph::System, size as usize));
                    *self.glyph.borrow_mut() = Some(list);
                    let at = dialog.dialog_units(Rect::new(9, 9, 0, 0));
                    dialog
                        .item(ICON)
                        .set_rect(Rect::new(at.x, at.y, size, size));
                    let font = Font::heading(dialog.dpi());
                    dialog.item(TITLE).set_font(&font);
                    *self.heading.borrow_mut() = Some(font);
                    Reply::Default
                }
                Event::Draw { id: ICON, canvas } => {
                    canvas.fill(metrics::face());
                    if let Some(list) = &*self.glyph.borrow() {
                        canvas.image(list, 0, 0, 0);
                    }
                    Reply::Handled
                }
                Event::Draw { id: RULE, canvas } => {
                    let (r, g, b) = qsa_ui::theme::colors::QUARTZ_ACCENT.to_rgb();
                    canvas.fill(metrics::chosen(Colour::rgb(r, g, b)));
                    Reply::Handled
                }
                Event::Help => {
                    crate::help::show(crate::help::topic::GETTING_STARTED);
                    Reply::Handled
                }
                _ => Reply::Default,
            }
        }
    }

    pub fn show(parent: Option<&dyn Owner>) {
        qsa_ui::native::modal(&template(), parent, Rc::new(About::default()));
    }

    pub fn view() -> qsa_ui::goldens::View {
        qsa_ui::goldens::View::image(|| {
            qsa_ui::native::capture_modal(&template(), Rc::new(About::default()))
        })
    }
}
