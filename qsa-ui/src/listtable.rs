// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! A list with column headers: 18-pixel rows, white background, selection
//! in the palette blue.
//!
//! - One row is selected at a time, unless [`ListTable::set_multi`] allows
//!   more: then Ctrl+click adds or removes a row, Shift+click and
//!   Shift+arrow select a range, and Ctrl+A selects every row.
//! - A click on a column header calls [`ListTable::on_header_click`]; the
//!   caller sorts and shows which way with [`ListTable::set_sort`].
//! - [`ListTable::set_icons`] puts a 16-pixel glyph at the start of each
//!   row; [`ListTable::set_bold`] draws chosen rows in bold;
//!   [`ListTable::set_system_output_columns`] draws chosen columns in the
//!   system-output font.
//! - [`ListTable::on_drop`] takes files dropped on the list from the
//!   desktop's file manager; [`ListTable::near_end`] says when the rows in
//!   view reach the last ones, for a list that loads more as it scrolls.

use crate::statusbar::Status;
use std::path::PathBuf;

/// One cell: its text and, for status words, its colour.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    pub text: String,
    pub status: Status,
}

impl From<&str> for Cell {
    fn from(text: &str) -> Cell {
        Cell {
            text: text.to_owned(),
            status: Status::Neutral,
        }
    }
}

impl From<String> for Cell {
    fn from(text: String) -> Cell {
        Cell {
            text,
            status: Status::Neutral,
        }
    }
}
/// The local paths in what a file drop pastes: one per line, as paths
/// (Windows) or `file://` URIs (Linux file managers), percent-escapes
/// undone. Anything else is left out.
pub fn dropped_paths(text: &str) -> Vec<PathBuf> {
    text.lines()
        .map(|l| l.trim_end_matches('\r').trim())
        .filter(|l| !l.is_empty())
        .filter_map(|l| match l.strip_prefix("file://") {
            // file:///home/x or file://localhost/home/x.
            Some(rest) => {
                let path = rest.strip_prefix("localhost").unwrap_or(rest);
                path.starts_with('/').then(|| PathBuf::from(unescape(path)))
            }
            None if l.contains("://") => None,
            None => Some(PathBuf::from(l)),
        })
        .collect()
}

/// `%XX` escapes undone; bytes that are not UTF-8 made lossy.
fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let Some(v) = std::str::from_utf8(&b[i + 1..i + 3])
                .ok()
                .and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(v);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropped_paths_from_both_desktops() {
        assert_eq!(
            dropped_paths("C:\\Users\\a\\b.txt\r\nC:\\c d.txt"),
            [
                PathBuf::from("C:\\Users\\a\\b.txt"),
                PathBuf::from("C:\\c d.txt")
            ]
        );
        assert_eq!(
            dropped_paths(
                "file:///home/bob/a%20b.txt\nfile://localhost/tmp/x\nhttp://example.net/y\n"
            ),
            [PathBuf::from("/home/bob/a b.txt"), PathBuf::from("/tmp/x")]
        );
        assert_eq!(
            dropped_paths("file:///t/%E2%82%AC%2"),
            [PathBuf::from("/t/\u{20ac}%2")]
        );
        assert!(dropped_paths("").is_empty());
    }
}

#[cfg(not(windows))]
#[path = "listtable_fltk.rs"]
mod table;
#[cfg(not(windows))]
pub use table::*;
