use crate::config::AppConfig;
use crate::gfx::dcomp::{
    point_in_rect, rect_f, CompositionSurface, FontWeight, GfxContext, SurfaceRole, TextAlign,
    ThemeTokens,
};
use crate::gfx::spring::{fisheye_scale, Spring};
use crate::shell::icons::{extract_icon, RawIcon, RECYCLE_BIN_SHELL};
use crate::shell::taskbar::any_maximized_app_on_primary;
use crate::shell::windows::DockAppItem;
use crate::sys::audio::AudioState;
use crate::sys::stats::SystemSnapshot;
use std::collections::HashMap;
use std::time::Instant;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;

const WIGGLE_DURATION_SECS: f32 = 0.42;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockAction {
    ToggleStartMenu,
    ToggleSpotlight,
    ToggleAudioPopup,
    ToggleStatsPopup,
    ToggleClockPopup,
    ToggleTrayPopup,
    AdjustVolume(i32),
    OpenRecycleBin,
    ActivateApp(usize),
}

struct HitZone {
    rect: D2D_RECT_F,
    action: DockAction,
    #[allow(dead_code)]
    tooltip: Option<String>,
}

struct DragState {
    id: String,
    press_x: f32,
    #[allow(dead_code)]
    press_y: f32,
    grab_offset_x: f32,
    drag_x: f32,
    pinned_index: usize,
    active: bool,
    started_at: Instant,
}

#[derive(Default)]
struct DockPointerState {
    press_active: bool,
    drag: Option<DragState>,
}

impl DockPointerState {
    fn is_dragging(&self) -> bool {
        self.drag.as_ref().map(|d| d.active).unwrap_or(false)
    }

    fn cancel_drag(&mut self) {
        self.press_active = false;
        self.drag = None;
    }

    fn on_mouse_down(
        &mut self,
        x: f32,
        y: f32,
        hits: &[HitZone],
        items: &[DockAppItem],
    ) -> bool {
        self.drag = None;
        self.press_active = false;
        for z in hits {
            if point_in_rect(x, y, z.rect) {
                self.press_active = true;
                if let DockAction::ActivateApp(idx) = z.action {
                    if let Some(item) = items.get(idx) {
                        if item.is_pinned {
                            let center_x = (z.rect.left + z.rect.right) * 0.5;
                            let pinned_idx = items
                                .iter()
                                .take(idx)
                                .filter(|it| it.is_pinned)
                                .count();
                            self.drag = Some(DragState {
                                id: item.id.clone(),
                                press_x: x,
                                press_y: y,
                                grab_offset_x: x - center_x,
                                drag_x: center_x,
                                pinned_index: pinned_idx,
                                active: false,
                                started_at: Instant::now(),
                            });
                            return true;
                        }
                    }
                }
                return false;
            }
        }
        false
    }

    #[allow(clippy::too_many_arguments)]
    fn on_mouse_move(
        &mut self,
        x: f32,
        left_down: bool,
        items: &[DockAppItem],
        pinned_slot_centers: &[(String, f32)],
        strip_left: f32,
    ) -> (bool, Option<(String, usize)>) {
        if (self.press_active || self.drag.is_some()) && !left_down {
            self.cancel_drag();
            return (false, None);
        }

        let pinned_count = items.iter().filter(|it| it.is_pinned).count();
        let base_slot = 40.0f32;
        let Some(drag) = self.drag.as_mut() else {
            return (false, None);
        };

        let mut became_active = false;
        if !drag.active {
            if (x - drag.press_x).abs() < 6.0 {
                return (false, None);
            }
            drag.active = true;
            drag.started_at = Instant::now();
            became_active = true;
        }

        let use_rendered_slots = pinned_slot_centers.len() == pinned_count && pinned_count > 0;
        let (min_x, max_x) = if use_rendered_slots {
            (
                pinned_slot_centers
                    .first()
                    .map(|(_, c)| *c)
                    .unwrap_or(strip_left + base_slot * 0.5),
                pinned_slot_centers
                    .last()
                    .map(|(_, c)| *c)
                    .unwrap_or(strip_left + base_slot * 0.5),
            )
        } else {
            (
                strip_left + base_slot * 0.5,
                strip_left + (pinned_count.saturating_sub(1) as f32 + 0.5) * base_slot,
            )
        };

        let raw_x = x - drag.grab_offset_x;
        drag.drag_x = if pinned_count <= 1 || raw_x < min_x {
            min_x + rubberband(raw_x - min_x, base_slot)
        } else if raw_x > max_x {
            max_x + rubberband(raw_x - max_x, base_slot)
        } else {
            raw_x
        };

        if pinned_count <= 1 {
            return (became_active, None);
        }

        let cur_idx = items
            .iter()
            .filter(|it| it.is_pinned)
            .position(|it| it.id == drag.id)
            .unwrap_or(drag.pinned_index);
        let target_idx = if use_rendered_slots {
            compute_drag_target_index(drag.drag_x, pinned_slot_centers).unwrap_or(cur_idx)
        } else {
            let rel = ((drag.drag_x - strip_left) / base_slot).floor() as isize;
            rel.clamp(0, (pinned_count - 1) as isize) as usize
        };

        if target_idx != cur_idx {
            drag.pinned_index = target_idx;
            return (became_active, Some((drag.id.clone(), target_idx)));
        }

        (became_active, None)
    }

    fn on_mouse_up(&mut self, click_hit: Option<DockAction>) -> (bool, Option<DockAction>) {
        let had_press = std::mem::replace(&mut self.press_active, false);
        if let Some(drag) = self.drag.take() {
            if drag.active {
                return (true, None);
            }
        }
        if had_press {
            (false, click_hit)
        } else {
            (false, None)
        }
    }
}

