//! The Nation UI: sidebar, page header, block editor, menus and dialogs, all drawn with egui.

mod blocks;
mod dbview;
mod icons;
mod keys;
mod view;

use crate::update;
use crate::model::{self, Block, Kind, Page, Workspace, TYPES, char_len, char_to_byte};
use eframe::egui;
use egui::text::{CCursor, CCursorRange, LayoutJob, TextFormat};
use egui::text_edit::TextEditState;
use egui::{
    Align, Align2, Color32, Event, FontFamily, FontId, Frame, Id, Key, KeyboardShortcut, Layout, Margin, Modifiers, Order,
    Pos2, Rect, Sense, Stroke, StrokeKind, TextEdit, Ui, pos2, vec2,
};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

const TITLE: &str = "#title";

fn bid(id: &str) -> Id {
    Id::unique(("blk", id))
}
fn title_id() -> Id {
    Id::unique("page-title")
}
const EMOJIS: &[&str] = &[
    "📄", "📝", "📌", "📎", "📚", "📖", "📒", "🗂", "📅", "✅", "💡", "🔥", "⭐", "🚀", "🎯", "🧠", "💼", "🏠", "🎨", "🎵", "🎮",
    "🍳", "🌱", "🌍", "✈", "💰", "📈", "🛠", "🔒", "❤", "😀", "🤔", "👋", "🐱", "☕", "🧪", "⚡", "🎉", "🔔", "📦",
];

// ---------------------------------------------------------------------------------------------
// Colours

#[derive(Clone, Copy)]
struct Pal {
    bg: Color32,
    side: Color32,
    text: Color32,
    muted: Color32,
    faint: Color32,
    hover: Color32,
    active: Color32,
    border: Color32,
    code_bg: Color32,
    code_fg: Color32,
    callout: Color32,
    accent: Color32,
    danger: Color32,
}

fn pal(dark: bool) -> Pal {
    if dark {
        Pal {
            bg: Color32::from_rgb(25, 25, 25),
            side: Color32::from_rgb(32, 32, 32),
            text: Color32::from_rgb(227, 227, 225),
            muted: Color32::from_rgb(155, 155, 155),
            faint: Color32::from_rgb(110, 110, 110),
            hover: Color32::from_rgba_unmultiplied(255, 255, 255, 14),
            active: Color32::from_rgba_unmultiplied(255, 255, 255, 26),
            border: Color32::from_rgba_unmultiplied(255, 255, 255, 26),
            code_bg: Color32::from_rgb(40, 40, 40),
            code_fg: Color32::from_rgb(235, 110, 100),
            callout: Color32::from_rgb(38, 38, 38),
            accent: Color32::from_rgb(35, 131, 226),
            danger: Color32::from_rgb(235, 87, 87),
        }
    } else {
        Pal {
            bg: Color32::WHITE,
            side: Color32::from_rgb(247, 247, 245),
            text: Color32::from_rgb(55, 53, 47),
            muted: Color32::from_rgb(120, 119, 116),
            faint: Color32::from_rgb(165, 162, 154),
            hover: Color32::from_rgba_unmultiplied(55, 53, 47, 15),
            active: Color32::from_rgba_unmultiplied(55, 53, 47, 26),
            border: Color32::from_rgba_unmultiplied(55, 53, 47, 30),
            code_bg: Color32::from_rgb(245, 244, 242),
            code_fg: Color32::from_rgb(235, 87, 87),
            callout: Color32::from_rgb(241, 241, 239),
            accent: Color32::from_rgb(35, 131, 226),
            danger: Color32::from_rgb(224, 62, 62),
        }
    }
}

