use crate::config::AppConfig;
use crate::gfx::dcomp::{
    apply_dwm_acrylic, point_in_rect, rect_f, CompositionSurface, FontWeight, GfxContext,
    SurfaceRole, TextAlign, ThemeTokens,
};
use crate::i18n::{tr, tr_fmt};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Instant;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::DirectWrite::{
    IDWriteFactory, IDWriteTextFormat, DWRITE_TEXT_METRICS,
};
use windows::Win32::System::SystemInformation::GetLocalTime;

pub const CLOCK_W: u32 = 556;
pub const CLOCK_H: u32 = 356;

const MAX_NOTE_CHARS: usize = 64;
const MAX_VISIBLE_NOTES: usize = 5;
const CARET_BLINK_MS: u128 = 530;
const INPUT_TEXT_WIDTH: f32 = 130.0;
const CARET_RESERVE_PX: f32 = 3.0;
const RIGHT_PANE_X: f32 = 356.0;
const RIGHT_PANE_W: f32 = 184.0;

const PLATINUM_FILL: (f32, f32, f32, f32) = (0.90, 0.91, 0.94, 0.96);
const PLATINUM_BADGE: (f32, f32, f32, f32) = (0.92, 0.93, 0.96, 0.96);
const PLATINUM_ACTIVE: (f32, f32, f32, f32) = (0.92, 0.93, 0.96, 0.98);
const OBSIDIAN_INK: (f32, f32, f32, f32) = (0.06, 0.07, 0.09, 1.0);
const NOTE_PALETTE: [(f32, f32, f32, f32); 5] = [
    PLATINUM_FILL,            // brushed platinum
    (0.92, 0.76, 0.44, 0.92), // muted gold
    (0.90, 0.54, 0.56, 0.92), // muted rose
    (0.56, 0.80, 0.72, 0.92), // muted sage
    (0.74, 0.68, 0.90, 0.92), // muted lavender
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CalAction {
    PrevMonth,
    NextMonth,
    JumpToday,
    SelectDate(i32, u32, u32),
    DeleteNote(usize),
    FocusInput,
    AddNote,
}

fn input_bar_rects() -> (D2D_RECT_F, D2D_RECT_F) {
    let input_r = rect_f(RIGHT_PANE_X, 306.0, 152.0, 30.0);
    let add_r = rect_f(RIGHT_PANE_X + 158.0, 308.0, 26.0, 26.0);
    (input_r, add_r)
}

#[derive(Debug, Default, Clone)]
struct CalendarNotesStore {
    path: PathBuf,
    by_date: HashMap<String, Vec<String>>,
    load_failed: bool,
    last_error: Option<String>,
}

impl CalendarNotesStore {
    fn default_path() -> PathBuf {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."))
            .join("ChalzDock")
            .join("calendar_notes.json")
    }

    fn load_default() -> Self {
        Self::load_from(Self::default_path())
    }

    fn load_from(path: PathBuf) -> Self {
        match std::fs::read_to_string(&path) {
            Ok(raw) => match serde_json::from_str::<HashMap<String, Vec<String>>>(&raw) {
                Ok(by_date) => Self {
                    path,
                    by_date,
                    load_failed: false,
                    last_error: None,
                },
                Err(e) => Self {
                    path,
                    by_date: HashMap::new(),
                    load_failed: true,
                    last_error: Some(format!("Corrupt notes file: {e}")),
                },
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self {
                path,
                by_date: HashMap::new(),
                load_failed: false,
                last_error: None,
            },
            Err(e) => Self {
                path,
                by_date: HashMap::new(),
                load_failed: true,
                last_error: Some(format!("Could not read notes: {e}")),
            },
        }
    }

    fn save_map_atomic(
        path: &std::path::Path,
        map: &HashMap<String, Vec<String>>,
    ) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(map).map_err(std::io::Error::other)?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, json)?;
        if let Err(err) = std::fs::rename(&tmp, path) {
            let _ = std::fs::remove_file(&tmp);
            return Err(err);
        }
        Ok(())
    }

    #[cfg(test)]
    fn save_atomic(&self) -> std::io::Result<()> {
        if self.load_failed {
            return Err(std::io::Error::other(
                "refusing to overwrite unreadable notes file",
            ));
        }
        Self::save_map_atomic(&self.path, &self.by_date)
    }

    fn notes_for(&self, y: i32, m: u32, d: u32) -> &[String] {
        let key = date_key(y, m, d);
        self.by_date.get(&key).map(|v| v.as_slice()).unwrap_or(&[])
    }

    fn add_note(&mut self, y: i32, m: u32, d: u32, text: &str) -> Result<bool, String> {
        let trimmed: String = text.trim().chars().take(MAX_NOTE_CHARS).collect();
        if trimmed.is_empty() {
            return Ok(false);
        }
        if self.load_failed {
            let msg = "Could not save note".to_string();
            self.last_error = Some(msg.clone());
            return Err(msg);
        }
        let mut candidate = self.by_date.clone();
        let key = date_key(y, m, d);
        candidate.entry(key).or_default().push(trimmed);
        if let Err(err) = Self::save_map_atomic(&self.path, &candidate) {
            let msg = format!("Could not save note: {err}");
            self.last_error = Some(msg.clone());
            return Err(msg);
        }
        self.by_date = candidate;
        self.last_error = None;
        Ok(true)
    }

    fn delete_note(&mut self, y: i32, m: u32, d: u32, idx: usize) -> Result<bool, String> {
        if self.load_failed {
            let msg = "Could not save note".to_string();
            self.last_error = Some(msg.clone());
            return Err(msg);
        }
        let key = date_key(y, m, d);
        let Some(existing) = self.by_date.get(&key) else {
            return Ok(false);
        };
        if idx >= existing.len() {
            return Ok(false);
        }
        let mut candidate = self.by_date.clone();
        if let Some(list) = candidate.get_mut(&key) {
            list.remove(idx);
            if list.is_empty() {
                candidate.remove(&key);
            }
        }
        if let Err(err) = Self::save_map_atomic(&self.path, &candidate) {
            let msg = format!("Could not save note: {err}");
            self.last_error = Some(msg.clone());
            return Err(msg);
        }
        self.by_date = candidate;
        self.last_error = None;
        Ok(true)
    }
}

struct ClockPopupState {
    view_year: i32,
    view_month: u32, // 1..=12
    selected_date: (i32, u32, u32),
    draft: String,
    window_active: bool,
    input_focused: bool,
    caret_epoch: Instant,
    notes: CalendarNotesStore,
    notes_scroll: usize,
    error_msg: Option<String>,
    hits: Vec<(D2D_RECT_F, CalAction)>,
}

impl ClockPopupState {
    fn new(today: (i32, u32, u32), notes: CalendarNotesStore) -> Self {
        let error_msg = notes
            .load_failed
            .then(|| tr("popup.clock.read_error").to_string());
        Self {
            view_year: today.0,
            view_month: today.1,
            selected_date: today,
            draft: String::new(),
            window_active: true,
            input_focused: true,
            caret_epoch: Instant::now(),
            notes,
            notes_scroll: 0,
            error_msg,
            hits: Vec::new(),
        }
    }

