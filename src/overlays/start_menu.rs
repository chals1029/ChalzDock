use crate::config::AppConfig;
use crate::gfx::dcomp::{
    apply_dwm_acrylic, point_in_rect, rect_f, CompositionSurface, FontWeight, GfxContext, TextAlign,
};
use crate::overlays::catalog::{AppCatalog, AppEntry};
use std::collections::HashMap;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;

pub const START_W: u32 = 560;
pub const START_H: u32 = 510;

#[derive(Debug, Clone)]
pub enum StartMenuAction {
    Launch(String, String),
    LockPc,
    SleepPc,
    RestartPc,
    ShutDownPc,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StartTab {
    Pinned,
    AllApps,
}

struct HitItem {
    rect: D2D_RECT_F,
    action: StartMenuAction,
}

pub struct StartMenuView {
    pub visible: bool,
    pub surface: CompositionSurface,
    pub w: f32,
    pub h: f32,
    tab: StartTab,
    query: String,
    scroll_row: usize,
    mouse_pos: Option<(f32, f32)>,
    hits: Vec<HitItem>,
    tab_hits: Vec<(D2D_RECT_F, StartTab)>,
    gpu_icons: HashMap<String, ID2D1Bitmap1>,
    username: String,
    fmt_search: IDWriteTextFormat,
    fmt_tab: IDWriteTextFormat,
    fmt_app: IDWriteTextFormat,
    fmt_user: IDWriteTextFormat,
    fmt_btn: IDWriteTextFormat,
}

impl StartMenuView {
    pub fn new(gfx: &GfxContext, hwnd: HWND, dpi_scale: f32, acrylic: bool) -> windows::core::Result<Self> {
        let pw = (START_W as f32 * dpi_scale).round() as u32;
        let ph = (START_H as f32 * dpi_scale).round() as u32;
        let surface = CompositionSurface::new(gfx, hwnd, pw, ph, dpi_scale)?;
        if acrylic {
            apply_dwm_acrylic(hwnd, true);
        }
        let username = std::env::var("USERNAME").unwrap_or_else(|_| "User".to_string());

        Ok(Self {
            visible: false,
            surface,
            w: START_W as f32,
            h: START_H as f32,
            tab: StartTab::Pinned,
            query: String::new(),
            scroll_row: 0,
            mouse_pos: None,
            hits: Vec::new(),
            tab_hits: Vec::new(),
            gpu_icons: HashMap::new(),
            username,
            fmt_search: gfx.create_text_format(13.5, FontWeight::Normal, TextAlign::Left, false)?,
            fmt_tab: gfx.create_text_format(12.0, FontWeight::SemiBold, TextAlign::Center, false)?,
            fmt_app: gfx.create_text_format(11.0, FontWeight::Normal, TextAlign::Center, false)?,
            fmt_user: gfx.create_text_format(12.5, FontWeight::SemiBold, TextAlign::Left, false)?,
            fmt_btn: gfx.create_text_format(11.0, FontWeight::SemiBold, TextAlign::Center, false)?,
        })
    }

    pub fn reset_open(&mut self) {
        self.query.clear();
        self.scroll_row = 0;
        self.tab = StartTab::Pinned;
        self.visible = true;
    }

    pub fn set_mouse(&mut self, pos: Option<(f32, f32)>) {
        self.mouse_pos = pos;
    }

    pub fn on_char(&mut self, ch: char) {
        if ch == '\x08' {
            self.query.pop();
            self.scroll_row = 0;
        } else if !ch.is_control() && self.query.len() < 48 {
            self.query.push(ch);
            self.scroll_row = 0;
        }
    }

    pub fn on_wheel(&mut self, delta: i32) {
        if delta < 0 {
            self.scroll_row = self.scroll_row.saturating_add(1);
        } else {
            self.scroll_row = self.scroll_row.saturating_sub(1);
        }
    }

    pub fn on_enter(&self, catalog: &AppCatalog) -> Option<StartMenuAction> {
        let items = self.filtered_items(catalog);
        items
            .first()
            .map(|e| StartMenuAction::Launch(e.target.clone(), e.name.clone()))
    }

    pub fn on_click(&mut self, x: f32, y: f32) -> Option<StartMenuAction> {
        for (r, t) in &self.tab_hits {
            if point_in_rect(x, y, *r) {
                self.tab = *t;
                self.scroll_row = 0;
                return None;
            }
        }
        for h in &self.hits {
            if point_in_rect(x, y, h.rect) {
                return Some(h.action.clone());
            }
        }
        None
    }

    fn filtered_items(&self, catalog: &AppCatalog) -> Vec<AppEntry> {
        if !self.query.trim().is_empty() {
            catalog.search(&self.query, 20)
        } else if self.tab == StartTab::Pinned {
            catalog.pinned_entries()
        } else {
            catalog.snapshot()
        }
    }