pub fn style(ctx: &egui::Context) {
    for dark in [false, true] {
        let p = pal(dark);
        let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        v.panel_fill = p.bg;
        v.window_fill = p.bg;
        v.extreme_bg_color = p.bg;
        v.override_text_color = Some(p.text);
        v.selection.bg_fill = p.accent.gamma_multiply(0.35);
        v.selection.stroke = Stroke::new(1.0, p.text);
        v.window_stroke = Stroke::new(1.0, p.border);
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
        v.hyperlink_color = p.text;
        v.text_cursor.stroke = Stroke::new(1.5, p.text);
        ctx.set_visuals_of(if dark { egui::Theme::Dark } else { egui::Theme::Light }, v);
    }
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = vec2(6.0, 0.0);
        s.text_styles.insert(egui::TextStyle::Body, FontId::proportional(15.0));
        s.text_styles.insert(egui::TextStyle::Button, FontId::proportional(14.0));
    });
}

fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

// ---------------------------------------------------------------------------------------------
// State

#[derive(Clone)]
enum Act {
    OpenPage(String),
    NewPage(Option<String>),
    RenamePage(String),
    DupPage(String),
    MovePick(String),
    Reorder(String, i32),
    Trash(String),
    TurnInto(String, Kind),
    DupBlock(String),
    MoveBlock(String, i32),
    DeleteBlock(String),
    CopyMd,
    ToggleWide,
    WrapRange(String, &'static str, (usize, usize)),
    ImportNotion,
    BlockMenu(String, Pos2),
    PageMenu(String, Pos2),
    Emoji(EmojiTarget, Pos2),
    EnsureNextText(String),
}

struct MItem {
    glyph: String,
    label: String,
    act: Option<Act>,
    danger: bool,
    on: bool,
}

impl MItem {
    fn new(glyph: &str, label: &str, act: Act) -> Self {
        MItem { glyph: glyph.into(), label: label.into(), act: Some(act), danger: false, on: false }
    }
    fn header(label: &str) -> Self {
        MItem { glyph: String::new(), label: label.into(), act: None, danger: false, on: false }
    }
    fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
    fn on(mut self, on: bool) -> Self {
        self.on = on;
        self
    }
}

struct Menu {
    pos: Pos2,
    items: Vec<MItem>,
}

struct Slash {
    block: String,
    at: usize,
    sel: usize,
    pos: Pos2,
}

#[derive(Clone)]
enum EmojiTarget {
    Page(String),
    Callout(String),
}

enum Modal {
    /// `moving`: pick where to move a page. `link`: insert a link to the chosen page into this
    /// block at this character position.
    Search { q: String, sel: usize, moving: Option<String>, link: Option<(String, usize)>, opened: bool },
    Trash { confirm: Option<String> },
}

struct Pending {
    target: String,
    a: usize,
    b: usize,
}

struct FocusInfo {
    block: String,
    galley: Arc<egui::Galley>,
}

pub struct App {
    ctx: egui::Context,
    ws: Workspace,
    path: PathBuf,
    dirty: Option<Instant>,
    pending: Option<Pending>,
    slash: Option<Slash>,
    menu: Option<Menu>,
    emoji: Option<(Pos2, EmojiTarget)>,
    modal: Option<Modal>,
    popup_rect: Option<Rect>,
    popup_born: u64,
    drag: Option<(String, Option<usize>)>,
    rects: Vec<(String, Rect)>,
    focus: Option<FocusInfo>,
    toolbar: Option<(String, Pos2, (usize, usize))>,
    db_pop: Option<dbview::DbPop>,
    /// The database block being drawn or edited (its own views apply), and the one a popup is for.
    vctx: Option<String>,
    pop_block: Option<String>,
    db_drag: Option<String>,
    images: crate::images::Images,
    /// A Notion import running in the background.
    import_job: Option<Arc<std::sync::Mutex<Option<Result<crate::import::Imported, String>>>>>,
    toolbar_rect: Option<Rect>,
    toast: Option<(String, Instant)>,
    title_sent: String,
    theme_set: Option<String>,
    updater: crate::update::Updater,
    frame: u64,
}

impl App {
    pub fn new(ctx: egui::Context, ws: Workspace, path: PathBuf) -> Self {
        let updater = update::Updater::start(ctx.clone());
        App {
            ctx,
            ws,
            path,
            dirty: None,
            pending: None,
            slash: None,
            menu: None,
            emoji: None,
            modal: None,
            popup_rect: None,
            popup_born: 0,
            drag: None,
            rects: vec![],
            focus: None,
            toolbar: None,
            db_pop: None,
            vctx: None,
            pop_block: None,
            db_drag: None,
            images: Default::default(),
            import_job: None,
            toolbar_rect: None,
            toast: None,
            title_sent: String::new(),
            theme_set: None,
            updater,
            frame: 0,
        }
    }