    fn is_input_focused(&self) -> bool {
        self.window_active && self.input_focused
    }

    fn caret_blink_visible_at(&self, elapsed_ms: u128) -> bool {
        self.is_input_focused() && ((elapsed_ms / CARET_BLINK_MS) & 1 == 0)
    }

    fn caret_blink_visible(&self) -> bool {
        self.caret_blink_visible_at(self.caret_epoch.elapsed().as_millis())
    }

    fn set_window_active(&mut self, active: bool) -> bool {
        let changed = self.window_active != active;
        self.window_active = active;
        if active && self.input_focused {
            self.caret_epoch = Instant::now();
        }
        changed
    }

    fn set_input_focused(&mut self, focused: bool) -> bool {
        let changed = self.input_focused != focused;
        self.input_focused = focused;
        if focused {
            self.caret_epoch = Instant::now();
        }
        changed
    }

    fn reset_to_date(&mut self, today: (i32, u32, u32)) {
        self.view_year = today.0;
        self.view_month = today.1;
        self.selected_date = today;
        self.draft.clear();
        self.notes_scroll = 0;
        self.input_focused = true;
        self.caret_epoch = Instant::now();
        if !self.notes.load_failed {
            self.error_msg = None;
        }
    }

    fn on_wheel(&mut self, delta: i32) -> bool {
        let (sy, sm, sd) = self.selected_date;
        let total = self.notes.notes_for(sy, sm, sd).len();
        let max_scroll = total.saturating_sub(MAX_VISIBLE_NOTES);
        if max_scroll == 0 {
            return false;
        }
        let prev = self.notes_scroll.min(max_scroll);
        if delta < 0 {
            self.notes_scroll = (prev + 1).min(max_scroll);
        } else if delta > 0 {
            self.notes_scroll = prev.saturating_sub(1);
        }
        self.notes_scroll != prev
    }

    fn on_click(&mut self, x: f32, y: f32, today: (i32, u32, u32)) -> bool {
        let hit = self
            .hits
            .iter()
            .rev()
            .find(|(r, _)| point_in_rect(x, y, *r))
            .map(|(_, act)| *act);

        let Some(act) = hit else {
            return self.set_input_focused(false);
        };

        match act {
            CalAction::FocusInput => {
                self.input_focused = true;
                self.caret_epoch = Instant::now();
                true
            }
            CalAction::PrevMonth => {
                self.input_focused = false;
                let (py, pm) = prev_month(self.view_year, self.view_month);
                self.view_year = py;
                self.view_month = pm;
                true
            }
            CalAction::NextMonth => {
                self.input_focused = false;
                let (ny, nm) = next_month(self.view_year, self.view_month);
                self.view_year = ny;
                self.view_month = nm;
                true
            }
            CalAction::JumpToday => {
                self.reset_to_date(today);
                self.input_focused = false;
                true
            }
            CalAction::SelectDate(y, m, d) => {
                self.input_focused = false;
                self.view_year = y;
                self.view_month = m;
                self.selected_date = (y, m, d);
                self.notes_scroll = 0;
                if !self.notes.load_failed {
                    self.error_msg = None;
                }
                true
            }
            CalAction::DeleteNote(idx) => {
                let (sy, sm, sd) = self.selected_date;
                match self.notes.delete_note(sy, sm, sd, idx) {
                    Ok(true) => {
                        let new_len = self.notes.notes_for(sy, sm, sd).len();
                        let max_scroll = new_len.saturating_sub(MAX_VISIBLE_NOTES);
                        self.notes_scroll = self.notes_scroll.min(max_scroll);
                        self.error_msg = None;
                        true
                    }
                    Ok(false) => false,
                    Err(_) => {
                        self.error_msg = Some(tr("popup.clock.save_error").to_string());
                        true
                    }
                }
            }
            CalAction::AddNote => self.on_enter(),
        }
    }

    fn on_char(&mut self, ch: char) -> bool {
        match ch {
            '\r' | '\n' => self.on_enter(),
            '\x08' => {
                let focus_changed = self.set_input_focused(true);
                let popped = self.draft.pop().is_some();
                if popped && !self.notes.load_failed {
                    self.error_msg = None;
                }
                popped || focus_changed
            }
            c if !c.is_control() => {
                let focus_changed = self.set_input_focused(true);
                let pushed = if self.draft.chars().count() < MAX_NOTE_CHARS {
                    self.draft.push(c);
                    true
                } else {
                    false
                };
                if pushed && !self.notes.load_failed {
                    self.error_msg = None;
                }
                pushed || focus_changed
            }
            _ => false,
        }
    }

    fn on_enter(&mut self) -> bool {
        self.caret_epoch = Instant::now();
        let (sy, sm, sd) = self.selected_date;
        match self.notes.add_note(sy, sm, sd, &self.draft) {
            Ok(true) => {
                self.draft.clear();
                self.error_msg = None;
                let total = self.notes.notes_for(sy, sm, sd).len();
                self.notes_scroll = total.saturating_sub(MAX_VISIBLE_NOTES);
                true
            }
            Ok(false) => false,
            Err(_) => {
                self.error_msg = Some(tr("popup.clock.save_error").to_string());
                true
            }
        }
    }
}

pub struct ClockPopupView {
    pub visible: bool,
    pub surface: CompositionSurface,
    pub w: f32,
    pub h: f32,
    state: ClockPopupState,
    mouse_pos: Option<(f32, f32)>,
    dwrite: IDWriteFactory,
    fmt_month: IDWriteTextFormat,
    fmt_btn: IDWriteTextFormat,
    fmt_day_hdr: IDWriteTextFormat,
    fmt_day: IDWriteTextFormat,
    fmt_day_bold: IDWriteTextFormat,
    fmt_time: IDWriteTextFormat,
    fmt_sec: IDWriteTextFormat,
    fmt_sel_date: IDWriteTextFormat,
    fmt_count: IDWriteTextFormat,
    fmt_note: IDWriteTextFormat,
    fmt_empty: IDWriteTextFormat,
    fmt_input: IDWriteTextFormat,
}

