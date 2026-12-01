//! Database UI: table / board / list / calendar views, cell editors, and the property, view and
//! cell popups.

use super::icons::{self, Icon};
use super::view::{icon_button, menu_row, popup_area};
use super::*;
use crate::db::{self, Database, Filter, FilterOp, Prop, PropKind, Value, View, ViewKind};
use chrono::Datelike;
use egui::{RichText, ScrollArea};

/// The files of a Files value ("a.png, b.pdf", optionally written as asset:… links).
pub(super) fn files_of(v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::Text(s)) => s.split(',').map(|x| x.trim().trim_start_matches("asset:").to_string()).filter(|x| !x.is_empty()).collect(),
        _ => vec![],
    }
}

pub(super) enum DbPop {
    /// Editing a select / multi-select / status / date / relation cell.
    Cell { row: String, prop: String, pos: Pos2, query: String, first: bool, month: Option<(i32, u32)> },
    /// Property header menu.
    Prop { db: String, prop: String, pos: Pos2, section: Option<&'static str> },
    /// View settings.
    View { db: String, pos: Pos2, section: Option<String> },
}

const ROW_H: f32 = 32.0;

fn view_icon(k: ViewKind) -> Icon {
    match k {
        ViewKind::Table => Icon::Table,
        ViewKind::Board => Icon::Board,
        ViewKind::List => Icon::List,
        ViewKind::Calendar => Icon::Calendar,
        ViewKind::Gallery => Icon::Gallery,
    }
}

fn prop_icon(k: PropKind) -> Icon {
    icons::from_glyph(k.glyph()).unwrap_or(Icon::Text)
}

/// An emoji icon followed by a space, or nothing when the page has none.
/// A quiet 32px "Load more" row under a view that holds more rows than it shows.
fn load_more(ui: &mut Ui, p: &Pal, hidden: usize) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width().min(320.0), 32.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(r, 6.0, p.hover);
    }
    icons::paint(ui.painter(), pos2(r.left() + 16.0, r.center().y), Icon::ArrowDown, p.muted);
    ui.painter().text(pos2(r.left() + 28.0, r.center().y), Align2::LEFT_CENTER, "Load more", FontId::proportional(14.0), p.muted);
    resp.on_hover_text(format!("{hidden} more"))
}

fn emoji_prefix(icon: &str) -> String {
    if icon.is_empty() { String::new() } else { format!("{icon} ") }
}

fn col_width(k: PropKind) -> f32 {
    match k {
        PropKind::Checkbox => 90.0,
        PropKind::Number => 120.0,
        PropKind::Date | PropKind::Created | PropKind::Edited => 170.0,
        PropKind::Text | PropKind::Formula => 220.0,
        _ => 180.0,
    }
}

/// Notion-style option colours: (background, text).
pub(super) fn opt_colors(color: &str, dark: bool) -> (Color32, Color32) {
    let (l, d) = match color {
        "gray" => ([227, 226, 224], [90, 90, 90]),
        "brown" => ([238, 224, 218], [96, 59, 44]),
        "orange" => ([250, 222, 201], [133, 76, 29]),
        "yellow" => ([253, 236, 200], [137, 99, 42]),
        "green" => ([219, 237, 219], [43, 89, 63]),
        "blue" => ([211, 229, 239], [40, 69, 108]),
        "purple" => ([232, 222, 238], [73, 47, 100]),
        "pink" => ([245, 224, 233], [105, 49, 76]),
        "red" => ([255, 226, 221], [110, 54, 48]),
        _ => ([235, 234, 232], [55, 55, 55]),
    };
    if dark {
        (Color32::from_rgb(d[0], d[1], d[2]), Color32::from_rgb(235, 235, 235))
    } else {
        (Color32::from_rgb(l[0], l[1], l[2]), Color32::from_rgb(50, 48, 44))
    }
}

/// Draw a rounded "pill" at `at` (left-centre) and return its rect.
pub(super) fn pill(painter: &egui::Painter, at: Pos2, text: &str, color: &str, dark: bool) -> Rect {
    let (bg, fg) = opt_colors(color, dark);
    let galley = painter.layout_no_wrap(text.to_string(), FontId::proportional(13.0), fg);
    let r = Rect::from_min_size(pos2(at.x, at.y - 11.0), vec2(galley.size().x + 12.0, 22.0));
    painter.rect_filled(r, 4.0, bg);
    painter.galley(pos2(r.left() + 6.0, r.center().y - galley.size().y / 2.0), galley, fg);
    r
}

impl App {
    fn db_of(&self, dbid: &str) -> Option<Database> {
        self.ws.pages.get(dbid).and_then(|p| p.db.clone())
    }

    fn db_mut(&mut self, dbid: &str) -> Option<&mut Database> {
        self.ws.pages.get_mut(dbid).and_then(|p| p.db.as_mut())
    }

    /// The views being shown: those of the database block being drawn/edited (`self.vctx`) if it
    /// has its own, else the database's.
    fn views_of(&self, dbid: &str) -> (Vec<View>, usize) {
        let Some(d) = self.ws.pages.get(dbid).and_then(|p| p.db.as_ref()) else { return (vec![], 0) };
        match self.vctx.as_ref().and_then(|b| d.linked.get(b)) {
            Some(l) => (l.views.clone(), l.view),
            None => (d.views.clone(), d.view),
        }
    }

    fn views_mut(&mut self, dbid: &str) -> Option<(&mut Vec<View>, &mut usize)> {
        let block = self.vctx.clone();
        let d = self.ws.pages.get_mut(dbid).and_then(|p| p.db.as_mut())?;
        match block {
            Some(b) if d.linked.contains_key(&b) => {
                let l = d.linked.get_mut(&b).unwrap();
                Some((&mut l.views, &mut l.view))
            }
            _ => Some((&mut d.views, &mut d.view)),
        }
    }

    /// Change the view currently shown.
    fn edit_view(&mut self, dbid: &str, f: impl FnOnce(&mut View)) {
        if let Some((views, vi)) = self.views_mut(dbid) {
            let i = (*vi).min(views.len().saturating_sub(1));
            if let Some(v) = views.get_mut(i) {
                f(v);
            }
        }
        self.mark();
    }

    pub(super) fn set_value(&mut self, row: &str, prop: &str, v: Option<Value>) {
        if let Some(r) = self.ws.pages.get_mut(row) {
            match v {
                Some(v) if !v.is_empty() || matches!(v, Value::Check(true)) => {
                    r.props.insert(prop.to_string(), v);
                }
                _ => {
                    r.props.remove(prop);
                }
            }
            r.updated = model::now();
        }
        self.mark();
    }

    /// Text of a cell for sorting/filtering ("title" means the row title).
    fn cell_text(&self, row: &str, prop: &str) -> String {
        let Some(r) = self.ws.pages.get(row) else { return String::new() };
        if prop == "title" {
            return r.title.clone();
        }
        let titles = |x: &str| self.ws.title_of(x);
        db::value_text(r.props.get(prop), &titles)
    }

    fn prop_name(db: &Database, id: &str) -> String {
        if id == "title" { db.title_name() } else { db.prop(id).map(|p| p.name.clone()).unwrap_or_else(|| "?".into()) }
    }

    pub(super) fn view_rows(&self, dbid: &str, db: &Database, v: &View) -> Vec<String> {
        let mut rows = self.ws.rows(dbid);
        for f in &v.filters {
            rows.retain(|r| {
                let t = self.cell_text(r, &f.prop).to_lowercase();
                let val = f.value.trim().to_lowercase();
                let opts: Vec<String> = t.split(", ").map(String::from).collect();
                match f.op {
                    FilterOp::Is => t == val || opts.contains(&val),
                    FilterOp::IsNot => !(t == val || opts.contains(&val)),
                    FilterOp::Contains => t.contains(&val),
                    FilterOp::NotContains => !t.contains(&val),
                    FilterOp::IsEmpty => t.trim().is_empty() || t == "no",
                    FilterOp::IsNotEmpty => !(t.trim().is_empty() || t == "no"),
                    FilterOp::AnyOf => val.split(',').map(str::trim).filter(|x| !x.is_empty()).any(|x| t == x || opts.iter().any(|o| o == x)),
                    FilterOp::Today | FilterOp::ThisWeek | FilterOp::ThisMonth => {
                        let today = db::today();
                        let (lo, hi) = match f.op {
                            FilterOp::Today => (today, today),
                            FilterOp::ThisWeek => {
                                let s = today - chrono::Duration::days(today.weekday().num_days_from_sunday() as i64);
                                (s, s + chrono::Duration::days(6))
                            }
                            _ => {
                                let s = today.with_day(1).unwrap_or(today);
                                let next = if s.month() == 12 { s.with_year(s.year() + 1).and_then(|d| d.with_month(1)) } else { s.with_month(s.month() + 1) };
                                (s, next.map(|n| n - chrono::Duration::days(1)).unwrap_or(s))
                            }
                        };
                        // A date (or date range) overlapping the period.
                        match self.ws.pages[r].props.get(&f.prop) {
                            Some(Value::Date { start, end }) => {
                                let a = db::parse_iso(start).map(|d| d.date());
                                let b = end.as_deref().and_then(db::parse_iso).map(|d| d.date()).or(a);
                                matches!((a, b), (Some(a), Some(b)) if a <= hi && b >= lo)
                            }
                            _ => false,
                        }
                    }
                }
            });
        }
        if let Some((prop, desc)) = &v.sort {
            let kind = db.prop(prop).map(|p| p.kind);
            let key = |r: &String| -> (f64, String) {
                let page = &self.ws.pages[r];
                match (kind, page.props.get(prop)) {
                    (Some(PropKind::Number), Some(Value::Number(n))) => (*n, String::new()),
                    (Some(PropKind::Date), Some(Value::Date { start, .. })) => (0.0, start.clone()),
                    (Some(PropKind::Created), _) => (page.created as f64, String::new()),
                    (Some(PropKind::Edited), _) => (page.updated as f64, String::new()),
                    (Some(PropKind::Select | PropKind::Status), Some(Value::Options(o))) => {
                        // Sort options in their defined order, like Notion.
                        let idx = db.prop(prop).and_then(|p| p.options.iter().position(|x| Some(&x.name) == o.first()));
                        (idx.map_or(f64::MAX, |i| i as f64), String::new())
                    }
                    _ => (0.0, self.cell_text(r, prop).to_lowercase()),
                }
            };
            rows.sort_by(|a, b| {
                let (ka, kb) = (key(a), key(b));
                let o = ka.0.partial_cmp(&kb.0).unwrap_or(std::cmp::Ordering::Equal).then(ka.1.cmp(&kb.1));
                if *desc { o.reverse() } else { o }
            });
        }
        rows
    }

