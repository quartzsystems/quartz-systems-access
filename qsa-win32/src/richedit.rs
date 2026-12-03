// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The rich edit control, as a log pane: `RICHEDIT50W`, read-only, with a
//! colour for each line and a limit on how many lines it keeps.
//!
//! Lines are added at the end. If the pane is showing its end it follows
//! what is added; if the user has scrolled up to read, it stays where it
//! is. When it holds more lines than its limit the oldest are removed.

use windows::Win32::UI::Controls::RichEdit::{
    CFE_AUTOCOLOR, CFE_BOLD, CFE_EFFECTS, CFM_BOLD, CFM_COLOR, CHARFORMATW, CHARRANGE,
    EM_EXLIMITTEXT, EM_EXSETSEL, EM_SETCHARFORMAT, MSFTEDIT_CLASS, SCF_SELECTION,
};
use windows::Win32::UI::Controls::{
    EM_GETFIRSTVISIBLELINE, EM_GETLINECOUNT, EM_LINEINDEX, EM_LINESCROLL, EM_REPLACESEL,
};
use windows::Win32::UI::WindowsAndMessaging::{
    ES_AUTOVSCROLL, ES_MULTILINE, ES_NOHIDESEL, ES_READONLY, GetScrollInfo, SB_BOTTOM, SB_VERT,
    SCROLLINFO, SIF_ALL, WM_GETTEXTLENGTH, WM_SETREDRAW, WM_VSCROLL, WS_EX_CLIENTEDGE, WS_TABSTOP,
    WS_VSCROLL,
};

use crate::util::wide;
use crate::window::{Colour, Hwnd, Window};

/// The most text the pane takes, in characters. Far more than the line
/// limit lets it reach; the control's own default is too small for a log.
const TEXT_LIMIT: usize = 16 * 1024 * 1024;

/// A read-only rich edit control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RichEdit(Hwnd);

/// A run of a document's text and how it looks. A carriage return in the
/// text ends a paragraph.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    /// In the program's fixed-pitch face.
    pub mono: bool,
    /// A link: in the link colour, underlined, and reported when clicked
    /// ([`crate::Event::Link`]).
    pub link: bool,
    /// Its size in points; `None` for the control's own.
    pub points: Option<u32>,
    /// The tab stops of its paragraph, in twips from the left; with any,
    /// a line the paragraph wraps onto starts at the last. Every run of a
    /// paragraph has the same.
    pub tabs: Vec<u32>,
}

impl RichEdit {
    /// The styles of a log pane.
    pub(crate) const STYLE: u32 = (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL | ES_NOHIDESEL)
        as u32
        | WS_VSCROLL.0
        | WS_TABSTOP.0;

    /// Makes a log pane in `parent`.
    pub fn create(parent: Hwnd, id: u16) -> RichEdit {
        let pane = Window::control(
            parent,
            MSFTEDIT_CLASS,
            "",
            RichEdit::STYLE,
            WS_EX_CLIENTEDGE.0,
            id,
        );
        RichEdit::of(pane)
    }

    /// A rich edit control that is already there.
    pub fn of(control: Hwnd) -> RichEdit {
        control.send(EM_EXLIMITTEXT, 0, TEXT_LIMIT as isize);
        RichEdit(control)
    }

    /// The control.
    pub fn hwnd(self) -> Hwnd {
        self.0
    }

    /// How many lines the pane holds. An empty pane has one, empty, line.
    pub fn line_count(self) -> usize {
        self.0.send(EM_GETLINECOUNT, 0, 0).max(1) as usize
    }

    /// The whole text, each line ended by a carriage return and a line
    /// feed, as a Windows text file has them.
    pub fn text(self) -> String {
        self.0.text()
    }

    /// Whether the pane is showing its end, or has nothing to scroll.
    pub fn at_end(self) -> bool {
        let mut info = SCROLLINFO {
            cbSize: size_of::<SCROLLINFO>() as u32,
            fMask: SIF_ALL,
            ..SCROLLINFO::default()
        };
        // SAFETY: `info` has its size and mask filled in and is valid for
        // the call to fill.
        if unsafe { GetScrollInfo(self.0.0, SB_VERT, &mut info) }.is_err() {
            return true;
        }
        // The thumb is one page long; it is at the end when its far edge
        // has reached the range's. A line of slack covers a partly shown
        // last line.
        info.nPos + info.nPage as i32 + 4 >= info.nMax
    }

    /// Scrolls to the end.
    pub fn scroll_to_end(self) {
        self.0.send(WM_VSCROLL, SB_BOTTOM.0 as usize, 0);
    }

