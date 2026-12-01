//! Nation's icon set: simple line icons drawn with the painter, one size (16) and one stroke
//! (1.5), coloured by the text role they sit next to. No emoji in the interface; emoji only
//! appear when you pick one as a page icon.

use eframe::egui::{self, Color32, Painter, Pos2, Rect, Stroke, pos2, vec2};

pub const SIZE: f32 = 16.0;
const W: f32 = 1.5;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Search,
    Plus,
    Trash,
    Theme,
    Import,
    Info,
    Page,
    Database,
    ChevronRight,
    ChevronDown,
    ChevronLeft,
    ChevronsLeft,
    More,
    Grip,
    Calendar,
    List,
    Board,
    Gallery,
    Table,
    Sliders,
    Link,
    Image,
    Check,
    ArrowUpRight,
    ArrowUp,
    ArrowDown,
    ArrowRight,
    Close,
    Copy,
    Pencil,
    Text,
    Hash,
    Clock,
    User,
    Paperclip,
    Select,
    Status,
    Checkbox,
    Mail,
    Phone,
    Sigma,
    Bulb,
    Quote,
    Minus,
    Columns,
    Toggle,
    Bell,
    Eye,
    Wide,
    Markdown,
    Code,
}

/// Map the glyph strings used in menus and type lists to icons.
pub fn from_glyph(g: &str) -> Option<Icon> {
    Some(match g {
        "🗑" => Icon::Trash,
        "⧉" => Icon::Copy,
        "✎" => Icon::Pencil,
        "→" => Icon::ArrowRight,
        "↑" => Icon::ArrowUp,
        "↓" => Icon::ArrowDown,
        "↗" => Icon::ArrowUpRight,
        "+" => Icon::Plus,
        "✕" => Icon::Close,
        "M↓" => Icon::Markdown,
        "↔" => Icon::Wide,
        "⤒" => Icon::ArrowUp,
        "☑" => Icon::Checkbox,
        "•" => Icon::List,
        "❝" => Icon::Quote,
        "💡" => Icon::Bulb,
        "—" => Icon::Minus,
        "📄" => Icon::Page,
        "🗂" => Icon::Database,
        "▸" => Icon::Toggle,
        "⊞" => Icon::Table,
        "🖼" => Icon::Image,
        "▦" => Icon::Database,
        "▤" => Icon::Database,
        "◫" | "▥" => Icon::Columns,
        "</>" => Icon::Code,
        "≡" => Icon::Text,
        "#" => Icon::Hash,
        "⌄" => Icon::Select,
        "☰" => Icon::List,
        "◔" => Icon::Status,
        "📅" => Icon::Calendar,
        "🔗" => Icon::Link,
        "@" => Icon::Mail,
        "☎" => Icon::Phone,
        "👤" => Icon::User,
        "ƒ" => Icon::Sigma,
        "🕓" => Icon::Clock,
        "📎" => Icon::Paperclip,
        "🔔" => Icon::Bell,
        "⇅" => Icon::Board,
        "↕" => Icon::Sliders,
        "👁" => Icon::Eye,
        _ => return None,
    })
}

