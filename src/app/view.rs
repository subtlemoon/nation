//! Drawing: sidebar, top bar, page, blocks, popups, dialogs.

use super::keys::take;
use super::*;
use egui::{RichText, ScrollArea, ViewportCommand};

/// Per-frame state shared by the blocks of a page while drawing them.
pub(super) struct RowCx {
    nums: Vec<usize>,
    only: bool,
    focused_id: Option<Id>,
    pointer: Option<Pos2>,
    acts: Vec<Act>,
    rects: Vec<(String, Rect)>,
    new_focus: Option<FocusInfo>,
    changed: bool,
    toolbar: Option<(String, Pos2, (usize, usize))>,
}

// ---------------------------------------------------------------------------------------------
// Text styling

#[derive(Clone, Copy)]
struct Base {
    size: f32,
    line: f32,
    bold: bool,
    mono: bool,
    color: Color32,
    faint: Color32,
    strike: bool,
    code_fg: Color32,
    code_bg: Color32,
}

fn base_for(kind: Kind, checked: bool, p: &Pal) -> Base {
    let (size, line, bold) = match kind {
        Kind::H1 => (32.0, 40.0, true),
        Kind::H2 => (24.0, 32.0, true),
        Kind::H3 => (20.0, 28.0, true),
        Kind::Quote => (16.0, 24.0, false),
        Kind::Code => (14.0, 20.0, false),
        _ => (16.0, 24.0, false),
    };
    let done = kind == Kind::Todo && checked;
    Base {
        size,
        line,
        bold,
        mono: kind == Kind::Code,
        color: if done { p.faint } else { p.text },
        faint: p.faint,
        strike: done,
        code_fg: p.code_fg,
        code_bg: p.code_bg,
    }
}

fn fmt(b: &Base, st: &model::Style) -> TextFormat {
    let size = if st.code { b.size * 0.88 } else { b.size };
    let family = if b.mono || st.code {
        FontFamily::Monospace
    } else if b.bold || st.bold {
        FontFamily::Name("bold".into())
    } else {
        FontFamily::Proportional
    };
    let mut f = TextFormat {
        font_id: FontId::new(size, family),
        color: b.color,
        line_height: Some(b.line),
        italics: st.italic,
        ..Default::default()
    };
    if st.code {
        f.color = b.code_fg;
        f.background = b.code_bg;
    }
    if st.strike || b.strike {
        f.strikethrough = Stroke::new(1.0, f.color);
    }
    if st.link {
        f.underline = Stroke::new(1.0, b.faint);
    }
    f
}

/// Lay out a block's Markdown. When the block isn't being edited the syntax markers (`**`, `` ` ``…)
/// are drawn invisibly so the text reads like formatted text; while editing they show, dimmed.
fn make_job(text: &str, b: &Base, show_markers: bool) -> LayoutJob {
    let mut job = LayoutJob::default();
    let plain = model::Style::default();
    if b.mono || text.is_empty() {
        job.append(text, 0.0, fmt(b, &plain));
        return job;
    }
    for sp in model::parse_inline(text) {
        let s = &text[sp.start..sp.end];
        if sp.style.marker {
            let mut f = fmt(b, &plain);
            if show_markers {
                f.color = b.faint;
            } else {
                f.font_id = FontId::proportional(0.5);
                f.color = Color32::TRANSPARENT;
            }
            job.append(s, 0.0, f);
        } else {
            job.append(s, 0.0, fmt(b, &sp.style));
        }
    }
    job
}

pub(super) fn open_url_pub(url: &str) {
    open_url(url)
}

fn open_url(url: &str) {
    // Files attached to pages (PDFs etc.) live in the assets folder.
    if let Some(name) = url.strip_prefix("asset:") {
        let path = model::assets_dir().join(name.replace(['/', '\\'], ""));
        if path.exists() {
            #[cfg(windows)]
            let _ = std::process::Command::new("explorer").arg(&path).spawn();
            #[cfg(target_os = "macos")]
            let _ = std::process::Command::new("open").arg(&path).spawn();
            #[cfg(all(unix, not(target_os = "macos")))]
            let _ = std::process::Command::new("xdg-open").arg(&path).spawn();
        }
        return;
    }
    if !(url.starts_with("http://") || url.starts_with("https://") || url.starts_with("mailto:")) {
        return;
    }
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer").arg(url).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}

/// Markdown shortcut just typed at the start of a block: returns (new kind, chars to strip, checked).
/// Compares with the text before the edit so it also works when several characters arrive at once.
fn shortcut(before: &str, text: &str) -> Option<(Kind, usize, bool)> {
    let text_n = text.replace('\u{a0}', " ");
    let before_n = before.replace('\u{a0}', " ");
    let pats: &[(&str, Kind, bool)] = &[
        ("### ", Kind::H3, false),
        ("## ", Kind::H2, false),
        ("# ", Kind::H1, false),
        ("- [ ] ", Kind::Todo, false),
        ("[ ] ", Kind::Todo, false),
        ("[x] ", Kind::Todo, true),
        ("[] ", Kind::Todo, false),
        ("- ", Kind::Ul, false),
        ("* ", Kind::Ul, false),
        ("+ ", Kind::Ul, false),
        ("> ", Kind::Quote, false),
        ("\" ", Kind::Quote, false),
        ("```", Kind::Code, false),
    ];
    if text_n == "---" && before_n != "---" {
        return Some((Kind::Divider, 3, false));
    }
    for (p, k, c) in pats {
        if text_n.starts_with(p) && !before_n.starts_with(p) {
            return Some((*k, char_len(p), *c));
        }
    }
    // "1. " / "2) " …
    let digits = text_n.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 {
        let rest = &text_n[digits..];
        if (rest.starts_with(". ") || rest.starts_with(") ")) && !before_n.starts_with(&text_n[..digits + 2]) {
            return Some((Kind::Ol, digits + 2, false));
        }
    }
    None
}

/// Where a "/" was just typed (char index), if it starts a word.
fn typed_slash(before: &str, text: &str) -> Option<usize> {
    let a: Vec<char> = before.chars().collect();
    let b: Vec<char> = text.chars().collect();
    if b.len() <= a.len() {
        return None;
    }
    let pre = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let inserted = &b[pre..pre + (b.len() - a.len())];
    let k = inserted.iter().rposition(|c| *c == '/')?;
    let at = pre + k;
    (at == 0 || b[at - 1].is_whitespace()).then_some(at)
}

// ---------------------------------------------------------------------------------------------
// Small drawing helpers. Rows, icons and controls sit on a 4px grid: rows are 32 tall, icons are
// 16px in a 20px box, labels start 28px after the icon box.

use super::icons::{self, Icon};

/// A small key label, like a keycap: "Ctrl K".
pub(super) fn keycap(ui: &Ui, p: &Pal, right_center: Pos2, text: &str) {
    let g = ui.painter().layout_no_wrap(text.to_string(), FontId::monospace(11.0), p.faint);
    let r = Rect::from_min_size(pos2(right_center.x - g.size().x - 8.0, right_center.y - 10.0), vec2(g.size().x + 8.0, 20.0));
    ui.painter().rect_stroke(r, 4.0, Stroke::new(1.0, p.border), StrokeKind::Inside);
    ui.painter().galley(pos2(r.left() + 4.0, r.center().y - g.size().y / 2.0), g, p.faint);
}

/// A navigation row: icon, label, and a keycap or quiet text on the right.
fn row_button(ui: &mut Ui, p: &Pal, icon: Icon, label: &str, right: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, 6.0, p.hover);
    }
    icons::paint(ui.painter(), pos2(rect.left() + 18.0, rect.center().y), icon, p.muted);
    ui.painter().text(pos2(rect.left() + 36.0, rect.center().y), Align2::LEFT_CENTER, label, FontId::proportional(14.0), p.muted);
    if right.starts_with("Ctrl") {
        keycap(ui, p, pos2(rect.right() - 8.0, rect.center().y), right);
    } else if !right.is_empty() {
        ui.painter().text(pos2(rect.right() - 8.0, rect.center().y), Align2::RIGHT_CENTER, right, FontId::proportional(12.0), p.faint);
    }
    resp
}

