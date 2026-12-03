// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Property sheets: the system's tabbed dialog with OK, Cancel and Help.
//!
//! Each page is a [`DialogTemplate`] with a [`Handler`]. A page gets
//! [`crate::Event::InitDialog`] the first time it is shown,
//! [`crate::Event::Apply`] when OK is pressed, if it has been shown, and
//! [`crate::Event::Help`] when Help is pressed (or F1) while it is in
//! front. What a sheet changes is applied with OK: there is no Apply.

use std::rc::Rc;

use windows::Win32::Foundation::LPARAM;
use windows::Win32::UI::Controls::{
    PROPSHEETHEADERW_V2, PROPSHEETPAGEW, PSH_NOAPPLYNOW, PSH_NOCONTEXTHELP, PSH_PROPSHEETPAGE,
    PSM_CHANGED, PSM_SETCURSEL, PSP_DLGINDIRECT, PSP_HASHELP, PSP_USETITLE, PropertySheetW,
};
use windows::Win32::UI::WindowsAndMessaging::DLGTEMPLATE;

use crate::dialog::DialogTemplate;
use crate::util::{instance, pcwstr, wide};
use crate::window::{Handler, Hwnd};

/// Shows a property sheet and returns when it is closed. Each page is its
/// tab's title, its template and its handler. Returns whether the sheet
/// was closed with OK, or had something applied before it was cancelled.
pub fn property_sheet(
    owner: Option<Hwnd>,
    title: &str,
    pages: Vec<(String, DialogTemplate, Rc<dyn Handler>)>,
) -> bool {
    property_sheet_at(owner, title, pages, 0)
}

/// As [`property_sheet`], opening on the page with index `start`.
pub fn property_sheet_at(
    owner: Option<Hwnd>,
    title: &str,
    pages: Vec<(String, DialogTemplate, Rc<dyn Handler>)>,
    start: usize,
) -> bool {
    let title = wide(title);
    // Everything the page descriptions point at lives here until the
    // sheet has closed: the tab titles, the templates, and the handlers.
    // A page that is never looked at is never created, so the pages
    // cannot be what frees their handlers.
    let tabs: Vec<Vec<u16>> = pages.iter().map(|(tab, _, _)| wide(tab)).collect();
    let templates: Vec<Vec<u32>> = pages
        .iter()
        .map(|(_, template, _)| template.words(true))
        .collect();
    let handlers: Vec<Box<Rc<dyn Handler>>> = pages
        .into_iter()
        .map(|(_, _, handler)| Box::new(handler))
        .collect();

    let mut described: Vec<PROPSHEETPAGEW> = (0..handlers.len())
        .map(|index| {
            let mut page = PROPSHEETPAGEW {
                dwSize: size_of::<PROPSHEETPAGEW>() as u32,
                dwFlags: PSP_DLGINDIRECT | PSP_USETITLE | PSP_HASHELP,
                hInstance: instance(),
                pszTitle: pcwstr(&tabs[index]),
                pfnDlgProc: DialogTemplate::page_procedure(),
                lParam: LPARAM(&raw const *handlers[index] as isize),
                ..PROPSHEETPAGEW::default()
            };
            page.Anonymous1.pResource = templates[index].as_ptr() as *mut DLGTEMPLATE;
            page
        })
        .collect();

    let mut header = PROPSHEETHEADERW_V2 {
        dwSize: size_of::<PROPSHEETHEADERW_V2>() as u32,
        dwFlags: PSH_PROPSHEETPAGE | PSH_NOCONTEXTHELP | PSH_NOAPPLYNOW,
        hwndParent: owner.map(|owner| owner.0).unwrap_or_default(),
        hInstance: instance(),
        pszCaption: pcwstr(&title),
        nPages: described.len() as u32,
        ..PROPSHEETHEADERW_V2::default()
    };
    header.Anonymous2.nStartPage = start.min(described.len().saturating_sub(1)) as u32;
    header.Anonymous3.ppsp = described.as_mut_ptr();
    // SAFETY: the header and the pages are whole structures with their
    // sizes filled in; every pointer in them is to something above that
    // lives until after the call, which returns when the sheet has closed
    // and every page it created has been destroyed.
    let result = unsafe { PropertySheetW(&mut header) };
    drop(handlers);
    result > 0
}

impl Hwnd {
    /// For a page of a property sheet: tells the sheet that something on
    /// the page has changed.
    pub fn page_changed(self) {
        if let Some(sheet) = self.parent() {
            sheet.send(PSM_CHANGED, self.raw() as usize, 0);
        }
    }

    /// For a property sheet: shows the page with this index, as a click
    /// on its tab would.
    pub fn select_page(self, index: usize) {
        self.send(PSM_SETCURSEL, index, 0);
    }
}