fn rubberband(overshoot: f32, dimension: f32) -> f32 {
    let c = 0.28;
    (overshoot * dimension * c) / (dimension + c * overshoot.abs())
}

/// Computes the target pinned index by matching `drag_x` against the actual rendered
/// slot centers (handling magnified widths cleanly without jumping on drag activation).
fn compute_drag_target_index(drag_x: f32, pinned_slots: &[(String, f32)]) -> Option<usize> {
    if pinned_slots.is_empty() {
        return None;
    }
    pinned_slots
        .iter()
        .enumerate()
        .min_by(|(_, (_, a)), (_, (_, b))| (drag_x - a).abs().total_cmp(&(drag_x - b).abs()))
        .map(|(i, _)| i)
}

pub struct DockView {
    pub surface: CompositionSurface,
    pub host_width: f32,
    pub host_height: f32,
    pub dock_rect: D2D_RECT_F,
    pub is_hidden: bool,
    hide_spring: Spring,
    last_overlap_check: Instant,
    has_overlap: bool,
    mouse_pos: Option<(f32, f32)>,
    hover_leave_at: Option<Instant>,
    icon_springs: Vec<Spring>,
    icon_wiggles: HashMap<String, Instant>,
    last_hovered_app: Option<String>,
    gpu_icons: HashMap<String, ID2D1Bitmap1>,
    recycle_bmp: Option<ID2D1Bitmap1>,
    hits: Vec<HitZone>,
    hovered_tooltip: Option<(String, f32)>,
    pub tooltip_rect: Option<D2D_RECT_F>,
    apps_start_x: f32,
    pinned_slot_centers: Vec<(String, f32)>,
    pointer: DockPointerState,
    fmt_label: IDWriteTextFormat,
    fmt_value: IDWriteTextFormat,
    fmt_clock: IDWriteTextFormat,
    fmt_tip: IDWriteTextFormat,
}

impl DockView {
    pub fn new(
        gfx: &GfxContext,
        hwnd: HWND,
        host_width: u32,
        host_height: u32,
        dpi_scale: f32,
    ) -> windows::core::Result<Self> {
        let surface = CompositionSurface::new(gfx, hwnd, host_width, host_height, dpi_scale)?;
        let recycle_bmp = extract_icon(RECYCLE_BIN_SHELL, 64)
            .and_then(|raw| gfx.load_bitmap_from_bgra(&surface.dc, raw.width, raw.height, &raw.bgra).ok());

        Ok(Self {
            fmt_label: gfx.create_text_format(9.5, FontWeight::SemiBold, TextAlign::Left, false)?,
            fmt_value: gfx.create_text_format(12.0, FontWeight::SemiBold, TextAlign::Left, false)?,
            fmt_clock: gfx.create_text_format(13.0, FontWeight::SemiBold, TextAlign::Center, false)?,
            fmt_tip: gfx.create_text_format(11.5, FontWeight::SemiBold, TextAlign::Center, false)?,
            surface,
            host_width: host_width as f32 / dpi_scale,
            host_height: host_height as f32 / dpi_scale,
            dock_rect: rect_f(0.0, 0.0, 0.0, 0.0),
            is_hidden: false,
            hide_spring: Spring::smooth(0.0),
            last_overlap_check: Instant::now(),
            has_overlap: false,
            mouse_pos: None,
            hover_leave_at: None,
            icon_springs: Vec::new(),
            icon_wiggles: HashMap::new(),
            last_hovered_app: None,
            gpu_icons: HashMap::new(),
            recycle_bmp,
            hits: Vec::new(),
            hovered_tooltip: None,
            tooltip_rect: None,
            apps_start_x: 0.0,
            pinned_slot_centers: Vec::new(),
            pointer: DockPointerState::default(),
        })
    }

    pub fn set_mouse(&mut self, pos: Option<(f32, f32)>) {
        if pos.is_some() {
            self.hover_leave_at = None;
        } else if self.mouse_pos.is_some() {
            self.hover_leave_at = Some(Instant::now());
        }
        self.mouse_pos = pos;
    }

    pub fn is_dragging(&self) -> bool {
        self.pointer.is_dragging()
    }

    pub fn on_mouse_down(&mut self, x: f32, y: f32, items: &[DockAppItem]) -> bool {
        self.pointer.on_mouse_down(x, y, &self.hits, items)
    }

    pub fn on_mouse_move(
        &mut self,
        x: f32,
        y: f32,
        left_down: bool,
        items: &[DockAppItem],
    ) -> Option<(String, usize)> {
        self.set_mouse(Some((x, y)));
        let strip_left = if self.apps_start_x > 0.0 {
            self.apps_start_x
        } else {
            self.dock_rect.left + 100.0
        };
        let (became_active, reorder) = self.pointer.on_mouse_move(
            x,
            left_down,
            items,
            &self.pinned_slot_centers,
            strip_left,
        );
        if became_active {
            self.hovered_tooltip = None;
            self.tooltip_rect = None;
        }
        reorder
    }

    pub fn cancel_drag(&mut self) {
        self.pointer.cancel_drag();
    }

    pub fn on_mouse_up(&mut self, x: f32, y: f32) -> (bool, Option<DockAction>) {
        let click_hit = self.click(x, y);
        self.pointer.on_mouse_up(click_hit)
    }

    pub fn trigger_wiggle(&mut self, id: &str, cfg: &AppConfig) {
        if cfg.icon_wiggle_enabled {
            self.icon_wiggles.insert(id.to_string(), Instant::now());
        }
    }

