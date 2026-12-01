// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The QS/400 Access for Desktop look: scheme, colours, fonts, glyphs and widgets.
//!
//! Call [`theme::init`] once, after creating the FLTK app and before making
//! any widget.

#[cfg(not(windows))]
pub mod attention;
pub mod chan;
pub mod console;
#[cfg(not(windows))]
pub mod controls;
pub mod glyph;
pub mod goldens;
#[cfg(not(windows))]
pub mod groupbox;
pub mod inputbox;
pub mod keys;
pub mod listtable;
pub mod msgbox;
pub mod msgdetails;
#[cfg(windows)]
pub mod native;
pub mod owner;
#[cfg(not(windows))]
pub mod propdialog;
pub mod rt;
#[cfg(not(windows))]
pub mod sampler;
pub mod snapshot;
pub mod statusbar;
#[cfg(not(windows))]
pub mod tabs;
#[cfg(not(windows))]
pub mod taskpane;
pub mod terminal;
#[cfg_attr(windows, path = "theme_win.rs")]
pub mod theme;
#[cfg(not(windows))]
pub mod toolbar;

pub use glyph::Glyph;
pub use inputbox::InputBox;
#[cfg(not(windows))]
pub use listtable::ListTable;
pub use msgbox::MessageBox;
pub use owner::Owner;
#[cfg(not(windows))]
pub use propdialog::PropertyDialog;
pub use statusbar::Status;
#[cfg(not(windows))]
pub use statusbar::StatusBar;
#[cfg(not(windows))]
pub use tabs::Tabs;
#[cfg(not(windows))]
pub use taskpane::TaskPane;
#[cfg(not(windows))]
pub use toolbar::Toolbar;
