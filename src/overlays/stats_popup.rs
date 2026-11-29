use crate::config::AppConfig;
use crate::gfx::dcomp::{
    apply_dwm_acrylic, point_in_rect, rect_f, CompositionSurface, FontWeight, GfxContext, TextAlign,
};
use crate::sys::power::BatteryHealth;
use crate::sys::stats::{sample_top_processes, ProcessMemoryRow, SystemSnapshot};
use crate::sys::storage::{format_bytes, CacheCategory, StorageSnapshot};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;

pub const STATS_W: u32 = 368;
pub const STATS_H: u32 = 496;

const PLATINUM: (f32, f32, f32, f32) = (0.894, 0.894, 0.906, 0.98);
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
    RefreshStorage,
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
    hits: Vec<(D2D_RECT_F, StatsAction)>,
    fmt_hdr: IDWriteTextFormat,
    fmt_sub: IDWriteTextFormat,
    fmt_sub_left: IDWriteTextFormat,
    fmt_tiny_left: IDWriteTextFormat,
    fmt_lbl: IDWriteTextFormat,
    fmt_center: IDWriteTextFormat,
    fmt_tiny_center: IDWriteTextFormat,
    fmt_gauge: IDWriteTextFormat,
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
            hits: Vec::new(),
            fmt_hdr: gfx.create_text_format(13.5, FontWeight::SemiBold, TextAlign::Left, false)?,
            fmt_sub: gfx.create_text_format(11.0, FontWeight::Normal, TextAlign::Right, false)?,
            fmt_sub_left: gfx.create_text_format(
                10.5,
                FontWeight::Normal,
                TextAlign::Left,
                false,
            )?,
            fmt_tiny_left: gfx.create_text_format(
                10.0,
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
                FontWeight::Normal,
                TextAlign::Center,
                false,
            )?,
            fmt_gauge: gfx.create_text_format(
                14.5,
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
    }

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

        // Pure transparent Smoked Black Glass matching the Dock & Dynamic Island
        let alpha = if cfg.acrylic_backdrop {
            0.20
        } else {
            cfg.dock_opacity.clamp(0.42, 0.90)
        };
        self.surface
            .draw_smoked_glass(rect_f(0.0, 0.0, self.w, self.h), 16.0, alpha, false);

        let header = HeaderLayout::new(self.w);
        self.render_header(&header);

        match self.tab {
            StatsTab::Monitor => self.render_monitor(snap, battery),
            StatsTab::Storage => self.render_storage(storage),
        }

        self.surface.end_draw();
    }

    fn render_header(&mut self, header: &HeaderLayout) {
        self.draw_pulse_icon(16.0, 21.5, (0.44, 0.76, 1.0, 0.96));
        self.surface.draw_text(
            "System Monitor",
            &self.fmt_hdr,
            header.title,
            (0.97, 0.98, 1.0, 1.0),
        );

        self.surface
            .fill_rounded_rect(header.switcher_track, 12.0, (1.0, 1.0, 1.0, 0.06));
        self.surface
            .stroke_rounded_rect(header.switcher_track, 12.0, 0.8, (1.0, 1.0, 1.0, 0.10));

        for (tab, pill, label) in [
            (StatsTab::Monitor, header.tab_monitor, "Monitor"),
            (StatsTab::Storage, header.tab_storage, "Storage"),
        ] {
            let active = self.tab == tab;
            let hov = self.is_hovered(pill);
            if active {
                self.surface.fill_rounded_rect(pill, 10.0, PLATINUM);
            } else if hov {
                self.surface
                    .fill_rounded_rect(pill, 10.0, (1.0, 1.0, 1.0, 0.09));
            }
            let text_col = if active {
                OBSIDIAN_INK
            } else if hov {
                (0.92, 0.94, 0.98, 0.96)
            } else {
                (0.74, 0.78, 0.85, 0.90)
            };
            self.surface
                .draw_text(label, &self.fmt_center, pill, text_col);
            self.hits.push((pill, StatsAction::SelectTab(tab)));
        }

        self.surface
            .draw_line(14.0, 42.0, self.w - 14.0, 42.0, 1.0, (1.0, 1.0, 1.0, 0.09));
    }

    fn render_monitor(&mut self, snap: &SystemSnapshot, battery: &BatteryHealth) {
        let layout = MonitorLayout::new(self.w);

        // Row 1 (y: 52..154): 3 Sculptural Radial Arc Gauges side-by-side (zero nested boxes)
        let inner_w = self.w - 28.0;
        let col_w = inner_w / 3.0;
        let gauge_cy = 84.0;
        let cpu_col = metric_color(snap.cpu_pct, (0.44, 0.76, 1.0, 0.96));
        let ram_col = metric_color(snap.ram_pct, (0.96, 0.74, 0.30, 0.96));
        let gpu_col = metric_color(snap.gpu_pct, (0.38, 0.88, 0.62, 0.96));

        let ram_detail = if snap.ram_total_gb > 0.1 {
            Some(format!("{:.1}/{:.1} GB", snap.ram_used_gb, snap.ram_total_gb))
        } else {
            None
        };

        self.draw_radial_gauge(
            14.0 + col_w * 0.5,
            gauge_cy,
            "CPU",
            snap.cpu_pct,
            cpu_col,
            None,
            Some(&snap.cpu_history),
        );
        self.draw_radial_gauge(
            14.0 + col_w * 1.5,
            gauge_cy,
            "RAM",
            snap.ram_pct,
            ram_col,
            ram_detail.as_deref(),
            None,
        );
        self.draw_radial_gauge(
            14.0 + col_w * 2.5,
            gauge_cy,
            "GPU",
            snap.gpu_pct,
            gpu_col,
            None,
            Some(&snap.gpu_history),
        );

        // Row 2 (y: 162..236): Integrated Laptop Battery & Health Module
        self.draw_battery_module(162.0, battery);

        // Row 3 (y: 248..434): Top Memory Processes with quiet uptime readout & horizontal tint bars
        self.surface.draw_text(
            "Top Memory",
            &self.fmt_lbl,
            layout.top_mem_title,
            (0.92, 0.94, 0.98, 0.95),
        );
        if !snap.uptime_text.is_empty() {
            self.surface.draw_text(
                &snap.uptime_text,
                &self.fmt_sub,
                layout.uptime_label,
                (0.62, 0.66, 0.74, 0.80),
            );
        }
        self.surface.draw_text(
            "MB",
            &self.fmt_sub,
            layout.unit_label,
            (0.62, 0.66, 0.74, 0.86),
        );

        let list_bg = layout.proc_card;
        self.surface
            .fill_rounded_rect(list_bg, 13.0, (1.0, 1.0, 1.0, 0.05));
        self.surface
            .stroke_rounded_rect(list_bg, 13.0, 0.8, (1.0, 1.0, 1.0, 0.08));

        let max_mem = self
            .top_procs
            .iter()
            .take(5)
            .map(|p| p.mem_mb)
            .max()
            .unwrap_or(1)
            .max(1);
        let row_h = 30.0f32;
        let row_inner_w = inner_w - 16.0;
        for (i, proc) in self.top_procs.iter().take(5).enumerate() {
            let ry = list_bg.top + 7.0 + i as f32 * row_h;
            if i > 0 {
                self.surface.draw_line(
                    list_bg.left + 12.0,
                    ry - 1.5,
                    list_bg.right - 12.0,
                    ry - 1.5,
                    1.0,
                    (1.0, 1.0, 1.0, 0.055),
                );
            }

            // Whisper-soft proportional horizontal tint bar behind row
            let frac = (proc.mem_mb as f32 / max_mem as f32).clamp(0.05, 1.0);
            let bar_w = (row_inner_w * frac).max(12.0);
            self.surface.fill_rounded_rect(
                rect_f(list_bg.left + 8.0, ry + 2.0, bar_w, row_h - 6.0),
                6.0,
                (0.43, 0.69, 1.0, 0.09),
            );

            self.surface.draw_text(
                &proc.name,
                &self.fmt_proc,
                rect_f(list_bg.left + 14.0, ry, inner_w - 104.0, row_h - 2.0),
                (0.93, 0.95, 0.99, 0.96),
            );
            let mem_lbl = if proc.mem_mb >= 1024 {
                format!("{:.2} GB", proc.mem_mb as f32 / 1024.0)
            } else {
                format!("{} MB", proc.mem_mb)
            };
            self.surface.draw_text(
                &mem_lbl,
                &self.fmt_sub,
                rect_f(list_bg.right - 90.0, ry, 76.0, row_h - 2.0),
                (0.76, 0.80, 0.88, 0.95),
            );
        }

        // Footer (y: 446..480): two icon-equipped smoked-glass pill buttons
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
                11.0,
                if hov {
                    (1.0, 1.0, 1.0, 0.16)
                } else {
                    (1.0, 1.0, 1.0, 0.08)
                },
            );
            self.surface.stroke_rounded_rect(
                r,
                11.0,
                0.9,
                (1.0, 1.0, 1.0, if hov { 0.18 } else { 0.11 }),
            );

            let ic = (0.90, 0.93, 0.98, 0.95);
            let icy = r.top + 17.0;
            if idx == 0 {
                self.draw_pulse_icon(r.left + 16.0, icy, ic);
            } else {
                // Crisp speedometer / gauge arc + needle
                let gcx = r.left + 21.0;
                self.surface
                    .draw_arc(gcx, icy + 1.5, 5.8, 165.0, 210.0, 1.4, ic);
                self.surface
                    .draw_line(gcx, icy + 1.5, gcx + 3.2, icy - 2.4, 1.4, ic);
                self.surface.fill_ellipse(gcx, icy + 1.5, 1.3, 1.3, ic);
            }
            self.surface.draw_text(
                label,
                &self.fmt_btn,
                rect_f(r.left + 22.0, r.top, btn_w - 26.0, 34.0),
                (0.96, 0.97, 1.0, 0.98),
            );
            self.hits.push((r, act));
        }
    }

    fn render_storage(&mut self, storage: &StorageSnapshot) {
        let drive_count = storage.drives.len().min(3);
        let cat_count = storage.categories.len().min(5);
        let layout = StorageLayout::new(self.w, drive_count, cat_count);

        // Card 1 (y: 52..166): Drives Card
        self.surface
            .fill_rounded_rect(layout.drives_card, 13.0, (1.0, 1.0, 1.0, 0.05));
        self.surface
            .stroke_rounded_rect(layout.drives_card, 13.0, 0.8, (1.0, 1.0, 1.0, 0.08));

        self.surface.draw_text(
            "Drives",
            &self.fmt_lbl,
            layout.drives_title,
            (0.92, 0.94, 0.98, 0.95),
        );

        let refresh_hov = self.is_hovered(layout.refresh_btn);
        self.surface.fill_rounded_rect(
            layout.refresh_btn,
            7.0,
            if refresh_hov {
                (1.0, 1.0, 1.0, 0.14)
            } else {
                (1.0, 1.0, 1.0, 0.06)
            },
        );
        self.surface.stroke_rounded_rect(
            layout.refresh_btn,
            7.0,
            0.8,
            (1.0, 1.0, 1.0, if refresh_hov { 0.18 } else { 0.09 }),
        );
        let refresh_col = if storage.scanning || refresh_hov {
            (0.95, 0.96, 0.99, 0.98)
        } else {
            (0.76, 0.80, 0.88, 0.90)
        };
        self.draw_refresh_icon(
            (layout.refresh_btn.left + layout.refresh_btn.right) * 0.5,
            (layout.refresh_btn.top + layout.refresh_btn.bottom) * 0.5,
            refresh_col,
        );
        self.hits
            .push((layout.refresh_btn, StatsAction::RefreshStorage));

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
                (0.76, 0.80, 0.88, 0.90),
            );
        } else {
            for (drive, row) in storage.drives.iter().take(3).zip(&layout.drive_rows) {
                let root = if drive.letter.ends_with('\\') {
                    drive.letter.clone()
                } else {
                    format!("{}\\", drive.letter)
                };
                let title = if drive.label.is_empty() {
                    root
                } else {
                    format!("{root} · {}", drive.label)
                };
                self.surface.draw_text(
                    &title,
                    &self.fmt_sub_left,
                    row.label,
                    (0.94, 0.95, 0.99, 0.96),
                );

                let pct = drive.used_pct().min(100);
                let capacity = format!("{pct}%  ·  {} free", format_bytes(drive.free_bytes));
                self.surface.draw_text(
                    &capacity,
                    &self.fmt_sub,
                    row.capacity,
                    (0.68, 0.72, 0.80, 0.90),
                );

                self.surface
                    .fill_rounded_rect(row.bar_track, 2.25, (1.0, 1.0, 1.0, 0.10));
                if pct > 0 {
                    let track_w = row.bar_track.right - row.bar_track.left;
                    let fill_w = (track_w * (pct as f32 / 100.0)).max(4.0);
                    let bar_fill = rect_f(
                        row.bar_track.left,
                        row.bar_track.top,
                        fill_w,
                        row.bar_track.bottom - row.bar_track.top,
                    );
                    self.surface
                        .fill_rounded_rect(bar_fill, 2.25, drive_bar_color(pct));
                }
            }
        }

        // Card 2 (y: 176..436): Safe Caches Card
        self.surface
            .fill_rounded_rect(layout.caches_card, 13.0, (1.0, 1.0, 1.0, 0.05));
        self.surface
            .stroke_rounded_rect(layout.caches_card, 13.0, 0.8, (1.0, 1.0, 1.0, 0.08));

        self.surface.draw_text(
            "Safe Caches",
            &self.fmt_lbl,
            layout.caches_title,
            (0.92, 0.94, 0.98, 0.95),
        );

        let badge_text = if storage.scanning {
            "Scanning...".to_string()
        } else if storage.categories.is_empty() {
            "Not scanned".to_string()
        } else {
            format_bytes(storage.total_reclaimable)
        };
        self.surface
            .fill_rounded_rect(layout.reclaim_badge, 10.0, (1.0, 1.0, 1.0, 0.06));
        self.surface.draw_text(
            &badge_text,
            &self.fmt_tiny_center,
            layout.reclaim_badge,
            (0.84, 0.87, 0.93, 0.92),
        );
        self.surface.draw_line(
            layout.caches_card.left + 10.0,
            211.0,
            layout.caches_card.right - 10.0,
            211.0,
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
                (0.76, 0.80, 0.88, 0.90),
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

                let label_alpha = if info.selected { 0.97 } else { 0.72 };
                let sub_alpha = if info.selected { 0.86 } else { 0.56 };
                self.surface.draw_text(
                    info.category.label(),
                    &self.fmt_lbl,
                    row.label,
                    (0.95, 0.96, 0.99, label_alpha),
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
                    (0.62, 0.66, 0.74, sub_alpha),
                );

                let size_col = if info.bytes == 0 {
                    (0.74, 0.78, 0.85, 0.84)
                } else if info.selected {
                    (0.95, 0.96, 1.0, 0.98)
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

        // Footer (y: 449..477): summary + compact Scan (with icon) + compact Clean (with icon)
        let selected_bytes = storage_selected_bytes(storage);
        let summary_text = format_storage_summary(storage, selected_bytes);
        let summary_col = if storage.last_freed_bytes.is_some() && !storage.cleaning {
            (0.94, 0.95, 0.98, 0.98)
        } else {
            (0.84, 0.87, 0.93, 0.94)
        };
        self.surface.draw_text(
            &summary_text,
            &self.fmt_sub_left,
            layout.footer_summary,
            summary_col,
        );

        let needs_initial_scan = storage.categories.is_empty() && !storage.scanning && !storage.cleaning;
        let scan_enabled = !storage.scanning && !storage.cleaning;
        let scan_hov = scan_enabled && self.is_hovered(layout.scan_btn);
        let scan_fill = if needs_initial_scan {
            if scan_hov {
                (0.93, 0.93, 0.95, 1.0)
            } else {
                (0.894, 0.894, 0.906, 0.94)
            }
        } else if scan_hov {
            (1.0, 1.0, 1.0, 0.16)
        } else {
            (1.0, 1.0, 1.0, 0.08)
        };
        let scan_stroke = if needs_initial_scan {
            (1.0, 1.0, 1.0, 0.24)
        } else {
            (1.0, 1.0, 1.0, if scan_hov { 0.18 } else { 0.12 })
        };
        let scan_ink = if needs_initial_scan {
            OBSIDIAN_INK
        } else if scan_enabled {
            (0.95, 0.96, 0.99, 0.96)
        } else {
            (0.62, 0.66, 0.74, 0.48)
        };
        self.surface.fill_rounded_rect(layout.scan_btn, 9.0, scan_fill);
        self.surface
            .stroke_rounded_rect(layout.scan_btn, 9.0, 0.85, scan_stroke);
        self.draw_scan_icon(
            layout.scan_btn.left + 15.5,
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
            self.hits.push((layout.scan_btn, StatsAction::RefreshStorage));
        }

        let clean_enabled = can_clean_storage(storage, selected_bytes);
        let clean_hov = clean_enabled && self.is_hovered(layout.clean_btn);
        let (clean_fill, clean_stroke, clean_ink) = if clean_enabled {
            (
                if clean_hov {
                    (0.93, 0.93, 0.95, 1.0)
                } else {
                    (0.894, 0.894, 0.906, 0.94)
                },
                (1.0, 1.0, 1.0, 0.24),
                OBSIDIAN_INK,
            )
        } else {
            (
                (1.0, 1.0, 1.0, 0.06),
                (1.0, 1.0, 1.0, 0.09),
                (0.62, 0.66, 0.74, 0.48),
            )
        };
        self.surface.fill_rounded_rect(layout.clean_btn, 9.0, clean_fill);
        self.surface
            .stroke_rounded_rect(layout.clean_btn, 9.0, 0.85, clean_stroke);
        self.draw_clean_icon(
            layout.clean_btn.left + 15.5,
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
            self.surface.fill_rounded_rect(rect, 4.5, PLATINUM);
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
                (1.0, 1.0, 1.0, if hovered { 0.08 } else { 0.03 }),
            );
            self.surface.stroke_rounded_rect(
                rect,
                4.5,
                1.2,
                (0.76, 0.80, 0.88, if hovered { 0.70 } else { 0.45 }),
            );
        }
    }

    fn draw_refresh_icon(&self, cx: f32, cy: f32, rgba: (f32, f32, f32, f32)) {
        let r = 5.0f32;
        self.surface.draw_arc(cx, cy, r, 25.0, 285.0, 1.45, rgba);

        // Clockwise arrowhead at end angle 310° (-50°)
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
        // Minimalist search/scan lens + handle
        self.surface
            .stroke_ellipse(cx - 1.0, cy - 1.0, 3.6, 3.6, 1.35, rgba);
        self.surface
            .draw_line(cx + 1.6, cy + 1.6, cx + 4.4, cy + 4.4, 1.5, rgba);
    }

    fn draw_clean_icon(&self, cx: f32, cy: f32, rgba: (f32, f32, f32, f32)) {
        // Minimalist trash/bin silhouette matching Island Shelf clear glyph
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

    #[allow(clippy::too_many_arguments)]
    fn draw_radial_gauge(
        &self,
        cx: f32,
        cy: f32,
        label: &str,
        pct: u32,
        color: (f32, f32, f32, f32),
        sub_text: Option<&str>,
        history: Option<&[u32]>,
    ) {
        let radius = 27.0f32;
        let stroke = 4.6f32;
        self.surface
            .stroke_ellipse(cx, cy, radius, radius, stroke, (1.0, 1.0, 1.0, 0.08));
        let sweep = (pct.min(100) as f32 / 100.0) * 360.0;
        if sweep > 1.0 {
            self.surface
                .draw_arc(cx, cy, radius, -90.0, sweep, stroke, color);
        }

        // Bold percentage centered inside the ring
        self.surface.draw_text(
            &format!("{pct}%"),
            &self.fmt_gauge,
            rect_f(cx - 26.0, cy - 11.0, 52.0, 22.0),
            (0.98, 0.99, 1.0, 0.98),
        );

        // Metric label right below
        self.surface.draw_text(
            label,
            &self.fmt_center,
            rect_f(cx - 34.0, cy + 31.0, 68.0, 16.0),
            (0.76, 0.80, 0.88, 0.94),
        );

        // Sub-metric (RAM GB) or micro-sparkline (CPU / GPU)
        if let Some(sub) = sub_text {
            self.surface.draw_text(
                sub,
                &self.fmt_tiny_center,
                rect_f(cx - 48.0, cy + 48.0, 96.0, 15.0),
                (0.62, 0.66, 0.75, 0.88),
            );
        } else if let Some(hist) = history {
            let sw = 56.0f32;
            let sh = 14.0f32;
            let sx = cx - sw * 0.5;
            let sy = cy + 49.0;
            let line_col = (color.0, color.1, color.2, 0.72);
            if hist.len() >= 2 {
                let step = sw / (hist.len() - 1) as f32;
                for i in 1..hist.len() {
                    let x0 = sx + (i - 1) as f32 * step;
                    let x1 = sx + i as f32 * step;
                    let y0 = sy + sh - (hist[i - 1].min(100) as f32 / 100.0) * (sh - 2.0) - 1.0;
                    let y1 = sy + sh - (hist[i].min(100) as f32 / 100.0) * (sh - 2.0) - 1.0;
                    self.surface.draw_line(x0, y0, x1, y1, 1.35, line_col);
                }
            } else {
                self.surface.draw_line(
                    sx,
                    sy + sh - 2.0,
                    sx + sw,
                    sy + sh - 2.0,
                    1.2,
                    (1.0, 1.0, 1.0, 0.14),
                );
            }
        }
    }

    fn draw_battery_module(&self, y: f32, battery: &BatteryHealth) {
        let card = rect_f(14.0, y, self.w - 28.0, 74.0);
        self.surface
            .fill_rounded_rect(card, 13.0, (1.0, 1.0, 1.0, 0.05));
        self.surface
            .stroke_rounded_rect(card, 13.0, 0.8, (1.0, 1.0, 1.0, 0.08));

        if !battery.has_battery {
            self.surface.draw_text(
                "AC Power · Desktop",
                &self.fmt_center,
                card,
                (0.76, 0.80, 0.88, 0.90),
            );
            return;
        }

        let charge_col = if battery.charging || battery.ac_online {
            (0.32, 0.86, 0.58, 0.96)
        } else if battery.percent <= 15 {
            (0.96, 0.40, 0.38, 0.96)
        } else if battery.percent <= 30 {
            (0.96, 0.76, 0.30, 0.96)
        } else {
            (0.38, 0.88, 0.62, 0.96)
        };

        // Top row: crisp vector battery + lightning bolt + charge % + status on left; Health badge on right
        let bx = card.left + 12.0;
        let by = card.top + 14.0;
        self.surface
            .stroke_rounded_rect(rect_f(bx, by, 18.0, 10.5), 2.5, 1.3, charge_col);
        self.surface
            .fill_rounded_rect(rect_f(bx + 18.8, by + 3.0, 2.0, 4.5), 0.9, charge_col);
        let inner_fill = ((battery.percent.min(100) as f32 / 100.0) * 13.5).max(1.5);
        self.surface
            .fill_rounded_rect(rect_f(bx + 2.2, by + 2.2, inner_fill, 6.1), 1.2, charge_col);
        if battery.charging || battery.ac_online {
            let bolt = (0.98, 0.99, 1.0, 0.98);
            self.surface
                .draw_line(bx + 10.0, by - 1.5, bx + 7.5, by + 5.2, 1.4, bolt);
            self.surface
                .draw_line(bx + 7.5, by + 5.2, bx + 11.2, by + 5.2, 1.4, bolt);
            self.surface
                .draw_line(bx + 11.2, by + 5.2, bx + 8.8, by + 11.8, 1.4, bolt);
        }

        self.surface.draw_text(
            &format!("{}%", battery.percent),
            &self.fmt_lbl,
            rect_f(bx + 26.0, card.top + 10.0, 42.0, 19.0),
            (0.97, 0.98, 1.0, 0.98),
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
            rect_f(bx + 68.0, card.top + 10.5, 118.0, 18.0),
            (0.68, 0.72, 0.80, 0.92),
        );

        if let Some(hp) = battery.health_pct {
            let h_col = if hp >= 80 {
                (0.32, 0.86, 0.58, 0.96)
            } else if hp >= 55 {
                (0.96, 0.76, 0.30, 0.96)
            } else {
                (0.96, 0.44, 0.42, 0.96)
            };
            let (dot_x, lbl_x, lbl_w, text) = if battery.packs_partial {
                (
                    card.right - 122.0,
                    card.right - 116.0,
                    104.0,
                    format!("Pack 1 Health {hp}%"),
                )
            } else {
                (
                    card.right - 90.0,
                    card.right - 84.0,
                    72.0,
                    format!("Health {hp}%"),
                )
            };
            self.surface
                .fill_ellipse(dot_x, card.top + 19.5, 3.0, 3.0, h_col);
            self.surface.draw_text(
                &text,
                &self.fmt_sub,
                rect_f(lbl_x, card.top + 10.5, lbl_w, 18.0),
                h_col,
            );
        }

        // Middle: thin horizontal charge bar
        let bar_x = card.left + 12.0;
        let bar_w = card.right - card.left - 24.0;
        let bar_y = card.top + 37.0;
        self.surface
            .fill_rounded_rect(rect_f(bar_x, bar_y, bar_w, 5.0), 2.5, (1.0, 1.0, 1.0, 0.10));
        let fill_w = (bar_w * (battery.percent.min(100) as f32 / 100.0)).max(3.0);
        self.surface
            .fill_rounded_rect(rect_f(bar_x, bar_y, fill_w, 5.0), 2.5, charge_col);

        // Bottom metadata line: capacity Wh + cycle count
        let meta = format_battery_meta(battery);
        if !meta.is_empty() {
            self.surface.draw_text(
                &meta,
                &self.fmt_sub_left,
                rect_f(bar_x, card.top + 49.0, bar_w, 17.0),
                (0.64, 0.68, 0.76, 0.88),
            );
        }
    }

    fn draw_pulse_icon(&self, x: f32, cy: f32, rgba: (f32, f32, f32, f32)) {
        self.surface.draw_line(x, cy, x + 3.2, cy, 1.45, rgba);
        self.surface
            .draw_line(x + 3.2, cy, x + 5.2, cy - 5.2, 1.45, rgba);
        self.surface
            .draw_line(x + 5.2, cy - 5.2, x + 8.0, cy + 5.0, 1.45, rgba);
        self.surface
            .draw_line(x + 8.0, cy + 5.0, x + 10.2, cy - 1.5, 1.45, rgba);
        self.surface
            .draw_line(x + 10.2, cy - 1.5, x + 13.0, cy, 1.45, rgba);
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
            title: rect_f(36.0, 11.0, track_x - 44.0, 22.0),
            switcher_track: rect_f(track_x, 9.0, track_w, 24.0),
            tab_monitor: rect_f(track_x + 2.0, 11.0, 64.0, 20.0),
            tab_storage: rect_f(track_x + 68.0, 11.0, 64.0, 20.0),
        }
    }
}