impl ClockPopupView {
    pub fn new(
        gfx: &GfxContext,
        hwnd: HWND,
        dpi_scale: f32,
        acrylic: bool,
    ) -> windows::core::Result<Self> {
        let pw = (CLOCK_W as f32 * dpi_scale).round() as u32;
        let ph = (CLOCK_H as f32 * dpi_scale).round() as u32;
        let surface = CompositionSurface::new(gfx, hwnd, pw, ph, dpi_scale)?;
        if acrylic {
            apply_dwm_acrylic(hwnd, true);
        }
        let st = unsafe { GetLocalTime() };
        let today = (st.wYear as i32, st.wMonth as u32, st.wDay as u32);
        let state = ClockPopupState::new(today, CalendarNotesStore::load_default());

        Ok(Self {
            visible: false,
            surface,
            w: CLOCK_W as f32,
            h: CLOCK_H as f32,
            state,
            mouse_pos: None,
            dwrite: gfx.dwrite.clone(),
            fmt_month: gfx.create_text_format(15.0, FontWeight::SemiBold, TextAlign::Left, false)?,
            fmt_btn: gfx.create_text_format(11.0, FontWeight::SemiBold, TextAlign::Center, false)?,
            fmt_day_hdr: gfx.create_text_format(
                10.0,
                FontWeight::SemiBold,
                TextAlign::Center,
                false,
            )?,
            fmt_day: gfx.create_text_format(12.0, FontWeight::Normal, TextAlign::Center, false)?,
            fmt_day_bold: gfx.create_text_format(
                12.0,
                FontWeight::SemiBold,
                TextAlign::Center,
                false,
            )?,
            fmt_time: gfx.create_text_format(22.0, FontWeight::SemiBold, TextAlign::Left, false)?,
            fmt_sec: gfx.create_text_format(12.0, FontWeight::Normal, TextAlign::Right, false)?,
            fmt_sel_date: gfx.create_text_format(
                12.5,
                FontWeight::SemiBold,
                TextAlign::Left,
                false,
            )?,
            fmt_count: gfx.create_text_format(11.0, FontWeight::Normal, TextAlign::Right, false)?,
            fmt_note: gfx.create_text_format(12.0, FontWeight::Normal, TextAlign::Left, false)?,
            fmt_empty: gfx.create_text_format(
                12.0,
                FontWeight::Normal,
                TextAlign::Center,
                false,
            )?,
            fmt_input: gfx.create_text_format(11.5, FontWeight::Normal, TextAlign::Left, false)?,
        })
    }

    pub fn is_input_focused(&self) -> bool {
        self.state.is_input_focused()
    }

    pub fn caret_blink_visible(&self) -> bool {
        self.state.caret_blink_visible()
    }

    pub fn set_window_active(&mut self, active: bool) -> bool {
        self.state.set_window_active(active)
    }

    pub fn set_input_focused(&mut self, focused: bool) -> bool {
        self.state.set_input_focused(focused)
    }

    pub fn reset_to_today(&mut self) {
        let st = unsafe { GetLocalTime() };
        let today = (st.wYear as i32, st.wMonth as u32, st.wDay as u32);
        self.state.reset_to_date(today);
        let _ = self.set_input_focused(true);
    }

    pub fn set_mouse(&mut self, pos: Option<(f32, f32)>) {
        self.mouse_pos = pos;
    }

    pub fn on_wheel(&mut self, delta: i32) -> bool {
        self.state.on_wheel(delta)
    }

    pub fn on_click(&mut self, x: f32, y: f32) -> bool {
        let st = unsafe { GetLocalTime() };
        let today = (st.wYear as i32, st.wMonth as u32, st.wDay as u32);
        self.state.on_click(x, y, today)
    }

    pub fn on_char(&mut self, ch: char) -> bool {
        self.state.on_char(ch)
    }

    pub fn on_enter(&mut self) -> bool {
        self.state.on_enter()
    }

