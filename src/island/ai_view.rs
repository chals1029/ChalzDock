use super::{
    account_chip_base_width, detail_header_back_rect, detail_header_settings_rect, usage_color,
    visible_account_window, DynamicIslandView, HitBox, HitTarget, IslandAction, DETAIL_HEADER_H,
    DETAIL_HEADER_TOP,
};
use crate::ai::analytics::{AiActivityRange, ProviderAnalyticsSnapshot};
use crate::ai::quota::{AiQuotaManager, ProviderUsageState, QuotaWindow, UsageFailure};
use crate::ai::reset_time;
use crate::ai::store::{AiProvider, MAX_SLOTS_PER_PROVIDER};
use crate::config::AppConfig;
use crate::gfx::dcomp::{point_in_rect, rect_f, GlassButtonStyle};
use crate::i18n::{tr, tr_fmt};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::System::Time::DYNAMIC_TIME_ZONE_INFORMATION;

pub(super) const AI_EXPANDED_H: f32 = 428.0;

pub(super) fn provider_tab_label(provider: AiProvider) -> &'static str {
    match provider {
        AiProvider::Claude => "Claude",
        AiProvider::Codex => "ChatGPT",
    }
}

pub(super) fn provider_accent_rgb(provider: AiProvider) -> (f32, f32, f32) {
    match provider {
        AiProvider::Claude => (224.0 / 255.0, 122.0 / 255.0, 95.0 / 255.0), // Warm Coral #E07A5F
        AiProvider::Codex => (16.0 / 255.0, 185.0 / 255.0, 129.0 / 255.0),  // Emerald #10B981
    }
}

pub(super) fn format_compact_tokens(tokens: u64) -> String {
    if tokens >= 1_000_000_000 {
        format!("{:.1}B", tokens as f64 / 1_000_000_000.0)
    } else if tokens >= 1_000_000 {
        format!("{:.1}M", tokens as f64 / 1_000_000.0)
    } else if tokens >= 10_000 {
        format!("{:.0}K", tokens as f64 / 1_000.0)
    } else if tokens >= 1_000 {
        format!("{:.1}K", tokens as f64 / 1_000.0)
    } else {
        tokens.to_string()
    }
}

pub(super) fn format_count(n: u32) -> String {
    let s = n.to_string();
    let len = s.len();
    if len <= 3 {
        return s;
    }
    let mut out = String::with_capacity(len + len / 3);
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (len - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

pub(super) fn format_spend_usd(usd: f64) -> String {
    if usd < 0.005 {
        "$0.00".to_string()
    } else {
        format!("${usd:.2}")
    }
}

pub(super) fn format_delta_badge(delta: Option<i32>) -> Option<(String, (f32, f32, f32))> {
    let pct = delta?;
    if pct >= 0 {
        Some((
            format!("\u{2197} {pct}%"),
            (228.0 / 255.0, 228.0 / 255.0, 231.0 / 255.0), // Platinum #E4E4E7
        ))
    } else {
        Some((
            format!("\u{2198} {}%", pct.saturating_abs()),
            (158.0 / 255.0, 163.0 / 255.0, 176.0 / 255.0), // Muted ink #9EA3B0
        ))
    }
}

pub(super) fn format_active_summary(mins: u32, runs: u32) -> String {
    if mins == 0 && runs == 0 {
        return tr("island.ai.no_runs_today").to_string();
    }
    let dur = if mins >= 60 {
        let h = mins / 60;
        let m = mins % 60;
        if m == 0 {
            format!("{h}h")
        } else {
            format!("{h}h {m}m")
        }
    } else {
        format!("{mins}m")
    };
    let run_lbl = if runs == 1 {
        tr("island.ai.one_run").to_string()
    } else {
        let rs = runs.to_string();
        tr_fmt("island.ai.n_runs", &[("count", &rs)])
    };
    tr_fmt("island.ai.active_summary", &[("dur", &dur), ("runs", &run_lbl)])
}

pub(super) fn format_hub_ai_subtitle(
    provider: AiProvider,
    snap: &ProviderAnalyticsSnapshot,
    quota_used: Option<f32>,
    needs_sign_in: bool,
) -> String {
    let name = provider_tab_label(provider);
    if let Some(proj) = &snap.working_project {
        let short_proj: String = proj.chars().take(10).collect();
        return tr_fmt("island.ai.working", &[("proj", &short_proj)]);
    }
    if let Some(used) = quota_used {
        return format!("{name} \u{00B7} {}%", (used * 100.0).round() as i32);
    }
    if snap.total_tokens > 0 {
        return format!("{name} \u{00B7} {}", format_compact_tokens(snap.total_tokens));
    }
    if needs_sign_in {
        return tr_fmt("island.ai.sign_in_sub", &[("name", name)]);
    }
    name.to_string()
}

pub(super) fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let taken: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{taken}\u{2026}")
    } else {
        taken
    }
}

fn quota_window_title(label: &str) -> String {
    let trimmed = label.trim();
    let lower = trimmed.to_ascii_lowercase();
    let tokens: Vec<&str> = lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| !t.is_empty())
        .collect();
    let has_tok = |needle: &str| tokens.contains(&needle);
    let has_pair = |a: &str, b: &str| tokens.windows(2).any(|w| w[0] == a && w[1] == b);
    if has_tok("5h") || has_pair("5", "h") || has_pair("5", "hour") || has_tok("session") {
        tr("island.ai.session_5h").to_string()
    } else if has_tok("7d")
        || has_pair("7", "d")
        || has_pair("7", "day")
        || has_tok("weekly")
        || has_tok("week")
    {
        tr("island.ai.weekly_quota").to_string()
    } else if !trimmed.is_empty() {
        trimmed.to_ascii_uppercase()
    } else {
        tr("island.ai.quota").to_string()
    }
}

/// When a limit resets, as shown.
#[derive(Debug, Clone, PartialEq)]
enum LimitReset {
    /// The provider gave no usable time.
    Unknown,
    /// The deadline passed and no newer reading has arrived, so the percentage is still the old one.
    Passed { due: String },
    In { left: String, at: String },
}

#[derive(Debug, Clone, PartialEq)]
struct LimitRow {
    title: String,
    used: f32,
    reset: LimitReset,
}

/// Everything time-dependent in the limits section, already formatted for the local clock.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct AiLimits {
    rows: Vec<LimitRow>,
    stale: bool,
    freshness: String,
}

impl AiLimits {
    fn new(
        state: &ProviderUsageState,
        now: i64,
        zone: Option<&DYNAMIC_TIME_ZONE_INFORMATION>,
    ) -> Self {
        let row = |win: &QuotaWindow| {
            let at = win
                .resets_at
                .and_then(|t| Some((t, reset_time::format_local_moment(t, now, zone)?)));
            LimitRow {
                title: quota_window_title(&win.label),
                used: win.used.clamp(0.0, 1.0),
                reset: match at {
                    None => LimitReset::Unknown,
                    Some((t, due)) if t <= now => LimitReset::Passed { due },
                    Some((t, at)) => LimitReset::In {
                        left: reset_time::format_remaining(t - now),
                        at,
                    },
                },
            }
        };
        let stale = state.is_stale_at(now);
        let seen = state.observed_at.and_then(|t| {
            if stale {
                reset_time::format_local_moment(t, now, zone)
            } else {
                reset_time::format_local_clock(t, zone)
            }
        });
        let freshness = match seen {
            Some(time) if stale => tr_fmt("island.ai.cached_at", &[("time", &time)]),
            Some(time) => tr_fmt("island.ai.updated_at", &[("time", &time)]),
            None => tr("island.ai.cached").to_string(),
        };
        Self {
            rows: state.windows.iter().take(MAX_LIMIT_PANELS).map(row).collect(),
            stale,
            freshness,
        }
    }
}

/// Text for the limits area when there is nothing to show in it.
fn no_reading_text(state: &ProviderUsageState, provider: AiProvider) -> String {
    let name = [("provider", provider_tab_label(provider))];
    match state.failure {
        _ if state.loading => {
            tr_fmt("island.ai.syncing_quota", &[("provider", provider.display_name())])
        }
        Some(UsageFailure::Offline) => tr_fmt("island.ai.fail_offline", &name),
        Some(UsageFailure::Unavailable) => tr_fmt("island.ai.fail_unavailable", &name),
        None => tr("island.ai.quota_unavail").to_string(),
    }
}