struct MonitorLayout {
    top_mem_title: D2D_RECT_F,
    uptime_label: D2D_RECT_F,
    unit_label: D2D_RECT_F,
    proc_card: D2D_RECT_F,
    task_manager_btn: D2D_RECT_F,
    resource_monitor_btn: D2D_RECT_F,
}

impl MonitorLayout {
    fn new(w: f32) -> Self {
        let inner_w = w - 28.0;
        let btn_w = (w - 38.0) * 0.5;
        Self {
            top_mem_title: rect_f(16.0, 248.0, 96.0, 18.0),
            uptime_label: rect_f(116.0, 248.0, w - 170.0, 18.0),
            unit_label: rect_f(w - 50.0, 248.0, 34.0, 18.0),
            proc_card: rect_f(14.0, 270.0, inner_w, 164.0),
            task_manager_btn: rect_f(14.0, 446.0, btn_w, 34.0),
            resource_monitor_btn: rect_f(14.0 + btn_w + 10.0, 446.0, btn_w, 34.0),
        }
    }
}

struct DriveRowLayout {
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
    caches_empty: D2D_RECT_F,
    category_rows: Vec<CategoryRowLayout>,
    footer_summary: D2D_RECT_F,
    scan_btn: D2D_RECT_F,
    clean_btn: D2D_RECT_F,
}

