use crate::config::AppConfig;
use crate::gfx::dcomp::{
    apply_dwm_acrylic, point_in_rect, rect_f, CompositionSurface, FontWeight, GfxContext,
    SurfaceRole, TextAlign, ThemeTokens,
};
use crate::sys::power::BatteryHealth;
use crate::sys::stats::{sample_top_processes, ProcessMemoryRow, SystemSnapshot};
use crate::sys::storage::{format_bytes, CacheCategory, StorageSnapshot};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;

pub const STATS_W: u32 = 376;
pub const STATS_H: u32 = 508;

const HEADER_DIVIDER_Y: f32 = 46.0;
const CARD_RADIUS: f32 = 12.0;
const CARD_FILL: (f32, f32, f32, f32) = (1.0, 1.0, 1.0, 0.048);
const CARD_BORDER: (f32, f32, f32, f32) = (1.0, 1.0, 1.0, 0.09);

const INK_PRIMARY: (f32, f32, f32, f32) = (0.96, 0.97, 1.0, 0.98);
const INK_SECONDARY: (f32, f32, f32, f32) = (0.62, 0.66, 0.74, 0.88);
const ACCENT_PLATINUM: (f32, f32, f32, f32) = (0.92, 0.94, 0.98, 0.92);
const ACCENT_SKY: (f32, f32, f32, f32) = (0.34, 0.74, 1.0, 0.94);
const TONE_AMBER: (f32, f32, f32, f32) = (0.96, 0.74, 0.28, 0.95);
const TONE_CORAL: (f32, f32, f32, f32) = (0.96, 0.42, 0.40, 0.96);
const OBSIDIAN_INK: (f32, f32, f32, f32) = (0.08, 0.09, 0.11, 1.0);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StatsTab {
    #[default]
    Monitor,
    Storage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatsAction {
    OpenTaskManager,
    OpenResourceMonitor,
    SelectTab(StatsTab),
    RefreshDrivesIcon,
    ScanStorageButton,
    ToggleCacheCategory(CacheCategory),
    CleanSelectedCaches,
}

pub struct StatsPopupView {
    pub visible: bool,
    pub surface: CompositionSurface,
    pub w: f32,
    pub h: f32,
    tab: StatsTab,
    top_procs: Vec<ProcessMemoryRow>,
    last_proc_sample: Instant,
    mouse_pos: Option<(f32, f32)>,
    pressed_action: Option<StatsAction>,
    hits: Vec<(D2D_RECT_F, StatsAction)>,
    fmt_hdr: IDWriteTextFormat,
    fmt_micro: IDWriteTextFormat,
    fmt_metric: IDWriteTextFormat,
    fmt_sub: IDWriteTextFormat,
    fmt_sub_left: IDWriteTextFormat,
    fmt_tiny_left: IDWriteTextFormat,
    fmt_lbl: IDWriteTextFormat,
    fmt_center: IDWriteTextFormat,
    fmt_tiny_center: IDWriteTextFormat,
    fmt_proc: IDWriteTextFormat,
    fmt_btn: IDWriteTextFormat,
}

impl StatsPopupView {
    pub fn new(
        gfx: &GfxContext,
        hwnd: HWND,
        dpi_scale: f32,
        acrylic: bool,
    ) -> windows::core::Result<Self> {
        let pw = (STATS_W as f32 * dpi_scale).round() as u32;
        let ph = (STATS_H as f32 * dpi_scale).round() as u32;
        let surface = CompositionSurface::new(gfx, hwnd, pw, ph, dpi_scale)?;
        if acrylic {
            apply_dwm_acrylic(hwnd, true);
        }

        Ok(Self {
            visible: false,
            surface,
            w: STATS_W as f32,
            h: STATS_H as f32,
            tab: StatsTab::default(),
            top_procs: Vec::new(),
            last_proc_sample: Instant::now() - Duration::from_secs(10),
            mouse_pos: None,
            pressed_action: None,
            hits: Vec::new(),
            fmt_hdr: gfx.create_text_format(13.5, FontWeight::SemiBold, TextAlign::Left, false)?,
            fmt_micro: gfx.create_text_format(10.0, FontWeight::SemiBold, TextAlign::Left, false)?,
            fmt_metric: gfx.create_text_format(22.0, FontWeight::SemiBold, TextAlign::Left, false)?,
            fmt_sub: gfx.create_text_format(11.0, FontWeight::Normal, TextAlign::Right, false)?,
            fmt_sub_left: gfx.create_text_format(
                10.5,
                FontWeight::Normal,
                TextAlign::Left,
                false,
            )?,
            fmt_tiny_left: gfx.create_text_format(
                9.8,
                FontWeight::Normal,
                TextAlign::Left,
                false,
            )?,
            fmt_lbl: gfx.create_text_format(11.5, FontWeight::SemiBold, TextAlign::Left, false)?,
            fmt_center: gfx.create_text_format(
                11.0,
                FontWeight::SemiBold,
                TextAlign::Center,
                false,
            )?,
            fmt_tiny_center: gfx.create_text_format(
                9.8,
                FontWeight::SemiBold,
                TextAlign::Center,
                false,
            )?,
            fmt_proc: gfx.create_text_format(11.5, FontWeight::Normal, TextAlign::Left, false)?,
            fmt_btn: gfx.create_text_format(11.5, FontWeight::SemiBold, TextAlign::Center, false)?,
        })
    }

    pub fn set_tab(&mut self, tab: StatsTab) {
        self.tab = tab;
        self.pressed_action = None;
        self.mouse_pos = None;
    }

    pub fn clear_input(&mut self) {
        self.pressed_action = None;
        self.mouse_pos = None;
    }

    pub fn current_tab(&self) -> StatsTab {
        self.tab
    }

    pub fn refresh_processes(&mut self, force: bool) {
        if force || self.last_proc_sample.elapsed() >= Duration::from_secs(2) {
            self.last_proc_sample = Instant::now();
            self.top_procs = sample_top_processes(5);
        }
    }

    pub fn set_mouse(&mut self, pos: Option<(f32, f32)>) {
        self.mouse_pos = pos;
        if pos.is_none() {
            self.pressed_action = None;
        }
    }

    pub fn on_mouse_down(&mut self, x: f32, y: f32) {
        self.pressed_action = hit_test_rects(&self.hits, x, y);
    }

    pub fn on_mouse_up(&mut self, x: f32, y: f32) -> Option<StatsAction> {
        let pressed = self.pressed_action.take();
        resolve_release_action(pressed, &self.hits, x, y)
    }

    #[allow(dead_code)]
    pub fn on_click(&self, x: f32, y: f32) -> Option<StatsAction> {
        hit_test_rects(&self.hits, x, y)
    }

    pub fn render(
        &mut self,
        cfg: &AppConfig,
        snap: &SystemSnapshot,
        battery: &BatteryHealth,
        storage: &StorageSnapshot,
    ) {
        self.hits.clear();
        self.surface.begin_draw();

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

        let header = HeaderLayout::new(self.w);
        self.render_header(cfg, &header);

        match self.tab {
            StatsTab::Monitor => self.render_monitor(cfg, snap, battery),
            StatsTab::Storage => self.render_storage(cfg, storage),
        }

        self.surface.end_draw();
    }

    fn render_header(&mut self, cfg: &AppConfig, header: &HeaderLayout) {
        let tokens = ThemeTokens::from_config(cfg);
        self.surface.draw_text_themed(
            cfg,
            "System Monitor",
            &self.fmt_hdr,
            header.title,
            if tokens.is_liquid {
                tokens.text_primary
            } else {
                INK_PRIMARY
            },
        );

        if tokens.is_liquid {
            self.surface
                .draw_themed_card(cfg, header.switcher_track, 12.0, false);
        } else {
            self.surface
                .fill_rounded_rect(header.switcher_track, 12.0, (1.0, 1.0, 1.0, 0.06));
            self.surface
                .stroke_rounded_rect(header.switcher_track, 12.0, 0.8, (1.0, 1.0, 1.0, 0.08));
        }

        for (tab, pill, label) in [
            (StatsTab::Monitor, header.tab_monitor, "Monitor"),
            (StatsTab::Storage, header.tab_storage, "Storage"),
        ] {
            let active = self.tab == tab;
            let hov = self.is_hovered(pill);
            if active {
                self.surface
                    .fill_rounded_rect(pill, 10.0, tokens.active_pill_fill);
                if tokens.is_liquid {
                    self.surface
                        .stroke_rounded_rect(pill, 10.0, 0.8, tokens.active_pill_rim);
                }
            } else if hov {
                self.surface
                    .fill_rounded_rect(pill, 10.0, tokens.hover_fill);
            }
            let text_col = if active || hov {
                tokens.text_primary
            } else {
                tokens.text_secondary
            };
            self.surface
                .draw_text_themed(cfg, label, &self.fmt_center, pill, text_col);
            self.hits.push((pill, StatsAction::SelectTab(tab)));
        }

        self.surface.draw_line(
            14.0,
            HEADER_DIVIDER_Y,
            self.w - 14.0,
            HEADER_DIVIDER_Y,
            1.0,
            tokens.divider,
        );
    }

    fn render_monitor(
        &mut self,
        cfg: &AppConfig,
        snap: &SystemSnapshot,
        battery: &BatteryHealth,
    ) {
        let tokens = ThemeTokens::from_config(cfg);
        let layout = MonitorLayout::new(self.w, self.h);

        // Row 1: 3 Grounded Bento Metric Cards (CPU, MEMORY, GPU)
        let ram_detail = if snap.ram_total_gb > 0.1 {
            format!("{:.1} / {:.1} GB", snap.ram_used_gb, snap.ram_total_gb)
        } else {
            "Memory".to_string()
        };

        self.draw_sparkline_card(cfg, layout.cpu_card, "CPU", snap.cpu_pct, &snap.cpu_history);
        self.draw_memory_card(cfg, layout.mem_card, "MEMORY", snap.ram_pct, &ram_detail);
        self.draw_sparkline_card(cfg, layout.gpu_card, "GPU", snap.gpu_pct, &snap.gpu_history);

        // Row 2: Power & System Bento Strip
        self.draw_power_card(cfg, layout.power_card, battery, &snap.uptime_text);

        // Row 3: Top Memory Bento Card
        self.draw_bento_card(cfg, layout.proc_card);
        self.surface.draw_text_themed(
            cfg,
            "Top Memory",
            &self.fmt_lbl,
            layout.proc_title,
            if tokens.is_liquid {
                tokens.text_primary
            } else {
                INK_PRIMARY
            },
        );
        if !snap.uptime_text.is_empty() {
            self.surface.draw_text_themed(
                cfg,
                &snap.uptime_text,
                &self.fmt_sub,
                layout.proc_uptime,
                if tokens.is_liquid {
                    tokens.text_secondary
                } else {
                    INK_SECONDARY
                },
            );
        }
        self.surface.draw_line(
            layout.proc_card.left + 12.0,
            layout.proc_divider_y,
            layout.proc_card.right - 12.0,
            layout.proc_divider_y,
            1.0,
            tokens.divider,
        );

        let max_mem = self
            .top_procs
            .iter()
            .take(5)
            .map(|p| p.mem_mb)
            .max()
            .unwrap_or(1)
            .max(1);
        let row_h = 35.0f32;
        let row_inner_w = (layout.proc_card.right - layout.proc_card.left) - 24.0;
        for (i, proc) in self.top_procs.iter().take(5).enumerate() {
            let ry = layout.proc_rows_top + i as f32 * row_h;
            self.surface.draw_text_themed(
                cfg,
                &proc.name,
                &self.fmt_proc,
                rect_f(layout.proc_card.left + 12.0, ry + 2.0, row_inner_w - 86.0, 22.0),
                tokens.text_primary,
            );
            let mem_lbl = if proc.mem_mb >= 1024 {
                format!("{:.2} GB", proc.mem_mb as f32 / 1024.0)
            } else {
                format!("{} MB", proc.mem_mb)
            };
            self.surface.draw_text_themed(
                cfg,
                &mem_lbl,
                &self.fmt_sub,
                rect_f(layout.proc_card.right - 88.0, ry + 2.0, 76.0, 22.0),
                tokens.text_secondary,
            );

            // Whisper-soft 3px proportional accent bar tucked along bottom edge of each row
            let bar_y = ry + 27.0;
            let bar_x = layout.proc_card.left + 12.0;
            self.surface.fill_rounded_rect(
                rect_f(bar_x, bar_y, row_inner_w, 3.0),
                1.5,
                (1.0, 1.0, 1.0, 0.05),
            );
            let frac = (proc.mem_mb as f32 / max_mem as f32).clamp(0.04, 1.0);
            let fill_w = (row_inner_w * frac).max(8.0);
            self.surface.fill_rounded_rect(
                rect_f(bar_x, bar_y, fill_w, 3.0),
                1.5,
                (ACCENT_SKY.0, ACCENT_SKY.1, ACCENT_SKY.2, 0.52),
            );
        }

        // Footer: Task Manager & Resource Monitor frosted pill buttons
        let btn_w = layout.task_manager_btn.right - layout.task_manager_btn.left;
        for (idx, (r, label, act)) in [
            (
                layout.task_manager_btn,
                "Task Manager",
                StatsAction::OpenTaskManager,
            ),
            (
                layout.resource_monitor_btn,
                "Resource Monitor",
                StatsAction::OpenResourceMonitor,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let hov = self.is_hovered(r);
            self.surface.fill_rounded_rect(
                r,
                10.0,
                if hov {
                    (1.0, 1.0, 1.0, 0.14)
                } else {
                    (1.0, 1.0, 1.0, 0.07)
                },
            );
            self.surface.stroke_rounded_rect(
                r,
                10.0,
                0.85,
                (1.0, 1.0, 1.0, if hov { 0.18 } else { 0.10 }),
            );

            let ic = (0.90, 0.93, 0.98, 0.95);
            let icy = (r.top + r.bottom) * 0.5;
            if idx == 0 {
                self.draw_grid_activity_icon(r.left + 21.0, icy, ic);
            } else {
                self.draw_gauge_icon(r.left + 21.0, icy, ic);
            }
            self.surface.draw_text(
                label,
                &self.fmt_btn,
                rect_f(r.left + 22.0, r.top, btn_w - 28.0, r.bottom - r.top),
                INK_PRIMARY,
            );
            self.hits.push((r, act));
        }
    }

    fn draw_bento_card(&self, cfg: &AppConfig, card: D2D_RECT_F) {
        if cfg.is_liquid_glass() {
            self.surface.draw_themed_card(cfg, card, CARD_RADIUS, false);
        } else {
            self.surface
                .fill_rounded_rect(card, CARD_RADIUS, CARD_FILL);
            self.surface
                .stroke_rounded_rect(card, CARD_RADIUS, 0.85, CARD_BORDER);
        }
    }

    fn draw_sparkline_card(
        &self,
        cfg: &AppConfig,
        card: D2D_RECT_F,
        title: &str,
        pct: u32,
        history: &[u32],
    ) {
        let tokens = ThemeTokens::from_config(cfg);
        self.draw_bento_card(cfg, card);
        let inner_w = (card.right - card.left) - 20.0;
        self.surface.draw_text_themed(
            cfg,
            title,
            &self.fmt_micro,
            rect_f(card.left + 10.0, card.top + 9.0, inner_w, 14.0),
            if tokens.is_liquid {
                tokens.text_secondary
            } else {
                INK_SECONDARY
            },
        );
        self.surface.draw_text_themed(
            cfg,
            &format!("{pct}%"),
            &self.fmt_metric,
            rect_f(card.left + 10.0, card.top + 24.0, inner_w, 28.0),
            load_headline_color(pct),
        );

        let sx = card.left + 10.0;
        let sh = 22.0f32;
        let sy = card.bottom - 10.0 - sh;
        let base_y = sy + sh;
        self.surface
            .draw_line(sx, base_y, sx + inner_w, base_y, 1.0, (1.0, 1.0, 1.0, 0.08));

        let stroke_col = load_accent_color(pct, ACCENT_SKY);
        if history.len() >= 2 {
            let step = inner_w / (history.len() - 1) as f32;
            for i in 1..history.len() {
                let x0 = sx + (i - 1) as f32 * step;
                let x1 = sx + i as f32 * step;
                let y0 = sy + sh - (history[i - 1].min(100) as f32 / 100.0) * (sh - 3.0) - 1.5;
                let y1 = sy + sh - (history[i].min(100) as f32 / 100.0) * (sh - 3.0) - 1.5;
                self.surface.draw_line(x0, y0, x1, y1, 1.6, stroke_col);
            }
        } else {
            let flat_y = sy + sh - (pct.min(100) as f32 / 100.0) * (sh - 3.0) - 1.5;
            self.surface
                .draw_line(sx, flat_y, sx + inner_w, flat_y, 1.6, stroke_col);
        }
    }

    fn draw_memory_card(
        &self,
        cfg: &AppConfig,
        card: D2D_RECT_F,
        title: &str,
        pct: u32,
        detail: &str,
    ) {
        let tokens = ThemeTokens::from_config(cfg);
        self.draw_bento_card(cfg, card);
        let inner_w = (card.right - card.left) - 20.0;
        self.surface.draw_text_themed(
            cfg,
            title,
            &self.fmt_micro,
            rect_f(card.left + 10.0, card.top + 9.0, inner_w, 14.0),
            if tokens.is_liquid {
                tokens.text_secondary
            } else {
                INK_SECONDARY
            },
        );
        self.surface.draw_text_themed(
            cfg,
            &format!("{pct}%"),
            &self.fmt_metric,
            rect_f(card.left + 10.0, card.top + 24.0, inner_w, 28.0),
            load_headline_color(pct),
        );

        let bar_h = 6.0f32;
        let bar_y = card.bottom - 10.0 - bar_h;
        self.surface.draw_text_themed(
            cfg,
            detail,
            &self.fmt_tiny_left,
            rect_f(card.left + 10.0, bar_y - 17.0, inner_w, 14.0),
            if tokens.is_liquid {
                tokens.text_secondary
            } else {
                INK_SECONDARY
            },
        );

        let track = rect_f(card.left + 10.0, bar_y, inner_w, bar_h);
        self.surface
            .fill_rounded_rect(track, 3.0, (1.0, 1.0, 1.0, 0.10));
        if pct > 0 {
            let fill_w = (inner_w * (pct.min(100) as f32 / 100.0)).max(6.0);
            self.surface.fill_rounded_rect(
                rect_f(track.left, track.top, fill_w, bar_h),
                3.0,
                load_accent_color(pct, ACCENT_PLATINUM),
            );
        }
    }

    fn draw_power_card(
        &self,
        cfg: &AppConfig,
        card: D2D_RECT_F,
        battery: &BatteryHealth,
        uptime_text: &str,
    ) {
        let tokens = ThemeTokens::from_config(cfg);
        self.draw_bento_card(cfg, card);

        if !battery.has_battery {
            let mid_y = (card.top + card.bottom) * 0.5;
            self.draw_ac_plug_icon(card.left + 18.0, mid_y, ACCENT_PLATINUM);
            let (ac_rect, uptime_rect) = ac_power_label_rects(card);
            self.surface.draw_text_themed(
                cfg,
                "AC Power",
                &self.fmt_lbl,
                ac_rect,
                if tokens.is_liquid {
                    tokens.text_primary
                } else {
                    INK_PRIMARY
                },
            );
            let right_label = if uptime_text.is_empty() {
                "System Uptime".to_string()
            } else {
                format!("System Uptime · {uptime_text}")
            };
            self.surface.draw_text_themed(
                cfg,
                &right_label,
                &self.fmt_sub,
                uptime_rect,
                if tokens.is_liquid {
                    tokens.text_secondary
                } else {
                    INK_SECONDARY
                },
            );
            return;
        }

        let bar_col = if battery.percent <= 15 && !battery.charging && !battery.ac_online {
            TONE_CORAL
        } else if battery.percent <= 25 && !battery.charging && !battery.ac_online {
            TONE_AMBER
        } else {
            ACCENT_PLATINUM
        };

        // Top-left: Battery icon + bold percentage + status
        let bx = card.left + 12.0;
        let by = card.top + 13.0;
        self.surface
            .stroke_rounded_rect(rect_f(bx, by, 18.0, 10.5), 2.5, 1.3, bar_col);
        self.surface
            .fill_rounded_rect(rect_f(bx + 18.8, by + 3.0, 2.0, 4.5), 0.9, bar_col);
        let inner_fill = ((battery.percent.min(100) as f32 / 100.0) * 13.5).max(1.5);
        self.surface
            .fill_rounded_rect(rect_f(bx + 2.2, by + 2.2, inner_fill, 6.1), 1.2, bar_col);
        if battery.charging || battery.ac_online {
            let bolt = (0.98, 0.99, 1.0, 0.98);
            self.surface
                .draw_line(bx + 10.0, by - 1.5, bx + 7.5, by + 5.2, 1.35, bolt);
            self.surface
                .draw_line(bx + 7.5, by + 5.2, bx + 11.2, by + 5.2, 1.35, bolt);
            self.surface
                .draw_line(bx + 11.2, by + 5.2, bx + 8.8, by + 11.8, 1.35, bolt);
        }

        self.surface.draw_text(
            &format!("{}%", battery.percent),
            &self.fmt_lbl,
            rect_f(bx + 26.0, card.top + 9.0, 40.0, 18.0),
            INK_PRIMARY,
        );

        let status = if battery.charging {
            "Charging".to_string()
        } else if battery.ac_online {
            "Plugged In".to_string()
        } else if let Some(secs) = battery.life_secs {
            let mins = secs / 60;
            let h = mins / 60;
            let m = mins % 60;
            if h > 0 {
                format!("{h}h {m}m left")
            } else {
                format!("{m}m left")
            }
        } else {
            "On Battery".to_string()
        };
        self.surface.draw_text(
            &status,
            &self.fmt_sub_left,
            rect_f(bx + 66.0, card.top + 9.5, 110.0, 17.0),
            INK_SECONDARY,
        );

        // Top-right: subtle Health pill (no orphaned floating dot)
        if let Some(hp) = battery.health_pct {
            let h_col = battery_health_color(hp);
            let (pill_w, text) = if battery.packs_partial {
                (106.0, format!("Pack 1 {hp}%"))
            } else {
                (82.0, format!("Health {hp}%"))
            };
            let pill = rect_f(card.right - 12.0 - pill_w, card.top + 9.5, pill_w, 18.0);
            self.surface
                .fill_rounded_rect(pill, 9.0, (h_col.0, h_col.1, h_col.2, 0.14));
            self.surface
                .draw_text(&text, &self.fmt_tiny_center, pill, h_col);
        }

        // Middle quiet metadata: cycles & uptime / capacity
        let meta = format_battery_meta(battery, uptime_text);
        if !meta.is_empty() {
            self.surface.draw_text(
                &meta,
                &self.fmt_tiny_left,
                rect_f(bx, card.top + 28.0, (card.right - card.left) - 24.0, 14.0),
                (INK_SECONDARY.0, INK_SECONDARY.1, INK_SECONDARY.2, 0.80),
            );
        }

        // Bottom: sleek 4.5px full-width capsule battery bar
        let bar_x = card.left + 12.0;
        let bar_w = (card.right - card.left) - 24.0;
        let bar_y = card.bottom - 12.0;
        self.surface.fill_rounded_rect(
            rect_f(bar_x, bar_y, bar_w, 4.5),
            2.25,
            (1.0, 1.0, 1.0, 0.09),
        );
        let fill_w = (bar_w * (battery.percent.min(100) as f32 / 100.0)).max(4.5);
        self.surface
            .fill_rounded_rect(rect_f(bar_x, bar_y, fill_w, 4.5), 2.25, bar_col);
    }

    fn render_storage(&mut self, cfg: &AppConfig, storage: &StorageSnapshot) {
        let tokens = ThemeTokens::from_config(cfg);
        let drive_count = storage.drives.len().min(3);
        let cat_count = storage.categories.len().min(5);
        let layout = StorageLayout::new(self.w, self.h, drive_count, cat_count);

        // Card 1: Drives Bento Card
        self.draw_bento_card(cfg, layout.drives_card);
        self.surface.draw_text_themed(
            cfg,
            "Drives",
            &self.fmt_lbl,
            layout.drives_title,
            if tokens.is_liquid {
                tokens.text_primary
            } else {
                INK_PRIMARY
            },
        );

        let refresh_hov = self.is_hovered(layout.refresh_btn);
        self.surface.fill_rounded_rect(
            layout.refresh_btn,
            12.0,
            if refresh_hov {
                (1.0, 1.0, 1.0, 0.14)
            } else {
                (1.0, 1.0, 1.0, 0.06)
            },
        );
        self.surface.stroke_rounded_rect(
            layout.refresh_btn,
            12.0,
            0.8,
            (1.0, 1.0, 1.0, if refresh_hov { 0.18 } else { 0.09 }),
        );
        let refresh_col = if storage.scanning || refresh_hov {
            INK_PRIMARY
        } else {
            (0.76, 0.80, 0.88, 0.90)
        };
        self.draw_refresh_icon(
            (layout.refresh_btn.left + layout.refresh_btn.right) * 0.5,
            (layout.refresh_btn.top + layout.refresh_btn.bottom) * 0.5,
            refresh_col,
        );
        self.hits
            .push((layout.refresh_btn, StatsAction::RefreshDrivesIcon));

        if storage.drives.is_empty() {
            let empty_msg = if storage.scanning {
                "Scanning drives..."
            } else {
                "Click Scan to inspect drives"
            };
            self.surface.draw_text(
                empty_msg,
                &self.fmt_center,
                layout.drives_empty,
                INK_SECONDARY,
            );
        } else {
            for (drive, row) in storage.drives.iter().take(3).zip(&layout.drive_rows) {
                let badge_text = drive.letter.trim_end_matches('\\');
                self.surface
                    .fill_rounded_rect(row.badge, 5.0, (1.0, 1.0, 1.0, 0.08));
                self.surface
                    .draw_text(badge_text, &self.fmt_tiny_center, row.badge, INK_PRIMARY);

                let vol_name = if drive.label.is_empty() {
                    "Local Disk"
                } else {
                    &drive.label
                };
                self.surface.draw_text(
                    vol_name,
                    &self.fmt_sub_left,
                    row.label,
                    (0.86, 0.89, 0.94, 0.94),
                );

                let pct = drive.used_pct().min(100);
                let capacity = format!("{pct}% · {} free", format_bytes(drive.free_bytes));
                self.surface.draw_text(
                    &capacity,
                    &self.fmt_sub,
                    row.capacity,
                    INK_SECONDARY,
                );

                self.surface
                    .fill_rounded_rect(row.bar_track, 3.5, (1.0, 1.0, 1.0, 0.10));
                if pct > 0 {
                    let track_w = row.bar_track.right - row.bar_track.left;
                    let fill_w = (track_w * (pct as f32 / 100.0)).max(7.0);
                    let bar_fill = rect_f(
                        row.bar_track.left,
                        row.bar_track.top,
                        fill_w,
                        row.bar_track.bottom - row.bar_track.top,
                    );
                    self.surface
                        .fill_rounded_rect(bar_fill, 3.5, drive_bar_color(pct));
                }
            }
        }

        // Card 2: Safe Caches Bento Card
        self.draw_bento_card(cfg, layout.caches_card);
        self.surface.draw_text_themed(
            cfg,
            "Safe Caches",
            &self.fmt_lbl,
            layout.caches_title,
            if tokens.is_liquid {
                tokens.text_primary
            } else {
                INK_PRIMARY
            },
        );

        let badge_text = if storage.scanning {
            "Scanning...".to_string()
        } else if storage.categories.is_empty() {
            "Not scanned".to_string()
        } else {
            format_bytes(storage.total_reclaimable)
        };
        self.surface
            .fill_rounded_rect(layout.reclaim_badge, 10.0, (1.0, 1.0, 1.0, 0.07));
        self.surface.draw_text(
            &badge_text,
            &self.fmt_tiny_center,
            layout.reclaim_badge,
            (0.86, 0.89, 0.95, 0.94),
        );
        self.surface.draw_line(
            layout.caches_card.left + 12.0,
            layout.caches_divider_y,
            layout.caches_card.right - 12.0,
            layout.caches_divider_y,
            1.0,
            (1.0, 1.0, 1.0, 0.06),
        );

        if storage.categories.is_empty() {
            let empty_msg = if storage.scanning {
                "Scanning safe caches..."
            } else {
                "Click Scan to check safe caches"
            };
            self.surface.draw_text(
                empty_msg,
                &self.fmt_center,
                layout.caches_empty,
                INK_SECONDARY,
            );
        } else {
            for (i, (info, row)) in storage
                .categories
                .iter()
                .take(5)
                .zip(&layout.category_rows)
                .enumerate()
            {
                if i > 0 {
                    self.surface.draw_line(
                        layout.caches_card.left + 14.0,
                        row.bounds.top - 1.0,
                        layout.caches_card.right - 14.0,
                        row.bounds.top - 1.0,
                        1.0,
                        (1.0, 1.0, 1.0, 0.045),
                    );
                }

                let hov = !storage.cleaning && self.is_hovered(row.bounds);
                if hov {
                    self.surface
                        .fill_rounded_rect(row.bounds, 9.0, (1.0, 1.0, 1.0, 0.06));
                }

                self.draw_checkbox(row.checkbox, info.selected, hov);

                let label_alpha = if info.selected { 0.98 } else { 0.72 };
                let sub_alpha = if info.selected { 0.86 } else { 0.56 };
                self.surface.draw_text(
                    info.category.label(),
                    &self.fmt_lbl,
                    row.label,
                    (INK_PRIMARY.0, INK_PRIMARY.1, INK_PRIMARY.2, label_alpha),
                );
                let subtitle = if info.category == CacheCategory::RecycleBin && info.item_count > 0
                {
                    format!("{} · {} items", info.category.subtitle(), info.item_count)
                } else {
                    info.category.subtitle().to_string()
                };
                self.surface.draw_text(
                    &subtitle,
                    &self.fmt_tiny_left,
                    row.subtitle,
                    (INK_SECONDARY.0, INK_SECONDARY.1, INK_SECONDARY.2, sub_alpha),
                );

                let size_col = if info.bytes == 0 {
                    (0.74, 0.78, 0.85, 0.84)
                } else if info.selected {
                    INK_PRIMARY
                } else {
                    (0.72, 0.76, 0.84, 0.84)
                };
                self.surface.draw_text(
                    &format_bytes(info.bytes),
                    &self.fmt_sub,
                    row.size,
                    size_col,
                );

                self.hits
                    .push((row.bounds, StatsAction::ToggleCacheCategory(info.category)));
            }
        }

        // Footer: summary + smoked-glass Scan + luminous platinum Clean CTA
        let selected_bytes = storage_selected_bytes(storage);
        let summary_text = format_storage_summary(storage, selected_bytes);
        let summary_col = if storage.last_freed_bytes.is_some() && !storage.cleaning {
            INK_PRIMARY
        } else {
            (0.84, 0.87, 0.93, 0.94)
        };
        self.surface.draw_text(
            &summary_text,
            &self.fmt_sub_left,
            layout.footer_summary,
            summary_col,
        );

        let scan_enabled = !storage.scanning && !storage.cleaning;
        let scan_hov = scan_enabled && self.is_hovered(layout.scan_btn);
        let scan_fill = if scan_hov {
            (1.0, 1.0, 1.0, 0.14)
        } else {
            (1.0, 1.0, 1.0, 0.07)
        };
        let scan_stroke = (1.0, 1.0, 1.0, if scan_hov { 0.18 } else { 0.11 });
        let scan_ink = if scan_enabled {
            INK_PRIMARY
        } else {
            (0.62, 0.66, 0.74, 0.48)
        };
        self.surface
            .fill_rounded_rect(layout.scan_btn, 10.0, scan_fill);
        self.surface
            .stroke_rounded_rect(layout.scan_btn, 10.0, 0.85, scan_stroke);
        self.draw_scan_icon(
            layout.scan_btn.left + 16.0,
            (layout.scan_btn.top + layout.scan_btn.bottom) * 0.5,
            scan_ink,
        );
        self.surface.draw_text(
            if storage.scanning { "Scan.." } else { "Scan" },
            &self.fmt_center,
            rect_f(
                layout.scan_btn.left + 21.0,
                layout.scan_btn.top,
                layout.scan_btn.right - layout.scan_btn.left - 25.0,
                layout.scan_btn.bottom - layout.scan_btn.top,
            ),
            scan_ink,
        );
        if scan_enabled {
            self.hits.push((layout.scan_btn, StatsAction::ScanStorageButton));
        }

        let clean_enabled = can_clean_storage(storage, selected_bytes);
        let clean_hov = clean_enabled && self.is_hovered(layout.clean_btn);
        let (clean_fill, clean_stroke, clean_ink) = if clean_enabled {
            (
                if clean_hov {
                    (0.97, 0.98, 1.0, 1.0)
                } else {
                    ACCENT_PLATINUM
                },
                (1.0, 1.0, 1.0, 0.24),
                OBSIDIAN_INK,
            )
        } else {
            (
                (1.0, 1.0, 1.0, 0.05),
                (1.0, 1.0, 1.0, 0.08),
                (0.62, 0.66, 0.74, 0.45),
            )
        };
        self.surface
            .fill_rounded_rect(layout.clean_btn, 10.0, clean_fill);
        self.surface
            .stroke_rounded_rect(layout.clean_btn, 10.0, 0.85, clean_stroke);
        self.draw_clean_icon(
            layout.clean_btn.left + 16.0,
            (layout.clean_btn.top + layout.clean_btn.bottom) * 0.5,
            clean_ink,
        );
        self.surface.draw_text(
            "Clean",
            &self.fmt_center,
            rect_f(
                layout.clean_btn.left + 21.0,
                layout.clean_btn.top,
                layout.clean_btn.right - layout.clean_btn.left - 25.0,
                layout.clean_btn.bottom - layout.clean_btn.top,
            ),
            clean_ink,
        );
        if clean_enabled {
            self.hits
                .push((layout.clean_btn, StatsAction::CleanSelectedCaches));
        }
    }

    fn is_hovered(&self, rect: D2D_RECT_F) -> bool {
        self.mouse_pos
            .is_some_and(|(mx, my)| point_in_rect(mx, my, rect))
    }

    fn draw_checkbox(&self, rect: D2D_RECT_F, checked: bool, hovered: bool) {
        if checked {
            self.surface.fill_rounded_rect(rect, 4.5, ACCENT_SKY);
            self.surface.draw_line(
                rect.left + 3.8,
                rect.top + 8.3,
                rect.left + 6.7,
                rect.top + 11.3,
                1.7,
                OBSIDIAN_INK,
            );
            self.surface.draw_line(
                rect.left + 6.7,
                rect.top + 11.3,
                rect.left + 12.2,
                rect.top + 4.8,
                1.7,
                OBSIDIAN_INK,
            );
        } else {
            self.surface.fill_rounded_rect(
                rect,
                4.5,
                (1.0, 1.0, 1.0, if hovered { 0.09 } else { 0.04 }),
            );
            self.surface.stroke_rounded_rect(
                rect,
                4.5,
                1.1,
                (0.76, 0.80, 0.88, if hovered { 0.70 } else { 0.42 }),
            );
        }
    }

    fn draw_grid_activity_icon(&self, cx: f32, cy: f32, rgba: (f32, f32, f32, f32)) {
        // Minimalist 2x2 Bento activity grid icon
        let s = 4.2f32;
        let g = 1.6f32;
        for (dx, dy) in [(-s - g * 0.5, -s - g * 0.5), (g * 0.5, -s - g * 0.5), (-s - g * 0.5, g * 0.5), (g * 0.5, g * 0.5)] {
            self.surface
                .stroke_rounded_rect(rect_f(cx + dx, cy + dy, s, s), 1.0, 1.2, rgba);
        }
    }

    fn draw_gauge_icon(&self, cx: f32, cy: f32, rgba: (f32, f32, f32, f32)) {
        self.surface
            .draw_arc(cx, cy + 1.5, 5.6, 165.0, 210.0, 1.4, rgba);
        self.surface
            .draw_line(cx, cy + 1.5, cx + 3.1, cy - 2.3, 1.4, rgba);
        self.surface.fill_ellipse(cx, cy + 1.5, 1.25, 1.25, rgba);
    }

    fn draw_ac_plug_icon(&self, cx: f32, cy: f32, rgba: (f32, f32, f32, f32)) {
        self.surface.draw_line(cx - 2.0, cy - 4.5, cx - 2.0, cy - 1.5, 1.3, rgba);
        self.surface.draw_line(cx + 2.0, cy - 4.5, cx + 2.0, cy - 1.5, 1.3, rgba);
        self.surface
            .stroke_rounded_rect(rect_f(cx - 3.8, cy - 1.5, 7.6, 4.8), 1.5, 1.3, rgba);
        self.surface.draw_line(cx, cy + 3.3, cx, cy + 6.0, 1.3, rgba);
    }

    fn draw_refresh_icon(&self, cx: f32, cy: f32, rgba: (f32, f32, f32, f32)) {
        let r = 5.0f32;
        self.surface.draw_arc(cx, cy, r, 25.0, 285.0, 1.45, rgba);

        let end_rad = (-50.0_f32).to_radians();
        let px = cx + r * end_rad.cos();
        let py = cy + r * end_rad.sin();
        let tx = -end_rad.sin();
        let ty = end_rad.cos();
        let rx = end_rad.cos();
        let ry = end_rad.sin();

        let tip = (px + tx * 2.2, py + ty * 2.2);
        let wing_a = (px - tx * 1.4 + rx * 2.2, py - ty * 1.4 + ry * 2.2);
        let wing_b = (px - tx * 1.4 - rx * 2.2, py - ty * 1.4 - ry * 2.2);
        self.surface.fill_triangle(tip, wing_a, wing_b, rgba);
    }

    fn draw_scan_icon(&self, cx: f32, cy: f32, rgba: (f32, f32, f32, f32)) {
        self.surface
            .stroke_ellipse(cx - 1.0, cy - 1.0, 3.6, 3.6, 1.35, rgba);
        self.surface
            .draw_line(cx + 1.6, cy + 1.6, cx + 4.4, cy + 4.4, 1.5, rgba);
    }

    fn draw_clean_icon(&self, cx: f32, cy: f32, rgba: (f32, f32, f32, f32)) {
        self.surface
            .draw_line(cx - 2.0, cy - 4.8, cx + 2.0, cy - 4.8, 1.25, rgba);
        self.surface
            .draw_line(cx - 4.5, cy - 3.0, cx + 4.5, cy - 3.0, 1.3, rgba);
        self.surface.stroke_rounded_rect(
            rect_f(cx - 3.6, cy - 3.0, 7.2, 8.0),
            1.5,
            1.25,
            rgba,
        );
        self.surface
            .draw_line(cx - 1.3, cy - 0.8, cx - 1.3, cy + 2.8, 1.1, rgba);
        self.surface
            .draw_line(cx + 1.3, cy - 0.8, cx + 1.3, cy + 2.8, 1.1, rgba);
    }
}

struct HeaderLayout {
    title: D2D_RECT_F,
    switcher_track: D2D_RECT_F,
    tab_monitor: D2D_RECT_F,
    tab_storage: D2D_RECT_F,
}

impl HeaderLayout {
    fn new(w: f32) -> Self {
        let track_w = 134.0;
        let track_x = w - 14.0 - track_w;
        Self {
            title: rect_f(16.0, 14.0, track_x - 24.0, 24.0),
            switcher_track: rect_f(track_x, 14.0, track_w, 24.0),
            tab_monitor: rect_f(track_x + 2.0, 16.0, 64.0, 20.0),
            tab_storage: rect_f(track_x + 68.0, 16.0, 64.0, 20.0),
        }
    }
}

struct MonitorLayout {
    cpu_card: D2D_RECT_F,
    mem_card: D2D_RECT_F,
    gpu_card: D2D_RECT_F,
    power_card: D2D_RECT_F,
    proc_card: D2D_RECT_F,
    proc_title: D2D_RECT_F,
    proc_uptime: D2D_RECT_F,
    proc_divider_y: f32,
    proc_rows_top: f32,
    task_manager_btn: D2D_RECT_F,
    resource_monitor_btn: D2D_RECT_F,
}

impl MonitorLayout {
    fn new(w: f32, h: f32) -> Self {
        let inner_w = w - 28.0;
        let gap = 8.0;
        let card_w = (inner_w - gap * 2.0) / 3.0;
        let row1_y = 54.0;
        let row1_h = 94.0;
        let power_y = row1_y + row1_h + 8.0;
        let power_h = 62.0;
        let proc_y = power_y + power_h + 8.0;
        let footer_y = h - 46.0;
        let proc_h = (footer_y - 12.0) - proc_y;
        let btn_w = (inner_w - 10.0) * 0.5;

        Self {
            cpu_card: rect_f(14.0, row1_y, card_w, row1_h),
            mem_card: rect_f(14.0 + card_w + gap, row1_y, card_w, row1_h),
            gpu_card: rect_f(14.0 + (card_w + gap) * 2.0, row1_y, card_w, row1_h),
            power_card: rect_f(14.0, power_y, inner_w, power_h),
            proc_card: rect_f(14.0, proc_y, inner_w, proc_h),
            proc_title: rect_f(26.0, proc_y + 10.0, 120.0, 18.0),
            proc_uptime: rect_f(w - 140.0, proc_y + 10.0, 114.0, 18.0),
            proc_divider_y: proc_y + 34.0,
            proc_rows_top: proc_y + 40.0,
            task_manager_btn: rect_f(14.0, footer_y, btn_w, 34.0),
            resource_monitor_btn: rect_f(14.0 + btn_w + 10.0, footer_y, btn_w, 34.0),
        }
    }
}

struct DriveRowLayout {
    badge: D2D_RECT_F,
    label: D2D_RECT_F,
    capacity: D2D_RECT_F,
    bar_track: D2D_RECT_F,
}

struct CategoryRowLayout {
    bounds: D2D_RECT_F,
    checkbox: D2D_RECT_F,
    label: D2D_RECT_F,
    subtitle: D2D_RECT_F,
    size: D2D_RECT_F,
}

struct StorageLayout {
    drives_card: D2D_RECT_F,
    drives_title: D2D_RECT_F,
    refresh_btn: D2D_RECT_F,
    drives_empty: D2D_RECT_F,
    drive_rows: Vec<DriveRowLayout>,
    caches_card: D2D_RECT_F,
    caches_title: D2D_RECT_F,
    reclaim_badge: D2D_RECT_F,
    caches_divider_y: f32,
    caches_empty: D2D_RECT_F,
    category_rows: Vec<CategoryRowLayout>,
    footer_summary: D2D_RECT_F,
    scan_btn: D2D_RECT_F,
    clean_btn: D2D_RECT_F,
}

impl StorageLayout {
    fn new(w: f32, h: f32, drive_count: usize, category_count: usize) -> Self {
        let inner_w = w - 28.0;
        let drives_card = rect_f(14.0, 54.0, inner_w, 128.0);
        let refresh_btn = rect_f(drives_card.right - 34.0, 62.0, 24.0, 24.0);
        let row_inner_w = inner_w - 24.0;

        let mut drive_rows = Vec::with_capacity(drive_count.min(3));
        for i in 0..drive_count.min(3) {
            let ry = 90.0 + i as f32 * 29.0;
            drive_rows.push(DriveRowLayout {
                badge: rect_f(26.0, ry, 24.0, 16.0),
                label: rect_f(56.0, ry, 114.0, 16.0),
                capacity: rect_f(174.0, ry, row_inner_w - 148.0, 16.0),
                bar_track: rect_f(26.0, ry + 18.5, row_inner_w, 7.0),
            });
        }

        let footer_y = h - 46.0;
        let caches_y = 190.0;
        let caches_h = (footer_y - 12.0) - caches_y;
        let caches_card = rect_f(14.0, caches_y, inner_w, caches_h);
        let reclaim_badge = rect_f(caches_card.right - 98.0, caches_y + 9.0, 86.0, 20.0);
        let caches_divider_y = caches_y + 35.0;

        let mut category_rows = Vec::with_capacity(category_count.min(5));
        for i in 0..category_count.min(5) {
            let ry = caches_divider_y + 5.0 + i as f32 * 42.0;
            let bounds = rect_f(20.0, ry, inner_w - 12.0, 40.0);
            category_rows.push(CategoryRowLayout {
                bounds,
                checkbox: rect_f(28.0, ry + 12.0, 16.0, 16.0),
                label: rect_f(52.0, ry + 4.0, inner_w - 134.0, 16.0),
                subtitle: rect_f(52.0, ry + 21.0, inner_w - 134.0, 15.0),
                size: rect_f(bounds.right - 84.0, ry + 11.0, 76.0, 18.0),
            });
        }

        let clean_btn = rect_f(w - 14.0 - 80.0, footer_y + 1.0, 80.0, 32.0);
        let scan_btn = rect_f(clean_btn.left - 8.0 - 76.0, footer_y + 1.0, 76.0, 32.0);
        Self {
            drives_card,
            drives_title: rect_f(26.0, 64.0, 120.0, 18.0),
            refresh_btn,
            drives_empty: rect_f(26.0, 92.0, row_inner_w, 78.0),
            drive_rows,
            caches_card,
            caches_title: rect_f(26.0, caches_y + 10.0, 150.0, 18.0),
            reclaim_badge,
            caches_divider_y,
            caches_empty: rect_f(26.0, caches_divider_y + 8.0, row_inner_w, caches_h - 48.0),
            category_rows,
            footer_summary: rect_f(18.0, footer_y + 1.0, scan_btn.left - 24.0, 32.0),
            scan_btn,
            clean_btn,
        }
    }
}

fn hit_test_rects(hits: &[(D2D_RECT_F, StatsAction)], x: f32, y: f32) -> Option<StatsAction> {
    for (r, act) in hits.iter().rev() {
        if point_in_rect(x, y, *r) {
            return Some(*act);
        }
    }
    None
}

fn resolve_release_action(
    pressed: Option<StatsAction>,
    hits: &[(D2D_RECT_F, StatsAction)],
    x: f32,
    y: f32,
) -> Option<StatsAction> {
    let pressed_act = pressed?;
    let released_act = hit_test_rects(hits, x, y)?;
    (released_act == pressed_act).then_some(released_act)
}

fn storage_selected_bytes(storage: &StorageSnapshot) -> u64 {
    storage
        .categories
        .iter()
        .filter(|c| c.selected)
        .fold(0_u64, |acc, c| acc.saturating_add(c.bytes))
}

fn can_clean_storage(storage: &StorageSnapshot, selected_bytes: u64) -> bool {
    selected_bytes > 0 && !storage.scanning && !storage.cleaning
}

fn format_storage_summary(storage: &StorageSnapshot, selected_bytes: u64) -> String {
    if storage.cleaning {
        "Cleaning...".to_string()
    } else if storage.scanning && storage.categories.is_empty() {
        "Scanning...".to_string()
    } else if storage.categories.is_empty() {
        "Ready to scan".to_string()
    } else if let Some(freed) = storage.last_freed_bytes {
        if selected_bytes == 0 {
            format!("Freed {}", format_bytes(freed))
        } else {
            format!(
                "Freed {} · {} selected",
                format_bytes(freed),
                format_bytes(selected_bytes)
            )
        }
    } else {
        format!("{} selected", format_bytes(selected_bytes))
    }
}

fn load_headline_color(pct: u32) -> (f32, f32, f32, f32) {
    if pct >= 90 {
        TONE_CORAL
    } else if pct >= 80 {
        TONE_AMBER
    } else {
        INK_PRIMARY
    }
}

fn load_accent_color(pct: u32, normal: (f32, f32, f32, f32)) -> (f32, f32, f32, f32) {
    if pct >= 90 {
        TONE_CORAL
    } else if pct >= 80 {
        TONE_AMBER
    } else {
        normal
    }
}

fn drive_bar_color(used_pct: u32) -> (f32, f32, f32, f32) {
    load_accent_color(used_pct, ACCENT_PLATINUM)
}

fn battery_health_color(health_pct: u8) -> (f32, f32, f32, f32) {
    if health_pct < 50 {
        TONE_CORAL
    } else if health_pct < 65 {
        TONE_AMBER
    } else {
        ACCENT_PLATINUM
    }
}

fn format_battery_meta(battery: &BatteryHealth, uptime_text: &str) -> String {
    let cap = if !battery.capacity_is_relative
        && !battery.packs_partial
        && battery.full_charge_mwh > 0
        && battery.design_capacity_mwh > 0
    {
        Some(format!(
            "{:.1} / {:.1} Wh",
            battery.full_charge_mwh as f64 / 1000.0,
            battery.design_capacity_mwh as f64 / 1000.0
        ))
    } else {
        None
    };
    let cyc = battery.cycle_count.map(|c| format!("{c} cycles"));
    let up = (!uptime_text.is_empty()).then(|| uptime_text.to_string());
    let mut parts = Vec::with_capacity(3);
    if let Some(k) = cyc {
        parts.push(k);
    } else if let Some(c) = cap {
        parts.push(c);
    }
    if let Some(u) = up {
        parts.push(u);
    }
    parts.join(" · ")
}

fn ac_power_label_rects(card: D2D_RECT_F) -> (D2D_RECT_F, D2D_RECT_F) {
    let h = card.bottom - card.top;
    let ac_rect = rect_f(card.left + 32.0, card.top, 90.0, h);
    let uptime_left = ac_rect.right + 8.0;
    let uptime_w = (card.right - 12.0 - uptime_left).max(0.0);
    let uptime_rect = rect_f(uptime_left, card.top, uptime_w, h);
    (ac_rect, uptime_rect)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sys::storage::{CacheCategoryInfo, DriveUsage};

    fn rect_center(r: D2D_RECT_F) -> (f32, f32) {
        ((r.left + r.right) * 0.5, (r.top + r.bottom) * 0.5)
    }

    fn assert_inside_window(r: D2D_RECT_F, name: &str) {
        assert!(
            r.left >= 0.0 && r.top >= 0.0 && r.right <= STATS_W as f32 && r.bottom <= STATS_H as f32,
            "{name} out of bounds: {r:?}"
        );
        assert!(
            r.right > r.left && r.bottom > r.top,
            "{name} has non-positive area: {r:?}"
        );
    }

    fn rects_overlap(a: D2D_RECT_F, b: D2D_RECT_F) -> bool {
        a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top
    }

    fn sample_storage() -> StorageSnapshot {
        StorageSnapshot {
            drives: vec![
                DriveUsage {
                    letter: "C:".into(),
                    label: "Windows".into(),
                    total_bytes: 500 << 30,
                    free_bytes: 180 << 30,
                },
                DriveUsage {
                    letter: "D:".into(),
                    label: "Projects".into(),
                    total_bytes: 1000 << 30,
                    free_bytes: 150 << 30,
                },
                DriveUsage {
                    letter: "E:".into(),
                    label: "Media".into(),
                    total_bytes: 2000 << 30,
                    free_bytes: 100 << 30,
                },
            ],
            categories: CacheCategory::ALL
                .into_iter()
                .enumerate()
                .map(|(i, category)| CacheCategoryInfo {
                    category,
                    bytes: ((i as u64) + 1) * (64 << 20),
                    item_count: (i as u32 + 1) * 10,
                    selected: true,
                })
                .collect(),
            total_reclaimable: 15 * (64 << 20),
            scanning: false,
            cleaning: false,
            last_freed_bytes: None,
            version: 1,
        }
    }

    fn storage_hits_for_test(
        layout: &StorageLayout,
        storage: &StorageSnapshot,
    ) -> Vec<(D2D_RECT_F, StatsAction)> {
        let mut hits = vec![(layout.refresh_btn, StatsAction::RefreshDrivesIcon)];
        if !storage.scanning && !storage.cleaning {
            hits.push((layout.scan_btn, StatsAction::ScanStorageButton));
        }
        for (info, row) in storage.categories.iter().take(5).zip(&layout.category_rows) {
            hits.push((row.bounds, StatsAction::ToggleCacheCategory(info.category)));
        }
        let selected_bytes = storage_selected_bytes(storage);
        if can_clean_storage(storage, selected_bytes) {
            hits.push((layout.clean_btn, StatsAction::CleanSelectedCaches));
        }
        hits
    }

    #[test]
    fn header_switcher_hits_and_bounds_do_not_overlap() {
        let header = HeaderLayout::new(STATS_W as f32);
        for (r, name) in [
            (header.title, "header.title"),
            (header.switcher_track, "header.switcher_track"),
            (header.tab_monitor, "header.tab_monitor"),
            (header.tab_storage, "header.tab_storage"),
        ] {
            assert_inside_window(r, name);
            assert!(
                r.bottom <= HEADER_DIVIDER_Y,
                "{name} crosses header divider: {r:?}"
            );
        }
        assert!(!rects_overlap(header.title, header.switcher_track));
        assert!(!rects_overlap(header.tab_monitor, header.tab_storage));

        let hits = vec![
            (header.tab_monitor, StatsAction::SelectTab(StatsTab::Monitor)),
            (header.tab_storage, StatsAction::SelectTab(StatsTab::Storage)),
        ];
        let (mx, my) = rect_center(header.tab_monitor);
        assert_eq!(
            hit_test_rects(&hits, mx, my),
            Some(StatsAction::SelectTab(StatsTab::Monitor))
        );
        let (sx, sy) = rect_center(header.tab_storage);
        assert_eq!(
            hit_test_rects(&hits, sx, sy),
            Some(StatsAction::SelectTab(StatsTab::Storage))
        );
    }

    #[test]
    fn monitor_layout_stays_within_window_bounds() {
        let layout = MonitorLayout::new(STATS_W as f32, STATS_H as f32);
        for (r, name) in [
            (layout.cpu_card, "monitor.cpu_card"),
            (layout.mem_card, "monitor.mem_card"),
            (layout.gpu_card, "monitor.gpu_card"),
            (layout.power_card, "monitor.power_card"),
            (layout.proc_card, "monitor.proc_card"),
            (layout.proc_title, "monitor.proc_title"),
            (layout.proc_uptime, "monitor.proc_uptime"),
            (layout.task_manager_btn, "monitor.task_manager_btn"),
            (layout.resource_monitor_btn, "monitor.resource_monitor_btn"),
        ] {
            assert_inside_window(r, name);
            assert!(
                r.top >= HEADER_DIVIDER_Y,
                "{name} overlaps header: {r:?}"
            );
        }
        assert!(!rects_overlap(layout.cpu_card, layout.mem_card));
        assert!(!rects_overlap(layout.mem_card, layout.gpu_card));
        assert!(!rects_overlap(layout.cpu_card, layout.power_card));
        assert!(!rects_overlap(layout.power_card, layout.proc_card));
        assert!(!rects_overlap(layout.proc_title, layout.proc_uptime));
        assert!(!rects_overlap(layout.proc_card, layout.task_manager_btn));
        assert!(!rects_overlap(
            layout.task_manager_btn,
            layout.resource_monitor_btn
        ));
        assert!(layout.proc_rows_top + 5.0 * 35.0 <= layout.proc_card.bottom);
    }

    #[test]
    fn storage_layout_bounds_and_disjoint_rows() {
        let layout = StorageLayout::new(STATS_W as f32, STATS_H as f32, 3, 5);
        for (r, name) in [
            (layout.drives_card, "storage.drives_card"),
            (layout.drives_title, "storage.drives_title"),
            (layout.refresh_btn, "storage.refresh_btn"),
            (layout.drives_empty, "storage.drives_empty"),
            (layout.caches_card, "storage.caches_card"),
            (layout.caches_title, "storage.caches_title"),
            (layout.reclaim_badge, "storage.reclaim_badge"),
            (layout.caches_empty, "storage.caches_empty"),
            (layout.footer_summary, "storage.footer_summary"),
            (layout.scan_btn, "storage.scan_btn"),
            (layout.clean_btn, "storage.clean_btn"),
        ] {
            assert_inside_window(r, name);
            assert!(
                r.top >= HEADER_DIVIDER_Y,
                "{name} overlaps header: {r:?}"
            );
        }

        assert!(!rects_overlap(layout.drives_card, layout.caches_card));
        assert!(!rects_overlap(layout.caches_card, layout.footer_summary));
        assert!(!rects_overlap(layout.caches_card, layout.scan_btn));
        assert!(!rects_overlap(layout.caches_card, layout.clean_btn));
        assert!(!rects_overlap(layout.footer_summary, layout.scan_btn));
        assert!(!rects_overlap(layout.scan_btn, layout.clean_btn));
        assert!(!rects_overlap(layout.footer_summary, layout.clean_btn));
        assert!(!rects_overlap(layout.drives_title, layout.refresh_btn));
        assert!(!rects_overlap(layout.caches_title, layout.reclaim_badge));

        for (i, row) in layout.drive_rows.iter().enumerate() {
            for (r, suffix) in [
                (row.badge, "badge"),
                (row.label, "label"),
                (row.capacity, "capacity"),
                (row.bar_track, "bar_track"),
            ] {
                assert_inside_window(r, &format!("drive[{i}].{suffix}"));
                assert!(
                    r.left >= layout.drives_card.left
                        && r.right <= layout.drives_card.right
                        && r.top >= layout.drives_card.top
                        && r.bottom <= layout.drives_card.bottom,
                    "drive[{i}].{suffix} escapes drives_card: {r:?}"
                );
            }
            assert!(!rects_overlap(row.badge, row.label));
            assert!(!rects_overlap(row.label, row.capacity));
        }

        for (i, row) in layout.category_rows.iter().enumerate() {
            for (r, suffix) in [
                (row.bounds, "bounds"),
                (row.checkbox, "checkbox"),
                (row.label, "label"),
                (row.subtitle, "subtitle"),
                (row.size, "size"),
            ] {
                assert_inside_window(r, &format!("cat[{i}].{suffix}"));
                assert!(
                    r.left >= layout.caches_card.left
                        && r.right <= layout.caches_card.right
                        && r.top >= layout.caches_card.top
                        && r.bottom <= layout.caches_card.bottom,
                    "cat[{i}].{suffix} escapes caches_card: {r:?}"
                );
            }
            assert!(!rects_overlap(row.checkbox, row.label));
            assert!(!rects_overlap(row.label, row.size));
            assert!(!rects_overlap(row.subtitle, row.size));
            if i > 0 {
                assert!(!rects_overlap(
                    layout.category_rows[i - 1].bounds,
                    row.bounds
                ));
            }
        }
    }

    #[test]
    fn storage_hit_targets_toggle_categories_refresh_and_clean() {
        let mut storage = sample_storage();
        let layout = StorageLayout::new(
            STATS_W as f32,
            STATS_H as f32,
            storage.drives.len(),
            storage.categories.len(),
        );
        let hits = storage_hits_for_test(&layout, &storage);

        let (rx, ry) = rect_center(layout.refresh_btn);
        assert_eq!(
            hit_test_rects(&hits, rx, ry),
            Some(StatsAction::RefreshDrivesIcon)
        );

        for (cat, row) in CacheCategory::ALL.into_iter().zip(&layout.category_rows) {
            let (cx, cy) = rect_center(row.bounds);
            assert_eq!(
                hit_test_rects(&hits, cx, cy),
                Some(StatsAction::ToggleCacheCategory(cat))
            );
        }

        let (clx, cly) = rect_center(layout.clean_btn);
        assert_eq!(
            hit_test_rects(&hits, clx, cly),
            Some(StatsAction::CleanSelectedCaches)
        );

        storage.scanning = true;
        assert_eq!(
            hit_test_rects(&storage_hits_for_test(&layout, &storage), clx, cly),
            None
        );
        storage.scanning = false;
        storage.cleaning = true;
        assert_eq!(
            hit_test_rects(&storage_hits_for_test(&layout, &storage), clx, cly),
            None
        );
        storage.cleaning = false;
        for info in &mut storage.categories {
            info.selected = false;
        }
        assert_eq!(
            hit_test_rects(&storage_hits_for_test(&layout, &storage), clx, cly),
            None
        );

        let unscanned = StorageSnapshot::default();
        assert_eq!(format_storage_summary(&unscanned, 0), "Ready to scan");
        let (scx, scy) = rect_center(layout.scan_btn);
        let unscanned_hits = storage_hits_for_test(&layout, &unscanned);
        assert_eq!(
            hit_test_rects(&unscanned_hits, scx, scy),
            Some(StatsAction::ScanStorageButton)
        );
        // Dragging from Scan button to Drives Refresh icon must NOT fire!
        assert_eq!(
            resolve_release_action(Some(StatsAction::ScanStorageButton), &unscanned_hits, rx, ry),
            None
        );
        assert_eq!(
            hit_test_rects(&unscanned_hits, clx, cly),
            None
        );
    }

    #[test]
    fn desktop_ac_power_and_uptime_rects_have_clean_gap() {
        let layout = MonitorLayout::new(STATS_W as f32, STATS_H as f32);
        let (ac_rect, uptime_rect) = ac_power_label_rects(layout.power_card);
        assert!(
            ac_rect.right + 8.0 <= uptime_rect.left,
            "AC Power ({}..{}) and Uptime ({}..{}) must have >= 8px gap",
            ac_rect.left,
            ac_rect.right,
            uptime_rect.left,
            uptime_rect.right
        );
        assert!(uptime_rect.right <= layout.power_card.right - 12.0 + 0.01);
    }

    #[test]
    fn press_release_requires_matching_action_identity() {
        let layout = MonitorLayout::new(STATS_W as f32, STATS_H as f32);
        let hits = vec![
            (layout.task_manager_btn, StatsAction::OpenTaskManager),
            (
                layout.resource_monitor_btn,
                StatsAction::OpenResourceMonitor,
            ),
        ];
        let (tx, ty) = rect_center(layout.task_manager_btn);
        let (rx, ry) = rect_center(layout.resource_monitor_btn);

        assert_eq!(
            resolve_release_action(Some(StatsAction::OpenTaskManager), &hits, tx, ty),
            Some(StatsAction::OpenTaskManager)
        );
        assert_eq!(
            resolve_release_action(Some(StatsAction::OpenTaskManager), &hits, rx, ry),
            None
        );
        assert_eq!(resolve_release_action(None, &hits, tx, ty), None);
    }

    #[test]
    fn storage_summary_and_threshold_colors_reflect_state() {
        let mut storage = sample_storage();
        assert_eq!(
            format_storage_summary(&storage, storage_selected_bytes(&storage)),
            "960 MB selected"
        );

        for info in &mut storage.categories {
            info.selected = false;
        }
        storage.last_freed_bytes = Some(428 << 20);
        assert_eq!(format_storage_summary(&storage, 0), "Freed 428 MB");

        storage.cleaning = true;
        assert_eq!(format_storage_summary(&storage, 0), "Cleaning...");

        assert_eq!(drive_bar_color(79), ACCENT_PLATINUM);
        assert_eq!(drive_bar_color(80), TONE_AMBER);
        assert_eq!(drive_bar_color(90), TONE_CORAL);

        assert_eq!(load_headline_color(79), INK_PRIMARY);
        assert_eq!(load_headline_color(80), TONE_AMBER);
        assert_eq!(load_headline_color(90), TONE_CORAL);

        assert_eq!(battery_health_color(65), ACCENT_PLATINUM);
        assert_eq!(battery_health_color(64), TONE_AMBER);
        assert_eq!(battery_health_color(49), TONE_CORAL);
    }
}
