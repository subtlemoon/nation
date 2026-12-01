//! Import a Notion "Markdown & CSV" export (the .zip Notion emails you, or its extracted folder).
//!
//! Layout of an export:
//! - every page is `Title <32-hex id>.md`; its sub-pages live in a folder named `Title` next to it;
//! - a database is `Title <id>_all.csv` (one row per line, first column is the row title) with its
//!   row pages in a `Title` folder; a full-page database also has `Title <id>.md`;
//! - images and files are in `attachments/<uuid>/name.ext`, linked relatively from the pages.
//!
//! Notion leaves out page icons, relation and formula columns, and database views, so those can't
//! be recreated. Column types aren't in the CSV either; they're inferred from the values.

use crate::db::{self, Database, Prop, PropKind, Value, View, ViewKind};
use crate::model::{self, Block, Kind, Page};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Read;
use std::path::Path;

#[derive(Default, Debug)]
pub struct Stats {
    pub pages: usize,
    pub databases: usize,
    pub rows: usize,
    pub images: usize,
    pub files: usize,
}

pub struct Imported {
    /// All new pages (top-level ones have `parent: None`).
    pub pages: Vec<Page>,
    /// The top-level pages, in order.
    pub roots: Vec<String>,
    pub stats: Stats,
    /// Our page id → the export file it came from (for diagnostics).
    #[cfg_attr(not(test), allow(dead_code))]
    pub sources: HashMap<String, String>,
}

/// Read an export (.zip, possibly containing more zips, or a folder) and convert it.
/// Images and attachments are copied into `assets`.
pub fn import(path: &Path, assets: &Path) -> Result<Imported, String> {
    let mut files = BTreeMap::new();
    if path.is_dir() {
        read_dir(path, path, &mut files).map_err(|e| e.to_string())?;
    } else {
        let bytes = std::fs::read(path).map_err(|e| format!("couldn't read {}: {e}", path.display()))?;
        read_zip(bytes, "", &mut files)?;
    }
    if !files.keys().any(|k| k.ends_with(".md") || k.ends_with(".csv")) {
        return Err("This doesn't look like a Notion export (no .md or .csv files inside).".into());
    }
    std::fs::create_dir_all(assets).map_err(|e| e.to_string())?;
    Ok(Builder::new(files, assets).run())
}

fn read_zip(bytes: Vec<u8>, prefix: &str, out: &mut BTreeMap<String, Vec<u8>>) -> Result<(), String> {
    let mut ar = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| format!("not a valid zip file: {e}"))?;
    for i in 0..ar.len() {
        let mut f = ar.by_index(i).map_err(|e| e.to_string())?;
        if f.is_dir() {
            continue;
        }
        let name = f.name().map_err(|e| e.to_string())?.replace('\\', "/");
        let mut buf = Vec::with_capacity(f.size() as usize);
        f.read_to_end(&mut buf).map_err(|e| e.to_string())?;
        let full = format!("{prefix}{name}");
        if full.to_lowercase().ends_with(".zip") {
            // Large exports are split into Part-1.zip, Part-2.zip… inside the outer zip.
            read_zip(buf, "", out)?;
        } else {
            out.insert(full, buf);
        }
    }
    Ok(())
}