    pub fn render(&mut self, cfg: &AppConfig) {
        let st = unsafe { GetLocalTime() };
        let today_y = st.wYear as i32;
        let today_m = st.wMonth as u32;
        let today_d = st.wDay as u32;
        let today_dow_mon = (st.wDayOfWeek as u32 + 6) % 7; // 0 = Mon .. 6 = Sun

        let ampm = if st.wHour >= 12 { "PM" } else { "AM" };
        let h12 = match st.wHour % 12 {
            0 => 12,
            h => h,
        };
        let time_main = format!("{}:{:02} {}", h12, st.wMinute, ampm);
        let time_sec = format!(":{:02}", st.wSecond);

        self.state.hits.clear();
        self.surface.begin_draw();

        let tokens = ThemeTokens::from_config(cfg);
        let alpha = if cfg.acrylic_backdrop {
            0.20
        } else {
            cfg.dock_opacity.clamp(0.42, 0.90)
        };
        let radius = if cfg.acrylic_backdrop { 10.0 } else { 16.0 };
        self.surface.draw_themed_glass(
            cfg,
            SurfaceRole::DenseOverlay,
            rect_f(0.0, 0.0, self.w, self.h),
            radius,
            alpha,
            false,
        );

        // =====================================================================
        // LEFT PANE (x: 16..336, width 320px) — Tactile Month Calendar
        // =====================================================================
        let grid_x = 24.0;
        let tile_w = 40.0;
        let tile_h = 33.0;
        let tile_gap = 3.5;
        let grid_right = grid_x + 7.0 * tile_w + 6.0 * tile_gap; // 325.0

        // Month & year title
        let m_title = format!(
            "{} {}",
            month_name(self.state.view_month as usize),
            self.state.view_year
        );
        self.surface.draw_text_themed(
            cfg,
            &m_title,
            &self.fmt_month,
            rect_f(grid_x, 20.0, 178.0, 28.0),
            tokens.text_primary,
        );

        // Header controls: sleek "Today" pill + 26x26 circular vector < and > buttons
        let next_btn = rect_f(grid_right - 26.0, 21.0, 26.0, 26.0);
        let prev_btn = rect_f(next_btn.left - 32.0, 21.0, 26.0, 26.0);
        let today_btn = rect_f(prev_btn.left - 56.0, 21.0, 50.0, 26.0);

        let today_hov = self.is_hovered(today_btn);
        let viewing_today = self.state.view_year == today_y
            && self.state.view_month == today_m
            && self.state.selected_date == (today_y, today_m, today_d);
        self.surface
            .fill_rounded_rect(today_btn, 13.0, (0.04, 0.045, 0.06, 0.36));
        if today_hov {
            self.surface
                .fill_rounded_rect(today_btn, 13.0, (1.0, 1.0, 1.0, 0.20));
        } else if !viewing_today {
            self.surface
                .fill_rounded_rect(today_btn, 13.0, (1.0, 1.0, 1.0, 0.14));
        }
        self.surface.stroke_rounded_rect(
            today_btn,
            13.0,
            0.9,
            if today_hov {
                (1.0, 1.0, 1.0, 0.34)
            } else if !viewing_today {
                (0.92, 0.93, 0.96, 0.42)
            } else {
                (1.0, 1.0, 1.0, 0.12)
            },
        );
        self.surface.draw_text(
            tr("popup.clock.today"),
            &self.fmt_btn,
            today_btn,
            if !viewing_today || today_hov {
                (0.97, 0.98, 1.0, 0.98)
            } else {
                (0.90, 0.92, 0.96, 0.94)
            },
        );
        self.state.hits.push((today_btn, CalAction::JumpToday));

        for (btn, is_prev, act) in [
            (prev_btn, true, CalAction::PrevMonth),
            (next_btn, false, CalAction::NextMonth),
        ] {
            let hov = self.is_hovered(btn);
            let cx = (btn.left + btn.right) * 0.5;
            let cy = (btn.top + btn.bottom) * 0.5;
            self.surface
                .fill_ellipse(cx, cy, 13.0, 13.0, (0.04, 0.045, 0.06, 0.36));
            if hov {
                self.surface
                    .fill_ellipse(cx, cy, 13.0, 13.0, (1.0, 1.0, 1.0, 0.18));
            }
            self.surface.stroke_ellipse(
                cx,
                cy,
                12.5,
                12.5,
                0.9,
                if hov {
                    (1.0, 1.0, 1.0, 0.30)
                } else {
                    (1.0, 1.0, 1.0, 0.12)
                },
            );
            let ink = if hov {
                (1.0, 1.0, 1.0, 0.98)
            } else {
                (0.90, 0.92, 0.96, 0.95)
            };
            if is_prev {
                self.surface
                    .draw_line(cx + 2.0, cy - 4.0, cx - 2.2, cy, 1.6, ink);
                self.surface
                    .draw_line(cx - 2.2, cy, cx + 2.0, cy + 4.0, 1.6, ink);
            } else {
                self.surface
                    .draw_line(cx - 2.0, cy - 4.0, cx + 2.2, cy, 1.6, ink);
                self.surface
                    .draw_line(cx + 2.2, cy, cx - 2.0, cy + 4.0, 1.6, ink);
            }
            self.state.hits.push((btn, act));
        }

        // Weekday header strip (Monday-first; highlights today's column when viewing current month)
        let wd_y = 66.0;
        let is_cur_month = self.state.view_year == today_y && self.state.view_month == today_m;
        for (col, label) in ["MON", "TUE", "WED", "THU", "FRI", "SAT", "SUN"]
            .iter()
            .enumerate()
        {
            let cx = grid_x + col as f32 * (tile_w + tile_gap);
            let hdr_r = rect_f(cx, wd_y, tile_w, 22.0);
            let highlight = is_cur_month && col as u32 == today_dow_mon;
            if highlight {
                let pill_r = rect_f(cx + 2.0, wd_y + 1.0, tile_w - 4.0, 20.0);
                self.surface
                    .fill_rounded_rect(pill_r, 10.0, (0.04, 0.045, 0.06, 0.30));
                self.surface
                    .fill_rounded_rect(pill_r, 10.0, (1.0, 1.0, 1.0, 0.14));
                self.surface
                    .stroke_rounded_rect(pill_r, 10.0, 0.85, (1.0, 1.0, 1.0, 0.24));
            }
            self.surface.draw_text(
                label,
                &self.fmt_day_hdr,
                hdr_r,
                if highlight {
                    (0.961, 0.969, 0.984, 1.0) // #F5F7FB
                } else {
                    (0.80, 0.84, 0.90, 0.90)
                },
            );
        }

        // Tactile 6×7 calendar grid (40×33 squircles, 3.5px gap, radius 9.0)
        let grid_y = 100.0;
        let first_dow_mon = (day_of_week(self.state.view_year, self.state.view_month, 1) + 6) % 7;
        let dim = days_in_month(self.state.view_year, self.state.view_month);
        let (prev_y, prev_m) = prev_month(self.state.view_year, self.state.view_month);
        let (next_y, next_m) = next_month(self.state.view_year, self.state.view_month);
        let prev_dim = days_in_month(prev_y, prev_m);

        for slot in 0..42u32 {
            let row = slot / 7;
            let col = slot % 7;
            let tx = grid_x + col as f32 * (tile_w + tile_gap);
            let ty = grid_y + row as f32 * (tile_h + tile_gap);
            let cell_r = rect_f(tx, ty, tile_w, tile_h);

            let (slot_y, slot_m, slot_d, in_month) = if slot < first_dow_mon {
                (prev_y, prev_m, prev_dim - (first_dow_mon - 1 - slot), false)
            } else if slot - first_dow_mon < dim {
                (
                    self.state.view_year,
                    self.state.view_month,
                    slot - first_dow_mon + 1,
                    true,
                )
            } else {
                (next_y, next_m, slot - first_dow_mon - dim + 1, false)
            };

            let is_today = slot_y == today_y && slot_m == today_m && slot_d == today_d;
            let is_selected = (slot_y, slot_m, slot_d) == self.state.selected_date;
            let hov = self.is_hovered(cell_r);

            // Subtle translucent glass fill so wallpaper stays clear and numerals stay crisp
            if tokens.is_liquid && (in_month || is_selected) {
                self.surface.draw_themed_card(cfg, cell_r, 9.0, hov);
                if is_selected {
                    self.surface
                        .stroke_rounded_rect(cell_r, 9.0, 1.35, (1.0, 1.0, 1.0, 0.90));
                }
            } else {
                let base_fill = if in_month || is_selected {
                    (0.04, 0.045, 0.06, 0.22)
                } else {
                    (0.04, 0.045, 0.06, 0.10)
                };
                self.surface.fill_rounded_rect(cell_r, 9.0, base_fill);

                // Raised brushed-platinum sheen for selected or hovered tiles
                if is_selected {
                    self.surface.fill_rounded_rect(
                        cell_r,
                        9.0,
                        if hov {
                            (1.0, 1.0, 1.0, 0.19)
                        } else {
                            (1.0, 1.0, 1.0, 0.14)
                        },
                    );
                } else if hov {
                    self.surface
                        .fill_rounded_rect(cell_r, 9.0, (1.0, 1.0, 1.0, 0.10));
                }

                // Tile border
                if is_selected {
                    self.surface
                        .stroke_rounded_rect(cell_r, 9.0, 1.3, (0.92, 0.93, 0.96, 0.82));
                } else if hov {
                    self.surface
                        .stroke_rounded_rect(cell_r, 9.0, 0.9, (1.0, 1.0, 1.0, 0.22));
                } else if in_month {
                    self.surface
                        .stroke_rounded_rect(cell_r, 9.0, 0.8, (1.0, 1.0, 1.0, 0.12));
                }
            }

            // Today brushed-platinum circular badge behind numeral
            let num_rect = rect_f(tx, ty + 1.0, tile_w, 22.0);
            if is_today {
                self.surface.fill_ellipse(
                    tx + tile_w * 0.5,
                    ty + 12.0,
                    9.8,
                    9.8,
                    PLATINUM_BADGE,
                );
            }

            let txt_col = if is_today {
                OBSIDIAN_INK
            } else if is_selected {
                (0.98, 0.99, 1.0, 1.0)
            } else if in_month {
                (0.973, 0.980, 1.0, 1.0) // #F8FAFF
            } else {
                (0.86, 0.90, 0.96, 0.84)
            };

            self.surface.draw_text(
                &slot_d.to_string(),
                if is_today || is_selected {
                    &self.fmt_day_bold
                } else {
                    &self.fmt_day
                },
                num_rect,
                txt_col,
            );

            // Up to 3 crisp note indicator dots along bottom of tile
            let note_count = self
                .state
                .notes
                .notes_for(slot_y, slot_m, slot_d)
                .len()
                .min(3);
            if note_count > 0 {
                let dot_step = 6.2;
                let total_w = (note_count - 1) as f32 * dot_step;
                let start_x = tx + tile_w * 0.5 - total_w * 0.5;
                let dot_y = ty + tile_h - 4.5;
                let alpha_mul = if in_month { 1.0 } else { 0.68 };
                for (i, c) in NOTE_PALETTE.iter().enumerate().take(note_count) {
                    self.surface.fill_ellipse(
                        start_x + i as f32 * dot_step,
                        dot_y,
                        2.0,
                        2.0,
                        (c.0, c.1, c.2, c.3 * alpha_mul),
                    );
                }
            }

            self.state
                .hits
                .push((cell_r, CalAction::SelectDate(slot_y, slot_m, slot_d)));
        }

        // =====================================================================
        // VERTICAL HAIRLINE DIVIDER (x = 344.0)
        // =====================================================================
        self.surface
            .draw_line(344.0, 18.0, 344.0, self.h - 18.0, 1.0, tokens.divider);

        // =====================================================================
        // RIGHT PANE (x: 356..540, width 184px) — Live Clock + Day Notes/Agenda
        // =====================================================================
        let rx = RIGHT_PANE_X;
        let rw = RIGHT_PANE_W;

        // Live digital clock block
        self.surface.draw_text_themed(
            cfg,
            &time_main,
            &self.fmt_time,
            rect_f(rx, 18.0, 144.0, 30.0),
            tokens.text_primary,
        );
        self.surface.draw_text_themed(
            cfg,
            &time_sec,
            &self.fmt_sec,
            rect_f(rx + 136.0, 26.0, 48.0, 20.0),
            tokens.text_secondary,
        );

        // Selected-day heading + note count
        let (sy, sm, sd) = self.state.selected_date;
        let sel_heading = if (sy, sm, sd) == (today_y, today_m, today_d) {
            tr("popup.clock.today").to_string()
        } else {
            let dow = day_of_week(sy, sm, sd) as usize;
            format!(
                "{}, {} {}",
                short_weekday_name(dow),
                short_month_name(sm as usize),
                sd
            )
        };
        self.surface.draw_text_themed(
            cfg,
            &sel_heading,
            &self.fmt_sel_date,
            rect_f(rx, 52.0, 124.0, 20.0),
            tokens.text_primary,
        );

        let day_notes: Vec<String> = self.state.notes.notes_for(sy, sm, sd).to_vec();
        if !day_notes.is_empty() {
            let count_lbl = if day_notes.len() == 1 {
                tr("popup.clock.one_note").to_string()
            } else {
                let cnt = day_notes.len().to_string();
                tr_fmt("popup.clock.n_notes", &[("count", &cnt)])
            };
            self.surface.draw_text_themed(
                cfg,
                &count_lbl,
                &self.fmt_count,
                rect_f(rx + 120.0, 52.0, 64.0, 20.0),
                tokens.text_secondary,
            );
        }

        // Hairline divider below clock header
        self.surface
            .draw_line(rx, 80.0, rx + rw, 80.0, 1.0, tokens.divider);

        // Subtle glass inset Notes container (y = 88..292, height = 204px)
        let notes_card = rect_f(rx, 88.0, rw, 204.0);
        if tokens.is_liquid {
            self.surface.draw_themed_card(cfg, notes_card, 11.0, false);
        } else {
            self.surface
                .fill_rounded_rect(notes_card, 11.0, (0.04, 0.045, 0.06, 0.20));
            self.surface
                .stroke_rounded_rect(notes_card, 11.0, 1.0, (1.0, 1.0, 1.0, 0.12));
        }

        // Agenda / Notes list (scrollable window of up to 5 notes cleanly inside 88..292)
        let max_scroll = day_notes.len().saturating_sub(MAX_VISIBLE_NOTES);
        let scroll = self.state.notes_scroll.min(max_scroll);
        self.state.notes_scroll = scroll;

        if day_notes.is_empty() {
            self.surface.draw_text(
                tr("popup.clock.no_notes"),
                &self.fmt_empty,
                rect_f(rx, 179.0, rw, 22.0),
                (0.92, 0.95, 1.0, 0.95),
            );
        } else {
            let list_y = 94.0;
            let row_h = 32.0;
            let row_gap = 4.0;
            let row_x = rx + 6.0;
            let row_w = rw - 12.0;
            for (visible_idx, (actual_idx, note)) in day_notes
                .iter()
                .enumerate()
                .skip(scroll)
                .take(MAX_VISIBLE_NOTES)
                .enumerate()
            {
                let ry = list_y + visible_idx as f32 * (row_h + row_gap);
                let row_r = rect_f(row_x, ry, row_w, row_h);
                let del_r = rect_f(row_x + row_w - 22.0, ry + 7.0, 18.0, 18.0);
                let row_hov = self.is_hovered(row_r);
                let del_hov = self.is_hovered(del_r);

                self.surface.fill_rounded_rect(
                    row_r,
                    7.0,
                    if row_hov {
                        (1.0, 1.0, 1.0, 0.095)
                    } else {
                        (1.0, 1.0, 1.0, 0.035)
                    },
                );

                // Subtle circular dot indicator (matches calendar tile dots, no one-sided bar)
                let dot_col = NOTE_PALETTE[actual_idx % NOTE_PALETTE.len()];
                self.surface
                    .fill_ellipse(row_x + 8.5, ry + row_h * 0.5, 2.4, 2.4, dot_col);

                // Truncated note text
                let text_w = if row_hov { row_w - 41.0 } else { row_w - 22.0 };
                self.surface.draw_text(
                    note,
                    &self.fmt_note,
                    rect_f(row_x + 17.0, ry, text_w, row_h),
                    (0.95, 0.96, 0.99, 0.98),
                );

                // Hover delete button (18×18 circular vector ×)
                if row_hov {
                    let dcx = (del_r.left + del_r.right) * 0.5;
                    let dcy = (del_r.top + del_r.bottom) * 0.5;
                    self.surface.fill_ellipse(
                        dcx,
                        dcy,
                        9.0,
                        9.0,
                        if del_hov {
                            (0.96, 0.36, 0.40, 0.32)
                        } else {
                            (1.0, 1.0, 1.0, 0.12)
                        },
                    );
                    let x_col = if del_hov {
                        (1.0, 0.74, 0.76, 0.98)
                    } else {
                        (0.86, 0.89, 0.94, 0.92)
                    };
                    self.surface
                        .draw_line(dcx - 3.1, dcy - 3.1, dcx + 3.1, dcy + 3.1, 1.4, x_col);
                    self.surface
                        .draw_line(dcx + 3.1, dcy - 3.1, dcx - 3.1, dcy + 3.1, 1.4, x_col);
                }
                self.state
                    .hits
                    .push((del_r, CalAction::DeleteNote(actual_idx)));
            }
        }

        // Inline error caption or scroll range indicator inside bottom of Notes container (y = 273..289)
        if let Some(err) = &self.state.error_msg {
            self.surface.draw_text(
                err,
                &self.fmt_empty,
                rect_f(rx + 6.0, 273.0, rw - 12.0, 16.0),
                (0.98, 0.56, 0.58, 0.96),
            );
        } else if day_notes.len() > MAX_VISIBLE_NOTES {
            let start = scroll + 1;
            let end = (scroll + MAX_VISIBLE_NOTES).min(day_notes.len());
            let scroll_lbl = format!("{start}–{end} of {} · ↑/↓", day_notes.len());
            self.surface.draw_text(
                &scroll_lbl,
                &self.fmt_empty,
                rect_f(rx + 6.0, 273.0, rw - 12.0, 16.0),
                (0.82, 0.85, 0.91, 0.92),
            );
        }

        // Bottom Quick-Add Input Bar (y = 306..336, height = 30px)
        let (input_r, add_r) = input_bar_rects();
        let has_draft = !self.state.draft.trim().is_empty();
        let input_focused = self.is_input_focused();
        let caret_visible = self.caret_blink_visible();
        let input_hov = self.is_hovered(input_r);
        let add_hov = self.is_hovered(add_r);

        // Translucent smoked glass input pill matching System Monitor clarity
        self.surface
            .fill_rounded_rect(input_r, 15.0, (0.04, 0.045, 0.06, 0.34));
        self.surface.stroke_rounded_rect(
            input_r,
            15.0,
            if input_focused { 1.25 } else { 0.9 },
            if input_focused {
                (0.94, 0.96, 1.0, 0.88)
            } else if input_hov {
                (1.0, 1.0, 1.0, 0.28)
            } else {
                (1.0, 1.0, 1.0, 0.16)
            },
        );
        self.state.hits.push((input_r, CalAction::FocusInput));

        let text_r = rect_f(input_r.left + 11.0, input_r.top, INPUT_TEXT_WIDTH, 30.0);
        if self.state.draft.is_empty() {
            if input_focused {
                if caret_visible {
                    self.surface.draw_line(
                        text_r.left + 1.0,
                        input_r.top + 7.5,
                        text_r.left + 1.0,
                        input_r.bottom - 7.5,
                        1.5,
                        (0.965, 0.973, 1.0, 1.0), // #F6F8FF
                    );
                }
                let placeholder_r = rect_f(text_r.left + 5.5, text_r.top, 124.5, 30.0);
                self.surface.draw_text(
                    tr("popup.clock.add_note"),
                    &self.fmt_input,
                    placeholder_r,
                    (0.86, 0.90, 0.96, 0.92),
                );
            } else {
                self.surface.draw_text(
                    tr("popup.clock.add_note"),
                    &self.fmt_input,
                    text_r,
                    (0.86, 0.90, 0.96, 0.92),
                );
            }
        } else {
            let (live, measured_w) = fit_draft_tail(
                &self.state.draft,
                INPUT_TEXT_WIDTH,
                CARET_RESERVE_PX,
                |s| {
                    measure_text_width(&self.dwrite, &self.fmt_input, s)
                        .unwrap_or_else(|| s.chars().count() as f32 * 7.0)
                },
            );
            self.surface
                .draw_text(&live, &self.fmt_input, text_r, (0.965, 0.973, 1.0, 1.0)); // #F6F8FF
            if caret_visible {
                let caret_x = (text_r.left + measured_w.max(0.0) + 1.5).min(text_r.right - 1.5);
                self.surface.draw_line(
                    caret_x,
                    input_r.top + 7.5,
                    caret_x,
                    input_r.bottom - 7.5,
                    1.5,
                    (0.965, 0.973, 1.0, 1.0), // #F6F8FF
                );
            }
        }

        // Circular + vector icon button (26×26)
        let acx = (add_r.left + add_r.right) * 0.5;
        let acy = (add_r.top + add_r.bottom) * 0.5;
        if has_draft {
            self.surface.fill_ellipse(
                acx,
                acy,
                13.0,
                13.0,
                if add_hov {
                    (0.97, 0.98, 1.0, 1.0)
                } else {
                    PLATINUM_ACTIVE
                },
            );
        } else {
            self.surface
                .fill_ellipse(acx, acy, 13.0, 13.0, (0.04, 0.045, 0.06, 0.44));
            if add_hov {
                self.surface
                    .fill_ellipse(acx, acy, 13.0, 13.0, (1.0, 1.0, 1.0, 0.14));
            }
            self.surface.stroke_ellipse(
                acx,
                acy,
                12.5,
                12.5,
                0.9,
                if add_hov {
                    (1.0, 1.0, 1.0, 0.28)
                } else {
                    (1.0, 1.0, 1.0, 0.14)
                },
            );
        }
        let plus_col = if has_draft {
            OBSIDIAN_INK
        } else if add_hov {
            (0.96, 0.97, 1.0, 0.96)
        } else {
            (0.84, 0.87, 0.93, 0.92)
        };
        self.surface
            .draw_line(acx - 4.2, acy, acx + 4.2, acy, 1.7, plus_col);
        self.surface
            .draw_line(acx, acy - 4.2, acx, acy + 4.2, 1.7, plus_col);
        self.state.hits.push((add_r, CalAction::AddNote));

        self.surface.end_draw();
    }

