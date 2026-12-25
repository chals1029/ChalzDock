use super::{
    measure_text_width_with_trailing, DynamicIslandView, HitBox, HitTarget, IslandAction,
    DETAIL_HEADER_H, DETAIL_HEADER_TOP, SEARCH_CARET_BLINK_MS, VK_BACK, VK_DOWN, VK_ESCAPE,
    VK_RETURN, VK_UP,
};
use crate::config::AppConfig;
use crate::gfx::dcomp::{point_in_rect, rect_f, GfxContext, GlassButtonStyle};
use crate::i18n::{tr, tr_fmt};
use crate::sys::pulse::{
    build_github_calendar_grid, github_profile_url, local_today_iso, sanitize_github_username,
    sanitize_x_handle, sanitize_youtube_handle, x_profile_url, youtube_channel_url, PulseSnapshot,
    PULSE_CALENDAR_MAX_WEEKS,
};
use std::time::Instant;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED,
    D2D_POINT_2F, D2D_RECT_F,
};

pub(super) const PULSE_EXPANDED_H: f32 = 316.0;
const PULSE_HEATMAP_ROWS: usize = 7;
const PULSE_HEATMAP_DEFAULT_WEEKS: usize = 52;
const VK_TAB: u32 = 0x09;
const VK_V: u32 = 0x56;
const MAX_GH_PASTE_CHARS: usize = 39;
const MAX_YT_PASTE_CHARS: usize = 64;
const MAX_X_PASTE_CHARS: usize = 15;
const MAX_GH_DRAFT_CHARS: usize = 40;
const MAX_YT_DRAFT_CHARS: usize = 65;
const MAX_X_DRAFT_CHARS: usize = 16;

fn localized_month_abbr(month: u8) -> &'static str {
    match month {
        1 => tr("island.pulse.month.jan"),
        2 => tr("island.pulse.month.feb"),
        3 => tr("island.pulse.month.mar"),
        4 => tr("island.pulse.month.apr"),
        5 => tr("island.pulse.month.may"),
        6 => tr("island.pulse.month.jun"),
        7 => tr("island.pulse.month.jul"),
        8 => tr("island.pulse.month.aug"),
        9 => tr("island.pulse.month.sep"),
        10 => tr("island.pulse.month.oct"),
        11 => tr("island.pulse.month.nov"),
        12 => tr("island.pulse.month.dec"),
        _ => "",
    }
}

