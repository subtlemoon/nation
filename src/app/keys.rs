//! Keyboard handling. Runs at the start of each frame, before any widget sees the input, so
//! editor-level keys (Enter splits a block, Backspace merges, arrows move between blocks…) can be
//! taken out of the event queue before the text box handles them.

use super::*;

/// Remove a key press from this frame's events. `cmd` is Ctrl on Windows/Linux, ⌘ on macOS.
pub(super) fn take(ctx: &egui::Context, key: Key, cmd: bool, shift: bool) -> bool {
    ctx.input_mut(|i| {
        let pos = i.events.iter().position(|e| {
            matches!(e, Event::Key { key: k, pressed: true, modifiers: m, .. }
                if *k == key && m.command == cmd && m.shift == shift && !m.alt)
        });
        match pos {
            Some(p) => {
                i.events.remove(p);
                true
            }
            None => false,
        }
    })
}

fn take_multiline_paste(ctx: &egui::Context) -> Option<String> {
    ctx.input_mut(|i| {
        let p = i.events.iter().position(|e| matches!(e, Event::Paste(s) if s.contains('\n')))?;
        match i.events.remove(p) {
            Event::Paste(s) => Some(s),
            _ => None,
        }
    })
}

impl App {
    pub(super) fn toggle_search(&mut self) {
        self.modal = match self.modal {
            Some(Modal::Search { .. }) => None,
            _ => Some(Modal::Search { q: String::new(), sel: 0, moving: None, link: None, opened: true }),
        };
        self.close_popups();
    }

    pub(super) fn slash_query(&self) -> Option<String> {
        let sl = self.slash.as_ref()?;
        let c = self.cur()?;
        let b = self.ws.pages[&c].blocks.iter().find(|b| b.id == sl.block)?;
        let (cur, _) = self.cursor_of(&sl.block)?;
        if cur <= sl.at || b.text.chars().nth(sl.at) != Some('/') {
            return None;
        }
        Some(b.text.chars().skip(sl.at + 1).take(cur - sl.at - 1).collect())
    }

    /// Matching slash-menu entries, as indices into `TYPES`.
    pub(super) fn slash_items(&self) -> Vec<usize> {
        let q = self.slash_query().unwrap_or_default().to_lowercase();
        let q = q.trim();
        TYPES
            .iter()
            .enumerate()
            .filter(|(_, t)| q.is_empty() || t.name.to_lowercase().contains(q) || t.keywords.contains(q))
            .map(|(i, _)| i)
            .collect()
    }

    pub(super) fn apply_slash(&mut self, t: usize) {
        let info = &TYPES[t];
        let (kind, name) = (info.kind, info.name);
        let Some(sl) = self.slash.take() else { return };
        let Some(i) = self.bidx(&sl.block) else { return };
        let (c, _) = self.cursor_of(&sl.block).unwrap_or((sl.at + 1, sl.at + 1));
        let b = &mut self.blocks()[i];
        let s = char_to_byte(&b.text, sl.at);
        let e = char_to_byte(&b.text, c.max(sl.at + 1));
        if s < e && e <= b.text.len() {
            b.text.replace_range(s..e, "");
        }
        let has_text = !b.text.trim().is_empty();
        let (indent, id) = (b.indent, b.id.clone());
        if name == model::LINK_TO_PAGE {
            self.modal = Some(Modal::Search { q: String::new(), sel: 0, moving: None, link: Some((id, sl.at)), opened: true });
            return;
        }
        if kind == Kind::Column {
            return self.insert_columns(i, if name.starts_with('3') { 3 } else { 2 });
        }
        if !kind.is_text() {
            return self.insert_special(i, kind, name == model::FULL_PAGE_DB);
        }
        if has_text {
            let mut nb = Block::new(kind, "");
            nb.indent = indent;
            if kind == Kind::Callout {
                nb.icon = Some("💡".into());
            }
            let nid = nb.id.clone();
            self.blocks().insert(i + 1, nb);
            self.focus_block(&nid, 0);
            self.touch();
        } else {
            self.turn_into(&id, kind);
        }
    }