    fn is_hovered(&self, rect: D2D_RECT_F) -> bool {
        self.mouse_pos
            .map(|(mx, my)| point_in_rect(mx, my, rect))
            .unwrap_or(false)
    }
}

fn measure_text_width(
    dwrite: &IDWriteFactory,
    fmt: &IDWriteTextFormat,
    text: &str,
) -> Option<f32> {
    if text.is_empty() {
        return Some(0.0);
    }
    let wide: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        let layout = dwrite.CreateTextLayout(&wide, fmt, 10_000.0, 30.0).ok()?;
        let mut metrics = DWRITE_TEXT_METRICS::default();
        layout.GetMetrics(&mut metrics).ok()?;
        Some(metrics.widthIncludingTrailingWhitespace.max(metrics.width))
    }
}

/// Finds the longest trailing suffix of `draft` (prefixed with `"…"` when truncated)
/// whose measured width plus `caret_reserve` fits strictly inside `max_width`.
fn fit_draft_tail<F>(
    draft: &str,
    max_width: f32,
    caret_reserve: f32,
    mut measure: F,
) -> (String, f32)
where
    F: FnMut(&str) -> f32,
{
    if draft.is_empty() {
        return (String::new(), 0.0);
    }
    let full_w = measure(draft);
    if full_w + caret_reserve < max_width {
        return (draft.to_string(), full_w);
    }

    let char_starts: Vec<usize> = draft.char_indices().map(|(i, _)| i).collect();
    let mut lo = 1usize;
    let mut hi = char_starts.len();
    let mut best: Option<(String, f32)> = None;

    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let candidate = format!("…{}", &draft[char_starts[mid]..]);
        let w = measure(&candidate);
        if w + caret_reserve < max_width {
            best = Some((candidate, w));
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }

    if let Some(found) = best {
        return found;
    }

    let ellipsis_w = measure("…");
    if ellipsis_w + caret_reserve < max_width {
        ("…".to_string(), ellipsis_w)
    } else {
        (String::new(), 0.0)
    }
}

