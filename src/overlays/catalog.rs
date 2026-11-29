use crate::shell::icons::{extract_icon, RawIcon};
use crate::shell::windows::DockAppItem;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;

#[derive(Debug, Clone)]
pub struct AppEntry {
    #[allow(dead_code)]
    pub id: String,
    pub name: String,
    pub subtitle: String,
    pub target: String,
    pub is_pinned: bool,
    pub is_system: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct RecentFile {
    #[serde(default)]
    recent: Vec<String>,
}

pub struct AppCatalog {
    entries: Arc<Mutex<Vec<AppEntry>>>,
    recent: Vec<String>,
    icon_cache: HashMap<String, Option<RawIcon>>,
}

impl AppCatalog {
    pub fn start(pinned: &[DockAppItem]) -> Self {
        let mut initial = Vec::new();
        let mut seen = HashSet::new();

        for p in pinned {
            let key = p.name.to_ascii_lowercase();
            if seen.insert(key) {
                initial.push(AppEntry {
                    id: p.id.clone(),
                    name: p.name.clone(),
                    subtitle: "Pinned app".to_string(),
                    target: p.launch_target.clone(),
                    is_pinned: true,
                    is_system: false,
                });
            }
        }

        for b in builtin_entries() {
            let key = b.name.to_ascii_lowercase();
            if seen.insert(key) {
                initial.push(b);
            }
        }

        let entries = Arc::new(Mutex::new(initial));
        let bg_entries = Arc::clone(&entries);

        thread::spawn(move || {
            let scanned = scan_start_menu_shortcuts();
            if let Ok(mut list) = bg_entries.lock() {
                let mut existing: HashSet<String> =
                    list.iter().map(|e| e.name.to_ascii_lowercase()).collect();
                for item in scanned {
                    if existing.insert(item.name.to_ascii_lowercase()) {
                        list.push(item);
                    }
                }
                list.sort_by(|a, b| {
                    b.is_pinned
                        .cmp(&a.is_pinned)
                        .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
                });
            }
        });

        let recent = load_recent();
        Self {
            entries,
            recent,
            icon_cache: HashMap::new(),
        }
    }

    pub fn snapshot(&self) -> Vec<AppEntry> {
        self.entries
            .lock()
            .map(|v| v.clone())
            .unwrap_or_default()
    }

    pub fn pinned_entries(&self) -> Vec<AppEntry> {
        self.snapshot()
            .into_iter()
            .filter(|e| e.is_pinned)
            .collect()
    }

    pub fn recent_entries(&self, limit: usize) -> Vec<AppEntry> {
        let all = self.snapshot();
        let mut out = Vec::new();
        for name in &self.recent {
            if let Some(found) = all
                .iter()
                .find(|e| e.name.eq_ignore_ascii_case(name) || e.target.eq_ignore_ascii_case(name))
            {
                out.push(found.clone());
                if out.len() >= limit {
                    break;
                }
            }
        }
        if out.is_empty() {
            out = all.into_iter().take(limit).collect();
        }
        out
    }

    pub fn record_launch(&mut self, name: &str) {
        self.recent.retain(|x| !x.eq_ignore_ascii_case(name));
        self.recent.insert(0, name.to_string());
        self.recent.truncate(12);
        save_recent(&self.recent);
    }

    pub fn search(&self, query: &str, limit: usize) -> Vec<AppEntry> {
        let q = query.trim();
        if q.is_empty() {
            return self.recent_entries(limit);
        }
        let all = self.snapshot();
        let mut scored: Vec<(i32, AppEntry)> = all
            .into_iter()
            .filter_map(|e| {
                let s = fuzzy_score(q, &e.name)
                    .max(fuzzy_score(q, &e.subtitle) - 18)
                    + if e.is_pinned { 8 } else { 0 };
                if s > 0 {
                    Some((s, e))
                } else {
                    None
                }
            })
            .collect();
        scored.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| a.1.name.to_ascii_lowercase().cmp(&b.1.name.to_ascii_lowercase()))
        });
        scored.into_iter().take(limit).map(|(_, e)| e).collect()
    }

    pub fn get_icon(&mut self, target: &str) -> Option<&RawIcon> {
        if !self.icon_cache.contains_key(target) {
            let extracted = if target.starts_with("ms-settings:")
                || target.starts_with("action:")
                || target.starts_with("https://")
            {
                None
            } else {
                extract_icon(target, 48)
            };
            self.icon_cache.insert(target.to_string(), extracted);
        }
        self.icon_cache.get(target).and_then(|o| o.as_ref())
    }
}