    pub(super) fn handle_keys(&mut self, ctx: &egui::Context) {
        let focused = ctx.memory(|m| m.focused());
        let cur = self.cur();
        let fblock: Option<(usize, String)> = cur.as_ref().and_then(|c| {
            let blocks = &self.ws.pages[c].blocks;
            let i = blocks.iter().position(|b| Some(bid(&b.id)) == focused)?;
            Some((i, blocks[i].id.clone()))
        });
        let sel_nonempty = fblock.as_ref().and_then(|(_, id)| self.cursor_of(id)).is_some_and(|(a, b)| a != b);

        // ---- global shortcuts
        if take(ctx, Key::K, true, false) {
            match (&fblock, sel_nonempty) {
                (Some((_, id)), true) => {
                    let id = id.clone();
                    return self.wrap(&id, "link");
                }
                _ => self.toggle_search(),
            }
        }
        if take(ctx, Key::P, true, false) {
            self.toggle_search();
        }
        if take(ctx, Key::N, true, false) {
            self.modal = None;
            return self.new_page(None);
        }
        if take(ctx, Key::Backslash, true, false) {
            self.ws.settings.noside = !self.ws.settings.noside;
            self.mark();
        }
        if take(ctx, Key::S, true, false) {
            self.save_now();
            self.toast("Saved");
        }
        if self.modal.is_some() {
            return;
        }
        if (self.menu.is_some() || self.emoji.is_some()) && take(ctx, Key::Escape, false, false) {
            return self.close_popups();
        }

        // ---- slash menu navigation
        if self.slash.is_some() {
            let items = self.slash_items();
            let n = items.len().max(1);
            if take(ctx, Key::ArrowDown, false, false) {
                let sl = self.slash.as_mut().unwrap();
                sl.sel = (sl.sel + 1) % n;
            }
            if take(ctx, Key::ArrowUp, false, false) {
                let sl = self.slash.as_mut().unwrap();
                sl.sel = (sl.sel + n - 1) % n;
            }
            if take(ctx, Key::Enter, false, false) || take(ctx, Key::Tab, false, false) {
                let sel = self.slash.as_ref().unwrap().sel;
                match items.get(sel) {
                    Some(k) => self.apply_slash(*k),
                    None => self.slash = None,
                }
                return;
            }
            if take(ctx, Key::Escape, false, false) {
                self.slash = None;
                return;
            }
        }

        // ---- page title
        if focused == Some(title_id()) && cur.is_some() {
            if take(ctx, Key::Enter, false, false) || take(ctx, Key::ArrowDown, false, false) {
                let blocks = self.blocks();
                let first_empty = blocks.first().is_some_and(|b| b.kind == Kind::P && b.text.is_empty());
                let target = if first_empty || blocks.is_empty() {
                    if blocks.is_empty() {
                        blocks.push(Block::new(Kind::P, ""));
                    }
                    blocks[0].id.clone()
                } else {
                    let nb = Block::new(Kind::P, "");
                    let id = nb.id.clone();
                    blocks.insert(0, nb);
                    id
                };
                self.focus_block(&target, 0);
                self.touch();
            }
            return;
        }

        // ---- block editing
        let Some((i, id)) = fblock else { return };
        let b = self.blocks()[i].clone();
        let (a, s2) = self.cursor_of(&id).unwrap_or((0, 0));
        let (lo, hi) = (a.min(s2), a.max(s2));
        let collapsed = a == s2;
        let len = char_len(&b.text);
        let n_blocks = self.blocks().len();

        if take(ctx, Key::ArrowUp, true, true) {
            self.move_block(&id, -1);
            return self.focus_block(&id, a);
        }
        if take(ctx, Key::ArrowDown, true, true) {
            self.move_block(&id, 1);
            return self.focus_block(&id, a);
        }
        if take(ctx, Key::D, true, false) {
            return self.dup_block(&id);
        }
        if take(ctx, Key::Enter, true, false) {
            if b.kind == Kind::Todo {
                self.blocks()[i].checked = !b.checked;
                self.touch();
                return self.focus_block(&id, a);
            }
            let mut nb = Block::new(Kind::P, "");
            nb.indent = b.indent;
            let nid = nb.id.clone();
            self.blocks().insert(i + 1, nb);
            self.touch();
            return self.focus_block(&nid, 0);
        }
        for (key, shift, m) in [(Key::B, false, "**"), (Key::I, false, "*"), (Key::E, false, "`"), (Key::X, true, "~~")] {
            if take(ctx, key, true, shift) {
                return self.wrap(&id, m);
            }
        }

        if b.kind != Kind::Code && take(ctx, Key::Enter, false, false) {
            let blocks = self.blocks();
            if len == 0 && b.kind != Kind::P {
                blocks[i].kind = Kind::P;
                blocks[i].checked = false;
                self.touch();
                return self.focus_block(&id, 0);
            }
            if len == 0 && b.indent > 0 {
                blocks[i].indent -= 1;
                self.touch();
                return self.focus_block(&id, 0);
            }
            // Enter at the end of a toggle: open → first line inside it; closed → next toggle after it.
            if b.kind == Kind::Toggle && len > 0 && collapsed && a == len {
                let mut nb = Block::new(if b.open { Kind::P } else { Kind::Toggle }, "");
                let at = if b.open {
                    nb.indent = b.indent + 1;
                    i + 1
                } else {
                    nb.indent = b.indent;
                    (i + 1..blocks.len()).find(|k| blocks[*k].indent <= b.indent).unwrap_or(blocks.len())
                };
                let nid = nb.id.clone();
                blocks.insert(at, nb);
                self.touch();
                return self.focus_block(&nid, 0);
            }
            let nt = if b.kind.continues() || b.kind == Kind::Toggle { b.kind } else { Kind::P };
            let mut nb = Block::new(nt, "");
            nb.indent = b.indent;
            if collapsed && a == 0 && len > 0 {
                blocks.insert(i, nb);
                self.touch();
                return self.focus_block(&id, 0);
            }
            let t = &mut blocks[i].text;
            let (bl, bh) = (char_to_byte(t, lo), char_to_byte(t, hi));
            nb.text = t[bh..].to_string();
            t.truncate(bl);
            let nid = nb.id.clone();
            blocks.insert(i + 1, nb);
            self.touch();
            return self.focus_block(&nid, 0);
        }

        if collapsed && a == 0 && take(ctx, Key::Backspace, false, false) {
            let blocks = self.blocks();
            if b.kind != Kind::P {
                blocks[i].kind = Kind::P;
                blocks[i].checked = false;
                self.touch();
                return self.focus_block(&id, 0);
            }
            if b.indent > 0 {
                blocks[i].indent -= 1;
                self.touch();
                return self.focus_block(&id, 0);
            }
            if i == 0 {
                return;
            }
            let prev = blocks[i - 1].clone();
            if !prev.kind.is_text() && !matches!(prev.kind, Kind::Divider | Kind::Page) {
                return;
            }
            match prev.kind {
                Kind::Divider => {
                    blocks.remove(i - 1);
                    self.touch();
                    self.focus_block(&id, 0);
                }
                Kind::Page => {
                    if len == 0 {
                        blocks.remove(i);
                        self.touch();
                    }
                }
                _ => {
                    let plen = char_len(&prev.text);
                    blocks[i - 1].text.push_str(&b.text);
                    blocks.remove(i);
                    self.touch();
                    self.focus_block(&prev.id, plen);
                }
            }
            return;
        }

        if collapsed && a == len && i + 1 < n_blocks && take(ctx, Key::Delete, false, false) {
            let blocks = self.blocks();
            let next = blocks[i + 1].clone();
            if !next.kind.is_text() && next.kind != Kind::Divider {
                return self.focus_block(&id, a);
            }
            match next.kind {
                Kind::Divider => {
                    blocks.remove(i + 1);
                }
                Kind::Page => {}
                _ => {
                    blocks[i].text.push_str(&next.text);
                    blocks.remove(i + 1);
                }
            }
            self.touch();
            return self.focus_block(&id, a);
        }

        if take(ctx, Key::Tab, false, false) {
            if b.kind == Kind::Code {
                let t = &mut self.blocks()[i].text;
                let (bl, bh) = (char_to_byte(t, lo), char_to_byte(t, hi));
                t.replace_range(bl..bh, "  ");
                self.touch();
                return self.focus_block(&id, lo + 2);
            }
            let blk = &mut self.blocks()[i];
            blk.indent = (blk.indent + 1).min(6);
            self.touch();
            return self.pending = Some(Pending { target: id, a, b: s2 });
        }
        if take(ctx, Key::Tab, false, true) {
            let blk = &mut self.blocks()[i];
            blk.indent = blk.indent.saturating_sub(1);
            self.touch();
            return self.pending = Some(Pending { target: id, a, b: s2 });
        }

        // Moving between blocks with the arrow keys.
        let (first_row, last_row) = match &self.focus {
            Some(f) if f.block == id => {
                let row = f.galley.layout_from_cursor(CCursor::new(a)).row;
                (row == 0, row + 1 >= f.galley.rows.len())
            }
            _ => (true, true),
        };
        // Skip blocks hidden inside closed toggles.
        let hidden = model::hidden_blocks(self.blocks());
        let prev_id = (0..i).rev().find(|k| !hidden[*k]).map(|k| self.blocks()[k].clone());
        let next_id = (i + 1..n_blocks).find(|k| !hidden[*k]).map(|k| self.blocks()[k].clone());
        let go = |s: &mut Self, blk: Option<Block>, end: bool| {
            if let Some(t) = blk {
                if t.kind.is_text() {
                    let at = if end { char_len(&t.text) } else { 0 };
                    s.focus_block(&t.id, at);
                } else {
                    // Skip over a divider / page link to the next text block.
                    let blocks = s.blocks().clone();
                    let j = blocks.iter().position(|x| x.id == t.id).unwrap();
                    let range: Box<dyn Iterator<Item = usize>> = if end { Box::new((0..j).rev()) } else { Box::new(j + 1..blocks.len()) };
                    for k in range {
                        if blocks[k].kind.is_text() {
                            let at = if end { char_len(&blocks[k].text) } else { 0 };
                            s.focus_block(&blocks[k].id.clone(), at);
                            break;
                        }
                    }
                }
            }
        };
        if prev_id.is_some() && first_row && take(ctx, Key::ArrowUp, false, false) {
            return go(self, prev_id, true);
        }
        if next_id.is_some() && last_row && take(ctx, Key::ArrowDown, false, false) {
            return go(self, next_id, false);
        }
        if prev_id.is_some() && collapsed && a == 0 && take(ctx, Key::ArrowLeft, false, false) {
            return go(self, prev_id, true);
        }
        if next_id.is_some() && collapsed && a == len && take(ctx, Key::ArrowRight, false, false) {
            return go(self, next_id, false);
        }

        // Multi-line paste becomes several blocks (with Markdown detection).
        if b.kind != Kind::Code {
            if let Some(text) = take_multiline_paste(ctx) {
                self.paste_blocks(i, lo, hi, &text.replace("\r\n", "\n").replace('\r', "\n"));
            }
        }
    }