/// Draw `icon` centred on `c`.
pub fn paint(p: &Painter, c: Pos2, icon: Icon, color: Color32) {
    let s = Stroke::new(W, color);
    // Coordinates below are on a 16×16 grid centred on c.
    let at = |x: f32, y: f32| pos2(c.x + x, c.y + y);
    let line = |a: (f32, f32), b: (f32, f32)| {
        p.line_segment([at(a.0, a.1), at(b.0, b.1)], s);
    };
    let poly = |pts: &[(f32, f32)]| {
        for w in pts.windows(2) {
            p.line_segment([at(w[0].0, w[0].1), at(w[1].0, w[1].1)], s);
        }
    };
    let rect = |x0: f32, y0: f32, x1: f32, y1: f32, r: f32| {
        p.rect_stroke(Rect::from_min_max(at(x0, y0), at(x1, y1)), r, s, egui::StrokeKind::Middle);
    };
    let dot = |x: f32, y: f32, r: f32| {
        p.circle_filled(at(x, y), r, color);
    };
    match icon {
        Icon::Search => {
            p.circle_stroke(at(-1.5, -1.5), 4.5, s);
            line((1.8, 1.8), (5.5, 5.5));
        }
        Icon::Plus => {
            line((-5.0, 0.0), (5.0, 0.0));
            line((0.0, -5.0), (0.0, 5.0));
        }
        Icon::Minus => line((-5.0, 0.0), (5.0, 0.0)),
        Icon::Close => {
            line((-4.5, -4.5), (4.5, 4.5));
            line((4.5, -4.5), (-4.5, 4.5));
        }
        Icon::Trash => {
            line((-5.5, -3.5), (5.5, -3.5));
            poly(&[(-2.0, -3.5), (-2.0, -5.5), (2.0, -5.5), (2.0, -3.5)]);
            poly(&[(-4.0, -3.5), (-3.3, 5.5), (3.3, 5.5), (4.0, -3.5)]);
        }
        Icon::Theme => {
            p.circle_stroke(c, 5.5, s);
            // filled half
            let mut pts = vec![at(0.0, -5.5)];
            for k in 0..=12 {
                let a = std::f32::consts::PI * (k as f32 / 12.0) - std::f32::consts::FRAC_PI_2;
                pts.push(pos2(c.x + 5.5 * a.cos(), c.y + 5.5 * a.sin()));
            }
            p.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        Icon::Import => {
            line((0.0, -6.0), (0.0, 2.5));
            poly(&[(-3.0, -0.5), (0.0, 2.5), (3.0, -0.5)]);
            poly(&[(-6.0, 2.5), (-6.0, 5.5), (6.0, 5.5), (6.0, 2.5)]);
        }
        Icon::Info => {
            p.circle_stroke(c, 6.0, s);
            line((0.0, -0.5), (0.0, 3.5));
            dot(0.0, -3.0, 0.9);
        }
        Icon::Page => {
            poly(&[(1.5, -6.0), (-4.5, -6.0), (-4.5, 6.0), (4.5, 6.0), (4.5, -3.0), (1.5, -6.0), (1.5, -3.0), (4.5, -3.0)]);
        }
        Icon::Database | Icon::Table => {
            rect(-5.5, -5.0, 5.5, 5.0, 1.5);
            line((-5.5, -1.5), (5.5, -1.5));
            line((-1.5, -1.5), (-1.5, 5.0));
            if icon == Icon::Database {
                line((-5.5, 1.8), (5.5, 1.8));
            }
        }
        Icon::ChevronRight => poly(&[(-1.5, -4.0), (2.5, 0.0), (-1.5, 4.0)]),
        Icon::ChevronDown => poly(&[(-4.0, -1.5), (0.0, 2.5), (4.0, -1.5)]),
        Icon::ChevronLeft => poly(&[(1.5, -4.0), (-2.5, 0.0), (1.5, 4.0)]),
        Icon::ChevronsLeft => {
            poly(&[(0.0, -4.0), (-4.0, 0.0), (0.0, 4.0)]);
            poly(&[(4.5, -4.0), (0.5, 0.0), (4.5, 4.0)]);
        }
        Icon::More => {
            for x in [-4.5, 0.0, 4.5] {
                dot(x, 0.0, 1.2);
            }
        }
        Icon::Grip => {
            for y in [-4.0, 0.0, 4.0] {
                dot(-2.2, y, 1.1);
                dot(2.2, y, 1.1);
            }
        }
        Icon::Calendar => {
            rect(-5.5, -4.5, 5.5, 5.5, 1.5);
            line((-5.5, -1.0), (5.5, -1.0));
            line((-2.5, -6.5), (-2.5, -3.0));
            line((2.5, -6.5), (2.5, -3.0));
        }
        Icon::Clock => {
            p.circle_stroke(c, 6.0, s);
            poly(&[(0.0, -3.5), (0.0, 0.0), (2.5, 1.8)]);
        }
        Icon::List => {
            for y in [-4.0, 0.0, 4.0] {
                dot(-5.0, y, 1.0);
                line((-2.0, y), (5.5, y));
            }
        }
        Icon::Board => {
            rect(-5.5, -5.0, -2.0, 5.0, 1.0);
            rect(-1.5, -5.0, 2.0, 2.0, 1.0);
            rect(2.5, -5.0, 6.0, 0.0, 1.0);
        }
        Icon::Columns => {
            rect(-5.5, -5.0, 5.5, 5.0, 1.5);
            line((0.0, -5.0), (0.0, 5.0));
        }
        Icon::Gallery => {
            rect(-5.5, -5.5, -0.8, -0.8, 1.0);
            rect(0.8, -5.5, 5.5, -0.8, 1.0);
            rect(-5.5, 0.8, -0.8, 5.5, 1.0);
            rect(0.8, 0.8, 5.5, 5.5, 1.0);
        }
        Icon::Sliders => {
            line((-5.5, -3.0), (5.5, -3.0));
            line((-5.5, 3.0), (5.5, 3.0));
            p.circle_filled(at(-1.5, -3.0), 1.8, color);
            p.circle_filled(at(2.5, 3.0), 1.8, color);
        }
        Icon::Link => {
            p.rect_stroke(Rect::from_center_size(at(-2.0, 2.0), vec2(6.0, 4.0)), 2.0, s, egui::StrokeKind::Middle);
            p.rect_stroke(Rect::from_center_size(at(2.0, -2.0), vec2(6.0, 4.0)), 2.0, s, egui::StrokeKind::Middle);
        }
        Icon::Image => {
            rect(-6.0, -5.0, 6.0, 5.0, 1.5);
            poly(&[(-6.0, 3.0), (-2.0, -1.0), (1.5, 2.5), (3.0, 1.0), (6.0, 3.5)]);
            p.circle_stroke(at(2.5, -2.0), 1.1, s);
        }
        Icon::Check => poly(&[(-4.5, 0.5), (-1.5, 3.5), (4.5, -3.5)]),
        Icon::Checkbox => {
            rect(-5.0, -5.0, 5.0, 5.0, 2.0);
            poly(&[(-2.8, 0.2), (-0.8, 2.2), (2.8, -1.8)]);
        }
        Icon::ArrowUpRight => {
            line((-4.0, 4.0), (4.0, -4.0));
            poly(&[(-1.5, -4.0), (4.0, -4.0), (4.0, 1.5)]);
        }
        Icon::ArrowUp => {
            line((0.0, 5.5), (0.0, -5.0));
            poly(&[(-4.0, -1.0), (0.0, -5.0), (4.0, -1.0)]);
        }
        Icon::ArrowDown => {
            line((0.0, -5.5), (0.0, 5.0));
            poly(&[(-4.0, 1.0), (0.0, 5.0), (4.0, 1.0)]);
        }
        Icon::ArrowRight => {
            line((-5.5, 0.0), (5.0, 0.0));
            poly(&[(1.0, -4.0), (5.0, 0.0), (1.0, 4.0)]);
        }
        Icon::Copy => {
            rect(-5.0, -2.5, 2.5, 5.5, 1.5);
            poly(&[(-2.0, -2.5), (-2.0, -5.5), (5.5, -5.5), (5.5, 2.5), (2.5, 2.5)]);
        }
        Icon::Pencil => {
            poly(&[(-5.0, 5.0), (-4.5, 2.0), (2.5, -5.0), (5.0, -2.5), (-2.0, 4.5), (-5.0, 5.0)]);
            line((0.8, -3.3), (3.3, -0.8));
        }
        Icon::Text => {
            line((-5.0, -5.0), (5.0, -5.0));
            line((0.0, -5.0), (0.0, 5.5));
        }
        Icon::Hash => {
            line((-2.0, -5.5), (-3.0, 5.5));
            line((3.0, -5.5), (2.0, 5.5));
            line((-5.5, -2.0), (5.5, -2.0));
            line((-5.5, 2.0), (5.5, 2.0));
        }
        Icon::User => {
            p.circle_stroke(at(0.0, -2.5), 3.0, s);
            poly(&[(-5.5, 6.0), (-4.5, 2.5), (-2.0, 1.2), (2.0, 1.2), (4.5, 2.5), (5.5, 6.0)]);
        }
        Icon::Paperclip => {
            poly(&[(3.0, -1.0), (-1.5, 3.5), (-3.5, 3.5), (-4.5, 2.5), (-4.5, 0.5), (1.5, -5.5), (3.5, -5.5), (4.5, -4.5), (4.5, -2.5), (-1.0, 3.0)]);
        }
        Icon::Select => {
            p.circle_stroke(c, 6.0, s);
            poly(&[(-2.5, -0.5), (0.0, 2.0), (2.5, -0.5)]);
        }
        Icon::Status => {
            p.circle_stroke(c, 6.0, s);
            p.circle_filled(c, 2.5, color);
        }
        Icon::Mail => {
            rect(-6.0, -4.5, 6.0, 4.5, 1.5);
            poly(&[(-6.0, -4.0), (0.0, 0.5), (6.0, -4.0)]);
        }
        Icon::Phone => {
            rect(-3.5, -6.0, 3.5, 6.0, 1.5);
            line((-1.0, 4.0), (1.0, 4.0));
        }
        Icon::Sigma => poly(&[(4.5, -5.0), (-4.5, -5.0), (0.5, 0.0), (-4.5, 5.0), (4.5, 5.0)]),
        Icon::Bulb => {
            p.circle_stroke(at(0.0, -1.5), 4.5, s);
            line((-2.0, 4.0), (2.0, 4.0));
            line((-1.5, 6.0), (1.5, 6.0));
        }
        Icon::Quote => {
            line((-5.0, -5.0), (-5.0, 5.0));
            line((-1.5, -3.0), (5.5, -3.0));
            line((-1.5, 0.5), (5.5, 0.5));
            line((-1.5, 4.0), (3.0, 4.0));
        }
        Icon::Toggle => {
            p.add(egui::Shape::convex_polygon(vec![at(-2.0, -4.0), at(3.0, 0.0), at(-2.0, 4.0)], color, Stroke::NONE));
        }
        Icon::Bell => {
            poly(&[(-4.5, 3.5), (-4.5, -1.0), (-3.0, -4.5), (0.0, -5.5), (3.0, -4.5), (4.5, -1.0), (4.5, 3.5)]);
            line((-6.0, 3.5), (6.0, 3.5));
            line((-1.5, 6.0), (1.5, 6.0));
        }
        Icon::Eye => {
            poly(&[(-6.5, 0.0), (-3.5, -3.5), (0.0, -4.5), (3.5, -3.5), (6.5, 0.0), (3.5, 3.5), (0.0, 4.5), (-3.5, 3.5), (-6.5, 0.0)]);
            p.circle_stroke(c, 1.8, s);
        }
        Icon::Wide => {
            line((-6.0, 0.0), (6.0, 0.0));
            poly(&[(-3.5, -2.5), (-6.0, 0.0), (-3.5, 2.5)]);
            poly(&[(3.5, -2.5), (6.0, 0.0), (3.5, 2.5)]);
        }
        Icon::Markdown => {
            rect(-6.5, -4.5, 6.5, 4.5, 1.5);
            poly(&[(-4.5, 2.5), (-4.5, -2.5), (-2.5, 0.0), (-0.5, -2.5), (-0.5, 2.5)]);
            line((3.0, -2.5), (3.0, 2.5));
            poly(&[(1.5, 1.0), (3.0, 2.5), (4.5, 1.0)]);
        }
        Icon::Code => {
            poly(&[(-2.5, -4.0), (-6.0, 0.0), (-2.5, 4.0)]);
            poly(&[(2.5, -4.0), (6.0, 0.0), (2.5, 4.0)]);
        }
    }
}

/// A page's icon: its emoji if it has one, else a line icon (page or database).
pub fn page_icon(p: &Painter, c: Pos2, emoji: &str, is_db: bool, size: f32, color: Color32) {
    if emoji.is_empty() {
        let k = size / SIZE;
        if (k - 1.0).abs() < 0.05 {
            paint(p, c, if is_db { Icon::Database } else { Icon::Page }, color);
        } else {
            // Larger: draw on a scaled painter-free path by stroking a bigger shape.
            let r = Rect::from_center_size(c, vec2(size * 0.75, size * 0.9));
            let s = Stroke::new(W * k.max(1.0) * 0.9, color);
            if is_db {
                p.rect_stroke(r, 3.0 * k, s, egui::StrokeKind::Middle);
                p.line_segment([pos2(r.left(), r.top() + r.height() * 0.3), pos2(r.right(), r.top() + r.height() * 0.3)], s);
                p.line_segment([pos2(r.left() + r.width() * 0.35, r.top() + r.height() * 0.3), pos2(r.left() + r.width() * 0.35, r.bottom())], s);
            } else {
                let f = r.width() * 0.35;
                p.line_segment([pos2(r.left(), r.top()), pos2(r.right() - f, r.top())], s);
                p.line_segment([pos2(r.right() - f, r.top()), pos2(r.right(), r.top() + f)], s);
                p.line_segment([pos2(r.right(), r.top() + f), pos2(r.right(), r.bottom())], s);
                p.line_segment([pos2(r.right(), r.bottom()), pos2(r.left(), r.bottom())], s);
                p.line_segment([pos2(r.left(), r.bottom()), pos2(r.left(), r.top())], s);
            }
        }
    } else {
        p.text(c, egui::Align2::CENTER_CENTER, emoji, egui::FontId::proportional(size), color);
    }
}
