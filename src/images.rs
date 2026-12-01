//! Image loading for image blocks and page covers.
//!
//! Images are decoded on a background thread, shrunk to at most `MAX_SIDE` pixels, and uploaded
//! to the GPU only while they're being drawn. Textures that haven't been drawn for a while are
//! dropped, so a page full of large photos doesn't keep its decoded pixels in memory.

use eframe::egui;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const MAX_SIDE: u32 = 1600;
const FORGET_AFTER_SECS: f64 = 20.0;
pub const EXTENSIONS: [&str; 7] = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "ico"];

pub enum Img<'a> {
    Ready(&'a egui::TextureHandle),
    Loading,
    Failed(String),
}

enum Slot {
    Loading,
    Ready(egui::TextureHandle),
    Failed(String),
}

#[derive(Default)]
pub struct Images {
    slots: HashMap<String, (Slot, f64)>,
    done: Arc<Mutex<Vec<(String, Result<egui::ColorImage, String>)>>>,
}

/// Where an image's `src` points: a file in the assets folder, or an absolute path.
pub fn resolve(src: &str) -> PathBuf {
    let p = Path::new(src);
    if p.is_absolute() { p.to_path_buf() } else { crate::model::assets_dir().join(src) }
}

pub fn is_image(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// Copy a file into the assets folder under a fresh name and return that name.
pub fn import_file(path: &Path) -> std::io::Result<String> {
    let dir = crate::model::assets_dir();
    std::fs::create_dir_all(&dir)?;
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("png").to_ascii_lowercase();
    let name = format!("{}.{ext}", crate::model::uid());
    std::fs::copy(path, dir.join(&name))?;
    Ok(name)
}

fn decode(path: &Path) -> Result<egui::ColorImage, String> {
    let img = image::open(path).map_err(|e| e.to_string())?;
    let img = if img.width() > MAX_SIDE || img.height() > MAX_SIDE { img.thumbnail(MAX_SIDE, MAX_SIDE) } else { img };
    let rgba = img.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Ok(egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
}

impl Images {
    pub fn get(&mut self, ctx: &egui::Context, src: &str) -> Img<'_> {
        let now = ctx.input(|i| i.time);
        // Upload anything that finished decoding.
        let finished: Vec<_> = self.done.lock().map(|mut d| std::mem::take(&mut *d)).unwrap_or_default();
        for (key, res) in finished {
            let slot = match res {
                Ok(img) => Slot::Ready(ctx.load_texture(&key, img, egui::TextureOptions::LINEAR)),
                Err(e) => Slot::Failed(e),
            };
            self.slots.insert(key, (slot, now));
        }
        if !self.slots.contains_key(src) {
            self.slots.insert(src.to_string(), (Slot::Loading, now));
            let (key, path, done, ctx) = (src.to_string(), resolve(src), self.done.clone(), ctx.clone());
            std::thread::spawn(move || {
                let res = decode(&path);
                if let Ok(mut d) = done.lock() {
                    d.push((key, res));
                }
                ctx.request_repaint();
            });
        }
        let (slot, used) = self.slots.get_mut(src).unwrap();
        *used = now;
        match slot {
            Slot::Ready(t) => Img::Ready(t),
            Slot::Loading => Img::Loading,
            Slot::Failed(e) => Img::Failed(e.clone()),
        }
    }

    /// Drop textures that haven't been drawn recently (call once per frame).
    pub fn forget_unused(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        self.slots.retain(|_, (slot, used)| matches!(slot, Slot::Loading) || now - *used < FORGET_AFTER_SECS);
        if self.slots.values().any(|(s, _)| matches!(s, Slot::Ready(_))) {
            ctx.request_repaint_after(std::time::Duration::from_secs(FORGET_AFTER_SECS as u64 + 1));
        }
    }
}
