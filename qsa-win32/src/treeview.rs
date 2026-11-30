// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The tree view: items in levels, each opened to show the one under it,
//! in the look of Explorer's. Its window hears [`crate::Event::TreeSelection`]
//! when the selection changes, [`crate::Event::TreeExpanding`] before an
//! item opens, and [`crate::Event::TreeActivate`] on a double-click or
//! Enter.

use windows::Win32::UI::Controls::{
    HTREEITEM, SetWindowTheme, TVE_COLLAPSE, TVE_EXPAND, TVGN_CARET, TVGN_CHILD, TVGN_NEXT,
    TVGN_PARENT, TVGN_ROOT, TVI_LAST, TVI_ROOT, TVIF_STATE, TVIF_TEXT, TVINSERTSTRUCTW,
    TVINSERTSTRUCTW_0, TVIS_EXPANDED, TVITEMW, TVM_DELETEITEM, TVM_ENSUREVISIBLE, TVM_EXPAND,
    TVM_GETITEMW, TVM_GETNEXTITEM, TVM_INSERTITEMW, TVM_SELECTITEM, TVM_SETEXTENDEDSTYLE,
    TVS_EX_DOUBLEBUFFER, TVS_HASBUTTONS, TVS_HASLINES, TVS_LINESATROOT, TVS_SHOWSELALWAYS,
    WC_TREEVIEWW,
};
use windows::Win32::UI::WindowsAndMessaging::{WS_EX_CLIENTEDGE, WS_TABSTOP};
use windows::core::{PWSTR, w};

use crate::util::{from_wide, wide};
use crate::window::{Hwnd, Window};

/// An item of a tree view, for as long as it is in the tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TreeItem(pub(crate) isize);

impl TreeItem {
    fn handle(self) -> HTREEITEM {
        HTREEITEM(self.0)
    }
}

/// A tree view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TreeView(Hwnd);

impl TreeView {
    /// A tree view with no items, with lines and buttons to open them.
    pub fn create(parent: Hwnd, id: u16) -> TreeView {
        let style = TVS_HASBUTTONS | TVS_HASLINES | TVS_LINESATROOT | TVS_SHOWSELALWAYS;
        let control = Window::control(
            parent,
            WC_TREEVIEWW,
            "",
            style | WS_TABSTOP.0,
            WS_EX_CLIENTEDGE.0,
            id,
        );
        control.send(
            TVM_SETEXTENDEDSTYLE,
            TVS_EX_DOUBLEBUFFER as usize,
            TVS_EX_DOUBLEBUFFER as isize,
        );
        // SAFETY: the call takes the control's handle and a literal.
        unsafe {
            let _ = SetWindowTheme(control.0, w!("Explorer"), None);
        }
        TreeView(control)
    }

    /// A tree view that is already there.
    pub fn of(control: Hwnd) -> TreeView {
        TreeView(control)
    }

    /// The control.
    pub fn hwnd(self) -> Hwnd {
        self.0
    }

    /// Adds an item with `text` at the end of `parent`'s, or of the top
    /// level's.
    pub fn add(self, parent: Option<TreeItem>, text: &str) -> Option<TreeItem> {
        let mut text = wide(text);
        let mut insert = TVINSERTSTRUCTW {
            hParent: parent.map_or(TVI_ROOT, TreeItem::handle),
            hInsertAfter: TVI_LAST,
            Anonymous: TVINSERTSTRUCTW_0 {
                item: TVITEMW {
                    mask: TVIF_TEXT,
                    pszText: PWSTR(text.as_mut_ptr()),
                    ..TVITEMW::default()
                },
            },
        };
        // The structure and the text it points at are valid for the
        // length of the call, which copies them.
        let item = self.0.send(TVM_INSERTITEMW, 0, (&raw mut insert) as isize);
        (item != 0).then_some(TreeItem(item))
    }

    /// Takes an item, and everything under it, out of the tree.
    pub fn remove(self, item: TreeItem) {
        self.0.send(TVM_DELETEITEM, 0, item.0);
    }

    /// Takes everything out of the tree.
    pub fn clear(self) {
        self.0.send(TVM_DELETEITEM, 0, TVI_ROOT.0);
    }

    /// Takes the items under `item` out of the tree.
    pub fn clear_children(self, item: TreeItem) {
        for c in self.children(Some(item)) {
            self.remove(c);
        }
    }

    fn next(self, how: u32, item: Option<TreeItem>) -> Option<TreeItem> {
        let n = self
            .0
            .send(TVM_GETNEXTITEM, how as usize, item.map_or(0, |i| i.0));
        (n != 0).then_some(TreeItem(n))
    }

    /// The items under `item`, or the top level's, in order.
    pub fn children(self, item: Option<TreeItem>) -> Vec<TreeItem> {
        let mut out = Vec::new();
        let mut c = match item {
            Some(i) => self.next(TVGN_CHILD, Some(i)),
            None => self.next(TVGN_ROOT, None),
        };
        while let Some(i) = c {
            out.push(i);
            c = self.next(TVGN_NEXT, Some(i));
        }
        out
    }

    /// The item `item` is under, if it is not at the top level.
    pub fn parent(self, item: TreeItem) -> Option<TreeItem> {
        self.next(TVGN_PARENT, Some(item))
    }

    /// An item's text.
    pub fn text(self, item: TreeItem) -> String {
        let mut buffer = vec![0u16; 1024];
        let mut get = TVITEMW {
            mask: TVIF_TEXT,
            hItem: item.handle(),
            pszText: PWSTR(buffer.as_mut_ptr()),
            cchTextMax: buffer.len() as i32,
            ..TVITEMW::default()
        };
        // The structure and its buffer are valid for the call to fill.
        self.0.send(TVM_GETITEMW, 0, (&raw mut get) as isize);
        from_wide(&buffer)
    }

    /// The item selected.
    pub fn selected(self) -> Option<TreeItem> {
        self.next(TVGN_CARET, None)
    }

    /// Selects `item`, opening the items above it as needed.
    pub fn select(self, item: TreeItem) {
        self.0.send(TVM_SELECTITEM, TVGN_CARET as usize, item.0);
    }

    /// Opens or closes `item`.
    pub fn expand(self, item: TreeItem, open: bool) {
        let how = if open { TVE_EXPAND } else { TVE_COLLAPSE };
        self.0.send(TVM_EXPAND, how.0 as usize, item.0);
    }

    /// Whether `item` is open.
    pub fn expanded(self, item: TreeItem) -> bool {
        let mut get = TVITEMW {
            mask: TVIF_STATE,
            hItem: item.handle(),
            stateMask: TVIS_EXPANDED,
            ..TVITEMW::default()
        };
        // The structure is valid for the call to fill.
        self.0.send(TVM_GETITEMW, 0, (&raw mut get) as isize);
        get.state.0 & TVIS_EXPANDED.0 != 0
    }

    /// Scrolls the tree so that `item` is in view.
    pub fn ensure_visible(self, item: TreeItem) {
        self.0.send(TVM_ENSUREVISIBLE, 0, item.0);
    }
}