    pub fn reveal_temporarily(&mut self) {
        self.is_hidden = false;
        self.hide_spring.target = 0.0;
        self.hover_leave_at = Some(Instant::now());
    }

    pub fn is_fully_hidden(&self) -> bool {
        self.is_hidden && self.hide_spring.value >= 0.98
    }

    pub fn resize_host(&mut self, width: u32, height: u32, dpi_scale: f32) {
        if self.surface.resize(width, height, dpi_scale).is_ok() {
            self.host_width = width as f32 / dpi_scale;
            self.host_height = height as f32 / dpi_scale;
        }
    }

    pub fn click(&self, x: f32, y: f32) -> Option<DockAction> {
        for z in &self.hits {
            if point_in_rect(x, y, z.rect) {
                return Some(z.action);
            }
        }
        None
    }

    pub fn hit_center_x(&self, target: DockAction) -> Option<f32> {
        self.hits
            .iter()
            .find(|z| z.action == target)
            .map(|z| (z.rect.left + z.rect.right) * 0.5)
    }

    pub fn wheel(&self, x: f32, y: f32, delta: i32) -> Option<DockAction> {
        for z in &self.hits {
            if matches!(z.action, DockAction::ToggleAudioPopup)
                && point_in_rect(x, y, z.rect)
            {
                return Some(DockAction::AdjustVolume(if delta > 0 { 4 } else { -4 }));
            }
        }
        None
    }

    fn ensure_gpu_icon(&mut self, gfx: &GfxContext, id: &str, raw: Option<&RawIcon>) {
        if self.gpu_icons.contains_key(id) {
            return;
        }
        if let Some(r) = raw {
            if let Ok(bmp) = gfx.load_bitmap_from_bgra(&self.surface.dc, r.width, r.height, &r.bgra)
            {
                self.gpu_icons.insert(id.to_string(), bmp);
            }
        }
    }

    /// Advances springs & auto-hide state; returns true if another frame should render.
    pub fn tick(
        &mut self,
        dt: f32,
        cfg: &AppConfig,
        items: &[DockAppItem],
        cursor_at_bottom_edge: bool,
        popup_open: bool,
        suppressed_fullscreen: bool,
    ) -> bool {
        let mut animating = false;

        if self.icon_springs.len() != items.len() {
            self.icon_springs
                .resize(items.len(), Spring::dock_fisheye(1.0));
        }

        // Smart Auto-Hide check every 250ms — hide ONLY when an app on the primary monitor is maximized
        if cfg.smart_auto_hide && self.last_overlap_check.elapsed().as_millis() >= 250 {
            self.last_overlap_check = Instant::now();
            self.has_overlap = any_maximized_app_on_primary();
        } else if !cfg.smart_auto_hide {
            self.has_overlap = false;
        }

        let dragging = self.is_dragging();
        if dragging {
            animating = true;
        }

        let want_hide = !dragging
            && (suppressed_fullscreen
                || (cfg.smart_auto_hide
                    && self.has_overlap
                    && !popup_open
                    && self.mouse_pos.is_none()
                    && !cursor_at_bottom_edge
                    && self
                        .hover_leave_at
                        .map(|t| t.elapsed().as_millis() >= 380)
                        .unwrap_or(true)));

        self.is_hidden = want_hide;
        self.hide_spring.target = if want_hide { 1.0 } else { 0.0 };
        if self.hide_spring.step(dt) {
            animating = true;
        }

        // Compute fisheye spring targets from rest centers (immune to edge wobble)
        let base_slot = 40.0f32;
        let max_scale = if cfg.magnification_enabled && !dragging {
            cfg.magnification_max_scale
        } else {
            1.0
        };

        // Estimate apps strip start from last rest layout
        let apps_start = if self.apps_start_x > 0.0 {
            self.apps_start_x
        } else {
            self.dock_rect.left + 100.0
        };
        let apps_end = apps_start + items.len() as f32 * base_slot;

        for (i, sp) in self.icon_springs.iter_mut().enumerate() {
            let target = if dragging {
                1.0
            } else if let Some((mx, my)) = self.mouse_pos {
                if !self.is_hidden
                    && my >= self.dock_rect.top - 16.0
                    && mx >= apps_start - 12.0
                    && mx <= apps_end + 12.0
                {
                    let center = apps_start + (i as f32 + 0.5) * base_slot;
                    fisheye_scale(mx - center, 86.0, max_scale)
                } else {
                    1.0
                }
            } else {
                1.0
            };
            sp.target = target;
            if sp.step(dt) {
                animating = true;
            }
        }

        if cfg.icon_wiggle_enabled {
            let hovered_app = if dragging || self.is_hidden {
                None
            } else {
                self.mouse_pos.and_then(|(mx, my)| {
                    self.hits.iter().find_map(|z| {
                        if let DockAction::ActivateApp(idx) = z.action {
                            if point_in_rect(mx, my, z.rect) {
                                return items.get(idx).map(|it| it.id.clone());
                            }
                        }
                        None
                    })
                })
            };
            if hovered_app != self.last_hovered_app {
                if let Some(ref id) = hovered_app {
                    self.icon_wiggles.insert(id.clone(), Instant::now());
                }
                self.last_hovered_app = hovered_app;
            }
            if prune_expired_wiggles(&mut self.icon_wiggles, Instant::now()) {
                animating = true;
            }
        } else {
            if !self.icon_wiggles.is_empty() {
                self.icon_wiggles.clear();
                animating = true;
            }
            self.last_hovered_app = None;
        }

        animating
    }