    /// Puts the caret, and so the next text, at the end.
    fn select_end(self) {
        let length = self.0.send(WM_GETTEXTLENGTH, 0, 0) as i32;
        let mut range = CHARRANGE {
            cpMin: length,
            cpMax: length,
        };
        // The structure is valid for the length of the call.
        self.0.send(EM_EXSETSEL, 0, (&raw mut range) as isize);
    }

    /// Adds lines at the end, each in its colour or, with `None`, in the
    /// control's own, and then removes the oldest lines beyond `limit`.
    /// The pane follows its end if it was showing it, and otherwise goes
    /// on showing the lines it was showing.
    pub fn append(self, lines: &[(String, Option<Colour>)], limit: usize) {
        if lines.is_empty() {
            return;
        }
        let follow = self.at_end();
        let first_visible = self.0.send(EM_GETFIRSTVISIBLELINE, 0, 0).max(0);
        // Nothing is drawn until everything has been done, so that the
        // pane does not jump about on the way.
        self.0.send(WM_SETREDRAW, 0, 0);
        for (text, colour) in lines {
            self.select_end();
            let mut format = CHARFORMATW {
                cbSize: size_of::<CHARFORMATW>() as u32,
                dwMask: CFM_COLOR,
                ..CHARFORMATW::default()
            };
            match colour {
                Some(colour) => format.crTextColor = colour.colorref(),
                None => format.dwEffects = CFE_EFFECTS(CFE_AUTOCOLOR.0),
            }
            // The structure is valid for the length of the call, and sets
            // the colour of what is typed at the caret next.
            self.0.send(
                EM_SETCHARFORMAT,
                SCF_SELECTION as usize,
                (&raw mut format) as isize,
            );
            let line = wide(&format!("{text}\r\n"));
            // The text is terminated UTF-16 that outlives the call. Zero
            // means the change cannot be undone, which a log has no use
            // for.
            self.0.send(EM_REPLACESEL, 0, line.as_ptr() as isize);
        }

        // The last line is the empty one after the final line ending.
        let held = self.line_count().saturating_sub(1);
        let removed = held.saturating_sub(limit);
        if removed > 0 {
            let end = self.0.send(EM_LINEINDEX, removed, 0) as i32;
            let mut range = CHARRANGE {
                cpMin: 0,
                cpMax: end,
            };
            self.0.send(EM_EXSETSEL, 0, (&raw mut range) as isize);
            // The control is read-only to the user, not to this.
            let nothing = wide("");
            self.0.send(EM_REPLACESEL, 0, nothing.as_ptr() as isize);
            self.select_end();
        }

        if follow {
            self.scroll_to_end();
        } else {
            // Back to the line that was at the top, which is now
            // `removed` lines higher up.
            let wanted = (first_visible - removed as isize).max(0);
            let now = self.0.send(EM_GETFIRSTVISIBLELINE, 0, 0).max(0);
            self.0.send(EM_LINESCROLL, 0, wanted - now);
        }
        self.0.send(WM_SETREDRAW, 1, 0);
        self.0.redraw();
    }

    /// Replaces the text with `pieces`, each bold or not, in the control's
    /// own colour, and shows the start. For a document read in a dialog,
    /// such as a message's sections under their headings; the text is the
    /// pieces as given, so each brings its own line endings.
    pub fn set_document(self, pieces: &[(&str, bool)]) {
        self.0.send(WM_SETREDRAW, 0, 0);
        self.clear();
        for (text, bold) in pieces {
            self.select_end();
            let mut format = CHARFORMATW {
                cbSize: size_of::<CHARFORMATW>() as u32,
                dwMask: CFM_COLOR | CFM_BOLD,
                dwEffects: CFE_EFFECTS(CFE_AUTOCOLOR.0 | if *bold { CFE_BOLD.0 } else { 0 }),
                ..CHARFORMATW::default()
            };
            // As in `append`.
            self.0.send(
                EM_SETCHARFORMAT,
                SCF_SELECTION as usize,
                (&raw mut format) as isize,
            );
            // A rich edit control ends a paragraph with a carriage return.
            let piece = wide(&text.replace("\r\n", "\n").replace('\n', "\r"));
            self.0.send(EM_REPLACESEL, 0, piece.as_ptr() as isize);
        }
        let mut start = CHARRANGE { cpMin: 0, cpMax: 0 };
        self.0.send(EM_EXSETSEL, 0, (&raw mut start) as isize);
        let now = self.0.send(EM_GETFIRSTVISIBLELINE, 0, 0).max(0);
        self.0.send(EM_LINESCROLL, 0, -now);
        self.0.send(WM_SETREDRAW, 1, 0);
        self.0.redraw();
    }