fn builtin_entries() -> Vec<AppEntry> {
    let user_profile = std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\".to_string());
    let specs = [
        ("Windows Settings", "System settings", "ms-settings:"),
        ("File Explorer", "Browse files and folders", "explorer.exe"),
        ("Task Manager", "Monitor processes and performance", "taskmgr.exe"),
        ("Calculator", "Standard & scientific calculator", "calc.exe"),
        ("Notepad", "Quick plain text editor", "notepad.exe"),
        ("Paint", "Drawing and image editor", "mspaint.exe"),
        ("Snipping Tool", "Screen capture utility", "ms-screenclip:"),
        ("Downloads", "Open Downloads folder", ""),
        ("Documents", "Open Documents folder", ""),
        ("Lock PC", "Lock Windows session", "action:lock"),
        ("Restart PC", "Reboot computer", "action:restart"),
        ("Shut Down", "Power off computer", "action:shutdown"),
    ];

    specs
        .into_iter()
        .map(|(name, sub, tgt)| {
            let target = if name == "Downloads" {
                format!("{}\\Downloads", user_profile)
            } else if name == "Documents" {
                format!("{}\\Documents", user_profile)
            } else {
                tgt.to_string()
            };
            AppEntry {
                id: format!("sys:{}", name.to_ascii_lowercase()),
                name: name.to_string(),
                subtitle: sub.to_string(),
                target,
                is_pinned: false,
                is_system: true,
            }
        })
        .collect()
}

fn scan_start_menu_shortcuts() -> Vec<AppEntry> {
    let mut roots = Vec::new();
    if let Some(pd) = std::env::var_os("ProgramData") {
        roots.push(
            PathBuf::from(pd)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs"),
        );
    }
    if let Some(ad) = std::env::var_os("APPDATA") {
        roots.push(
            PathBuf::from(ad)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs"),
        );
    }

    let mut out = Vec::new();
    for root in roots {
        walk_links(&root, &mut out, 0);
    }
    out
}

fn walk_links(dir: &Path, out: &mut Vec<AppEntry>, depth: usize) {
    if depth > 4 {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else { return };
    for entry in rd.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk_links(&path, out, depth + 1);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("lnk"))
            == Some(true)
        {
            let name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let lower = name.to_ascii_lowercase();
            if name.is_empty()
                || lower.contains("uninstall")
                || lower.contains("readme")
                || lower.contains("help")
                || lower.contains("manual")
                || lower.contains("license")
            {
                continue;
            }
            let target = path.to_string_lossy().to_string();
            out.push(AppEntry {
                id: format!("lnk:{}", lower),
                name,
                subtitle: "Application".to_string(),
                target,
                is_pinned: false,
                is_system: false,
            });
        }
    }
}

fn recent_path() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("OpenTaskbar")
        .join("recent_launches.json")
}

fn load_recent() -> Vec<String> {
    let Ok(raw) = fs::read_to_string(recent_path()) else {
        return Vec::new();
    };
    let clean = raw.trim_start_matches('\u{feff}');
    if let Ok(v) = serde_json::from_str::<Vec<String>>(clean) {
        return v;
    }
    if let Ok(f) = serde_json::from_str::<RecentFile>(clean) {
        return f.recent;
    }
    Vec::new()
}

fn save_recent(recent: &[String]) {
    let path = recent_path();
    if let Some(p) = path.parent() {
        let _ = fs::create_dir_all(p);
    }
    if let Ok(json) = serde_json::to_string_pretty(recent) {
        let _ = fs::write(path, json);
    }
}

pub fn fuzzy_score(query: &str, candidate: &str) -> i32 {
    let q = query.trim().to_ascii_lowercase();
    let c = candidate.to_ascii_lowercase();
    if q.is_empty() || c.is_empty() {
        return 0;
    }
    if c == q {
        return 100;
    }
    if c.starts_with(&q) {
        return 85;
    }
    for word in c.split(|ch: char| !ch.is_alphanumeric()) {
        if word.starts_with(&q) {
            return 72;
        }
    }
    if c.contains(&q) {
        return 54;
    }
    // Ordered subsequence check
    let mut qi = q.chars();
    let mut cur = qi.next();
    for ch in c.chars() {
        if Some(ch) == cur {
            cur = qi.next();
            if cur.is_none() {
                return 32;
            }
        }
    }
    0
}