    fn touch(&mut self) {
        if self.dirty.is_none() {
            self.dirty = Some(Instant::now());
        }
        if let Some(p) = self.cur_page_mut() {
            p.updated = model::now();
        }
    }

    fn mark(&mut self) {
        if self.dirty.is_none() {
            self.dirty = Some(Instant::now());
        }
    }

    fn save_now(&mut self) {
        self.ws.save(&self.path);
        self.dirty = None;
    }

    fn cur(&self) -> Option<String> {
        self.ws.current.clone().filter(|c| self.ws.pages.contains_key(c))
    }

    fn cur_page_mut(&mut self) -> Option<&mut Page> {
        let c = self.cur()?;
        self.ws.pages.get_mut(&c)
    }

    fn blocks(&mut self) -> &mut Vec<Block> {
        let c = self.cur().expect("no page");
        &mut self.ws.pages.get_mut(&c).unwrap().blocks
    }

    fn toast(&mut self, msg: &str) {
        self.toast = Some((msg.into(), Instant::now()));
    }

    fn focus_block(&mut self, id: &str, at: usize) {
        self.pending = Some(Pending { target: id.into(), a: at, b: at });
    }

    fn close_popups(&mut self) {
        self.db_pop = None;
        self.menu = None;
        self.emoji = None;
        self.slash = None;
        self.popup_rect = None;
    }

    fn open_menu(&mut self, pos: Pos2, items: Vec<MItem>) {
        self.close_popups();
        self.menu = Some(Menu { pos, items });
        self.popup_born = self.frame;
    }

    // ---- pages -------------------------------------------------------------------------------

    fn open_page(&mut self, id: &str) {
        if !self.ws.pages.contains_key(id) {
            return;
        }
        self.close_popups();
        self.ws.current = Some(id.into());
        for a in self.ws.path_of(id) {
            if a != id {
                self.ws.pages.get_mut(&a).unwrap().open = true;
            }
        }
        self.mark();
    }

    fn new_page(&mut self, parent: Option<&str>) {
        let id = self.ws.new_page(parent, "");
        self.open_page(&id);
        self.pending = Some(Pending { target: TITLE.into(), a: 0, b: 0 });
        self.mark();
    }

    fn trash_page(&mut self, id: &str) {
        let Some(p) = self.ws.pages.get_mut(id) else { return };
        p.trashed = Some(model::now());
        let parent = p.parent.clone();
        let cur = self.cur().unwrap_or_default();
        if self.ws.descendants(id).contains(&cur) {
            let next = parent
                .filter(|x| self.ws.pages.contains_key(x) && !self.ws.is_trashed(x))
                .or_else(|| self.ws.root.iter().find(|r| !self.ws.is_trashed(r)).cloned());
            match next {
                Some(n) => self.open_page(&n),
                None => self.ws.current = None,
            }
        }
        self.mark();
        self.toast("Moved to Trash");
    }

    fn restore_page(&mut self, id: &str) {
        let Some(p) = self.ws.pages.get_mut(id) else { return };
        p.trashed = None;
        let parent = p.parent.clone();
        if let Some(par) = parent {
            if !self.ws.pages.contains_key(&par) || self.ws.is_trashed(&par) {
                if let Some(pp) = self.ws.pages.get_mut(&par) {
                    pp.children.retain(|c| c != id);
                }
                self.ws.pages.get_mut(id).unwrap().parent = None;
                self.ws.root.push(id.into());
            }
        }
        if self.ws.current.is_none() {
            self.ws.current = Some(id.into());
        }
        self.mark();
    }