/// A quiet text action with an icon (28 tall), like "Add icon" above a page title.
fn quiet_action(ui: &mut Ui, p: &Pal, icon: Icon, label: &str) -> egui::Response {
    let g = ui.painter().layout_no_wrap(label.to_string(), FontId::proportional(14.0), p.faint);
    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 36.0, 28.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(r, 6.0, p.hover);
    }
    icons::paint(ui.painter(), pos2(r.left() + 16.0, r.center().y), icon, p.faint);
    ui.painter().galley(pos2(r.left() + 28.0, r.center().y - g.size().y / 2.0), g, p.faint);
    resp
}

/// A square icon button (28×28) with a hover surface.
pub(super) fn icon_button(ui: &mut Ui, p: &Pal, icon: Icon, tip: &str) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(r, 6.0, p.hover);
    }
    icons::paint(ui.painter(), r.center(), icon, p.muted);
    if tip.is_empty() { resp } else { resp.on_hover_text(tip) }
}

/// A menu row. Rows with a description (the / menu) show their icon on a small tile; plain menu
/// rows show the icon alone, in the same column as the labels of other rows.
pub(super) fn menu_row(ui: &mut Ui, p: &Pal, glyph: &str, label: &str, sub: Option<&str>, sel: bool, danger: bool, check: bool) -> egui::Response {
    let h = if sub.is_some() { 44.0 } else { 32.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
    let painter = ui.painter();
    if sel || resp.hovered() {
        painter.rect_filled(rect, 6.0, p.hover);
    }
    let col = if danger { p.danger } else { p.text };
    let icon_col = if danger { p.danger } else { p.muted };
    let x;
    if sub.is_some() {
        let g = Rect::from_min_size(pos2(rect.left() + 8.0, rect.center().y - 14.0), vec2(28.0, 28.0));
        painter.rect_filled(g, 6.0, p.bg);
        painter.rect_stroke(g, 6.0, Stroke::new(1.0, p.border), StrokeKind::Inside);
        match icons::from_glyph(glyph) {
            Some(i) => icons::paint(painter, g.center(), i, icon_col),
            None => {
                painter.text(g.center(), Align2::CENTER_CENTER, glyph, FontId::proportional(13.0), icon_col);
            }
        }
        x = g.right() + 12.0;
    } else {
        let c = pos2(rect.left() + 18.0, rect.center().y);
        match icons::from_glyph(glyph) {
            Some(i) => icons::paint(painter, c, i, icon_col),
            None if !glyph.is_empty() => {
                painter.text(c, Align2::CENTER_CENTER, glyph, FontId::proportional(14.0), icon_col);
            }
            None => {}
        }
        x = rect.left() + 36.0;
    }
    let clip = Rect::from_min_max(pos2(x, rect.top()), pos2(rect.right() - if check { 28.0 } else { 8.0 }, rect.bottom()));
    match sub {
        Some(s) => {
            ui.painter_at(clip).text(pos2(x, rect.center().y - 8.0), Align2::LEFT_CENTER, label, FontId::proportional(14.0), col);
            ui.painter_at(clip).text(pos2(x, rect.center().y + 8.0), Align2::LEFT_CENTER, s, FontId::proportional(12.0), p.faint);
        }
        None => {
            ui.painter_at(clip).text(pos2(x, rect.center().y), Align2::LEFT_CENTER, label, FontId::proportional(14.0), col);
        }
    }
    if check {
        icons::paint(ui.painter(), pos2(rect.right() - 16.0, rect.center().y), Icon::Check, p.muted);
    }
    resp
}

pub(super) fn popup_area<R>(ctx: &egui::Context, id: &str, pos: Pos2, p: &Pal, width: f32, add: impl FnOnce(&mut Ui) -> R) -> (R, Rect) {
    let r = egui::Area::new(Id::unique(id)).order(Order::Foreground).fixed_pos(pos).constrain(true).show(ctx, |ui| {
        Frame::popup(ui.style())
            .fill(p.bg)
            .stroke(Stroke::new(1.0, p.border))
            .corner_radius(8.0)
            .inner_margin(Margin::same(4))
            .show(ui, |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                add(ui)
            })
            .inner
    });
    (r.inner, r.response.rect)
}

// ---------------------------------------------------------------------------------------------

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.frame += 1;

        let theme = self.ws.settings.theme.clone().unwrap_or_else(|| "system".into());
        if self.theme_set.as_deref() != Some(theme.as_str()) {
            ctx.set_theme(match theme.as_str() {
                "light" => egui::ThemePreference::Light,
                "dark" => egui::ThemePreference::Dark,
                _ => egui::ThemePreference::System,
            });
            self.theme_set = Some(theme);
        }

        // A click outside an open popup closes it.
        if self.frame > self.popup_born + 1 && ctx.input(|i| i.pointer.any_pressed()) {
            if let (Some(r), Some(pp)) = (self.popup_rect, ctx.input(|i| i.pointer.interact_pos())) {
                if !r.contains(pp) {
                    self.close_popups();
                }
            }
        }

        self.handle_keys(&ctx);
        let dropped: Vec<std::path::PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        if !dropped.is_empty() {
            self.drop_files(dropped);
        }
        self.images.forget_unused(&ctx);
        self.poll_import();
        let p = pal(ui.visuals().dark_mode);

        if !self.ws.settings.noside {
            self.sidebar(ui, &p);
        }
        self.topbar(ui, &p);
        egui::CentralPanel::default().frame(Frame::new().fill(p.bg)).show(ui, |ui| self.page_view(ui, &p));
        self.popups(&ctx, &p);
        self.modal_ui(&ctx, &p);

        if let Some((msg, t)) = &self.toast {
            if t.elapsed() < Duration::from_millis(1600) {
                let msg = msg.clone();
                egui::Area::new(Id::unique("toast"))
                    .order(Order::Tooltip)
                    .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -24.0))
                    .show(&ctx, |ui| {
                        Frame::new().fill(p.text).corner_radius(6.0).inner_margin(Margin::symmetric(14, 8)).show(ui, |ui| {
                            ui.label(RichText::new(msg).color(p.bg).size(14.0));
                        });
                    });
                ctx.request_repaint_after(Duration::from_millis(1600) - t.elapsed());
            } else {
                self.toast = None;
            }
        }

        let title = match self.cur() {
            Some(c) => format!("{} — Nation", self.ws.title_of(&c)),
            None => "Nation".into(),
        };
        if title != self.title_sent {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title_sent = title;
        }

        if let Some(t) = self.dirty {
            let wait = Duration::from_millis(400);
            if t.elapsed() >= wait {
                self.save_now();
            } else {
                ctx.request_repaint_after(wait - t.elapsed());
            }
        }
    }

    #[cfg(feature = "gl")]
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_now();
    }

    #[cfg(not(feature = "gl"))]
    fn on_exit(&mut self) {
        self.save_now();
    }

    /// egui sizes its glyph texture to the GPU's maximum width (often 16384 px, i.e. 64 KB per row).
    /// A notes app needs far less; capping it saves tens of MB once emoji and headings are drawn.
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        raw.max_texture_side = Some(raw.max_texture_side.unwrap_or(2048).min(2048));
    }

    fn clear_color(&self, v: &egui::Visuals) -> [f32; 4] {
        v.panel_fill.to_normalized_gamma_f32()
    }
}

impl App {
    // ---- sidebar -------------------------------------------------------------------------------

    fn tree_rows(&self) -> Vec<(String, usize, bool)> {
        fn walk(ws: &Workspace, ids: &[String], depth: usize, out: &mut Vec<(String, usize, bool)>) {
            for id in ids {
                let Some(p) = ws.pages.get(id) else { continue };
                if p.trashed.is_some() || out.iter().any(|(x, _, _)| x == id) {
                    continue;
                }
                let kids: Vec<String> = if p.db.is_some() {
                    vec![] // database rows are reached through the database, not the sidebar
                } else {
                    p.children.iter().filter(|c| ws.pages.get(*c).is_some_and(|k| k.trashed.is_none())).cloned().collect()
                };
                out.push((id.clone(), depth, !kids.is_empty()));
                if p.open {
                    walk(ws, &kids, depth + 1, out);
                }
            }
        }
        let mut out = vec![];
        walk(&self.ws, &self.ws.root, 0, &mut out);
        out
    }