    /// Replaces the text with `runs` and shows the start. Positions in the
    /// document are UTF-16 units of the runs' text as given, a paragraph's
    /// end one unit.
    pub fn set_runs(self, runs: &[Run], mono_face: &str) {
        use windows::Win32::UI::Controls::RichEdit::{
            CFE_ITALIC, CFE_LINK, CFE_UNDERLINE, CFM_FACE, CFM_ITALIC, CFM_LINK, CFM_SIZE,
            CFM_UNDERLINE, EM_SETEVENTMASK, ENM_LINK,
        };
        self.0.send(EM_SETEVENTMASK, 0, ENM_LINK as isize);
        self.0.send(WM_SETREDRAW, 0, 0);
        self.clear();
        let base = crate::font::message_face_and_points();
        for run in runs {
            self.select_end();
            let mut effects = 0;
            if run.bold {
                effects |= CFE_BOLD.0;
            }
            if run.italic {
                effects |= CFE_ITALIC.0;
            }
            if run.link {
                effects |= CFE_LINK.0 | CFE_UNDERLINE.0;
            } else {
                effects |= CFE_AUTOCOLOR.0;
            }
            let mut format = CHARFORMATW {
                cbSize: size_of::<CHARFORMATW>() as u32,
                dwMask: CFM_COLOR
                    | CFM_BOLD
                    | CFM_ITALIC
                    | CFM_LINK
                    | CFM_UNDERLINE
                    | CFM_SIZE
                    | CFM_FACE,
                dwEffects: CFE_EFFECTS(effects),
                // Twips: twenty to the point.
                yHeight: i32::from(run.points.map_or(base.1, |p| p as u16)) * 20,
                crTextColor: if run.link {
                    crate::Colour::rgb(0x00, 0x66, 0xCC).colorref()
                } else {
                    Default::default()
                },
                ..CHARFORMATW::default()
            };
            let face = if run.mono { mono_face } else { base.0.as_str() };
            for (slot, unit) in format.szFaceName.iter_mut().zip(face.encode_utf16()) {
                *slot = unit;
            }
            // The format is set on the text once it is in: the control
            // drops a link's effects from the place text is typed at, so
            // that typing after a link does not go on with it.
            let start = self.selection_start();
            self.set_tabs(&run.tabs);
            let piece = wide(&run.text);
            self.0.send(EM_REPLACESEL, 0, piece.as_ptr() as isize);
            let end = self.selection_start();
            self.select(start, end);
            // As in `append`.
            self.0.send(
                EM_SETCHARFORMAT,
                SCF_SELECTION as usize,
                (&raw mut format) as isize,
            );
        }
        self.select(0, 0);
        self.scroll_to_line(0);
        self.0.send(WM_SETREDRAW, 1, 0);
        self.0.redraw();
    }

    /// Replaces the text with the RTF document `rtf`, which is ASCII (any
    /// other character written `\uN?`), and shows the start. Clicks on
    /// links set with [`RichEdit::set_link`] are reported.
    pub fn set_rtf(self, rtf: &str) {
        use windows::Win32::UI::Controls::RichEdit::{
            EM_SETEVENTMASK, EM_SETTEXTEX, ENM_LINK, SETTEXTEX, ST_DEFAULT,
        };
        self.0.send(EM_SETEVENTMASK, 0, ENM_LINK as isize);
        self.0.send(WM_SETREDRAW, 0, 0);
        let mut bytes = rtf.as_bytes().to_vec();
        bytes.push(0);
        let mut how = SETTEXTEX {
            flags: ST_DEFAULT,
            // The system's code page: the document is ASCII, and a text
            // that starts `{\rtf` is read as RTF.
            codepage: 0,
        };
        // Both the structure and the terminated bytes are valid for the
        // call, which copies what it reads.
        self.0.send(
            EM_SETTEXTEX,
            (&raw mut how) as usize,
            bytes.as_ptr() as isize,
        );
        self.select(0, 0);
        self.scroll_to_line(0);
        self.0.send(WM_SETREDRAW, 1, 0);
        self.0.redraw();
    }