    fn delete_forever(&mut self, id: &str) {
        let sib = self.ws.siblings_mut(id);
        sib.retain(|x| x != id);
        for d in self.ws.descendants(id) {
            self.ws.pages.remove(&d);
        }
        self.mark();
    }

    fn duplicate_page(&mut self, id: &str) {
        fn clone(ws: &mut Workspace, src: &str, parent: Option<String>, top: bool) -> String {
            let mut p = ws.pages[src].clone();
            let nid = model::uid();
            p.id = nid.clone();
            p.parent = parent;
            p.created = model::now();
            p.updated = model::now();
            if top {
                p.title = format!("{} (copy)", ws.title_of(src));
            }
            let kids = std::mem::take(&mut p.children);
            for b in &mut p.blocks {
                b.id = model::uid();
            }
            ws.pages.insert(nid.clone(), p);
            for k in kids {
                if ws.pages.contains_key(&k) && ws.pages[&k].trashed.is_none() {
                    let nk = clone(ws, &k, Some(nid.clone()), false);
                    let page = ws.pages.get_mut(&nid).unwrap();
                    page.children.push(nk.clone());
                    for b in &mut page.blocks {
                        if b.page.as_deref() == Some(k.as_str()) {
                            b.page = Some(nk.clone());
                        }
                    }
                }
            }
            nid
        }
        let parent = self.ws.pages[id].parent.clone();
        let nid = clone(&mut self.ws, id, parent, true);
        let sib = self.ws.siblings_mut(id);
        let at = sib.iter().position(|x| x == id).map(|i| i + 1).unwrap_or(sib.len());
        sib.insert(at, nid.clone());
        self.open_page(&nid);
    }

    fn move_page(&mut self, id: &str, target: Option<String>) {
        if let Some(t) = &target {
            if self.ws.descendants(id).contains(t) {
                return self.toast("Can't move a page inside itself");
            }
        }
        self.ws.siblings_mut(id).retain(|x| x != id);
        self.ws.pages.get_mut(id).unwrap().parent = target.clone();
        match target.and_then(|t| self.ws.pages.get_mut(&t)) {
            Some(t) => {
                t.children.push(id.into());
                t.open = true;
            }
            None => self.ws.root.push(id.into()),
        }
        self.mark();
        self.toast("Moved");
    }

    /// Insert `[Title](nation:ID)` into a block at a character position and put the cursor after it.
    fn insert_page_link(&mut self, block: &str, at: usize, page: &str) {
        let title = self.ws.title_of(page).replace(['[', ']'], "");
        let link = format!("[{title}](nation:{page})");
        let Some(i) = self.bidx(block) else { return };
        let b = &mut self.blocks()[i];
        let byte = char_to_byte(&b.text, at);
        b.text.insert_str(byte, &link);
        let end = at + char_len(&link);
        self.focus_block(block, end);
        self.touch();
    }

    /// Ask for a Notion export (.zip) and import it in the background.
    fn start_import(&mut self) {
        if self.import_job.is_some() {
            return self.toast("An import is already running");
        }
        let Some(path) = rfd::FileDialog::new().set_title("Choose your Notion export (.zip)").add_filter("Notion export", &["zip"]).pick_file() else { return };
        let slot = Arc::new(std::sync::Mutex::new(None));
        let (out, ctx) = (slot.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let res = crate::import::import(&path, &model::assets_dir());
            if let Ok(mut o) = out.lock() {
                *o = Some(res);
            }
            ctx.request_repaint();
        });
        self.import_job = Some(slot);
    }

