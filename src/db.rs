//! Databases: a page whose `db` is set is a database; its child pages are the rows. Each row keeps
//! its property values in `Page::props`, keyed by property id. The row's title is the page title.

use chrono::{Datelike, NaiveDate, NaiveDateTime};
use serde::{Deserialize, Serialize};

use crate::model::uid;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "snake_case")]
pub enum PropKind {
    #[default]
    Text,
    Number,
    Select,
    MultiSelect,
    Status,
    Date,
    Checkbox,
    Url,
    Email,
    Phone,
    Person,
    Relation,
    /// Computed in Notion (formula, rollup); imported as fixed text.
    Formula,
    Created,
    Edited,
    /// Files and images (asset names, comma-separated, in a Text value).
    Files,
}

impl PropKind {
    pub const ALL: [PropKind; 16] = [
        PropKind::Text,
        PropKind::Number,
        PropKind::Select,
        PropKind::MultiSelect,
        PropKind::Status,
        PropKind::Date,
        PropKind::Checkbox,
        PropKind::Url,
        PropKind::Email,
        PropKind::Phone,
        PropKind::Person,
        PropKind::Relation,
        PropKind::Formula,
        PropKind::Created,
        PropKind::Edited,
        PropKind::Files,
    ];
    pub fn name(self) -> &'static str {
        match self {
            PropKind::Text => "Text",
            PropKind::Number => "Number",
            PropKind::Select => "Select",
            PropKind::MultiSelect => "Multi-select",
            PropKind::Status => "Status",
            PropKind::Date => "Date",
            PropKind::Checkbox => "Checkbox",
            PropKind::Url => "URL",
            PropKind::Email => "Email",
            PropKind::Phone => "Phone",
            PropKind::Person => "Person",
            PropKind::Relation => "Relation",
            PropKind::Formula => "Formula (fixed)",
            PropKind::Created => "Created time",
            PropKind::Edited => "Last edited time",
            PropKind::Files => "Files & media",
        }
    }
    pub fn glyph(self) -> &'static str {
        match self {
            PropKind::Text => "≡",
            PropKind::Number => "#",
            PropKind::Select => "⌄",
            PropKind::MultiSelect => "☰",
            PropKind::Status => "◔",
            PropKind::Date => "📅",
            PropKind::Checkbox => "☑",
            PropKind::Url => "🔗",
            PropKind::Email => "@",
            PropKind::Phone => "☎",
            PropKind::Person => "👤",
            PropKind::Relation => "↗",
            PropKind::Formula => "ƒ",
            PropKind::Created | PropKind::Edited => "🕓",
            PropKind::Files => "📎",
        }
    }
    pub fn has_options(self) -> bool {
        matches!(self, PropKind::Select | PropKind::MultiSelect | PropKind::Status)
    }
}

/// Option colours, named like Notion's.
pub const COLORS: [&str; 10] = ["default", "gray", "brown", "orange", "yellow", "green", "blue", "purple", "pink", "red"];

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SelectOption {
    pub name: String,
    #[serde(default)]
    pub color: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Prop {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub kind: PropKind,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<SelectOption>,
    /// For relations: the database page the linked rows live in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// Numbers: a currency symbol shown before the figure ("$" → "$1,698.10").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
}

impl Prop {
    pub fn new(name: &str, kind: PropKind) -> Self {
        let mut p = Prop { id: uid(), name: name.into(), kind, ..Default::default() };
        if kind == PropKind::Status {
            p.options = vec![opt("Not started", "gray"), opt("In progress", "blue"), opt("Done", "green")];
        }
        p
    }
    pub fn color_of(&self, name: &str) -> &str {
        self.options.iter().find(|o| o.name == name).map(|o| o.color.as_str()).unwrap_or("default")
    }
    /// Make sure an option exists (adding it with the next colour) and return its name.
    pub fn ensure_option(&mut self, name: &str) {
        let name = name.trim();
        if name.is_empty() || self.options.iter().any(|o| o.name == name) {
            return;
        }
        let color = COLORS[1 + self.options.len() % (COLORS.len() - 1)];
        self.options.push(opt(name, color));
    }
}

pub fn opt(name: &str, color: &str) -> SelectOption {
    SelectOption { name: name.into(), color: color.into() }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "snake_case")]
pub enum ViewKind {
    #[default]
    Table,
    Board,
    List,
    Calendar,
    Gallery,
}

impl ViewKind {
    pub const ALL: [ViewKind; 5] = [ViewKind::Table, ViewKind::Board, ViewKind::Gallery, ViewKind::List, ViewKind::Calendar];
    pub fn name(self) -> &'static str {
        match self {
            ViewKind::Table => "Table",
            ViewKind::Board => "Board",
            ViewKind::List => "List",
            ViewKind::Calendar => "Calendar",
            ViewKind::Gallery => "Gallery",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "snake_case")]
