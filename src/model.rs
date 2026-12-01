//! Workspace data: pages, blocks, loading/saving, and conversions.
//!
//! The on-disk format is the same `workspace.json` the WebView version wrote. Older files stored
//! block content as HTML (`html`); those are converted to inline Markdown (`text`) on load.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    H1,
    H2,
    H3,
    Ul,
    Ol,
    Todo,
    Quote,
    Callout,
    Code,
    Divider,
    Page,
    /// Collapsible: hides the indented blocks under it when closed.
    Toggle,
    /// A simple grid of text cells (`Block::rows`; the first row is the header).
    Table,
    /// An image file (`Block::src`, relative to the data folder's `assets`).
    Image,
    /// An inline database: shows the database page `Block::page` in place.
    Database,
    /// Starts a column (width share in `Block::ratio`). Columns run until the next `Column` or a
    /// `ColumnEnd`, which closes the group.
    Column,
    ColumnEnd,
    /// A button: opens `Block::page`, or adds a row to that database when `Block::new_row` is set.
    Button,
    /// Plain text. Also used for any type this version doesn't know.
    #[default]
    #[serde(other)]
    P,
}

impl Kind {
    pub fn is_text(self) -> bool {
        !matches!(self, Kind::Divider | Kind::Page | Kind::Table | Kind::Image | Kind::Database | Kind::Column | Kind::ColumnEnd | Kind::Button)
    }
    /// List-like blocks continue onto the next line when you press Enter.
    pub fn continues(self) -> bool {
        matches!(self, Kind::Ul | Kind::Ol | Kind::Todo)
    }
}

pub struct TypeInfo {
    pub kind: Kind,
    pub name: &'static str,
    pub glyph: &'static str,
    pub desc: &'static str,
    pub keywords: &'static str,
}

/// Extra slash-menu entries that aren't a block type of their own.
pub const FULL_PAGE_DB: &str = "Database – full page";
pub const LINK_TO_PAGE: &str = "Link to page";

pub const TYPES: &[TypeInfo] = &[
    TypeInfo { kind: Kind::P, name: "Text", glyph: "Aa", desc: "Plain text", keywords: "text paragraph plain" },
    TypeInfo { kind: Kind::H1, name: "Heading 1", glyph: "H1", desc: "Big section heading", keywords: "heading title h1" },
    TypeInfo { kind: Kind::H2, name: "Heading 2", glyph: "H2", desc: "Medium section heading", keywords: "heading subtitle h2" },
    TypeInfo { kind: Kind::H3, name: "Heading 3", glyph: "H3", desc: "Small section heading", keywords: "heading h3" },
    TypeInfo { kind: Kind::Todo, name: "To-do list", glyph: "☑", desc: "Track tasks with a checkbox", keywords: "todo task checkbox check" },
    TypeInfo { kind: Kind::Ul, name: "Bulleted list", glyph: "•", desc: "A simple bulleted list", keywords: "bullet list unordered ul" },
    TypeInfo { kind: Kind::Ol, name: "Numbered list", glyph: "1.", desc: "A list with numbering", keywords: "numbered list ordered ol" },
    TypeInfo { kind: Kind::Quote, name: "Quote", glyph: "❝", desc: "Capture a quote", keywords: "quote blockquote" },
    TypeInfo { kind: Kind::Callout, name: "Callout", glyph: "💡", desc: "Make writing stand out", keywords: "callout note info tip" },
    TypeInfo { kind: Kind::Code, name: "Code", glyph: "</>", desc: "Capture a code snippet", keywords: "code snippet pre" },
    TypeInfo { kind: Kind::Divider, name: "Divider", glyph: "—", desc: "Visually divide blocks", keywords: "divider line hr separator" },
    TypeInfo { kind: Kind::Page, name: "Page", glyph: "📄", desc: "Embed a sub-page inside this page", keywords: "page subpage" },
    TypeInfo { kind: Kind::Toggle, name: "Toggle list", glyph: "▸", desc: "Hide content inside a toggle", keywords: "toggle collapse fold details" },
    TypeInfo { kind: Kind::Table, name: "Table", glyph: "⊞", desc: "A simple table of text", keywords: "table grid simple" },
    TypeInfo { kind: Kind::Image, name: "Image", glyph: "🖼", desc: "Add an image from your computer", keywords: "image picture photo media" },
    TypeInfo { kind: Kind::Column, name: "2 columns", glyph: "◫", desc: "Put blocks side by side", keywords: "columns column layout side two 2" },
    TypeInfo { kind: Kind::Column, name: "3 columns", glyph: "▥", desc: "Three columns side by side", keywords: "columns column layout three 3" },
    TypeInfo { kind: Kind::Database, name: "Database – inline", glyph: "▦", desc: "A table, board or calendar in this page", keywords: "database table board calendar inline" },
    TypeInfo { kind: Kind::Page, name: FULL_PAGE_DB, glyph: "▤", desc: "A database on its own page", keywords: "database full page table board" },
    TypeInfo { kind: Kind::P, name: LINK_TO_PAGE, glyph: "↗", desc: "Link to another page", keywords: "link mention page reference @" },
];