    /// Called every frame: shows progress and adds the imported pages when the import finishes.
    pub(super) fn poll_import(&mut self) {
        let Some(job) = &self.import_job else { return };
        let done = job.lock().ok().and_then(|mut o| o.take());
        match done {
            None => {
                self.toast = Some(("Importing from Notion…".into(), Instant::now()));
                self.ctx.request_repaint_after(Duration::from_millis(250));
            }
            Some(res) => {
                self.import_job = None;
                match res {
                    Ok(imp) => {
                        let s = &imp.stats;
                        let msg = format!("Imported {} pages, {} databases ({} rows), {} images", s.pages, s.databases, s.rows, s.images);
                        for p in imp.pages {
                            self.ws.pages.insert(p.id.clone(), p);
                        }
                        self.ws.root.extend(imp.roots.iter().cloned());
                        if let Some(first) = imp.roots.first() {
                            self.open_page(first);
                        }
                        self.save_now();
                        self.toast(&msg);
                    }
                    Err(e) => self.toast(&format!("Import failed: {e}")),
                }
            }
        }
    }

    fn page_menu(&mut self, id: &str, pos: Pos2) {
        let items = vec![
            MItem::new("↗", "Open", Act::OpenPage(id.into())),
            MItem::new("+", "Add page inside", Act::NewPage(Some(id.into()))),
            MItem::new("✎", "Rename", Act::RenamePage(id.into())),
            MItem::new("⧉", "Duplicate", Act::DupPage(id.into())),
            MItem::new("→", "Move to…", Act::MovePick(id.into())),
            MItem::new("↑", "Move up", Act::Reorder(id.into(), -1)),
            MItem::new("↓", "Move down", Act::Reorder(id.into(), 1)),
            MItem::new("🗑", "Move to Trash", Act::Trash(id.into())).danger(),
        ];
        self.open_menu(pos, items);
    }

    // ---- blocks ------------------------------------------------------------------------------

    fn bidx(&mut self, id: &str) -> Option<usize> {
        self.blocks().iter().position(|b| b.id == id)
    }

    fn turn_into(&mut self, id: &str, kind: Kind) {
        let Some(i) = self.bidx(id) else { return };
        if !kind.is_text() {
            return self.insert_special(i, kind, false);
        }
        let b = &mut self.blocks()[i];
        b.kind = kind;
        if kind != Kind::Todo {
            b.checked = false;
        }
        if kind == Kind::Callout && b.icon.is_none() {
            b.icon = Some("💡".into());
        }
        let n = char_len(&b.text);
        self.focus_block(id, n);
        self.touch();
    }

    /// Insert `n` side-by-side columns (each with an empty line) at block `i`.
    fn insert_columns(&mut self, i: usize, n: usize) {
        let b = &self.blocks()[i];
        let empty = b.kind.is_text() && b.text.trim().is_empty();
        let indent = b.indent;
        let mut new = vec![];
        let mut first = None;
        for _ in 0..n {
            let mut c = Block::new(Kind::Column, "");
            c.ratio = Some(1.0);
            c.indent = indent;
            new.push(c);
            let mut line = Block::new(Kind::P, "");
            line.indent = indent;
            first.get_or_insert(line.id.clone());
            new.push(line);
        }
        new.push(Block::new(Kind::ColumnEnd, ""));
        let blocks = self.blocks();
        let at = if empty {
            blocks.remove(i);
            i
        } else {
            i + 1
        };
        for (k, b) in new.into_iter().enumerate() {
            blocks.insert(at + k, b);
        }
        self.touch();
        if let Some(f) = first {
            self.focus_block(&f, 0);
        }
    }