pub enum FilterOp {
    #[default]
    Is,
    IsNot,
    Contains,
    NotContains,
    IsEmpty,
    IsNotEmpty,
    /// One of a comma-separated list.
    AnyOf,
    /// Dates relative to today.
    Today,
    ThisWeek,
    ThisMonth,
}

impl FilterOp {
    pub const ALL: [FilterOp; 10] = [
        FilterOp::Is,
        FilterOp::IsNot,
        FilterOp::Contains,
        FilterOp::NotContains,
        FilterOp::AnyOf,
        FilterOp::IsEmpty,
        FilterOp::IsNotEmpty,
        FilterOp::Today,
        FilterOp::ThisWeek,
        FilterOp::ThisMonth,
    ];
    pub fn name(self) -> &'static str {
        match self {
            FilterOp::Is => "is",
            FilterOp::IsNot => "is not",
            FilterOp::Contains => "contains",
            FilterOp::NotContains => "does not contain",
            FilterOp::IsEmpty => "is empty",
            FilterOp::IsNotEmpty => "is not empty",
            FilterOp::AnyOf => "is any of",
            FilterOp::Today => "is today",
            FilterOp::ThisWeek => "is this week",
            FilterOp::ThisMonth => "is this month",
        }
    }
    pub fn needs_value(self) -> bool {
        !matches!(self, FilterOp::IsEmpty | FilterOp::IsNotEmpty | FilterOp::Today | FilterOp::ThisWeek | FilterOp::ThisMonth)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Filter {
    /// Property id, or "title".
    pub prop: String,
    #[serde(default)]
    pub op: FilterOp,
    #[serde(default)]
    pub value: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct View {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub kind: ViewKind,
    /// Board: the select/status property to group by. Calendar: the date property.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// (property id or "title", descending)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort: Option<(String, bool)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub filters: Vec<Filter>,
    /// Property ids hidden in this view.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden: Vec<String>,
    /// Calendar: the month shown, as "YYYY-MM".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub month: Option<String>,
    /// Show the rows of this other database instead (a block can mix views of several).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Gallery: the Files property whose first image is the card cover ("page" = page cover).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
    /// Gallery: small cards.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub small: bool,
}

impl View {
    pub fn new(kind: ViewKind) -> Self {
        View { id: uid(), name: kind.name().into(), kind, ..Default::default() }
    }
}

/// The views of one database block placed on a page (Notion's "linked views").
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Linked {
    #[serde(default)]
    pub views: Vec<View>,
    #[serde(default)]
    pub view: usize,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Database {
    #[serde(default)]
    pub props: Vec<Prop>,
    #[serde(default)]
    pub views: Vec<View>,
    #[serde(default)]
    pub view: usize,
    /// Views belonging to individual database blocks, keyed by block id.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub linked: std::collections::BTreeMap<String, Linked>,
    /// The title column's name ("Expense", "Task name"); "Name" when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

impl Database {
    pub fn new() -> Self {
        Database { props: vec![Prop::new("Tags", PropKind::MultiSelect)], views: vec![View::new(ViewKind::Table)], view: 0, linked: Default::default(), title: None }
    }
    pub fn title_name(&self) -> String {
        self.title.clone().filter(|t| !t.trim().is_empty()).unwrap_or_else(|| "Name".into())
    }
    pub fn prop(&self, id: &str) -> Option<&Prop> {
        self.props.iter().find(|p| p.id == id)
    }
    pub fn prop_mut(&mut self, id: &str) -> Option<&mut Prop> {
        self.props.iter_mut().find(|p| p.id == id)
    }
    /// The property a board groups by: the view's choice, else the first status/select.
    pub fn group_prop(&self, v: &View) -> Option<&Prop> {
        v.by
            .as_deref()
            .and_then(|id| self.prop(id))
            .filter(|p| matches!(p.kind, PropKind::Select | PropKind::Status))
            .or_else(|| self.props.iter().find(|p| p.kind == PropKind::Status))
            .or_else(|| self.props.iter().find(|p| p.kind == PropKind::Select))
    }
    pub fn date_prop(&self, v: &View) -> Option<&Prop> {
        v.by
            .as_deref()
            .and_then(|id| self.prop(id))
            .filter(|p| p.kind == PropKind::Date)
            .or_else(|| self.props.iter().find(|p| p.kind == PropKind::Date))
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum Value {
    Text(String),
    Number(f64),
    Check(bool),
    /// Select, status (one entry) and multi-select.
    Options(Vec<String>),
    /// ISO dates: "2026-08-24" or "2026-08-24T15:00".
    Date { start: String, end: Option<String> },
    /// Relation: ids of linked pages.
    Pages(Vec<String>),
}

impl Value {
    pub fn is_empty(&self) -> bool {
        match self {
            Value::Text(s) => s.trim().is_empty(),
            Value::Number(_) => false,
            Value::Check(b) => !b,
            Value::Options(v) | Value::Pages(v) => v.is_empty(),
            Value::Date { start, .. } => start.is_empty(),
        }
    }
    pub fn options(&self) -> Vec<String> {
        match self {
            Value::Options(v) => v.clone(),
            Value::Text(s) if !s.is_empty() => s.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect(),
            _ => vec![],
        }
    }
    pub fn date_start(&self) -> Option<NaiveDate> {
        match self {
            Value::Date { start, .. } => parse_iso(start).map(|d| d.date()),
            Value::Text(s) => parse_any_date(s).map(|d| d.date()),
            _ => None,
        }
    }
}

/// A value as its property shows it (currency for dollar columns).
pub fn prop_text(p: &Prop, v: Option<&Value>, titles: &dyn Fn(&str) -> String) -> String {
    match v {
        Some(Value::Number(n)) => fmt_prop_number(p, *n),
        _ => value_text(v, titles),
    }
}

/// Plain-text rendering of a value (for search, sorting, filters and Markdown export).
pub fn value_text(v: Option<&Value>, titles: &dyn Fn(&str) -> String) -> String {
    match v {
        None => String::new(),
        Some(Value::Text(s)) => s.clone(),
        Some(Value::Number(n)) => fmt_number(*n),
        Some(Value::Check(b)) => if *b { "Yes".into() } else { "No".into() },
        Some(Value::Options(o)) => o.join(", "),
        Some(Value::Date { start, end }) => match end {
            // Same-day ranges show the date once: "Sep 23, 2026 8:00 PM → 9:00 PM".
            Some(e) if e.len() > 10 && start.get(..10) == e.get(..10) => {
                let end = parse_iso(e).map(|d| d.format("%-I:%M %p").to_string()).unwrap_or_else(|| e.clone());
                format!("{} → {end}", fmt_date(start))
            }
            Some(e) if !e.is_empty() => format!("{} → {}", fmt_date(start), fmt_date(e)),
            _ => fmt_date(start),
        },
        Some(Value::Pages(p)) => p.iter().map(|id| titles(id)).collect::<Vec<_>>().join(", "),
    }
}

/// A number as its property shows it: "$1,698.10" for a dollar column, "10.5" otherwise.
pub fn fmt_prop_number(p: &Prop, n: f64) -> String {
    let Some(c) = &p.currency else { return fmt_number(n) };
    let neg = n < 0.0;
    let s = format!("{:.2}", n.abs());
    let (int, frac) = s.split_once('.').unwrap_or((&s, "00"));
    let mut grouped = String::new();
    for (i, ch) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    format!("{}{c}{grouped}.{frac}", if neg { "-" } else { "" })
}

pub fn fmt_number(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 { format!("{}", n as i64) } else { format!("{n}") }
}

pub fn parse_iso(s: &str) -> Option<NaiveDateTime> {
    let s = s.trim();
    NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M")
        .or_else(|_| NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S"))
        .ok()
        .or_else(|| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok().and_then(|d| d.and_hms_opt(0, 0, 0)))
}

/// "Aug 24, 2026" or "Aug 24, 2026 3:00 PM".
pub fn fmt_date(iso: &str) -> String {
    match parse_iso(iso) {
        Some(d) if iso.contains('T') => d.format("%b %-d, %Y %-I:%M %p").to_string(),
        Some(d) => d.format("%b %-d, %Y").to_string(),
        None => iso.to_string(),
    }
}

/// Accepts what people (and Notion's CSV export) write: "2026-08-24", "August 24, 2026",
/// "Aug 24, 2026 3:00 PM", "8/24/2026", "2026/08/24 15:00"…
pub fn parse_any_date(s: &str) -> Option<NaiveDateTime> {
    // Drop a trailing time-zone note such as "(EDT)" or "(GMT+2)".
    let s = s.trim();
    let s = match s.rfind(" (") {
        Some(i) if s.ends_with(')') => &s[..i],
        _ => s,
    }
    .trim();
    if s.is_empty() {
        return None;
    }
    if let Some(d) = parse_iso(s) {
        return Some(d);
    }
    const DT: &[&str] = &["%B %d, %Y %I:%M %p", "%b %d, %Y %I:%M %p", "%m/%d/%Y %I:%M %p", "%Y/%m/%d %H:%M", "%m/%d/%Y %H:%M", "%Y-%m-%d %H:%M"];
    for f in DT {
        if let Ok(d) = NaiveDateTime::parse_from_str(s, f) {
            return Some(d);
        }
    }
    const D: &[&str] = &["%B %d, %Y", "%b %d, %Y", "%m/%d/%Y", "%Y/%m/%d", "%d %B %Y", "%B %d %Y"];
    for f in D {
        if let Ok(d) = NaiveDate::parse_from_str(s, f) {
            return d.and_hms_opt(0, 0, 0);
        }
    }
    None
}

/// Parse a date written by a person or by Notion into our ISO form (keeping the time if given).
pub fn to_iso(s: &str) -> Option<String> {
    let d = parse_any_date(s)?;
    let has_time = s.split(" (").next().unwrap_or(s).contains(':');
    Some(if has_time { d.format("%Y-%m-%dT%H:%M").to_string() } else { d.format("%Y-%m-%d").to_string() })
}

pub fn today() -> NaiveDate {
    chrono::Local::now().date_naive()
}

/// The 6×7 grid of days shown for a month (starting on Sunday).
pub fn month_grid(year: i32, month: u32) -> Vec<NaiveDate> {
    let first = NaiveDate::from_ymd_opt(year, month, 1).unwrap_or_else(today);
    let start = first - chrono::Duration::days(first.weekday().num_days_from_sunday() as i64);
    (0..42).map(|i| start + chrono::Duration::days(i)).collect()
}

/// Convert a value when a property changes type, keeping what makes sense.
pub fn convert(v: &Value, to: PropKind, titles: &dyn Fn(&str) -> String) -> Option<Value> {
    let text = value_text(Some(v), titles);
    let out = match to {
        PropKind::Number => text.replace([',', '$', '%'], "").trim().parse().ok().map(Value::Number)?,
        PropKind::Checkbox => Value::Check(matches!(text.trim().to_lowercase().as_str(), "yes" | "true" | "1" | "x" | "✓")),
        PropKind::Select | PropKind::Status => Value::Options(v.options().into_iter().take(1).collect()),
        PropKind::MultiSelect => Value::Options(v.options()),
        PropKind::Date => match v {
            Value::Date { .. } => v.clone(),
            _ => Value::Date { start: to_iso(&text)?, end: None },
        },
        PropKind::Relation => match v {
            Value::Pages(_) => v.clone(),
            _ => return None,
        },
        _ => Value::Text(text),
    };
    (!out.is_empty() || matches!(out, Value::Check(_))).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(to_iso("August 24, 2025").as_deref(), Some("2025-08-24"));
        assert_eq!(to_iso("Aug 24, 2025 3:05 PM").as_deref(), Some("2025-08-24T15:05"));
        assert_eq!(to_iso("8/24/2025").as_deref(), Some("2025-08-24"));
        assert_eq!(to_iso("2025-08-24").as_deref(), Some("2025-08-24"));
        assert_eq!(fmt_date("2025-08-24"), "Aug 24, 2025");
        assert_eq!(month_grid(2026, 12).len(), 42);
        assert!(to_iso("not a date").is_none());
        assert_eq!(to_iso("August 11, 2024 11:30 PM (EDT)").as_deref(), Some("2024-08-11T23:30"));
        assert_eq!(to_iso("January 23, 2024 10:00 AM (GMT+2)").as_deref(), Some("2024-01-23T10:00"));
    }

    #[test]
    fn conversions() {
        let t = |_: &str| String::new();
        assert_eq!(convert(&Value::Text("$1,200".into()), PropKind::Number, &t), Some(Value::Number(1200.0)));
        assert_eq!(convert(&Value::Text("a, b".into()), PropKind::MultiSelect, &t), Some(Value::Options(vec!["a".into(), "b".into()])));
        assert_eq!(convert(&Value::Options(vec!["x".into()]), PropKind::Text, &t), Some(Value::Text("x".into())));
    }
}

#[cfg(test)]
mod money_tests {
    use super::*;

    #[test]
    fn dollars() {
        let mut p = Prop::new("Amount", PropKind::Number);
        assert_eq!(fmt_prop_number(&p, 1698.1), "1698.1");
        p.currency = Some("$".into());
        assert_eq!(fmt_prop_number(&p, 1698.1), "$1,698.10");
        assert_eq!(fmt_prop_number(&p, 10.99), "$10.99");
        assert_eq!(fmt_prop_number(&p, -1234567.0), "-$1,234,567.00");
    }
}
