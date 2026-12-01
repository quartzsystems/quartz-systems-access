// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! A help topic's HTML, as the build writes it from Markdown, made into
//! runs of formatted text for a rich edit control: headings, paragraphs,
//! lists, code, emphasis, tables and links, with where each anchor and
//! link is. Places are UTF-16 units of the text, a paragraph's end
//! (a carriage return) one.

/// A run of text and how it looks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub mono: bool,
    pub link: bool,
    /// A heading's size in points; `None` for the body's.
    pub points: Option<u32>,
    /// A table row's tab stops, in twips: where each cell after the first
    /// starts. Lines a row wraps onto start at the last.
    pub tabs: Vec<u32>,
}

/// A topic made into runs.
#[derive(Debug, Default)]
pub struct Doc {
    pub runs: Vec<Run>,
    /// Each anchor and where it is.
    pub anchors: Vec<(String, usize)>,
    /// Each link: where it starts and ends, and its address.
    pub links: Vec<(usize, usize, String)>,
    /// The whole text, as the runs have it.
    pub text: String,
}

/// The style the open tags give.
#[derive(Clone, Default)]
struct Style {
    bold: u32,
    italic: u32,
    mono: u32,
    pre: u32,
    heading: Option<u32>,
    link: Option<(usize, String)>,
    skip: u32,
    /// The tab stops of the table the text is in.
    tabs: Vec<u32>,
}

struct Builder {
    doc: Doc,
    at: usize,
    style: Style,
    /// Lists open: ordered and the next number.
    lists: Vec<(bool, u32)>,
    /// Anchors waiting for the next text.
    pending: Vec<String>,
    line_start: bool,
    blank: bool,
    first_cell: bool,
    /// Each table's tab stops, in order, and how many tables have begun.
    tables: Vec<Vec<u32>>,
    table: usize,
}

impl Builder {
    fn emit(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        for a in self.pending.drain(..) {
            self.doc.anchors.push((a, self.at));
        }
        let s = &self.style;
        let run = Run {
            text: String::new(),
            bold: s.bold > 0 || s.heading.is_some(),
            italic: s.italic > 0,
            mono: s.mono > 0 || s.pre > 0,
            link: s.link.is_some(),
            points: s.heading.map(|h| match h {
                1 => 15,
                2 => 13,
                3 => 11,
                _ => 10,
            }),
            tabs: s.tabs.clone(),
        };
        match self.doc.runs.last_mut() {
            Some(last)
                if (last.bold, last.italic, last.mono, last.link, last.points)
                    == (run.bold, run.italic, run.mono, run.link, run.points)
                    && last.tabs == run.tabs =>
            {
                last.text.push_str(text);
            }
            _ => self.doc.runs.push(Run {
                text: text.to_owned(),
                ..run
            }),
        }
        self.doc.text.push_str(text);
        self.at += text.encode_utf16().count();
        self.line_start = text.ends_with('\r');
        self.blank = text.ends_with("\r\r");
    }

    /// The line ended, unless it is empty already.
    fn newline(&mut self) {
        if !self.line_start && self.at > 0 {
            self.emit("\r");
        }
    }

    /// An empty line before what comes, unless there is one.
    fn blank_line(&mut self) {
        self.newline();
        if !self.blank && self.at > 0 {
            self.emit("\r");
        }
    }

    fn text(&mut self, raw: &str) {
        if self.style.skip > 0 {
            return;
        }
        let text = decode(raw);
        if self.style.pre > 0 {
            let t = text.replace("\r\n", "\n").replace('\n', "\r");
            self.emit(&t);
            return;
        }
        let mut out = String::new();
        let mut space = false;
        for c in text.chars() {
            if c.is_whitespace() {
                space = true;
            } else {
                if space && !(out.is_empty() && self.line_start) {
                    out.push(' ');
                }
                space = false;
                out.push(c);
            }
        }
        if space && !out.is_empty() {
            out.push(' ');
        }
        if self.line_start {
            out = out.trim_start().to_owned();
        }
        self.emit(&out);
    }