fn date_key(y: i32, m: u32, d: u32) -> String {
    format!("{:04}-{:02}-{:02}", y, m, d)
}

fn prev_month(y: i32, m: u32) -> (i32, u32) {
    if m <= 1 {
        (y - 1, 12)
    } else {
        (y, m - 1)
    }
}

fn next_month(y: i32, m: u32) -> (i32, u32) {
    if m >= 12 {
        (y + 1, 1)
    } else {
        (y, m + 1)
    }
}

fn short_weekday_name(dow: usize) -> &'static str {
    match dow {
        0 => "Sun",
        1 => "Mon",
        2 => "Tue",
        3 => "Wed",
        4 => "Thu",
        5 => "Fri",
        _ => "Sat",
    }
}

fn short_month_name(m: usize) -> &'static str {
    match m {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        _ => "Dec",
    }
}

fn month_name(m: usize) -> &'static str {
    match m {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        _ => "December",
    }
}

fn is_leap(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0)
}

fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap(y) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

/// Sakamoto's algorithm: returns 0 = Sunday .. 6 = Saturday.
fn day_of_week(mut y: i32, m: u32, d: u32) -> u32 {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    if m < 3 {
        y -= 1;
    }
    ((y + y / 4 - y / 100 + y / 400 + T[(m - 1) as usize] + d as i32).rem_euclid(7)) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_math_handles_leap_years_and_weekdays() {
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2026, 2), 28);
        // Nov 28, 2026 is Saturday (6)
        assert_eq!(day_of_week(2026, 11, 28), 6);
    }

    #[test]
    fn calendar_notes_store_add_delete_and_round_trip() {
        let base = std::env::temp_dir().join(format!(
            "chalzdock_cal_notes_roundtrip_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("create temp test dir");
        let path = base.join("calendar_notes.json");
        let tmp = path.with_extension("json.tmp");

        // Missing file loads cleanly as empty without load_failed
        let mut store = CalendarNotesStore::load_from(path.clone());
        assert!(!store.load_failed);
        assert!(store.last_error.is_none());
        assert!(store.notes_for(2026, 11, 29).is_empty());

        // Blank/whitespace note is rejected
        assert_eq!(store.add_note(2026, 11, 29, "   \t  "), Ok(false));
        assert!(store.notes_for(2026, 11, 29).is_empty());

        // Add two notes and verify atomic persistence + truncation
        assert_eq!(
            store.add_note(2026, 11, 29, "  Design review at 3pm  "),
            Ok(true)
        );
        let long_note = "a".repeat(80);
        assert_eq!(store.add_note(2026, 11, 29, &long_note), Ok(true));
        assert!(!tmp.exists(), ".tmp should not linger after save");

        let reloaded = CalendarNotesStore::load_from(path.clone());
        assert!(!reloaded.load_failed);
        let notes = reloaded.notes_for(2026, 11, 29);
        assert_eq!(notes.len(), 2);
        assert_eq!(notes[0], "Design review at 3pm");
        assert_eq!(notes[1].chars().count(), MAX_NOTE_CHARS);

        // Out-of-bounds delete is a no-op
        assert_eq!(store.delete_note(2026, 11, 29, 99), Ok(false));

        // Delete first note, verify reload
        assert_eq!(store.delete_note(2026, 11, 29, 0), Ok(true));
        let reloaded2 = CalendarNotesStore::load_from(path.clone());
        assert_eq!(reloaded2.notes_for(2026, 11, 29).len(), 1);

        // Delete remaining note, verify empty date key is cleaned up
        assert_eq!(store.delete_note(2026, 11, 29, 0), Ok(true));
        let reloaded3 = CalendarNotesStore::load_from(path.clone());
        assert!(reloaded3.notes_for(2026, 11, 29).is_empty());
        assert!(!reloaded3.by_date.contains_key("2026-11-29"));

        // Corrupt JSON sets load_failed and refuses to overwrite the existing file
        let corrupt_raw = "{ not valid json";
        std::fs::write(&path, corrupt_raw).expect("write corrupt json");
        let mut corrupt = CalendarNotesStore::load_from(path.clone());
        assert!(corrupt.load_failed);
        assert!(corrupt.last_error.is_some());
        assert!(corrupt.by_date.is_empty());
        assert!(corrupt.add_note(2026, 11, 29, "Should not overwrite").is_err());
        assert!(corrupt.notes_for(2026, 11, 29).is_empty());
        assert_eq!(
            std::fs::read_to_string(&path).expect("corrupt file must remain intact"),
            corrupt_raw
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn calendar_notes_store_preserves_target_and_memory_on_save_failure() {
        let base = std::env::temp_dir().join(format!(
            "chalzdock_cal_notes_rename_fail_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("create temp test dir");

        let dir_target = base.join("blocked.json");
        let dir_tmp = dir_target.with_extension("json.tmp");
        std::fs::create_dir_all(&dir_target).expect("create blocking dir");
        let sentinel = dir_target.join("keep.txt");
        std::fs::write(&sentinel, "precious").expect("write sentinel");

        let mut store = CalendarNotesStore {
            path: dir_target.clone(),
            by_date: HashMap::new(),
            load_failed: false,
            last_error: None,
        };
        store
            .by_date
            .insert("2026-11-29".to_string(), vec!["Existing".to_string()]);

        // Direct save_atomic fails without removing target dir or leaving .tmp
        assert!(store.save_atomic().is_err());
        assert!(dir_target.is_dir(), "existing target must not be deleted");
        assert_eq!(
            std::fs::read_to_string(&sentinel).expect("sentinel preserved"),
            "precious"
        );
        assert!(!dir_tmp.exists(), ".tmp file must be cleaned up on failure");

        // Transactional add_note and delete_note leave in-memory notes unchanged on failure
        assert!(store.add_note(2026, 11, 29, "Will fail").is_err());
        assert_eq!(store.notes_for(2026, 11, 29), &["Existing".to_string()]);
        assert!(store.delete_note(2026, 11, 29, 0).is_err());
        assert_eq!(store.notes_for(2026, 11, 29), &["Existing".to_string()]);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn focus_input_click_blur_and_typing_autofocus() {
        let base = std::env::temp_dir().join(format!(
            "chalzdock_cal_focus_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("create temp test dir");
        let path = base.join("calendar_notes.json");

        let today = (2026, 11, 29);
        let mut state = ClockPopupState::new(today, CalendarNotesStore::load_from(path));
        let (input_r, add_r) = input_bar_rects();

        // Input pill and + button must never overlap
        assert!(
            input_r.right < add_r.left,
            "input_r ({}) must stay strictly left of add_r ({})",
            input_r.right,
            add_r.left
        );

        let date_r = rect_f(24.0, 100.0, 40.0, 33.0);
        let prev_r = rect_f(267.0, 21.0, 26.0, 26.0);
        let next_r = rect_f(299.0, 21.0, 26.0, 26.0);
        let today_r = rect_f(211.0, 21.0, 50.0, 26.0);
        state.hits = vec![
            (today_r, CalAction::JumpToday),
            (prev_r, CalAction::PrevMonth),
            (next_r, CalAction::NextMonth),
            (date_r, CalAction::SelectDate(2026, 11, 30)),
            (input_r, CalAction::FocusInput),
            (add_r, CalAction::AddNote),
        ];

        // Starts focused on open with visible caret
        assert!(state.is_input_focused());
        assert!(state.caret_blink_visible());

        // Clicking empty background blurs input and reports redraw needed once
        assert!(state.on_click(10.0, 10.0, today));
        assert!(!state.is_input_focused());
        assert!(!state.caret_blink_visible());
        assert!(!state.on_click(10.0, 10.0, today));

        // Clicking inside input_r activates CalAction::FocusInput
        assert!(state.on_click(input_r.left + 20.0, input_r.top + 15.0, today));
        assert!(state.is_input_focused());
        assert!(state.caret_blink_visible());

        // Clicking a date tile, PrevMonth, NextMonth, and JumpToday blurs input
        assert!(state.on_click(date_r.left + 10.0, date_r.top + 10.0, today));
        assert!(!state.is_input_focused());
        assert!(state.set_input_focused(true));
        assert!(state.on_click(prev_r.left + 5.0, prev_r.top + 5.0, today));
        assert!(!state.is_input_focused());
        assert!(state.set_input_focused(true));
        assert!(state.on_click(next_r.left + 5.0, next_r.top + 5.0, today));
        assert!(!state.is_input_focused());
        assert!(state.set_input_focused(true));
        assert!(state.on_click(today_r.left + 5.0, today_r.top + 5.0, today));
        assert!(!state.is_input_focused());

        // Typing while unfocused auto-focuses and updates draft
        assert!(state.on_char('H'));
        assert!(state.on_char('i'));
        assert!(state.is_input_focused());
        assert!(state.caret_blink_visible());
        assert_eq!(state.draft, "Hi");

        // Backspace keeps focus and edits draft
        assert!(state.on_char('\x08'));
        assert!(state.is_input_focused());
        assert_eq!(state.draft, "H");
        assert!(state.on_char('i'));

        // Clicking + submits the note, clears draft, and preserves focus
        assert!(state.on_click(add_r.left + 10.0, add_r.top + 10.0, today));
        assert!(state.is_input_focused());
        assert!(state.draft.is_empty());
        assert_eq!(state.notes.notes_for(2026, 11, 29), &["Hi".to_string()]);

        // reset_to_date restores focus when reopening popup
        assert!(state.set_input_focused(false));
        state.reset_to_date(today);
        assert!(state.is_input_focused());
        assert!(state.caret_blink_visible());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn caret_blink_phase_transitions_and_window_active_gate() {
        let base = std::env::temp_dir().join(format!(
            "chalzdock_cal_blink_active_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("create temp test dir");
        let path = base.join("calendar_notes.json");

        let today = (2026, 11, 29);
        let mut state = ClockPopupState::new(today, CalendarNotesStore::load_from(path));
        let (input_r, _) = input_bar_rects();
        state.hits = vec![(input_r, CalAction::FocusInput)];

        // Explicit phase transitions: 0ms -> visible, 530ms -> hidden, 1060ms -> visible
        assert!(state.caret_blink_visible_at(0));
        assert!(state.caret_blink_visible_at(CARET_BLINK_MS - 1));
        assert!(!state.caret_blink_visible_at(CARET_BLINK_MS));
        assert!(!state.caret_blink_visible_at(CARET_BLINK_MS * 2 - 1));
        assert!(state.caret_blink_visible_at(CARET_BLINK_MS * 2));

        // When OS blocks foreground activation (window_active == false),
        // focus cue and caret are suppressed even if input_focused is true.
        assert!(state.set_window_active(false));
        assert!(!state.set_window_active(false));
        assert!(!state.is_input_focused());
        assert!(!state.caret_blink_visible_at(0));
        assert!(!state.caret_blink_visible());

        // Clicking input or typing does not fake OS foreground focus
        assert!(state.on_click(input_r.left + 10.0, input_r.top + 10.0, today));
        assert!(!state.is_input_focused());
        assert!(!state.caret_blink_visible_at(0));
        assert!(state.on_char('A'));
        assert_eq!(state.draft, "A");
        assert!(!state.is_input_focused());
        assert!(!state.caret_blink_visible_at(0));

        // Regaining OS foreground focus restores focus cue & visible caret
        assert!(state.set_window_active(true));
        assert!(!state.set_window_active(true));
        assert!(state.is_input_focused());
        assert!(state.caret_blink_visible_at(0));
        assert!(!state.caret_blink_visible_at(CARET_BLINK_MS));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn directwrite_draft_fit_keeps_caret_unclipped_for_wide_latin_cjk_and_emoji() {
        // Deterministic width-fit helper check: 10px per char, 8px ellipsis, budget 130 - 3 = 127
        let (short_disp, short_w) =
            fit_draft_tail("hello", INPUT_TEXT_WIDTH, CARET_RESERVE_PX, |s| {
                s.chars().count() as f32 * 10.0
            });
        assert_eq!(short_disp, "hello");
        assert_eq!(short_w, 50.0);

        let wide_20 = "0123456789abcdefghij";
        let (trim_disp, trim_w) =
            fit_draft_tail(wide_20, INPUT_TEXT_WIDTH, CARET_RESERVE_PX, |s| {
                s.chars()
                    .map(|c| if c == '…' { 8.0 } else { 10.0 })
                    .sum::<f32>()
            });
        // 8 + 11 * 10 = 118 (< 127), whereas 8 + 12 * 10 = 128 (>= 127)
        assert_eq!(trim_disp, "…9abcdefghij");
        assert_eq!(trim_w, 118.0);
        assert!(trim_w + CARET_RESERVE_PX < INPUT_TEXT_WIDTH);

        // Real DirectWrite CreateTextLayout verification across wide Latin, CJK, and emoji
        use windows::core::w;
        use windows::Win32::Graphics::DirectWrite::{
            DWriteCreateFactory, DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL,
            DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_WORD_WRAPPING_NO_WRAP,
        };

        let dwrite: IDWriteFactory = unsafe {
            DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).expect("create DirectWrite factory")
        };
        let fmt = unsafe {
            let f = dwrite
                .CreateTextFormat(
                    w!("Segoe UI Variable Display"),
                    None,
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    11.5,
                    w!("en-us"),
                )
                .expect("create text format");
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)
                .expect("set no wrap");
            f
        };

        // Trailing whitespace must advance measured width so the caret moves after spaces
        let w_hi = measure_text_width(&dwrite, &fmt, "Hi").expect("measure Hi");
        let w_hi_space = measure_text_width(&dwrite, &fmt, "Hi ").expect("measure Hi space");
        assert!(
            w_hi_space > w_hi,
            "trailing space width ({w_hi_space}) must exceed ({w_hi})"
        );

        let (input_r, _) = input_bar_rects();
        let text_r = rect_f(input_r.left + 11.0, input_r.top, INPUT_TEXT_WIDTH, 30.0);

        for sample in [
            "W".repeat(30),
            "今天下午三点开设计评审会议记录备注测试计划".to_string(),
            "🎉🚀🔥✨📅📝🎯💡".repeat(4),
        ] {
            let (display, measured_w) =
                fit_draft_tail(&sample, INPUT_TEXT_WIDTH, CARET_RESERVE_PX, |s| {
                    measure_text_width(&dwrite, &fmt, s).expect("DirectWrite measurement")
                });
            assert!(
                display.starts_with('…'),
                "wide draft should be left-truncated with ellipsis: {display}"
            );
            assert!(!display.contains('|'), "display must not append pipe caret");
            assert!(
                measured_w > 0.0 && measured_w + CARET_RESERVE_PX < INPUT_TEXT_WIDTH,
                "measured_w ({measured_w}) + reserve must fit strictly inside {INPUT_TEXT_WIDTH}"
            );
            let caret_x = (text_r.left + measured_w + 1.5).min(text_r.right - 1.5);
            assert!(
                caret_x > text_r.left && caret_x <= text_r.right - 1.5,
                "caret_x ({caret_x}) must remain visible inside text_r ({}..{})",
                text_r.left,
                text_r.right
            );
        }
    }
}