    /// The text as the control holds it, one UTF-16 unit for each position
    /// in the document, the structure characters of tables included: a
    /// row's start (U+FFF9 and a carriage return), a cell's end (U+0007)
    /// and a row's end (U+FFFB and a carriage return).
    pub fn raw_text(self) -> Vec<u16> {
        use windows::Win32::UI::Controls::RichEdit::{
            EM_GETTEXTEX, EM_GETTEXTLENGTHEX, GETTEXTEX, GETTEXTLENGTHEX, GT_RAWTEXT, GTL_NUMCHARS,
            GTL_PRECISE,
        };
        let mut length = GETTEXTLENGTHEX {
            flags: GTL_NUMCHARS | GTL_PRECISE,
            codepage: 1200,
        };
        // The structure is valid for the call.
        let n = self
            .0
            .send(EM_GETTEXTLENGTHEX, (&raw mut length) as usize, 0)
            .max(0) as usize;
        // Room to spare: a table's structure characters may not be counted.
        let mut buffer = vec![0u16; n * 2 + 64];
        let mut how = GETTEXTEX {
            cb: (buffer.len() * 2) as u32,
            flags: GT_RAWTEXT,
            codepage: 1200,
            ..GETTEXTEX::default()
        };
        // The structure and the buffer, whose size in bytes it gives, are
        // valid for the call to fill.
        let got = self
            .0
            .send(
                EM_GETTEXTEX,
                (&raw mut how) as usize,
                buffer.as_mut_ptr() as isize,
            )
            .max(0) as usize;
        buffer.truncate(got.min(buffer.len()));
        buffer
    }

    /// Makes the text from `start` to `end`, positions in the document, a
    /// link: reported when clicked ([`crate::Event::Link`]). It keeps the
    /// colour and underline it has.
    pub fn set_link(self, start: usize, end: usize) {
        use windows::Win32::UI::Controls::RichEdit::{CFE_LINK, CFM_LINK};
        let mut format = CHARFORMATW {
            cbSize: size_of::<CHARFORMATW>() as u32,
            dwMask: CFM_LINK,
            dwEffects: CFE_EFFECTS(CFE_LINK.0),
            ..CHARFORMATW::default()
        };
        self.select(start, end);
        // As in `append`.
        self.0.send(
            EM_SETCHARFORMAT,
            SCF_SELECTION as usize,
            (&raw mut format) as isize,
        );
        self.select(0, 0);
    }

    /// Gives the paragraph at the end tab stops `tabs` (twips), and lines
    /// it wraps onto the last as their start.
    fn set_tabs(self, tabs: &[u32]) {
        use windows::Win32::UI::Controls::RichEdit::{
            EM_SETPARAFORMAT, PARAFORMAT, PFM_OFFSET, PFM_STARTINDENT, PFM_TABSTOPS,
        };
        let mut format = PARAFORMAT {
            cbSize: size_of::<PARAFORMAT>() as u32,
            dwMask: PFM_TABSTOPS | PFM_OFFSET | PFM_STARTINDENT,
            dxOffset: tabs.last().map_or(0, |t| *t as i32),
            ..PARAFORMAT::default()
        };
        let n = tabs.len().min(format.rgxTabs.len());
        format.rgxTabs[..n].copy_from_slice(&tabs[..n]);
        format.cTabCount = n as i16;
        // The structure is valid for the call, which copies it.
        self.0.send(EM_SETPARAFORMAT, 0, (&raw mut format) as isize);
    }

    /// Where the selection starts.
    fn selection_start(self) -> usize {
        use windows::Win32::UI::Controls::RichEdit::EM_EXGETSEL;
        let mut range = CHARRANGE::default();
        // The structure is valid for the call to fill.
        self.0.send(EM_EXGETSEL, 0, (&raw mut range) as isize);
        range.cpMin.max(0) as usize
    }

    /// Selects from `start` to `end`, positions in the document.
    pub fn select(self, start: usize, end: usize) {
        let mut range = CHARRANGE {
            cpMin: start as i32,
            cpMax: end as i32,
        };
        self.0.send(EM_EXSETSEL, 0, (&raw mut range) as isize);
    }

    /// The first line shown.
    pub fn first_visible_line(self) -> usize {
        self.0.send(EM_GETFIRSTVISIBLELINE, 0, 0).max(0) as usize
    }

    /// Scrolls so that line `line` is the first shown, or as near as the
    /// document goes.
    pub fn scroll_to_line(self, line: usize) {
        let now = self.first_visible_line() as isize;
        self.0.send(EM_LINESCROLL, 0, line as isize - now);
    }

    /// Scrolls so that the line with position `at` is the first shown.
    pub fn scroll_to(self, at: usize) {
        use windows::Win32::UI::Controls::RichEdit::EM_EXLINEFROMCHAR;
        let line = self.0.send(EM_EXLINEFROMCHAR, 0, at as isize).max(0) as usize;
        self.scroll_to_line(line);
    }

    /// Removes everything.
    pub fn clear(self) {
        self.0.set_text("");
    }
}