    fn tag(&mut self, name: &str, closing: bool, attrs: &str) {
        let s = &mut self.style;
        match (name, closing) {
            ("head" | "title", false) => s.skip += 1,
            ("head" | "title", true) => s.skip = s.skip.saturating_sub(1),
            ("h1" | "h2" | "h3" | "h4" | "h5" | "h6", false) => {
                self.blank_line();
                self.style.heading = name[1..].parse().ok();
            }
            ("h1" | "h2" | "h3" | "h4" | "h5" | "h6", true) => {
                self.style.heading = None;
                self.newline();
                self.blank = false;
            }
            ("p", false) => {
                if self.lists.is_empty() {
                    self.blank_line();
                } else {
                    self.newline();
                }
            }
            ("p", true) => self.newline(),
            ("ul" | "ol", false) => {
                if self.lists.is_empty() {
                    self.blank_line();
                }
                self.lists.push((name == "ol", 1));
            }
            ("ul" | "ol", true) => {
                self.lists.pop();
                self.newline();
            }
            ("li", false) => {
                self.newline();
                let depth = self.lists.len().max(1);
                let mark = match self.lists.last_mut() {
                    Some((true, n)) => {
                        let m = format!("{n}. ");
                        *n += 1;
                        m
                    }
                    _ => "\u{2022} ".to_owned(),
                };
                let indent = "    ".repeat(depth - 1);
                let saved = std::mem::take(&mut self.style);
                self.emit(&format!("{indent}{mark}"));
                self.style = saved;
                self.line_start = true;
            }
            ("li", true) => self.newline(),
            ("pre", false) => {
                self.blank_line();
                self.style.pre += 1;
            }
            ("pre", true) => {
                self.style.pre = self.style.pre.saturating_sub(1);
                self.newline();
            }
            ("code" | "tt", false) => s.mono += 1,
            ("code" | "tt", true) => s.mono = s.mono.saturating_sub(1),
            ("strong" | "b", false) => s.bold += 1,
            ("strong" | "b", true) => s.bold = s.bold.saturating_sub(1),
            ("em" | "i", false) => s.italic += 1,
            ("em" | "i", true) => s.italic = s.italic.saturating_sub(1),
            ("a", false) => {
                if let Some(name) = attr(attrs, "name") {
                    self.pending.push(name);
                }
                if let Some(href) = attr(attrs, "href") {
                    self.style.link = Some((self.at, href));
                }
            }
            ("a", true) => {
                if let Some((start, href)) = self.style.link.take()
                    && self.at > start
                {
                    self.doc.links.push((start, self.at, href));
                }
            }
            ("br", _) => {
                self.emit("\r");
            }
            ("hr", _) => self.blank_line(),
            ("table", false) => {
                self.blank_line();
                self.style.tabs = self.tables.get(self.table).cloned().unwrap_or_default();
                self.table += 1;
            }
            ("table", true) => {
                self.newline();
                self.style.tabs.clear();
            }
            ("tr", false) => {
                self.newline();
                self.first_cell = true;
            }
            ("tr", true) => self.newline(),
            ("td" | "th", false) => {
                if !self.first_cell {
                    self.emit("\t");
                }
                self.first_cell = false;
                if name == "th" {
                    self.style.bold += 1;
                }
            }
            ("th", true) => s.bold = s.bold.saturating_sub(1),
            _ => {}
        }
    }
}

/// The value of attribute `name` in a tag's attributes.
fn attr(attrs: &str, name: &str) -> Option<String> {
    let key = format!("{name}=\"");
    let i = attrs.find(&key)? + key.len();
    let end = attrs[i..].find('"')? + i;
    Some(decode(&attrs[i..end]))
}

