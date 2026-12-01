//! Rendering for the richer block types (simple tables, images), page covers, and dropping image
//! files onto the window.

use super::*;
use crate::images::{self, Img};
use egui::RichText;

enum TableAct {
    InsertRow(usize),
    InsertCol(usize),
    DeleteRow(usize),
    DeleteCol(usize),
}

impl App {
    /// Ask for an image file and copy it into the assets folder.
    pub(super) fn pick_image(&mut self) -> Option<String> {
        let path = rfd::FileDialog::new().add_filter("Images", &images::EXTENSIONS).pick_file()?;
        match images::import_file(&path) {
            Ok(name) => Some(name),
            Err(e) => {
                self.toast(&format!("Couldn't add image: {e}"));
                None
            }
        }
    }

    /// Image files dropped on the window become image blocks after the focused block.
    pub(super) fn drop_files(&mut self, paths: Vec<std::path::PathBuf>) {
        let Some(cur) = self.cur() else { return };
        if self.ws.is_db(&cur) {
            return self.toast("Open a page to add images to it");
        }
        let mut at = self.focus.as_ref().and_then(|f| self.ws.pages[&cur].blocks.iter().position(|b| b.id == f.block)).map(|i| i + 1).unwrap_or(self.ws.pages[&cur].blocks.len());
        let mut added = 0;
        for p in paths.iter().filter(|p| images::is_image(p)) {
            if let Ok(name) = images::import_file(p) {
                let mut b = Block::new(Kind::Image, "");
                b.src = Some(name);
                self.blocks().insert(at, b);
                at += 1;
                added += 1;
            }
        }
        if added > 0 {
            self.touch();
        } else {
            self.toast("Only image files can be dropped here");
        }
    }