    pub fn render(&mut self, gfx: &GfxContext, cfg: &AppConfig, catalog: &mut AppCatalog) {
        let items = self.filtered_items(catalog);
        let cols = 5usize;
        let visible_rows = 4usize;
        let total_rows = items.len().div_ceil(cols);
        let max_scroll = total_rows.saturating_sub(visible_rows);
        if self.scroll_row > max_scroll {
            self.scroll_row = max_scroll;
        }

        let start_idx = self.scroll_row * cols;
        let slice_end = (start_idx + cols * visible_rows).min(items.len());
        let visible_slice = &items[start_idx.min(items.len())..slice_end];

        // Lazy upload GPU icons only for visible items
        for item in visible_slice {
            if !self.gpu_icons.contains_key(&item.target) {
                if let Some(raw) = catalog.get_icon(&item.target) {
                    if let Ok(bmp) =
                        gfx.load_bitmap_from_bgra(&self.surface.dc, raw.width, raw.height, &raw.bgra)
                    {
                        self.gpu_icons.insert(item.target.clone(), bmp);
                    }
                }
            }
        }

        self.hits.clear();
        self.tab_hits.clear();
        self.surface.begin_draw();

        // Pure transparent Smoked Black Glass matching the Dock & Dynamic Island
        let alpha = if cfg.acrylic_backdrop { 0.20 } else { cfg.dock_opacity.clamp(0.42, 0.90) };
        self.surface
            .draw_smoked_glass(rect_f(0.0, 0.0, self.w, self.h), 16.0, alpha, false);

        // Top search bar
        let search_r = rect_f(20.0, 18.0, self.w - 40.0, 38.0);
        self.surface
            .fill_rounded_rect(search_r, 11.0, (1.0, 1.0, 1.0, 0.08));
        self.surface
            .stroke_rounded_rect(search_r, 11.0, 1.0, (1.0, 1.0, 1.0, 0.14));

        // Search magnifier glyph
        self.surface.stroke_ellipse(36.0, 36.0, 5.5, 5.5, 1.5, (0.72, 0.76, 0.84, 0.9));
        self.surface
            .draw_line(40.2, 40.2, 44.0, 44.0, 1.6, (0.72, 0.76, 0.84, 0.9));

        let search_text = if self.query.is_empty() {
            "Search apps, settings, or tools..."
        } else {
            &self.query
        };
        let text_col = if self.query.is_empty() {
            (0.55, 0.59, 0.66, 0.9)
        } else {
            (0.96, 0.97, 0.99, 1.0)
        };
        self.surface.draw_text(
            search_text,
            &self.fmt_search,
            rect_f(54.0, 18.0, self.w - 82.0, 38.0),
            text_col,
        );

        // Unified pill segmented switcher (Pinned | All Apps) matching Settings & Audio
        let tab_y = 66.0;
        let seg = rect_f(20.0, tab_y, 166.0, 26.0);
        self.surface
            .fill_rounded_rect(seg, 13.0, (1.0, 1.0, 1.0, 0.06));
        self.surface
            .stroke_rounded_rect(seg, 13.0, 0.8, (1.0, 1.0, 1.0, 0.08));
        let pinned_r = rect_f(seg.left + 2.0, seg.top + 2.0, 79.0, 22.0);
        let all_r = rect_f(seg.left + 85.0, seg.top + 2.0, 79.0, 22.0);
        for (r, label, tab_kind) in [
            (pinned_r, "Pinned", StartTab::Pinned),
            (all_r, "All Apps", StartTab::AllApps),
        ] {
            let active = self.tab == tab_kind && self.query.is_empty();
            let hov = self
                .mouse_pos
                .map(|(mx, my)| point_in_rect(mx, my, r))
                .unwrap_or(false);
            if active {
                self.surface
                    .fill_rounded_rect(r, 11.0, (1.0, 1.0, 1.0, 0.18));
            } else if hov {
                self.surface
                    .fill_rounded_rect(r, 11.0, (1.0, 1.0, 1.0, 0.08));
            }
            self.surface.draw_text(
                label,
                &self.fmt_tab,
                r,
                if active {
                    (0.98, 0.99, 1.0, 1.0)
                } else {
                    (0.68, 0.72, 0.78, 0.9)
                },
            );
            self.tab_hits.push((r, tab_kind));
        }

        // 5-column crisp app icon grid
        let grid_x = 20.0;
        let grid_y = 108.0;
        let cell_w = (self.w - 40.0) / cols as f32;
        let cell_h = 84.0;

        for (idx, item) in visible_slice.iter().enumerate() {
            let row = idx / cols;
            let col = idx % cols;
            let cx = grid_x + col as f32 * cell_w;
            let cy = grid_y + row as f32 * cell_h;
            let tile = rect_f(cx + 4.0, cy + 2.0, cell_w - 8.0, cell_h - 6.0);

            let hovered = self
                .mouse_pos
                .map(|(mx, my)| point_in_rect(mx, my, tile))
                .unwrap_or(false);
            if hovered {
                self.surface
                    .fill_rounded_rect(tile, 12.0, (1.0, 1.0, 1.0, 0.11));
                self.surface
                    .stroke_rounded_rect(tile, 12.0, 1.0, (1.0, 1.0, 1.0, 0.14));
            }

            let icon_s = 36.0;
            let ix = tile.left + (tile.right - tile.left - icon_s) * 0.5;
            let iy = tile.top + 10.0;
            if let Some(bmp) = self.gpu_icons.get(&item.target) {
                self.surface
                    .draw_bitmap(bmp, rect_f(ix, iy, icon_s, icon_s), 1.0);
            } else {
                self.surface.fill_rounded_rect(
                    rect_f(ix, iy, icon_s, icon_s),
                    9.0,
                    (1.0, 1.0, 1.0, 0.12),
                );
                let first = item.name.chars().next().unwrap_or('A').to_string();
                self.surface.draw_text(
                    &first,
                    &self.fmt_tab,
                    rect_f(ix, iy, icon_s, icon_s),
                    (0.95, 0.96, 0.99, 1.0),
                );
            }

            self.surface.draw_text(
                &item.name,
                &self.fmt_app,
                rect_f(tile.left + 4.0, iy + icon_s + 6.0, tile.right - tile.left - 8.0, 22.0),
                (0.90, 0.92, 0.96, 0.96),
            );

            self.hits.push(HitItem {
                rect: tile,
                action: StartMenuAction::Launch(item.target.clone(), item.name.clone()),
            });
        }

        // Bottom user & power footer
        let foot_y = self.h - 54.0;
        self.surface
            .draw_line(18.0, foot_y, self.w - 18.0, foot_y, 1.0, (1.0, 1.0, 1.0, 0.10));

        // User avatar badge
        let av = rect_f(22.0, foot_y + 12.0, 28.0, 28.0);
        self.surface
            .fill_rounded_rect(av, 14.0, (0.35, 0.55, 0.96, 0.35));
        let init = self
            .username
            .chars()
            .next()
            .unwrap_or('U')
            .to_ascii_uppercase()
            .to_string();
        self.surface
            .draw_text(&init, &self.fmt_tab, av, (0.96, 0.98, 1.0, 1.0));
        self.surface.draw_text(
            &self.username,
            &self.fmt_user,
            rect_f(58.0, foot_y + 12.0, 150.0, 28.0),
            (0.94, 0.95, 0.98, 0.96),
        );

        let footer_btns: [(&'static str, u8, StartMenuAction); 6] = [
            ("Files", 0, StartMenuAction::Launch("explorer.exe".into(), "File Explorer".into())),
            ("Settings", 1, StartMenuAction::Launch("ms-settings:".into(), "Windows Settings".into())),
            ("Lock", 2, StartMenuAction::LockPc),
            ("Sleep", 5, StartMenuAction::SleepPc),
            ("Restart", 3, StartMenuAction::RestartPc),
            ("Shut Down", 4, StartMenuAction::ShutDownPc),
        ];
        let btn_size = 32.0f32;
        let btn_gap = 8.0f32;
        let btn_y = foot_y + 11.0;
        let mut bx = self.w - 20.0;
        let mut hovered_tip: Option<(&'static str, f32)> = None;

        for (label, icon_kind, act) in footer_btns.into_iter().rev() {
            bx -= btn_size;
            let r = rect_f(bx, btn_y, btn_size, btn_size);
            let hov = self
                .mouse_pos
                .map(|(mx, my)| point_in_rect(mx, my, r))
                .unwrap_or(false);
            let is_power = icon_kind == 4;
            let icx = r.left + btn_size * 0.5;
            let icy = r.top + btn_size * 0.5;

            if hov {
                hovered_tip = Some((label, icx));
            }

            self.surface.fill_rounded_rect(
                r,
                16.0,
                if hov {
                    if is_power {
                        (0.92, 0.28, 0.30, 0.28)
                    } else {
                        (1.0, 1.0, 1.0, 0.16)
                    }
                } else {
                    (1.0, 1.0, 1.0, 0.07)
                },
            );
            if hov {
                self.surface.stroke_rounded_rect(
                    r,
                    16.0,
                    0.9,
                    if is_power {
                        (0.98, 0.42, 0.44, 0.42)
                    } else {
                        (1.0, 1.0, 1.0, 0.18)
                    },
                );
            }

            let ic = if hov && is_power {
                (1.0, 0.64, 0.66, 1.0)
            } else if hov {
                (0.98, 0.99, 1.0, 1.0)
            } else {
                (0.86, 0.89, 0.95, 0.92)
            };

            match icon_kind {
                0 => {
                    // Files: clean modern folder icon
                    self.surface
                        .fill_rounded_rect(rect_f(icx - 6.6, icy - 5.2, 5.4, 2.8), 1.1, ic);
                    self.surface.fill_rounded_rect(
                        rect_f(icx - 6.6, icy - 3.4, 13.2, 9.0),
                        2.1,
                        (ic.0, ic.1, ic.2, 0.16),
                    );
                    self.surface
                        .stroke_rounded_rect(rect_f(icx - 6.6, icy - 3.4, 13.2, 9.0), 2.1, 1.45, ic);
                }
                1 => {
                    // Settings: crisp modern gear icon (inner ring + outer ring + 8 radial teeth)
                    self.surface.stroke_ellipse(icx, icy, 2.3, 2.3, 1.4, ic);
                    self.surface.stroke_ellipse(icx, icy, 5.1, 5.1, 1.5, ic);
                    for i in 0..8 {
                        let a = (i as f32 * 45.0).to_radians();
                        self.surface.draw_line(
                            icx + 5.1 * a.cos(),
                            icy + 5.1 * a.sin(),
                            icx + 7.1 * a.cos(),
                            icy + 7.1 * a.sin(),
                            1.55,
                            ic,
                        );
                    }
                }
                2 => {
                    // Lock: U-shackle via draw_arc + rounded padlock body + keyhole dot
                    self.surface
                        .draw_arc(icx, icy - 2.3, 3.2, 180.0, 180.0, 1.5, ic);
                    self.surface
                        .draw_line(icx - 3.2, icy - 2.3, icx - 3.2, icy - 0.6, 1.5, ic);
                    self.surface
                        .draw_line(icx + 3.2, icy - 2.3, icx + 3.2, icy - 0.6, 1.5, ic);
                    self.surface
                        .fill_rounded_rect(rect_f(icx - 5.3, icy - 0.8, 10.6, 7.2), 2.1, ic);
                    self.surface
                        .fill_ellipse(icx, icy + 2.7, 1.2, 1.2, (0.08, 0.09, 0.12, 0.95));
                }
                3 => {
                    // Restart: curved circular arrow via draw_arc + clean arrowhead
                    self.surface
                        .draw_arc(icx, icy, 5.6, -50.0, 275.0, 1.55, ic);
                    let tip_x = icx + 5.6 * (-50.0f32).to_radians().cos();
                    let tip_y = icy + 5.6 * (-50.0f32).to_radians().sin();
                    self.surface.fill_triangle(
                        (tip_x - 2.6, tip_y + 1.0),
                        (tip_x + 2.2, tip_y + 1.9),
                        (tip_x + 0.9, tip_y - 2.6),
                        ic,
                    );
                }
                5 => {
                    // Sleep: crisp crescent moon via two joined draw_arc curves
                    self.surface
                        .draw_arc(icx, icy, 5.8, 10.0, 250.0, 1.55, ic);
                    self.surface
                        .draw_arc(icx + 2.546, icy - 2.546, 4.759, 48.29, 173.42, 1.55, ic);
                }
                _ => {
                    // Power: open-top arc via draw_arc + vertical top stem
                    self.surface
                        .draw_arc(icx, icy + 0.6, 5.5, -50.0, 280.0, 1.6, ic);
                    self.surface
                        .draw_line(icx, icy - 6.5, icx, icy - 1.0, 1.65, ic);
                }
            }

            self.hits.push(HitItem { rect: r, action: act });
            bx -= btn_gap;
        }

        // Floating smoked-glass micro-tooltip pill above hovered footer icon button
        if let Some((tip_label, tip_cx)) = hovered_tip {
            let tip_w = (tip_label.len() as f32 * 6.8 + 18.0).clamp(48.0, 96.0);
            let tip_x = (tip_cx - tip_w * 0.5).clamp(12.0, self.w - tip_w - 12.0);
            let tip_r = rect_f(tip_x, foot_y - 24.0, tip_w, 22.0);
            self.surface
                .fill_rounded_rect(tip_r, 7.0, (0.06, 0.065, 0.075, 0.95));
            self.surface
                .stroke_rounded_rect(tip_r, 7.0, 0.9, (1.0, 1.0, 1.0, 0.16));
            self.surface
                .draw_text(tip_label, &self.fmt_btn, tip_r, (0.96, 0.97, 1.0, 0.98));
        }

        self.surface.end_draw();
    }
}