/// 5-level GitHub contribution emerald palette on obsidian (#1A1D24 -> #4ADE80).
pub(super) fn contribution_level_rgb(level: u8) -> (f32, f32, f32) {
    match level {
        0 => (0x1A as f32 / 255.0, 0x1D as f32 / 255.0, 0x24 as f32 / 255.0),
        1 => (0x14 as f32 / 255.0, 0x53 as f32 / 255.0, 0x2D as f32 / 255.0),
        2 => (0x16 as f32 / 255.0, 0x65 as f32 / 255.0, 0x34 as f32 / 255.0),
        3 => (0x22 as f32 / 255.0, 0xC5 as f32 / 255.0, 0x5E as f32 / 255.0),
        _ => (0x4A as f32 / 255.0, 0xDE as f32 / 255.0, 0x80 as f32 / 255.0),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PulseEditField {
    GitHub,
    YouTube,
    X,
}

impl PulseEditField {
    fn next(self) -> Self {
        match self {
            Self::GitHub => Self::YouTube,
            Self::YouTube => Self::X,
            Self::X => Self::GitHub,
        }
    }

    fn prev(self) -> Self {
        match self {
            Self::GitHub => Self::X,
            Self::YouTube => Self::GitHub,
            Self::X => Self::YouTube,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum PulseKeyOutcome {
    None,
    Changed,
    Cancel,
    Paste,
    Save {
        github: String,
        youtube: String,
        x: String,
    },
}

pub(super) struct PulseUiState {
    pub editing: bool,
    pub active_field: PulseEditField,
    pub github_draft: String,
    pub youtube_draft: String,
    pub x_draft: String,
    pub validation_error: Option<String>,
    pub caret_epoch: Instant,
    pub caret_on: bool,
    pub suppress_next_ctrl_v_char: bool,
}

impl Default for PulseUiState {
    fn default() -> Self {
        Self {
            editing: false,
            active_field: PulseEditField::GitHub,
            github_draft: String::new(),
            youtube_draft: String::new(),
            x_draft: String::new(),
            validation_error: None,
            caret_epoch: Instant::now(),
            caret_on: true,
            suppress_next_ctrl_v_char: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum PulsePasteAction {
    Replace(String),
    Append(String),
}

/// Filters clipboard paste text to legal characters for the active handle field
/// and clamps total length to `39` (GitHub), `64` (YouTube), or `15` (X).
/// Recognized profile URLs (`github.com/<user>`, `youtube.com/@<handle>`, `x.com/<handle>`,
/// `twitter.com/<handle>`) extract the handle and replace the entire field even when non-empty;
/// unrecognized/wrong-host URLs (containing `://` or `/`) are rejected cleanly (`None`).
pub(super) fn prepare_paste_for_field(
    raw: &str,
    field: PulseEditField,
    existing_len: usize,
) -> Option<PulsePasteAction> {
    let first_line = raw.lines().next().unwrap_or("").trim();
    if first_line.is_empty() {
        return None;
    }
    let max_len = match field {
        PulseEditField::GitHub => MAX_GH_PASTE_CHARS,
        PulseEditField::YouTube => MAX_YT_PASTE_CHARS,
        PulseEditField::X => MAX_X_PASTE_CHARS,
    };
    let filter_legal = |s: &str, limit: usize| -> String {
        s.chars()
            .filter(|c| match field {
                PulseEditField::GitHub => c.is_ascii_alphanumeric() || *c == '-',
                PulseEditField::YouTube => {
                    c.is_ascii_alphanumeric() || matches!(*c, '.' | '_' | '-')
                }
                PulseEditField::X => c.is_ascii_alphanumeric() || *c == '_',
            })
            .take(limit)
            .collect()
    };

    if let Some(url_handle) = extract_handle_from_url(first_line, field) {
        let stripped = url_handle.strip_prefix('@').unwrap_or(url_handle);
        let cleaned = filter_legal(stripped, max_len);
        return (!cleaned.is_empty()).then_some(PulsePasteAction::Replace(cleaned));
    }

    // Reject URLs for unrecognized or mismatched platforms instead of mangling them into text.
    if first_line.contains("://") || first_line.contains('/') {
        return None;
    }

    let remaining = max_len.saturating_sub(existing_len);
    if remaining == 0 {
        return None;
    }
    let extracted = if existing_len == 0 {
        first_line.strip_prefix('@').unwrap_or(first_line)
    } else {
        first_line
    };
    let cleaned = filter_legal(extracted, remaining);
    (!cleaned.is_empty()).then_some(PulsePasteAction::Append(cleaned))
}

#[cfg(test)]
pub(super) fn sanitize_paste_for_field(
    raw: &str,
    field: PulseEditField,
    existing_len: usize,
) -> String {
    match prepare_paste_for_field(raw, field, existing_len) {
        Some(PulsePasteAction::Replace(s)) | Some(PulsePasteAction::Append(s)) => s,
        None => String::new(),
    }
}

fn extract_handle_from_url(s: &str, field: PulseEditField) -> Option<&str> {
    let lower = s.to_ascii_lowercase();
    let prefixes: &[&str] = match field {
        PulseEditField::GitHub => &[
            "https://github.com/",
            "http://github.com/",
            "https://www.github.com/",
            "http://www.github.com/",
            "www.github.com/",
            "github.com/",
        ],
        PulseEditField::YouTube => &[
            "https://www.youtube.com/@",
            "http://www.youtube.com/@",
            "https://youtube.com/@",
            "http://youtube.com/@",
            "https://m.youtube.com/@",
            "http://m.youtube.com/@",
            "www.youtube.com/@",
            "m.youtube.com/@",
            "youtube.com/@",
        ],
        PulseEditField::X => &[
            "https://x.com/",
            "http://x.com/",
            "https://www.x.com/",
            "http://www.x.com/",
            "https://mobile.x.com/",
            "http://mobile.x.com/",
            "www.x.com/",
            "mobile.x.com/",
            "x.com/",
            "https://twitter.com/",
            "http://twitter.com/",
            "https://www.twitter.com/",
            "http://www.twitter.com/",
            "https://mobile.twitter.com/",
            "http://mobile.twitter.com/",
            "www.twitter.com/",
            "mobile.twitter.com/",
            "twitter.com/",
        ],
    };
    for prefix in prefixes {
        if lower.starts_with(prefix) {
            let tail = &s[prefix.len()..];
            let seg = tail.split(['/', '?', '#']).next().unwrap_or("");
            if !seg.is_empty() {
                return Some(seg);
            }
        }
    }
    None
}

impl PulseUiState {
    pub fn open_edit(
        &mut self,
        current_gh: &str,
        current_yt: &str,
        current_x: &str,
        field: PulseEditField,
    ) {
        self.editing = true;
        self.active_field = field;
        self.github_draft = current_gh.to_string();
        self.youtube_draft = current_yt.to_string();
        self.x_draft = current_x.to_string();
        self.validation_error = None;
        self.suppress_next_ctrl_v_char = false;
        self.caret_epoch = Instant::now();
        self.caret_on = true;
    }

    pub fn cancel_edit(&mut self) -> bool {
        self.suppress_next_ctrl_v_char = false;
        if self.editing {
            self.editing = false;
            self.validation_error = None;
            true
        } else {
            false
        }
    }

    pub fn focus_field(&mut self, field: PulseEditField) {
        self.active_field = field;
        self.caret_epoch = Instant::now();
        self.caret_on = true;
    }

    pub fn clear_field(&mut self, field: PulseEditField) {
        match field {
            PulseEditField::GitHub => self.github_draft.clear(),
            PulseEditField::YouTube => self.youtube_draft.clear(),
            PulseEditField::X => self.x_draft.clear(),
        }
        self.active_field = field;
        self.validation_error = None;
        self.caret_epoch = Instant::now();
        self.caret_on = true;
    }

    pub fn on_char(&mut self, ch: char) -> bool {
        if !self.editing || ch.is_control() {
            return false;
        }
        let (buf, max_len) = match self.active_field {
            PulseEditField::GitHub => (&mut self.github_draft, MAX_GH_DRAFT_CHARS),
            PulseEditField::YouTube => (&mut self.youtube_draft, MAX_YT_DRAFT_CHARS),
            PulseEditField::X => (&mut self.x_draft, MAX_X_DRAFT_CHARS),
        };
        if buf.chars().count() >= max_len {
            return false;
        }
        buf.push(ch);
        self.validation_error = None;
        self.caret_epoch = Instant::now();
        self.caret_on = true;
        true
    }

    pub fn paste_text(&mut self, raw: &str) -> bool {
        if !self.editing {
            return false;
        }
        let field = self.active_field;
        let existing_len = match field {
            PulseEditField::GitHub => self.github_draft.chars().count(),
            PulseEditField::YouTube => self.youtube_draft.chars().count(),
            PulseEditField::X => self.x_draft.chars().count(),
        };
        let Some(action) = prepare_paste_for_field(raw, field, existing_len) else {
            return false;
        };
        let buf = match field {
            PulseEditField::GitHub => &mut self.github_draft,
            PulseEditField::YouTube => &mut self.youtube_draft,
            PulseEditField::X => &mut self.x_draft,
        };
        match action {
            PulsePasteAction::Replace(val) => *buf = val,
            PulsePasteAction::Append(val) => buf.push_str(&val),
        }
        self.validation_error = None;
        self.caret_epoch = Instant::now();
        self.caret_on = true;
        true
    }

    pub fn on_key_down(
        &mut self,
        vk: u32,
        ctrl_down: bool,
        shift_down: bool,
        now: Instant,
    ) -> PulseKeyOutcome {
        if !self.editing {
            return PulseKeyOutcome::None;
        }
        if ctrl_down && vk == VK_V {
            self.suppress_next_ctrl_v_char = true;
            return PulseKeyOutcome::Paste;
        }
        match vk {
            VK_BACK => {
                let buf = match self.active_field {
                    PulseEditField::GitHub => &mut self.github_draft,
                    PulseEditField::YouTube => &mut self.youtube_draft,
                    PulseEditField::X => &mut self.x_draft,
                };
                if buf.pop().is_some() {
                    self.validation_error = None;
                    self.caret_epoch = now;
                    self.caret_on = true;
                    PulseKeyOutcome::Changed
                } else {
                    PulseKeyOutcome::None
                }
            }
            VK_TAB => {
                self.active_field = if shift_down {
                    self.active_field.prev()
                } else {
                    self.active_field.next()
                };
                self.caret_epoch = now;
                self.caret_on = true;
                PulseKeyOutcome::Changed
            }
            VK_UP => {
                self.active_field = self.active_field.prev();
                self.caret_epoch = now;
                self.caret_on = true;
                PulseKeyOutcome::Changed
            }
            VK_DOWN => {
                self.active_field = self.active_field.next();
                self.caret_epoch = now;
                self.caret_on = true;
                PulseKeyOutcome::Changed
            }
            VK_RETURN => match self.validate_for_save() {
                Some((github, youtube, x)) => PulseKeyOutcome::Save { github, youtube, x },
                None => PulseKeyOutcome::Changed,
            },
            VK_ESCAPE => {
                self.editing = false;
                self.validation_error = None;
                self.suppress_next_ctrl_v_char = false;
                PulseKeyOutcome::Cancel
            }
            _ => PulseKeyOutcome::None,
        }
    }

    /// Validates all 3 drafts WITHOUT closing edit mode, so persistence failures can
    /// roll back and keep the editor open with an error banner.
    pub fn validate_for_save(&mut self) -> Option<(String, String, String)> {
        let gh_raw = self.github_draft.trim();
        let gh_clean = if gh_raw.is_empty() || gh_raw == "@" {
            String::new()
        } else if let Some(valid) = sanitize_github_username(gh_raw) {
            valid
        } else {
            self.active_field = PulseEditField::GitHub;
            self.validation_error = Some(tr("island.pulse.invalid_github").to_string());
            return None;
        };

        let yt_raw = self.youtube_draft.trim();
        let yt_clean = if yt_raw.is_empty() || yt_raw == "@" {
            String::new()
        } else if let Some(valid) = sanitize_youtube_handle(yt_raw) {
            valid
        } else {
            self.active_field = PulseEditField::YouTube;
            self.validation_error = Some(tr("island.pulse.invalid_youtube").to_string());
            return None;
        };

        let x_raw = self.x_draft.trim();
        let x_clean = if x_raw.is_empty() || x_raw == "@" {
            String::new()
        } else if let Some(valid) = sanitize_x_handle(x_raw) {
            valid
        } else {
            self.active_field = PulseEditField::X;
            self.validation_error = Some(tr("island.pulse.invalid_x").to_string());
            return None;
        };

        self.validation_error = None;
        Some((gh_clean, yt_clean, x_clean))
    }

    pub fn finish_saved(&mut self, github: String, youtube: String, x: String) {
        self.editing = false;
        self.validation_error = None;
        self.suppress_next_ctrl_v_char = false;
        self.github_draft = github;
        self.youtube_draft = youtube;
        self.x_draft = x;
    }

    pub fn fail_save(&mut self, err: String) {
        self.editing = true;
        self.validation_error = Some(err);
        self.caret_epoch = Instant::now();
        self.caret_on = true;
    }

    pub fn advance_caret(&mut self, active: bool) -> bool {
        if !active || !self.editing {
            return false;
        }
        let on = (self.caret_epoch.elapsed().as_millis() / SEARCH_CARET_BLINK_MS)
            .is_multiple_of(2);
        if on != self.caret_on {
            self.caret_on = on;
            true
        } else {
            false
        }
    }
}

pub(super) fn format_hub_pulse_subtitle(pulse: &PulseSnapshot) -> String {
    if !pulse.is_configured() {
        return tr("island.pulse.configure").to_string();
    }
    if pulse.loading && !pulse.has_data {
        return tr("island.hub.updating").to_string();
    }
    match (&pulse.github, &pulse.youtube, &pulse.x) {
        (Some(gh), Some(yt), _) => {
            let s = gh.streak_days.to_string();
            tr_fmt(
                "island.pulse.hub_both",
                &[("streak", &s), ("subs", &yt.subscriber_display)],
            )
        }
        (Some(gh), None, Some(x)) => {
            let s = gh.streak_days.to_string();
            tr_fmt(
                "island.pulse.hub_both",
                &[("streak", &s), ("subs", &x.followers_display)],
            )
        }
        (Some(gh), None, None) => {
            let s = gh.streak_days.to_string();
            let t = gh.today_commits.to_string();
            tr_fmt("island.pulse.hub_gh", &[("streak", &s), ("today", &t)])
        }
        (None, Some(yt), _) => tr_fmt(
            "island.pulse.hub_yt",
            &[("subs", &yt.subscriber_display)],
        ),
        (None, None, Some(x)) => tr_fmt(
            "island.pulse.hub_x",
            &[("count", &x.followers_display)],
        ),
        (None, None, None) => {
            if pulse.error.is_some() {
                tr("island.hub.offline").to_string()
            } else {
                tr("island.pulse.configure").to_string()
            }
        }
    }
}

/// Returns `(compact_pill_text, rich_tooltip, is_active)` for the optional Dock Creator Pulse pill.
pub fn format_dock_pulse_summary(
    pulse: &PulseSnapshot,
    island_available: bool,
) -> (String, String, bool) {
    if !pulse.is_configured() {
        let tip = if island_available {
            tr("dock.tooltip.pulse_configure")
        } else {
            tr("dock.pulse.configure_in_island")
        };
        return ("\u{2014}".to_string(), tip.to_string(), false);
    }
    if pulse.loading && !pulse.has_data {
        return (
            "...".to_string(),
            tr("island.hub.updating").to_string(),
            true,
        );
    }
    let badge = if let Some(gh) = pulse.github.as_ref().filter(|g| g.streak_days > 0) {
        format!("{}d", gh.streak_days)
    } else if let Some(yt) = &pulse.youtube {
        yt.subscriber_display.clone()
    } else if let Some(x) = &pulse.x {
        x.followers_display.clone()
    } else if let Some(gh) = &pulse.github {
        format!("{}d", gh.streak_days)
    } else {
        "\u{2014}".to_string()
    };

    let mut parts = Vec::new();
    if let Some(gh) = &pulse.github {
        let s = gh.streak_days.to_string();
        let t = gh.today_commits.to_string();
        parts.push(tr_fmt(
            "dock.tooltip.pulse_gh_part",
            &[("streak", &s), ("today", &t)],
        ));
    }
    if let Some(yt) = &pulse.youtube {
        parts.push(tr_fmt(
            "dock.tooltip.pulse_yt_part",
            &[("subs", &yt.subscriber_display)],
        ));
    }
    if let Some(x) = &pulse.x {
        parts.push(tr_fmt(
            "dock.tooltip.pulse_x_part",
            &[("count", &x.followers_display)],
        ));
    }
    let tooltip = if parts.is_empty() {
        tr("dock.tooltip.pulse_open").to_string()
    } else {
        parts.join(" \u{00B7} ")
    };
    (badge, tooltip, pulse.has_data)
}

#[derive(Debug, Clone, Copy)]
pub(super) struct PulseHeaderControls {
    pub refresh_r: D2D_RECT_F,
    pub edit_r: D2D_RECT_F,
    #[cfg(test)]
    pub settings_r: D2D_RECT_F,
}

pub(super) fn pulse_header_controls(x0: f32, y0: f32, w: f32) -> PulseHeaderControls {
    let btn_sz = 28.0;
    let cy = y0 + DETAIL_HEADER_TOP + (DETAIL_HEADER_H - btn_sz) * 0.5;
    let right_edge = x0 + w - 14.0;
    let settings_r = rect_f(right_edge - btn_sz, cy, btn_sz, btn_sz);
    let edit_r = rect_f(settings_r.left - 6.0 - btn_sz, cy, btn_sz, btn_sz);
    let refresh_r = rect_f(edit_r.left - 6.0 - btn_sz, cy, btn_sz, btn_sz);
    PulseHeaderControls {
        refresh_r,
        edit_r,
        #[cfg(test)]
        settings_r,
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct PulseViewLayout {
    pub matrix_card_r: D2D_RECT_F,
    pub stats_row_y: f32,
    pub month_row_y: f32,
    pub grid_origin_x: f32,
    pub grid_origin_y: f32,
    pub cell_size: f32,
    pub col_gap: f32,
    pub row_gap: f32,
    pub grid_cols: usize,
    pub youtube_card_r: D2D_RECT_F,
    pub x_card_r: D2D_RECT_F,
}

fn pulse_heatmap_card_target(github_user: &str) -> HitTarget {
    if let Some(url) = github_profile_url(github_user) {
        HitTarget::External(IslandAction::OpenPulseExternalUrl(url))
    } else {
        HitTarget::PulseStartEdit(PulseEditField::GitHub)
    }
}

pub(super) fn pulse_view_layout(
    x0: f32,
    content_y: f32,
    w: f32,
    weeks: usize,
) -> PulseViewLayout {
    let safe_w = if w.is_finite() { w.max(0.0) } else { 0.0 };
    let pad = 14.0f32.min(safe_w * 0.5);
    let inner_x = x0 + pad;
    let inner_w = (safe_w - pad * 2.0).max(200.0);
    let top_y = content_y + 4.0;

    let matrix_h = 136.0;
    let matrix_card_r = rect_f(inner_x, top_y, inner_w, matrix_h);
    let stats_row_y = matrix_card_r.top + 11.0;
    let month_row_y = matrix_card_r.top + 38.0;

    // 52-53 cols x 7 rows crisp rounded squares (~6.5-7.0 DIP cells with ~1.5 DIP gap)
    let grid_cols = weeks.clamp(1, PULSE_CALENDAR_MAX_WEEKS);
    let avail_grid_w = (inner_w - 28.0).max(160.0);
    let col_gap = 1.5;
    let row_gap = 1.5;
    let cell_size = ((avail_grid_w - grid_cols.saturating_sub(1) as f32 * col_gap)
        / grid_cols as f32)
        .clamp(4.5, 7.0);
    let grid_w = grid_cols as f32 * cell_size + grid_cols.saturating_sub(1) as f32 * col_gap;
    let grid_h = PULSE_HEATMAP_ROWS as f32 * cell_size
        + (PULSE_HEATMAP_ROWS - 1) as f32 * row_gap;
    let grid_origin_x = matrix_card_r.left + (inner_w - grid_w) * 0.5;
    let grid_area_top = matrix_card_r.top + 54.0;
    let grid_area_h = (matrix_card_r.bottom - 10.0 - grid_area_top).max(grid_h);
    let grid_origin_y = grid_area_top + (grid_area_h - grid_h) * 0.5;

    let bottom_y = matrix_card_r.bottom + 10.0;
    let card_gap = 10.0;
    let card_w = ((inner_w - card_gap) * 0.5).max(100.0);
    let card_h = 92.0;
    let youtube_card_r = rect_f(inner_x, bottom_y, card_w, card_h);
    let x_card_r = rect_f(inner_x + card_w + card_gap, bottom_y, card_w, card_h);

    PulseViewLayout {
        matrix_card_r,
        stats_row_y,
        month_row_y,
        grid_origin_x,
        grid_origin_y,
        cell_size,
        col_gap,
        row_gap,
        grid_cols,
        youtube_card_r,
        x_card_r,
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct PulseEditLayout {
    pub card_r: D2D_RECT_F,
    pub cancel_r: D2D_RECT_F,
    pub save_r: D2D_RECT_F,
    pub gh_input_r: D2D_RECT_F,
    pub gh_clear_r: D2D_RECT_F,
    pub yt_input_r: D2D_RECT_F,
    pub yt_clear_r: D2D_RECT_F,
    pub x_input_r: D2D_RECT_F,
    pub x_clear_r: D2D_RECT_F,
    pub hint_r: D2D_RECT_F,
}

pub(super) fn pulse_edit_layout(x0: f32, content_y: f32, w: f32) -> PulseEditLayout {
    let safe_w = if w.is_finite() { w.max(0.0) } else { 0.0 };
    let pad = 14.0f32.min(safe_w * 0.5);
    let inner_x = x0 + pad;
    let inner_w = (safe_w - pad * 2.0).max(200.0);
    let top_y = content_y + 4.0;
    let card_r = rect_f(inner_x, top_y, inner_w, 250.0);

    let btn_sz = 28.0;
    let save_r = rect_f(card_r.right - 14.0 - btn_sz, card_r.top + 10.0, btn_sz, btn_sz);
    let cancel_r = rect_f(save_r.left - 8.0 - btn_sz, card_r.top + 10.0, btn_sz, btn_sz);

    let field_x = card_r.left + 16.0;
    let field_w = (inner_w - 32.0).max(120.0);
    let input_h = 34.0;
    let gh_input_r = rect_f(field_x, card_r.top + 64.0, field_w, input_h);
    let gh_clear_r = rect_f(gh_input_r.right - 29.0, gh_input_r.top + 5.0, 24.0, 24.0);
    let yt_input_r = rect_f(field_x, card_r.top + 122.0, field_w, input_h);
    let yt_clear_r = rect_f(yt_input_r.right - 29.0, yt_input_r.top + 5.0, 24.0, 24.0);
    let x_input_r = rect_f(field_x, card_r.top + 180.0, field_w, input_h);
    let x_clear_r = rect_f(x_input_r.right - 29.0, x_input_r.top + 5.0, 24.0, 24.0);
    let hint_r = rect_f(field_x, card_r.top + 222.0, field_w, 20.0);

    PulseEditLayout {
        card_r,
        cancel_r,
        save_r,
        gh_input_r,
        gh_clear_r,
        yt_input_r,
        yt_clear_r,
        x_input_r,
        x_clear_r,
        hint_r,
    }
}

impl DynamicIslandView {
    pub(super) fn draw_pulse_flame_icon(
        &self,
        cx: f32,
        cy: f32,
        scale: f32,
        rgba: (f32, f32, f32, f32),
    ) {
        let s = scale;
        unsafe {
            let Ok(geo) = self.d2d_factory.CreatePathGeometry() else {
                return;
            };
            let Ok(sink) = geo.Open() else {
                return;
            };
            // Crisp single-silhouette flame glyph
            sink.BeginFigure(
                D2D_POINT_2F {
                    x: cx + 0.5 * s,
                    y: cy - 6.6 * s,
                },
                D2D1_FIGURE_BEGIN_FILLED,
            );
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: D2D_POINT_2F {
                    x: cx + 4.4 * s,
                    y: cy - 2.8 * s,
                },
                point2: D2D_POINT_2F {
                    x: cx + 5.6 * s,
                    y: cy + 0.4 * s,
                },
                point3: D2D_POINT_2F {
                    x: cx + 4.6 * s,
                    y: cy + 3.4 * s,
                },
            });
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: D2D_POINT_2F {
                    x: cx + 3.6 * s,
                    y: cy + 6.0 * s,
                },
                point2: D2D_POINT_2F {
                    x: cx + 1.2 * s,
                    y: cy + 6.8 * s,
                },
                point3: D2D_POINT_2F {
                    x: cx - 0.6 * s,
                    y: cy + 6.6 * s,
                },
            });
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: D2D_POINT_2F {
                    x: cx - 4.4 * s,
                    y: cy + 6.1 * s,
                },
                point2: D2D_POINT_2F {
                    x: cx - 5.6 * s,
                    y: cy + 2.4 * s,
                },
                point3: D2D_POINT_2F {
                    x: cx - 4.0 * s,
                    y: cy - 1.2 * s,
                },
            });
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: D2D_POINT_2F {
                    x: cx - 3.3 * s,
                    y: cy - 2.7 * s,
                },
                point2: D2D_POINT_2F {
                    x: cx - 2.1 * s,
                    y: cy - 1.6 * s,
                },
                point3: D2D_POINT_2F {
                    x: cx - 1.8 * s,
                    y: cy - 0.5 * s,
                },
            });
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: D2D_POINT_2F {
                    x: cx - 1.2 * s,
                    y: cy - 3.2 * s,
                },
                point2: D2D_POINT_2F {
                    x: cx - 0.4 * s,
                    y: cy - 5.2 * s,
                },
                point3: D2D_POINT_2F {
                    x: cx + 0.5 * s,
                    y: cy - 6.6 * s,
                },
            });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            if sink.Close().is_ok() {
                let col = D2D1_COLOR_F {
                    r: rgba.0,
                    g: rgba.1,
                    b: rgba.2,
                    a: rgba.3,
                };
                if let Ok(brush) = self.surface.dc.CreateSolidColorBrush(&col, None) {
                    self.surface.dc.FillGeometry(&geo, &brush, None);
                }
            }
        }
    }

    fn draw_pencil_edit_icon(&self, cx: f32, cy: f32, rgba: (f32, f32, f32, f32)) {
        // Crisp diagonal pencil shaft + nib + underline
        self.surface
            .draw_line(cx - 3.4, cy + 3.4, cx + 3.2, cy - 3.2, 1.8, rgba);
        self.surface
            .draw_line(cx + 2.2, cy - 4.2, cx + 4.4, cy - 2.0, 1.5, rgba);
        self.surface.fill_triangle(
            (cx - 4.8, cy + 4.8),
            (cx - 4.0, cy + 2.2),
            (cx - 2.2, cy + 4.0),
            rgba,
        );
    }

    fn draw_pulse_check_icon(&self, cx: f32, cy: f32, rgba: (f32, f32, f32, f32)) {
        self.surface
            .draw_line(cx - 4.5, cy + 0.2, cx - 1.2, cy + 3.5, 1.8, rgba);
        self.surface
            .draw_line(cx - 1.2, cy + 3.5, cx + 4.8, cy - 3.2, 1.8, rgba);
    }

    fn draw_youtube_play_badge(&self, badge_r: D2D_RECT_F, alpha: f32, configured: bool) {
        let a = alpha.clamp(0.0, 1.0);
        let fill = if configured {
            (0.92, 0.22, 0.24, 0.18 * a)
        } else {
            (1.0, 1.0, 1.0, 0.06 * a)
        };
        self.surface.fill_rounded_rect(badge_r, 10.0, fill);
        self.surface.stroke_rounded_rect(
            badge_r,
            10.0,
            0.9,
            if configured {
                (0.96, 0.34, 0.36, 0.32 * a)
            } else {
                (1.0, 1.0, 1.0, 0.09 * a)
            },
        );
        let cx = (badge_r.left + badge_r.right) * 0.5;
        let cy = (badge_r.top + badge_r.bottom) * 0.5;
        let body_r = rect_f(cx - 9.5, cy - 6.8, 19.0, 13.6);
        self.surface.fill_rounded_rect(
            body_r,
            3.8,
            if configured {
                (0.92, 0.22, 0.24, 0.92 * a)
            } else {
                (0.72, 0.75, 0.82, 0.65 * a)
            },
        );
        self.surface.fill_triangle(
            (cx - 2.3, cy - 3.2),
            (cx - 2.3, cy + 3.2),
            (cx + 3.8, cy),
            (0.98, 0.98, 1.0, 0.98 * a),
        );
    }

    fn draw_x_glyph_badge(&self, badge_r: D2D_RECT_F, alpha: f32, configured: bool) {
        let a = alpha.clamp(0.0, 1.0);
        self.surface.fill_rounded_rect(
            badge_r,
            10.0,
            (1.0, 1.0, 1.0, if configured { 0.10 } else { 0.06 } * a),
        );
        self.surface.stroke_rounded_rect(
            badge_r,
            10.0,
            0.9,
            (1.0, 1.0, 1.0, if configured { 0.16 } else { 0.09 } * a),
        );
        let cx = (badge_r.left + badge_r.right) * 0.5;
        let cy = (badge_r.top + badge_r.bottom) * 0.5;
        let col = if configured {
            (0.95, 0.96, 0.99, 0.96 * a)
        } else {
            (0.72, 0.75, 0.82, 0.68 * a)
        };
        // Clean monochrome vector X mark: hollow primary diagonal + split cross diagonal
        let w = 6.2;
        let h = 6.5;
        let bar = 3.2;
        self.surface
            .draw_line(cx - w, cy - h, cx + w - bar, cy + h, 1.35, col);
        self.surface
            .draw_line(cx - w + bar, cy - h, cx + w, cy + h, 1.35, col);
        self.surface
            .draw_line(cx - w, cy - h, cx - w + bar, cy - h, 1.35, col);
        self.surface
            .draw_line(cx + w - bar, cy + h, cx + w, cy + h, 1.35, col);
        self.surface
            .draw_line(cx + w - 0.5, cy - h, cx + 0.9, cy - 1.0, 1.5, col);
        self.surface
            .draw_line(cx - 0.9, cy + 1.0, cx - w + 0.5, cy + h, 1.5, col);
    }

    pub(super) fn draw_pulse_header_right(
        &mut self,
        cfg: &AppConfig,
        x0: f32,
        y0: f32,
        w: f32,
        alpha: f32,
    ) {
        let a = alpha.clamp(0.0, 1.0);
        let ctrls = pulse_header_controls(x0, y0, w);

        // Icon-only Refresh button
        let ref_hov = self
            .mouse_pos
            .is_some_and(|(mx, my)| point_in_rect(mx, my, ctrls.refresh_r));
        self.surface.draw_glass_button_capsule(
            cfg,
            ctrls.refresh_r,
            14.0,
            GlassButtonStyle::DarkGlass,
            if ref_hov { 1.0 } else { 0.0 },
            0.0,
            a,
        );
        self.draw_refresh_icon(
            (ctrls.refresh_r.left + ctrls.refresh_r.right) * 0.5,
            (ctrls.refresh_r.top + ctrls.refresh_r.bottom) * 0.5,
            5.0,
            if ref_hov {
                (0.98, 0.99, 1.0, a)
            } else {
                (0.86, 0.89, 0.95, 0.92 * a)
            },
        );
        self.hits.push(HitBox {
            rect: ctrls.refresh_r,
            target: HitTarget::External(IslandAction::RefreshPulse),
        });

        // Icon-only Edit button
        let edit_hov = self
            .mouse_pos
            .is_some_and(|(mx, my)| point_in_rect(mx, my, ctrls.edit_r));
        let edit_active = self.pulse_ui.editing;
        self.surface.draw_glass_button_capsule(
            cfg,
            ctrls.edit_r,
            14.0,
            if edit_active {
                GlassButtonStyle::LightGlass
            } else {
                GlassButtonStyle::DarkGlass
            },
            if edit_hov { 1.0 } else { 0.0 },
            0.0,
            a,
        );
        self.draw_pencil_edit_icon(
            (ctrls.edit_r.left + ctrls.edit_r.right) * 0.5,
            (ctrls.edit_r.top + ctrls.edit_r.bottom) * 0.5,
            if edit_active {
                (0.08, 0.09, 0.12, a)
            } else if edit_hov {
                (0.98, 0.99, 1.0, a)
            } else {
                (0.86, 0.89, 0.95, 0.92 * a)
            },
        );
        self.hits.push(HitBox {
            rect: ctrls.edit_r,
            target: HitTarget::PulseToggleEdit,
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_expanded_pulse(
        &mut self,
        gfx: &GfxContext,
        cfg: &AppConfig,
        x0: f32,
        content_y: f32,
        w: f32,
        alpha: f32,
        pulse: &PulseSnapshot,
    ) {
        if self.pulse_ui.editing {
            self.draw_pulse_edit_form(gfx, cfg, x0, content_y, w, alpha);
            return;
        }

        let a = alpha.clamp(0.0, 1.0);
        let gh = pulse.github.as_ref();
        let today_iso = local_today_iso();
        let calendar = gh
            .filter(|g| !g.grid_cells.is_empty())
            .map(|g| build_github_calendar_grid(&g.grid_cells, &today_iso));
        let weeks = calendar
            .as_ref()
            .map(|c| c.weeks)
            .filter(|&w| w > 0)
            .unwrap_or(PULSE_HEATMAP_DEFAULT_WEEKS);
        let lay = pulse_view_layout(x0, content_y, w, weeks);

        // Top Card — Full 12-Month (52-53w x 7d) GitHub Contribution Heatmap (clickable)
        let gh_card_hov = self
            .mouse_pos
            .is_some_and(|(mx, my)| point_in_rect(mx, my, lay.matrix_card_r));
        self.draw_glass_plate(
            lay.matrix_card_r,
            14.0,
            a,
            if gh_card_hov { 0.72 } else { 0.62 },
        );
        if gh_card_hov {
            self.surface.stroke_rounded_rect(
                lay.matrix_card_r,
                14.0,
                0.9,
                (1.0, 1.0, 1.0, 0.14 * a),
            );
        }

        let today_str = gh
            .map(|g| g.today_commits.to_string())
            .unwrap_or_else(|| "\u{2014}".to_string());
        let week_str = gh
            .map(|g| g.week_commits.to_string())
            .unwrap_or_else(|| "\u{2014}".to_string());
        let streak_str = gh
            .map(|g| g.streak_days.to_string())
            .unwrap_or_else(|| "\u{2014}".to_string());

        let today_lbl = tr("island.pulse.today");
        let week_lbl = tr("island.pulse.week");
        let streak_lbl = tr("island.pulse.streak");

        // Header line: {today} today · {week} week · [flame] {streak} streak
        let mut cursor_x = lay.matrix_card_r.left + 16.0;
        let row_y = lay.stats_row_y;
        let row_h = 22.0;

        let bright = (0.96, 0.97, 0.99, 0.98 * a);
        let muted = (0.62, 0.64, 0.69, 0.92 * a);
        let sep_col = (0.50, 0.53, 0.60, 0.70 * a);

        let w_today_num = measure_text_width_with_trailing(gfx, &today_str, &self.fmt_title_lg);
        self.surface.draw_text_themed(
            cfg,
            &today_str,
            &self.fmt_title_lg,
            rect_f(cursor_x, row_y, w_today_num + 6.0, row_h),
            bright,
        );
        cursor_x += w_today_num + 5.0;

        let w_today_lbl = measure_text_width_with_trailing(gfx, today_lbl, &self.fmt_sub);
        self.surface.draw_text_themed(
            cfg,
            today_lbl,
            &self.fmt_sub,
            rect_f(cursor_x, row_y + 1.5, w_today_lbl + 6.0, row_h),
            muted,
        );
        cursor_x += w_today_lbl + 8.0;

        self.surface.draw_text_themed(
            cfg,
            "\u{00B7}",
            &self.fmt_sub,
            rect_f(cursor_x, row_y + 1.5, 10.0, row_h),
            sep_col,
        );
        cursor_x += 12.0;

        let w_week_num = measure_text_width_with_trailing(gfx, &week_str, &self.fmt_title_lg);
        self.surface.draw_text_themed(
            cfg,
            &week_str,
            &self.fmt_title_lg,
            rect_f(cursor_x, row_y, w_week_num + 6.0, row_h),
            bright,
        );
        cursor_x += w_week_num + 5.0;

        let w_week_lbl = measure_text_width_with_trailing(gfx, week_lbl, &self.fmt_sub);
        self.surface.draw_text_themed(
            cfg,
            week_lbl,
            &self.fmt_sub,
            rect_f(cursor_x, row_y + 1.5, w_week_lbl + 6.0, row_h),
            muted,
        );
        cursor_x += w_week_lbl + 8.0;

        self.surface.draw_text_themed(
            cfg,
            "\u{00B7}",
            &self.fmt_sub,
            rect_f(cursor_x, row_y + 1.5, 10.0, row_h),
            sep_col,
        );
        cursor_x += 14.0;

        let flame_col = if gh.is_some_and(|g| g.streak_days > 0) {
            (0.29, 0.87, 0.50, 0.96 * a)
        } else {
            (0.70, 0.73, 0.79, 0.80 * a)
        };
        self.draw_pulse_flame_icon(cursor_x + 4.0, row_y + row_h * 0.5, 0.88, flame_col);
        cursor_x += 14.0;

        let w_streak_num = measure_text_width_with_trailing(gfx, &streak_str, &self.fmt_title_lg);
        self.surface.draw_text_themed(
            cfg,
            &streak_str,
            &self.fmt_title_lg,
            rect_f(cursor_x, row_y, w_streak_num + 6.0, row_h),
            bright,
        );
        cursor_x += w_streak_num + 5.0;

        let w_streak_lbl = measure_text_width_with_trailing(gfx, streak_lbl, &self.fmt_sub);
        self.surface.draw_text_themed(
            cfg,
            streak_lbl,
            &self.fmt_sub,
            rect_f(cursor_x, row_y + 1.5, w_streak_lbl + 6.0, row_h),
            muted,
        );

        // Right-aligned year total / @username / error status inside the heatmap card header
        let gh_err = gh.is_none()
            && !pulse.github_user.is_empty()
            && pulse
                .error
                .as_deref()
                .is_some_and(|e| e.contains("GitHub"));
        let (right_note, note_col) = if pulse.loading && gh.is_none() {
            (tr("island.hub.updating").to_string(), muted)
        } else if gh_err {
            (
                tr("island.pulse.fetch_error").to_string(),
                (0.96, 0.72, 0.30, 0.94 * a),
            )
        } else if let Some(g) = gh {
            let yr_str = g.year_commits.to_string();
            let yr_lbl = tr_fmt("island.pulse.year_count", &[("count", &yr_str)]);
            (format!("{yr_lbl} \u{00B7} @{}", pulse.github_user), muted)
        } else if !pulse.github_user.is_empty() {
            (format!("@{}", pulse.github_user), muted)
        } else {
            (tr("island.pulse.configure").to_string(), muted)
        };
        let left_end = cursor_x + w_streak_lbl + 12.0;
        let note_w = (lay.matrix_card_r.right - 16.0 - left_end).max(0.0);
        if note_w >= 40.0 {
            self.surface.draw_text_themed(
                cfg,
                &right_note,
                &self.fmt_tiny_right,
                rect_f(
                    lay.matrix_card_r.right - 16.0 - note_w,
                    row_y + 3.0,
                    note_w,
                    18.0,
                ),
                note_col,
            );
        }

        // Localized month labels row aligned directly above matching week columns
        let pitch_x = lay.cell_size + lay.col_gap;
        let pitch_y = lay.cell_size + lay.row_gap;
        if let Some(ref cal) = calendar {
            let month_col = (0.58, 0.61, 0.68, 0.86 * a);
            for &(col, month) in &cal.month_labels {
                let lbl = localized_month_abbr(month);
                if lbl.is_empty() {
                    continue;
                }
                let mx = lay.grid_origin_x + col as f32 * pitch_x;
                let max_w = (lay.matrix_card_r.right - 10.0 - mx).min(36.0);
                if max_w >= 14.0 {
                    self.surface.draw_text_themed(
                        cfg,
                        lbl,
                        &self.fmt_tiny,
                        rect_f(mx, lay.month_row_y, max_w, 14.0),
                        month_col,
                    );
                }
            }
        }

        // 52-53 cols x 7 rows crisp rounded contribution squares
        let cell_r_rad = 1.8;
        if let Some(ref cal) = calendar {
            for cell in &cal.cells {
                let rgb = contribution_level_rgb(cell.level);
                let dx = lay.grid_origin_x + cell.col as f32 * pitch_x;
                let dy = lay.grid_origin_y + cell.row as f32 * pitch_y;
                let cell_r = rect_f(dx, dy, lay.cell_size, lay.cell_size);
                self.surface
                    .fill_rounded_rect(cell_r, cell_r_rad, (rgb.0, rgb.1, rgb.2, 0.96 * a));
                if cell.is_today {
                    self.surface.stroke_rounded_rect(
                        cell_r,
                        cell_r_rad,
                        1.0,
                        (1.0, 1.0, 1.0, 0.56 * a),
                    );
                } else if cell.level == 0 {
                    self.surface.stroke_rounded_rect(
                        cell_r,
                        cell_r_rad,
                        0.6,
                        (1.0, 1.0, 1.0, 0.06 * a),
                    );
                }
            }
        } else {
            let rgb = contribution_level_rgb(0);
            for col in 0..lay.grid_cols {
                for row in 0..PULSE_HEATMAP_ROWS {
                    let dx = lay.grid_origin_x + col as f32 * pitch_x;
                    let dy = lay.grid_origin_y + row as f32 * pitch_y;
                    let cell_r = rect_f(dx, dy, lay.cell_size, lay.cell_size);
                    self.surface
                        .fill_rounded_rect(cell_r, cell_r_rad, (rgb.0, rgb.1, rgb.2, 0.72 * a));
                    self.surface.stroke_rounded_rect(
                        cell_r,
                        cell_r_rad,
                        0.6,
                        (1.0, 1.0, 1.0, 0.05 * a),
                    );
                }
            }
        }

        self.hits.push(HitBox {
            rect: lay.matrix_card_r,
            target: pulse_heatmap_card_target(&pulse.github_user),
        });

        let badge_sz = 40.0;
        let amber = (0.96, 0.72, 0.30, 0.94 * a);
        let handle_col = (0.54, 0.57, 0.64, 0.88 * a);

        // Bottom Row — Left Card: YouTube Subscribers
        let yt_hov = self
            .mouse_pos
            .is_some_and(|(mx, my)| point_in_rect(mx, my, lay.youtube_card_r));
        self.draw_glass_plate(
            lay.youtube_card_r,
            14.0,
            a,
            if yt_hov { 0.78 } else { 0.60 },
        );
        if yt_hov {
            self.surface.stroke_rounded_rect(
                lay.youtube_card_r,
                14.0,
                0.9,
                (1.0, 1.0, 1.0, 0.16 * a),
            );
        }
        let yt_badge = rect_f(
            lay.youtube_card_r.left + 16.0,
            lay.youtube_card_r.top + (lay.youtube_card_r.bottom - lay.youtube_card_r.top - badge_sz) * 0.5,
            badge_sz,
            badge_sz,
        );
        self.draw_youtube_play_badge(yt_badge, a, !pulse.youtube_handle.is_empty());

        let yt_tx = yt_badge.right + 14.0;
        let yt_tw = (lay.youtube_card_r.right - 14.0 - yt_tx).max(80.0);
        let yt_val = pulse
            .youtube
            .as_ref()
            .map(|y| y.subscriber_display.as_str())
            .unwrap_or("\u{2014}");
        let yt_err = pulse.youtube.is_none()
            && !pulse.youtube_handle.is_empty()
            && pulse
                .error
                .as_deref()
                .is_some_and(|e| e.contains("YouTube"));
        let (yt_sub, yt_sub_col) = if pulse.youtube_handle.is_empty() {
            (tr("island.pulse.add_youtube"), muted)
        } else if yt_err {
            (tr("island.pulse.fetch_error"), amber)
        } else {
            (tr("island.pulse.subscribers"), muted)
        };
        self.surface.draw_text_themed(
            cfg,
            yt_val,
            &self.fmt_kpi,
            rect_f(yt_tx, lay.youtube_card_r.top + 12.0, yt_tw, 26.0),
            bright,
        );
        self.surface.draw_text_themed(
            cfg,
            yt_sub,
            &self.fmt_sub,
            rect_f(yt_tx, lay.youtube_card_r.top + 41.0, yt_tw, 17.0),
            yt_sub_col,
        );
        if !pulse.youtube_handle.is_empty() {
            let yt_handle_lbl = format!("@{}", pulse.youtube_handle);
            self.surface.draw_text_themed(
                cfg,
                &yt_handle_lbl,
                &self.fmt_tiny,
                rect_f(yt_tx, lay.youtube_card_r.top + 61.0, yt_tw, 16.0),
                handle_col,
            );
        }
        self.hits.push(HitBox {
            rect: lay.youtube_card_r,
            target: if let Some(url) = youtube_channel_url(&pulse.youtube_handle) {
                HitTarget::External(IslandAction::OpenPulseExternalUrl(url))
            } else {
                HitTarget::PulseStartEdit(PulseEditField::YouTube)
            },
        });

        // Bottom Row — Right Card: X Followers
        let x_hov = self
            .mouse_pos
            .is_some_and(|(mx, my)| point_in_rect(mx, my, lay.x_card_r));
        self.draw_glass_plate(
            lay.x_card_r,
            14.0,
            a,
            if x_hov { 0.78 } else { 0.60 },
        );
        if x_hov {
            self.surface.stroke_rounded_rect(
                lay.x_card_r,
                14.0,
                0.9,
                (1.0, 1.0, 1.0, 0.16 * a),
            );
        }
        let x_badge = rect_f(
            lay.x_card_r.left + 16.0,
            lay.x_card_r.top + (lay.x_card_r.bottom - lay.x_card_r.top - badge_sz) * 0.5,
            badge_sz,
            badge_sz,
        );
        self.draw_x_glyph_badge(x_badge, a, !pulse.x_handle.is_empty());

        let x_tx = x_badge.right + 14.0;
        let x_tw = (lay.x_card_r.right - 14.0 - x_tx).max(80.0);
        let x_val = pulse
            .x
            .as_ref()
            .map(|x| x.followers_display.as_str())
            .unwrap_or("\u{2014}");
        let x_err = pulse.x.is_none()
            && !pulse.x_handle.is_empty()
            && pulse
                .error
                .as_deref()
                .is_some_and(|e| e.contains("X:"));
        let (x_sub, x_sub_col) = if pulse.x_handle.is_empty() {
            (tr("island.pulse.add_x"), muted)
        } else if x_err {
            (tr("island.pulse.fetch_error"), amber)
        } else {
            (tr("island.pulse.followers"), muted)
        };
        self.surface.draw_text_themed(
            cfg,
            x_val,
            &self.fmt_kpi,
            rect_f(x_tx, lay.x_card_r.top + 12.0, x_tw, 26.0),
            bright,
        );
        self.surface.draw_text_themed(
            cfg,
            x_sub,
            &self.fmt_sub,
            rect_f(x_tx, lay.x_card_r.top + 41.0, x_tw, 17.0),
            x_sub_col,
        );
        if !pulse.x_handle.is_empty() {
            let x_handle_lbl = format!("@{}", pulse.x_handle);
            self.surface.draw_text_themed(
                cfg,
                &x_handle_lbl,
                &self.fmt_tiny,
                rect_f(x_tx, lay.x_card_r.top + 61.0, x_tw, 16.0),
                handle_col,
            );
        }
        self.hits.push(HitBox {
            rect: lay.x_card_r,
            target: if let Some(url) = x_profile_url(&pulse.x_handle) {
                HitTarget::External(IslandAction::OpenPulseExternalUrl(url))
            } else {
                HitTarget::PulseStartEdit(PulseEditField::X)
            },
        });
    }

    fn draw_pulse_edit_form(
        &mut self,
        gfx: &GfxContext,
        cfg: &AppConfig,
        x0: f32,
        content_y: f32,
        w: f32,
        alpha: f32,
    ) {
        let a = alpha.clamp(0.0, 1.0);
        let lay = pulse_edit_layout(x0, content_y, w);
        self.draw_glass_plate(lay.card_r, 14.0, a, 0.68);

        self.surface.draw_text_themed(
            cfg,
            tr("island.pulse.edit_title"),
            &self.fmt_title_lg,
            rect_f(
                lay.card_r.left + 16.0,
                lay.card_r.top + 15.0,
                (lay.cancel_r.left - lay.card_r.left - 24.0).max(120.0),
                22.0,
            ),
            (0.96, 0.97, 0.99, 0.98 * a),
        );

        // Icon-only Cancel (x) button
        let cancel_hov = self
            .mouse_pos
            .is_some_and(|(mx, my)| point_in_rect(mx, my, lay.cancel_r));
        self.surface.draw_glass_button_capsule(
            cfg,
            lay.cancel_r,
            14.0,
            GlassButtonStyle::DarkGlass,
            if cancel_hov { 1.0 } else { 0.0 },
            0.0,
            a,
        );
        self.draw_close_x_icon(
            (lay.cancel_r.left + lay.cancel_r.right) * 0.5,
            (lay.cancel_r.top + lay.cancel_r.bottom) * 0.5,
            4.2,
            if cancel_hov {
                (0.98, 0.99, 1.0, a)
            } else {
                (0.84, 0.87, 0.93, 0.90 * a)
            },
        );
        self.hits.push(HitBox {
            rect: lay.cancel_r,
            target: HitTarget::PulseCancelEdit,
        });

        // Icon-only Save (checkmark) button
        let save_hov = self
            .mouse_pos
            .is_some_and(|(mx, my)| point_in_rect(mx, my, lay.save_r));
        self.surface.draw_glass_button_capsule(
            cfg,
            lay.save_r,
            14.0,
            GlassButtonStyle::LightGlass,
            if save_hov { 1.0 } else { 0.0 },
            0.0,
            a,
        );
        self.draw_pulse_check_icon(
            (lay.save_r.left + lay.save_r.right) * 0.5,
            (lay.save_r.top + lay.save_r.bottom) * 0.5,
            (0.08, 0.09, 0.12, a),
        );
        self.hits.push(HitBox {
            rect: lay.save_r,
            target: HitTarget::PulseSaveEdit,
        });

        // GitHub input field
        self.draw_pulse_input_row(
            gfx,
            cfg,
            PulseEditField::GitHub,
            "GitHub",
            tr("island.pulse.github_placeholder"),
            lay.gh_input_r,
            lay.gh_clear_r,
            a,
        );

        // YouTube input field
        self.draw_pulse_input_row(
            gfx,
            cfg,
            PulseEditField::YouTube,
            "YouTube",
            tr("island.pulse.youtube_placeholder"),
            lay.yt_input_r,
            lay.yt_clear_r,
            a,
        );

        // X input field
        self.draw_pulse_input_row(
            gfx,
            cfg,
            PulseEditField::X,
            "X",
            tr("island.pulse.x_placeholder"),
            lay.x_input_r,
            lay.x_clear_r,
            a,
        );

        // Validation error or concise keyboard hint
        if let Some(ref err) = self.pulse_ui.validation_error {
            self.surface.draw_text_themed(
                cfg,
                err,
                &self.fmt_tiny,
                lay.hint_r,
                (0.98, 0.44, 0.46, 0.96 * a),
            );
        } else {
            self.surface.draw_text_themed(
                cfg,
                tr("island.pulse.edit_hint"),
                &self.fmt_tiny,
                lay.hint_r,
                (0.62, 0.65, 0.72, 0.88 * a),
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_pulse_input_row(
        &mut self,
        gfx: &GfxContext,
        cfg: &AppConfig,
        field: PulseEditField,
        label: &str,
        placeholder: &str,
        box_r: D2D_RECT_F,
        clear_r: D2D_RECT_F,
        alpha: f32,
    ) {
        let a = alpha.clamp(0.0, 1.0);
        let focused = self.pulse_ui.active_field == field;
        let value = match field {
            PulseEditField::GitHub => self.pulse_ui.github_draft.clone(),
            PulseEditField::YouTube => self.pulse_ui.youtube_draft.clone(),
            PulseEditField::X => self.pulse_ui.x_draft.clone(),
        };

        self.surface.draw_text_themed(
            cfg,
            label,
            &self.fmt_tiny,
            rect_f(box_r.left + 2.0, box_r.top - 16.0, 140.0, 15.0),
            if focused {
                (0.94, 0.96, 0.99, 0.96 * a)
            } else {
                (0.66, 0.69, 0.76, 0.88 * a)
            },
        );

        self.surface.fill_rounded_rect(
            box_r,
            10.0,
            (
                12.0 / 255.0,
                13.0 / 255.0,
                17.0 / 255.0,
                if focused { 0.88 } else { 0.68 } * a,
            ),
        );
        self.surface.stroke_rounded_rect(
            box_r,
            10.0,
            if focused { 1.25 } else { 0.85 },
            if focused {
                (228.0 / 255.0, 228.0 / 255.0, 231.0 / 255.0, 0.56 * a)
            } else {
                (1.0, 1.0, 1.0, 0.11 * a)
            },
        );

        // Leading '@' badge
        self.surface.draw_text_themed(
            cfg,
            "@",
            &self.fmt_title,
            rect_f(box_r.left + 12.0, box_r.top, 18.0, box_r.bottom - box_r.top),
            (0.60, 0.63, 0.70, 0.90 * a),
        );

        let text_x = box_r.left + 30.0;
        let text_w = (clear_r.left - 8.0 - text_x).max(60.0);
        let text_r = rect_f(text_x, box_r.top, text_w, box_r.bottom - box_r.top);
        if value.is_empty() {
            self.surface.draw_text_themed(
                cfg,
                placeholder,
                &self.fmt_sub,
                text_r,
                (0.52, 0.55, 0.62, 0.82 * a),
            );
        } else {
            self.surface.draw_text_themed(
                cfg,
                &value,
                &self.fmt_title,
                text_r,
                (0.96, 0.97, 0.99, 0.98 * a),
            );
        }

        if focused && self.pulse_ui.caret_on {
            let measured = if value.is_empty() {
                0.0
            } else {
                measure_text_width_with_trailing(gfx, &value, &self.fmt_title)
            };
            let cx = (text_x + measured + 1.0).min(text_r.right - 2.0);
            self.surface.draw_line(
                cx,
                box_r.top + 7.0,
                cx,
                box_r.bottom - 7.0,
                1.5,
                (228.0 / 255.0, 228.0 / 255.0, 231.0 / 255.0, 0.95 * a),
            );
        }

        self.hits.push(HitBox {
            rect: box_r,
            target: HitTarget::PulseFocusField(field),
        });

        if !value.is_empty() {
            let clr_hov = self
                .mouse_pos
                .is_some_and(|(mx, my)| point_in_rect(mx, my, clear_r));
            self.surface.fill_rounded_rect(
                clear_r,
                7.0,
                (1.0, 1.0, 1.0, if clr_hov { 0.14 } else { 0.06 } * a),
            );
            self.draw_close_x_icon(
                (clear_r.left + clear_r.right) * 0.5,
                (clear_r.top + clear_r.bottom) * 0.5,
                3.4,
                (0.84, 0.87, 0.93, 0.90 * a),
            );
            self.hits.push(HitBox {
                rect: clear_r,
                target: HitTarget::PulseClearField(field),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::island::{CONTENT_TOP_OFFSET, DETAIL_W, ISLAND_HOST_H, TOP_MARGIN};
    use crate::sys::pulse::{PulseGitHubStats, PulseXStats, PulseYouTubeStats};

    #[test]
    fn pulse_view_and_edit_layouts_fit_inside_detail_bounds_without_overlap() {
        assert!(TOP_MARGIN + PULSE_EXPANDED_H <= ISLAND_HOST_H as f32);
        let x0 = 10.0;
        let y0 = TOP_MARGIN;
        let content_y = y0 + CONTENT_TOP_OFFSET;
        let pill_bottom = y0 + PULSE_EXPANDED_H;

        let hdr = pulse_header_controls(x0, y0, DETAIL_W);
        assert!(hdr.refresh_r.right < hdr.edit_r.left);
        assert!(hdr.edit_r.right < hdr.settings_r.left);
        assert!(hdr.settings_r.right <= x0 + DETAIL_W);

        // Verify both 52-week and 53-week full-year calendars + 2 spacious bottom cards fit cleanly
        for weeks in [52usize, 53usize] {
            let lay = pulse_view_layout(x0, content_y, DETAIL_W, weeks);
            // Header Refresh/Edit/Settings buttons sit strictly above the clickable heatmap card
            assert!(hdr.refresh_r.bottom < lay.matrix_card_r.top);
            assert!(hdr.edit_r.bottom < lay.matrix_card_r.top);
            assert!(hdr.settings_r.bottom < lay.matrix_card_r.top);

            assert!(lay.matrix_card_r.left >= x0 + 12.0);
            assert!(lay.matrix_card_r.right <= x0 + DETAIL_W - 12.0);
            assert!(lay.matrix_card_r.bottom < lay.youtube_card_r.top);
            // 2 equal-width bottom cards (YouTube + X) side-by-side spanning matrix card width
            assert!(lay.youtube_card_r.right < lay.x_card_r.left);
            let yt_w = lay.youtube_card_r.right - lay.youtube_card_r.left;
            let x_w = lay.x_card_r.right - lay.x_card_r.left;
            assert!((yt_w - x_w).abs() < 0.01);
            assert!((lay.x_card_r.right - lay.matrix_card_r.right).abs() < 0.01);
            assert!(lay.youtube_card_r.bottom <= pill_bottom - 8.0);
            assert!(lay.x_card_r.bottom <= pill_bottom - 8.0);

            // Verify all 52/53 x 7 cells + month row stay strictly inside matrix_card_r
            let last_cell_right = lay.grid_origin_x
                + (lay.grid_cols - 1) as f32 * (lay.cell_size + lay.col_gap)
                + lay.cell_size;
            let last_cell_bottom = lay.grid_origin_y
                + (PULSE_HEATMAP_ROWS - 1) as f32 * (lay.cell_size + lay.row_gap)
                + lay.cell_size;
            assert!(lay.cell_size >= 6.5 && lay.cell_size <= 7.0);
            assert!(lay.grid_origin_x >= lay.matrix_card_r.left + 8.0);
            assert!(last_cell_right <= lay.matrix_card_r.right - 8.0);
            assert!(lay.month_row_y > lay.stats_row_y + 20.0);
            assert!(lay.grid_origin_y >= lay.month_row_y + 14.0);
            assert!(last_cell_bottom <= lay.matrix_card_r.bottom - 8.0);
        }

        // Top GitHub heatmap card opens allowlisted profile URL when configured, else opens editor
        assert!(matches!(
            pulse_heatmap_card_target("@imnotchalz"),
            HitTarget::External(IslandAction::OpenPulseExternalUrl(ref u))
                if u == "https://github.com/imnotchalz"
        ));
        assert!(matches!(
            pulse_heatmap_card_target(""),
            HitTarget::PulseStartEdit(PulseEditField::GitHub)
        ));
        assert!(matches!(
            pulse_heatmap_card_target("../bad"),
            HitTarget::PulseStartEdit(PulseEditField::GitHub)
        ));

        // Verify 3-field inline editor fits inside Pulse view height with zero overlap
        let edit = pulse_edit_layout(x0, content_y, DETAIL_W);
        assert!(edit.cancel_r.right < edit.save_r.left);
        assert!(edit.save_r.bottom + 8.0 <= edit.gh_input_r.top - 16.0);
        assert!(edit.gh_input_r.bottom + 6.0 <= edit.yt_input_r.top - 16.0);
        assert!(edit.yt_input_r.bottom + 6.0 <= edit.x_input_r.top - 16.0);
        assert!(edit.x_input_r.bottom + 6.0 <= edit.hint_r.top);
        assert!(edit.hint_r.bottom <= edit.card_r.bottom - 4.0);
        assert!(edit.card_r.bottom <= pill_bottom - 8.0);
    }

    #[test]
    fn pulse_edit_state_cycles_3_fields_with_tab_and_shift_tab_validates_and_rolls_back() {
        let mut ui = PulseUiState::default();
        ui.open_edit("", "", "", PulseEditField::GitHub);
        assert!(ui.editing);
        assert_eq!(ui.active_field, PulseEditField::GitHub);

        for ch in "@imnotchalz".chars() {
            assert!(ui.on_char(ch));
        }

        // Tab cycles GitHub -> YouTube -> X -> GitHub
        assert_eq!(
            ui.on_key_down(VK_TAB, false, false, Instant::now()),
            PulseKeyOutcome::Changed
        );
        assert_eq!(ui.active_field, PulseEditField::YouTube);
        for ch in "imnotchalz".chars() {
            assert!(ui.on_char(ch));
        }

        assert_eq!(
            ui.on_key_down(VK_TAB, false, false, Instant::now()),
            PulseKeyOutcome::Changed
        );
        assert_eq!(ui.active_field, PulseEditField::X);
        for ch in "@chalz_x".chars() {
            assert!(ui.on_char(ch));
        }

        assert_eq!(
            ui.on_key_down(VK_TAB, false, false, Instant::now()),
            PulseKeyOutcome::Changed
        );
        assert_eq!(ui.active_field, PulseEditField::GitHub);

        // Shift+Tab cycles backward GitHub -> X -> YouTube -> GitHub
        assert_eq!(
            ui.on_key_down(VK_TAB, false, true, Instant::now()),
            PulseKeyOutcome::Changed
        );
        assert_eq!(ui.active_field, PulseEditField::X);
        assert_eq!(
            ui.on_key_down(VK_TAB, false, true, Instant::now()),
            PulseKeyOutcome::Changed
        );
        assert_eq!(ui.active_field, PulseEditField::YouTube);

        // Enter emits Save for all 3 while keeping editor open until persistence confirms success
        assert_eq!(
            ui.on_key_down(VK_RETURN, false, false, Instant::now()),
            PulseKeyOutcome::Save {
                github: "imnotchalz".into(),
                youtube: "imnotchalz".into(),
                x: "chalz_x".into(),
            }
        );
        assert!(ui.editing);

        // Failed save keeps edit mode open with visible error
        ui.fail_save("Could not save settings".into());
        assert!(ui.editing);
        assert_eq!(
            ui.validation_error.as_deref(),
            Some("Could not save settings")
        );

        // Successful save closes edit mode cleanly
        ui.finish_saved("imnotchalz".into(), "imnotchalz".into(), "chalz_x".into());
        assert!(!ui.editing);
        assert!(ui.validation_error.is_none());

        // Invalid X handle blocks save, focuses X field, and surfaces validation error
        ui.open_edit("imnotchalz", "imnotchalz", "bad-dash", PulseEditField::GitHub);
        assert_eq!(
            ui.on_key_down(VK_RETURN, false, false, Instant::now()),
            PulseKeyOutcome::Changed
        );
        assert!(ui.editing);
        assert_eq!(ui.active_field, PulseEditField::X);
        assert!(ui.validation_error.is_some());

        // Escape cancels cleanly
        assert_eq!(
            ui.on_key_down(VK_ESCAPE, false, false, Instant::now()),
            PulseKeyOutcome::Cancel
        );
        assert!(!ui.editing);
        assert!(ui.validation_error.is_none());
    }

    #[test]
    fn pulse_paste_sanitizes_and_extracts_github_youtube_x_and_twitter_urls() {
        // GitHub strips leading '@', drops illegal chars/spaces/second line, clamps to 39
        assert_eq!(
            sanitize_paste_for_field("  @Chalz-Dev!@# extra\nignored", PulseEditField::GitHub, 0),
            "Chalz-Devextra"
        );
        let long_gh = "a".repeat(60);
        assert_eq!(
            sanitize_paste_for_field(&long_gh, PulseEditField::GitHub, 0).len(),
            39
        );
        assert_eq!(
            sanitize_paste_for_field(&long_gh, PulseEditField::GitHub, 35).len(),
            4
        );

        // YouTube allows [A-Za-z0-9._-], strips leading '@' when empty, clamps to 64
        assert_eq!(
            sanitize_paste_for_field("@My_Chan.01-test?sub=1", PulseEditField::YouTube, 0),
            "My_Chan.01-testsub1"
        );
        let long_yt = "b".repeat(80);
        assert_eq!(
            sanitize_paste_for_field(&long_yt, PulseEditField::YouTube, 0).len(),
            64
        );

        // X allows ONLY [A-Za-z0-9_], strips leading '@', clamps to 15
        assert_eq!(
            sanitize_paste_for_field("  @Chalz_01-bad! ", PulseEditField::X, 0),
            "Chalz_01bad"
        );
        let long_x = "z".repeat(25);
        assert_eq!(
            sanitize_paste_for_field(&long_x, PulseEditField::X, 0).len(),
            15
        );
        assert_eq!(
            sanitize_paste_for_field(&long_x, PulseEditField::X, 12).len(),
            3
        );

        let mut ui = PulseUiState::default();
        ui.open_edit("", "", "", PulseEditField::X);
        assert_eq!(
            ui.on_key_down(VK_V, true, false, Instant::now()),
            PulseKeyOutcome::Paste
        );
        assert!(ui.suppress_next_ctrl_v_char);
        assert!(ui.paste_text("https://x.com/imnotchalz/status/12345"));
        assert_eq!(ui.x_draft, "imnotchalz");

        // Smart URL extraction on paste across GitHub, YouTube, x.com, and twitter.com
        assert_eq!(
            sanitize_paste_for_field(
                "https://github.com/imnotchalz/ChalzDock",
                PulseEditField::GitHub,
                0
            ),
            "imnotchalz"
        );
        assert_eq!(
            sanitize_paste_for_field(
                "http://www.github.com/Chalz-Dev?tab=repositories",
                PulseEditField::GitHub,
                0
            ),
            "Chalz-Dev"
        );
        assert_eq!(
            sanitize_paste_for_field(
                "https://www.youtube.com/@imnotchalz/videos?sub_confirmation=1",
                PulseEditField::YouTube,
                0
            ),
            "imnotchalz"
        );
        assert_eq!(
            sanitize_paste_for_field(
                "http://youtube.com/@Chalz_Dev.01",
                PulseEditField::YouTube,
                0
            ),
            "Chalz_Dev.01"
        );
        assert_eq!(
            sanitize_paste_for_field(
                "https://x.com/imnotchalz?s=20",
                PulseEditField::X,
                0
            ),
            "imnotchalz"
        );
        assert_eq!(
            sanitize_paste_for_field(
                "https://twitter.com/Chalz_01/status/999",
                PulseEditField::X,
                0
            ),
            "Chalz_01"
        );
        assert_eq!(
            sanitize_paste_for_field(
                "http://mobile.twitter.com/@chalz_dev",
                PulseEditField::X,
                0
            ),
            "chalz_dev"
        );

        // M2: Pasting a matching platform URL onto a non-empty draft replaces the entire draft
        ui.open_edit("imnotchalz", "imnotchalz", "imnotchalz", PulseEditField::X);
        assert!(ui.paste_text("https://x.com/newuser"));
        assert_eq!(ui.x_draft, "newuser");

        ui.focus_field(PulseEditField::GitHub);
        assert!(ui.paste_text("www.github.com/octocat"));
        assert_eq!(ui.github_draft, "octocat");

        // M2: Unrecognized or wrong-platform URLs are rejected cleanly without mutating the draft
        assert!(!ui.paste_text("https://gitlab.com/foo"));
        assert_eq!(ui.github_draft, "octocat");
        assert!(!ui.paste_text("gitlab.com/foo"));
        assert_eq!(ui.github_draft, "octocat");

        ui.focus_field(PulseEditField::X);
        assert!(!ui.paste_text("https://github.com/octocat"));
        assert_eq!(ui.x_draft, "newuser");
        assert!(!ui.paste_text("https://gitlab.com/foo"));
        assert_eq!(ui.x_draft, "newuser");
    }

    #[test]
    fn pulse_subtitles_and_dock_summary_format_cleanly_including_x_fallback() {
        let empty = PulseSnapshot::default();
        assert!(!format_hub_pulse_subtitle(&empty).is_empty());
        let (badge, tip_avail, active) = format_dock_pulse_summary(&empty, true);
        assert_eq!(badge, "\u{2014}");
        assert_eq!(tip_avail, tr("dock.tooltip.pulse_configure"));
        assert!(!active);

        let (_badge_unavail, tip_unavail, active_unavail) =
            format_dock_pulse_summary(&empty, false);
        assert_eq!(tip_unavail, tr("dock.pulse.configure_in_island"));
        assert!(!active_unavail);

        // X-only fallback when GitHub and YouTube are empty
        let x_only = PulseSnapshot {
            x_handle: "imnotchalz".into(),
            x: Some(PulseXStats {
                handle: "imnotchalz".into(),
                followers: 12_450,
                followers_display: "12.5K".into(),
            }),
            has_data: true,
            ..Default::default()
        };
        let x_sub = format_hub_pulse_subtitle(&x_only);
        assert!(x_sub.contains("12.5K"));
        let (x_badge, x_tip, x_active) = format_dock_pulse_summary(&x_only, true);
        assert_eq!(x_badge, "12.5K");
        assert!(x_tip.contains("12.5K"));
        assert!(x_active);

        // Full 3-platform snapshot
        let full = PulseSnapshot {
            github_user: "imnotchalz".into(),
            youtube_handle: "imnotchalz".into(),
            x_handle: "imnotchalz".into(),
            github: Some(PulseGitHubStats {
                username: "imnotchalz".into(),
                today_commits: 4,
                week_commits: 19,
                year_commits: 840,
                streak_days: 14,
                grid_cells: vec![],
            }),
            youtube: Some(PulseYouTubeStats {
                handle: "imnotchalz".into(),
                subscriber_display: "7.42K".into(),
                raw_label: "7.42 thousand subscribers".into(),
            }),
            x: Some(PulseXStats {
                handle: "imnotchalz".into(),
                followers: 12_450,
                followers_display: "12.5K".into(),
            }),
            updated_unix: 100,
            has_data: true,
            loading: false,
            error: None,
        };
        let sub = format_hub_pulse_subtitle(&full);
        assert!(sub.contains("14") && sub.contains("7.42K"));
        let (badge2, tip2, active2) = format_dock_pulse_summary(&full, true);
        assert_eq!(badge2, "14d");
        assert!(tip2.contains("14") && tip2.contains("7.42K") && tip2.contains("12.5K"));
        assert!(active2);

        // All 12 localized month abbreviations resolve cleanly
        for m in 1..=12 {
            assert!(!localized_month_abbr(m).is_empty());
        }
    }
}
