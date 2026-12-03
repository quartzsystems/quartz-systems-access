// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The look on Windows, where every window is of the common controls and
//! draws in the desktop's own colours and Segoe UI: what is left to do is
//! to set the controls up and make the bundled Cascadia Mono, the face of
//! code and of the system's output, one the program can draw with.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

/// The colours the program sets itself rather than take from the desktop.
pub mod colors {
    /// A colour, red, green and blue.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Color(u8, u8, u8);

    impl Color {
        /// Red, green and blue.
        pub const fn to_rgb(self) -> (u8, u8, u8) {
            (self.0, self.1, self.2)
        }
    }

    /// Text.
    pub const TEXT: Color = Color(0x00, 0x00, 0x00);
    /// Text that is not a value (an SQL null): grey.
    pub const DISABLED_TEXT: Color = Color(0x8C, 0x8C, 0x8C);
    /// An error's text: red.
    pub const STATUS_ERROR: Color = Color(0xC0, 0x00, 0x00);
    /// Active, connected: green.
    pub const STATUS_ACTIVE: Color = Color(0x00, 0x80, 0x00);
    /// Quartz Systems' green, for the About box's rule.
    pub const QUARTZ_ACCENT: Color = Color(0x00, 0xD9, 0x92);
    /// The edge of a box drawn for a field: the task pane's open and close
    /// boxes.
    pub const FIELD_BORDER: Color = Color(0x7A, 0x7A, 0x7A);
    /// The light edge of a panel: the task pane's groups.
    pub const BORDER_LIGHT: Color = Color(0xDC, 0xDC, 0xDC);
    /// The band of a task pane group's title.
    pub const TASK_HEADER: Color = Color(0xE3, 0xE6, 0xF0);
    /// The task pane's rules.
    pub const TASK_RULE: Color = Color(0x2F, 0x5B, 0xC2);
    /// A task pane link's text.
    pub const LINK: Color = Color(0x1F, 0x4F, 0xCB);
    /// The bullet before a task pane link.
    pub const BULLET: Color = Color(0xA8, 0xAD, 0xB8);
}

/// The bundled faces: Cascadia Mono, regular and bold.
const FONTS: [(&str, &[u8]); 2] = [
    (
        "CascadiaMono-Regular.ttf",
        include_bytes!("../fonts/CascadiaMono-Regular.ttf"),
    ),
    (
        "CascadiaMono-Bold.ttf",
        include_bytes!("../fonts/CascadiaMono-Bold.ttf"),
    ),
];

static INIT: OnceLock<Result<(), String>> = OnceLock::new();

static HOVER: AtomicBool = AtomicBool::new(true);

/// Turns pointer-hover highlighting on or off. The common controls draw
/// their own; this only keeps the call the screenshot tests make.
pub fn set_hover_effects(on: bool) {
    HOVER.store(on, Ordering::Relaxed);
}

/// Whether pointer-hover highlighting is on.
pub fn hover_effects() -> bool {
    HOVER.load(Ordering::Relaxed)
}

/// Nothing to pin on Windows: GDI draws text the same way every run.
pub fn pin_font_rendering() {}

/// Sets up the common controls and the bundled faces. Call once, on the
/// UI thread, before making any window; further calls return the first
/// result. A face that would not load is reported, and is not fatal.
pub fn init() -> Result<(), String> {
    INIT.get_or_init(|| {
        crate::native::install();
        let failed: Vec<&str> = FONTS
            .iter()
            .filter(|(_, bytes)| !qsa_win32::Font::add_private(bytes))
            .map(|(file, _)| *file)
            .collect();
        if failed.is_empty() {
            Ok(())
        } else {
            Err(format!("not loaded: {}", failed.join(", ")))
        }
    })
    .clone()
}