fn plan_label(plan: &str) -> String {
    let mut chars = plan.trim().chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

#[derive(Debug, Clone, Copy)]
pub(super) struct AiHeaderLayout {
    pub switcher_trough_r: D2D_RECT_F,
    pub provider_pills: [D2D_RECT_F; 2],
    pub refresh_r: D2D_RECT_F,
    pub more_r: D2D_RECT_F,
    pub streak_r: D2D_RECT_F,
    pub working_r: Option<D2D_RECT_F>,
    #[cfg(test)]
    pub settings_r: D2D_RECT_F,
}

pub(super) fn ai_header_layout(
    x0: f32,
    y0: f32,
    w: f32,
    has_streak: bool,
    working_project: Option<&str>,
) -> AiHeaderLayout {
    let back_r = detail_header_back_rect(x0, y0);
    let settings_r = detail_header_settings_rect(x0, y0, w);
    let btn_sz = 28.0;
    let cy = y0 + DETAIL_HEADER_TOP + (DETAIL_HEADER_H - btn_sz) * 0.5;

    let switcher_w = 186.0;
    let switcher_trough_r = rect_f(back_r.right + 8.0, cy, switcher_w, btn_sz);
    let pad = 3.0;
    let seg_gap = 2.0;
    let pill_w = (switcher_w - pad * 2.0 - seg_gap) * 0.5;
    let pill_h = btn_sz - pad * 2.0;
    let provider_pills = [
        rect_f(
            switcher_trough_r.left + pad,
            switcher_trough_r.top + pad,
            pill_w,
            pill_h,
        ),
        rect_f(
            switcher_trough_r.left + pad + pill_w + seg_gap,
            switcher_trough_r.top + pad,
            pill_w,
            pill_h,
        ),
    ];

    let more_r = rect_f(settings_r.left - 6.0 - btn_sz, cy, btn_sz, btn_sz);
    let refresh_r = rect_f(more_r.left - 6.0 - btn_sz, cy, btn_sz, btn_sz);

    let badge_h = 24.0;
    let badge_y = y0 + DETAIL_HEADER_TOP + (DETAIL_HEADER_H - badge_h) * 0.5;
    let streak_w = if has_streak { 48.0 } else { 0.0 };
    let streak_r = if has_streak {
        rect_f(refresh_r.left - 8.0 - streak_w, badge_y, streak_w, badge_h)
    } else {
        rect_f(refresh_r.left, badge_y, 0.0, badge_h)
    };

    let right_limit = if has_streak {
        streak_r.left - 6.0
    } else {
        refresh_r.left - 8.0
    };
    let left_limit = switcher_trough_r.right + 10.0;
    let max_work_w = (right_limit - left_limit).max(0.0);
    let working_r = working_project.and_then(|proj| {
        if max_work_w < 96.0 {
            return None;
        }
        let est_w = (78.0 + proj.chars().count().min(18) as f32 * 5.8).clamp(96.0, max_work_w);
        Some(rect_f(right_limit - est_w, badge_y, est_w, badge_h))
    });

    AiHeaderLayout {
        switcher_trough_r,
        provider_pills,
        refresh_r,
        more_r,
        streak_r,
        working_r,
        #[cfg(test)]
        settings_r,
    }
}

const MAX_LIMIT_PANELS: usize = 2;
const PANEL_GAP: f32 = 8.0;

#[derive(Debug, Clone, Copy)]
pub(super) struct AiBentoLayout {
    pub account_bar_r: Option<D2D_RECT_F>,
    /// Plan and freshness on the left, Banked resets on the right.
    pub status_r: D2D_RECT_F,
    pub limits_r: D2D_RECT_F,
    pub activity_card: D2D_RECT_F,
    pub range_trough_r: D2D_RECT_F,
    pub range_segs: [D2D_RECT_F; 4],
    pub plot_rect: D2D_RECT_F,
    pub today_card: D2D_RECT_F,
    pub timeline_track: D2D_RECT_F,
    pub totals_card: D2D_RECT_F,
}

/// One limit fills the row; two share it.
fn limit_panels(limits_r: D2D_RECT_F, count: usize) -> Vec<D2D_RECT_F> {
    let n = count.clamp(1, MAX_LIMIT_PANELS);
    let gaps = PANEL_GAP * (n - 1) as f32;
    let w = (limits_r.right - limits_r.left - gaps) / n as f32;
    (0..n)
        .map(|i| {
            rect_f(
                limits_r.left + i as f32 * (w + PANEL_GAP),
                limits_r.top,
                w,
                limits_r.bottom - limits_r.top,
            )
        })
        .collect()
}

fn banked_resets_rect(status_r: D2D_RECT_F) -> D2D_RECT_F {
    let w = 112.0;
    rect_f(status_r.right - w, status_r.top, w, status_r.bottom - status_r.top)
}

pub(super) fn ai_bento_layout(
    x0: f32,
    content_y: f32,
    w: f32,
    account_bar_open: bool,
) -> AiBentoLayout {
    let pad = 14.0;
    let gap = PANEL_GAP;
    let inner_x = x0 + pad;
    let inner_w = (w - pad * 2.0).max(320.0);

    // The account bar borrows its height from the chart, so the limits never shrink.
    let (account_bar_r, status_y, activity_h) = if account_bar_open {
        let bar = rect_f(inner_x, content_y + 2.0, inner_w, 30.0);
        (Some(bar), bar.bottom + 6.0, 110.0)
    } else {
        (None, content_y + 2.0, 146.0)
    };

    let status_r = rect_f(inner_x, status_y, inner_w, 24.0);
    let limits_r = rect_f(inner_x, status_r.bottom + 6.0, inner_w, 106.0);

    let act_y = limits_r.bottom + gap;
    let today_w = 208.0;
    let activity_w = (inner_w - gap - today_w).max(100.0);
    let activity_card = rect_f(inner_x, act_y, activity_w, activity_h);
    let today_card = rect_f(activity_card.right + gap, act_y, today_w, activity_h);
    let totals_card = rect_f(inner_x, activity_card.bottom + gap, inner_w, 64.0);

    let range_w = 132.0;
    let range_h = 22.0;
    let range_trough_r = rect_f(
        activity_card.right - 10.0 - range_w,
        activity_card.top + 8.0,
        range_w,
        range_h,
    );
    let rpad = 2.0;
    let rgap = 2.0;
    let rseg_w = (range_w - rpad * 2.0 - rgap * 3.0) / 4.0;
    let rseg_h = range_h - rpad * 2.0;
    let range_segs = std::array::from_fn(|i| {
        rect_f(
            range_trough_r.left + rpad + i as f32 * (rseg_w + rgap),
            range_trough_r.top + rpad,
            rseg_w,
            rseg_h,
        )
    });

    let plot_rect = rect_f(
        activity_card.left + 12.0,
        activity_card.top + 36.0,
        (activity_w - 24.0).max(76.0),
        (activity_h - 58.0).max(40.0),
    );

    // Center the timeline with its labels in the space under the card header.
    let track_h = 22.0;
    let timeline_track = rect_f(
        today_card.left + 12.0,
        today_card.top + 26.0 + (activity_h - 26.0 - track_h) * 0.5,
        today_w - 24.0,
        track_h,
    );

    AiBentoLayout {
        account_bar_r,
        status_r,
        limits_r,
        activity_card,
        range_trough_r,
        range_segs,
        plot_rect,
        today_card,
        timeline_track,
        totals_card,
    }
}

pub(super) fn hovered_activity_bucket(
    plot_rect: D2D_RECT_F,
    mouse_pos: Option<(f32, f32)>,
    bucket_count: usize,
) -> Option<usize> {
    if bucket_count == 0 {
        return None;
    }
    let (mx, my) = mouse_pos?;
    if !point_in_rect(mx, my, plot_rect) {
        return None;
    }
    let pw = (plot_rect.right - plot_rect.left).max(1.0);
    let slot_w = pw / bucket_count as f32;
    let idx = ((mx - plot_rect.left) / slot_w).floor() as isize;
    if idx < 0 || idx as usize >= bucket_count {
        None
    } else {
        Some(idx as usize)
    }
}

fn current_day_fraction() -> f32 {
    let st = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    let mins = f32::from(st.wHour) * 60.0 + f32::from(st.wMinute);
    (mins / 1440.0).clamp(0.0, 1.0)
}

impl DynamicIslandView {
    /// Custom AI Analytics header right of the `<` back button and left of Settings gear.
    pub(super) fn draw_ai_header_controls(
        &mut self,
        cfg: &AppConfig,
        x0: f32,
        y0: f32,
        w: f32,
        alpha: f32,
    ) {
        let a = alpha.clamp(0.0, 1.0);
        let provider = self.active_ai_provider();
        let snap = &self.ai_analytics_snap;
        let has_streak = snap.streak_days > 0;
        let working_proj = snap.working_project.as_deref();
        let hdr = ai_header_layout(x0, y0, w, has_streak, working_proj);

        // 1. Provider switcher pill (Claude | ChatGPT)
        self.draw_glass_plate(hdr.switcher_trough_r, 14.0, a, 0.28);
        for (idx, prov) in AiProvider::ALL.into_iter().enumerate() {
            let pr = hdr.provider_pills[idx];
            let is_sel = prov == provider;
            let hov = self
                .mouse_pos
                .is_some_and(|(mx, my)| point_in_rect(mx, my, pr));
            if is_sel {
                self.surface.draw_glass_button_capsule(
                    cfg,
                    pr,
                    11.0,
                    GlassButtonStyle::LightGlass,
                    if hov { 0.5 } else { 0.0 },
                    0.0,
                    a,
                );
            } else if hov {
                self.surface
                    .fill_rounded_rect(pr, 11.0, (1.0, 1.0, 1.0, 0.09 * a));
            }
            if is_sel && prov == AiProvider::Codex {
                // The ChatGPT mark is white, so it needs a dark disc on the light selected pill.
                self.surface.fill_ellipse(
                    pr.left + 14.0,
                    pr.top + 11.0,
                    8.5,
                    8.5,
                    (20.0 / 255.0, 22.0 / 255.0, 27.0 / 255.0, a),
                );
            }
            if let Some(bmp) = self.ai_logos.get(&prov) {
                self.surface
                    .draw_bitmap(bmp, rect_f(pr.left + 7.0, pr.top + 4.0, 14.0, 14.0), a);
            }
            self.surface.draw_text(
                provider_tab_label(prov),
                &self.fmt_tiny,
                rect_f(pr.left + 25.0, pr.top, (pr.right - pr.left - 28.0).max(24.0), 22.0),
                if is_sel {
                    (20.0 / 255.0, 22.0 / 255.0, 27.0 / 255.0, a)
                } else {
                    (0.86, 0.89, 0.95, if hov { 0.98 } else { 0.78 } * a)
                },
            );
            self.hits.push(HitBox {
                rect: pr,
                target: HitTarget::SelectAiProvider(idx),
            });
        }

        // 2. Live Working · <project> pill
        if let (Some(proj), Some(wr)) = (working_proj, hdr.working_r) {
            self.surface.fill_rounded_rect(
                wr,
                12.0,
                (249.0 / 255.0, 115.0 / 255.0, 22.0 / 255.0, 0.14 * a),
            );
            self.surface.stroke_rounded_rect(
                wr,
                12.0,
                0.85,
                (249.0 / 255.0, 115.0 / 255.0, 22.0 / 255.0, 0.36 * a),
            );
            let dot_y = (wr.top + wr.bottom) * 0.5;
            self.surface.fill_ellipse(
                wr.left + 11.0,
                dot_y,
                3.0,
                3.0,
                (249.0 / 255.0, 115.0 / 255.0, 22.0 / 255.0, 0.98 * a),
            );
            let short_p = truncate_chars(proj, 16);
            let lbl = tr_fmt("island.ai.working", &[("proj", &short_p)]);
            self.surface.draw_text_themed(
                cfg,
                &lbl,
                &self.fmt_tiny,
                rect_f(
                    wr.left + 19.0,
                    wr.top,
                    (wr.right - wr.left - 26.0).max(40.0),
                    24.0,
                ),
                (0.98, 0.88, 0.78, 0.96 * a),
            );
        }

        // 3. Flame streak pill
        if has_streak {
            let sr = hdr.streak_r;
            self.draw_glass_plate(sr, 12.0, a, 0.28);
            self.draw_flame_icon(
                sr.left + 13.0,
                (sr.top + sr.bottom) * 0.5,
                (249.0 / 255.0, 115.0 / 255.0, 22.0 / 255.0, 0.96 * a),
            );
            self.surface.draw_text_themed(
                cfg,
                &format!("{}d", snap.streak_days),
                &self.fmt_tiny,
                rect_f(sr.left + 21.0, sr.top, (sr.right - sr.left - 24.0).max(16.0), 24.0),
                (0.95, 0.96, 0.99, 0.95 * a),
            );
        }

        // 4. Icon-only Refresh button
        let ref_hov = self
            .mouse_pos
            .is_some_and(|(mx, my)| point_in_rect(mx, my, hdr.refresh_r));
        self.surface.draw_glass_button_capsule(
            cfg,
            hdr.refresh_r,
            14.0,
            GlassButtonStyle::DarkGlass,
            if ref_hov { 1.0 } else { 0.0 },
            0.0,
            a,
        );
        self.draw_refresh_icon(
            (hdr.refresh_r.left + hdr.refresh_r.right) * 0.5,
            (hdr.refresh_r.top + hdr.refresh_r.bottom) * 0.5,
            5.0,
            if ref_hov {
                (0.98, 0.99, 1.0, a)
            } else {
                (0.88, 0.90, 0.95, 0.92 * a)
            },
        );
        self.hits.push(HitBox {
            rect: hdr.refresh_r,
            target: HitTarget::External(IslandAction::RefreshAi(provider)),
        });

        // 5. Icon-only Account/More (⋯) toggle button
        let more_hov = self
            .mouse_pos
            .is_some_and(|(mx, my)| point_in_rect(mx, my, hdr.more_r));
        self.surface.draw_glass_button_capsule(
            cfg,
            hdr.more_r,
            14.0,
            if self.ai_account_bar_open {
                GlassButtonStyle::LightGlass
            } else {
                GlassButtonStyle::DarkGlass
            },
            if more_hov { 1.0 } else { 0.0 },
            0.0,
            a,
        );
        let mcx = (hdr.more_r.left + hdr.more_r.right) * 0.5;
        let mcy = (hdr.more_r.top + hdr.more_r.bottom) * 0.5;
        let dot_col = if self.ai_account_bar_open {
            (20.0 / 255.0, 22.0 / 255.0, 27.0 / 255.0, a)
        } else if more_hov {
            (0.98, 0.99, 1.0, a)
        } else {
            (0.88, 0.90, 0.95, 0.92 * a)
        };
        for dx in [-4.5_f32, 0.0, 4.5] {
            self.surface.fill_ellipse(mcx + dx, mcy, 1.4, 1.4, dot_col);
        }
        self.hits.push(HitBox {
            rect: hdr.more_r,
            target: HitTarget::AiToggleAccountBar,
        });
    }

    pub(super) fn draw_expanded_ai(
        &mut self,
        cfg: &AppConfig,
        x0: f32,
        content_y: f32,
        w: f32,
        alpha: f32,
        ai: &AiQuotaManager,
    ) {
        let a = alpha.clamp(0.0, 1.0);
        let provider = self.active_ai_provider();
        let layout = ai_bento_layout(x0, content_y, w, self.ai_account_bar_open);

        // Optional inline account / sign-in bar
        if let Some(bar_r) = layout.account_bar_r {
            self.draw_ai_inline_account_bar(cfg, bar_r, provider, a);
        }

        self.draw_ai_limits(cfg, &layout, provider, ai, a);
        self.draw_ai_activity_card(cfg, &layout, provider, a);
        self.draw_ai_today_card(cfg, layout.today_card, layout.timeline_track, provider, a);
        self.draw_ai_totals(cfg, layout.totals_card, a);
    }

    fn current_ai_limits(&self, state: &ProviderUsageState) -> AiLimits {
        AiLimits::new(state, reset_time::now_unix(), None)
    }

    /// True when the open AI page shows an outdated countdown, reset time or freshness label.
    /// Reads only the clock and the readings already held, so it never causes a request.
    pub fn ai_limits_changed(&self, ai: &AiQuotaManager) -> bool {
        let provider = self.active_ai_provider();
        let state = ai.get_state(provider, self.cached_active_slot_id(provider));
        self.ai_limits_shown
            .as_ref()
            .is_some_and(|shown| *shown != self.current_ai_limits(&state))
    }

    fn draw_ai_inline_account_bar(
        &mut self,
        cfg: &AppConfig,
        bar_r: D2D_RECT_F,
        provider: AiProvider,
        a: f32,
    ) {
        self.draw_glass_plate(bar_r, 11.0, a, 0.34);

        let slots = self.cached_ai_slots(provider).to_vec();
        let active = self.cached_ai_active_slot(provider);
        let blur_on = self.cached_ai_blur();

        let mut cx = bar_r.left + 6.0;
        let cy = bar_r.top + 3.0;
        let chip_h = 24.0;
        let right_tools_w = 88.0; // + Add, Eye blur, Dashboard
        let strip_max_w = (bar_r.right - bar_r.left - right_tools_w - 14.0).max(80.0);
        let (win_start, win_end) = visible_account_window(&slots, &active.id, strip_max_w);

        if win_start > 0 {
            let prev_r = rect_f(cx, cy, 20.0, chip_h);
            let hov = self
                .mouse_pos
                .is_some_and(|(mx, my)| point_in_rect(mx, my, prev_r));
            self.surface.fill_rounded_rect(
                prev_r,
                8.0,
                (1.0, 1.0, 1.0, if hov { 0.16 } else { 0.07 } * a),
            );
            let pcx = prev_r.left + 10.0;
            let pcy = prev_r.top + 12.0;
            let cc = (0.86, 0.90, 0.96, a);
            self.surface
                .draw_line(pcx + 2.0, pcy - 3.4, pcx - 1.8, pcy, 1.35, cc);
            self.surface
                .draw_line(pcx - 1.8, pcy, pcx + 2.0, pcy + 3.4, 1.35, cc);
            self.hits.push(HitBox {
                rect: prev_r,
                target: HitTarget::External(IslandAction::SelectAiAccount(
                    provider,
                    slots[win_start - 1].id.clone(),
                )),
            });
            cx += 24.0;
        }

        for slot in &slots[win_start..win_end] {
            let is_act = slot.id.eq_ignore_ascii_case(&active.id);
            let chip_w = account_chip_base_width(slot);
            let r = rect_f(cx, cy, chip_w, chip_h);
            let hov = self
                .mouse_pos
                .is_some_and(|(mx, my)| point_in_rect(mx, my, r));
            if is_act {
                self.surface.draw_glass_button_capsule(
                    cfg,
                    r,
                    9.0,
                    GlassButtonStyle::LightGlass,
                    if hov { 0.5 } else { 0.0 },
                    0.0,
                    a,
                );
            } else {
                self.draw_glass_plate(r, 9.0, a, if hov { 0.28 } else { 0.16 });
            }
            let txt_col = if is_act {
                (20.0 / 255.0, 22.0 / 255.0, 27.0 / 255.0, a)
            } else {
                (0.76, 0.80, 0.86, a)
            };
            if blur_on && slot.is_sensitive_label() {
                self.surface
                    .draw_blurred_text(&slot.label, &self.fmt_tiny_center, r, txt_col, 3.6);
            } else {
                self.surface
                    .draw_text(&slot.label, &self.fmt_tiny_center, r, txt_col);
            }
            self.hits.push(HitBox {
                rect: r,
                target: HitTarget::External(IslandAction::SelectAiAccount(
                    provider,
                    slot.id.clone(),
                )),
            });
            cx += chip_w + 5.0;

            if !slot.is_default && is_act {
                let del_r = rect_f(cx, cy + 1.0, 22.0, 22.0);
                let del_hov = self
                    .mouse_pos
                    .is_some_and(|(mx, my)| point_in_rect(mx, my, del_r));
                let xcx = del_r.left + 11.0;
                let xcy = del_r.top + 11.0;
                self.surface.fill_ellipse(
                    xcx,
                    xcy,
                    10.0,
                    10.0,
                    (1.0, 1.0, 1.0, if del_hov { 0.18 } else { 0.08 } * a),
                );
                self.draw_close_x_icon(xcx, xcy, 3.0, (0.88, 0.90, 0.95, a));
                self.hits.push(HitBox {
                    rect: del_r,
                    target: HitTarget::External(IslandAction::RemoveAiAccount(
                        provider,
                        slot.id.clone(),
                    )),
                });
                cx += 26.0;
            }
        }

        if win_end < slots.len() {
            let next_r = rect_f(cx, cy, 20.0, chip_h);
            let hov = self
                .mouse_pos
                .is_some_and(|(mx, my)| point_in_rect(mx, my, next_r));
            self.surface.fill_rounded_rect(
                next_r,
                8.0,
                (1.0, 1.0, 1.0, if hov { 0.16 } else { 0.07 } * a),
            );
            let ncx = next_r.left + 10.0;
            let ncy = next_r.top + 12.0;
            let cc = (0.86, 0.90, 0.96, a);
            self.surface
                .draw_line(ncx - 2.0, ncy - 3.4, ncx + 1.8, ncy, 1.35, cc);
            self.surface
                .draw_line(ncx + 1.8, ncy, ncx - 2.0, ncy + 3.4, 1.35, cc);
            self.hits.push(HitBox {
                rect: next_r,
                target: HitTarget::External(IslandAction::SelectAiAccount(
                    provider,
                    slots[win_end].id.clone(),
                )),
            });
        }

        // Right icon-only controls: + Add, Eye Blur, External Dashboard
        let at_limit = slots.len() >= MAX_SLOTS_PER_PROVIDER;
        let dash_r = rect_f(bar_r.right - 6.0 - 24.0, cy, 24.0, 24.0);
        let eye_r = rect_f(dash_r.left - 5.0 - 24.0, cy, 24.0, 24.0);
        let add_r = rect_f(eye_r.left - 5.0 - 24.0, cy, 24.0, 24.0);

        // + Add
        let add_hov = !at_limit
            && self
                .mouse_pos
                .is_some_and(|(mx, my)| point_in_rect(mx, my, add_r));
        if at_limit {
            self.surface.fill_ellipse(
                add_r.left + 12.0,
                add_r.top + 12.0,
                11.5,
                11.5,
                (1.0, 1.0, 1.0, 0.04 * a),
            );
        } else {
            self.surface.draw_glass_button_capsule(
                cfg,
                add_r,
                12.0,
                GlassButtonStyle::DarkGlass,
                if add_hov { 1.0 } else { 0.0 },
                0.0,
                a,
            );
        }
        let ac_col = (0.90, 0.92, 0.96, if at_limit { 0.28 } else { 1.0 } * a);
        let acx = add_r.left + 12.0;
        let acy = add_r.top + 12.0;
        self.surface
            .draw_line(acx - 3.8, acy, acx + 3.8, acy, 1.45, ac_col);
        self.surface
            .draw_line(acx, acy - 3.8, acx, acy + 3.8, 1.45, ac_col);
        if !at_limit {
            self.hits.push(HitBox {
                rect: add_r,
                target: HitTarget::External(IslandAction::AddAiAccount(provider)),
            });
        }

        // Eye blur toggle
        let eye_hov = self
            .mouse_pos
            .is_some_and(|(mx, my)| point_in_rect(mx, my, eye_r));
        self.surface.draw_glass_button_capsule(
            cfg,
            eye_r,
            12.0,
            if blur_on {
                GlassButtonStyle::LightGlass
            } else {
                GlassButtonStyle::DarkGlass
            },
            if eye_hov { 1.0 } else { 0.0 },
            0.0,
            a,
        );
        let ecx = eye_r.left + 12.0;
        let ecy = eye_r.top + 12.0;
        let ec_col = if blur_on {
            (20.0 / 255.0, 22.0 / 255.0, 27.0 / 255.0, a)
        } else {
            (0.95, 0.96, 0.99, a)
        };
        self.surface
            .stroke_ellipse(ecx, ecy, 5.2, 3.2, 1.3, ec_col);
        self.surface.fill_ellipse(ecx, ecy, 1.5, 1.5, ec_col);
        if blur_on {
            self.surface
                .draw_line(ecx - 4.4, ecy + 4.0, ecx + 4.4, ecy - 4.0, 1.4, ec_col);
        }
        self.hits.push(HitBox {
            rect: eye_r,
            target: HitTarget::External(IslandAction::ToggleAiBlur),
        });

        // External Dashboard button
        let dash_hov = self
            .mouse_pos
            .is_some_and(|(mx, my)| point_in_rect(mx, my, dash_r));
        self.surface.draw_glass_button_capsule(
            cfg,
            dash_r,
            12.0,
            GlassButtonStyle::DarkGlass,
            if dash_hov { 1.0 } else { 0.0 },
            0.0,
            a,
        );
        self.draw_external_link_icon(
            dash_r.left + 12.0,
            dash_r.top + 12.0,
            1.0,
            (0.90, 0.92, 0.97, a),
        );
        self.hits.push(HitBox {
            rect: dash_r,
            target: HitTarget::External(IslandAction::OpenAiDashboard(provider)),
        });
    }

    fn draw_external_link_icon(&self, cx: f32, cy: f32, scale: f32, col: (f32, f32, f32, f32)) {
        for (x0, y0, x1, y1) in [
            (-4.0, -2.0, -4.0, 4.0),
            (-4.0, 4.0, 2.0, 4.0),
            (-1.0, 1.0, 4.0, -4.0),
            (0.6, -4.0, 4.0, -4.0),
            (4.0, -4.0, 4.0, -0.6),
        ] {
            self.surface.draw_line(
                cx + x0 * scale,
                cy + y0 * scale,
                cx + x1 * scale,
                cy + y1 * scale,
                1.3,
                col,
            );
        }
    }

    fn draw_ai_totals(&self, cfg: &AppConfig, card: D2D_RECT_F, a: f32) {
        self.draw_glass_plate(card, 14.0, a, 0.36);
        let s = &self.ai_analytics_snap;
        let sessions_sub = if s.sessions == 1 {
            tr("island.ai.one_session").to_string()
        } else {
            let sc = format_count(s.sessions);
            tr_fmt("island.ai.n_sessions", &[("count", &sc)])
        };
        let out_toks = format_compact_tokens(s.output_tokens);
        let yest_tc = format_count(s.yesterday_tool_calls);
        let specs: [(&str, String, Option<i32>, String); 4] = [
            (
                tr("island.ai.tokens"),
                format_compact_tokens(s.total_tokens),
                s.tokens_delta_pct,
                tr_fmt("island.ai.output_tokens", &[("tokens", &out_toks)]),
            ),
            (
                tr("island.ai.prompts"),
                format_count(s.prompts),
                s.prompts_delta_pct,
                sessions_sub,
            ),
            (
                tr("island.ai.tool_calls"),
                format_count(s.tool_calls),
                s.tool_calls_delta_pct,
                tr_fmt("island.ai.yesterday_count", &[("count", &yest_tc)]),
            ),
            (
                tr("island.ai.spend"),
                format_spend_usd(s.api_spend_usd),
                s.spend_delta_pct,
                tr("island.ai.api_equiv").to_string(),
            ),
        ];

        let col_w = (card.right - card.left) / specs.len() as f32;
        for (i, (title, value, delta, sub)) in specs.iter().enumerate() {
            let left = card.left + i as f32 * col_w;
            if i > 0 {
                self.surface.draw_line(
                    left,
                    card.top + 12.0,
                    left,
                    card.bottom - 12.0,
                    0.8,
                    (1.0, 1.0, 1.0, 0.09 * a),
                );
            }
            let text_w = (col_w - 24.0).max(40.0);
            self.surface.draw_text_themed(
                cfg,
                title,
                &self.fmt_tiny,
                rect_f(left + 12.0, card.top + 7.0, text_w - 46.0, 14.0),
                (0.70, 0.74, 0.82, 0.94 * a),
            );
            if let Some((badge, col)) = format_delta_badge(*delta) {
                self.surface.draw_text_themed(
                    cfg,
                    &badge,
                    &self.fmt_tiny_right,
                    rect_f(left + col_w - 66.0, card.top + 7.0, 54.0, 14.0),
                    (col.0, col.1, col.2, 0.96 * a),
                );
            }
            self.surface.draw_text_themed(
                cfg,
                value,
                &self.fmt_kpi,
                rect_f(left + 12.0, card.top + 20.0, text_w, 26.0),
                (0.97, 0.98, 1.0, 0.98 * a),
            );
            self.surface.draw_text_themed(
                cfg,
                sub,
                &self.fmt_tiny,
                rect_f(left + 12.0, card.bottom - 18.0, text_w, 13.0),
                (0.66, 0.70, 0.78, 0.92 * a),
            );
        }
    }

    fn draw_ai_activity_card(
        &mut self,
        cfg: &AppConfig,
        layout: &AiBentoLayout,
        provider: AiProvider,
        a: f32,
    ) {
        let card = layout.activity_card;
        let pr = layout.plot_rect;
        self.draw_glass_plate(card, 14.0, a, 0.36);

        let accent = provider_accent_rgb(provider);
        let msg_col = (228.0 / 255.0, 228.0 / 255.0, 231.0 / 255.0); // Platinum silver #E4E4E7
        let snap = &self.ai_analytics_snap;
        let range = self.ai_activity_range;
        let hovered = if snap.has_local_logs {
            hovered_activity_bucket(pr, self.mouse_pos, snap.activity_bars.len())
        } else {
            None
        };

        // Header left: bar glyph + "Activity" + legend (or hovered readout)
        let gx = card.left + 12.0;
        let gy = card.top + 19.0;
        self.surface.fill_rounded_rect(
            rect_f(gx, gy - 4.0, 2.5, 6.0),
            1.0,
            (msg_col.0, msg_col.1, msg_col.2, 0.85 * a),
        );
        self.surface.fill_rounded_rect(
            rect_f(gx + 3.8, gy - 7.0, 2.5, 9.0),
            1.0,
            (accent.0, accent.1, accent.2, 0.95 * a),
        );
        self.surface.fill_rounded_rect(
            rect_f(gx + 7.6, gy - 5.0, 2.5, 7.0),
            1.0,
            (msg_col.0, msg_col.1, msg_col.2, 0.70 * a),
        );
        self.surface.draw_text_themed(
            cfg,
            tr("island.ai.activity"),
            &self.fmt_title,
            rect_f(gx + 16.0, card.top + 10.0, 62.0, 18.0),
            (0.96, 0.97, 0.99, 0.96 * a),
        );

        // Legend, or the hovered bucket's numbers in its place
        let leg_x = gx + 82.0;
        if let Some(b) = hovered.and_then(|idx| snap.activity_bars.get(idx)) {
            let lbl = if range == AiActivityRange::OneDay {
                format!("{}:00", b.label)
            } else {
                b.label.clone()
            };
            let msgs_s = b.messages.to_string();
            let tools_s = b.tool_calls.to_string();
            self.surface.draw_text_themed(
                cfg,
                &tr_fmt(
                    "island.ai.hover_tip",
                    &[("label", &lbl), ("msgs", &msgs_s), ("tools", &tools_s)],
                ),
                &self.fmt_tiny,
                rect_f(
                    leg_x - 3.0,
                    card.top + 12.0,
                    (layout.range_trough_r.left - leg_x - 3.0).max(40.0),
                    14.0,
                ),
                (0.95, 0.96, 0.99, 0.94 * a),
            );
        } else {
            for (x, label_w, dot, key) in [
                (leg_x, 58.0, msg_col, "island.ai.messages"),
                (leg_x + 70.0, 60.0, accent, "island.ai.tool_calls_legend"),
            ] {
                self.surface
                    .fill_ellipse(x, card.top + 19.0, 2.8, 2.8, (dot.0, dot.1, dot.2, 0.94 * a));
                self.surface.draw_text_themed(
                    cfg,
                    tr(key),
                    &self.fmt_tiny,
                    rect_f(x + 7.0, card.top + 12.0, label_w, 14.0),
                    (0.72, 0.76, 0.84, 0.88 * a),
                );
            }
        }

        // 1D | 7D | 1M | 1Y monochrome segmented pill
        self.draw_glass_plate(layout.range_trough_r, 11.0, a, 0.28);
        for (idx, r_opt) in AiActivityRange::ALL.into_iter().enumerate() {
            let sr = layout.range_segs[idx];
            let active = range == r_opt;
            let hov = self
                .mouse_pos
                .is_some_and(|(mx, my)| point_in_rect(mx, my, sr));
            if active {
                self.surface.draw_glass_button_capsule(
                    cfg,
                    sr,
                    9.0,
                    GlassButtonStyle::LightGlass,
                    if hov { 0.5 } else { 0.0 },
                    0.0,
                    a,
                );
            } else if hov {
                self.surface
                    .fill_rounded_rect(sr, 9.0, (1.0, 1.0, 1.0, 0.09 * a));
            }
            self.surface.draw_text(
                r_opt.label(),
                &self.fmt_tiny_center,
                sr,
                if active {
                    (20.0 / 255.0, 22.0 / 255.0, 27.0 / 255.0, a)
                } else {
                    (0.84, 0.87, 0.93, if hov { 0.98 } else { 0.76 } * a)
                },
            );
            self.hits.push(HitBox {
                rect: sr,
                target: HitTarget::AiSetActivityRange(r_opt),
            });
        }

        // Subtle horizontal guidelines
        let pw = (pr.right - pr.left).max(1.0);
        let ph = (pr.bottom - pr.top).max(1.0);
        for step in 0..=2 {
            let gy = pr.top + ph * (step as f32 / 2.0);
            self.surface
                .draw_line(pr.left, gy, pr.right, gy, 0.75, (1.0, 1.0, 1.0, 0.06 * a));
        }

        if !snap.has_local_logs {
            let cli_name = match provider {
                AiProvider::Claude => "Claude Code",
                AiProvider::Codex => "Codex CLI",
            };
            self.surface.draw_text_themed(
                cfg,
                &tr_fmt("island.ai.no_local_logs", &[("cli", cli_name)]),
                &self.fmt_sub_center,
                rect_f(pr.left, pr.top + ph * 0.5 - 10.0, pw, 20.0),
                (0.64, 0.68, 0.76, 0.86 * a),
            );
            return;
        }

        let bars = &snap.activity_bars;
        if bars.is_empty() {
            return;
        }
        let max_val = bars
            .iter()
            .map(|b| b.messages.max(b.tool_calls))
            .max()
            .unwrap_or(0)
            .max(1) as f32;
        let count = bars.len();
        let slot_w = pw / count as f32;
        let pair_gap = if count > 20 { 1.5 } else { 2.5 };
        let bar_w = match count {
            1..=8 => (slot_w * 0.24).clamp(6.0, 16.0),
            9..=14 => (slot_w * 0.28).clamp(5.0, 11.0),
            _ => (slot_w * 0.32).clamp(3.0, 6.5),
        };
        let bar_r = (bar_w * 0.35).min(3.0);

        for (i, bar) in bars.iter().enumerate() {
            let slot_x = pr.left + i as f32 * slot_w;
            let is_hov = hovered == Some(i);
            let dim = if hovered.is_some() && !is_hov {
                0.56
            } else {
                1.0
            };
            if is_hov {
                self.surface.fill_rounded_rect(
                    rect_f(slot_x + 1.0, pr.top, (slot_w - 2.0).max(2.0), ph),
                    4.0,
                    (1.0, 1.0, 1.0, 0.06 * a),
                );
            }

            let pair_w = bar_w * 2.0 + pair_gap;
            let x_msg = slot_x + (slot_w - pair_w) * 0.5;
            let x_tool = x_msg + bar_w + pair_gap;

            let min_bar_h = 2.5_f32.min(ph);
            if bar.messages > 0 {
                let h = ((bar.messages as f32 / max_val) * ph).clamp(min_bar_h, ph);
                self.surface.fill_rounded_rect(
                    rect_f(x_msg, pr.bottom - h, bar_w, h),
                    bar_r,
                    (msg_col.0, msg_col.1, msg_col.2, 0.88 * dim * a),
                );
            } else {
                self.surface.fill_rounded_rect(
                    rect_f(x_msg, pr.bottom - 1.5, bar_w, 1.5),
                    0.75,
                    (1.0, 1.0, 1.0, 0.08 * dim * a),
                );
            }

            if bar.tool_calls > 0 {
                let h = ((bar.tool_calls as f32 / max_val) * ph).clamp(min_bar_h, ph);
                self.surface.fill_rounded_rect(
                    rect_f(x_tool, pr.bottom - h, bar_w, h),
                    bar_r,
                    (accent.0, accent.1, accent.2, 0.96 * dim * a),
                );
            } else {
                self.surface.fill_rounded_rect(
                    rect_f(x_tool, pr.bottom - 1.5, bar_w, 1.5),
                    0.75,
                    (accent.0, accent.1, accent.2, 0.12 * dim * a),
                );
            }
        }

        // X-axis labels
        let tick_y = pr.bottom + 4.0;
        match range {
            AiActivityRange::OneDay => {
                for idx in (0..count).step_by(3) {
                    let tx = pr.left + idx as f32 * slot_w;
                    self.surface.draw_text_themed(
                        cfg,
                        &format!("{}:00", bars[idx].label),
                        &self.fmt_micro,
                        rect_f(tx - 6.0, tick_y, 34.0, 12.0),
                        (0.60, 0.65, 0.74, 0.84 * a),
                    );
                }
            }
            AiActivityRange::SevenDays | AiActivityRange::OneYear => {
                for (idx, bar) in bars.iter().enumerate() {
                    let tx = pr.left + idx as f32 * slot_w;
                    self.surface.draw_text_themed(
                        cfg,
                        &bar.label,
                        &self.fmt_micro,
                        rect_f(tx, tick_y, slot_w, 12.0),
                        (0.60, 0.65, 0.74, 0.84 * a),
                    );
                }
            }
            AiActivityRange::OneMonth => {
                for idx in (0..count).step_by(5) {
                    let tx = pr.left + idx as f32 * slot_w;
                    self.surface.draw_text_themed(
                        cfg,
                        &bars[idx].label,
                        &self.fmt_micro,
                        rect_f(tx - 6.0, tick_y, 24.0, 12.0),
                        (0.60, 0.65, 0.74, 0.84 * a),
                    );
                }
            }
        }
    }

    fn draw_ai_limits(
        &mut self,
        cfg: &AppConfig,
        layout: &AiBentoLayout,
        provider: AiProvider,
        ai: &AiQuotaManager,
        a: f32,
    ) {
        let active = self.cached_ai_active_slot(provider);
        let blur_on = self.cached_ai_blur();
        let state = ai.get_state(provider, &active.id);
        let limits = self.current_ai_limits(&state);

        self.draw_ai_status_row(cfg, layout.status_r, provider, &state, &limits, a);

        let panels = limit_panels(layout.limits_r, limits.rows.len());
        for (panel, row) in panels.iter().zip(&limits.rows) {
            self.draw_ai_limit_panel(cfg, *panel, row, limits.stale, a);
        }
        let has_rows = !limits.rows.is_empty();
        self.ai_limits_shown = Some(limits);
        if has_rows {
            return;
        }

        let card = layout.limits_r;
        self.draw_glass_plate(card, 14.0, a, 0.36);
        let inner_x = card.left + 14.0;
        let inner_w = (card.right - card.left - 28.0).max(80.0);

        if state.needs_sign_in {
            self.surface.draw_text_themed(
                cfg,
                tr("island.ai.sign_in_prompt"),
                &self.fmt_title,
                rect_f(inner_x, card.top + 20.0, inner_w, 20.0),
                (0.90, 0.92, 0.96, 0.96 * a),
            );
            let safe_lbl = if blur_on && active.is_sensitive_label() {
                tr("island.ai.account")
            } else {
                active.label.as_str()
            };
            let btn = rect_f(inner_x, card.top + 54.0, 134.0, 28.0);
            let hov = self
                .mouse_pos
                .is_some_and(|(mx, my)| point_in_rect(mx, my, btn));
            self.surface.draw_glass_button_capsule(
                cfg,
                btn,
                14.0,
                GlassButtonStyle::LightGlass,
                if hov { 1.0 } else { 0.0 },
                0.0,
                a,
            );
            self.surface.draw_text(
                &tr_fmt("island.ai.sign_in_btn", &[("label", safe_lbl)]),
                &self.fmt_tiny_center,
                btn,
                (20.0 / 255.0, 22.0 / 255.0, 27.0 / 255.0, a),
            );
            self.hits.push(HitBox {
                rect: btn,
                target: HitTarget::External(IslandAction::SignInAiAccount(provider, active)),
            });
            return;
        }

        let msg = no_reading_text(&state, provider);
        self.surface.draw_text_themed(
            cfg,
            &msg,
            &self.fmt_sub_center,
            rect_f(inner_x, (card.top + card.bottom) * 0.5 - 10.0, inner_w, 20.0),
            (0.80, 0.84, 0.90, 0.92 * a),
        );
    }

    /// Plan and reading age, plus the Claude-only shortcut for reviewing banked resets by hand.
    fn draw_ai_status_row(
        &mut self,
        cfg: &AppConfig,
        row_r: D2D_RECT_F,
        provider: AiProvider,
        state: &ProviderUsageState,
        limits: &AiLimits,
        a: f32,
    ) {
        let row_h = row_r.bottom - row_r.top;
        let mut text_right = row_r.right;
        if provider == AiProvider::Claude {
            let btn = banked_resets_rect(row_r);
            let hov = self
                .mouse_pos
                .is_some_and(|(mx, my)| point_in_rect(mx, my, btn));
            self.surface.draw_glass_button_capsule(
                cfg,
                btn,
                12.0,
                GlassButtonStyle::DarkGlass,
                if hov { 1.0 } else { 0.0 },
                0.0,
                a,
            );
            let ink = (0.92, 0.94, 0.98, if hov { 1.0 } else { 0.94 } * a);
            self.surface.draw_text(
                tr("island.ai.banked_resets"),
                &self.fmt_tiny_center,
                rect_f(btn.left + 10.0, btn.top, btn.right - btn.left - 34.0, row_h),
                ink,
            );
            self.draw_external_link_icon(btn.right - 15.0, btn.top + row_h * 0.5, 0.8, ink);
            self.hits.push(HitBox {
                rect: btn,
                target: HitTarget::External(IslandAction::OpenAiDashboard(provider)),
            });
            text_right = btn.left - 10.0;
            if hov {
                let hint_w = 230.0;
                text_right -= hint_w;
                self.surface.draw_text_themed(
                    cfg,
                    tr("island.ai.banked_hint"),
                    &self.fmt_tiny_right,
                    rect_f(text_right, row_r.top, hint_w, row_h),
                    (0.80, 0.84, 0.90, 0.94 * a),
                );
            }
        }

        let plan = state.plan.as_deref().map(plan_label).unwrap_or_default();
        let mut text = plan;
        if !limits.rows.is_empty() {
            if !text.is_empty() {
                text.push_str(" \u{00B7} ");
            }
            text.push_str(&limits.freshness);
        }
        if text.is_empty() {
            return;
        }
        let (dot, ink) = if limits.stale && !limits.rows.is_empty() {
            ((0.95, 0.72, 0.26), (0.97, 0.82, 0.52))
        } else {
            ((0.89, 0.89, 0.91), (0.82, 0.85, 0.91))
        };
        let mid = row_r.top + row_h * 0.5;
        self.surface
            .fill_ellipse(row_r.left + 6.0, mid, 2.8, 2.8, (dot.0, dot.1, dot.2, 0.96 * a));
        self.surface.draw_text_themed(
            cfg,
            &text,
            &self.fmt_sub,
            rect_f(
                row_r.left + 15.0,
                row_r.top,
                (text_right - row_r.left - 15.0).max(40.0),
                row_h,
            ),
            (ink.0, ink.1, ink.2, 0.96 * a),
        );
    }

    fn draw_ai_limit_panel(
        &self,
        cfg: &AppConfig,
        card: D2D_RECT_F,
        row: &LimitRow,
        stale: bool,
        a: f32,
    ) {
        self.draw_glass_plate(card, 14.0, a, 0.36);
        let x = card.left + 14.0;
        let w = (card.right - card.left - 28.0).max(80.0);
        let pct_w = 92.0;
        let reset_r = |y: f32, h: f32| rect_f(x + pct_w, card.top + y, (w - pct_w).max(40.0), h);
        // An old percentage steps back; the bar and number keep the last known value.
        let used_a = if stale { 0.70 } else { 1.0 } * a;
        let primary = (0.97, 0.98, 1.0, 0.98 * a);
        let secondary = (0.80, 0.84, 0.90, 0.94 * a);
        let label = (0.72, 0.76, 0.84, 0.94 * a);

        self.surface.draw_text_themed(
            cfg,
            &row.title,
            &self.fmt_tiny,
            rect_f(x, card.top + 11.0, pct_w + 30.0, 14.0),
            label,
        );
        self.surface.draw_text_themed(
            cfg,
            &format!("{}%", (row.used * 100.0).round() as i32),
            &self.fmt_ai_limit,
            rect_f(x, card.top + 26.0, pct_w, 34.0),
            (0.97, 0.98, 1.0, 0.98 * used_a),
        );
        self.surface.draw_text_themed(
            cfg,
            tr("island.ai.used"),
            &self.fmt_sub,
            rect_f(x, card.top + 62.0, pct_w, 16.0),
            secondary,
        );

        match &row.reset {
            LimitReset::In { left, at } => {
                self.surface.draw_text_themed(
                    cfg,
                    tr("island.ai.resets_in"),
                    &self.fmt_tiny_right,
                    rect_f(x + pct_w + 30.0, card.top + 11.0, (w - pct_w - 30.0).max(40.0), 14.0),
                    label,
                );
                self.surface.draw_text_themed(
                    cfg,
                    left,
                    &self.fmt_ai_limit_right,
                    reset_r(26.0, 34.0),
                    primary,
                );
                self.surface
                    .draw_text_themed(cfg, at, &self.fmt_sub_right, reset_r(62.0, 16.0), secondary);
            }
            LimitReset::Passed { due } => {
                self.surface.draw_text_themed(
                    cfg,
                    tr("island.ai.awaiting_update"),
                    &self.fmt_right,
                    reset_r(35.0, 20.0),
                    (0.97, 0.82, 0.52, 0.98 * a),
                );
                self.surface.draw_text_themed(
                    cfg,
                    &tr_fmt("island.ai.was_due", &[("time", due)]),
                    &self.fmt_sub_right,
                    reset_r(62.0, 16.0),
                    secondary,
                );
            }
            LimitReset::Unknown => self.surface.draw_text_themed(
                cfg,
                tr("island.ai.reset_unknown"),
                &self.fmt_right,
                reset_r(35.0, 20.0),
                secondary,
            ),
        }

        let bar = rect_f(x, card.bottom - 18.0, w, 6.0);
        self.surface
            .fill_rounded_rect(bar, 3.0, (1.0, 1.0, 1.0, 0.13 * a));
        if row.used > 0.005 {
            let col = usage_color(row.used);
            self.surface.fill_rounded_rect(
                rect_f(bar.left, bar.top, (w * row.used).max(6.0), 6.0),
                3.0,
                (col.0, col.1, col.2, 0.96 * used_a),
            );
        }
    }

    fn draw_ai_today_card(
        &self,
        cfg: &AppConfig,
        card: D2D_RECT_F,
        track: D2D_RECT_F,
        provider: AiProvider,
        a: f32,
    ) {
        self.draw_glass_plate(card, 14.0, a, 0.36);

        let snap = &self.ai_analytics_snap;
        let accent = provider_accent_rgb(provider);
        let inner_x = card.left + 12.0;
        let inner_w = (card.right - card.left - 24.0).max(80.0);

        self.surface.draw_text_themed(
            cfg,
            tr("island.ai.today"),
            &self.fmt_tiny,
            rect_f(inner_x, card.top + 10.0, 72.0, 14.0),
            (0.64, 0.68, 0.76, 0.92 * a),
        );
        self.surface.draw_text_themed(
            cfg,
            &format_active_summary(snap.today_active_mins, snap.today_runs),
            &self.fmt_tiny_right,
            rect_f(inner_x + 70.0, card.top + 10.0, (inner_w - 70.0).max(60.0), 14.0),
            (0.84, 0.88, 0.94, 0.92 * a),
        );

        // Recessed timeline track
        self.surface
            .fill_rounded_rect(track, 6.0, (1.0, 1.0, 1.0, 0.08 * a));
        self.surface
            .stroke_rounded_rect(track, 6.0, 0.75, (1.0, 1.0, 1.0, 0.10 * a));

        let tw = (track.right - track.left).max(1.0);
        let th = track.bottom - track.top;

        // Quarter-day subtle ticks inside track
        for q in 1..4 {
            let qx = track.left + tw * (q as f32 * 0.25);
            self.surface.draw_line(
                qx,
                track.top + 3.0,
                qx,
                track.bottom - 3.0,
                0.75,
                (1.0, 1.0, 1.0, 0.07 * a),
            );
        }

        // Active run spans
        for span in &snap.today_spans {
            if !span.start_frac.is_finite() || !span.end_frac.is_finite() {
                continue;
            }
            let s = span.start_frac.clamp(0.0, 1.0);
            let e = span.end_frac.clamp(s, 1.0);
            let sx = track.left + s * tw;
            let sw = ((e - s) * tw).max(3.0).min(track.right - sx);
            if sw > 0.5 {
                self.surface.fill_rounded_rect(
                    rect_f(sx, track.top + 2.0, sw, th - 4.0),
                    4.0,
                    (accent.0, accent.1, accent.2, 0.92 * a),
                );
            }
        }

        // Live "Now" marker
        let now_x = track.left + current_day_fraction() * tw;
        self.surface.draw_line(
            now_x,
            track.top - 3.0,
            now_x,
            track.bottom + 3.0,
            1.35,
            (0.98, 0.99, 1.0, 0.88 * a),
        );
        self.surface.fill_ellipse(
            now_x,
            track.top - 3.5,
            2.6,
            2.6,
            (accent.0, accent.1, accent.2, 0.98 * a),
        );

        let now_label_x = now_x.clamp(track.left + 16.0, (track.right - 16.0).max(track.left + 16.0));
        self.surface.draw_text_themed(
            cfg,
            tr("island.ai.now"),
            &self.fmt_tiny_center,
            rect_f(now_label_x - 20.0, track.top - 21.0, 40.0, 14.0),
            (0.90, 0.92, 0.97, 0.94 * a),
        );

        // Local midnight, noon and midnight
        let lbl_y = track.bottom + 7.0;
        let axis = (0.66, 0.70, 0.78, 0.90 * a);
        for (text, fmt, x) in [
            ("12 AM", &self.fmt_tiny, track.left),
            ("12 PM", &self.fmt_tiny_center, track.left + tw * 0.5 - 25.0),
            ("12 AM", &self.fmt_tiny_right, track.right - 50.0),
        ] {
            self.surface
                .draw_text_themed(cfg, text, fmt, rect_f(x, lbl_y, 50.0, 14.0), axis);
        }
    }

    fn draw_flame_icon(&self, cx: f32, cy: f32, col: (f32, f32, f32, f32)) {
        // Minimal geometric flame glyph (outer teardrop + warm inner core)
        self.surface.fill_ellipse(cx, cy + 1.6, 3.2, 3.6, col);
        self.surface.fill_triangle(
            (cx - 2.8, cy + 0.5),
            (cx + 2.8, cy + 0.5),
            (cx + 0.2, cy - 5.2),
            col,
        );
        self.surface.fill_ellipse(
            cx,
            cy + 2.4,
            1.4,
            1.8,
            (1.0, 0.88, 0.62, col.3),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::island::{
        resolve_island_click, CONTENT_TOP_OFFSET, DETAIL_W, ISLAND_HOST_H, ISLAND_HOST_W,
        TOP_MARGIN,
    };

    #[test]
    fn ai_providers_have_only_claude_and_chatgpt_zero_antigravity() {
        assert_eq!(AiProvider::ALL.len(), 2);
        assert_eq!(AiProvider::ALL, [AiProvider::Claude, AiProvider::Codex]);
        assert_eq!(provider_tab_label(AiProvider::Claude), "Claude");
        assert_eq!(provider_tab_label(AiProvider::Codex), "ChatGPT");
        for p in AiProvider::ALL {
            assert!(!p.key().eq_ignore_ascii_case("antigravity"));
            assert!(!provider_tab_label(p).eq_ignore_ascii_case("antigravity"));
        }
    }

    #[test]
    fn ai_layout_bounds_and_switcher_hit_testing_fit_cleanly() {
        assert!(DETAIL_W <= ISLAND_HOST_W as f32);
        assert!(TOP_MARGIN + AI_EXPANDED_H <= ISLAND_HOST_H as f32);

        let x0 = (ISLAND_HOST_W as f32 - DETAIL_W) * 0.5;
        let y0 = TOP_MARGIN;
        let content_y = y0 + CONTENT_TOP_OFFSET;
        let pill = rect_f(x0, y0, DETAIL_W, AI_EXPANDED_H);

        // Header geometry with working project + streak
        let hdr = ai_header_layout(x0, y0, DETAIL_W, true, Some("ChalzDock"));
        let back_r = detail_header_back_rect(x0, y0);
        let working_r = hdr.working_r.expect("working badge fits at DETAIL_W");
        assert!(back_r.right < hdr.switcher_trough_r.left);
        assert!(hdr.provider_pills[0].right < hdr.provider_pills[1].left);
        assert!(hdr.switcher_trough_r.right < working_r.left);
        assert!(working_r.right < hdr.streak_r.left);
        assert!(hdr.streak_r.right < hdr.refresh_r.left);
        assert!(hdr.refresh_r.right < hdr.more_r.left);
        assert!(hdr.more_r.right < hdr.settings_r.left);

        // Bento geometry (both collapsed and expanded account bar fit inside AI_EXPANDED_H)
        for account_open in [false, true] {
            let layout = ai_bento_layout(x0, content_y, DETAIL_W, account_open);
            assert_eq!(layout.account_bar_r.is_some(), account_open);
            if let Some(bar) = layout.account_bar_r {
                assert!(bar.top >= content_y);
                assert!(bar.bottom < layout.status_r.top);
            }
            // Limits come first, then activity, then totals; nothing overlaps or leaves the glass.
            assert!(layout.status_r.top >= content_y);
            assert!(layout.status_r.bottom < layout.limits_r.top);
            assert!(layout.limits_r.bottom < layout.activity_card.top);
            assert!(layout.activity_card.right < layout.today_card.left);
            assert!(layout.activity_card.bottom < layout.totals_card.top);
            assert!(layout.totals_card.bottom <= pill.bottom - 12.0);
            for r in [layout.limits_r, layout.today_card, layout.totals_card] {
                assert!(r.left >= x0 + 12.0 && r.right <= x0 + DETAIL_W - 12.0 + 0.5);
            }
            assert!(layout.plot_rect.right <= layout.activity_card.right);
            assert!(layout.plot_rect.bottom + 16.0 <= layout.activity_card.bottom);
            assert!(layout.timeline_track.top - 21.0 >= layout.today_card.top + 24.0);
            assert!(layout.timeline_track.bottom + 21.0 <= layout.today_card.bottom);

            let one = limit_panels(layout.limits_r, 1);
            assert_eq!(one.len(), 1);
            assert_eq!(one[0].right, layout.limits_r.right);
            let two = limit_panels(layout.limits_r, 2);
            assert!(two[0].right < two[1].left);
            assert!((two[1].right - layout.limits_r.right).abs() < 0.01);
            for i in 0..3 {
                assert!(layout.range_segs[i].right < layout.range_segs[i + 1].left);
            }
        }

        // Hit testing: Claude/ChatGPT provider switcher, 1D/7D/1M/1Y range, and account bar toggle
        let layout = ai_bento_layout(x0, content_y, DETAIL_W, false);
        let mut hits = vec![
            HitBox {
                rect: hdr.provider_pills[0],
                target: HitTarget::SelectAiProvider(0),
            },
            HitBox {
                rect: hdr.provider_pills[1],
                target: HitTarget::SelectAiProvider(1),
            },
            HitBox {
                rect: hdr.more_r,
                target: HitTarget::AiToggleAccountBar,
            },
        ];
        for (i, r) in AiActivityRange::ALL.into_iter().enumerate() {
            hits.push(HitBox {
                rect: layout.range_segs[i],
                target: HitTarget::AiSetActivityRange(r),
            });
        }

        assert!(matches!(
            resolve_island_click(
                (hdr.provider_pills[0].left + hdr.provider_pills[0].right) * 0.5,
                (hdr.provider_pills[0].top + hdr.provider_pills[0].bottom) * 0.5,
                true,
                false,
                false,
                pill,
                &hits
            ),
            Some(HitTarget::SelectAiProvider(0))
        ));
        assert!(matches!(
            resolve_island_click(
                (hdr.provider_pills[1].left + hdr.provider_pills[1].right) * 0.5,
                (hdr.provider_pills[1].top + hdr.provider_pills[1].bottom) * 0.5,
                true,
                false,
                false,
                pill,
                &hits
            ),
            Some(HitTarget::SelectAiProvider(1))
        ));
        assert!(matches!(
            resolve_island_click(
                (hdr.more_r.left + hdr.more_r.right) * 0.5,
                (hdr.more_r.top + hdr.more_r.bottom) * 0.5,
                true,
                false,
                false,
                pill,
                &hits
            ),
            Some(HitTarget::AiToggleAccountBar)
        ));
        // Banked resets opens the plain Claude usage page and nothing else.
        let banked = banked_resets_rect(layout.status_r);
        hits.push(HitBox {
            rect: banked,
            target: HitTarget::External(IslandAction::OpenAiDashboard(AiProvider::Claude)),
        });
        assert!(banked.left > layout.status_r.left && banked.bottom < layout.limits_r.top);
        assert!(matches!(
            resolve_island_click(
                (banked.left + banked.right) * 0.5,
                (banked.top + banked.bottom) * 0.5,
                true,
                false,
                false,
                pill,
                &hits
            ),
            Some(HitTarget::External(IslandAction::OpenAiDashboard(AiProvider::Claude)))
        ));
        assert_eq!(AiProvider::Claude.dashboard_url(), "https://claude.ai/settings/usage");
        for (i, expected) in AiActivityRange::ALL.into_iter().enumerate() {
            let sr = layout.range_segs[i];
            assert!(matches!(
                resolve_island_click(
                    (sr.left + sr.right) * 0.5,
                    (sr.top + sr.bottom) * 0.5,
                    true,
                    false,
                    false,
                    pill,
                    &hits
                ),
                Some(HitTarget::AiSetActivityRange(r)) if r == expected
            ));
        }
    }

    #[test]
    fn ai_token_spend_count_and_delta_formatting() {
        assert_eq!(format_compact_tokens(0), "0");
        assert_eq!(format_compact_tokens(950), "950");
        assert_eq!(format_compact_tokens(1_250), "1.2K");
        assert_eq!(format_compact_tokens(420_000), "420K");
        assert_eq!(format_compact_tokens(77_700_000), "77.7M");
        assert_eq!(format_compact_tokens(1_500_000_000), "1.5B");

        assert_eq!(format_count(0), "0");
        assert_eq!(format_count(42), "42");
        assert_eq!(format_count(1_428), "1,428");
        assert_eq!(format_count(1_234_567), "1,234,567");

        assert_eq!(format_spend_usd(0.0), "$0.00");
        assert_eq!(format_spend_usd(0.002), "$0.00");
        assert_eq!(format_spend_usd(12.345), "$12.35");

        let (up_lbl, _) = format_delta_badge(Some(62)).unwrap();
        assert_eq!(up_lbl, "\u{2197} 62%");
        let (dn_lbl, _) = format_delta_badge(Some(-29)).unwrap();
        assert_eq!(dn_lbl, "\u{2198} 29%");
        assert!(format_delta_badge(None).is_none());

        assert_eq!(format_active_summary(0, 0), "No runs yet today");
        assert_eq!(format_active_summary(45, 1), "45m active \u{00B7} 1 run");
        assert_eq!(format_active_summary(138, 4), "2h 18m active \u{00B7} 4 runs");
    }

    #[test]
    fn ai_layout_survives_narrow_animated_collapse_widths_without_panic() {
        let long_project = Some("super-long-monorepo-workspace-project-name");
        for w in [0.0_f32, 78.0, 180.0, 308.0, 660.0] {
            let x0 = (ISLAND_HOST_W as f32 - w) * 0.5;
            let hdr = ai_header_layout(x0, TOP_MARGIN, w, true, long_project);
            if w < 480.0 {
                assert!(
                    hdr.working_r.is_none(),
                    "narrow animated width {w} must omit working badge instead of panicking"
                );
            } else {
                let wr = hdr.working_r.expect("working badge should render at full width");
                assert!(wr.right - wr.left >= 96.0);
                assert!(wr.left >= hdr.switcher_trough_r.right);
                assert!(wr.right <= hdr.streak_r.left);
            }
            let _ = ai_bento_layout(x0, TOP_MARGIN + CONTENT_TOP_OFFSET, w, false);
            let _ = ai_bento_layout(x0, TOP_MARGIN + CONTENT_TOP_OFFSET, w, true);
        }
    }

    #[test]
    fn limit_titles_match_the_actual_window_and_never_mislabel_weekly_as_5h() {
        for (label, title) in [
            ("5-hour session", "SESSION \u{00B7} 5H"),
            ("Session (5 h)", "SESSION \u{00B7} 5H"),
            ("5h", "SESSION \u{00B7} 5H"),
            ("Weekly limit", "WEEKLY QUOTA"),
            ("7-day all models", "WEEKLY QUOTA"),
            ("15h", "15H"),
            ("14d", "14D"),
            ("Monthly credits", "MONTHLY CREDITS"),
            ("", "QUOTA"),
        ] {
            assert_eq!(quota_window_title(label), title);
        }
    }

    // 2026-12-28T12:00:00Z, 7:00 AM US Eastern.
    const NOW: i64 = 1_798_459_200;

    fn reading(deadlines: &[(&str, Option<i64>)]) -> ProviderUsageState {
        ProviderUsageState {
            windows: deadlines
                .iter()
                .map(|&(label, resets_at)| QuotaWindow {
                    group: None,
                    label: label.into(),
                    used: 0.42,
                    resets_at,
                })
                .collect(),
            observed_at: Some(NOW),
            ..Default::default()
        }
    }

    fn limits_at(state: &ProviderUsageState, now: i64) -> AiLimits {
        AiLimits::new(state, now, Some(&reset_time::us_eastern()))
    }

    #[test]
    fn both_limits_show_their_own_countdown_and_local_time() {
        let state = reading(&[("5h", Some(NOW + 15_120)), ("Weekly", Some(NOW + 3 * 86_400))]);
        let limits = limits_at(&state, NOW);
        assert_eq!(
            limits.rows[0].reset,
            LimitReset::In { left: "4h 12m".into(), at: "Today, 11:12 AM".into() }
        );
        assert_eq!(
            limits.rows[1].reset,
            LimitReset::In { left: "3d 0h".into(), at: "Thu, Dec 31, 7:00 AM".into() }
        );
        assert!(!limits.stale);
        assert_eq!(limits.freshness, "Updated 7:00 AM");

        let weekly_only = limits_at(&reading(&[("Weekly", Some(NOW + 60))]), NOW);
        assert_eq!(weekly_only.rows.len(), 1);
        assert_eq!(weekly_only.rows[0].title, "WEEKLY QUOTA");
    }

    #[test]
    fn countdown_moves_with_the_clock_and_resumes_correctly_after_sleep() {
        let state = reading(&[("5h", Some(NOW + 15_120)), ("Weekly", None)]);
        let shown = limits_at(&state, NOW);
        // Nothing to redraw within the same minute; one second past it the text differs.
        assert_eq!(limits_at(&state, NOW), shown);
        assert_ne!(limits_at(&state, NOW + 1), shown);
        assert_eq!(limits_at(&state, NOW + 1), limits_at(&state, NOW + 60));

        // Three hours asleep, no new data: the deadline holds and the reading is marked cached.
        let woke = limits_at(&state, NOW + 3 * 3600);
        assert_eq!(
            woke.rows[0].reset,
            LimitReset::In { left: "1h 12m".into(), at: "Today, 11:12 AM".into() }
        );
        assert!(woke.stale);
        assert_eq!(woke.freshness, "Cached \u{00B7} Today, 7:00 AM");
    }

    #[test]
    fn missing_and_passed_deadlines_never_look_like_a_refill() {
        let limits = limits_at(&reading(&[("5h", None), ("Weekly", Some(NOW))]), NOW);
        assert_eq!(limits.rows[0].reset, LimitReset::Unknown);
        assert_eq!(limits.rows[1].reset, LimitReset::Passed { due: "Today, 7:00 AM".into() });
        assert!((limits.rows[1].used - 0.42).abs() < 1e-4);
        assert!(limits.stale);
        assert_eq!(limits.freshness, "Cached \u{00B7} Today, 7:00 AM");
    }

    #[test]
    fn a_deadline_just_before_midnight_stays_on_its_own_day() {
        // 11:59:40 PM US Eastern, read ten seconds later.
        let due = NOW + 16 * 3600 + 3580;
        let limits = limits_at(&reading(&[("Weekly", Some(due))]), due + 10);
        assert_eq!(limits.rows[0].reset, LimitReset::Passed { due: "Today, 11:59 PM".into() });
    }

    #[test]
    fn failures_use_localized_text_for_each_provider() {
        use crate::i18n::{tr_fmt_for, Locale};
        let failed = |failure| ProviderUsageState { failure: Some(failure), ..Default::default() };
        assert_eq!(
            no_reading_text(&failed(UsageFailure::Offline), AiProvider::Claude),
            "Can't reach Claude. Retrying."
        );
        assert_eq!(
            no_reading_text(&failed(UsageFailure::Unavailable), AiProvider::Codex),
            "ChatGPT usage is unavailable right now"
        );
        for key in ["island.ai.fail_offline", "island.ai.fail_unavailable"] {
            let args = [("provider", "Claude")];
            assert_ne!(tr_fmt_for(Locale::ZhCn, key, &args), tr_fmt_for(Locale::En, key, &args));
        }
    }

    #[test]
    fn a_reading_without_an_observation_time_reads_as_cached() {
        let mut state = reading(&[("Weekly", None)]);
        state.observed_at = None;
        let limits = limits_at(&state, NOW);
        assert!(limits.stale);
        assert_eq!(limits.freshness, "Cached");
    }

    #[test]
    fn plan_labels_are_capitalized_without_changing_the_rest() {
        assert_eq!(plan_label("pro"), "Pro");
        assert_eq!(plan_label(" max_20x "), "Max_20x");
        assert_eq!(plan_label(""), "");
    }
}