/// The text with its character references read.
fn decode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(end) = rest.find(';').filter(|e| *e <= 10) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let name = &rest[1..end];
        let c = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some('\u{a0}'),
            n if n.starts_with("#x") || n.starts_with("#X") => u32::from_str_radix(&n[2..], 16)
                .ok()
                .and_then(char::from_u32),
            n if n.starts_with('#') => n[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        };
        match c {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The widest a column other than the last is laid out, in twips.
const MOST_COLUMN: u32 = 3200;
/// About how wide a character of the body's text is, in twips.
const CHAR_TWIPS: u32 = 110;
/// The space between columns, in twips.
const COLUMN_GAP: u32 = 280;

/// Each table's tab stops, in the order the tables are in `html`: a
/// column is as wide as its widest cell, up to [`MOST_COLUMN`].
fn table_tabs(html: &str) -> Vec<Vec<u32>> {
    let mut out = Vec::new();
    let mut rest = html;
    while let Some(i) = rest.find("<table") {
        rest = &rest[i..];
        let end = rest.find("</table>").unwrap_or(rest.len());
        let table = &rest[..end];
        rest = &rest[end..];
        let mut widths: Vec<u32> = Vec::new();
        for row in table.split("<tr").skip(1) {
            let cells = row
                .split("<t")
                .skip(1)
                .filter(|c| c.starts_with(['d', 'h']));
            for (n, cell) in cells.enumerate() {
                let text = strip_tags(cell.split_once('>').map_or("", |(_, t)| t));
                let chars = decode(&text)
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                let w = (chars.chars().count() as u32 * CHAR_TWIPS).min(MOST_COLUMN);
                if widths.len() <= n {
                    widths.push(0);
                }
                widths[n] = widths[n].max(w);
            }
        }
        // A stop where each cell after the first starts.
        let mut x = 0;
        let mut tabs = Vec::new();
        for w in widths.iter().take(widths.len().saturating_sub(1)) {
            x += w + COLUMN_GAP;
            tabs.push(x);
        }
        out.push(tabs);
    }
    out
}

/// `html` without its tags.
fn strip_tags(html: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for c in html.chars() {
        match c {
            '<' => inside = true,
            '>' => inside = false,
            c if !inside => out.push(c),
            _ => {}
        }
    }
    out
}

/// `html` made into runs.
pub fn runs(html: &str) -> Doc {
    let mut b = Builder {
        tables: table_tabs(html),
        table: 0,
        doc: Doc::default(),
        at: 0,
        style: Style::default(),
        lists: Vec::new(),
        pending: Vec::new(),
        line_start: true,
        blank: true,
        first_cell: true,
    };
    let mut rest = html;
    while !rest.is_empty() {
        match rest.find('<') {
            Some(0) => {
                if let Some(c) = rest.strip_prefix("<!--") {
                    rest = c.find("-->").map_or("", |e| &c[e + 3..]);
                    continue;
                }
                let Some(end) = rest.find('>') else {
                    b.text(rest);
                    break;
                };
                let inner = rest[1..end].trim().trim_end_matches('/');
                let (closing, inner) = match inner.strip_prefix('/') {
                    Some(i) => (true, i),
                    None => (false, inner),
                };
                let (name, attrs) = inner.split_once(char::is_whitespace).unwrap_or((inner, ""));
                b.tag(&name.to_ascii_lowercase(), closing, attrs);
                rest = &rest[end + 1..];
            }
            Some(i) => {
                b.text(&rest[..i]);
                rest = &rest[i..];
            }
            None => {
                b.text(rest);
                break;
            }
        }
    }
    let at = b.at;
    for a in b.pending.drain(..) {
        b.doc.anchors.push((a, at));
    }
    b.doc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings_paragraphs_links_and_anchors() {
        let d = runs(
            "<html><head><title>T</title></head><body>\
             <a name=\"start\"></a><h1>Start &amp; go</h1>\
             <p>See <a href=\"/qsa-help/1/other/-/x\">the other</a> topic.</p>\
             <ul><li>one</li><li><code>two</code></li></ul></body></html>",
        );
        assert_eq!(
            d.text,
            "Start & go\r\rSee the other topic.\r\r\u{2022} one\r\u{2022} two\r"
        );
        assert_eq!(d.anchors, [("start".to_owned(), 0)]);
        let (a, b, href) = &d.links[0];
        assert_eq!(&d.text[*a..*b], "the other");
        assert_eq!(href, "/qsa-help/1/other/-/x");
        assert!(d.runs[0].bold && d.runs[0].points == Some(15));
        assert!(d.runs.iter().any(|r| r.mono && r.text == "two"));
    }

    #[test]
    fn tables_are_rows_of_cells_at_tab_stops() {
        let d = runs(
            "<table><tr><th>Key</th><th>Does</th></tr>\
             <tr><td>F1</td><td>Help, <code>here</code></td></tr></table><p>After</p>",
        );
        assert_eq!(d.text, "Key\tDoes\rF1\tHelp, here\r\rAfter\r");
        let tabs = vec![3 * CHAR_TWIPS + COLUMN_GAP];
        assert!(d.runs[0].bold && d.runs[0].tabs == tabs);
        assert!(
            d.runs
                .iter()
                .any(|r| r.mono && r.text == "here" && r.tabs == tabs)
        );
        assert!(d.runs.last().unwrap().tabs.is_empty());
    }

    #[test]
    fn code_blocks_keep_their_lines() {
        let d = runs("<p>Run:</p><pre><code>a  b\nc\n</code></pre>");
        assert_eq!(d.text, "Run:\r\ra  b\rc\r");
    }
}