    pub fn render(
        &mut self,
        gfx: &GfxContext,
        cfg: &AppConfig,
        items: &[DockAppItem],
        audio: AudioState,
        stats: &SystemSnapshot,
        popup_open: bool,
    ) {
        for item in items {
            self.ensure_gpu_icon(gfx, &item.id, item.icon.as_ref());
        }

        let dock_h = cfg.dock_height;
        let base_slot = 40.0f32;
        let icon_base = 32.0f32;

        // Calculate live slot widths (so dock sides glide smoothly in exact lockstep with icons!)
        let mut slot_widths: Vec<f32> = Vec::with_capacity(items.len());
        let mut apps_total_w = 0.0f32;
        for i in 0..items.len() {
            let sc = self.icon_springs.get(i).map(|s| s.value).unwrap_or(1.0);
            let w = base_slot + (sc - 1.0) * 26.0;
            slot_widths.push(w);
            apps_total_w += w;
        }

        let left_controls_w = 88.0f32; // Start + Search + divider
        let audio_w = 36.0f32;
        let stats_w = 112.0f32;
        let clock_w = 96.0f32;
        let right_controls_w = 78.0f32; // divider + tray + recycle bin
        let pad_x = 12.0f32;

        let total_w = pad_x * 2.0
            + left_controls_w
            + apps_total_w
            + 8.0
            + audio_w
            + stats_w
            + clock_w
            + right_controls_w;

        let x0 = ((self.host_width - total_w) * 0.5).max(8.0);
        let slide_y = self.hide_spring.value * (dock_h + cfg.dock_bottom_gap + 20.0);
        let y0 = self.host_height - dock_h - cfg.dock_bottom_gap + slide_y;

        self.dock_rect = rect_f(x0, y0, total_w, dock_h);
        self.hits.clear();
        self.hovered_tooltip = None;
        self.tooltip_rect = None;

        self.surface.begin_draw();

        // Don't waste GPU drawing when fully slid off-screen
        if self.hide_spring.value < 0.99 {
            let tokens = ThemeTokens::from_config(cfg);
            let is_liquid = cfg.is_liquid_glass();
            self.surface.draw_themed_glass(
                cfg,
                SurfaceRole::DockCapsule,
                self.dock_rect,
                cfg.dock_corner_radius,
                cfg.dock_opacity,
                true,
            );

            let mut cx = x0 + pad_x;
            let mid_y = y0 + dock_h * 0.5;

            // 1. Windows Start button (crisp 4-pane blue logo; Fitts's Law hit rect to bottom edge)
            let start_rect = rect_f(cx, y0 + 5.0, 36.0, dock_h - 10.0);
            let start_hit = rect_f(cx - 4.0, y0, 42.0, self.host_height - y0);
            if self.is_hovered(start_hit) {
                self.draw_hover_pill(cfg, start_rect, 9.0);
                self.hovered_tooltip = Some(("Start".into(), start_rect.left + 18.0));
            }
            let wx = start_rect.left + 9.0;
            let wy = mid_y - 9.0;
            let pane = (0.0, 0.47, 0.84, 1.0); // Official Windows blue
            self.surface.fill_rounded_rect(rect_f(wx, wy, 8.2, 8.2), 1.2, pane);
            self.surface.fill_rounded_rect(rect_f(wx + 9.6, wy, 8.2, 8.2), 1.2, pane);
            self.surface.fill_rounded_rect(rect_f(wx, wy + 9.6, 8.2, 8.2), 1.2, pane);
            self.surface.fill_rounded_rect(rect_f(wx + 9.6, wy + 9.6, 8.2, 8.2), 1.2, pane);
            self.hits.push(HitZone {
                rect: start_hit,
                action: DockAction::ToggleStartMenu,
                tooltip: Some("Start".into()),
            });
            cx += 38.0;

            // 2. Search button
            let search_rect = rect_f(cx, y0 + 5.0, 34.0, dock_h - 10.0);
            let search_hit = rect_f(cx, y0, 38.0, self.host_height - y0);
            if self.is_hovered(search_hit) {
                self.draw_hover_pill(cfg, search_rect, 9.0);
                self.hovered_tooltip = Some(("Search (Alt+Space)".into(), search_rect.left + 17.0));
            }
            let sx = search_rect.left + 10.0;
            let sy = mid_y - 7.0;
            let glyph_col = if is_liquid {
                (1.0, 1.0, 1.0, 0.96)
            } else {
                (0.94, 0.95, 0.97, 0.92)
            };
            self.surface
                .stroke_rounded_rect(rect_f(sx, sy, 11.5, 11.5), 5.75, 1.8, glyph_col);
            self.surface
                .draw_line(sx + 10.0, sy + 10.0, sx + 14.5, sy + 14.5, 1.9, glyph_col);
            self.hits.push(HitZone {
                rect: search_hit,
                action: DockAction::ToggleSpotlight,
                tooltip: Some("Search".into()),
            });
            cx += 38.0;

            // Hairline divider
            self.surface.draw_line(
                cx + 4.0,
                y0 + 13.0,
                cx + 4.0,
                y0 + dock_h - 13.0,
                1.0,
                if is_liquid {
                    (1.0, 1.0, 1.0, 0.28)
                } else {
                    (1.0, 1.0, 1.0, 0.18)
                },
            );
            cx += 12.0;

            self.apps_start_x = cx;
            self.pinned_slot_centers.clear();
            let active_drag: Option<(String, f32, Instant)> = self
                .pointer
                .drag
                .as_ref()
                .filter(|d| d.active)
                .map(|d| (d.id.clone(), d.drag_x, d.started_at));

            // 3. Pinned + Running Apps with smooth fisheye magnification
            for (i, item) in items.iter().enumerate() {
                let sw = slot_widths[i];
                if item.is_pinned {
                    self.pinned_slot_centers.push((item.id.clone(), cx + sw * 0.5));
                }
                let sc = self.icon_springs.get(i).map(|s| s.value).unwrap_or(1.0);
                let draw_size = icon_base * sc;
                let lift = (sc - 1.0) * 20.0;
                let ix = cx + (sw - draw_size) * 0.5;
                let iy = mid_y - draw_size * 0.5 - lift - 1.0;

                let hit = rect_f(cx, y0 - 14.0, sw, self.host_height - (y0 - 14.0));
                let is_dragged_slot = active_drag
                    .as_ref()
                    .map(|(did, _, _)| did == &item.id)
                    .unwrap_or(false);

                if is_dragged_slot {
                    // Subtle crisp drop-slot pill indicator while icon is lifted & dragged
                    let slot_r = rect_f(
                        cx + (sw - icon_base) * 0.5,
                        mid_y - icon_base * 0.5 - 1.0,
                        icon_base,
                        icon_base,
                    );
                    self.surface
                        .fill_rounded_rect(slot_r, 9.0, (1.0, 1.0, 1.0, 0.06));
                    self.surface
                        .stroke_rounded_rect(slot_r, 9.0, 1.0, (1.0, 1.0, 1.0, 0.18));
                } else {
                    if self.is_hovered(hit) {
                        self.hovered_tooltip = Some((item.name.clone(), cx + sw * 0.5));
                    }

                    let wiggle_deg = if cfg.icon_wiggle_enabled {
                        self.icon_wiggles
                            .get(&item.id)
                            .and_then(|started| {
                                let t = started.elapsed().as_secs_f32();
                                (t < WIGGLE_DURATION_SECS).then(|| {
                                    let decay = (1.0 - t / WIGGLE_DURATION_SECS).powi(2);
                                    7.0 * decay * (t * std::f32::consts::TAU * 3.5).sin()
                                })
                            })
                            .unwrap_or(0.0)
                    } else {
                        0.0
                    };
                    if wiggle_deg.abs() > 0.01 {
                        unsafe {
                            self.surface.dc.SetTransform(&Matrix3x2::rotation(
                                wiggle_deg,
                                ix + draw_size * 0.5,
                                iy + draw_size * 0.5,
                            ));
                        }
                    }

                    if let Some(bmp) = self.gpu_icons.get(&item.id) {
                        self.surface
                            .draw_bitmap(bmp, rect_f(ix, iy, draw_size, draw_size), 1.0);
                    } else {
                        self.surface.fill_rounded_rect(
                            rect_f(ix + 2.0, iy + 2.0, draw_size - 4.0, draw_size - 4.0),
                            8.0,
                            (0.24, 0.26, 0.30, 0.9),
                        );
                    }

                    if wiggle_deg.abs() > 0.01 {
                        unsafe {
                            self.surface.dc.SetTransform(&Matrix3x2::identity());
                        }
                    }

                    // Active / running indicator (paired pills when multiple windows are open!)
                    if item.is_running {
                        let dot_a = if is_liquid {
                            if item.is_active { 1.0 } else { 0.72 }
                        } else if item.is_active {
                            0.96
                        } else {
                            0.54
                        };
                        let dot_y = y0 + dock_h - 5.5;
                        if item.hwnds.len() > 1 {
                            let pw = if item.is_active { 6.5 } else { 4.2 };
                            let gap = 2.6;
                            let total = pw * 2.0 + gap;
                            let sx = cx + (sw - total) * 0.5;
                            self.surface.fill_rounded_rect(
                                rect_f(sx, dot_y, pw, 3.2),
                                1.6,
                                (1.0, 1.0, 1.0, dot_a),
                            );
                            self.surface.fill_rounded_rect(
                                rect_f(sx + pw + gap, dot_y, pw, 3.2),
                                1.6,
                                (1.0, 1.0, 1.0, dot_a * 0.82),
                            );
                        } else {
                            let dot_w = if item.is_active { 10.0 } else { 4.5 };
                            self.surface.fill_rounded_rect(
                                rect_f(cx + (sw - dot_w) * 0.5, dot_y, dot_w, 3.2),
                                1.6,
                                (1.0, 1.0, 1.0, dot_a),
                            );
                        }
                    }
                }

                self.hits.push(HitZone {
                    rect: hit,
                    action: DockAction::ActivateApp(i),
                    tooltip: Some(item.name.clone()),
                });
                cx += sw;
            }

            cx += 8.0;

            // 4. Icon-only Control Center button (toggle-sliders glyph; click opens Control Center, hover shows volume)
            let audio_rect = rect_f(cx - 2.0, y0 + 5.0, 34.0, dock_h - 10.0);
            let audio_hit = rect_f(cx - 2.0, y0, 34.0, self.host_height - y0);
            let vol_pct = (audio.volume * 100.0).round() as i32;
            if self.is_hovered(audio_hit) {
                self.draw_hover_pill(cfg, audio_rect, 9.0);
                let tip = if audio.muted {
                    "Control Center · Muted".to_string()
                } else {
                    format!("Control Center · {vol_pct}%")
                };
                self.hovered_tooltip = Some((tip, audio_rect.left + 17.0));
            }
            let ctrl_cx = audio_rect.left + 17.0;
            let track_w = 16.0;
            let track_x = ctrl_cx - track_w * 0.5;
            let top_y = mid_y - 3.25;
            let bot_y = mid_y + 3.25;
            let track_col = if is_liquid {
                (1.0, 1.0, 1.0, 0.52)
            } else {
                (0.95, 0.96, 0.99, 0.38)
            };
            let knob_col = if is_liquid {
                (1.0, 1.0, 1.0, 1.0)
            } else {
                (0.95, 0.96, 0.99, 0.96)
            };

            // Top slider track + left-positioned circular knob
            self.surface
                .fill_rounded_rect(rect_f(track_x, top_y - 1.0, track_w, 2.0), 1.0, track_col);
            self.surface
                .fill_ellipse(ctrl_cx - 3.5, top_y, 2.5, 2.5, knob_col);

            // Bottom slider track + right-positioned circular knob
            self.surface
                .fill_rounded_rect(rect_f(track_x, bot_y - 1.0, track_w, 2.0), 1.0, track_col);
            self.surface
                .fill_ellipse(ctrl_cx + 3.5, bot_y, 2.5, 2.5, knob_col);

            if audio.muted {
                self.surface.fill_ellipse(
                    ctrl_cx + 9.0,
                    mid_y - 6.2,
                    2.2,
                    2.2,
                    (0.95, 0.38, 0.38, 0.98),
                );
            }
            self.hits.push(HitZone {
                rect: audio_hit,
                action: DockAction::ToggleAudioPopup,
                tooltip: Some("Control Center".into()),
            });
            cx += audio_w;

            // 5. System Stats (CPU / RAM / GPU — clickable for System Monitor popup)
            let stats_rect = rect_f(cx - 4.0, y0 + 5.0, stats_w + 4.0, dock_h - 10.0);
            let stats_hit = rect_f(cx - 4.0, y0, stats_w + 4.0, self.host_height - y0);
            if self.is_hovered(stats_hit) {
                self.draw_hover_pill(cfg, stats_rect, 9.0);
                self.hovered_tooltip = Some(("System Monitor".into(), stats_rect.left + (stats_w + 4.0) * 0.5));
            }
            let cols = [
                ("CPU", stats.cpu_pct),
                ("RAM", stats.ram_pct),
                ("GPU", stats.gpu_pct),
            ];
            let lbl_col = if is_liquid {
                tokens.text_secondary
            } else {
                (0.65, 0.68, 0.73, 0.85)
            };
            for (lbl, pct) in cols {
                let val_col = if pct >= 85 {
                    (0.96, 0.40, 0.38, 1.0)
                } else if pct >= 70 {
                    (0.96, 0.76, 0.30, 1.0)
                } else if is_liquid {
                    (1.0, 1.0, 1.0, 1.0)
                } else {
                    (0.95, 0.96, 0.98, 0.96)
                };
                self.surface.draw_text_themed(
                    cfg,
                    lbl,
                    &self.fmt_label,
                    rect_f(cx, y0 + 7.0, 36.0, 13.0),
                    lbl_col,
                );
                self.surface.draw_text_themed(
                    cfg,
                    &format!("{pct}%"),
                    &self.fmt_value,
                    rect_f(cx, y0 + 21.0, 36.0, 18.0),
                    val_col,
                );
                cx += 37.0;
            }
            self.hits.push(HitZone {
                rect: stats_hit,
                action: DockAction::ToggleStatsPopup,
                tooltip: Some("System Monitor".into()),
            });
            cx += 2.0;

            // 6. Compact Clock (minimalist clock icon + time; click opens Clock & Calendar popup)
            let clock_rect = rect_f(cx, y0 + 5.0, clock_w - 4.0, dock_h - 10.0);
            let clock_hit = rect_f(cx, y0, clock_w - 4.0, self.host_height - y0);
            if self.is_hovered(clock_hit) {
                self.draw_hover_pill(cfg, clock_rect, 9.0);
                self.hovered_tooltip = Some(("Clock & Calendar".into(), clock_rect.left + (clock_w - 4.0) * 0.5));
            }
            let cl_cx = cx + 12.0;
            let cl_col = if is_liquid {
                (1.0, 1.0, 1.0, 0.96)
            } else {
                (0.88, 0.91, 0.96, 0.90)
            };
            self.surface.stroke_ellipse(cl_cx, mid_y, 5.8, 5.8, 1.35, cl_col);
            self.surface.draw_line(cl_cx, mid_y, cl_cx, mid_y - 3.3, 1.3, cl_col);
            self.surface.draw_line(cl_cx, mid_y, cl_cx + 2.6, mid_y + 1.4, 1.3, cl_col);
            self.surface.draw_text_themed(
                cfg,
                &stats.clock_text,
                &self.fmt_clock,
                rect_f(cx + 21.0, y0, clock_w - 25.0, dock_h),
                if is_liquid {
                    (1.0, 1.0, 1.0, 1.0)
                } else {
                    (0.97, 0.97, 0.99, 0.98)
                },
            );
            self.hits.push(HitZone {
                rect: clock_hit,
                action: DockAction::ToggleClockPopup,
                tooltip: Some("Clock & Calendar".into()),
            });
            cx += clock_w;

            // Divider
            self.surface.draw_line(
                cx + 2.0,
                y0 + 13.0,
                cx + 2.0,
                y0 + dock_h - 13.0,
                1.0,
                if is_liquid {
                    (1.0, 1.0, 1.0, 0.28)
                } else {
                    (1.0, 1.0, 1.0, 0.18)
                },
            );
            cx += 10.0;

            // 7. System Tray chevron (^)
            let tray_rect = rect_f(cx, y0 + 5.0, 28.0, dock_h - 10.0);
            let tray_hit = rect_f(cx, y0, 30.0, self.host_height - y0);
            if self.is_hovered(tray_hit) {
                self.draw_hover_pill(cfg, tray_rect, 8.0);
                self.hovered_tooltip = Some(("System Tray".into(), tray_rect.left + 14.0));
            }
            let tx = tray_rect.left + 9.0;
            self.surface.draw_line(tx, mid_y + 2.5, tx + 5.0, mid_y - 2.5, 1.8, glyph_col);
            self.surface.draw_line(tx + 5.0, mid_y - 2.5, tx + 10.0, mid_y + 2.5, 1.8, glyph_col);
            self.hits.push(HitZone {
                rect: tray_hit,
                action: DockAction::ToggleTrayPopup,
                tooltip: Some("System Tray".into()),
            });
            cx += 32.0;

            // 8. Recycle Bin
            let bin_rect = rect_f(cx, y0 + 5.0, 34.0, dock_h - 10.0);
            let bin_hit = rect_f(cx, y0, 38.0, self.host_height - y0);
            if self.is_hovered(bin_hit) {
                self.draw_hover_pill(cfg, bin_rect, 8.0);
                self.hovered_tooltip = Some(("Recycle Bin".into(), bin_rect.left + 17.0));
            }
            if let Some(bmp) = &self.recycle_bmp {
                self.surface
                    .draw_bitmap(bmp, rect_f(bin_rect.left + 3.0, mid_y - 14.0, 28.0, 28.0), 1.0);
            }
            self.hits.push(HitZone {
                rect: bin_hit,
                action: DockAction::OpenRecycleBin,
                tooltip: Some("Recycle Bin".into()),
            });

            // Draw dragged pinned icon LAST on top of everything (1:1 with pointer, lifted -6px at 1.16x)
            if let Some((ref drag_id, drag_x, drag_started)) = active_drag {
                let draw_size = icon_base * 1.16;
                let ix = drag_x - draw_size * 0.5;
                let iy = mid_y - draw_size * 0.5 - 6.0;
                let drag_deg = if cfg.icon_wiggle_enabled {
                    let t = drag_started.elapsed().as_secs_f32();
                    3.5 * (t * std::f32::consts::TAU * 2.8).sin()
                } else {
                    0.0
                };
                if drag_deg.abs() > 0.01 {
                    unsafe {
                        self.surface.dc.SetTransform(&Matrix3x2::rotation(
                            drag_deg,
                            ix + draw_size * 0.5,
                            iy + draw_size * 0.5,
                        ));
                    }
                }

                // Soft grounded shadow + crisp glass halo highlight
                self.surface.fill_rounded_rect(
                    rect_f(ix - 2.0, iy + 5.0, draw_size + 4.0, draw_size + 4.0),
                    12.0,
                    (0.0, 0.0, 0.0, 0.28),
                );
                let halo = rect_f(ix - 3.5, iy - 3.5, draw_size + 7.0, draw_size + 7.0);
                self.surface
                    .fill_rounded_rect(halo, 12.0, (1.0, 1.0, 1.0, 0.11));
                self.surface
                    .stroke_rounded_rect(halo, 12.0, 1.0, (1.0, 1.0, 1.0, 0.26));

                if let Some(bmp) = self.gpu_icons.get(drag_id) {
                    self.surface
                        .draw_bitmap(bmp, rect_f(ix, iy, draw_size, draw_size), 1.0);
                } else {
                    self.surface.fill_rounded_rect(
                        rect_f(ix + 2.0, iy + 2.0, draw_size - 4.0, draw_size - 4.0),
                        9.0,
                        (0.24, 0.26, 0.30, 0.95),
                    );
                }
                if drag_deg.abs() > 0.01 {
                    unsafe {
                        self.surface.dc.SetTransform(&Matrix3x2::identity());
                    }
                }
            }

            // Floating hover tooltip cleanly above the hovered icon (suppressed while a popup is open or dragging)
            if !popup_open && active_drag.is_none() {
                if let Some((ref tip, tip_cx)) = self.hovered_tooltip {
                    let tip_w = (tip.len() as f32 * 7.2 + 22.0).clamp(54.0, 190.0);
                    let tip_x = (tip_cx - tip_w * 0.5).clamp(4.0, self.host_width - tip_w - 4.0);
                    let tip_y = (y0 - 34.0).max(2.0);
                    let tip_r = rect_f(tip_x, tip_y, tip_w, 24.0);
                    self.tooltip_rect = Some(tip_r);
                    if cfg.is_liquid_glass() {
                        self.surface.draw_themed_glass(
                            cfg,
                            SurfaceRole::DenseOverlay,
                            tip_r,
                            8.0,
                            0.92,
                            false,
                        );
                    } else {
                        self.surface
                            .fill_rounded_rect(tip_r, 8.0, (0.06, 0.065, 0.075, 0.92));
                        self.surface
                            .stroke_rounded_rect(tip_r, 8.0, 1.0, (1.0, 1.0, 1.0, 0.15));
                    }
                    self.surface.draw_text_themed(
                        cfg,
                        tip,
                        &self.fmt_tip,
                        tip_r,
                        (0.98, 0.99, 1.0, 1.0),
                    );
                }
            }
        }

        self.surface.end_draw();
    }