    /// Insert a non-text block after block `i` (or replace it if it's an empty text block).
    /// `full_db`: for `Kind::Page`, make the new sub-page a database.
    fn insert_special(&mut self, i: usize, kind: Kind, full_db: bool) {
        let cur = self.cur().unwrap();
        let b = &self.blocks()[i];
        let empty = b.kind.is_text() && b.text.trim().is_empty();
        let indent = b.indent;
        let mut nb = Block::new(kind, "");
        nb.indent = indent;
        match kind {
            Kind::Page if full_db => {
                let dbid = self.ws.new_database(Some(&cur), "");
                for _ in 0..3 {
                    self.ws.new_row(&dbid, "");
                }
                nb.page = Some(dbid);
            }
            Kind::Page => nb.page = Some(self.ws.new_page(Some(&cur), "")),
            Kind::Database => {
                let dbid = self.ws.new_database(Some(&cur), "");
                for _ in 0..3 {
                    self.ws.new_row(&dbid, "");
                }
                nb.page = Some(dbid);
            }
            Kind::Table => nb.rows = vec![vec![String::new(); 3]; 3],
            Kind::Image => match self.pick_image() {
                Some(name) => nb.src = Some(name),
                None => return,
            },
            _ => {}
        }
        let blocks = self.blocks();
        let at = if empty {
            blocks[i] = nb.clone();
            i
        } else {
            blocks.insert(i + 1, nb.clone());
            i + 1
        };
        self.touch();
        if kind == Kind::Page {
            let pid = nb.page.unwrap();
            self.open_page(&pid);
            self.pending = Some(Pending { target: TITLE.into(), a: 0, b: 0 });
            return;
        }
        let blocks = self.blocks();
        let next = match blocks.get(at + 1) {
            Some(n) if n.kind.is_text() => n.id.clone(),
            _ => {
                let p = Block::new(Kind::P, "");
                let id = p.id.clone();
                blocks.insert(at + 1, p);
                id
            }
        };
        self.focus_block(&next, 0);
    }

    fn block_menu(&mut self, id: &str, pos: Pos2) {
        let Some(i) = self.bidx(id) else { return };
        let b = self.blocks()[i].clone();
        let mut items = vec![];
        if b.kind.is_text() {
            items.push(MItem::header("Turn into"));
            for t in TYPES.iter().filter(|t| t.kind.is_text() && t.name != model::LINK_TO_PAGE) {
                items.push(MItem::new(t.glyph, t.name, Act::TurnInto(id.into(), t.kind)).on(t.kind == b.kind));
            }
            items.push(MItem::header(""));
        }
        if let (Kind::Page, Some(p)) = (b.kind, &b.page) {
            items.push(MItem::new("↗", "Open page", Act::OpenPage(p.clone())));
        }
        items.push(MItem::new("⧉", "Duplicate   Ctrl+D", Act::DupBlock(id.into())));
        items.push(MItem::new("↑", "Move up", Act::MoveBlock(id.into(), -1)));
        items.push(MItem::new("↓", "Move down", Act::MoveBlock(id.into(), 1)));
        items.push(MItem::new("✕", "Delete", Act::DeleteBlock(id.into())).danger());
        self.open_menu(pos, items);
    }

    fn dup_block(&mut self, id: &str) {
        let Some(i) = self.bidx(id) else { return };
        let src = self.blocks()[i].clone();
        if src.kind == Kind::Page {
            return self.toast("Duplicate the page itself to copy a sub-page");
        }
        let mut nb = src.clone();
        nb.id = model::uid();
        let n = char_len(&nb.text);
        let nid = nb.id.clone();
        self.blocks().insert(i + 1, nb);
        self.focus_block(&nid, n);
        self.touch();
    }

    fn move_block(&mut self, id: &str, dir: i32) {
        let Some(i) = self.bidx(id) else { return };
        let j = i as i32 + dir;
        let blocks = self.blocks();
        if j < 0 || j as usize >= blocks.len() {
            return;
        }
        blocks.swap(i, j as usize);
        self.touch();
    }

    fn wrap(&mut self, id: &str, marker: &'static str) {
        let range = self.cursor_of(id);
        self.wrap_range(id, marker, range);
    }