fn is_false(b: &bool) -> bool {
    !*b
}
fn is_zero(n: &u8) -> bool {
    *n == 0
}

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
pub struct Block {
    pub id: String,
    #[serde(rename = "type", default)]
    pub kind: Kind,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// Legacy HTML content from the WebView version; converted into `text` on load.
    #[serde(default, skip_serializing)]
    pub html: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub checked: bool,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub indent: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<String>,
    /// Toggle: expanded.
    #[serde(default, skip_serializing_if = "is_false")]
    pub open: bool,
    /// Table: rows of cells (first row is the header).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<Vec<String>>,
    /// Image: file name inside the `assets` folder (or an absolute path / URL).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub src: Option<String>,
    /// Column: its share of the width.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ratio: Option<f32>,
    /// Button: add a row to the database in `page` instead of opening it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub new_row: bool,
}

impl Block {
    pub fn new(kind: Kind, text: impl Into<String>) -> Self {
        Block { id: uid(), kind, text: text.into(), ..Default::default() }
    }
}

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Page {
    pub id: String,
    pub title: String,
    pub icon: String,
    pub parent: Option<String>,
    pub children: Vec<String>,
    pub blocks: Vec<Block>,
    #[serde(skip_serializing_if = "is_false")]
    pub open: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub wide: bool,
    pub created: u64,
    pub updated: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trashed: Option<u64>,
    /// Set when this page is a database (its children are the rows).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub db: Option<crate::db::Database>,
    /// Property values when this page is a database row (property id → value).
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub props: std::collections::BTreeMap<String, crate::db::Value>,
    /// Cover image file (in `assets`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Settings {
    pub theme: Option<String>,
    pub noside: bool,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Workspace {
    pub v: u32,
    pub pages: HashMap<String, Page>,
    pub root: Vec<String>,
    pub current: Option<String>,
    pub settings: Settings,
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

pub fn uid() -> String {
    static N: AtomicU64 = AtomicU64::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    let t = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
    format!("{:x}{:x}", t & 0xffff_ffff_ffff, n)
}

pub fn data_dir() -> PathBuf {
    // A separate folder for testing, so a test copy never touches your real notes.
    if let Some(d) = std::env::var_os("NATION_DATA_DIR") {
        return PathBuf::from(d);
    }
    let base = std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("XDG_DATA_HOME"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("nation")
}

/// Where images and other files added to pages are kept.
pub fn assets_dir() -> PathBuf {
    data_dir().join("assets")
}

impl Workspace {
    pub fn load(path: &Path) -> Workspace {
        let mut ws = std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str::<Workspace>(&s).ok())
            .filter(|w| !w.pages.is_empty())
            .unwrap_or_else(seed);
        ws.migrate();
        ws
    }

    fn migrate(&mut self) {
        for p in self.pages.values_mut() {
            for b in &mut p.blocks {
                if let Some(h) = b.html.take() {
                    if b.text.is_empty() {
                        b.text = if b.kind == Kind::Code { decode_entities(&strip_tags(&h)) } else { html_to_md(&h) };
                    }
                }
            }
        }
        // Drop links to children that no longer exist.
        let pages = &self.pages;
        let missing: Vec<String> = self
            .pages
            .values()
            .flat_map(|p| p.children.iter().filter(|c| !pages.contains_key(*c)).cloned())
            .collect();
        for p in self.pages.values_mut() {
            p.children.retain(|c| !missing.contains(c));
        }
        let pages = &self.pages;
        self.root.retain(|r| pages.contains_key(r));
        self.v = 2;
        if self.current.as_ref().is_none_or(|c| !self.pages.contains_key(c) || self.is_trashed(c)) {
            self.current = self.root.iter().find(|r| !self.is_trashed(r)).cloned();
        }
    }

    pub fn save(&self, path: &Path) {
        if let Ok(json) = serde_json::to_string(self) {
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, json).is_ok() {
                let _ = std::fs::rename(&tmp, path);
            }
        }
    }

    pub fn path_of(&self, id: &str) -> Vec<String> {
        let mut out = vec![];
        let mut cur = self.pages.get(id);
        while let Some(p) = cur {
            if out.contains(&p.id) {
                break;
            }
            out.insert(0, p.id.clone());
            cur = p.parent.as_ref().and_then(|x| self.pages.get(x));
        }
        out
    }

    pub fn is_trashed(&self, id: &str) -> bool {
        self.path_of(id).iter().any(|p| self.pages[p].trashed.is_some())
    }

    pub fn descendants(&self, id: &str) -> Vec<String> {
        let mut out = vec![];
        let mut stack = vec![id.to_string()];
        while let Some(i) = stack.pop() {
            if let Some(p) = self.pages.get(&i) {
                if out.contains(&i) {
                    continue;
                }
                out.push(i.clone());
                stack.extend(p.children.iter().cloned());
            }
        }
        out
    }

    pub fn siblings_mut(&mut self, id: &str) -> &mut Vec<String> {
        match self.pages.get(id).and_then(|p| p.parent.clone()) {
            Some(parent) if self.pages.contains_key(&parent) => &mut self.pages.get_mut(&parent).unwrap().children,
            _ => &mut self.root,
        }
    }

    pub fn new_page(&mut self, parent: Option<&str>, title: &str) -> String {
        let id = uid();
        let p = Page {
            id: id.clone(),
            title: title.into(),
            parent: parent.map(String::from),
            blocks: vec![Block::new(Kind::P, "")],
            created: now(),
            updated: now(),
            ..Default::default()
        };
        self.pages.insert(id.clone(), p);
        match parent.and_then(|x| self.pages.get_mut(x)) {
            Some(par) => {
                par.children.push(id.clone());
                par.open = true;
            }
            None => self.root.push(id.clone()),
        }
        id
    }

    /// A new database page (with a default "Tags" property and a table view).
    pub fn new_database(&mut self, parent: Option<&str>, title: &str) -> String {
        let id = self.new_page(parent, title);
        let p = self.pages.get_mut(&id).unwrap();
        p.db = Some(crate::db::Database::new());
        p.blocks.clear();
        id
    }

    /// A new row in a database.
    pub fn new_row(&mut self, db: &str, title: &str) -> String {
        let id = self.new_page(Some(db), title);
        self.pages.get_mut(&id).unwrap().blocks = vec![Block::new(Kind::P, "")];
        id
    }

    pub fn is_db(&self, id: &str) -> bool {
        self.pages.get(id).is_some_and(|p| p.db.is_some())
    }

    /// The database this page is a row of, if any.
    pub fn row_db(&self, id: &str) -> Option<String> {
        let parent = self.pages.get(id)?.parent.clone()?;
        self.is_db(&parent).then_some(parent)
    }

    /// A database's rows (not in the Trash), in their stored order.
    pub fn rows(&self, db: &str) -> Vec<String> {
        self.pages
            .get(db)
            .map(|p| p.children.iter().filter(|c| self.pages.get(*c).is_some_and(|r| r.trashed.is_none())).cloned().collect())
            .unwrap_or_default()
    }

    pub fn title_of(&self, id: &str) -> String {
        match self.pages.get(id) {
            Some(p) if !p.title.trim().is_empty() => p.title.clone(),
            Some(_) => "Untitled".into(),
            None => "Deleted page".into(),
        }
    }

    pub fn icon_of(&self, id: &str) -> String {
        match self.pages.get(id) {
            Some(p) if !p.icon.is_empty() => p.icon.clone(),
            Some(p) if p.db.is_some() => "🗂".into(),
            _ => "📄".into(),
        }
    }
}

fn seed() -> Workspace {
    let mut ws = Workspace { v: 2, ..Default::default() };
    let id = uid();
    let sub = uid();
    let b = |k, t: &str| Block::new(k, t);
    let mut todo_done = b(Kind::Todo, "Type `/` on any line to insert a heading, list, to-do, quote, code block and more");
    todo_done.checked = true;
    let mut callout = b(Kind::Callout, "Pages can live inside pages. Here is one:");
    callout.icon = Some("💡".into());
    let mut link = b(Kind::Page, "");
    link.page = Some(sub.clone());
    ws.pages.insert(
        id.clone(),
        Page {
            id: id.clone(),
            title: "Welcome to Nation".into(),
            icon: "👋".into(),
            children: vec![sub.clone()],
            open: true,
            created: now(),
            updated: now(),
            blocks: vec![
                b(Kind::P, "A tiny, fast, local-first workspace. Everything is saved automatically to a single file on your computer."),
                b(Kind::H2, "The basics"),
                todo_done,
                b(Kind::Todo, "Markdown shortcuts work at the start of a line: **#**, **##**, **-**, **1.**, **[]**, **>** (each followed by a space), three backticks for code, and --- for a divider"),
                b(Kind::Todo, "Format text with **bold**, *italic*, ~~strike~~, `code` and [links](https://example.com) — or select text and use the toolbar"),
                b(Kind::Todo, "Drag the ⠿ handle to reorder blocks, or click it for more options"),
                b(Kind::Todo, "Press Tab / Shift+Tab to indent and outdent"),
                b(Kind::H2, "Shortcuts"),
                b(Kind::Ul, "**Ctrl+K** — search and jump to any page"),
                b(Kind::Ul, "**Ctrl+N** — new page"),
                b(Kind::Ul, "**Ctrl+\\** — toggle the sidebar"),
                b(Kind::Ul, "**Ctrl+B / I / E** — bold, italic, inline code"),
                b(Kind::Ul, "**Ctrl+Enter** — check / uncheck a to-do"),
                b(Kind::Ul, "**Ctrl+Shift+↑/↓** — move a block"),
                callout,
                link,
            ],
            ..Default::default()
        },
    );
    ws.pages.insert(
        sub.clone(),
        Page {
            id: sub.clone(),
            title: "A nested page".into(),
            icon: "📎".into(),
            parent: Some(id.clone()),
            created: now(),
            updated: now(),
            blocks: vec![b(Kind::P, "Nest as deep as you like. Use the breadcrumbs at the top to go back.")],
            ..Default::default()
        },
    );
    ws.root = vec![id.clone()];
    ws.current = Some(id);
    ws
}

// ---------------------------------------------------------------------------------------------
// HTML (legacy) → inline Markdown

fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        rest = &rest[pos..];
        let end = rest.find(';').filter(|&e| e <= 8);
        let rep = end.and_then(|e| match &rest[1..e] {
            "amp" => Some("&"),
            "lt" => Some("<"),
            "gt" => Some(">"),
            "quot" => Some("\""),
            "#39" | "apos" => Some("'"),
            "nbsp" => Some(" "),
            _ => None,
        });
        match (rep, end) {
            (Some(r), Some(e)) => {
                out.push_str(r);
                rest = &rest[e + 1..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out.replace('\u{a0}', " ")
}

fn strip_tags(h: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in h.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out
}

fn attr(tag: &str, name: &str) -> String {
    let key = format!("{name}=\"");
    tag.find(&key)
        .map(|i| {
            let rest = &tag[i + key.len()..];
            decode_entities(&rest[..rest.find('"').unwrap_or(rest.len())])
        })
        .unwrap_or_default()
}

pub fn html_to_md(h: &str) -> String {
    let mut out = String::new();
    let mut links: Vec<String> = vec![];
    let mut rest = h;
    while !rest.is_empty() {
        if rest.starts_with('<') {
            if let Some(end) = rest.find('>') {
                let tag = &rest[1..end];
                rest = &rest[end + 1..];
                let closing = tag.starts_with('/');
                let name = tag
                    .trim_start_matches('/')
                    .split(|c: char| c.is_whitespace() || c == '/')
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                match name.as_str() {
                    "b" | "strong" => out.push_str("**"),
                    "i" | "em" => out.push('*'),
                    "s" | "strike" | "del" => out.push_str("~~"),
                    "code" => out.push('`'),
                    "br" => out.push('\n'),
                    "div" | "p" if !closing && !out.is_empty() => out.push('\n'),
                    "a" if closing => {
                        let href = links.pop().unwrap_or_default();
                        out.push_str(&format!("]({href})"));
                    }
                    "a" => {
                        links.push(attr(tag, "href"));
                        out.push('[');
                    }
                    _ => {}
                }
                continue;
            }
        }
        let skip = rest.chars().next().map_or(1, char::len_utf8);
        let next = rest[skip..].find('<').map(|i| i + skip).unwrap_or(rest.len());
        out.push_str(&decode_entities(&rest[..next]));
        rest = &rest[next..];
    }
    out.trim_end_matches('\n').to_string()
}

// ---------------------------------------------------------------------------------------------
// Inline Markdown parsing (for rendering and link detection)

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: bool,
    pub marker: bool,
}

/// A run of text (byte range) with a style. Links carry their URL.
#[derive(Clone, Debug)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub style: Style,
    pub url: Option<String>,
}

pub fn parse_inline(s: &str) -> Vec<Span> {
    let mut spans: Vec<Span> = vec![];
    let mut st = Style::default();
    let mut url: Option<String> = None;
    let mut link_close: Option<(usize, usize)> = None; // (start of "](", end after ")")
    let mut i = 0;
    let push = |spans: &mut Vec<Span>, a: usize, b: usize, style: Style, url: Option<String>| {
        if a >= b {
            return;
        }
        if let Some(last) = spans.last_mut() {
            if last.end == a && last.style == style && last.url == url {
                last.end = b;
                return;
            }
        }
        spans.push(Span { start: a, end: b, style, url });
    };
    let marker = Style { marker: true, ..Style::default() };
    while i < s.len() {
        let rest = &s[i..];
        if let Some((cs, ce)) = link_close {
            if i == cs {
                push(&mut spans, cs, ce, marker, None);
                st.link = false;
                url = None;
                link_close = None;
                i = ce;
                continue;
            }
        }
        if st.code {
            if rest.starts_with('`') {
                push(&mut spans, i, i + 1, marker, None);
                st.code = false;
                i += 1;
            } else {
                let n = rest.find('`').unwrap_or(rest.len());
                push(&mut spans, i, i + n, st, url.clone());
                i += n;
            }
            continue;
        }
        if rest.starts_with('`') && rest[1..].contains('`') {
            push(&mut spans, i, i + 1, marker, None);
            st.code = true;
            i += 1;
            continue;
        }
        if rest.starts_with("**") && (st.bold || rest[2..].contains("**")) {
            push(&mut spans, i, i + 2, marker, None);
            st.bold = !st.bold;
            i += 2;
            continue;
        }
        if rest.starts_with("~~") && (st.strike || rest[2..].contains("~~")) {
            push(&mut spans, i, i + 2, marker, None);
            st.strike = !st.strike;
            i += 2;
            continue;
        }
        if rest.starts_with('*') && !rest.starts_with("**") {
            let opens = !st.italic
                && rest[1..].chars().next().is_some_and(|c| !c.is_whitespace())
                && rest[1..].contains('*');
            if st.italic || opens {
                push(&mut spans, i, i + 1, marker, None);
                st.italic = !st.italic;
                i += 1;
                continue;
            }
        }
        if rest.starts_with('[') && !st.link {
            if let Some(mid) = rest.find("](") {
                if let Some(close) = rest[mid + 2..].find(')') {
                    let u = &rest[mid + 2..mid + 2 + close];
                    if mid > 1 && !u.contains(char::is_whitespace) && !rest[1..mid].contains('[') {
                        push(&mut spans, i, i + 1, marker, None);
                        st.link = true;
                        url = Some(u.to_string());
                        link_close = Some((i + mid, i + mid + 2 + close + 1));
                        i += 1;
                        continue;
                    }
                }
            }
        }
        let ch = rest.chars().next().unwrap();
        push(&mut spans, i, i + ch.len_utf8(), st, url.clone());
        i += ch.len_utf8();
    }
    spans
}

pub fn char_to_byte(s: &str, ci: usize) -> usize {
    s.char_indices().nth(ci).map(|(b, _)| b).unwrap_or(s.len())
}

pub fn char_len(s: &str) -> usize {
    s.chars().count()
}

/// Turn one line of pasted Markdown into a block.
pub fn md_line(line: &str) -> Block {
    let lead = line.len() - line.trim_start().len();
    let indent = (line[..lead].replace('\t', "  ").len() / 2).min(6) as u8;
    let l = line.trim();
    let b = |k: Kind, t: &str| {
        let mut blk = Block::new(k, t);
        blk.indent = indent;
        blk
    };
    if let Some(r) = l.strip_prefix("### ") {
        return b(Kind::H3, r);
    }
    if let Some(r) = l.strip_prefix("## ") {
        return b(Kind::H2, r);
    }
    if let Some(r) = l.strip_prefix("# ") {
        return b(Kind::H1, r);
    }
    for p in ["- [ ] ", "* [ ] ", "- [x] ", "* [x] ", "- [X] "] {
        if let Some(r) = l.strip_prefix(p) {
            let mut blk = b(Kind::Todo, r);
            blk.checked = p.contains('x') || p.contains('X');
            return blk;
        }
    }
    for p in ["- ", "* ", "+ "] {
        if let Some(r) = l.strip_prefix(p) {
            return b(Kind::Ul, r);
        }
    }
    if let Some(dot) = l.find(['.', ')']) {
        if dot > 0 && l[..dot].chars().all(|c| c.is_ascii_digit()) && l[dot + 1..].starts_with(' ') {
            return b(Kind::Ol, &l[dot + 2..]);
        }
    }
    if let Some(r) = l.strip_prefix("> ").or_else(|| l.strip_prefix('>')) {
        return b(Kind::Quote, r);
    }
    if l.len() >= 3 && (l.chars().all(|c| c == '-') || l.chars().all(|c| c == '*')) {
        return b(Kind::Divider, "");
    }
    b(Kind::P, l)
}

/// Which blocks are hidden inside a closed toggle (the indented blocks after it).
pub fn hidden_blocks(blocks: &[Block]) -> Vec<bool> {
    let mut out = Vec::with_capacity(blocks.len());
    let mut closed: Option<u8> = None;
    for b in blocks {
        if let Some(ci) = closed {
            if b.indent > ci {
                out.push(true);
                continue;
            }
            closed = None;
        }
        out.push(false);
        if b.kind == Kind::Toggle && !b.open {
            closed = Some(b.indent);
        }
    }
    out
}

pub fn numbering(blocks: &[Block]) -> Vec<usize> {
    let mut last: Vec<Option<Kind>> = vec![];
    let mut cnt: Vec<usize> = vec![];
    blocks
        .iter()
        .map(|b| {
            let d = b.indent as usize;
            if last.len() <= d {
                last.resize(d + 1, None);
                cnt.resize(d + 1, 0);
            }
            let n = if b.kind == Kind::Ol {
                cnt[d] = if last[d] == Some(Kind::Ol) { cnt[d] + 1 } else { 1 };
                cnt[d]
            } else {
                0
            };
            last[d] = Some(b.kind);
            last.truncate(d + 1);
            cnt.truncate(d + 1);
            n
        })
        .collect()
}

pub fn to_markdown(ws: &Workspace, p: &Page) -> String {
    let nums = numbering(&p.blocks);
    let mut out = format!("# {}{}\n\n", if p.icon.is_empty() { String::new() } else { format!("{} ", p.icon) }, ws.title_of(&p.id));
    for (i, b) in p.blocks.iter().enumerate() {
        let pad = "  ".repeat(b.indent as usize);
        let t = &b.text;
        let line = match b.kind {
            Kind::P => t.clone(),
            Kind::H1 => format!("# {t}"),
            Kind::H2 => format!("## {t}"),
            Kind::H3 => format!("### {t}"),
            Kind::Ul => format!("- {t}"),
            Kind::Ol => format!("{}. {t}", nums[i]),
            Kind::Todo => format!("- [{}] {t}", if b.checked { "x" } else { " " }),
            Kind::Quote => format!("> {t}"),
            Kind::Callout => format!("> {} {t}", b.icon.as_deref().unwrap_or("💡")),
            Kind::Code => format!("```\n{t}\n```"),
            Kind::Divider => "---".into(),
            Kind::Page => format!("[{}]()", b.page.as_deref().map(|x| ws.title_of(x)).unwrap_or_default()),
            Kind::Toggle => format!("- {t}"),
            Kind::Column | Kind::ColumnEnd => continue,
            Kind::Button => format!("[{t}]"),
            Kind::Image => format!("![]({})", b.src.as_deref().unwrap_or("")),
            Kind::Table => {
                let mut md = String::new();
                for (r, row) in b.rows.iter().enumerate() {
                    md.push_str(&format!("| {} |\n", row.join(" | ")));
                    if r == 0 {
                        md.push_str(&format!("|{}\n", " --- |".repeat(row.len().max(1))));
                    }
                }
                md.trim_end().to_string()
            }
            Kind::Database => match b.page.as_deref() {
                Some(dbid) if ws.is_db(dbid) => db_markdown(ws, dbid),
                _ => String::new(),
            },
        };
        out.push_str(&pad);
        out.push_str(&line);
        out.push('\n');
    }
    out
}

/// A database as a Markdown table (title + every property).
pub fn db_markdown(ws: &Workspace, dbid: &str) -> String {
    let Some(db) = ws.pages.get(dbid).and_then(|p| p.db.as_ref()) else { return String::new() };
    let titles = |id: &str| ws.title_of(id);
    let mut md = format!("**{}**\n\n| Name | {} |\n|{}\n", ws.title_of(dbid), db.props.iter().map(|p| p.name.clone()).collect::<Vec<_>>().join(" | "), " --- |".repeat(db.props.len() + 1));
    for r in ws.rows(dbid) {
        let row = &ws.pages[&r];
        let cells: Vec<String> = db.props.iter().map(|p| crate::db::value_text(row.props.get(&p.id), &titles).replace('|', "/")).collect();
        md.push_str(&format!("| {} | {} |\n", ws.title_of(&r), cells.join(" | ")));
    }
    md.trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_import() {
        assert_eq!(html_to_md("a <b>bold</b> &amp; <i>it</i>"), "a **bold** & *it*");
        assert_eq!(html_to_md(r#"see <a href="https://x.io">site</a>"#), "see [site](https://x.io)");
        assert_eq!(html_to_md("<code>&lt;div&gt;</code>"), "`<div>`");
        assert_eq!(html_to_md("one<div>two</div>"), "one\ntwo");
    }

    #[test]
    fn inline_parse() {
        let s = "a **b** *c* `d` [e](http://f)";
        let spans = parse_inline(s);
        let text: String = spans.iter().filter(|x| !x.style.marker).map(|x| &s[x.start..x.end]).collect();
        assert_eq!(text, "a b c d e");
        assert!(spans.iter().any(|x| x.style.bold && &s[x.start..x.end] == "b"));
        assert!(spans.iter().any(|x| x.url.as_deref() == Some("http://f") && &s[x.start..x.end] == "e"));
        // unmatched markers are plain text
        let s2 = "2 * 3 and a ** b";
        assert!(parse_inline(s2).iter().all(|x| !x.style.marker));
    }

    #[test]
    fn markdown_lines() {
        assert_eq!(md_line("## Hi").kind, Kind::H2);
        assert!(md_line("- [x] done").checked);
        assert_eq!(md_line("  - nested").indent, 1);
        assert_eq!(md_line("12. twelve").text, "twelve");
        assert_eq!(md_line("---").kind, Kind::Divider);
    }
}