    fn draw_hover_pill(&self, cfg: &AppConfig, rect: D2D_RECT_F, radius: f32) {
        if cfg.is_liquid_glass() {
            self.surface
                .fill_rounded_rect(rect, radius, (1.0, 1.0, 1.0, 0.18));
            self.surface
                .stroke_rounded_rect(rect, radius, 0.8, (1.0, 1.0, 1.0, 0.34));
        } else {
            self.surface
                .fill_rounded_rect(rect, radius, (1.0, 1.0, 1.0, 0.10));
        }
    }

    fn is_hovered(&self, r: D2D_RECT_F) -> bool {
        if self.is_dragging() {
            return false;
        }
        self.mouse_pos
            .map(|(x, y)| point_in_rect(x, y, r))
            .unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_from_magnified_slot_does_not_jump_at_threshold_and_reorders_past_midpoint() {
        // Simulated rendered slot centers where slot 2 ("pin:c") is magnified (wider slot)
        let slots = vec![
            ("pin:a".to_string(), 100.0),
            ("pin:b".to_string(), 146.0),
            ("pin:c".to_string(), 202.0), // magnified icon center
            ("pin:d".to_string(), 258.0),
        ];

        // Crossing the 6px drag threshold from center 202 -> 209 stays at index 2 (no spurious jump!)
        assert_eq!(compute_drag_target_index(209.0, &slots), Some(2));
        assert_eq!(compute_drag_target_index(195.0, &slots), Some(2));

        // Crossing past midpoint between slot 2 (202) and slot 3 (258) -> midpoint 230
        assert_eq!(compute_drag_target_index(229.0, &slots), Some(2));
        assert_eq!(compute_drag_target_index(231.0, &slots), Some(3));

        // Crossing past midpoint between slot 2 (202) and slot 1 (146) -> midpoint 174
        assert_eq!(compute_drag_target_index(175.0, &slots), Some(2));
        assert_eq!(compute_drag_target_index(173.0, &slots), Some(1));
    }

    fn dummy_item(id: &str) -> DockAppItem {
        DockAppItem {
            id: id.to_string(),
            name: id.to_string(),
            launch_target: String::new(),
            exe_path: String::new(),
            package_family: None,
            is_pinned: true,
            is_running: false,
            is_active: false,
            hwnds: Vec::new(),
            window_titles: Vec::new(),
            icon: None,
        }
    }

    #[test]
    fn mouse_move_without_left_button_cancels_stale_drag() {
        let items = vec![dummy_item("pin:a"), dummy_item("pin:b")];
        let hits = vec![
            HitZone {
                rect: rect_f(100.0, 20.0, 40.0, 40.0),
                action: DockAction::ActivateApp(0),
                tooltip: None,
            },
            HitZone {
                rect: rect_f(140.0, 20.0, 40.0, 40.0),
                action: DockAction::ActivateApp(1),
                tooltip: None,
            },
        ];
        let slots = vec![("pin:a".to_string(), 120.0), ("pin:b".to_string(), 160.0)];

        let mut ptr = DockPointerState::default();
        assert!(ptr.on_mouse_down(120.0, 40.0, &hits, &items));
        // Move with left button held -> drag becomes active
        let (became_active, _) = ptr.on_mouse_move(130.0, true, &items, &slots, 100.0);
        assert!(became_active);
        assert!(ptr.is_dragging());

        // Move re-entering without MK_LBUTTON -> cancels stale drag immediately
        let (_, reorder) = ptr.on_mouse_move(165.0, false, &items, &slots, 100.0);
        assert!(reorder.is_none());
        assert!(!ptr.is_dragging());
        assert!(!ptr.press_active);
    }

    #[test]
    fn mouse_up_after_cancel_drag_does_not_fire_click() {
        let items = vec![dummy_item("pin:a")];
        let hits = vec![HitZone {
            rect: rect_f(100.0, 20.0, 40.0, 40.0),
            action: DockAction::ActivateApp(0),
            tooltip: None,
        }];

        let mut ptr = DockPointerState::default();
        assert!(ptr.on_mouse_down(120.0, 40.0, &hits, &items));
        assert!(ptr.press_active);

        // External capture loss cancels the press/drag
        ptr.cancel_drag();
        assert!(!ptr.press_active);
        assert!(!ptr.is_dragging());

        // Subsequent mouse up over the icon must NOT synthesize a click/launch
        let (was_drag, act) = ptr.on_mouse_up(Some(DockAction::ActivateApp(0)));
        assert!(!was_drag);
        assert_eq!(act, None);

        // Unmatched mouse up without prior press must also NOT fire a click
        let (was_drag2, act2) = ptr.on_mouse_up(Some(DockAction::ToggleStartMenu));
        assert!(!was_drag2);
        assert_eq!(act2, None);
    }

    #[test]
    fn wiggle_expiry_requests_final_neutral_frame_then_settles() {
        let now = Instant::now();
        let mut wiggles = HashMap::new();
        wiggles.insert("app".to_string(), now);

        // Active wiggle keeps animation running
        assert!(prune_expired_wiggles(
            &mut wiggles,
            now + std::time::Duration::from_millis(100)
        ));
        assert_eq!(wiggles.len(), 1);

        // Expiry tick prunes the entry but still returns true for one final 0-deg frame
        assert!(prune_expired_wiggles(
            &mut wiggles,
            now + std::time::Duration::from_millis(500)
        ));
        assert!(wiggles.is_empty());

        // Subsequent tick has nothing active or pruned and returns false
        assert!(!prune_expired_wiggles(
            &mut wiggles,
            now + std::time::Duration::from_millis(520)
        ));
    }
}

fn prune_expired_wiggles(wiggles: &mut HashMap<String, Instant>, now: Instant) -> bool {
    let had_wiggles = !wiggles.is_empty();
    wiggles.retain(|_, started| {
        now.saturating_duration_since(*started).as_secs_f32() < WIGGLE_DURATION_SECS
    });
    had_wiggles || !wiggles.is_empty()
}