    pub(super) fn image_block(&mut self, ui: &mut Ui, p: &Pal, b: &mut Block, changed: &mut bool) {
        let ctx = ui.ctx().clone();
        let w = ui.available_width();
        let Some(src) = b.src.clone() else {
            let (r, resp) = ui.allocate_exact_size(vec2(w, 44.0), Sense::click());
            ui.painter().rect_filled(r, 6.0, if resp.hovered() { p.active } else { p.callout });
            super::icons::paint(ui.painter(), pos2(r.left() + 20.0, r.center().y), super::icons::Icon::Image, p.muted);
            ui.painter().text(pos2(r.left() + 36.0, r.center().y), Align2::LEFT_CENTER, "Add an image", FontId::proportional(14.0), p.muted);
            if resp.clicked() {
                if let Some(name) = self.pick_image() {
                    b.src = Some(name);
                    *changed = true;
                }
            }
            return;
        };
        let ppp = ctx.pixels_per_point();
        match self.images.get(&ctx, &src) {
            Img::Ready(tex) => {
                let natural = tex.size_vec2() / ppp;
                let scale = (w / natural.x).min(1.0);
                let (r, _) = ui.allocate_exact_size(natural * scale, Sense::hover());
                ui.painter().image(tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            Img::Loading => {
                let (r, _) = ui.allocate_exact_size(vec2(w, 160.0), Sense::hover());
                ui.painter().rect_filled(r, 6.0, p.callout);
                ui.painter().text(r.center(), Align2::CENTER_CENTER, "Loading image…", FontId::proportional(13.0), p.faint);
            }
            Img::Failed(e) => {
                ui.label(RichText::new(format!("⚠ Couldn't load image ({src}): {e}")).color(p.faint).size(13.0));
            }
        }
    }

    pub(super) fn table_block(&mut self, ui: &mut Ui, p: &Pal, b: &mut Block, changed: &mut bool) {
        if b.rows.is_empty() {
            b.rows = vec![vec![String::new(); 3]; 3];
        }
        let ncols = b.rows.iter().map(|r| r.len()).max().unwrap_or(1).max(1);
        for r in &mut b.rows {
            r.resize(ncols, String::new());
        }
        let w = ui.available_width();
        let cw = ((w - 4.0) / ncols as f32).max(90.0);
        let mut act: Option<TableAct> = None;
        let id = b.id.clone();
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            for (ri, row) in b.rows.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    for (ci, cell) in row.iter_mut().enumerate() {
                        let (r, _) = ui.allocate_exact_size(vec2(cw, 34.0), Sense::hover());
                        if ri == 0 {
                            ui.painter().rect_filled(r, 0.0, p.callout);
                        }
                        ui.painter().rect_stroke(r, 0.0, Stroke::new(1.0, p.border), StrokeKind::Inside);
                        let te = TextEdit::singleline(cell)
                            .id(Id::unique(("tbl", &id, ri, ci)))
                            .frame(Frame::NONE)
                            .margin(Margin::symmetric(8, 8))
                            .font(if ri == 0 { bold(14.0) } else { FontId::proportional(14.0) })
                            .text_color(p.text);
                        let resp = ui.put(r.shrink(1.0), te);
                        if resp.changed() {
                            *changed = true;
                        }
                        resp.context_menu(|ui| {
                            if ui.button("Insert row above").clicked() {
                                act = Some(TableAct::InsertRow(ri));
                                ui.close();
                            }
                            if ui.button("Insert row below").clicked() {
                                act = Some(TableAct::InsertRow(ri + 1));
                                ui.close();
                            }
                            if ui.button("Insert column left").clicked() {
                                act = Some(TableAct::InsertCol(ci));
                                ui.close();
                            }
                            if ui.button("Insert column right").clicked() {
                                act = Some(TableAct::InsertCol(ci + 1));
                                ui.close();
                            }
                            ui.separator();
                            if ui.button("Delete row").clicked() {
                                act = Some(TableAct::DeleteRow(ri));
                                ui.close();
                            }
                            if ui.button("Delete column").clicked() {
                                act = Some(TableAct::DeleteCol(ci));
                                ui.close();
                            }
                        });
                    }
                });
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                if ui.add(egui::Label::new(RichText::new("+ Row").size(12.5).color(p.faint)).sense(Sense::click())).clicked() {
                    act = Some(TableAct::InsertRow(usize::MAX));
                }
                if ui.add(egui::Label::new(RichText::new("+ Column").size(12.5).color(p.faint)).sense(Sense::click())).clicked() {
                    act = Some(TableAct::InsertCol(usize::MAX));
                }
                ui.label(RichText::new("Right-click a cell for more").size(12.0).color(p.faint));
            });
        });
        if let Some(a) = act {
            match a {
                TableAct::InsertRow(i) => {
                    let i = i.min(b.rows.len());
                    b.rows.insert(i, vec![String::new(); ncols]);
                }
                TableAct::InsertCol(i) => {
                    for r in &mut b.rows {
                        let i = i.min(r.len());
                        r.insert(i, String::new());
                    }
                }
                TableAct::DeleteRow(i) if b.rows.len() > 1 => {
                    b.rows.remove(i);
                }
                TableAct::DeleteCol(i) if ncols > 1 => {
                    for r in &mut b.rows {
                        r.remove(i);
                    }
                }
                _ => {}
            }
            *changed = true;
        }
    }

    /// A row of button blocks. A button opens a page, or adds a row to a database and opens it.
    pub(super) fn button_row(&mut self, ui: &mut Ui, p: &Pal, buttons: &[Block], cx: &mut super::view::RowCx) {
        let _ = cx;
        Frame::new().inner_margin(Margin { left: 24, right: 0, top: 4, bottom: 4 }).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            for b in buttons {
                // A quiet 28px button: icon, then the label.
                let g = ui.painter().layout_no_wrap(b.text.clone(), FontId::proportional(14.0), p.text);
                let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 40.0, 28.0), Sense::click());
                ui.painter().rect(r, 6.0, if resp.hovered() { p.hover } else { p.bg }, Stroke::new(1.0, p.border), StrokeKind::Inside);
                super::icons::paint(ui.painter(), pos2(r.left() + 16.0, r.center().y), if b.new_row { super::icons::Icon::Plus } else { super::icons::Icon::ArrowUpRight }, p.muted);
                ui.painter().galley(pos2(r.left() + 30.0, r.center().y - g.size().y / 2.0), g, p.text);
                let target = b.page.clone().unwrap_or_default();
                if resp.clicked() && self.ws.pages.contains_key(&target) {
                    if b.new_row && self.ws.is_db(&target) {
                        let id = self.ws.new_row(&target, "");
                        self.open_page(&id);
                        self.pending = Some(Pending { target: TITLE.into(), a: 0, b: 0 });
                        self.mark();
                    } else {
                        self.open_page(&target);
                    }
                }
                let id = b.id.clone();
                resp.context_menu(|ui| {
                    if ui.button("Delete button").clicked() {
                        self.blocks().retain(|x| x.id != id);
                        self.touch();
                        ui.close();
                    }
                });
            }
        });
        });
    }

    /// The banner at the top of a page with a cover image.
    pub(super) fn cover_ui(&mut self, ui: &mut Ui, p: &Pal, cur: &str) {
        let Some(src) = self.ws.pages[cur].cover.clone() else { return };
        let ctx = ui.ctx().clone();
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 220.0), Sense::hover());
        match self.images.get(&ctx, &src) {
            Img::Ready(tex) => {
                // Crop to fill the banner, keeping the middle of the image.
                let ts = tex.size_vec2();
                let (ta, ra) = (ts.x / ts.y, r.width() / r.height());
                let uv = if ta > ra {
                    let u = ra / ta;
                    Rect::from_min_max(pos2((1.0 - u) / 2.0, 0.0), pos2((1.0 + u) / 2.0, 1.0))
                } else {
                    let v = ta / ra;
                    Rect::from_min_max(pos2(0.0, (1.0 - v) / 2.0), pos2(1.0, (1.0 + v) / 2.0))
                };
                ui.painter().image(tex.id(), r, uv, Color32::WHITE);
            }
            _ => {
                ui.painter().rect_filled(r, 0.0, p.callout);
            }
        }
        if resp.hovered() {
            let mut x = r.right() - 16.0;
            for (label, which) in [("Remove", 0), ("Change cover", 1)] {
                let g = ui.painter().layout_no_wrap(label.to_string(), FontId::proportional(13.0), p.text);
                let br = Rect::from_min_size(pos2(x - g.size().x - 16.0, r.bottom() - 40.0), vec2(g.size().x + 16.0, 28.0));
                let b = ui.interact(br, Id::unique(("cover-btn", which)), Sense::click());
                ui.painter().rect_filled(br, 5.0, if b.hovered() { p.side } else { p.bg });
                ui.painter().galley(pos2(br.left() + 8.0, br.center().y - g.size().y / 2.0), g, p.text);
                if b.clicked() {
                    if which == 0 {
                        self.ws.pages.get_mut(cur).unwrap().cover = None;
                        self.touch();
                    } else if let Some(name) = self.pick_image() {
                        self.ws.pages.get_mut(cur).unwrap().cover = Some(name);
                        self.touch();
                    }
                }
                x = br.left() - 8.0;
            }
        }
    }
}