fn read_dir(root: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) -> std::io::Result<()> {
    for e in std::fs::read_dir(dir)? {
        let p = e?.path();
        if p.is_dir() {
            read_dir(root, &p, out)?;
        } else if let Ok(rel) = p.strip_prefix(root) {
            out.insert(rel.to_string_lossy().replace('\\', "/"), std::fs::read(&p)?);
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Paths and names

/// "Finance 28cc62f07d9580a3bbd0e397ae77661f_all" → ("Finance", Some(id), true)
fn split_name(stem: &str) -> (String, Option<String>, bool) {
    let (stem, all) = match stem.strip_suffix("_all") {
        Some(s) => (s, true),
        None => (stem, false),
    };
    if let Some(pos) = stem.rfind(' ') {
        let id = &stem[pos + 1..];
        if id.len() == 32 && id.chars().all(|c| c.is_ascii_hexdigit()) {
            return (stem[..pos].to_string(), Some(id.to_lowercase()), all);
        }
    }
    (stem.to_string(), None, all)
}

fn dir_of(path: &str) -> &str {
    path.rfind('/').map(|i| &path[..i]).unwrap_or("")
}

fn file_of(path: &str) -> &str {
    path.rfind('/').map(|i| &path[i + 1..]).unwrap_or(path)
}

fn stem_ext(file: &str) -> (&str, String) {
    match file.rfind('.') {
        Some(i) => (&file[..i], file[i + 1..].to_lowercase()),
        None => (file, String::new()),
    }
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Resolve `href` relative to the folder `base`, collapsing `.` and `..`.
fn join(base: &str, href: &str) -> String {
    let mut parts: Vec<&str> = if base.is_empty() { vec![] } else { base.split('/').collect() };
    for seg in href.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}

// ---------------------------------------------------------------------------------------------

struct Node {
    title: String,
    md: Option<String>,
    csv: Option<String>,
    /// Our page id.
    id: String,
}

struct Builder<'a> {
    files: BTreeMap<String, Vec<u8>>,
    assets: &'a Path,
    nodes: HashMap<String, Node>,
    /// folder path → notion id of the page/database that owns it
    folder_owner: HashMap<String, String>,
    /// attachment path → stored asset file name
    copied: HashMap<String, String>,
    pages: HashMap<String, Page>,
    stats: Stats,
}

impl<'a> Builder<'a> {
    fn new(files: BTreeMap<String, Vec<u8>>, assets: &'a Path) -> Self {
        Builder { files, assets, nodes: HashMap::new(), folder_owner: HashMap::new(), copied: HashMap::new(), pages: HashMap::new(), stats: Stats::default() }
    }

    fn text(&self, path: &str) -> String {
        self.files.get(path).map(|b| String::from_utf8_lossy(b).trim_start_matches('\u{feff}').replace("\r\n", "\n")).unwrap_or_default()
    }

    fn parent_nid(&self, nid: &str) -> Option<String> {
        let n = &self.nodes[nid];
        let path = n.md.as_ref().or(n.csv.as_ref())?;
        self.folder_owner.get(dir_of(path)).cloned().filter(|p| p != nid)
    }

    fn is_db(&self, nid: &str) -> bool {
        self.nodes.get(nid).is_some_and(|n| n.csv.is_some())
    }

    fn run(mut self) -> Imported {
        // 1. Index every page and database by its Notion id.
        let paths: Vec<String> = self.files.keys().cloned().collect();
        for path in &paths {
            let (stem, ext) = stem_ext(file_of(path));
            if ext != "md" && ext != "csv" {
                continue;
            }
            let (name, nid, all) = split_name(stem);
            let Some(nid) = nid else { continue };
            let node = self.nodes.entry(nid.clone()).or_insert_with(|| Node { title: name.clone(), md: None, csv: None, id: model::uid() });
            if ext == "md" {
                node.md = Some(path.clone());
            } else if all || node.csv.is_none() {
                node.csv = Some(path.clone());
            }
            let folder = format!("{}{}{}", dir_of(path), if dir_of(path).is_empty() { "" } else { "/" }, name);
            // Notion adds a short id when two siblings share a name: "Money (1) 372c-5b2a".
            let short = format!("{folder} {}-{}", &nid[..4], &nid[28..]);
            self.folder_owner.insert(short, nid.clone());
            self.folder_owner.entry(folder).or_insert(nid);
        }
        // Titles from the "# Title" line where there is one.
        let nids: Vec<String> = self.nodes.keys().cloned().collect();
        for nid in &nids {
            if let Some(md) = self.nodes[nid].md.clone() {
                if let Some(t) = self.text(&md).lines().next().and_then(|l| l.strip_prefix("# ")) {
                    self.nodes.get_mut(nid).unwrap().title = t.trim().to_string();
                }
            }
        }

        // 2. Create the pages (rows are filled in by their database).
        let mut rows_of: HashMap<String, Vec<String>> = HashMap::new();
        let mut children: HashMap<Option<String>, Vec<String>> = HashMap::new();
        for nid in &nids {
            let parent = self.parent_nid(nid);
            match &parent {
                Some(p) if self.is_db(p) => rows_of.entry(p.clone()).or_default().push(nid.clone()),
                _ => children.entry(parent.clone()).or_default().push(nid.clone()),
            }
        }
        for nid in &nids {
            let n = &self.nodes[nid];
            let parent = self.parent_nid(nid).map(|p| self.nodes[&p].id.clone());
            let page = Page {
                id: n.id.clone(),
                title: n.title.clone(),
                parent,
                created: model::now(),
                updated: model::now(),
                ..Default::default()
            };
            self.pages.insert(n.id.clone(), page);
        }

        // 3. Databases: properties and rows from the CSV.
        let mut row_props: HashMap<String, HashSet<String>> = HashMap::new();
        let db_nids: Vec<String> = nids.iter().filter(|n| self.is_db(n)).cloned().collect();
        for nid in &db_nids {
            let headers = self.build_database(nid, rows_of.remove(nid).unwrap_or_default());
            for r in self.pages[&self.nodes[nid].id].children.clone() {
                row_props.insert(r, headers.clone());
            }
            self.stats.databases += 1;
        }

        // 4. Page contents.
        for nid in &nids {
            let Some(md) = self.nodes[nid].md.clone() else { continue };
            if self.is_db(nid) {
                // A full-page database's own .md only holds a link to its CSV and view settings.
                let sort = parse_view_settings(&self.text(&md));
                self.apply_sort(nid, sort);
                continue;
            }
            let id = self.nodes[nid].id.clone();
            let skip = row_props.get(&id).cloned();
            let blocks = self.convert(&md, nid, skip.as_ref());
            self.pages.get_mut(&id).unwrap().blocks = if blocks.is_empty() { vec![Block::new(Kind::P, "")] } else { blocks };
            if row_props.contains_key(&id) {
                self.stats.rows += 1;
            } else {
                self.stats.pages += 1;
            }
        }

        // 5. Children in the order the parent page links to them, then by title.
        let mut roots = vec![];
        for (parent, mut kids) in children {
            let order = parent.as_ref().map(|p| self.link_order(p)).unwrap_or_default();
            kids.sort_by_key(|k| (order.iter().position(|x| x == k).unwrap_or(usize::MAX), self.nodes[k].title.to_lowercase()));
            let ids: Vec<String> = kids.iter().map(|k| self.nodes[k].id.clone()).collect();
            match parent {
                Some(p) => {
                    let pid = self.nodes[&p].id.clone();
                    self.pages.get_mut(&pid).unwrap().children.extend(ids);
                }
                None => roots = ids,
            }
        }
        // Pages whose parent couldn't be found become top-level too.
        for p in self.pages.values_mut() {
            if p.parent.is_none() && !roots.contains(&p.id) {
                roots.push(p.id.clone());
            }
        }
        let sources = self.nodes.values().filter_map(|n| n.md.clone().or(n.csv.clone()).map(|p| (n.id.clone(), p))).collect();
        Imported { pages: self.pages.into_values().collect(), roots, stats: self.stats, sources }
    }

    /// Notion ids of the pages/databases a page links to, in order of appearance.
    fn link_order(&self, nid: &str) -> Vec<String> {
        let Some(md) = self.nodes[nid].md.clone() else { return vec![] };
        let text = self.text(&md);
        let mut out = vec![];
        for (_, href) in find_links(&text) {
            let (stem, _) = stem_ext(file_of(&href));
            if let (_, Some(id), _) = split_name(&percent_decode(stem)) {
                if !out.contains(&id) {
                    out.push(id);
                }
            }
        }
        out
    }

    fn apply_sort(&mut self, nid: &str, sort: Option<(String, bool)>) {
        let Some((name, desc)) = sort else { return };
        let id = self.nodes[nid].id.clone();
        if let Some(db) = self.pages.get_mut(&id).and_then(|p| p.db.as_mut()) {
            let prop = db.props.iter().find(|p| p.name.eq_ignore_ascii_case(&name)).map(|p| p.id.clone());
            if let (Some(pid), Some(v)) = (prop, db.views.first_mut()) {
                v.sort = Some((pid, desc));
            }
        }
    }

    /// Build the database's schema and rows from its CSV. Returns the column names (so the
    /// "Key: value" lines repeated at the top of each row page can be skipped).
    fn build_database(&mut self, nid: &str, row_nids: Vec<String>) -> HashSet<String> {
        let csv_path = self.nodes[nid].csv.clone().unwrap();
        let db_id = self.nodes[nid].id.clone();
        let data = self.text(&csv_path);
        let mut rdr = csv::ReaderBuilder::new().flexible(true).from_reader(data.as_bytes());
        let headers: Vec<String> = rdr.headers().map(|h| h.iter().map(|s| s.trim().to_string()).collect()).unwrap_or_default();
        let records: Vec<Vec<String>> = rdr.records().filter_map(|r| r.ok()).map(|r| r.iter().map(|s| s.trim().to_string()).collect()).collect();
        let csv_dir = dir_of(&csv_path).to_string();

        // Columns after the first (the title) become properties with inferred types.
        let mut props: Vec<Prop> = vec![];
        for (ci, name) in headers.iter().enumerate().skip(1) {
            let vals: Vec<&str> = records.iter().map(|r| r.get(ci).map(|s| s.as_str()).unwrap_or("")).collect();
            let kind = infer_kind(name, &vals);
            let mut p = Prop::new(name, kind);
            p.options.clear();
            if kind.has_options() {
                let mut seen: Vec<String> = vec![];
                for v in &vals {
                    for o in split_options(v, kind) {
                        if !seen.contains(&o) {
                            seen.push(o);
                        }
                    }
                }
                for (i, o) in seen.iter().enumerate() {
                    p.options.push(db::opt(o, &option_color(o, i)));
                }
            }
            props.push(p);
        }

        // Match each CSV line to its row page by title (in order, for duplicate titles).
        let mut by_title: HashMap<String, Vec<String>> = HashMap::new();
        for r in &row_nids {
            by_title.entry(self.nodes[r].title.trim().to_lowercase()).or_default().push(r.clone());
        }
        for v in by_title.values_mut() {
            v.reverse(); // pop() takes them in file order
        }
        let mut order = vec![];
        let mut used = HashSet::new();
        for rec in &records {
            let title = rec.first().cloned().unwrap_or_default();
            let row_nid = by_title.get_mut(&title.trim().to_lowercase()).and_then(|v| v.pop());
            let row_id = match &row_nid {
                Some(r) => {
                    used.insert(r.clone());
                    self.nodes[r].id.clone()
                }
                None => {
                    // A row without its own page in the export.
                    let id = model::uid();
                    self.pages.insert(id.clone(), Page { id: id.clone(), title: title.clone(), parent: Some(db_id.clone()), created: model::now(), updated: model::now(), blocks: vec![Block::new(Kind::P, "")], ..Default::default() });
                    self.stats.rows += 1;
                    id
                }
            };
            let mut values = BTreeMap::new();
            for (pi, p) in props.iter().enumerate() {
                let raw = rec.get(pi + 1).map(|s| s.as_str()).unwrap_or("");
                if let Some(v) = self.parse_value(raw, p.kind, &csv_dir) {
                    values.insert(p.id.clone(), v);
                }
            }
            if let Some(page) = self.pages.get_mut(&row_id) {
                page.props = values;
                if page.title.is_empty() {
                    page.title = title;
                }
            }
            order.push(row_id);
        }
        // Row pages that weren't in the CSV still belong to the database.
        for r in row_nids.iter().filter(|r| !used.contains(*r)) {
            order.push(self.nodes[r].id.clone());
        }

        let mut views = vec![View::new(ViewKind::Table)];
        if let Some(g) = props.iter().find(|p| p.kind == PropKind::Status).or_else(|| props.iter().find(|p| p.kind == PropKind::Select)) {
            let mut v = View::new(ViewKind::Board);
            v.by = Some(g.id.clone());
            views.push(v);
        }
        if let Some(d) = props.iter().find(|p| p.kind == PropKind::Date) {
            let mut v = View::new(ViewKind::Calendar);
            v.by = Some(d.id.clone());
            views.push(v);
        }
        let page = self.pages.get_mut(&db_id).unwrap();
        page.db = Some(Database { props, views, view: 0 });
        page.children = order;
        page.blocks.clear();
        headers.into_iter().collect()
    }

    fn parse_value(&mut self, raw: &str, kind: PropKind, base: &str) -> Option<Value> {
        let raw = raw.trim();
        if raw.is_empty() {
            return None;
        }
        Some(match kind {
            PropKind::Number => Value::Number(parse_number(raw)?),
            PropKind::Checkbox => Value::Check(raw.eq_ignore_ascii_case("yes")),
            PropKind::Date => {
                let (start, end) = parse_date_range(raw)?;
                Value::Date { start, end }
            }
            PropKind::Select | PropKind::Status | PropKind::MultiSelect => Value::Options(split_options(raw, kind)),
            PropKind::Relation => {
                let ids: Vec<String> = relation_targets(raw).iter().filter_map(|href| self.resolve_page(base, href)).collect();
                if ids.is_empty() {
                    return Some(Value::Text(raw.to_string()));
                }
                Value::Pages(ids)
            }
            _ => Value::Text(self.rewrite_inline(raw, base)),
        })
    }

    /// Our page id for a link to another exported page or database.
    fn resolve_page(&self, base: &str, href: &str) -> Option<String> {
        let path = join(base, &percent_decode(href));
        let (stem, ext) = stem_ext(file_of(&path));
        if ext != "md" && ext != "csv" {
            return None;
        }
        let (_, nid, _) = split_name(stem);
        nid.and_then(|n| self.nodes.get(&n)).map(|n| n.id.clone())
    }

    /// Copy an attachment into the assets folder (once) and return its stored name.
    fn copy_asset(&mut self, base: &str, href: &str) -> Option<String> {
        let path = join(base, &percent_decode(href));
        if let Some(name) = self.copied.get(&path) {
            return Some(name.clone());
        }
        let bytes = self.files.get(&path)?;
        let (_, ext) = stem_ext(file_of(&path));
        let name = format!("{}.{}", model::uid(), if ext.is_empty() { "bin".into() } else { ext });
        std::fs::write(self.assets.join(&name), bytes).ok()?;
        self.copied.insert(path, name.clone());
        Some(name)
    }

    /// Rewrite inline links: other pages → `nation:ID`, attachments → `asset:FILE`; drop HTML.
    fn rewrite_inline(&mut self, text: &str, base: &str) -> String {
        let mut out = String::new();
        let mut rest = text;
        while let Some(start) = rest.find('[') {
            let Some((label, href, len)) = link_at(&rest[start..]) else {
                out.push_str(&rest[..start + 1]);
                rest = &rest[start + 1..];
                continue;
            };
            let image = start > 0 && rest[..start].ends_with('!');
            out.push_str(&rest[..if image { start - 1 } else { start }]);
            let target = if href.starts_with("http://") || href.starts_with("https://") || href.starts_with("mailto:") {
                Some(href.to_string())
            } else if let Some(id) = self.resolve_page(base, href) {
                Some(format!("nation:{id}"))
            } else {
                self.copy_asset(base, href).map(|n| {
                    self.stats.files += 1;
                    format!("asset:{n}")
                })
            };
            let label = if label.is_empty() { "link" } else { label };
            match target {
                Some(t) => out.push_str(&format!("[{}]({t})", label.replace(['[', ']'], ""))),
                None => out.push_str(label),
            }
            rest = &rest[start + len..];
        }
        out.push_str(rest);
        strip_html(&out)
    }

    /// Convert one page's Markdown into blocks.
    fn convert(&mut self, md_path: &str, nid: &str, skip_props: Option<&HashSet<String>>) -> Vec<Block> {
        let text = self.text(md_path);
        let base = dir_of(md_path).to_string();
        let mut lines: Vec<&str> = text.lines().collect();
        // Drop the "# Title" line, and for database rows the "Key: value" lines that repeat the
        // property values.
        if lines.first().is_some_and(|l| l.starts_with("# ")) {
            lines.remove(0);
        }
        while lines.first().is_some_and(|l| l.trim().is_empty()) {
            lines.remove(0);
        }
        if let Some(keys) = skip_props {
            while let Some(l) = lines.first() {
                match l.split_once(": ").or_else(|| l.strip_suffix(':').map(|k| (k, ""))) {
                    Some((k, _)) if keys.contains(k.trim()) => {
                        lines.remove(0);
                    }
                    _ => break,
                }
            }
        }
        let my_id = self.nodes[nid].id.clone();
        let mut blocks: Vec<Block> = vec![];
        let mut i = 0;
        let mut callout_depth: u8 = 0;
        while i < lines.len() {
            let raw = lines[i];
            let line = raw.trim_end();
            let trimmed = line.trim_start();
            let lead = line.len() - trimmed.len();
            let indent = ((lead / 4) as u8).min(6) + callout_depth;
            i += 1;
            if trimmed.is_empty() {
                continue;
            }
            // View settings Notion writes after a database link ("sort: …", "filters: …").
            if (trimmed == "sort:" || trimmed == "filters:" || trimmed.starts_with("sort: ") && trimmed.len() < 7 || trimmed.starts_with("filters: ") && trimmed.len() < 10) && lead == 0 {
                while i < lines.len() && !lines[i].trim().is_empty() {
                    i += 1;
                }
                continue;
            }
            // Callouts: <aside> … </aside>. The first paragraph is the callout's text; the rest is
            // indented under it.
            if trimmed == "<aside>" {
                let mut j = i;
                while j < lines.len() && lines[j].trim().is_empty() {
                    j += 1;
                }
                if j < lines.len() && lines[j].trim() == "</aside>" {
                    i = j + 1;
                    continue;
                }
                let mut first = lines[j].trim().to_string();
                let mut icon = "💡".to_string();
                if first.starts_with("<img") {
                    if let Some(end) = first.find("/>") {
                        let tag = first[..end].to_string();
                        icon = notion_icon_emoji(&tag);
                        first = first[end + 2..].trim().to_string();
                    }
                }
                let mut b = Block::new(Kind::Callout, self.rewrite_inline(&first, &base));
                b.icon = Some(icon);
                b.indent = indent;
                blocks.push(b);
                i = j + 1;
                callout_depth += 1;
                continue;
            }
            if trimmed == "</aside>" {
                callout_depth = callout_depth.saturating_sub(1);
                continue;
            }
            // Code fences
            if trimmed.starts_with("```") {
                let mut code = vec![];
                while i < lines.len() && !lines[i].trim_start().starts_with("```") {
                    code.push(lines[i].get(lead.min(lines[i].len() - lines[i].trim_start().len())..).unwrap_or(lines[i]));
                    i += 1;
                }
                i += 1;
                let mut b = Block::new(Kind::Code, code.join("\n"));
                b.indent = indent;
                blocks.push(b);
                continue;
            }
            if trimmed == "---" || trimmed == "***" {
                let mut b = Block::new(Kind::Divider, "");
                b.indent = indent;
                blocks.push(b);
                continue;
            }
            // Tables
            if trimmed.starts_with('|') {
                let mut rows = vec![];
                let mut k = i - 1;
                while k < lines.len() && lines[k].trim_start().starts_with('|') {
                    let row = lines[k].trim();
                    let cells: Vec<String> = row.trim_matches('|').split('|').map(|c| self.rewrite_inline(c.trim(), &base)).collect();
                    if !cells.iter().all(|c| c.chars().all(|ch| ch == '-' || ch == ':' || ch == ' ') && !c.is_empty()) {
                        rows.push(cells);
                    }
                    k += 1;
                }
                i = k;
                let mut b = Block::new(Kind::Table, "");
                b.rows = rows;
                b.indent = indent;
                blocks.push(b);
                continue;
            }
            // A line that is only an image or a link: image / sub-page / database blocks.
            if let Some((label, href, len)) = link_at(trimmed.trim_start_matches('!')) {
                if len == trimmed.trim_start_matches('!').len() {
                    let is_image = trimmed.starts_with('!');
                    if is_image && crate::images::is_image(Path::new(&percent_decode(href))) {
                        if let Some(name) = self.copy_asset(&base, href) {
                            let mut b = Block::new(Kind::Image, "");
                            b.src = Some(name);
                            b.indent = indent;
                            blocks.push(b);
                            self.stats.images += 1;
                            continue;
                        }
                    }
                    if let Some(target) = self.resolve_page(&base, href) {
                        let target_is_db = self.pages.get(&target).is_some_and(|p| p.db.is_some());
                        let child = self.pages.get(&target).is_some_and(|p| p.parent.as_deref() == Some(my_id.as_str()));
                        if target_is_db || child {
                            let mut b = Block::new(if target_is_db { Kind::Database } else { Kind::Page }, "");
                            b.page = Some(target);
                            b.indent = indent;
                            blocks.push(b);
                            continue;
                        }
                    }
                    let _ = label;
                }
            }
            // Lists, to-dos, quotes, headings, paragraphs.
            let (kind, body, checked) = if let Some(r) = trimmed.strip_prefix("- [ ] ") {
                (Kind::Todo, r, false)
            } else if let Some(r) = trimmed.strip_prefix("- [x] ").or_else(|| trimmed.strip_prefix("- [X] ")) {
                (Kind::Todo, r, true)
            } else if let Some(r) = trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("* ")).or_else(|| trimmed.strip_prefix("+ ")) {
                (Kind::Ul, r, false)
            } else if let Some(r) = trimmed.strip_prefix("### ") {
                (Kind::H3, r, false)
            } else if let Some(r) = trimmed.strip_prefix("## ") {
                (Kind::H2, r, false)
            } else if let Some(r) = trimmed.strip_prefix("# ") {
                (Kind::H1, r, false)
            } else if let Some(r) = trimmed.strip_prefix("> ").or_else(|| (trimmed == ">").then_some("")) {
                (Kind::Quote, r, false)
            } else if let Some(r) = ordered_item(trimmed) {
                (Kind::Ol, r, false)
            } else {
                (Kind::P, trimmed, false)
            };
            let mut body = body.to_string();
            // Paragraph continuation lines (soft line breaks) belong to the same block.
            if kind == Kind::P {
                while i < lines.len() {
                    let next = lines[i].trim();
                    if next.is_empty() || is_block_start(next) {
                        break;
                    }
                    body.push('\n');
                    body.push_str(next);
                    i += 1;
                }
            }
            let mut b = Block::new(kind, self.rewrite_inline(&body, &base));
            b.checked = checked;
            b.indent = indent;
            blocks.push(b);
        }
        blocks
    }
}

fn is_block_start(l: &str) -> bool {
    l.starts_with("- ") || l.starts_with("* ") || l.starts_with("+ ") || l.starts_with('#') || l.starts_with("> ") || l.starts_with("```")
        || l.starts_with('|') || l.starts_with("<aside") || l.starts_with("</aside") || l == "---" || ordered_item(l).is_some()
        || (l.starts_with("![") || l.starts_with('[')) && link_at(l.trim_start_matches('!')).is_some_and(|(_, _, n)| n == l.trim_start_matches('!').len())
}

fn ordered_item(l: &str) -> Option<&str> {
    let d = l.chars().take_while(|c| c.is_ascii_digit()).count();
    (d > 0 && d < 4).then(|| l[d..].strip_prefix(". ")).flatten()
}

/// `[label](href)` at the start of `s`: (label, href, bytes consumed).
fn link_at(s: &str) -> Option<(&str, &str, usize)> {
    if !s.starts_with('[') {
        return None;
    }
    let mut depth = 0;
    let mut close = None;
    for (i, c) in s.char_indices() {
        match c {
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth == 0 {
                    close = Some(i);
                    break;
                }
            }
            _ => {}
        }
    }
    let close = close?;
    let rest = &s[close + 1..];
    if !rest.starts_with('(') {
        return None;
    }
    let end = rest.find(')')?;
    Some((&s[1..close], &rest[1..end], close + 1 + end + 1))
}

fn find_links(text: &str) -> Vec<(String, String)> {
    let mut out = vec![];
    let mut rest = text;
    while let Some(p) = rest.find('[') {
        match link_at(&rest[p..]) {
            Some((l, h, n)) => {
                out.push((l.to_string(), h.to_string()));
                rest = &rest[p + n..];
            }
            None => rest = &rest[p + 1..],
        }
    }
    out
}

fn strip_html(s: &str) -> String {
    let mut out = s.to_string();
    for tag in ["<u>", "</u>", "<br>", "<br/>", "<br />", "<strong>", "</strong>", "<em>", "</em>"] {
        out = out.replace(tag, if tag.starts_with("<br") { "\n" } else { "" });
    }
    // Inline Notion icons: <img src=".../icons/..." ... />
    while let Some(a) = out.find("<img ") {
        match out[a..].find("/>").or_else(|| out[a..].find('>')) {
            Some(e) => {
                let end = a + e + if out[a + e..].starts_with("/>") { 2 } else { 1 };
                out.replace_range(a..end, "");
            }
            None => break,
        }
    }
    out.trim().to_string()
}

/// Notion's built-in icons ("info-alternate_gray.svg" …) → a similar emoji.
fn notion_icon_emoji(tag: &str) -> String {
    let t = tag.to_lowercase();
    let pairs = [
        ("info", "ℹ"), ("list", "📋"), ("check", "✅"), ("warning", "⚠"), ("alert", "⚠"), ("light", "💡"), ("bulb", "💡"),
        ("star", "⭐"), ("book", "📖"), ("calendar", "📅"), ("pin", "📌"), ("flag", "🚩"), ("heart", "❤"), ("fire", "🔥"),
        ("graduate", "🎓"), ("cash", "💵"), ("money", "💵"), ("airplane", "✈"), ("target", "🎯"), ("question", "❓"),
    ];
    pairs.iter().find(|(k, _)| t.contains(k)).map(|(_, e)| e.to_string()).unwrap_or_else(|| "💡".into())
}

/// "sort: \nDate: descending" in a database's page → ("Date", true)
fn parse_view_settings(text: &str) -> Option<(String, bool)> {
    let mut lines = text.lines().map(str::trim);
    while let Some(l) = lines.next() {
        if l.starts_with("sort:") {
            let next = lines.next()?;
            let (name, dir) = next.rsplit_once(": ")?;
            return Some((name.trim().to_string(), dir.trim().eq_ignore_ascii_case("descending")));
        }
    }
    None
}

/// "July 11, 2025 8:00 PM (EDT) → 9:00 PM" → ("2025-07-11T20:00", Some("2025-07-11T21:00")).
fn parse_date_range(raw: &str) -> Option<(String, Option<String>)> {
    let mut parts = raw.split('→');
    let start = db::to_iso(parts.next()?)?;
    let end = match parts.next().map(str::trim) {
        None | Some("") => None,
        Some(e) => match db::to_iso(e) {
            Some(d) => Some(d),
            None => {
                // An end that's only a time is on the same day as the start.
                let date = &start[..10];
                let t = e.split(" (").next().unwrap_or(e).trim();
                let time = chrono::NaiveTime::parse_from_str(t, "%I:%M %p").or_else(|_| chrono::NaiveTime::parse_from_str(t, "%H:%M")).ok()?;
                Some(format!("{date}T{}", time.format("%H:%M")))
            }
        },
    };
    Some((start, end))
}

fn parse_number(s: &str) -> Option<f64> {
    let t: String = s.chars().filter(|c| !matches!(c, '$' | '€' | '£' | ',' | '%' | ' ')).collect();
    t.parse().ok()
}

fn relation_targets(raw: &str) -> Vec<String> {
    // "Name (path%20id.md), Other (path.md)"
    let mut out = vec![];
    let mut rest = raw;
    while let Some(open) = rest.find('(') {
        let Some(close) = rest[open..].find(')') else { break };
        let inner = &rest[open + 1..open + close];
        if inner.ends_with(".md") || inner.ends_with(".csv") {
            out.push(inner.to_string());
        }
        rest = &rest[open + close + 1..];
    }
    out
}

fn split_options(v: &str, kind: PropKind) -> Vec<String> {
    let v = v.trim();
    if v.is_empty() {
        return vec![];
    }
    if kind == PropKind::MultiSelect {
        v.split(", ").map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect()
    } else {
        vec![v.to_string()]
    }
}

/// Guess a column's type from its name and values.
fn infer_kind(name: &str, vals: &[&str]) -> PropKind {
    let non: Vec<&str> = vals.iter().map(|v| v.trim()).filter(|v| !v.is_empty()).collect();
    let lname = name.to_lowercase();
    if non.is_empty() {
        // Nothing to go on but the column's name.
        let has = |words: &[&str]| words.iter().any(|w| lname.contains(w));
        return if lname == "status" {
            PropKind::Status
        } else if has(&["date", "due", "deadline", "when"]) {
            PropKind::Date
        } else if has(&["amount", "cost", "price", "total", "budget", "number"]) {
            PropKind::Number
        } else if has(&["tags", "labels"]) {
            PropKind::MultiSelect
        } else {
            PropKind::Text
        };
    }
    if non.iter().all(|v| v.eq_ignore_ascii_case("yes") || v.eq_ignore_ascii_case("no")) {
        return PropKind::Checkbox;
    }
    if non.iter().all(|v| parse_number(v).is_some()) {
        return PropKind::Number;
    }
    if non.iter().all(|v| parse_date_range(v).is_some()) {
        return PropKind::Date;
    }
    if non.iter().all(|v| v.starts_with("http://") || v.starts_with("https://")) {
        return PropKind::Url;
    }
    if non.iter().all(|v| v.contains('@') && !v.contains(' ') && v.contains('.')) {
        return PropKind::Email;
    }
    if non.iter().any(|v| v.contains(".md)")) {
        return PropKind::Relation;
    }
    if lname.contains("phone") {
        return PropKind::Phone;
    }
    if lname.contains("email") || lname.contains("e-mail") {
        return PropKind::Email;
    }
    let short = |v: &&str| v.chars().count() <= 32;
    if lname == "status" && non.iter().all(short) {
        return PropKind::Status;
    }
    let distinct: HashSet<&str> = non.iter().copied().collect();
    if non.iter().any(|v| v.contains(", ")) {
        let parts: Vec<&str> = non.iter().flat_map(|v| v.split(", ")).collect();
        let dp: HashSet<&str> = parts.iter().copied().collect();
        if parts.iter().all(short) && dp.len() <= 30 && dp.len() < parts.len() {
            return PropKind::MultiSelect;
        }
        return PropKind::Text;
    }
    if non.iter().all(short) && distinct.len() <= 25 && (distinct.len() < non.len() || non.len() <= 3) && !non.iter().any(|v| v.contains(". ")) {
        return PropKind::Select;
    }
    PropKind::Text
}

/// Colours for imported options: status-like words get meaningful colours, the rest rotate.
fn option_color(name: &str, i: usize) -> String {
    let n = name.to_lowercase();
    let c = if ["done", "complete", "completed", "released", "finished", "paid", "shipped"].iter().any(|w| n == *w) {
        "green"
    } else if ["in progress", "doing", "active", "in review", "ready to ship"].iter().any(|w| n == *w) {
        "blue"
    } else if ["not started", "todo", "to do", "backlog", "planned", "planning"].iter().any(|w| n == *w) {
        "gray"
    } else if ["canceled", "cancelled", "blocked", "high", "urgent"].iter().any(|w| n == *w) {
        "red"
    } else if ["paused", "medium", "waiting"].iter().any(|w| n == *w) {
        "yellow"
    } else if ["low", "archived"].iter().any(|w| n == *w) {
        "default"
    } else {
        db::COLORS[1 + i % (db::COLORS.len() - 1)]
    };
    c.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_paths() {
        assert_eq!(split_name("Finance 28cc62f07d9580a3bbd0e397ae77661f"), ("Finance".into(), Some("28cc62f07d9580a3bbd0e397ae77661f".into()), false));
        assert_eq!(split_name("Tasks a525dd2e224b44fcabb097e5f6d0643f_all").2, true);
        assert_eq!(split_name("Plain").1, None);
        assert_eq!(join("A/B", "../C/d%20e.md"), "A/C/d%20e.md");
        assert_eq!(percent_decode("Main_Heading_%283%29.png"), "Main_Heading_(3).png");
        assert_eq!(link_at("[a [b]](x.md) tail"), Some(("a [b]", "x.md", 13)));
    }

    #[test]
    fn inference() {
        assert_eq!(infer_kind("Amount", &["$10.99", "$9.38", ""]), PropKind::Number);
        assert_eq!(infer_kind("Date", &["October 18, 2025", "July 8, 2026"]), PropKind::Date);
        assert_eq!(infer_kind("Done", &["Yes", "No"]), PropKind::Checkbox);
        assert_eq!(infer_kind("Type", &["Fix", "Feature", "Fix"]), PropKind::Select);
        assert_eq!(infer_kind("Status", &["Released", "Planned"]), PropKind::Status);
        assert_eq!(infer_kind("PR", &["https://github.com/x/pull/1"]), PropKind::Url);
        assert_eq!(infer_kind("Version", &["2.4.2", "2.3.0"]), PropKind::Select);
        assert_eq!(infer_kind("Summary", &["A long sentence. Another one.", "x"]), PropKind::Text);
        assert_eq!(parse_date_range("July 11, 2025 8:00 PM (EDT) → 9:00 PM"), Some(("2025-07-11T20:00".into(), Some("2025-07-11T21:00".into()))));
        assert_eq!(parse_date_range("April 17, 2025 → May 4, 2025"), Some(("2025-04-17".into(), Some("2025-05-04".into()))));
        assert_eq!(infer_kind("Due", &["January 8, 2024", "August 11, 2024 11:30 PM (EDT)", "March 5, 2025 → March 6, 2025"]), PropKind::Date);
        assert_eq!(infer_kind("Amount", &["", ""]), PropKind::Number);
        assert_eq!(parse_view_settings("# X\n\nsort: \nDate: descending\n"), Some(("Date".into(), true)));
    }

    /// Runs against a real export: `NOTION_EXPORT=path/to/export.zip cargo test real_export -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_export() {
        let path = std::env::var("NOTION_EXPORT").expect("set NOTION_EXPORT");
        let assets = std::env::temp_dir().join("nation-import-test-assets");
        let _ = std::fs::remove_dir_all(&assets);
        let imp = import(Path::new(&path), &assets).expect("import");
        println!("{:?}", imp.stats);
        let by_id: HashMap<&str, &Page> = imp.pages.iter().map(|p| (p.id.as_str(), p)).collect();
        fn show(by_id: &HashMap<&str, &Page>, id: &str, depth: usize, out: &mut String) {
            let p = by_id[id];
            let kind = if p.db.is_some() { format!(" [db: {} props, {} rows]", p.db.as_ref().unwrap().props.len(), p.children.len()) } else { format!(" ({} blocks)", p.blocks.len()) };
            out.push_str(&format!("{}{}{}\n", "  ".repeat(depth), p.title, kind));
            if p.db.is_none() && depth < 3 {
                for c in &p.children {
                    show(by_id, c, depth + 1, out);
                }
            }
        }
        let mut out = String::new();
        for r in &imp.roots {
            show(&by_id, r, 0, &mut out);
        }
        println!("{out}");
        for r in &imp.roots {
            println!("ROOT {:?} <- {:?}", by_id[r.as_str()].title, imp.sources.get(r));
        }
        for p in imp.pages.iter().filter(|p| p.db.is_some()) {
            let db = p.db.as_ref().unwrap();
            println!("DB {:?}: {}", p.title, db.props.iter().map(|x| format!("{}={:?}", x.name, x.kind)).collect::<Vec<_>>().join(", "));
        }
        assert!(imp.stats.pages > 0);
    }
}