    fn wrap_range(&mut self, id: &str, marker: &'static str, range: Option<(usize, usize)>) {
        let Some(i) = self.bidx(id) else { return };
        let ctx_state = range;
        let b = &mut self.blocks()[i];
        if b.kind == Kind::Code {
            return;
        }
        let (s, e) = ctx_state.unwrap_or((char_len(&b.text), char_len(&b.text)));
        let (s, e) = (s.min(e), s.max(e));
        let (bs, be) = (char_to_byte(&b.text, s), char_to_byte(&b.text, e));
        let m = char_len(marker);
        if marker == "link" {
            let sel = b.text[bs..be].to_string();
            b.text.replace_range(bs..be, &format!("[{sel}](https://)"));
            let us = e + 3;
            self.pending = Some(Pending { target: id.into(), a: us, b: us + 8 });
        } else if bs >= marker.len() && b.text[..bs].ends_with(marker) && b.text[be..].starts_with(marker) {
            // Already formatted this way: toggle it off.
            b.text.replace_range(be..be + marker.len(), "");
            b.text.replace_range(bs - marker.len()..bs, "");
            self.pending = Some(Pending { target: id.into(), a: s - m, b: e - m });
        } else {
            b.text.insert_str(be, marker);
            b.text.insert_str(bs, marker);
            self.pending = Some(Pending { target: id.into(), a: s + m, b: e + m });
        }
        self.touch();
    }

    /// Cursor (primary, secondary) of a block's text editor as char indices.
    fn cursor_of(&self, id: &str) -> Option<(usize, usize)> {
        let st = TextEditState::load(&self.ctx, bid(id))?;
        let r = st.cursor.char_range()?;
        Some((r.primary.index.0, r.secondary.index.0))
    }

    fn apply(&mut self, act: Act) {
        match act {
            Act::OpenPage(id) => self.open_page(&id),
            Act::NewPage(p) => self.new_page(p.as_deref()),
            Act::RenamePage(id) => {
                self.open_page(&id);
                let n = char_len(&self.ws.pages[&id].title);
                self.pending = Some(Pending { target: TITLE.into(), a: n, b: n });
            }
            Act::DupPage(id) => self.duplicate_page(&id),
            Act::MovePick(id) => self.modal = Some(Modal::Search { q: String::new(), sel: 0, moving: Some(id), link: None, opened: true }),
            Act::Reorder(id, dir) => {
                let sib = self.ws.siblings_mut(&id);
                if let Some(i) = sib.iter().position(|x| *x == id) {
                    let j = i as i32 + dir;
                    if j >= 0 && (j as usize) < sib.len() {
                        sib.swap(i, j as usize);
                    }
                }
                self.mark();
            }
            Act::Trash(id) => self.trash_page(&id),
            Act::TurnInto(id, k) => self.turn_into(&id, k),
            Act::DupBlock(id) => self.dup_block(&id),
            Act::MoveBlock(id, d) => self.move_block(&id, d),
            Act::DeleteBlock(id) => {
                self.blocks().retain(|b| b.id != id);
                self.touch();
            }
            Act::CopyMd => {
                if let Some(c) = self.cur() {
                    let md = model::to_markdown(&self.ws, &self.ws.pages[&c]);
                    self.ctx.copy_text(md);
                    self.toast("Copied as Markdown");
                }
            }
            Act::ImportNotion => self.start_import(),
            Act::ToggleWide => {
                if let Some(p) = self.cur_page_mut() {
                    p.wide = !p.wide;
                }
                self.mark();
            }
            Act::WrapRange(id, m, r) => self.wrap_range(&id, m, Some(r)),
            Act::BlockMenu(id, pos) => self.block_menu(&id, pos),
            Act::PageMenu(id, pos) => self.page_menu(&id, pos),
            Act::Emoji(t, pos) => {
                self.close_popups();
                self.emoji = Some((pos, t));
                self.popup_born = self.frame;
            }
            Act::EnsureNextText(id) => {
                if let Some(i) = self.bidx(&id) {
                    let blocks = self.blocks();
                    let next = match blocks.get(i + 1) {
                        Some(n) if n.kind.is_text() => n.id.clone(),
                        _ => {
                            let b = Block::new(Kind::P, "");
                            let nid = b.id.clone();
                            blocks.insert(i + 1, b);
                            nid
                        }
                    };
                    self.focus_block(&next, 0);
                    self.touch();
                }
            }
        }
    }
}