    fn paste_blocks(&mut self, i: usize, lo: usize, hi: usize, text: &str) {
        let blocks = self.blocks();
        let t = &blocks[i].text;
        let (bl, bh) = (char_to_byte(t, lo), char_to_byte(t, hi));
        let tail = t[bh..].to_string();
        let mut lines = text.split('\n');
        let first = lines.next().unwrap_or("");
        let head = format!("{}{}", &t[..bl], first);
        blocks[i].text = head;
        let mut made: Vec<Block> = vec![];
        let mut code: Option<Block> = None;
        for line in lines {
            if line.trim_start().starts_with("```") {
                match code.take() {
                    Some(c) => made.push(c),
                    None => code = Some(Block::new(Kind::Code, "")),
                }
                continue;
            }
            if let Some(c) = &mut code {
                if !c.text.is_empty() || !line.is_empty() {
                    if !c.text.is_empty() {
                        c.text.push('\n');
                    }
                    c.text.push_str(line);
                }
                continue;
            }
            made.push(model::md_line(line));
        }
        if let Some(c) = code {
            made.push(c);
        }
        let (focus_id, at) = match made.last_mut() {
            Some(last) if last.kind.is_text() => {
                let at = char_len(&last.text);
                last.text.push_str(&tail);
                (last.id.clone(), at)
            }
            _ => {
                let mut p = Block::new(Kind::P, "");
                p.text = tail;
                let id = p.id.clone();
                made.push(p);
                (id, 0)
            }
        };
        let blocks = self.blocks();
        for (k, b) in made.into_iter().enumerate() {
            blocks.insert(i + 1 + k, b);
        }
        self.touch();
        self.focus_block(&focus_id, at);
    }
}
