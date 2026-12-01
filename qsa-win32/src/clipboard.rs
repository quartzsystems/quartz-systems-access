// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The clipboard's text.

use windows::Win32::Foundation::{HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};

/// CF_UNICODETEXT.
const UNICODE_TEXT: u32 = 13;

/// The text on the clipboard, if there is any.
pub fn text() -> Option<String> {
    // SAFETY: the clipboard is opened, read and closed here; the data's
    // memory is locked while it is read, and the text in it ends with a
    // nul, as CF_UNICODETEXT is.
    unsafe {
        OpenClipboard(None).ok()?;
        let read = (|| {
            let data = GetClipboardData(UNICODE_TEXT).ok()?;
            let global = HGLOBAL(data.0);
            let p = GlobalLock(global) as *const u16;
            if p.is_null() {
                return None;
            }
            let mut n = 0;
            while *p.add(n) != 0 {
                n += 1;
            }
            let text = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
            let _ = GlobalUnlock(global);
            Some(text)
        })();
        let _ = CloseClipboard();
        read
    }
}

/// Puts `text` on the clipboard.
pub fn set_text(text: &str) -> bool {
    let units: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    // SAFETY: the memory is allocated, filled while locked, and handed to
    // the clipboard, which owns it once SetClipboardData succeeds.
    unsafe {
        if OpenClipboard(None).is_err() {
            return false;
        }
        let done = (|| {
            EmptyClipboard().ok()?;
            let global = GlobalAlloc(GMEM_MOVEABLE, units.len() * 2).ok()?;
            let p = GlobalLock(global) as *mut u16;
            if p.is_null() {
                return None;
            }
            std::ptr::copy_nonoverlapping(units.as_ptr(), p, units.len());
            let _ = GlobalUnlock(global);
            SetClipboardData(UNICODE_TEXT, Some(HANDLE(global.0))).ok()
        })();
        let _ = CloseClipboard();
        done.is_some()
    }
}