    fn sidebar(&mut self, ui: &mut Ui, p: &Pal) {
        egui::Panel::left("side")
            .resizable(false)
            .exact_size(248.0)
            .frame(Frame::new().fill(p.side).inner_margin(Margin::symmetric(8, 8)).stroke(Stroke::new(1.0, p.border)))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
                // Workspace: a flat mark and the name.
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
                let logo = Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), vec2(20.0, 20.0));
                ui.painter().rect_filled(logo, 4.0, p.text);
                ui.painter().text(logo.center(), Align2::CENTER_CENTER, "N", bold(12.0), p.side);
                ui.painter().text(pos2(rect.left() + 36.0, rect.center().y), Align2::LEFT_CENTER, "Nation", bold(14.0), p.text);
                let hide = Rect::from_center_size(pos2(rect.right() - 16.0, rect.center().y), vec2(28.0, 28.0));
                let hr = ui.interact(hide, Id::unique("hide-side"), Sense::click()).on_hover_text("Close sidebar  Ctrl+\\");
                if hr.hovered() {
                    ui.painter().rect_filled(hide, 6.0, p.active);
                }
                icons::paint(ui.painter(), hide.center(), Icon::ChevronsLeft, p.muted);
                if hr.clicked() {
                    self.ws.settings.noside = true;
                    self.mark();
                }
                ui.add_space(4.0);
                if row_button(ui, p, Icon::Search, "Search", "Ctrl K").clicked() {
                    self.toggle_search();
                }
                if row_button(ui, p, Icon::Plus, "New page", "Ctrl N").clicked() {
                    self.new_page(None);
                }
                ui.add_space(24.0);
                let (lr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 16.0), Sense::hover());
                ui.painter().text(pos2(lr.left() + 8.0, lr.center().y), Align2::LEFT_CENTER, "Pages", FontId::proportional(12.0), p.faint);
                ui.add_space(6.0);

                let foot = 4.0 * 34.0 + 8.0;
                let rows = self.tree_rows();
                let mut act: Option<Act> = None;
                ScrollArea::vertical().max_height((ui.available_height() - foot).max(40.0)).auto_shrink([false, true]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
                    if rows.is_empty() {
                        ui.label(RichText::new("No pages yet").color(p.faint).size(14.0));
                    }
                    for (id, depth, kids) in &rows {
                        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
                        let on = self.ws.current.as_deref() == Some(id.as_str());
                        if on {
                            ui.painter().rect_filled(rect, 6.0, p.active);
                        } else if resp.hovered() {
                            ui.painter().rect_filled(rect, 6.0, p.hover);
                        }
                        // The icon sits in the same column as the icons above; on hover a page with
                        // sub-pages shows its chevron there instead, like Notion.
                        let x0 = rect.left() + 8.0 + *depth as f32 * 16.0;
                        let ibox = Rect::from_min_size(pos2(x0, rect.center().y - 10.0), vec2(20.0, 20.0));
                        let open = self.ws.pages[id].open;
                        let hover_box = resp.hovered() && ibox.contains(resp.hover_pos().unwrap_or_default());
                        if *kids && resp.hovered() {
                            if hover_box {
                                ui.painter().rect_filled(ibox, 4.0, p.active);
                            }
                            icons::paint(ui.painter(), ibox.center(), if open { Icon::ChevronDown } else { Icon::ChevronRight }, p.muted);
                        } else {
                            let pg = &self.ws.pages[id];
                            icons::page_icon(ui.painter(), ibox.center(), &pg.icon, pg.db.is_some(), 16.0, p.muted);
                        }
                        let acts_w = if resp.hovered() { 56.0 } else { 0.0 };
                        let clip = Rect::from_min_max(pos2(x0 + 28.0, rect.top()), pos2(rect.right() - acts_w - 4.0, rect.bottom()));
                        let font = if on { bold(14.0) } else { FontId::proportional(14.0) };
                        ui.painter_at(clip).text(pos2(clip.left(), rect.center().y), Align2::LEFT_CENTER, self.ws.title_of(id), font, if on { p.text } else { p.muted });
                        let plus = Rect::from_center_size(pos2(rect.right() - 16.0, rect.center().y), vec2(24.0, 24.0));
                        let dots = Rect::from_center_size(pos2(rect.right() - 44.0, rect.center().y), vec2(24.0, 24.0));
                        if resp.hovered() {
                            for (r, ic) in [(plus, Icon::Plus), (dots, Icon::More)] {
                                if r.contains(resp.hover_pos().unwrap_or_default()) {
                                    ui.painter().rect_filled(r, 4.0, p.active);
                                }
                                icons::paint(ui.painter(), r.center(), ic, p.muted);
                            }
                        }
                        if resp.clicked() {
                            let at = resp.interact_pointer_pos().unwrap_or_default();
                            act = Some(if *kids && ibox.contains(at) {
                                let pg = self.ws.pages.get_mut(id).unwrap();
                                pg.open = !pg.open;
                                self.mark();
                                continue;
                            } else if plus.contains(at) {
                                Act::NewPage(Some(id.clone()))
                            } else if dots.contains(at) {
                                Act::PageMenu(id.clone(), dots.left_bottom())
                            } else {
                                Act::OpenPage(id.clone())
                            });
                        }
                        if resp.secondary_clicked() {
                            act = Some(Act::PageMenu(id.clone(), resp.interact_pointer_pos().unwrap_or(rect.left_bottom())));
                        }
                    }
                });
                if let Some(a) = act {
                    self.apply(a);
                }
                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
                    self.update_row(ui, p);
                    let t = self.ws.settings.theme.clone().unwrap_or_else(|| "system".into());
                    let label = format!("Theme: {}{}", t[..1].to_uppercase(), &t[1..]);
                    if row_button(ui, p, Icon::Theme, &label, "").clicked() {
                        let next = match t.as_str() {
                            "system" => "light",
                            "light" => "dark",
                            _ => "system",
                        };
                        self.ws.settings.theme = Some(next.into());
                        self.mark();
                    }
                    if row_button(ui, p, Icon::Import, "Import from Notion", "").on_hover_text("Choose the .zip from Notion's export (Markdown & CSV)").clicked() {
                        self.apply(Act::ImportNotion);
                    }
                    if row_button(ui, p, Icon::Trash, "Trash", "").clicked() {
                        self.modal = Some(Modal::Trash { confirm: None });
                    }
                });
            });
    }

    // ---- updates -------------------------------------------------------------------------------

    /// Bottom of the sidebar: the version, update status, and the button to install an update.
    fn update_row(&mut self, ui: &mut Ui, p: &Pal) {
        let ver = update::current_version();
        match self.updater.status() {
            update::Status::Ready { version, .. } => {
                // The one accent in the sidebar: an update that's ready to install.
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
                ui.painter().rect_filled(rect, 6.0, if resp.hovered() { p.accent } else { p.accent.gamma_multiply(0.9) });
                icons::paint(ui.painter(), pos2(rect.left() + 18.0, rect.center().y), Icon::ArrowUp, Color32::WHITE);
                ui.painter().text(pos2(rect.left() + 36.0, rect.center().y), Align2::LEFT_CENTER, format!("Restart to update to {version}"), FontId::proportional(14.0), Color32::WHITE);
                if resp.on_hover_text("Saves your work, installs the update and reopens Nation").clicked() {
                    self.install_update();
                }
            }
            update::Status::Available { version, page } => {
                if row_button(ui, p, Icon::ArrowUp, &format!("Nation {version} available"), "Download").clicked() {
                    super::view::open_url_pub(&page);
                }
            }
            status => {
                let right = match &status {
                    update::Status::Checking => "Checking".to_string(),
                    update::Status::Downloading { version } => format!("Downloading {version}"),
                    update::Status::UpToDate => "Up to date".to_string(),
                    update::Status::Failed(_) => "Couldn't check".to_string(),
                    _ => String::new(),
                };
                let r = row_button(ui, p, Icon::Info, &format!("Nation {ver}"), &right);
                let r = match &status {
                    update::Status::Failed(e) => r.on_hover_text(format!("Update check failed: {e}\nClick to try again")),
                    _ => r.on_hover_text("Check for updates"),
                };
                if r.clicked() && !matches!(status, update::Status::Checking | update::Status::Downloading { .. }) {
                    self.updater.check_now(ui.ctx());
                }
            }
        }
    }

    pub(super) fn install_update(&mut self) {
        self.save_now();
        if self.updater.install() {
            self.ctx.send_viewport_cmd(ViewportCommand::Close);
        } else {
            self.toast("Couldn't start the installer");
        }
    }

    // ---- top bar -------------------------------------------------------------------------------

    fn topbar(&mut self, ui: &mut Ui, p: &Pal) {
        egui::Panel::top("top").exact_size(44.0).frame(Frame::new().fill(p.bg).inner_margin(Margin::symmetric(12, 8))).show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if self.ws.settings.noside && icon_button(ui, p, Icon::ChevronRight, "Open sidebar  Ctrl+\\").clicked() {
                    self.ws.settings.noside = false;
                    self.mark();
                }
                let Some(cur) = self.cur() else { return };
                let path = self.ws.path_of(&cur);
                let mut open = None;
                for (k, id) in path.iter().enumerate() {
                    if k > 0 {
                        ui.label(RichText::new("/").size(14.0).color(p.faint));
                    }
                    // Breadcrumb: icon and title on one 28px surface.
                    let title = self.ws.title_of(id);
                    let g = ui.painter().layout_no_wrap(title.clone(), FontId::proportional(14.0), p.text);
                    let w = (g.size().x + 36.0).min(240.0);
                    let (r, resp) = ui.allocate_exact_size(vec2(w, 28.0), Sense::click());
                    if resp.hovered() {
                        ui.painter().rect_filled(r, 6.0, p.hover);
                    }
                    let pg = &self.ws.pages[id];
                    icons::page_icon(ui.painter(), pos2(r.left() + 14.0, r.center().y), &pg.icon, pg.db.is_some(), 16.0, p.muted);
                    ui.painter_at(r.shrink2(vec2(4.0, 0.0))).galley(pos2(r.left() + 28.0, r.center().y - g.size().y / 2.0), g, p.text);
                    if resp.clicked() {
                        open = Some(id.clone());
                    }
                }
                if let Some(id) = open {
                    self.open_page(&id);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let r = icon_button(ui, p, Icon::More, "Page options");
                    if r.clicked() {
                        let pg = &self.ws.pages[&cur];
                        let words: usize = pg.blocks.iter().map(|b| b.text.split_whitespace().count()).sum();
                        let mut items = vec![
                            MItem::new("M↓", "Copy as Markdown", Act::CopyMd),
                            MItem::new("↔", "Full width", Act::ToggleWide).on(pg.wide),
                            MItem::new("⧉", "Duplicate page", Act::DupPage(cur.clone())),
                            MItem::new("→", "Move to", Act::MovePick(cur.clone())),
                            MItem::new("🗑", "Move to Trash", Act::Trash(cur.clone())).danger(),
                        ];
                        items.push(MItem::header(&format!("{words} words")));
                        self.open_menu(pos2(r.rect.right() - 240.0, r.rect.bottom() + 4.0), items);
                    }
                    // Signature: a quiet dot while changes are being written to disk.
                    let (dr, dresp) = ui.allocate_exact_size(vec2(16.0, 28.0), Sense::hover());
                    if self.dirty.is_some() {
                        ui.painter().circle_filled(dr.center(), 3.0, p.faint);
                        dresp.on_hover_text("Saving to this computer");
                    }
                    if self.ws.settings.noside {
                        if let update::Status::Ready { version, .. } = self.updater.status() {
                            let b = egui::Button::new(RichText::new(format!("Update to {version}")).color(Color32::WHITE).size(13.0)).fill(p.accent).corner_radius(6.0);
                            if ui.add(b).on_hover_text("Saves your work, installs the update and reopens Nation").clicked() {
                                self.install_update();
                            }
                        }
                    }
                });
            });
        });
    }

    // ---- page ----------------------------------------------------------------------------------

    fn page_view(&mut self, ui: &mut Ui, p: &Pal) {
        let Some(cur) = self.cur() else {
            ui.centered_and_justified(|ui| ui.label(RichText::new("No page open — press Ctrl+N to create one").color(p.faint)));
            return;
        };
        let is_db = self.ws.is_db(&cur);
        let wide = self.ws.pages[&cur].wide || is_db;
        ScrollArea::vertical().id_salt(&cur).auto_shrink([false, false]).show(ui, |ui| {
            self.cover_ui(ui, p, &cur);
            let w = ui.available_width();
            let col = if wide { (w - 160.0).max(300.0) } else { 720.0_f32.min(w - 64.0).max(260.0) };
            let pad = ((w - col) / 2.0).max(8.0);
            ui.horizontal_top(|ui| {
                ui.add_space(pad);
                ui.vertical(|ui| {
                    ui.set_width(col);
                    ui.add_space(if self.ws.pages[&cur].cover.is_some() { 12.0 } else { 40.0 });
                    ui.horizontal_top(|ui| {
                        ui.add_space(24.0);
                        ui.vertical(|ui| self.header(ui, p, &cur));
                    });
                    ui.add_space(10.0);
                    if is_db {
                        self.db_view(ui, p, &cur, false, None);
                    } else {
                        self.blocks_ui(ui, p, &cur);
                    }
                });
            });
        });
    }

    pub(super) fn apply_pending(&mut self, ctx: &egui::Context, target: &str, id: Id, text: &str) -> bool {
        let Some(pd) = &self.pending else { return false };
        if pd.target != target {
            return false;
        }
        let n = char_len(text);
        let mut st = TextEditState::load(ctx, id).unwrap_or_default();
        st.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(pd.b.min(n)), CCursor::new(pd.a.min(n)))));
        st.store(ctx, id);
        ctx.memory_mut(|m| m.request_focus(id));
        self.pending = None;
        true
    }

    fn header(&mut self, ui: &mut Ui, p: &Pal, cur: &str) {
        let icon = self.ws.pages[cur].icon.clone();
        ui.spacing_mut().item_spacing.y = 4.0;
        let has_cover = self.ws.pages[cur].cover.is_some();
        let mut add_cover = false;
        let r = ui
            .horizontal(|ui| {
                let r = if icon.is_empty() {
                    quiet_action(ui, p, Icon::Bulb, "Add icon")
                } else {
                    ui.add(egui::Label::new(RichText::new(&icon).size(56.0)).sense(Sense::click())).on_hover_text("Change icon")
                };
                if !has_cover {
                    ui.add_space(4.0);
                    add_cover = quiet_action(ui, p, Icon::Image, "Add cover").clicked();
                }
                r
            })
            .inner;
        if r.clicked() {
            self.apply(Act::Emoji(EmojiTarget::Page(cur.into()), r.rect.left_bottom() + vec2(0.0, 4.0)));
        }
        if add_cover {
            if let Some(name) = self.pick_image() {
                self.ws.pages.get_mut(cur).unwrap().cover = Some(name);
                self.touch();
            }
        }
        let mut title = std::mem::take(&mut self.ws.pages.get_mut(cur).unwrap().title);
        let id = title_id();
        self.apply_pending(ui.ctx(), TITLE, id, &title);
        let out = TextEdit::multiline(&mut title)
            .id(id)
            .font(bold(40.0))
            .text_color(p.text)
            .frame(Frame::NONE)
            .margin(Margin::symmetric(0, 4))
            .hint_text(RichText::new("Untitled").font(bold(40.0)).color(p.faint))
            .desired_width(f32::INFINITY)
            .desired_rows(1)
            .return_key(None)
            .show(ui);
        if out.response.response.changed() {
            title = title.replace(['\n', '\r'], " ");
            self.ws.pages.get_mut(cur).unwrap().title = title;
            self.touch();
        } else {
            self.ws.pages.get_mut(cur).unwrap().title = title;
        }
        if let Some(dbid) = self.ws.row_db(cur) {
            ui.add_space(6.0);
            self.row_props_ui(ui, p, &dbid, cur);
        }
    }

    fn blocks_ui(&mut self, ui: &mut Ui, p: &Pal, cur: &str) {
        let ctx = ui.ctx().clone();
        let mut blocks = std::mem::take(&mut self.ws.pages.get_mut(cur).unwrap().blocks);
        if blocks.is_empty() {
            blocks.push(Block::new(Kind::P, ""));
        }
        let nums = model::numbering(&blocks);
        let only = blocks.len() == 1 && blocks[0].kind == Kind::P && blocks[0].text.is_empty();
        let pointer = ctx.pointer_hover_pos();
        let focused_id = ctx.memory(|m| m.focused());
        ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
        let hidden = model::hidden_blocks(&blocks);

        let mut cx = RowCx { nums, only, focused_id, pointer, acts: vec![], rects: vec![], new_focus: None, changed: false, toolbar: None };
        let mut i = 0;
        while i < blocks.len() {
            if hidden[i] {
                i += 1;
                continue;
            }
            match blocks[i].kind {
                // A group of columns: each Column marker starts a column; ColumnEnd closes the group.
                Kind::Column => {
                    let group_end = (i..blocks.len()).find(|k| blocks[*k].kind == Kind::ColumnEnd).unwrap_or(blocks.len());
                    let mut cols: Vec<(f32, usize, usize)> = vec![];
                    for k in i..group_end {
                        if blocks[k].kind == Kind::Column {
                            if let Some(c) = cols.last_mut() {
                                c.2 = k;
                            }
                            cols.push((blocks[k].ratio.unwrap_or(50.0).max(1.0), k + 1, group_end));
                        }
                    }
                    let total: f32 = cols.iter().map(|c| c.0).sum();
                    let gap = 28.0;
                    let avail = ui.available_width() - gap * cols.len().saturating_sub(1) as f32;
                    // Each column gets a fixed-width area so wide content can't push the others.
                    let top = ui.cursor().min;
                    let mut x = top.x;
                    let mut bottom = top.y;
                    {
                        for (ratio, a, z) in &cols {
                            let cw = (avail * ratio / total).max(140.0);
                            let area = Rect::from_min_size(pos2(x, top.y), vec2(cw, 1.0e6));
                            x += cw + gap;
                            let r = ui.scope_builder(egui::UiBuilder::new().max_rect(area).layout(Layout::top_down(Align::Min)), |ui| {
                                ui.set_width(cw);
                                ui.set_max_width(cw);
                                ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
                                let mut k = *a;
                                while k < *z {
                                    if hidden[k] {
                                        k += 1;
                                    } else if blocks[k].kind == Kind::Button {
                                        let run = (k..*z).take_while(|j| blocks[*j].kind == Kind::Button).count();
                                        self.button_row(ui, p, &blocks[k..k + run], &mut cx);
                                        k += run;
                                    } else {
                                        self.block_row(ui, p, &mut blocks[k], k, &mut cx);
                                        k += 1;
                                    }
                                }
                            });
                            bottom = bottom.max(r.response.rect.bottom());
                        }
                    }
                    // Continue below the tallest column.
                    ui.allocate_rect(Rect::from_min_max(top, pos2(top.x + avail, bottom.max(top.y + 1.0))), Sense::hover());
                    i = group_end + 1;
                }
                Kind::ColumnEnd => i += 1,
                Kind::Button => {
                    let run = (i..blocks.len()).take_while(|j| blocks[*j].kind == Kind::Button).count();
                    self.button_row(ui, p, &blocks[i..i + run], &mut cx);
                    i += run;
                }
                _ => {
                    self.block_row(ui, p, &mut blocks[i], i, &mut cx);
                    i += 1;
                }
            }
        }
        let RowCx { acts, rects, new_focus, mut changed, toolbar, .. } = cx;

        // Dragging a block: show where it would land, and move it on release.
        if let Some((did, _)) = self.drag.clone() {
            if let Some(pp) = ctx.pointer_interact_pos() {
                if !rects.is_empty() {
                    let to = rects.iter().position(|(_, r)| pp.y < r.center().y).unwrap_or(rects.len());
                    let y = if to < rects.len() { rects[to].1.top() - 1.0 } else { rects.last().unwrap().1.bottom() + 1.0 };
                    let x = ui.min_rect().x_range();
                    ctx.layer_painter(egui::LayerId::new(Order::Foreground, Id::unique("dropline")))
                        .hline(x, y, Stroke::new(3.0, p.accent.gamma_multiply(0.6)));
                    let to_block = rects.get(to).and_then(|(id, _)| blocks.iter().position(|b| b.id == *id)).unwrap_or(blocks.len());
                    self.drag = Some((did.clone(), Some(to_block)));
                }
            }
            if ctx.input(|i| !i.pointer.any_down()) {
                if let Some((_, Some(mut to))) = self.drag.take() {
                    if let Some(from) = blocks.iter().position(|b| b.id == did) {
                        if to > from {
                            to -= 1;
                        }
                        if to != from {
                            let b = blocks.remove(from);
                            blocks.insert(to.min(blocks.len()), b);
                            changed = true;
                        }
                    }
                }
                self.drag = None;
            }
        }

        // Clicking the empty space under the blocks continues writing at the end.
        let (_, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 200.0), Sense::click());
        if resp.clicked() {
            match blocks.last() {
                Some(l) if l.kind == Kind::P && l.text.is_empty() => self.focus_block(&l.id.clone(), 0),
                _ => {
                    let nb = Block::new(Kind::P, "");
                    self.focus_block(&nb.id.clone(), 0);
                    blocks.push(nb);
                    changed = true;
                }
            }
        }

        self.ws.pages.get_mut(cur).unwrap().blocks = blocks;
        self.rects = rects;
        self.focus = new_focus;
        // Text focus is dropped as soon as the mouse goes down, so keep the toolbar for the frame in
        // which it is being pressed.
        let pressing_toolbar = self.toolbar_rect.is_some_and(|r| {
            ctx.input(|i| i.pointer.any_down() || i.pointer.any_pressed()) && pointer.is_some_and(|pp| r.contains(pp))
        });
        self.toolbar = toolbar.or_else(|| if pressing_toolbar { self.toolbar.take() } else { None });
        if changed {
            self.touch();
        }
        for a in acts {
            self.apply(a);
        }
    }

    /// One block: drag handle plus its content. Column markers draw nothing.
    fn block_row(&mut self, ui: &mut Ui, p: &Pal, b: &mut Block, i: usize, cx: &mut RowCx) {
        if matches!(b.kind, Kind::Column | Kind::ColumnEnd) {
            return;
        }
        let gap = match b.kind {
            Kind::H1 => 20.0,
            Kind::H2 => 12.0,
            Kind::H3 => 8.0,
            Kind::Callout | Kind::Code => 4.0,
            _ => 0.0,
        };
        ui.add_space(gap);
        let base = base_for(b.kind, b.checked, p);
        let hovered = cx.pointer.is_some_and(|pp| self.rects.iter().any(|(id, r)| *id == b.id && r.contains(pp)))
            || self.drag.as_ref().is_some_and(|d| d.0 == b.id);
        let row = ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(b.indent as f32 * 26.0);
            // Drag handle (click for the block menu).
            let lh = base.line + 4.0 + if b.kind == Kind::Code { 12.0 } else { 0.0 };
            let (hr, hresp) = ui.allocate_exact_size(vec2(24.0, lh), Sense::click_and_drag());
            if hovered || hresp.hovered() {
                let dot = Rect::from_center_size(pos2(hr.center().x, hr.top() + 3.0 + base.line / 2.0), vec2(20.0, 24.0));
                if hresp.hovered() {
                    ui.painter().rect_filled(dot, 4.0, p.hover);
                }
                icons::paint(ui.painter(), dot.center(), Icon::Grip, p.faint);
            }
            if hresp.drag_started() {
                self.drag = Some((b.id.clone(), None));
            }
            if hresp.clicked() {
                cx.acts.push(Act::BlockMenu(b.id.clone(), hr.left_bottom()));
            }
            if hresp.hovered() || hresp.dragged() {
                ui.ctx().set_cursor_icon(if hresp.dragged() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
            }

            match b.kind {
                Kind::Table => self.table_block(ui, p, b, &mut cx.changed),
                Kind::Image => self.image_block(ui, p, b, &mut cx.changed),
                Kind::Database => {
                    let dbid = b.page.clone().unwrap_or_default();
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width());
                        self.db_view(ui, p, &dbid, true, Some(b.id.as_str()));
                    });
                }
                Kind::Divider => {
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
                    ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, p.border));
                }
                Kind::Page => {
                    let pid = b.page.clone().unwrap_or_default();
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
                    if resp.hovered() {
                        ui.painter().rect_filled(r, 4.0, p.hover);
                    }
                    let exists = self.ws.pages.contains_key(&pid);
                    let trashed = exists && self.ws.is_trashed(&pid);
                    let (pi, pdb) = self.ws.pages.get(&pid).map(|x| (x.icon.clone(), x.db.is_some())).unwrap_or_default();
                    icons::page_icon(ui.painter(), pos2(r.left() + 10.0, r.center().y), &pi, pdb, 16.0, p.muted);
                    let label = if trashed { format!("{} (in Trash)", self.ws.title_of(&pid)) } else { self.ws.title_of(&pid) };
                    let g = ui.painter().text(pos2(r.left() + 28.0, r.center().y), Align2::LEFT_CENTER, label, bold(16.0), if exists { p.text } else { p.faint });
                    ui.painter().hline(g.x_range(), g.bottom(), Stroke::new(1.0, p.border));
                    if resp.clicked() && exists {
                        cx.acts.push(Act::OpenPage(pid));
                    }
                }
                _ => {
                    let r = self.text_block(ui, p, &base, b, cx.nums[i], cx.only, cx.focused_id, &mut cx.acts);
                    if let Some((info, did_change, tb)) = r {
                        if let Some(f) = info {
                            cx.new_focus = Some(f);
                        }
                        cx.changed |= did_change;
                        if tb.is_some() {
                            cx.toolbar = tb;
                        }
                    }
                }
            }
        });
        cx.rects.push((b.id.clone(), row.response.rect));
    }

    /// One editable text block. Returns focus info (if focused), whether it changed, and where to
    /// show the formatting toolbar (if text is selected).
    #[allow(clippy::too_many_arguments)]
    fn text_block(
        &mut self,
        ui: &mut Ui,
        p: &Pal,
        base: &Base,
        b: &mut Block,
        num: usize,
        only: bool,
        focused_id: Option<Id>,
        acts: &mut Vec<Act>,
    ) -> Option<(Option<FocusInfo>, bool, Option<(String, Pos2, (usize, usize))>)> {
        let ctx = ui.ctx().clone();
        let id = bid(&b.id);
        self.apply_pending(&ctx, &b.id.clone(), id, &b.text.clone());
        let focused = focused_id == Some(id);
        let kind = b.kind;
        let first_line_mid = 2.0 + base.line / 2.0;

        // Prefix (bullet, number, checkbox).
        match kind {
            Kind::Ul => {
                let (r, _) = ui.allocate_exact_size(vec2(26.0, base.line), Sense::hover());
                let g = ["•", "◦", "▪"][b.indent as usize % 3];
                ui.painter().text(pos2(r.center().x, r.top() + first_line_mid), Align2::CENTER_CENTER, g, FontId::proportional(20.0), p.text);
            }
            Kind::Ol => {
                let (r, _) = ui.allocate_exact_size(vec2(28.0, base.line), Sense::hover());
                ui.painter().text(pos2(r.right() - 5.0, r.top() + first_line_mid), Align2::RIGHT_CENTER, format!("{num}."), FontId::proportional(16.0), p.text);
            }
            Kind::Todo => {
                let (r, resp) = ui.allocate_exact_size(vec2(28.0, base.line), Sense::click());
                let bx = Rect::from_center_size(pos2(r.center().x, r.top() + first_line_mid), vec2(16.0, 16.0));
                if b.checked {
                    ui.painter().rect_filled(bx, 3.0, p.accent);
                    icons::paint(ui.painter(), bx.center(), Icon::Check, Color32::WHITE);
                } else {
                    if resp.hovered() {
                        ui.painter().rect_filled(bx, 3.0, p.hover);
                    }
                    ui.painter().rect_stroke(bx, 3.0, Stroke::new(1.5, p.muted), StrokeKind::Inside);
                }
                if resp.clicked() {
                    b.checked = !b.checked;
                    self.touch();
                }
            }
            Kind::Quote => {
                ui.add_space(16.0);
            }
            Kind::Toggle => {
                let (r, resp) = ui.allocate_exact_size(vec2(26.0, base.line), Sense::click());
                let c = pos2(r.center().x, r.top() + first_line_mid);
                if resp.hovered() {
                    ui.painter().rect_filled(Rect::from_center_size(c, vec2(22.0, 22.0)), 4.0, p.hover);
                }
                icons::paint(ui.painter(), c, if b.open { Icon::ChevronDown } else { Icon::ChevronRight }, p.muted);
                if resp.clicked() {
                    b.open = !b.open;
                    self.touch();
                }
            }
            _ => {}
        }

        let show_markers = focused;
        let base_c = *base;
        let mut layouter = move |ui: &Ui, buf: &dyn egui::TextBuffer, wrap: f32| {
            let mut job = make_job(buf.as_str(), &base_c, show_markers);
            job.wrap.max_width = wrap;
            ui.fonts_mut(|f| f.layout_job(job))
        };
        let placeholder = match kind {
            Kind::P => "Type '/' for commands",
            Kind::H1 => "Heading 1",
            Kind::H2 => "Heading 2",
            Kind::H3 => "Heading 3",
            Kind::Ul | Kind::Ol => "List",
            Kind::Todo => "To-do",
            Kind::Quote => "Empty quote",
            Kind::Callout => "Type something…",
            Kind::Code => "Code",
            _ => "",
        };
        let show_hint = b.text.is_empty() && (focused || only || matches!(kind, Kind::H1 | Kind::H2 | Kind::H3));
        let hint_font = if base.bold { bold(base.size) } else if base.mono { FontId::monospace(base.size) } else { FontId::proportional(base.size) };

        let before = if focused { Some(b.text.clone()) } else { None };
        let mut out = None;
        let mut show = |ui: &mut Ui, text: &mut String| {
            let mut te = TextEdit::multiline(text)
                .id(id)
                .frame(Frame::NONE)
                .margin(Margin::symmetric(0, 2))
                .desired_width(f32::INFINITY)
                .desired_rows(1)
                .lock_focus(true)
                .layouter(&mut layouter);
            if kind != Kind::Code {
                te = te.return_key(Some(KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter)));
            }
            if show_hint {
                te = te.hint_text(RichText::new(placeholder).font(hint_font.clone()).color(p.faint));
            }
            out = Some(te.show(ui));
        };
        let mut icon_click = None;
        match kind {
            Kind::Code => {
                Frame::new().fill(p.code_bg).corner_radius(6.0).inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| show(ui, &mut b.text));
            }
            Kind::Callout => {
                Frame::new().fill(p.callout).corner_radius(6.0).inner_margin(Margin::symmetric(10, 10)).show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        let icon = b.icon.clone().unwrap_or_else(|| "💡".into());
                        let r = ui.add(egui::Label::new(RichText::new(icon).size(19.0)).sense(Sense::click()));
                        if r.clicked() {
                            icon_click = Some(r.rect.left_bottom());
                        }
                        ui.add_space(8.0);
                        show(ui, &mut b.text)
                    });
                });
            }
            _ => show(ui, &mut b.text),
        }
        if let Some(pos) = icon_click {
            acts.push(Act::Emoji(EmojiTarget::Callout(b.id.clone()), pos));
        }
        let out = out?;
        let resp = &out.response.response;
        if kind == Kind::Quote {
            let r = resp.rect;
            ui.painter().vline(r.left() - 12.0, r.y_range(), Stroke::new(3.0, p.text));
        }
        if self.pending.is_none() && resp.gained_focus() {
            resp.scroll_to_me(None);
        }

        let cursor = out.cursor_range.map(|r| r.primary.index.0);
        let mut changed = false;
        if resp.changed() {
            changed = true;
            if let (Some(before), true) = (&before, kind != Kind::Code) {
                if let Some(at) = typed_slash(before, &b.text) {
                    let c = cursor.unwrap_or(at + 1);
                    let pos = out.galley_pos + out.galley.pos_from_cursor(CCursor::new(c)).left_bottom().to_vec2() + vec2(0.0, 4.0);
                    self.close_popups();
                    self.slash = Some(Slash { block: b.id.clone(), at, sel: 0, pos });
                    self.popup_born = self.frame;
                } else if let Some((nk, strip, checked)) = shortcut(before, &b.text) {
                    if nk != kind || nk == Kind::Divider {
                        let cut = char_to_byte(&b.text, strip);
                        b.text.replace_range(..cut, "");
                        b.kind = nk;
                        if nk == Kind::Todo {
                            b.checked = checked;
                        }
                        if nk == Kind::Divider {
                            b.text.clear();
                            acts.push(Act::EnsureNextText(b.id.clone()));
                        } else {
                            let c = cursor.unwrap_or(strip).saturating_sub(strip);
                            self.pending = Some(Pending { target: b.id.clone(), a: c, b: c });
                        }
                    }
                }
            }
        }
        // Links open with Ctrl+click, or a plain click on a line that wasn't being edited.
        if resp.clicked() && (ui.input(|i| i.modifiers.command) || !focused) {
            if let Some(c) = cursor {
                let byte = char_to_byte(&b.text, c);
                if let Some(sp) = model::parse_inline(&b.text).iter().find(|s| s.url.is_some() && s.start <= byte && byte < s.end) {
                    let url = sp.url.clone().unwrap();
                    match url.strip_prefix("nation:") {
                        Some(id) => acts.push(Act::OpenPage(id.to_string())),
                        None => open_url(&url),
                    }
                }
            }
        }
        let has_focus = resp.has_focus();
        let info = has_focus.then(|| FocusInfo { block: b.id.clone(), galley: out.galley.clone() });
        let tb = match out.cursor_range {
            Some(r) if focused && kind != Kind::Code && !r.is_empty() => {
                let [lo, hi] = r.sorted_cursors();
                let at = out.galley_pos + out.galley.pos_from_cursor(lo).left_top().to_vec2();
                Some((b.id.clone(), at - vec2(0.0, 40.0), (lo.index.0, hi.index.0)))
            }
            _ => None,
        };
        Some((info, changed, tb))
    }

    // ---- popups --------------------------------------------------------------------------------

    fn popups(&mut self, ctx: &egui::Context, p: &Pal) {
        let mut rect: Option<Rect> = None;
        let mut add = |r: Rect| rect = Some(rect.map_or(r, |x| x.union(r)));

        // Slash menu
        if self.slash.is_some() && self.slash_query().is_none() {
            self.slash = None;
        }
        if let Some(sl) = &self.slash {
            let items = self.slash_items();
            let sel = sl.sel.min(items.len().saturating_sub(1));
            let mut pick = None;
            let (_, r) = popup_area(ctx, "slash", sl.pos, p, 280.0, |ui| {
                ui.label(RichText::new("  Basic blocks").size(12.0).color(p.faint));
                ui.add_space(4.0);
                if items.is_empty() {
                    ui.label(RichText::new("  No results").color(p.faint));
                }
                ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                    for (k, kind) in items.iter().enumerate() {
                        let t = &TYPES[*kind];
                        let r = menu_row(ui, p, t.glyph, t.name, Some(t.desc), k == sel, false, false);
                        if k == sel {
                            r.scroll_to_me(None);
                        }
                        if r.clicked() {
                            pick = Some(*kind);
                        }
                    }
                });
            });
            add(r);
            if let Some(k) = pick {
                self.apply_slash(k);
            }
        }

        // Generic menu
        if let Some(m) = &self.menu {
            let mut pick = None;
            let (_, r) = popup_area(ctx, "menu", m.pos, p, 240.0, |ui| {
                for (k, it) in m.items.iter().enumerate() {
                    match &it.act {
                        Some(_) => {
                            if menu_row(ui, p, &it.glyph, &it.label, None, false, it.danger, it.on).clicked() {
                                pick = Some(k);
                            }
                        }
                        None if it.label.is_empty() => {
                            ui.add_space(4.0);
                            ui.separator();
                            ui.add_space(4.0);
                        }
                        None => {
                            ui.add_space(4.0);
                            ui.label(RichText::new(format!("  {}", it.label)).size(12.0).color(p.faint));
                            ui.add_space(4.0);
                        }
                    }
                }
            });
            add(r);
            if let Some(k) = pick {
                let act = self.menu.take().unwrap().items.swap_remove(k).act.unwrap();
                self.apply(act);
            }
        }

        // Emoji picker
        if let Some((pos, target)) = self.emoji.clone() {
            let mut pick: Option<String> = None;
            let (_, r) = popup_area(ctx, "emoji", pos, p, 8.0 * 36.0, |ui| {
                ui.label(RichText::new("  Pick an icon").size(12.0).color(p.faint));
                ui.add_space(4.0);
                for row in EMOJIS.chunks(8) {
                    ui.horizontal(|ui| {
                        for e in row {
                            let (r, resp) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::click());
                            if resp.hovered() {
                                ui.painter().rect_filled(r, 5.0, p.hover);
                            }
                            ui.painter().text(r.center(), Align2::CENTER_CENTER, *e, FontId::proportional(21.0), p.text);
                            if resp.clicked() {
                                pick = Some(e.to_string());
                            }
                        }
                    });
                }
                ui.add_space(4.0);
                if menu_row(ui, p, "✕", "Remove icon", None, false, false, false).clicked() {
                    pick = Some(String::new());
                }
            });
            add(r);
            if let Some(e) = pick {
                match target {
                    EmojiTarget::Page(id) => {
                        if let Some(pg) = self.ws.pages.get_mut(&id) {
                            pg.icon = e;
                        }
                    }
                    EmojiTarget::Callout(id) => {
                        if let Some(i) = self.bidx(&id) {
                            self.blocks()[i].icon = if e.is_empty() { None } else { Some(e) };
                        }
                    }
                }
                self.emoji = None;
                self.touch();
            }
        }
        if let Some(r) = self.db_popups(ctx, p) {
            add(r);
        }
        self.popup_rect = rect;

        // Formatting toolbar for selected text. Buttons act on press, before the click takes
        // focus (and the selection highlight) away from the text box.
        self.toolbar_rect = None;
        if let Some((block, pos, range)) = self.toolbar.clone() {
            let mut act = None;
            let area = egui::Area::new(Id::unique("fmt")).order(Order::Foreground).fixed_pos(pos).constrain(true).show(ctx, |ui| {
                Frame::popup(ui.style()).fill(p.bg).stroke(Stroke::new(1.0, p.border)).corner_radius(6.0).inner_margin(Margin::same(3)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 1.0;
                        for (label, m, font) in [
                            ("B", "**", bold(14.0)),
                            ("i", "*", FontId::proportional(15.0)),
                            ("S", "~~", FontId::proportional(14.0)),
                            ("<>", "`", FontId::monospace(13.0)),
                            ("🔗", "link", FontId::proportional(13.0)),
                        ] {
                            let (r, resp) = ui.allocate_exact_size(vec2(32.0, 28.0), Sense::click());
                            if resp.hovered() {
                                ui.painter().rect_filled(r, 4.0, p.hover);
                            }
                            if m == "link" {
                                icons::paint(ui.painter(), r.center(), Icon::Link, p.text);
                                if resp.hovered() && ui.input(|i| i.pointer.primary_pressed()) {
                                    act = Some(Act::WrapRange(block.clone(), m, range));
                                }
                                continue;
                            }
                            let g = ui.painter().text(r.center(), Align2::CENTER_CENTER, label, font, p.text);
                            if m == "~~" {
                                ui.painter().hline(g.x_range(), g.center().y, Stroke::new(1.0, p.text));
                            }
                            if resp.hovered() && ui.input(|i| i.pointer.primary_pressed()) {
                                act = Some(Act::WrapRange(block.clone(), m, range));
                            }
                        }
                    });
                });
            });
            self.toolbar_rect = Some(area.response.rect);
            if let Some(a) = act {
                self.toolbar = None;
                self.apply(a);
            }
        }
    }

    // ---- dialogs -------------------------------------------------------------------------------

    fn modal_ui(&mut self, ctx: &egui::Context, p: &Pal) {
        let Some(mut modal) = self.modal.take() else { return };
        let mut keep = true;
        let mut act: Option<Box<dyn FnOnce(&mut App)>> = None;
        let resp = egui::Modal::new(Id::unique("modal")).backdrop_color(Color32::from_black_alpha(110)).show(ctx, |ui| {
            ui.set_width(560.0);
            match &mut modal {
                Modal::Search { q, sel, moving, link, opened } => {
                    // Build the result list.
                    enum Res {
                        Top,
                        Create(String),
                        Page(String, String),
                    }
                    let ql = q.trim().to_lowercase();
                    let banned = moving.as_ref().map(|m| self.ws.descendants(m)).unwrap_or_default();
                    let mut found: Vec<(u8, u64, Res)> = vec![];
                    for pg in self.ws.pages.values() {
                        if self.ws.is_trashed(&pg.id) || banned.contains(&pg.id) {
                            continue;
                        }
                        let t = self.ws.title_of(&pg.id).to_lowercase();
                        let mut score = if ql.is_empty() { 1 } else if t.starts_with(&ql) { 3 } else if t.contains(&ql) { 2 } else { 0 };
                        let mut snip = String::new();
                        if score == 0 && moving.is_none() {
                            for b in &pg.blocks {
                                if let Some(k) = b.text.to_lowercase().find(&ql) {
                                    score = 1;
                                    let start = b.text.floor_char_boundary(k.saturating_sub(30));
                                    snip = format!("…{}", b.text[start..].chars().take(90).collect::<String>());
                                    break;
                                }
                            }
                        }
                        if snip.is_empty() {
                            let path = self.ws.path_of(&pg.id);
                            snip = path[..path.len() - 1].iter().map(|x| self.ws.title_of(x)).collect::<Vec<_>>().join(" / ");
                        }
                        if score > 0 {
                            found.push((score, pg.updated, Res::Page(pg.id.clone(), snip)));
                        }
                    }
                    found.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
                    let mut list: Vec<Res> = vec![];
                    if moving.is_some() {
                        list.push(Res::Top);
                    }
                    list.extend(found.into_iter().take(50).map(|x| x.2));
                    if moving.is_none() && !ql.is_empty() {
                        list.push(Res::Create(q.trim().to_string()));
                    }
                    if take(ctx, Key::ArrowDown, false, false) {
                        *sel = (*sel + 1).min(list.len().saturating_sub(1));
                    }
                    if take(ctx, Key::ArrowUp, false, false) {
                        *sel = sel.saturating_sub(1);
                    }
                    let enter = take(ctx, Key::Enter, false, false);
                    *sel = (*sel).min(list.len().saturating_sub(1));

                    let hint = if moving.is_some() { "Move page to" } else if link.is_some() { "Link to page" } else { "Search" };
                    let te = TextEdit::singleline(q)
                        .hint_text(RichText::new(hint).color(p.faint).size(17.0))
                        .font(FontId::proportional(17.0))
                        .frame(Frame::NONE)
                        .margin(Margin::symmetric(8, 10))
                        .desired_width(f32::INFINITY)
                        .show(ui);
                    if *opened {
                        te.response.response.request_focus();
                        *opened = false;
                    }
                    if te.response.response.changed() {
                        *sel = 0;
                    }
                    ui.separator();
                    let mut chosen = enter.then_some(*sel);
                    ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        if list.is_empty() {
                            ui.label(RichText::new("  No pages found").color(p.faint));
                        }
                        for (k, r) in list.iter().enumerate() {
                            let resp = match r {
                                Res::Top => menu_row(ui, p, "⤒", "Top level (no parent)", None, k == *sel, false, false),
                                Res::Create(t) => menu_row(ui, p, "+", &format!("New page “{t}”"), None, k == *sel, false, false),
                                Res::Page(id, s) => {
                                    let sub = if s.is_empty() { None } else { Some(s.as_str()) };
                                    menu_row(ui, p, &self.ws.icon_of(id), &self.ws.title_of(id), sub, k == *sel, false, false)
                                }
                            };
                            if k == *sel && !te.response.response.changed() {
                                resp.scroll_to_me(None);
                            }
                            if resp.clicked() {
                                chosen = Some(k);
                            }
                        }
                    });
                    if let Some(k) = chosen {
                        if let Some(r) = list.into_iter().nth(k) {
                            keep = false;
                            let moving = moving.clone();
                            act = Some(match r {
                                Res::Top => Box::new(move |a: &mut App| a.move_page(&moving.unwrap(), None)),
                                Res::Create(t) => Box::new(move |a: &mut App| {
                                    let id = a.ws.new_page(None, &t);
                                    a.open_page(&id);
                                    let first = a.ws.pages[&id].blocks[0].id.clone();
                                    a.focus_block(&first, 0);
                                }),
                                Res::Page(id, _) => match (moving, link.clone()) {
                                    (Some(m), _) => Box::new(move |a: &mut App| a.move_page(&m, Some(id))),
                                    (None, Some((block, at))) => Box::new(move |a: &mut App| a.insert_page_link(&block, at, &id)),
                                    (None, None) => Box::new(move |a: &mut App| a.open_page(&id)),
                                },
                            });
                        }
                    }
                }
                Modal::Trash { confirm } => {
                    ui.label(RichText::new("Trash").size(17.0).strong());
                    ui.add_space(8.0);
                    let mut items: Vec<&Page> = self.ws.pages.values().filter(|x| x.trashed.is_some()).collect();
                    items.sort_by(|a, b| b.trashed.cmp(&a.trashed));
                    if items.is_empty() {
                        ui.label(RichText::new("Trash is empty").color(p.faint));
                    }
                    ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                        for pg in items {
                            let id = pg.id.clone();
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(format!("{}  {}", self.ws.icon_of(&id), self.ws.title_of(&id))).size(15.0));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let asking = confirm.as_deref() == Some(id.as_str());
                                    let del = if asking { RichText::new("Click again to delete forever").color(p.danger) } else { RichText::new("Delete forever") };
                                    if ui.button(del).clicked() {
                                        if asking {
                                            let i2 = id.clone();
                                            act = Some(Box::new(move |a: &mut App| a.delete_forever(&i2)));
                                            *confirm = None;
                                        } else {
                                            *confirm = Some(id.clone());
                                        }
                                    }
                                    if ui.button("Restore").clicked() {
                                        let i2 = id.clone();
                                        act = Some(Box::new(move |a: &mut App| a.restore_page(&i2)));
                                    }
                                });
                            });
                            ui.add_space(4.0);
                        }
                    });
                }
            }
        });
        if resp.should_close() {
            keep = false;
        }
        if keep {
            self.modal = Some(modal);
        }
        if let Some(f) = act {
            f(self);
        }
    }
}