    fn add_row(&mut self, dbid: &str, preset: Vec<(String, Value)>) -> String {
        let id = self.ws.new_row(dbid, "");
        for (k, v) in preset {
            self.set_value(&id, &k, Some(v));
        }
        self.pending = Some(Pending { target: format!("title:{id}"), a: 0, b: 0 });
        self.mark();
        id
    }

    // ---- the database block / page -------------------------------------------------------------

    /// A database's views. `block` is the database block on a page (its own views, if it has
    /// them), or None for the database's own page.
    pub(super) fn db_view(&mut self, ui: &mut Ui, p: &Pal, dbid: &str, inline: bool, block: Option<&str>) {
        let prev = std::mem::replace(&mut self.vctx, block.map(String::from));
        self.db_view_inner(ui, p, dbid, inline);
        self.vctx = prev;
    }

    fn db_view_inner(&mut self, ui: &mut Ui, p: &Pal, dbid: &str, inline: bool) {
        let Some(db) = self.db_of(dbid) else {
            ui.label(RichText::new("This database was deleted.").color(p.faint));
            return;
        };
        let (mut views, vi) = self.views_of(dbid);
        if views.is_empty() {
            views.push(View::new(ViewKind::Table));
            if let Some((vs, _)) = self.views_mut(dbid) {
                *vs = views.clone();
            }
        }
        let vi = vi.min(views.len() - 1);
        let v = views[vi].clone();
        // A view can show another database's rows.
        let src = v.source.clone().filter(|s| self.ws.is_db(s)).unwrap_or_else(|| dbid.to_string());
        let sdb = if src == dbid { db.clone() } else { self.db_of(&src).unwrap_or_else(|| db.clone()) };
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);