/// Safe pure-Rust arithmetic evaluator for Spotlight (`+ - * / % ( )` and decimals).
/// Returns `Some(formatted_result)` only when the input actually contains an operator.
pub fn evaluate_math(expr: &str) -> Option<String> {
    let s = expr.trim();
    if s.len() < 3 || s.len() > 80 {
        return None;
    }
    let has_op = s.chars().any(|c| matches!(c, '+' | '-' | '*' | '/' | '%' | 'x' | 'X'));
    let has_digit = s.chars().any(|c| c.is_ascii_digit());
    if !has_op || !has_digit {
        return None;
    }
    // Reject anything outside math characters
    if !s.chars().all(|c| {
        c.is_ascii_digit()
            || matches!(c, '+' | '-' | '*' | '/' | '%' | '(' | ')' | '.' | ' ' | 'x' | 'X')
    }) {
        return None;
    }
    let normalized = s.replace(['x', 'X'], "*");
    let mut parser = MathParser {
        bytes: normalized.as_bytes(),
        pos: 0,
    };
    let val = parser.parse_expr()?;
    parser.skip_ws();
    if parser.pos != parser.bytes.len() || !val.is_finite() {
        return None;
    }
    if (val - val.round()).abs() < 1e-9 && val.abs() < 1e15 {
        Some(format!("{}", val.round() as i64))
    } else {
        let s = format!("{:.6}", val);
        Some(s.trim_end_matches('0').trim_end_matches('.').to_string())
    }
}

struct MathParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> MathParser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn parse_expr(&mut self) -> Option<f64> {
        let mut left = self.parse_term()?;
        loop {
            match self.peek() {
                Some(b'+') => {
                    self.pos += 1;
                    left += self.parse_term()?;
                }
                Some(b'-') => {
                    self.pos += 1;
                    left -= self.parse_term()?;
                }
                _ => break,
            }
        }
        Some(left)
    }

    fn parse_term(&mut self) -> Option<f64> {
        let mut left = self.parse_unary()?;
        loop {
            match self.peek() {
                Some(b'*') => {
                    self.pos += 1;
                    left *= self.parse_unary()?;
                }
                Some(b'/') => {
                    self.pos += 1;
                    let r = self.parse_unary()?;
                    if r.abs() < 1e-15 {
                        return None;
                    }
                    left /= r;
                }
                Some(b'%') => {
                    self.pos += 1;
                    let r = self.parse_unary()?;
                    if r.abs() < 1e-15 {
                        return None;
                    }
                    left %= r;
                }
                _ => break,
            }
        }
        Some(left)
    }

    fn parse_unary(&mut self) -> Option<f64> {
        match self.peek() {
            Some(b'-') => {
                self.pos += 1;
                Some(-self.parse_unary()?)
            }
            Some(b'+') => {
                self.pos += 1;
                self.parse_unary()
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Option<f64> {
        if self.peek() == Some(b'(') {
            self.pos += 1;
            let val = self.parse_expr()?;
            if self.peek() != Some(b')') {
                return None;
            }
            self.pos += 1;
            return Some(val);
        }
        self.skip_ws();
        let start = self.pos;
        let mut dot = false;
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b.is_ascii_digit() {
                self.pos += 1;
            } else if b == b'.' && !dot {
                dot = true;
                self.pos += 1;
            } else {
                break;
            }
        }
        if self.pos == start {
            return None;
        }
        std::str::from_utf8(&self.bytes[start..self.pos])
            .ok()?
            .parse::<f64>()
            .ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_spotlight_math_safely() {
        assert_eq!(evaluate_math("2 + 2"), Some("4".into()));
        assert_eq!(evaluate_math("(1366 * 2) + 48 / 4"), Some("2744".into()));
        assert_eq!(evaluate_math("10 / 4"), Some("2.5".into()));
        assert_eq!(evaluate_math("10 / 0"), None);
        assert_eq!(evaluate_math("spotify"), None);
    }

    #[test]
    fn fuzzy_matcher_ranks_prefix_above_subsequence() {
        assert!(fuzzy_score("spo", "Spotify") > fuzzy_score("sft", "Spotify"));
        assert_eq!(fuzzy_score("discord", "Discord"), 100);
        assert_eq!(fuzzy_score("xyz", "Spotify"), 0);
    }
}