impl StorageLayout {
    fn new(w: f32, drive_count: usize, category_count: usize) -> Self {
        let inner_w = w - 28.0;
        let drives_card = rect_f(14.0, 52.0, inner_w, 114.0);
        let refresh_btn = rect_f(drives_card.right - 32.0, 56.0, 22.0, 22.0);
        let row_inner_w = inner_w - 24.0;

        let mut drive_rows = Vec::with_capacity(drive_count.min(3));
        for i in 0..drive_count.min(3) {
            let ry = 82.0 + i as f32 * 27.0;
            drive_rows.push(DriveRowLayout {
                label: rect_f(26.0, ry, 130.0, 15.0),
                capacity: rect_f(158.0, ry, row_inner_w - 132.0, 15.0),
                bar_track: rect_f(26.0, ry + 17.5, row_inner_w, 4.5),
            });
        }

        let caches_card = rect_f(14.0, 176.0, inner_w, 260.0);
        let reclaim_badge = rect_f(caches_card.right - 98.0, 183.0, 86.0, 20.0);

        let mut category_rows = Vec::with_capacity(category_count.min(5));
        for i in 0..category_count.min(5) {
            let ry = 216.0 + i as f32 * 42.0;
            let bounds = rect_f(20.0, ry, inner_w - 12.0, 40.0);
            category_rows.push(CategoryRowLayout {
                bounds,
                checkbox: rect_f(28.0, ry + 12.0, 16.0, 16.0),
                label: rect_f(52.0, ry + 4.0, inner_w - 132.0, 16.0),
                subtitle: rect_f(52.0, ry + 21.0, inner_w - 132.0, 15.0),
                size: rect_f(bounds.right - 84.0, ry + 11.0, 76.0, 18.0),
            });
        }

        let clean_btn = rect_f(w - 14.0 - 78.0, 449.0, 78.0, 28.0);
        let scan_btn = rect_f(clean_btn.left - 8.0 - 74.0, 449.0, 74.0, 28.0);
        Self {
            drives_card,
            drives_title: rect_f(26.0, 58.0, 120.0, 18.0),
            refresh_btn,
            drives_empty: rect_f(26.0, 82.0, row_inner_w, 74.0),
            drive_rows,
            caches_card,
            caches_title: rect_f(26.0, 184.0, 150.0, 18.0),
            reclaim_badge,
            caches_empty: rect_f(26.0, 216.0, row_inner_w, 208.0),
            category_rows,
            footer_summary: rect_f(18.0, 449.0, scan_btn.left - 24.0, 28.0),
            scan_btn,
            clean_btn,
        }
    }
}