        if inline {
            let title = self.ws.title_of(dbid);
            let g = ui.painter().layout_no_wrap(title.clone(), bold(16.0), p.text);
            let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 32.0, 32.0), Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(r, 6.0, p.hover);
            }
            let (pi, _) = self.ws.pages.get(dbid).map(|x| (x.icon.clone(), true)).unwrap_or_default();
            icons::page_icon(ui.painter(), pos2(r.left() + 10.0, r.center().y), &pi, true, 16.0, p.muted);
            ui.painter().galley(pos2(r.left() + 28.0, r.center().y - g.size().y / 2.0), g, p.text);
            if resp.on_hover_text("Open as full page").clicked() {
                self.open_page(dbid);
                return;
            }
        }

        // View tabs and toolbar. A view with a blank name shows only its icon, like Notion.
        let mut label = String::from("View");
        if !v.filters.is_empty() {
            label = format!("View · {} filter{}", v.filters.len(), if v.filters.len() == 1 { "" } else { "s" });
        }
        if let Some((s, desc)) = &v.sort {
            label.push_str(&format!(" · {} {}", Self::prop_name(&sdb, s), if *desc { "↓" } else { "↑" }));
        }
        let tab_w = |ui: &Ui, i: usize, view: &View| -> f32 {
            if view.name.trim().is_empty() {
                return 32.0;
            }
            let font = if i == vi { bold(14.0) } else { FontId::proportional(14.0) };
            ui.fonts_mut(|f| f.layout_no_wrap(view.name.clone(), font, p.text)).size().x + 32.0
        };
        let tabs_w: f32 = views.iter().enumerate().map(|(i, x)| tab_w(ui, i, x) + 4.0).sum::<f32>() + 28.0;
        let label_w = ui.fonts_mut(|f| f.layout_no_wrap(label.clone(), FontId::proportional(14.0), p.muted)).size().x + 36.0;
        // Narrow columns drop the toolbar label, then the New button, so nothing overlaps.
        let room = ui.available_width() - tabs_w;
        let compact = room < label_w + 56.0 + 12.0;
        let show_new = room >= 28.0 + 56.0 + 12.0;
        ui.horizontal(|ui| {
            for (i, view) in views.iter().enumerate() {
                let on = i == vi;
                let blank = view.name.trim().is_empty();
                let font = if on { bold(14.0) } else { FontId::proportional(14.0) };
                let g = ui.painter().layout_no_wrap(view.name.clone(), font, if on { p.text } else { p.muted });
                let (tr, resp) = ui.allocate_exact_size(vec2(tab_w(ui, i, view), 32.0), Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(tr.shrink2(vec2(0.0, 2.0)), 6.0, p.hover);
                }
                let ix = if blank { tr.center().x } else { tr.left() + 14.0 };
                icons::paint(ui.painter(), pos2(ix, tr.center().y), view_icon(view.kind), if on { p.text } else { p.muted });
                if !blank {
                    ui.painter().galley(pos2(tr.left() + 26.0, tr.center().y - g.size().y / 2.0), g, if on { p.text } else { p.muted });
                }
                if on {
                    ui.painter().hline(tr.x_range(), tr.bottom(), Stroke::new(2.0, p.text));
                }
                let r = resp;
                if r.clicked() {
                    if on {
                        self.open_db_pop(DbPop::View { db: dbid.into(), pos: r.rect.left_bottom() + vec2(0.0, 6.0), section: None });
                    } else if let Some((_, cur)) = self.views_mut(dbid) {
                        *cur = i;
                        self.mark();
                    }
                }
                ui.add_space(4.0);
            }
            let add = icon_button(ui, p, Icon::Plus, "Add a view");
            if add.clicked() {
                if let Some((vs, cur)) = self.views_mut(dbid) {
                    let kind = ViewKind::ALL.iter().copied().find(|k| !vs.iter().any(|x| x.kind == *k)).unwrap_or(ViewKind::Table);
                    vs.push(View::new(kind));
                    *cur = vs.len() - 1;
                    self.mark();
                    self.open_db_pop(DbPop::View { db: dbid.into(), pos: add.rect.left_bottom() + vec2(0.0, 6.0), section: None });
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if show_new {
                    let new = egui::Button::new(RichText::new("New").color(p.text).size(14.0)).fill(p.bg).stroke(Stroke::new(1.0, p.border)).corner_radius(6.0).min_size(vec2(56.0, 28.0));
                    if ui.add(new).clicked() {
                        self.add_row(&src, vec![]);
                    }
                }
                let r = if compact {
                    icon_button(ui, p, Icon::Sliders, &label)
                } else {
                    let g = ui.painter().layout_no_wrap(label.clone(), FontId::proportional(14.0), p.muted);
                    let (vr, vresp) = ui.allocate_exact_size(vec2(label_w, 28.0), Sense::click());
                    if vresp.hovered() {
                        ui.painter().rect_filled(vr, 6.0, p.hover);
                    }
                    icons::paint(ui.painter(), pos2(vr.left() + 16.0, vr.center().y), Icon::Sliders, p.muted);
                    ui.painter().galley(pos2(vr.left() + 28.0, vr.center().y - g.size().y / 2.0), g, p.muted);
                    vresp
                };
                if r.clicked() {
                    self.open_db_pop(DbPop::View { db: dbid.into(), pos: pos2(r.rect.left(), r.rect.bottom() + 6.0), section: None });
                }
            });
        });
        ui.add_space(2.0);
        let all_rows = self.view_rows(&src, &sdb, &v);
        // Inline views load 10 rows (25 cards) at a time like Notion, so one long table
        // doesn't bury the rest of the page. Full-page databases show everything.
        let limit_id = Id::unique(("db-limit", self.vctx.clone(), v.id.clone()));
        let step = if v.kind == ViewKind::Gallery { 25 } else { 10 };
        let limited = inline && matches!(v.kind, ViewKind::Table | ViewKind::List | ViewKind::Gallery);
        let limit = if limited { ui.data(|d| d.get_temp::<usize>(limit_id)).unwrap_or(step) } else { usize::MAX };
        let rows: Vec<String> = all_rows.iter().take(limit).cloned().collect();
        match v.kind {
            ViewKind::Table => self.table_view(ui, p, &src, &sdb, &v, &rows),
            ViewKind::Board => self.board_view(ui, p, &src, &sdb, &v, &rows),
            ViewKind::List => self.list_view(ui, p, &src, &sdb, &v, &rows),
            ViewKind::Calendar => self.calendar_view(ui, p, &src, &sdb, &v, &rows),
            ViewKind::Gallery => self.gallery_view(ui, p, &src, &sdb, &v, &rows),
        }
        if all_rows.len() > rows.len() {
            if load_more(ui, p, all_rows.len() - rows.len()).clicked() {
                ui.data_mut(|d| d.insert_temp(limit_id, limit + step * 5));
            }
        }
        // Views are stored with the block's database, even when they show another one.
        let _ = dbid;
    }

    fn open_db_pop(&mut self, pop: DbPop) {
        let block = self.vctx.clone();
        self.close_popups();
        self.db_pop = Some(pop);
        self.pop_block = block;
        self.popup_born = self.frame;
    }

    fn visible_props<'a>(db: &'a Database, v: &View) -> Vec<&'a Prop> {
        db.props.iter().filter(|pr| !v.hidden.contains(&pr.id)).collect()
    }

    // ---- table ---------------------------------------------------------------------------------

    fn table_view(&mut self, ui: &mut Ui, p: &Pal, dbid: &str, db: &Database, v: &View, rows: &[String]) {
        let props: Vec<Prop> = Self::visible_props(db, v).into_iter().cloned().collect();
        let title_w = 260.0;
        let total: f32 = title_w + props.iter().map(|x| col_width(x.kind)).sum::<f32>() + 44.0;
        ScrollArea::horizontal().id_salt(("dbh", dbid)).auto_shrink([false, true]).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let (hdr, _) = ui.allocate_exact_size(vec2(total.max(ui.available_width()), ROW_H), Sense::hover());
            let painter = ui.painter().clone();
            painter.hline(hdr.x_range(), hdr.bottom(), Stroke::new(1.0, p.border));
            painter.hline(hdr.x_range(), hdr.top(), Stroke::new(1.0, p.border));
            // Header cells
            let mut x = hdr.left();
            let mut cols: Vec<(Option<Prop>, f32, f32)> = vec![(None, x, title_w)];
            x += title_w;
            for pr in &props {
                cols.push((Some(pr.clone()), x, col_width(pr.kind)));
                x += col_width(pr.kind);
            }
            for (pr, x0, w) in &cols {
                let r = Rect::from_min_size(pos2(*x0, hdr.top()), vec2(*w, ROW_H));
                let resp = ui.interact(r, Id::unique(("dbhdr", dbid, pr.as_ref().map(|x| x.id.clone()))), Sense::click());
                if resp.hovered() {
                    painter.rect_filled(r, 0.0, p.hover);
                }
                let (ic, name) = match pr { Some(pr) => (prop_icon(pr.kind), pr.name.clone()), None => (Icon::Text, db.title_name()) };
                icons::paint(ui.painter(), pos2(r.left() + 16.0, r.center().y), ic, p.faint);
                ui.painter_at(r.shrink(2.0)).text(pos2(r.left() + 28.0, r.center().y), Align2::LEFT_CENTER, name, FontId::proportional(14.0), p.muted);
                painter.vline(r.right(), r.y_range(), Stroke::new(1.0, p.border));
                if resp.clicked() {
                    if let Some(pr) = pr {
                        self.open_db_pop(DbPop::Prop { db: dbid.into(), prop: pr.id.clone(), pos: r.left_bottom() + vec2(0.0, 4.0), section: None });
                    } else {
                        let desc = matches!(&v.sort, Some((s, false)) if s == "title");
                        self.set_sort(dbid, Some(("title".into(), desc)));
                    }
                }
            }
            // "+" to add a property
            let plus = Rect::from_min_size(pos2(x, hdr.top()), vec2(44.0, ROW_H));
            let pr = ui.interact(plus, Id::unique(("dbadd", dbid)), Sense::click()).on_hover_text("Add a property");
            if pr.hovered() {
                painter.rect_filled(plus, 0.0, p.hover);
            }
            painter.text(plus.center(), Align2::CENTER_CENTER, "+", FontId::proportional(16.0), p.muted);
            if pr.clicked() {
                let np = Prop::new("Property", PropKind::Text);
                let pid = np.id.clone();
                if let Some(d) = self.db_mut(dbid) {
                    d.props.push(np);
                }
                self.mark();
                self.open_db_pop(DbPop::Prop { db: dbid.into(), prop: pid, pos: plus.left_bottom() + vec2(0.0, 4.0), section: None });
            }

            // Rows
            for row in rows {
                let (rr, _) = ui.allocate_exact_size(vec2(total.max(ui.available_width()), ROW_H), Sense::hover());
                let hovered = ui.rect_contains_pointer(rr);
                if hovered {
                    painter.rect_filled(rr, 0.0, p.hover.gamma_multiply(0.6));
                }
                painter.hline(rr.x_range(), rr.bottom(), Stroke::new(1.0, p.border));
                for (pr, x0, w) in &cols {
                    let r = Rect::from_min_size(pos2(*x0, rr.top()), vec2(*w, ROW_H));
                    painter.vline(r.right(), r.y_range(), Stroke::new(1.0, p.border));
                    match pr {
                        None => self.title_cell(ui, p, row, r, hovered),
                        Some(pr) => self.cell(ui, p, dbid, pr, row, r),
                    }
                }
            }
            // New row
            let (nr, resp) = ui.allocate_exact_size(vec2(total.max(ui.available_width()), ROW_H), Sense::click());
            if resp.hovered() {
                painter.rect_filled(nr, 0.0, p.hover);
            }
            painter.text(pos2(nr.left() + 8.0, nr.center().y), Align2::LEFT_CENTER, "+  New", FontId::proportional(13.5), p.faint);
            if resp.clicked() {
                self.add_row(dbid, vec![]);
            }
            painter.text(pos2(nr.left() + 8.0, nr.bottom() + 12.0), Align2::LEFT_CENTER, format!("{} row{}", rows.len(), if rows.len() == 1 { "" } else { "s" }), FontId::proportional(12.0), p.faint);
            ui.add_space(22.0);
        });
    }

    fn set_sort(&mut self, dbid: &str, sort: Option<(String, bool)>) {
        let owner = self.view_owner(dbid);
        self.edit_view(&owner, |v| v.sort = sort);
    }

    /// The database whose views are being shown: the block's database when drawing a block
    /// (whose view may show another source), else `dbid`.
    fn view_owner(&self, dbid: &str) -> String {
        match &self.vctx {
            Some(b) => self.ws.pages.iter().find(|(_, p)| p.db.as_ref().is_some_and(|d| d.linked.contains_key(b))).map(|(k, _)| k.clone()).unwrap_or_else(|| dbid.to_string()),
            None => dbid.to_string(),
        }
    }

    /// The row title, editable in place, with an "Open" button on hover.
    fn title_cell(&mut self, ui: &mut Ui, p: &Pal, row: &str, r: Rect, hovered: bool) {
        let id = Id::unique(("title-cell", row));
        let target = format!("title:{row}");
        let mut title = self.ws.pages.get(row).map(|x| x.title.clone()).unwrap_or_default();
        self.apply_pending(ui.ctx(), &target, id, &title);
        let open_w = if hovered { 58.0 } else { 0.0 };
        let icon = self.ws.pages.get(row).map(|x| x.icon.clone()).unwrap_or_default();
        let mut tr = r.shrink2(vec2(4.0, 0.0));
        tr.max.x -= open_w;
        if !icon.is_empty() {
            ui.painter().text(pos2(tr.left() + 10.0, r.center().y), Align2::CENTER_CENTER, &icon, FontId::proportional(14.0), p.text);
            tr.min.x += 20.0;
        }
        let before = title.clone();
        let te = TextEdit::singleline(&mut title)
            .id(id)
            .frame(Frame::NONE)
            .font(FontId::proportional(14.0))
            .text_color(p.text)
            .hint_text(RichText::new("Untitled").color(p.faint))
            .margin(Margin::symmetric(4, 8));
        ui.put(tr, te);
        if title != before {
            if let Some(x) = self.ws.pages.get_mut(row) {
                x.title = title;
                x.updated = model::now();
            }
            self.mark();
        }
        if hovered {
            let b = Rect::from_min_size(pos2(r.right() - open_w, r.top() + 6.0), vec2(52.0, ROW_H - 12.0));
            let resp = ui.interact(b, Id::unique(("open-row", row)), Sense::click());
            ui.painter().rect(b, 4.0, if resp.hovered() { p.active } else { p.bg }, Stroke::new(1.0, p.border), StrokeKind::Inside);
            icons::paint(ui.painter(), pos2(b.left() + 12.0, b.center().y), Icon::ArrowUpRight, p.muted);
            ui.painter().text(pos2(b.left() + 22.0, b.center().y), Align2::LEFT_CENTER, "Open", FontId::proportional(12.0), p.muted);
            if resp.clicked() {
                self.open_page(row);
            }
        }
    }

    /// One property value of one row, drawn and edited inside `r`.
    pub(super) fn cell(&mut self, ui: &mut Ui, p: &Pal, _dbid: &str, prop: &Prop, row: &str, r: Rect) {
        let dark = ui.visuals().dark_mode;
        let id = Id::unique(("cell", row, &prop.id));
        let val = self.ws.pages.get(row).and_then(|x| x.props.get(&prop.id)).cloned();
        let painter = ui.painter_at(r.shrink(1.0));
        let left = pos2(r.left() + 8.0, r.center().y);
        match prop.kind {
            PropKind::Text | PropKind::Url | PropKind::Email | PropKind::Phone | PropKind::Person | PropKind::Formula => {
                let titles = |x: &str| self.ws.title_of(x);
                let mut s = db::value_text(val.as_ref(), &titles);
                let before = s.clone();
                let link = matches!(prop.kind, PropKind::Url | PropKind::Email) && !s.is_empty();
                let te = TextEdit::singleline(&mut s)
                    .id(id)
                    .frame(Frame::NONE)
                    .font(FontId::proportional(14.0))
                    .text_color(if link { p.accent } else { p.text })
                    .margin(Margin::symmetric(8, 8));
                let resp = ui.put(r.shrink2(vec2(1.0, 0.0)), te);
                if s != before {
                    self.set_value(row, &prop.id, Some(Value::Text(s.clone())));
                }
                if link && resp.clicked() && ui.input(|i| i.modifiers.command) {
                    let url = if prop.kind == PropKind::Email && !s.starts_with("mailto:") { format!("mailto:{s}") } else { s };
                    super::view::open_url_pub(&url);
                }
                if link {
                    resp.on_hover_text("Ctrl+click to open");
                }
            }
            PropKind::Number => {
                // Keep the typed text while editing so "1." or "-" aren't reformatted mid-typing.
                let focused = ui.memory(|m| m.has_focus(id));
                let buf_id = id.with("buf");
                let mut s = if focused {
                    ui.data(|d| d.get_temp::<String>(buf_id)).unwrap_or_default()
                } else {
                    match &val { Some(Value::Number(n)) if focused => db::fmt_number(*n), Some(Value::Number(n)) => db::fmt_prop_number(prop, *n), Some(Value::Text(t)) => t.clone(), _ => String::new() }
                };
                let before = s.clone();
                let te = TextEdit::singleline(&mut s).id(id).frame(Frame::NONE).font(FontId::proportional(14.0)).margin(Margin::symmetric(8, 8));
                let resp = ui.put(r, te);
                if resp.gained_focus() {
                    let cur = match &val { Some(Value::Number(n)) => db::fmt_number(*n), _ => String::new() };
                    ui.data_mut(|d| d.insert_temp(buf_id, cur));
                } else if s != before || resp.has_focus() {
                    ui.data_mut(|d| d.insert_temp(buf_id, s.clone()));
                }
                if s != before {
                    let t = s.replace([',', '$'], "");
                    match t.trim().parse::<f64>() {
                        Ok(n) => self.set_value(row, &prop.id, Some(Value::Number(n))),
                        Err(_) if t.trim().is_empty() => self.set_value(row, &prop.id, None),
                        Err(_) => {}
                    }
                }
            }
            PropKind::Checkbox => {
                let on = matches!(val, Some(Value::Check(true)));
                let resp = ui.interact(r, id, Sense::click());
                let b = Rect::from_center_size(pos2(r.left() + 18.0, r.center().y), vec2(16.0, 16.0));
                if on {
                    painter.rect_filled(b, 3.0, p.accent);
                    icons::paint(&painter, b.center(), Icon::Check, Color32::WHITE);
                } else {
                    painter.rect_stroke(b, 3.0, Stroke::new(1.5, p.muted), StrokeKind::Inside);
                }
                if resp.clicked() {
                    self.set_value(row, &prop.id, Some(Value::Check(!on)));
                }
            }
            PropKind::Select | PropKind::Status | PropKind::MultiSelect => {
                let resp = ui.interact(r, id, Sense::click());
                if resp.hovered() {
                    painter.rect_filled(r, 0.0, p.hover);
                }
                let mut x = left.x;
                for o in val.as_ref().map(|v| v.options()).unwrap_or_default() {
                    let pr = pill(&painter, pos2(x, left.y), &o, prop.color_of(&o), dark);
                    x = pr.right() + 5.0;
                }
                if resp.clicked() {
                    self.open_db_pop(DbPop::Cell { row: row.into(), prop: prop.id.clone(), pos: r.left_bottom(), query: String::new(), first: true, month: None });
                }
            }
            PropKind::Date => {
                let resp = ui.interact(r, id, Sense::click());
                if resp.hovered() {
                    painter.rect_filled(r, 0.0, p.hover);
                }
                let titles = |x: &str| self.ws.title_of(x);
                painter.text(left, Align2::LEFT_CENTER, db::value_text(val.as_ref(), &titles), FontId::proportional(14.0), p.text);
                if resp.clicked() {
                    self.open_db_pop(DbPop::Cell { row: row.into(), prop: prop.id.clone(), pos: r.left_bottom(), query: String::new(), first: true, month: None });
                }
            }
            PropKind::Relation => {
                let resp = ui.interact(r, id, Sense::click());
                if resp.hovered() {
                    painter.rect_filled(r, 0.0, p.hover);
                }
                let mut x = left.x;
                if let Some(Value::Pages(ids)) = &val {
                    for pid in ids {
                        let t = self.ws.title_of(pid);
                        let g = painter.text(pos2(x, left.y), Align2::LEFT_CENTER, t, FontId::proportional(13.5), p.text);
                        painter.hline(g.x_range(), g.bottom(), Stroke::new(1.0, p.border));
                        x = g.right() + 10.0;
                    }
                }
                if resp.clicked() {
                    self.open_db_pop(DbPop::Cell { row: row.into(), prop: prop.id.clone(), pos: r.left_bottom(), query: String::new(), first: true, month: None });
                }
            }
            PropKind::Files => {
                let files = files_of(val.as_ref());
                let resp = ui.interact(r, id, Sense::click());
                if resp.hovered() {
                    painter.rect_filled(r, 0.0, p.hover);
                }
                let label = match files.len() {
                    0 => String::new(),
                    1 => "📎 1 file".into(),
                    n => format!("📎 {n} files"),
                };
                painter.text(left, Align2::LEFT_CENTER, label, FontId::proportional(13.5), p.muted);
                if resp.clicked() {
                    if let Some(f) = files.first() {
                        super::view::open_url_pub(&format!("asset:{f}"));
                    }
                }
            }
            PropKind::Created | PropKind::Edited => {
                let page = &self.ws.pages[row];
                let ms = if prop.kind == PropKind::Created { page.created } else { page.updated };
                let t = chrono::DateTime::from_timestamp_millis(ms as i64)
                    .map(|d| d.with_timezone(&chrono::Local).format("%b %-d, %Y %-I:%M %p").to_string())
                    .unwrap_or_default();
                painter.text(left, Align2::LEFT_CENTER, t, FontId::proportional(13.5), p.muted);
            }
        }
    }

    // ---- board ---------------------------------------------------------------------------------

    fn board_view(&mut self, ui: &mut Ui, p: &Pal, dbid: &str, db: &Database, v: &View, rows: &[String]) {
        let dark = ui.visuals().dark_mode;
        let Some(gp) = db.group_prop(v).cloned() else {
            ui.label(RichText::new("A board groups cards by a Select or Status property.").color(p.faint));
            if ui.button("Add a Status property").clicked() {
                if let Some(d) = self.db_mut(dbid) {
                    d.props.push(Prop::new("Status", PropKind::Status));
                }
                self.mark();
            }
            return;
        };
        let mut groups: Vec<Option<String>> = gp.options.iter().map(|o| Some(o.name.clone())).collect();
        groups.push(None);
        let group_map: std::collections::HashMap<String, Option<String>> =
            rows.iter().map(|r| (r.clone(), self.ws.pages[r].props.get(&gp.id).and_then(|v| v.options().into_iter().next()))).collect();
        let group_of = |r: &String| -> Option<String> { group_map.get(r).cloned().flatten() };
        let shown: Vec<Prop> = Self::visible_props(db, v).into_iter().filter(|x| x.id != gp.id).cloned().collect();
        let mut drop_targets: Vec<(Option<String>, Rect)> = vec![];
        ScrollArea::horizontal().id_salt(("dbb", dbid)).auto_shrink([false, true]).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing = vec2(12.0, 6.0);
                for g in &groups {
                    let items: Vec<&String> = rows.iter().filter(|r| &group_of(r) == g).collect();
                    if g.is_none() && items.is_empty() {
                        continue;
                    }
                    let col = ui.vertical(|ui| {
                        ui.set_width(260.0);
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(160.0, 26.0), Sense::hover());
                            match g {
                                Some(name) => {
                                    pill(ui.painter(), r.left_center(), name, gp.color_of(name), dark);
                                }
                                None => {
                                    ui.painter().text(r.left_center(), Align2::LEFT_CENTER, format!("No {}", gp.name), FontId::proportional(13.0), p.muted);
                                }
                            }
                            ui.label(RichText::new(items.len().to_string()).color(p.faint).size(13.0));
                        });
                        let gid = Id::unique(("board-limit", self.vctx.clone(), v.id.clone(), g.clone()));
                        let limit = ui.data(|d| d.get_temp::<usize>(gid)).unwrap_or(25);
                        for row in items.iter().take(limit) {
                            self.card(ui, p, row, &shown, dark);
                        }
                        if items.len() > limit && load_more(ui, p, items.len() - limit).clicked() {
                            ui.data_mut(|d| d.insert_temp(gid, limit + 50));
                        }
                        let r = ui.add(egui::Label::new(RichText::new("+  New").color(p.faint).size(13.5)).sense(Sense::click()));
                        if r.clicked() {
                            let preset = g.clone().map(|n| vec![(gp.id.clone(), Value::Options(vec![n]))]).unwrap_or_default();
                            self.add_row(dbid, preset);
                        }
                        ui.add_space(30.0);
                    });
                    drop_targets.push((g.clone(), col.response.rect));
                }
            });
        });
        // Dropping a dragged card onto a column changes its group.
        if let Some(row) = self.db_drag.clone() {
            let pp = ui.ctx().pointer_interact_pos();
            if let Some(pp) = pp {
                for (_, r) in &drop_targets {
                    if r.contains(pp) {
                        ui.ctx().layer_painter(egui::LayerId::new(Order::Foreground, Id::unique("board-drop"))).rect_stroke(*r, 6.0, Stroke::new(2.0, p.accent.gamma_multiply(0.6)), StrokeKind::Outside);
                    }
                }
            }
            if ui.input(|i| !i.pointer.any_down()) {
                if let Some(pp) = pp {
                    if let Some((g, _)) = drop_targets.iter().find(|(_, r)| r.contains(pp)) {
                        self.set_value(&row, &gp.id, g.clone().map(|n| Value::Options(vec![n])));
                    }
                }
                self.db_drag = None;
            }
        }
    }

    fn card(&mut self, ui: &mut Ui, p: &Pal, row: &str, shown: &[Prop], dark: bool) {
        let page = self.ws.pages[row].clone();
        let resp = Frame::new()
            .fill(p.bg)
            .stroke(Stroke::new(1.0, p.border))
            .corner_radius(6.0)
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                ui.set_width(238.0);
                let title = if page.title.trim().is_empty() { "Untitled".to_string() } else { page.title.clone() };
                let t = format!("{}{title}", emoji_prefix(&page.icon));
                ui.add(egui::Label::new(RichText::new(t).font(bold(14.0)).color(p.text)).wrap());
                for pr in shown {
                    let Some(v) = page.props.get(&pr.id) else { continue };
                    if v.is_empty() {
                        continue;
                    }
                    if pr.kind.has_options() {
                        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
                        let mut x = r.left();
                        for o in v.options() {
                            x = pill(ui.painter(), pos2(x, r.center().y), &o, pr.color_of(&o), dark).right() + 4.0;
                        }
                    } else {
                        let titles = |x: &str| self.ws.title_of(x);
                        ui.label(RichText::new(db::prop_text(pr, Some(v), &titles)).size(12.5).color(p.muted));
                    }
                }
            })
            .response
            .interact(Sense::click_and_drag());
        if resp.hovered() {
            ui.painter().rect_filled(resp.rect, 6.0, p.hover);
        }
        if resp.drag_started() {
            self.db_drag = Some(row.to_string());
        }
        if resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }
        if resp.clicked() {
            self.open_page(row);
        }
    }

    // ---- list ----------------------------------------------------------------------------------

    fn list_view(&mut self, ui: &mut Ui, p: &Pal, dbid: &str, db: &Database, v: &View, rows: &[String]) {
        let dark = ui.visuals().dark_mode;
        let shown: Vec<Prop> = Self::visible_props(db, v).into_iter().cloned().collect();
        ui.spacing_mut().item_spacing.y = 0.0;
        for row in rows {
            let page = self.ws.pages[row].clone();
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(r, 4.0, p.hover);
            }
            let title = if page.title.trim().is_empty() { "Untitled".to_string() } else { page.title.clone() };
            ui.painter().text(pos2(r.left() + 8.0, r.center().y), Align2::LEFT_CENTER, format!("{}{title}", emoji_prefix(&page.icon)), FontId::proportional(14.0), p.text);
            let mut x = r.right() - 8.0;
            for pr in shown.iter().rev().take(4) {
                let Some(v) = page.props.get(&pr.id) else { continue };
                if v.is_empty() {
                    continue;
                }
                let t = if pr.kind.has_options() { v.options().join(", ") } else { let titles = |x: &str| self.ws.title_of(x); db::prop_text(pr, Some(v), &titles) };
                let g = ui.painter().layout_no_wrap(t.clone(), FontId::proportional(13.0), p.muted);
                x -= g.size().x;
                if pr.kind.has_options() {
                    let color = pr.color_of(v.options().first().map(|s| s.as_str()).unwrap_or(""));
                    x -= 12.0;
                    pill(ui.painter(), pos2(x, r.center().y), &t, color, dark);
                } else {
                    ui.painter().galley(pos2(x, r.center().y - g.size().y / 2.0), g, p.muted);
                }
                x -= 14.0;
            }
            ui.painter().hline(r.x_range(), r.bottom(), Stroke::new(1.0, p.border));
            if resp.clicked() {
                self.open_page(row);
            }
        }
        let r = ui.add(egui::Label::new(RichText::new("+  New").color(p.faint).size(13.5)).sense(Sense::click()));
        if r.clicked() {
            self.add_row(dbid, vec![]);
        }
    }

    // ---- calendar ------------------------------------------------------------------------------

    fn calendar_view(&mut self, ui: &mut Ui, p: &Pal, dbid: &str, db: &Database, v: &View, rows: &[String]) {
        let Some(dp) = db.date_prop(v).cloned() else {
            ui.label(RichText::new("A calendar places rows on a Date property.").color(p.faint));
            if ui.button("Add a Date property").clicked() {
                if let Some(d) = self.db_mut(dbid) {
                    d.props.push(Prop::new("Date", PropKind::Date));
                }
                self.mark();
            }
            return;
        };
        let today = db::today();
        let (y, m) = v
            .month
            .as_deref()
            .and_then(|s| chrono::NaiveDate::parse_from_str(&format!("{s}-01"), "%Y-%m-%d").ok())
            .map(|d| (d.year(), d.month()))
            .unwrap_or((today.year(), today.month()));
        let mut set_month = None;
        ui.horizontal(|ui| {
            let label = chrono::NaiveDate::from_ymd_opt(y, m, 1).map(|d| d.format("%B %Y").to_string()).unwrap_or_default();
            ui.label(RichText::new(label).font(bold(16.0)).color(p.text));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon_button(ui, p, Icon::ChevronRight, "Next month").clicked() {
                    set_month = Some(if m == 12 { (y + 1, 1) } else { (y, m + 1) });
                }
                if ui.button("Today").clicked() {
                    set_month = Some((today.year(), today.month()));
                }
                if icon_button(ui, p, Icon::ChevronLeft, "Previous month").clicked() {
                    set_month = Some(if m == 1 { (y - 1, 12) } else { (y, m - 1) });
                }
            });
        });
        if let Some((ny, nm)) = set_month {
            let owner = self.view_owner(dbid);
            self.edit_view(&owner, |v| v.month = Some(format!("{ny:04}-{nm:02}")));
        }
        let days = db::month_grid(y, m);
        let w = (ui.available_width() / 7.0).floor();
        let (hdr, _) = ui.allocate_exact_size(vec2(w * 7.0, 24.0), Sense::hover());
        for (i, name) in ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"].iter().enumerate() {
            ui.painter().text(pos2(hdr.left() + w * i as f32 + 6.0, hdr.center().y), Align2::LEFT_CENTER, *name, FontId::proportional(12.0), p.faint);
        }
        let mut by_day: std::collections::HashMap<chrono::NaiveDate, Vec<String>> = Default::default();
        for r in rows {
            if let Some(d) = self.ws.pages[r].props.get(&dp.id).and_then(|v| v.date_start()) {
                by_day.entry(d).or_default().push(r.clone());
            }
        }
        let cell_h = 104.0;
        let (grid, _) = ui.allocate_exact_size(vec2(w * 7.0, cell_h * 6.0), Sense::hover());
        let mut day_rects = vec![];
        for (i, day) in days.iter().enumerate() {
            let r = Rect::from_min_size(pos2(grid.left() + w * (i % 7) as f32, grid.top() + cell_h * (i / 7) as f32), vec2(w, cell_h));
            day_rects.push((*day, r));
            let painter = ui.painter();
            painter.rect_stroke(r, 0.0, Stroke::new(1.0, p.border), StrokeKind::Inside);
            let in_month = day.month() == m;
            let num = day.day().to_string();
            let num_pos = pos2(r.right() - 10.0, r.top() + 12.0);
            if *day == today {
                painter.circle_filled(num_pos - vec2(3.0, 0.0), 11.0, p.danger);
                painter.text(num_pos - vec2(3.0, 0.0), Align2::CENTER_CENTER, num, FontId::proportional(12.0), Color32::WHITE);
            } else {
                painter.text(num_pos, Align2::RIGHT_CENTER, num, FontId::proportional(12.0), if in_month { p.muted } else { p.faint });
            }
            // Add a row on this day
            let plus = Rect::from_min_size(r.left_top() + vec2(4.0, 3.0), vec2(20.0, 20.0));
            if ui.rect_contains_pointer(r) {
                let pr = ui.interact(plus, Id::unique(("cal-add", dbid, *day)), Sense::click());
                painter.text(plus.center(), Align2::CENTER_CENTER, "+", FontId::proportional(15.0), p.muted);
                if pr.clicked() {
                    self.add_row(dbid, vec![(dp.id.clone(), Value::Date { start: day.format("%Y-%m-%d").to_string(), end: None })]);
                }
            }
            let items = by_day.get(day).cloned().unwrap_or_default();
            let mut y0 = r.top() + 26.0;
            for (k, row) in items.iter().enumerate() {
                if k == 3 && items.len() > 4 {
                    ui.painter().text(pos2(r.left() + 6.0, y0 + 9.0), Align2::LEFT_CENTER, format!("+{} more", items.len() - 3), FontId::proportional(11.5), p.faint);
                    break;
                }
                let chip = Rect::from_min_size(pos2(r.left() + 4.0, y0), vec2(w - 8.0, 20.0));
                let resp = ui.interact(chip, Id::unique(("cal-item", row)), Sense::click_and_drag());
                ui.painter().rect(chip, 4.0, if resp.hovered() { p.active } else { p.bg }, Stroke::new(1.0, p.border), StrokeKind::Inside);
                let t = { let x = self.ws.title_of(row); if x == "Untitled" && self.ws.pages[row].title.is_empty() { "Untitled".into() } else { x } };
                ui.painter_at(chip.shrink(2.0)).text(pos2(chip.left() + 6.0, chip.center().y), Align2::LEFT_CENTER, t, FontId::proportional(12.5), p.text);
                if resp.drag_started() {
                    self.db_drag = Some(row.clone());
                }
                if resp.clicked() {
                    self.open_page(row);
                }
                y0 += 23.0;
            }
        }
        if let Some(row) = self.db_drag.clone() {
            if ui.input(|i| !i.pointer.any_down()) {
                if let Some(pp) = ui.ctx().pointer_interact_pos() {
                    if let Some((day, _)) = day_rects.iter().find(|(_, r)| r.contains(pp)) {
                        let keep_end = match self.ws.pages[&row].props.get(&dp.id) {
                            Some(Value::Date { start, end: Some(e) }) => db::parse_iso(start).zip(db::parse_iso(e)).map(|(a, b)| b - a),
                            _ => None,
                        };
                        let start = day.format("%Y-%m-%d").to_string();
                        let end = keep_end.map(|d| (*day + d).format("%Y-%m-%d").to_string());
                        self.set_value(&row, &dp.id, Some(Value::Date { start, end }));
                    }
                }
                self.db_drag = None;
            }
        }
    }

    // ---- gallery -------------------------------------------------------------------------------

    fn gallery_view(&mut self, ui: &mut Ui, p: &Pal, dbid: &str, db: &Database, v: &View, rows: &[String]) {
        let dark = ui.visuals().dark_mode;
        let ctx = ui.ctx().clone();
        let shown: Vec<Prop> = Self::visible_props(db, v).into_iter().filter(|x| Some(x.id.as_str()) != v.cover.as_deref()).cloned().collect();
        let (card_w, cover_h) = if v.small { (200.0, 110.0) } else { (260.0, 150.0) };
        let has_cover = v.cover.is_some();
        // Cards are laid out in rows that fit the width (egui can't wrap a card before measuring it).
        let gap = 12.0;
        let avail = ui.available_width();
        let per_row = (((avail + gap) / (card_w + gap)).floor() as usize).max(1);
        let card_w = if per_row == 1 { avail.min(card_w) } else { card_w };
        let mut items: Vec<Option<&String>> = rows.iter().map(Some).collect();
        items.push(None); // the "+ New" card
        for chunk in items.chunks(per_row) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing = vec2(gap, gap);
            for item in chunk {
                let Some(row) = item.map(|r| r.as_str()) else {
                    let (r, resp) = ui.allocate_exact_size(vec2(card_w, 44.0), Sense::click());
                    ui.painter().rect(r, 8.0, if resp.hovered() { p.hover } else { p.bg }, Stroke::new(1.0, p.border), StrokeKind::Inside);
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, "+  New", FontId::proportional(13.5), p.faint);
                    if resp.clicked() {
                        self.add_row(dbid, vec![]);
                    }
                    continue;
                };
                let page = self.ws.pages[row].clone();
                let cover = match v.cover.as_deref() {
                    Some("page") => page.cover.clone(),
                    Some(pid) => files_of(page.props.get(pid)).into_iter().next(),
                    None => None,
                };
                let resp = Frame::new()
                    .fill(p.bg)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(8.0)
                    .show(ui, |ui| {
                        ui.set_width(card_w);
                        ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing = vec2(0.0, 4.0);
                        if has_cover {
                            let (r, _) = ui.allocate_exact_size(vec2(card_w, cover_h), Sense::hover());
                            match cover.as_deref().map(|c| self.images.get(&ctx, c)) {
                                Some(crate::images::Img::Ready(tex)) => {
                                    let ts = tex.size_vec2();
                                    let (ta, ra) = (ts.x / ts.y, r.width() / r.height());
                                    let uv = if ta > ra {
                                        let u = ra / ta;
                                        Rect::from_min_max(pos2((1.0 - u) / 2.0, 0.0), pos2((1.0 + u) / 2.0, 1.0))
                                    } else {
                                        let w = ta / ra;
                                        Rect::from_min_max(pos2(0.0, (1.0 - w) / 2.0), pos2(1.0, (1.0 + w) / 2.0))
                                    };
                                    ui.painter().image(tex.id(), r, uv, Color32::WHITE);
                                }
                                _ => {
                                    ui.painter().rect_filled(r, egui::CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 }, p.callout);
                                }
                            }
                        }
                        Frame::new().inner_margin(Margin::symmetric(10, 8)).show(ui, |ui| {
                            ui.set_width(card_w - 20.0);
                            let title = if page.title.trim().is_empty() { "Untitled".to_string() } else { page.title.clone() };
                            let t = format!("{}{title}", emoji_prefix(&page.icon));
                            ui.add(egui::Label::new(RichText::new(t).font(bold(14.5)).color(p.text)).truncate());
                            for pr in &shown {
                                let Some(val) = page.props.get(&pr.id) else { continue };
                                if val.is_empty() {
                                    continue;
                                }
                                if pr.kind.has_options() {
                                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
                                    let mut x = r.left();
                                    for o in val.options() {
                                        x = pill(ui.painter(), pos2(x, r.center().y), &o, pr.color_of(&o), dark).right() + 4.0;
                                    }
                                } else {
                                    let titles = |x: &str| self.ws.title_of(x);
                                    let text = db::prop_text(pr, Some(val), &titles);
                                    ui.add(egui::Label::new(RichText::new(text).size(12.5).color(p.muted)).truncate());
                                }
                            }
                        });
                        });
                    })
                    .response
                    .interact(Sense::click());
                if resp.hovered() {
                    ui.painter().rect_stroke(resp.rect, 8.0, Stroke::new(1.0, p.muted), StrokeKind::Inside);
                }
                if resp.clicked() {
                    self.open_page(row);
                }
            }
        });
        ui.add_space(gap);
        }
    }

    // ---- properties on a row's own page ---------------------------------------------------------

    pub(super) fn row_props_ui(&mut self, ui: &mut Ui, p: &Pal, dbid: &str, row: &str) {
        let Some(db) = self.db_of(dbid) else { return };
        ui.spacing_mut().item_spacing.y = 0.0;
        for pr in &db.props {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
            let name_r = Rect::from_min_size(r.min, vec2(170.0, ROW_H));
            let resp = ui.interact(name_r, Id::unique(("rowprop", row, &pr.id)), Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(name_r, 4.0, p.hover);
            }
            icons::paint(ui.painter(), pos2(name_r.left() + 12.0, r.center().y), prop_icon(pr.kind), p.faint);
            ui.painter_at(name_r).text(pos2(name_r.left() + 28.0, r.center().y), Align2::LEFT_CENTER, &pr.name, FontId::proportional(14.0), p.muted);
            if resp.clicked() {
                self.open_db_pop(DbPop::Prop { db: dbid.into(), prop: pr.id.clone(), pos: name_r.left_bottom(), section: None });
            }
            let val_r = Rect::from_min_max(pos2(name_r.right() + 4.0, r.top()), r.max);
            self.cell(ui, p, dbid, pr, row, val_r);
        }
        let r = ui.add(egui::Label::new(RichText::new("+  Add a property").color(p.faint).size(13.5)).sense(Sense::click()));
        if r.clicked() {
            let np = Prop::new("Property", PropKind::Text);
            let pid = np.id.clone();
            if let Some(d) = self.db_mut(dbid) {
                d.props.push(np);
            }
            self.mark();
            self.open_db_pop(DbPop::Prop { db: dbid.into(), prop: pid, pos: r.rect.left_bottom(), section: None });
        }
        ui.add_space(8.0);
        ui.separator();
    }

    // ---- popups --------------------------------------------------------------------------------

    pub(super) fn db_popups(&mut self, ctx: &egui::Context, p: &Pal) -> Option<Rect> {
        let mut pop = self.db_pop.take()?;
        let prev = std::mem::replace(&mut self.vctx, self.pop_block.clone());
        let r = self.db_popups_inner(ctx, p, &mut pop);
        self.vctx = prev;
        if r.is_none() {
            return None;
        }
        let (keep, rect) = r.unwrap();
        if keep && self.db_pop.is_none() {
            self.db_pop = Some(pop);
        }
        Some(rect)
    }

    fn db_popups_inner(&mut self, ctx: &egui::Context, p: &Pal, pop: &mut DbPop) -> Option<(bool, Rect)> {
        let keep;
        let rect = match pop {
            DbPop::Cell { row, prop, pos, query, first, month } => {
                let (row, prop_id) = (row.clone(), prop.clone());
                let Some(dbid) = self.ws.row_db(&row) else { return None };
                let Some(prop) = self.db_of(&dbid).and_then(|d| d.prop(&prop_id).cloned()) else { return None };
                let (k, r) = popup_area(ctx, "dbcell", *pos, p, 280.0, |ui| self.cell_popup(ui, p, &dbid, &prop, &row, query, first, month));
                keep = k;
                r
            }
            DbPop::Prop { db, prop, pos, section } => {
                let (db, prop) = (db.clone(), prop.clone());
                let (k, r) = popup_area(ctx, "dbprop", *pos, p, 260.0, |ui| self.prop_popup(ui, p, &db, &prop, section));
                keep = k;
                r
            }
            DbPop::View { db, pos, section } => {
                let db = db.clone();
                let (k, r) = popup_area(ctx, "dbview", *pos, p, 300.0, |ui| self.view_popup(ui, p, &db, section));
                keep = k;
                r
            }
        };
        Some((keep, rect))
    }

    #[allow(clippy::too_many_arguments)]
    fn cell_popup(&mut self, ui: &mut Ui, p: &Pal, dbid: &str, prop: &Prop, row: &str, query: &mut String, first: &mut bool, month: &mut Option<(i32, u32)>) -> bool {
        let dark = ui.visuals().dark_mode;
        let val = self.ws.pages.get(row).and_then(|x| x.props.get(&prop.id)).cloned();
        let enter = ui.input(|i| i.key_pressed(Key::Enter));
        ui.spacing_mut().item_spacing.y = 2.0;
        match prop.kind {
            PropKind::Date => {
                if *first {
                    *query = match &val { Some(Value::Date { start, end }) => match end { Some(e) => format!("{} → {}", db::fmt_date(start), db::fmt_date(e)), None => db::fmt_date(start) }, _ => String::new() };
                }
                let te = TextEdit::singleline(query).hint_text("e.g. Aug 24, 2026 or 2026-08-24").desired_width(f32::INFINITY).return_key(None).show(ui);
                if std::mem::take(first) {
                    te.response.response.request_focus();
                }
                if enter {
                    let mut parts = query.split('→');
                    let start = parts.next().and_then(db::to_iso);
                    let end = parts.next().and_then(db::to_iso);
                    match start {
                        Some(s) => self.set_value(row, &prop.id, Some(Value::Date { start: s, end })),
                        None if query.trim().is_empty() => self.set_value(row, &prop.id, None),
                        None => {}
                    }
                    return false;
                }
                // Month picker
                let cur = val.as_ref().and_then(|v| v.date_start());
                let base = cur.unwrap_or_else(db::today);
                let (y, m) = month.unwrap_or((base.year(), base.month()));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.small_button("‹").clicked() {
                        *month = Some(if m == 1 { (y - 1, 12) } else { (y, m - 1) });
                    }
                    let label = chrono::NaiveDate::from_ymd_opt(y, m, 1).map(|d| d.format("%B %Y").to_string()).unwrap_or_default();
                    ui.label(RichText::new(label).strong());
                    if ui.small_button("›").clicked() {
                        *month = Some(if m == 12 { (y + 1, 1) } else { (y, m + 1) });
                    }
                });
                let mut picked = None;
                egui::Grid::new("datepick").spacing(vec2(2.0, 2.0)).show(ui, |ui| {
                    for d in ["S", "M", "T", "W", "T", "F", "S"] {
                        ui.label(RichText::new(d).size(11.0).color(p.faint));
                    }
                    ui.end_row();
                    for (i, day) in db::month_grid(y, m).into_iter().enumerate() {
                        let sel = Some(day) == cur;
                        let txt = RichText::new(day.day().to_string()).size(12.0).color(if day.month() == m { p.text } else { p.faint });
                        if ui.add(egui::Button::selectable(sel, txt).min_size(vec2(32.0, 24.0))).clicked() {
                            picked = Some(day);
                        }
                        if i % 7 == 6 {
                            ui.end_row();
                        }
                    }
                });
                if let Some(d) = picked {
                    self.set_value(row, &prop.id, Some(Value::Date { start: d.format("%Y-%m-%d").to_string(), end: None }));
                    return false;
                }
                ui.add_space(4.0);
                if menu_row(ui, p, "✕", "Clear", None, false, false, false).clicked() {
                    self.set_value(row, &prop.id, None);
                    return false;
                }
                true
            }
            PropKind::Relation => {
                let mut ids = match &val { Some(Value::Pages(v)) => v.clone(), _ => vec![] };
                let te = TextEdit::singleline(query).hint_text("Search for a page…").desired_width(f32::INFINITY).return_key(None).show(ui);
                if std::mem::take(first) {
                    te.response.response.request_focus();
                }
                let q = query.trim().to_lowercase();
                let pool: Vec<String> = match &prop.target {
                    Some(t) if self.ws.is_db(t) => self.ws.rows(t),
                    _ => self.ws.pages.keys().filter(|id| !self.ws.is_trashed(id) && !self.ws.is_db(id)).cloned().collect(),
                };
                let mut list: Vec<String> = pool.into_iter().filter(|id| q.is_empty() || self.ws.title_of(id).to_lowercase().contains(&q)).collect();
                list.sort_by_key(|id| (!ids.contains(id), self.ws.title_of(id).to_lowercase()));
                let mut changed = false;
                ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                    for id in list.iter().take(60) {
                        let on = ids.contains(id);
                        if menu_row(ui, p, &self.ws.icon_of(id), &self.ws.title_of(id), None, false, false, on).clicked() {
                            if on { ids.retain(|x| x != id) } else { ids.push(id.clone()) }
                            changed = true;
                        }
                    }
                    if list.is_empty() {
                        ui.label(RichText::new("No pages found").color(p.faint));
                    }
                });
                if changed {
                    self.set_value(row, &prop.id, Some(Value::Pages(ids)));
                }
                if enter {
                    return false;
                }
                true
            }
            _ => {
                // select / status / multi-select
                let multi = prop.kind == PropKind::MultiSelect;
                let mut chosen = val.as_ref().map(|v| v.options()).unwrap_or_default();
                if multi && !chosen.is_empty() {
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
                    let mut x = r.left();
                    let mut remove = None;
                    for o in &chosen {
                        let pr = pill(ui.painter(), pos2(x, r.center().y), &format!("{o} ✕"), prop.color_of(o), dark);
                        if ui.interact(pr, Id::unique(("rm-opt", row, o)), Sense::click()).clicked() {
                            remove = Some(o.clone());
                        }
                        x = pr.right() + 4.0;
                    }
                    if let Some(o) = remove {
                        chosen.retain(|x| *x != o);
                        self.set_value(row, &prop.id, Some(Value::Options(chosen.clone())));
                    }
                }
                let te = TextEdit::singleline(query).hint_text("Search or create an option…").desired_width(f32::INFINITY).return_key(None).show(ui);
                if std::mem::take(first) || !te.response.response.has_focus() {
                    te.response.response.request_focus();
                }
                let q = query.trim().to_string();
                let matches: Vec<&db::SelectOption> = prop.options.iter().filter(|o| q.is_empty() || o.name.to_lowercase().contains(&q.to_lowercase())).collect();
                let mut pick: Option<String> = None;
                ui.add_space(4.0);
                ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
                    for o in &matches {
                        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
                        if resp.hovered() {
                            ui.painter().rect_filled(r, 4.0, p.hover);
                        }
                        pill(ui.painter(), pos2(r.left() + 6.0, r.center().y), &o.name, &o.color, dark);
                        if chosen.contains(&o.name) {
                            icons::paint(ui.painter(), pos2(r.right() - 16.0, r.center().y), Icon::Check, p.muted);
                        }
                        if resp.clicked() {
                            pick = Some(o.name.clone());
                        }
                    }
                    if !q.is_empty() && !prop.options.iter().any(|o| o.name.eq_ignore_ascii_case(&q)) {
                        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
                        if resp.hovered() || matches.is_empty() {
                            ui.painter().rect_filled(r, 4.0, p.hover);
                        }
                        let g = ui.painter().text(pos2(r.left() + 6.0, r.center().y), Align2::LEFT_CENTER, "Create", FontId::proportional(13.0), p.muted);
                        pill(ui.painter(), pos2(g.right() + 6.0, r.center().y), &q, db::COLORS[1 + prop.options.len() % 9], dark);
                        if resp.clicked() {
                            pick = Some(q.clone());
                        }
                    }
                });
                if enter && pick.is_none() {
                    if q.is_empty() {
                        return false; // Enter on an empty search just closes the editor
                    }
                    pick = prop.options.iter().find(|o| o.name.eq_ignore_ascii_case(&q)).or(matches.first().copied()).map(|o| o.name.clone()).or_else(|| Some(q.clone()));
                }
                if let Some(name) = pick {
                    if let Some(d) = self.db_mut(dbid) {
                        if let Some(pp) = d.prop_mut(&prop.id) {
                            pp.ensure_option(&name);
                        }
                    }
                    if multi {
                        if chosen.contains(&name) { chosen.retain(|x| *x != name) } else { chosen.push(name) }
                        self.set_value(row, &prop.id, Some(Value::Options(chosen)));
                        query.clear();
                        return true;
                    }
                    let same = chosen.first() == Some(&name);
                    self.set_value(row, &prop.id, if same { None } else { Some(Value::Options(vec![name])) });
                    return false;
                }
                true
            }
        }
    }

    fn prop_popup(&mut self, ui: &mut Ui, p: &Pal, dbid: &str, pid: &str, section: &mut Option<&'static str>) -> bool {
        let dark = ui.visuals().dark_mode;
        let Some(db) = self.db_of(dbid) else { return false };
        let Some(prop) = db.prop(pid).cloned() else { return false };
        ui.spacing_mut().item_spacing.y = 2.0;
        // Name
        let mut name = prop.name.clone();
        let te = TextEdit::singleline(&mut name).desired_width(f32::INFINITY).font(FontId::proportional(14.0)).show(ui);
        if name != prop.name {
            if let Some(pp) = self.db_mut(dbid).and_then(|d| d.prop_mut(pid)) {
                pp.name = name;
            }
            self.mark();
        }
        if te.response.response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            return false;
        }
        ui.add_space(4.0);
        // Type
        if menu_row(ui, p, prop.kind.glyph(), &format!("Type: {}", prop.kind.name()), None, *section == Some("type"), false, false).clicked() {
            *section = if *section == Some("type") { None } else { Some("type") };
        }
        if *section == Some("type") {
            ScrollArea::vertical().max_height(260.0).id_salt("types").show(ui, |ui| {
                for k in PropKind::ALL {
                    if menu_row(ui, p, k.glyph(), k.name(), None, false, false, k == prop.kind).clicked() && k != prop.kind {
                        self.change_kind(dbid, pid, k);
                        *section = None;
                    }
                }
            });
        }
        // Options
        if prop.kind.has_options() {
            ui.add_space(4.0);
            ui.label(RichText::new("  Options").size(12.0).color(p.faint));
            let mut remove = None;
            for (i, o) in prop.options.iter().enumerate() {
                ui.horizontal(|ui| {
                    let (sw, resp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
                    ui.painter().rect_filled(sw.shrink(3.0), 4.0, opt_colors(&o.color, dark).0);
                    if resp.on_hover_text("Change colour").clicked() {
                        let next = db::COLORS[(db::COLORS.iter().position(|c| *c == o.color).unwrap_or(0) + 1) % db::COLORS.len()];
                        if let Some(pp) = self.db_mut(dbid).and_then(|d| d.prop_mut(pid)) {
                            pp.options[i].color = next.into();
                        }
                        self.mark();
                    }
                    let mut n = o.name.clone();
                    if ui.add(TextEdit::singleline(&mut n).desired_width(170.0)).changed() {
                        self.rename_option(dbid, pid, &o.name, &n);
                    }
                    if ui.small_button("✕").on_hover_text("Delete option").clicked() {
                        remove = Some(o.name.clone());
                    }
                });
            }
            if let Some(o) = remove {
                self.rename_option(dbid, pid, &o, "");
            }
            if ui.small_button("+ Add option").clicked() {
                if let Some(pp) = self.db_mut(dbid).and_then(|d| d.prop_mut(pid)) {
                    let n = format!("Option {}", pp.options.len() + 1);
                    pp.ensure_option(&n);
                }
                self.mark();
            }
        }
        // Relation target
        if prop.kind == PropKind::Relation {
            let target = prop.target.as_deref().map(|t| self.ws.title_of(t)).unwrap_or_else(|| "Any page".into());
            if menu_row(ui, p, "↗", &format!("Links to: {target}"), None, *section == Some("target"), false, false).clicked() {
                *section = if *section == Some("target") { None } else { Some("target") };
            }
            if *section == Some("target") {
                let mut dbs: Vec<String> = self.ws.pages.values().filter(|x| x.db.is_some() && x.trashed.is_none()).map(|x| x.id.clone()).collect();
                dbs.sort_by_key(|id| self.ws.title_of(id).to_lowercase());
                ScrollArea::vertical().max_height(220.0).id_salt("targets").show(ui, |ui| {
                    if menu_row(ui, p, "📄", "Any page", None, false, false, prop.target.is_none()).clicked() {
                        if let Some(pp) = self.db_mut(dbid).and_then(|d| d.prop_mut(pid)) {
                            pp.target = None;
                        }
                        self.mark();
                    }
                    for id in dbs {
                        let on = prop.target.as_deref() == Some(id.as_str());
                        if menu_row(ui, p, &self.ws.icon_of(&id), &self.ws.title_of(&id), None, false, false, on).clicked() {
                            if let Some(pp) = self.db_mut(dbid).and_then(|d| d.prop_mut(pid)) {
                                pp.target = Some(id.clone());
                            }
                            self.mark();
                        }
                    }
                });
            }
        }
        ui.add_space(4.0);
        ui.separator();
        if menu_row(ui, p, "↑", "Sort ascending", None, false, false, false).clicked() {
            self.set_sort(dbid, Some((pid.into(), false)));
            return false;
        }
        if menu_row(ui, p, "↓", "Sort descending", None, false, false, false).clicked() {
            self.set_sort(dbid, Some((pid.into(), true)));
            return false;
        }
        if menu_row(ui, p, "👁", "Hide in this view", None, false, false, false).clicked() {
            let owner = self.view_owner(dbid);
            self.edit_view(&owner, |v| v.hidden.push(pid.into()));
            return false;
        }
        if menu_row(ui, p, "✕", "Delete property", None, false, true, false).clicked() {
            if let Some(d) = self.db_mut(dbid) {
                d.props.retain(|x| x.id != pid);
            }
            for r in self.ws.rows(dbid) {
                self.ws.pages.get_mut(&r).unwrap().props.remove(pid);
            }
            self.mark();
            return false;
        }
        true
    }

    fn change_kind(&mut self, dbid: &str, pid: &str, k: PropKind) {
        let rows = self.ws.rows(dbid);
        let titles: std::collections::HashMap<String, String> = self.ws.pages.keys().map(|id| (id.clone(), self.ws.title_of(id))).collect();
        let t = |id: &str| titles.get(id).cloned().unwrap_or_default();
        let mut new_opts: Vec<String> = vec![];
        for r in &rows {
            let page = self.ws.pages.get_mut(r).unwrap();
            if let Some(v) = page.props.remove(pid) {
                if let Some(nv) = db::convert(&v, k, &t) {
                    if k.has_options() {
                        new_opts.extend(nv.options());
                    }
                    page.props.insert(pid.into(), nv);
                }
            }
        }
        if let Some(pp) = self.db_mut(dbid).and_then(|d| d.prop_mut(pid)) {
            pp.kind = k;
            if k == PropKind::Status && pp.options.is_empty() {
                pp.options = Prop::new("", PropKind::Status).options;
            }
            for o in new_opts {
                pp.ensure_option(&o);
            }
        }
        self.mark();
    }

    /// Rename an option everywhere it's used ("" deletes it).
    fn rename_option(&mut self, dbid: &str, pid: &str, from: &str, to: &str) {
        if let Some(pp) = self.db_mut(dbid).and_then(|d| d.prop_mut(pid)) {
            if to.is_empty() {
                pp.options.retain(|o| o.name != from);
            } else if let Some(o) = pp.options.iter_mut().find(|o| o.name == from) {
                o.name = to.into();
            }
        }
        for r in self.ws.rows(dbid) {
            let page = self.ws.pages.get_mut(&r).unwrap();
            if let Some(Value::Options(o)) = page.props.get_mut(pid) {
                if to.is_empty() {
                    o.retain(|x| x != from);
                } else {
                    for x in o.iter_mut() {
                        if x == from {
                            *x = to.into();
                        }
                    }
                }
                if o.is_empty() {
                    page.props.remove(pid);
                }
            }
        }
        self.mark();
    }

    fn view_popup(&mut self, ui: &mut Ui, p: &Pal, dbid: &str, section: &mut Option<String>) -> bool {
        let owner = self.view_owner(dbid);
        let (views, vi) = self.views_of(&owner);
        let vi = vi.min(views.len().saturating_sub(1));
        let Some(mut v) = views.get(vi).cloned() else { return false };
        // Properties come from the database the view shows.
        let Some(db) = self.db_of(v.source.as_deref().filter(|s| self.ws.is_db(s)).unwrap_or(dbid)) else { return false };
        let before = format!("{v:?}");
        let mut close = false;
        ui.spacing_mut().item_spacing.y = 2.0;
        ScrollArea::vertical().max_height(520.0).id_salt("viewpop").show(ui, |ui| {
            ui.add(TextEdit::singleline(&mut v.name).desired_width(f32::INFINITY));
            ui.add_space(6.0);
            ui.label(RichText::new("  Layout").size(12.0).color(p.faint));
            ui.horizontal(|ui| {
                for k in ViewKind::ALL {
                    if ui.add(egui::Button::selectable(v.kind == k, k.name())).clicked() {
                        if v.name == v.kind.name() {
                            v.name = k.name().into();
                        }
                        v.kind = k;
                    }
                }
            });
            if v.kind == ViewKind::Gallery {
                let cur = v.cover.as_deref().and_then(|c| db.prop(c)).map(|x| x.name.clone()).unwrap_or_else(|| if v.cover.as_deref() == Some("page") { "Page cover".into() } else { "None".into() });
                if menu_row(ui, p, "🖼", &format!("Card image: {cur}"), None, section.as_deref() == Some("cover"), false, false).clicked() {
                    *section = if section.as_deref() == Some("cover") { None } else { Some("cover".into()) };
                }
                if section.as_deref() == Some("cover") {
                    if menu_row(ui, p, "", "None", None, false, false, v.cover.is_none()).clicked() {
                        v.cover = None;
                    }
                    if menu_row(ui, p, "", "Page cover", None, false, false, v.cover.as_deref() == Some("page")).clicked() {
                        v.cover = Some("page".into());
                    }
                    for pr in db.props.iter().filter(|x| x.kind == PropKind::Files) {
                        if menu_row(ui, p, pr.kind.glyph(), &pr.name, None, false, false, v.cover.as_deref() == Some(pr.id.as_str())).clicked() {
                            v.cover = Some(pr.id.clone());
                        }
                    }
                }
                ui.checkbox(&mut v.small, "Small cards");
            }
            // Group-by / date property
            let (label, kinds): (&str, &[PropKind]) = match v.kind {
                ViewKind::Board => ("Group by", &[PropKind::Select, PropKind::Status]),
                ViewKind::Calendar => ("Show by date", &[PropKind::Date]),
                _ => ("", &[]),
            };
            if !kinds.is_empty() {
                let cur = match v.kind {
                    ViewKind::Board => db.group_prop(&v).map(|x| x.name.clone()),
                    _ => db.date_prop(&v).map(|x| x.name.clone()),
                }
                .unwrap_or_else(|| "—".into());
                if menu_row(ui, p, "⇅", &format!("{label}: {cur}"), None, section.as_deref() == Some("by"), false, false).clicked() {
                    *section = if section.as_deref() == Some("by") { None } else { Some("by".into()) };
                }
                if section.as_deref() == Some("by") {
                    for pr in db.props.iter().filter(|x| kinds.contains(&x.kind)) {
                        if menu_row(ui, p, pr.kind.glyph(), &pr.name, None, false, false, cur == pr.name).clicked() {
                            v.by = Some(pr.id.clone());
                            *section = None;
                        }
                    }
                }
            }
            // Sort
            ui.add_space(6.0);
            let sort_label = match &v.sort {
                Some((s, d)) => format!("Sort: {} {}", Self::prop_name(&db, s), if *d { "↓ descending" } else { "↑ ascending" }),
                None => "Sort: none".into(),
            };
            if menu_row(ui, p, "↕", &sort_label, None, section.as_deref() == Some("sort"), false, false).clicked() {
                *section = if section.as_deref() == Some("sort") { None } else { Some("sort".into()) };
            }
            if section.as_deref() == Some("sort") {
                let mut opts: Vec<(String, String)> = vec![("title".into(), db.title_name())];
                opts.extend(db.props.iter().map(|x| (x.id.clone(), x.name.clone())));
                if menu_row(ui, p, "—", "None", None, false, false, v.sort.is_none()).clicked() {
                    v.sort = None;
                }
                for (id, name) in opts {
                    let on = v.sort.as_ref().is_some_and(|s| s.0 == id);
                    if menu_row(ui, p, "", &name, None, false, false, on).clicked() {
                        let desc = v.sort.as_ref().is_some_and(|s| s.0 == id && !s.1);
                        v.sort = Some((id, desc));
                    }
                }
            }
            // Filters
            ui.add_space(6.0);
            ui.label(RichText::new("  Filters").size(12.0).color(p.faint));
            let mut remove = None;
            let mut props: Vec<(String, String)> = vec![("title".into(), db.title_name())];
            props.extend(db.props.iter().map(|x| (x.id.clone(), x.name.clone())));
            for (i, f) in v.filters.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    let pname = props.iter().find(|x| x.0 == f.prop).map(|x| x.1.clone()).unwrap_or_else(|| "?".into());
                    if ui.button(format!("{pname} ▾")).clicked() {
                        *section = Some(format!("fp{i}"));
                    }
                    if ui.button(format!("{} ▾", f.op.name())).clicked() {
                        *section = Some(format!("fo{i}"));
                    }
                    if f.op.needs_value() {
                        ui.add(TextEdit::singleline(&mut f.value).desired_width(80.0));
                    }
                    if ui.small_button("✕").clicked() {
                        remove = Some(i);
                    }
                });
                if section.as_deref() == Some(&format!("fp{i}")) {
                    for (id, name) in &props {
                        if menu_row(ui, p, "", name, None, false, false, *id == f.prop).clicked() {
                            f.prop = id.clone();
                            *section = None;
                        }
                    }
                }
                if section.as_deref() == Some(&format!("fo{i}")) {
                    for op in FilterOp::ALL {
                        if menu_row(ui, p, "", op.name(), None, false, false, op == f.op).clicked() {
                            f.op = op;
                            *section = None;
                        }
                    }
                }
            }
            if let Some(i) = remove {
                v.filters.remove(i);
            }
            if ui.small_button("+ Add filter").clicked() {
                v.filters.push(Filter { prop: "title".into(), op: FilterOp::Contains, value: String::new() });
            }
            // Visible properties
            ui.add_space(6.0);
            ui.label(RichText::new("  Properties shown").size(12.0).color(p.faint));
            for pr in &db.props {
                let mut shown = !v.hidden.contains(&pr.id);
                if ui.checkbox(&mut shown, pr.name.clone()).changed() {
                    if shown { v.hidden.retain(|x| *x != pr.id) } else { v.hidden.push(pr.id.clone()) }
                }
            }
            ui.add_space(6.0);
            ui.separator();
            if menu_row(ui, p, "⧉", "Duplicate view", None, false, false, false).clicked() {
                let mut nv = v.clone();
                nv.id = model::uid();
                nv.name = format!("{} (copy)", v.name);
                if let Some((vs, cur)) = self.views_mut(&owner) {
                    vs.push(nv);
                    *cur = vs.len() - 1;
                }
                self.mark();
                close = true;
            }
            if views.len() > 1 && menu_row(ui, p, "✕", "Delete view", None, false, true, false).clicked() {
                if let Some((vs, cur)) = self.views_mut(&owner) {
                    vs.remove(vi);
                    *cur = 0;
                }
                self.mark();
                close = true;
            }
        });
        if close {
            return false;
        }
        if format!("{v:?}") != before {
            if let Some((vs, _)) = self.views_mut(&owner) {
                if let Some(slot) = vs.get_mut(vi) {
                    *slot = v;
                }
            }
            self.mark();
        }
        true
    }
}