fn hit_test_rects(hits: &[(D2D_RECT_F, StatsAction)], x: f32, y: f32) -> Option<StatsAction> {
    for (r, act) in hits {
        if point_in_rect(x, y, *r) {
            return Some(*act);
        }
    }
    None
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
                "Freed {} · Selected {}",
                format_bytes(freed),
                format_bytes(selected_bytes)
            )
        }
    } else {
        format!("Selected {}", format_bytes(selected_bytes))
    }
}

fn drive_bar_color(used_pct: u32) -> (f32, f32, f32, f32) {
    if used_pct >= 92 {
        (0.96, 0.40, 0.38, 0.96)
    } else if used_pct >= 80 {
        (0.96, 0.76, 0.30, 0.96)
    } else {
        (0.894, 0.894, 0.906, 0.94)
    }
}

fn format_battery_meta(battery: &BatteryHealth) -> String {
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
    match (cap, cyc) {
        (Some(c), Some(k)) => format!("{c}  ·  {k}"),
        (Some(c), None) => c,
        (None, Some(k)) => k,
        (None, None) => String::new(),
    }
}

fn metric_color(pct: u32, normal: (f32, f32, f32, f32)) -> (f32, f32, f32, f32) {
    if pct >= 88 {
        (0.96, 0.40, 0.38, 1.0)
    } else if pct >= 75 {
        (0.96, 0.76, 0.30, 1.0)
    } else {
        normal
    }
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

    fn storage_hits_for_test(layout: &StorageLayout, storage: &StorageSnapshot) -> Vec<(D2D_RECT_F, StatsAction)> {
        let mut hits = vec![(layout.refresh_btn, StatsAction::RefreshStorage)];
        if !storage.scanning && !storage.cleaning {
            hits.push((layout.scan_btn, StatsAction::RefreshStorage));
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
            assert!(r.bottom <= 42.0, "{name} crosses header divider: {r:?}");
        }
        assert!(!rects_overlap(header.title, header.switcher_track));
        assert!(!rects_overlap(header.tab_monitor, header.tab_storage));

        let hits = vec![
            (header.tab_monitor, StatsAction::SelectTab(StatsTab::Monitor)),
            (header.tab_storage, StatsAction::SelectTab(StatsTab::Storage)),
        ];
        let (mx, my) = rect_center(header.tab_monitor);
        assert_eq!(hit_test_rects(&hits, mx, my), Some(StatsAction::SelectTab(StatsTab::Monitor)));
        let (sx, sy) = rect_center(header.tab_storage);
        assert_eq!(hit_test_rects(&hits, sx, sy), Some(StatsAction::SelectTab(StatsTab::Storage)));
    }

    #[test]
    fn monitor_layout_stays_within_window_bounds() {
        let layout = MonitorLayout::new(STATS_W as f32);
        for (r, name) in [
            (layout.top_mem_title, "monitor.top_mem_title"),
            (layout.uptime_label, "monitor.uptime_label"),
            (layout.unit_label, "monitor.unit_label"),
            (layout.proc_card, "monitor.proc_card"),
            (layout.task_manager_btn, "monitor.task_manager_btn"),
            (layout.resource_monitor_btn, "monitor.resource_monitor_btn"),
        ] {
            assert_inside_window(r, name);
            assert!(r.top >= 42.0, "{name} overlaps header: {r:?}");
        }
        assert!(!rects_overlap(layout.top_mem_title, layout.uptime_label));
        assert!(!rects_overlap(layout.uptime_label, layout.unit_label));
        assert!(!rects_overlap(layout.proc_card, layout.task_manager_btn));
        assert!(!rects_overlap(layout.task_manager_btn, layout.resource_monitor_btn));
    }

    #[test]
    fn storage_layout_bounds_and_disjoint_rows() {
        let layout = StorageLayout::new(STATS_W as f32, 3, 5);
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
            assert!(r.top >= 42.0, "{name} overlaps header: {r:?}");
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
                (row.label, "label"),
                (row.capacity, "capacity"),
                (row.bar_track, "bar_track"),
            ] {
                assert_inside_window(r, &format!("drive[{i}].{suffix}"));
                assert!(
                    r.left >= layout.drives_card.left && r.right <= layout.drives_card.right
                        && r.top >= layout.drives_card.top && r.bottom <= layout.drives_card.bottom,
                    "drive[{i}].{suffix} escapes drives_card: {r:?}"
                );
            }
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
                    r.left >= layout.caches_card.left && r.right <= layout.caches_card.right
                        && r.top >= layout.caches_card.top && r.bottom <= layout.caches_card.bottom,
                    "cat[{i}].{suffix} escapes caches_card: {r:?}"
                );
            }
            assert!(!rects_overlap(row.checkbox, row.label));
            assert!(!rects_overlap(row.label, row.size));
            assert!(!rects_overlap(row.subtitle, row.size));
            if i > 0 {
                assert!(!rects_overlap(layout.category_rows[i - 1].bounds, row.bounds));
            }
        }
    }

    #[test]
    fn storage_hit_targets_toggle_categories_refresh_and_clean() {
        let mut storage = sample_storage();
        let layout = StorageLayout::new(STATS_W as f32, storage.drives.len(), storage.categories.len());
        let hits = storage_hits_for_test(&layout, &storage);

        let (rx, ry) = rect_center(layout.refresh_btn);
        assert_eq!(hit_test_rects(&hits, rx, ry), Some(StatsAction::RefreshStorage));

        for (cat, row) in CacheCategory::ALL.into_iter().zip(&layout.category_rows) {
            let (cx, cy) = rect_center(row.bounds);
            assert_eq!(hit_test_rects(&hits, cx, cy), Some(StatsAction::ToggleCacheCategory(cat)));
        }

        let (clx, cly) = rect_center(layout.clean_btn);
        assert_eq!(hit_test_rects(&hits, clx, cly), Some(StatsAction::CleanSelectedCaches));

        // Disabled states must suppress CleanSelectedCaches hit target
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
        assert_eq!(
            hit_test_rects(&storage_hits_for_test(&layout, &unscanned), scx, scy),
            Some(StatsAction::RefreshStorage)
        );
        assert_eq!(
            hit_test_rects(&storage_hits_for_test(&layout, &unscanned), clx, cly),
            None
        );
    }

    #[test]
    fn storage_summary_and_bar_colors_reflect_state() {
        let mut storage = sample_storage();
        assert_eq!(
            format_storage_summary(&storage, storage_selected_bytes(&storage)),
            "Selected 960 MB"
        );

        for info in &mut storage.categories {
            info.selected = false;
        }
        storage.last_freed_bytes = Some(428 << 20);
        assert_eq!(format_storage_summary(&storage, 0), "Freed 428 MB");

        storage.cleaning = true;
        assert_eq!(format_storage_summary(&storage, 0), "Cleaning...");

        assert_eq!(drive_bar_color(79), (0.894, 0.894, 0.906, 0.94));
        assert_eq!(drive_bar_color(80), (0.96, 0.76, 0.30, 0.96));
        assert_eq!(drive_bar_color(92), (0.96, 0.40, 0.38, 0.96));
    }
}
