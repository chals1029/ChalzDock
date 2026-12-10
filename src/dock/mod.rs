use crate::config::{
    AppConfig, DockPosition, DockStackConfig, StackIcon, MAX_DOCK_STACKS,
};
use crate::gfx::dcomp::{
    point_in_rect, rect_f, CompositionSurface, FontWeight, GfxContext, LiquidDropletParams,
    SurfaceRole, TextAlign, ThemeTokens,
};
use crate::gfx::spring::{fisheye_scale, Spring};
use crate::shell::icons::{extract_icon, RawIcon, RECYCLE_BIN_SHELL};
use crate::shell::taskbar::any_maximized_app_on_primary;
use crate::shell::windows::DockAppItem;
use crate::sys::audio::AudioState;
use crate::sys::stats::SystemSnapshot;
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::Path;
use std::time::Instant;
use windows::Win32::Foundation::{HWND, RPC_E_CHANGED_MODE};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Bitmap1, D2D1_BUFFER_PRECISION_8BPC_UNORM, D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED,
    D2D1_COLOR_SPACE_SRGB, D2D1_EXTEND_MODE_CLAMP, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
    D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
    WICDecodeMetadataCacheOnLoad,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};

const DEFAULT_PLATINUM_ACCENT: (f32, f32, f32) = (0.86, 0.91, 1.0);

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
    ToggleStack(usize),
}

#[derive(Debug, Clone, Copy)]
pub struct HoveredAppAnchor {
    pub item_idx: usize,
    pub rect: D2D_RECT_F,
}

const LAUNCH_PRESS_SECS: f32 = 0.075;
const LAUNCH_SURGE_END_SECS: f32 = 0.34;
const LAUNCH_MAX_SECS: f32 = 1.35;
const LAUNCH_RIPPLE_SECS: f32 = 0.55;

#[derive(Debug, Clone)]
struct LaunchAnim {
    #[allow(dead_code)]
    started: Instant,
    elapsed: f32,
    initial_hwnd_count: usize,
    lift: Spring,
    scale: Spring,
    ripple_t: f32,
    accent: (f32, f32, f32),
}

impl LaunchAnim {
    fn new(initial_hwnd_count: usize, accent: (f32, f32, f32)) -> Self {
        let mut lift = Spring::new(0.0, 340.0, 22.0);
        lift.target = -3.0;
        let mut scale = Spring::new(1.0, 420.0, 26.0);
        scale.target = 0.88;
        Self {
            started: Instant::now(),
            elapsed: 0.0,
            initial_hwnd_count,
            lift,
            scale,
            ripple_t: 0.0,
            accent,
        }
    }

    /// Advances the Liquid Lift & Pulse animation by `dt` seconds.
    /// Returns `true` while the animation is still active and should be kept.
    fn step(&mut self, dt: f32, current_hwnd_count: usize) -> bool {
        let dt = dt.clamp(0.001, 0.05);
        self.elapsed += dt;
        self.ripple_t = (self.ripple_t + dt / LAUNCH_RIPPLE_SECS).min(1.0);

        let window_opened = current_hwnd_count > self.initial_hwnd_count;
        if self.elapsed < LAUNCH_PRESS_SECS {
            self.lift.target = -3.0;
            self.scale.target = 0.88;
        } else if !window_opened && self.elapsed < LAUNCH_MAX_SECS {
            if self.elapsed < LAUNCH_SURGE_END_SECS {
                self.lift.target = 16.0;
                self.scale.target = 1.08;
            } else {
                let phase = (self.elapsed - LAUNCH_SURGE_END_SECS) * std::f32::consts::TAU * 1.45;
                let wave = phase.cos();
                self.lift.target = 10.5 + 4.5 * wave;
                self.scale.target = 1.03 + 0.035 * wave.max(0.0);
            }
        } else {
            self.lift.target = 0.0;
            self.scale.target = 1.0;
        }

        self.lift.step(dt);
        self.scale.step(dt);

        let done_timing = self.elapsed >= LAUNCH_MAX_SECS || (window_opened && self.ripple_t >= 1.0);
        !(done_timing && self.lift.is_settled() && self.scale.is_settled())
    }

    #[cfg(test)]
    fn lift_offset(&self, pos: DockPosition) -> (f32, f32) {
        inward_lift_offset(pos, self.lift.value)
    }

    fn scale_factor(&self) -> f32 {
        self.scale.value.clamp(0.75, 1.35)
    }
}

fn trigger_launch_anim_in(
    anims: &mut HashMap<String, LaunchAnim>,
    item_idx: usize,
    items: &[DockAppItem],
    icon_accents: &HashMap<String, (f32, f32, f32)>,
    cfg: &AppConfig,
) {
    if !cfg.launch_animation_enabled {
        return;
    }
    let Some(item) = items.get(item_idx) else {
        return;
    };
    let accent = icon_accents
        .get(&item.id)
        .copied()
        .or_else(|| item.icon.as_ref().map(extract_dominant_accent))
        .unwrap_or(DEFAULT_PLATINUM_ACCENT);
    anims.insert(item.id.clone(), LaunchAnim::new(item.hwnds.len(), accent));
}

fn step_launch_anims(
    anims: &mut HashMap<String, LaunchAnim>,
    dt: f32,
    items: &[DockAppItem],
) -> bool {
    if anims.is_empty() {
        return false;
    }
    anims.retain(|id, anim| {
        let cur_hwnds = items
            .iter()
            .find(|it| &it.id == id)
            .map(|it| it.hwnds.len())
            .unwrap_or(anim.initial_hwnd_count);
        anim.step(dt, cur_hwnds)
    });
    !anims.is_empty()
}

/// Applies smooth cosine fisheye magnification exclusively across the pinned/open app band
/// along all 4 dock edges; utility icons (Folder Stacks, Recycle Bin, etc.) remain stationary.
#[allow(clippy::too_many_arguments)]
fn update_app_fisheye_springs(
    pos: DockPosition,
    dock_rect: D2D_RECT_F,
    apps_start: f32,
    base_slot: f32,
    fisheye_sigma: f32,
    mouse_pos: Option<(f32, f32)>,
    is_hidden: bool,
    dragging: bool,
    cfg: &AppConfig,
    dt: f32,
    icon_springs: &mut [Spring],
) -> bool {
    let vertical = pos.is_vertical();
    let max_scale = if cfg.magnification_enabled && !dragging {
        cfg.magnification_max_scale
    } else {
        1.0
    };
    let apps_end = apps_start + icon_springs.len() as f32 * base_slot;
    let mut animating = false;

    for (i, sp) in icon_springs.iter_mut().enumerate() {
        let target = if dragging || !cfg.magnification_enabled {
            1.0
        } else if let Some((mx, my)) = mouse_pos {
            let in_band = if is_hidden {
                false
            } else {
                match pos {
                    DockPosition::Bottom => {
                        my >= dock_rect.top - 16.0
                            && mx >= apps_start - 12.0
                            && mx <= apps_end + 12.0
                    }
                    DockPosition::Top => {
                        my <= dock_rect.bottom + 16.0
                            && mx >= apps_start - 12.0
                            && mx <= apps_end + 12.0
                    }
                    DockPosition::Left => {
                        mx <= dock_rect.right + 16.0
                            && my >= apps_start - 12.0
                            && my <= apps_end + 12.0
                    }
                    DockPosition::Right => {
                        mx >= dock_rect.left - 16.0
                            && my >= apps_start - 12.0
                            && my <= apps_end + 12.0
                    }
                }
            };
            if in_band {
                let coord = if vertical { my } else { mx };
                let center = apps_start + (i as f32 + 0.5) * base_slot;
                fisheye_scale(coord - center, fisheye_sigma, max_scale)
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

    animating
}

fn hovered_running_app_from_hits(
    hits: &[HitZone],
    mouse_pos: Option<(f32, f32)>,
    dragging: bool,
    items: &[DockAppItem],
) -> Option<HoveredAppAnchor> {
    if dragging {
        return None;
    }
    let (mx, my) = mouse_pos?;
    for z in hits {
        if let DockAction::ActivateApp(idx) = z.action {
            if point_in_rect(mx, my, z.rect)
                && items
                    .get(idx)
                    .is_some_and(|it| it.is_running && !it.hwnds.is_empty())
            {
                return Some(HoveredAppAnchor {
                    item_idx: idx,
                    rect: z.visual_rect,
                });
            }
        }
    }
    None
}

fn stack_anchor_rect_from_hits(hits: &[HitZone], stack_idx: usize) -> Option<D2D_RECT_F> {
    hits.iter()
        .find(|z| z.action == DockAction::ToggleStack(stack_idx))
        .map(|z| z.visual_rect)
}

const HORIZ_STACK_SLOT: f32 = 36.0;
const VERT_STACK_SLOT: f32 = 34.0;
const STACK_STRIP_GAP: f32 = 4.0;

fn compute_stack_strip_len(stack_count: usize, vertical: bool) -> f32 {
    let n = stack_count.min(MAX_DOCK_STACKS);
    if n == 0 {
        return 0.0;
    }
    let slot = if vertical {
        VERT_STACK_SLOT
    } else {
        HORIZ_STACK_SLOT
    };
    STACK_STRIP_GAP + n as f32 * slot
}

#[allow(clippy::too_many_arguments)]
fn build_stack_hit_zones(
    stacks: &[DockStackConfig],
    vertical: bool,
    strip_start: f32,
    cross_center: f32,
    util_max_cross: f32,
    hit_cross_start: f32,
    hit_cross_span: f32,
    slot_step: f32,
) -> Vec<HitZone> {
    let mut out = Vec::with_capacity(stacks.len().min(MAX_DOCK_STACKS));
    let mut cursor = strip_start;
    let step = slot_step.max(12.0);
    for (idx, stack) in stacks.iter().take(MAX_DOCK_STACKS).enumerate() {
        let tip = if stack.name.trim().is_empty() {
            "Folder".to_string()
        } else {
            stack.name.clone()
        };
        let resolved_icon = stack.icon.resolve_for_folder(&stack.name, &stack.path);
        let accent = stack.color.accent_rgb(resolved_icon);
        if vertical {
            let w = util_max_cross.min(34.0);
            let visual_h = (step - 2.0).max(12.0);
            let visual_rect = rect_f(
                cross_center - w * 0.5,
                cursor + (step - visual_h) * 0.5,
                w,
                visual_h,
            );
            let hit = rect_f(hit_cross_start, cursor, hit_cross_span, step);
            out.push(HitZone {
                rect: hit,
                visual_rect,
                action: DockAction::ToggleStack(idx),
                accent,
                tooltip: Some(tip),
            });
            cursor += step;
        } else {
            let h = util_max_cross.min(34.0);
            let visual_w = (step - 2.0).max(12.0);
            let visual_rect = rect_f(
                cursor + (step - visual_w) * 0.5,
                cross_center - h * 0.5,
                visual_w,
                h,
            );
            let hit = rect_f(cursor, hit_cross_start, step, hit_cross_span);
            out.push(HitZone {
                rect: hit,
                visual_rect,
                action: DockAction::ToggleStack(idx),
                accent,
                tooltip: Some(tip),
            });
            cursor += step;
        }
    }
    out
}

#[derive(Debug, Clone, Copy)]
struct VerticalDockBudget {
    app_slot: f32,
    app_icon_base: f32,
    mag_gain: f32,
    stack_slot: f32,
    stack_gap: f32,
    stack_icon_base: f32,
    stacks_total_h: f32,
    avail_apps_h: f32,
}

/// Budgets vertical dock app slots and pinned folder stack slots proportionally together
/// against the available vertical space (`max_dock_h - fixed_non_item_h`) so utility controls
/// (Start, Search, Control Center, Stats, Clock, Tray, Recycle Bin) never clip on short/scaled displays.
fn compute_vertical_dock_budget(
    item_count: usize,
    stack_count: usize,
    avail_items_h: f32,
    dock_w: f32,
) -> VerticalDockBudget {
    let n_apps = item_count as f32;
    let n_stacks = stack_count.min(MAX_DOCK_STACKS) as f32;
    let ideal_app = 40.0_f32;
    let ideal_stack = VERT_STACK_SLOT;
    let ideal_gap = if n_stacks > 0.0 { STACK_STRIP_GAP } else { 0.0 };
    let ideal_total = n_apps * ideal_app + ideal_gap + n_stacks * ideal_stack;

    let avail = avail_items_h.max(0.0);
    let (app_slot, stack_slot, stack_gap) = if ideal_total <= avail || ideal_total <= 0.0 {
        (ideal_app, ideal_stack, ideal_gap)
    } else {
        let ratio = (avail / ideal_total).clamp(0.0, 1.0);
        let gap = ideal_gap * ratio;
        let remaining = (avail - gap).max(0.0);
        let weighted = n_apps * ideal_app + n_stacks * ideal_stack;
        let slot_ratio = if weighted > 0.0 {
            (remaining / weighted).clamp(0.0, 1.0)
        } else {
            1.0
        };
        (
            (ideal_app * slot_ratio).max(1.0),
            (ideal_stack * slot_ratio).max(1.0),
            gap,
        )
    };

    let max_app_icon = (dock_w - 10.0).clamp(16.0, 32.0);
    let app_icon_base = (app_slot - 8.0).clamp(12.0, max_app_icon).min(app_slot);
    let max_stack_icon = (dock_w - 14.0).clamp(14.0, 28.0);
    let stack_icon_base = (stack_slot - 6.0).clamp(12.0, max_stack_icon).min(stack_slot);
    let shrink_ratio = (app_slot / ideal_app).clamp(0.45, 1.0);
    let mag_gain = 26.0 * shrink_ratio;
    let stacks_total_h = if n_stacks > 0.0 {
        stack_gap + n_stacks * stack_slot
    } else {
        0.0
    };
    let avail_apps_h = (avail - stacks_total_h).max(0.0);

    VerticalDockBudget {
        app_slot,
        app_icon_base,
        mag_gain,
        stack_slot,
        stack_gap,
        stack_icon_base,
        stacks_total_h,
        avail_apps_h,
    }
}

struct HitZone {
    rect: D2D_RECT_F,
    visual_rect: D2D_RECT_F,
    action: DockAction,
    accent: (f32, f32, f32),
    #[allow(dead_code)]
    tooltip: Option<String>,
}

struct DragState {
    id: String,
    press_x: f32,
    press_y: f32,
    grab_offset: f32,
    drag_pos: f32,
    vertical: bool,
    pinned_index: usize,
    active: bool,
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
        vertical: bool,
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
                            let center = if vertical {
                                (z.rect.top + z.rect.bottom) * 0.5
                            } else {
                                (z.rect.left + z.rect.right) * 0.5
                            };
                            let coord = if vertical { y } else { x };
                            let pinned_idx = items
                                .iter()
                                .take(idx)
                                .filter(|it| it.is_pinned)
                                .count();
                            self.drag = Some(DragState {
                                id: item.id.clone(),
                                press_x: x,
                                press_y: y,
                                grab_offset: coord - center,
                                drag_pos: center,
                                vertical,
                                pinned_index: pinned_idx,
                                active: false,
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
        y: f32,
        left_down: bool,
        items: &[DockAppItem],
        pinned_slot_centers: &[(String, f32)],
        strip_start: f32,
        base_slot: f32,
    ) -> (bool, Option<(String, usize)>) {
        if (self.press_active || self.drag.is_some()) && !left_down {
            self.cancel_drag();
            return (false, None);
        }

        let pinned_count = items.iter().filter(|it| it.is_pinned).count();
        let slot_step = base_slot.max(18.0);
        let Some(drag) = self.drag.as_mut() else {
            return (false, None);
        };

        let coord = if drag.vertical { y } else { x };
        let press_coord = if drag.vertical {
            drag.press_y
        } else {
            drag.press_x
        };

        let mut became_active = false;
        if !drag.active {
            if (coord - press_coord).abs() < 6.0 {
                return (false, None);
            }
            drag.active = true;
            became_active = true;
        }

        let use_rendered_slots = pinned_slot_centers.len() == pinned_count && pinned_count > 0;
        let (min_pos, max_pos) = if use_rendered_slots {
            (
                pinned_slot_centers
                    .first()
                    .map(|(_, c)| *c)
                    .unwrap_or(strip_start + slot_step * 0.5),
                pinned_slot_centers
                    .last()
                    .map(|(_, c)| *c)
                    .unwrap_or(strip_start + slot_step * 0.5),
            )
        } else {
            (
                strip_start + slot_step * 0.5,
                strip_start + (pinned_count.saturating_sub(1) as f32 + 0.5) * slot_step,
            )
        };

        let raw_pos = coord - drag.grab_offset;
        drag.drag_pos = if pinned_count <= 1 || raw_pos < min_pos {
            min_pos + rubberband(raw_pos - min_pos, slot_step)
        } else if raw_pos > max_pos {
            max_pos + rubberband(raw_pos - max_pos, slot_step)
        } else {
            raw_pos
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
            compute_drag_target_index(drag.drag_pos, pinned_slot_centers).unwrap_or(cur_idx)
        } else {
            let rel = ((drag.drag_pos - strip_start) / slot_step).floor() as isize;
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

/// Computes the target pinned index by matching `drag_pos` against the actual rendered
/// slot centers (handling magnified widths/heights cleanly without jumping on drag activation).
fn compute_drag_target_index(drag_pos: f32, pinned_slots: &[(String, f32)]) -> Option<usize> {
    if pinned_slots.is_empty() {
        return None;
    }
    pinned_slots
        .iter()
        .enumerate()
        .min_by(|(_, (_, a)), (_, (_, b))| (drag_pos - a).abs().total_cmp(&(drag_pos - b).abs()))
        .map(|(i, _)| i)
}

/// Computes adaptive `(base_slot, icon_base, mag_slot_gain)` along the Dock's primary axis,
/// smoothly shrinking slot spacing when many apps are pinned on shorter screens so nothing clips.
fn compute_app_slot_metrics(
    item_count: usize,
    avail_apps_len: f32,
    dock_thickness: f32,
    vertical: bool,
) -> (f32, f32, f32) {
    let ideal_slot = 40.0_f32;
    let base_slot = if item_count > 0 && (item_count as f32 * ideal_slot) > avail_apps_len {
        (avail_apps_len / item_count as f32).clamp(22.0, ideal_slot)
    } else {
        ideal_slot
    };
    let max_icon = if vertical {
        (dock_thickness - 10.0).clamp(22.0, 32.0)
    } else {
        32.0
    };
    let icon_base = (base_slot - 8.0).clamp(18.0, max_icon);
    let shrink_ratio = (base_slot / ideal_slot).clamp(0.45, 1.0);
    let mag_slot_gain = 26.0 * shrink_ratio;
    (base_slot, icon_base, mag_slot_gain)
}

/// Computes the Dock glass capsule rect inside the host window for any of the 4 screen edges.
fn compute_dock_capsule_rect(
    pos: DockPosition,
    host_w: f32,
    host_h: f32,
    dock_len: f32,
    dock_thickness: f32,
    gap: f32,
    hide_progress: f32,
) -> D2D_RECT_F {
    let slide = hide_progress * (dock_thickness + gap + 20.0);
    match pos {
        DockPosition::Bottom => {
            let x0 = ((host_w - dock_len) * 0.5).max(8.0);
            let y0 = host_h - dock_thickness - gap + slide;
            rect_f(x0, y0, dock_len, dock_thickness)
        }
        DockPosition::Top => {
            let x0 = ((host_w - dock_len) * 0.5).max(8.0);
            let y0 = gap - slide;
            rect_f(x0, y0, dock_len, dock_thickness)
        }
        DockPosition::Left => {
            let x0 = gap - slide;
            let y0 = ((host_h - dock_len) * 0.5).max(8.0);
            rect_f(x0, y0, dock_thickness, dock_len)
        }
        DockPosition::Right => {
            let x0 = host_w - dock_thickness - gap + slide;
            let y0 = ((host_h - dock_len) * 0.5).max(8.0);
            rect_f(x0, y0, dock_thickness, dock_len)
        }
    }
}

/// Computes inward icon lift `(dx, dy)` pointing away from the active screen edge.
fn inward_lift_offset(pos: DockPosition, lift: f32) -> (f32, f32) {
    match pos {
        DockPosition::Bottom => (0.0, -lift),
        DockPosition::Top => (0.0, lift),
        DockPosition::Left => (lift, 0.0),
        DockPosition::Right => (-lift, 0.0),
    }
}

/// Splits a clock string like `"12:34 AM"` into `("12:34", Some("AM"))` for crisp 2-line side docks.
fn split_clock_lines(clock_text: &str) -> (&str, Option<&str>) {
    let trimmed = clock_text.trim();
    if let Some((time, suffix)) = trimmed.split_once(' ') {
        (time, Some(suffix.trim()).filter(|s| !s.is_empty()))
    } else {
        (trimmed, None)
    }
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
    launch_anims: HashMap<String, LaunchAnim>,
    droplet_x: Spring,
    droplet_y: Spring,
    droplet_w: Spring,
    droplet_h: Spring,
    droplet_alpha: Spring,
    droplet_press: Spring,
    droplet_color: [Spring; 3],
    droplet_initialized: bool,
    gpu_icons: HashMap<String, ID2D1Bitmap1>,
    icon_accents: HashMap<String, (f32, f32, f32)>,
    stack_custom_icons: CustomIconCache<ID2D1Bitmap1>,
    recycle_bmp: Option<ID2D1Bitmap1>,
    recycle_accent: (f32, f32, f32),
    hits: Vec<HitZone>,
    hovered_tooltip: Option<(String, f32, f32, f32)>,
    pub tooltip_rect: Option<D2D_RECT_F>,
    apps_start_axis: f32,
    current_base_slot: f32,
    pinned_slot_centers: Vec<(String, f32)>,
    pointer: DockPointerState,
    fmt_label: IDWriteTextFormat,
    fmt_value: IDWriteTextFormat,
    fmt_clock: IDWriteTextFormat,
    fmt_side_stat: IDWriteTextFormat,
    fmt_side_clock_top: IDWriteTextFormat,
    fmt_side_clock_sub: IDWriteTextFormat,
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
        let recycle_raw = extract_icon(RECYCLE_BIN_SHELL, 64);
        let recycle_accent = recycle_raw
            .as_ref()
            .map(extract_dominant_accent)
            .unwrap_or(DEFAULT_PLATINUM_ACCENT);
        let recycle_bmp = recycle_raw.and_then(|raw| {
            gfx.load_bitmap_from_bgra(&surface.dc, raw.width, raw.height, &raw.bgra)
                .ok()
        });

        Ok(Self {
            fmt_label: gfx.create_text_format(9.5, FontWeight::SemiBold, TextAlign::Left, false)?,
            fmt_value: gfx.create_text_format(12.0, FontWeight::SemiBold, TextAlign::Left, false)?,
            fmt_clock: gfx.create_text_format(
                13.0,
                FontWeight::SemiBold,
                TextAlign::Center,
                false,
            )?,
            fmt_side_stat: gfx.create_text_format(
                9.2,
                FontWeight::SemiBold,
                TextAlign::Center,
                false,
            )?,
            fmt_side_clock_top: gfx.create_text_format(
                11.0,
                FontWeight::SemiBold,
                TextAlign::Center,
                false,
            )?,
            fmt_side_clock_sub: gfx.create_text_format(
                8.5,
                FontWeight::SemiBold,
                TextAlign::Center,
                false,
            )?,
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
            launch_anims: HashMap::new(),
            droplet_x: Spring::liquid_droplet(0.0),
            droplet_y: Spring::liquid_droplet(0.0),
            droplet_w: Spring::liquid_droplet(36.0),
            droplet_h: Spring::liquid_droplet(36.0),
            droplet_alpha: Spring::liquid_morph(0.0),
            droplet_press: Spring::liquid_thumb(0.0),
            droplet_color: [
                Spring::liquid_morph(DEFAULT_PLATINUM_ACCENT.0),
                Spring::liquid_morph(DEFAULT_PLATINUM_ACCENT.1),
                Spring::liquid_morph(DEFAULT_PLATINUM_ACCENT.2),
            ],
            droplet_initialized: false,
            gpu_icons: HashMap::new(),
            icon_accents: HashMap::new(),
            stack_custom_icons: CustomIconCache::default(),
            recycle_bmp,
            recycle_accent,
            hits: Vec::new(),
            hovered_tooltip: None,
            tooltip_rect: None,
            apps_start_axis: 0.0,
            current_base_slot: 40.0,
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

    /// Resets transient hover, drag, and droplet spring state when the Dock moves to a new edge
    /// so the droplet and magnification snap cleanly to the new orientation axis.
    pub fn reset_for_edge_change(&mut self) {
        self.mouse_pos = None;
        self.hover_leave_at = None;
        self.droplet_initialized = false;
        self.droplet_alpha.snap(0.0);
        self.droplet_press.snap(0.0);
        self.pointer.cancel_drag();
        self.hovered_tooltip = None;
        self.tooltip_rect = None;
        self.hits.clear();
        self.pinned_slot_centers.clear();
        self.apps_start_axis = 0.0;
        self.current_base_slot = 40.0;
        for sp in &mut self.icon_springs {
            sp.snap(1.0);
        }
        self.launch_anims.clear();
    }

    pub fn trigger_launch_anim(
        &mut self,
        item_idx: usize,
        items: &[DockAppItem],
        cfg: &AppConfig,
    ) {
        trigger_launch_anim_in(
            &mut self.launch_anims,
            item_idx,
            items,
            &self.icon_accents,
            cfg,
        );
    }

    pub fn is_animating(&self) -> bool {
        if !self.launch_anims.is_empty() || self.is_dragging() {
            return true;
        }
        if !self.hide_spring.is_settled()
            || !self.droplet_alpha.is_settled()
            || !self.droplet_press.is_settled()
        {
            return true;
        }
        if self.droplet_alpha.value > 0.004
            && (!self.droplet_x.is_settled()
                || !self.droplet_y.is_settled()
                || !self.droplet_w.is_settled()
                || !self.droplet_h.is_settled()
                || self.droplet_color.iter().any(|c| !c.is_settled()))
        {
            return true;
        }
        self.icon_springs.iter().any(|s| !s.is_settled())
    }

    pub fn hovered_running_app(&self, items: &[DockAppItem]) -> Option<HoveredAppAnchor> {
        if self.is_hidden {
            return None;
        }
        hovered_running_app_from_hits(&self.hits, self.mouse_pos, self.is_dragging(), items)
    }

    pub fn stack_anchor_rect(&self, stack_idx: usize) -> Option<D2D_RECT_F> {
        stack_anchor_rect_from_hits(&self.hits, stack_idx)
    }

    pub fn is_dragging(&self) -> bool {
        self.pointer.is_dragging()
    }

    pub fn on_mouse_down(
        &mut self,
        x: f32,
        y: f32,
        vertical: bool,
        items: &[DockAppItem],
    ) -> bool {
        if self.hits.iter().any(|z| point_in_rect(x, y, z.rect)) {
            self.droplet_press.target = 1.0;
        }
        self.pointer.on_mouse_down(x, y, vertical, &self.hits, items)
    }

    pub fn on_mouse_move(
        &mut self,
        x: f32,
        y: f32,
        left_down: bool,
        items: &[DockAppItem],
    ) -> Option<(String, usize)> {
        self.set_mouse(Some((x, y)));
        let strip_start = if self.apps_start_axis > 0.0 {
            self.apps_start_axis
        } else {
            self.dock_rect.left + 100.0
        };
        let (became_active, reorder) = self.pointer.on_mouse_move(
            x,
            y,
            left_down,
            items,
            &self.pinned_slot_centers,
            strip_start,
            self.current_base_slot,
        );
        if became_active {
            self.hovered_tooltip = None;
            self.tooltip_rect = None;
        }
        reorder
    }

    pub fn cancel_drag(&mut self) {
        self.droplet_press.target = 0.0;
        self.pointer.cancel_drag();
    }

    pub fn on_mouse_up(&mut self, x: f32, y: f32) -> (bool, Option<DockAction>) {
        self.droplet_press.target = 0.0;
        let click_hit = self.click(x, y);
        self.pointer.on_mouse_up(click_hit)
    }

    pub fn trigger_droplet_pulse(&mut self, cfg: &AppConfig) {
        if cfg.liquid_lens_enabled {
            self.droplet_press.velocity -= 4.5;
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

    pub fn hit_center(&self, target: DockAction) -> Option<(f32, f32)> {
        self.hits.iter().find(|z| z.action == target).map(|z| {
            (
                (z.visual_rect.left + z.visual_rect.right) * 0.5,
                (z.visual_rect.top + z.visual_rect.bottom) * 0.5,
            )
        })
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
        if !self.icon_accents.contains_key(id) {
            if let Some(r) = raw {
                self.icon_accents
                    .insert(id.to_string(), extract_dominant_accent(r));
            }
        }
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

    /// Uploads pre-decoded custom stack icon pixels onto the GPU without performing any disk or Shell I/O.
    /// Passing `None` (or invalid pixels) removes any cached bitmap for `path` instead of caching a sticky `None`.
    pub fn set_stack_custom_icon_pixels(
        &mut self,
        gfx: &GfxContext,
        path: &str,
        icon: Option<RawIcon>,
    ) {
        let key = path.trim();
        if key.is_empty() {
            return;
        }
        let bmp = icon.and_then(|raw| {
            if !is_valid_raw_icon(&raw, MAX_CUSTOM_ICO_DIM) {
                return None;
            }
            gfx.load_bitmap_from_bgra(&self.surface.dc, raw.width, raw.height, &raw.bgra)
                .ok()
        });
        self.stack_custom_icons.set(key, bmp);
    }

    /// Explicitly removes any cached GPU bitmap for `path` so reselected or replaced files refresh immediately.
    pub fn invalidate_stack_custom_icon(&mut self, path: &str) {
        self.stack_custom_icons.invalidate(path);
    }

    /// Clears all cached custom stack icon bitmaps (e.g. on ResetDefaults).
    pub fn clear_stack_custom_icons(&mut self) {
        self.stack_custom_icons.clear();
    }

    /// Returns whether a GPU bitmap is already cached for `path`.
    pub fn has_stack_custom_icon(&self, path: &str) -> bool {
        self.stack_custom_icons.contains(path)
    }

    fn prune_stack_custom_icons(&mut self, stacks: &[DockStackConfig]) {
        if self.stack_custom_icons.len() > 16 {
            let active_paths: HashSet<&str> = stacks
                .iter()
                .take(MAX_DOCK_STACKS)
                .filter_map(|s| s.custom_icon_path.as_deref())
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .collect();
            self.stack_custom_icons.retain_active(&active_paths);
        }
    }

    /// Advances springs & auto-hide state; returns true if another frame should render.
    pub fn tick(
        &mut self,
        dt: f32,
        cfg: &AppConfig,
        items: &[DockAppItem],
        cursor_at_dock_edge: bool,
        popup_open: bool,
        suppressed_fullscreen: bool,
    ) -> bool {
        let mut animating = false;
        let pos = cfg.dock_position;
        let vertical = pos.is_vertical();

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
                    && !cursor_at_dock_edge
                    && self
                        .hover_leave_at
                        .map(|t| t.elapsed().as_millis() >= 380)
                        .unwrap_or(true)));

        self.is_hidden = want_hide;
        self.hide_spring.target = if want_hide { 1.0 } else { 0.0 };
        if self.hide_spring.step(dt) {
            animating = true;
        }

        // Compute fisheye spring targets from rest centers (immune to edge wobble) along X or Y
        let base_slot = self.current_base_slot.max(22.0);
        let apps_start = if self.apps_start_axis > 0.0 {
            self.apps_start_axis
        } else if vertical {
            self.dock_rect.top + 88.0
        } else {
            self.dock_rect.left + 100.0
        };
        let fisheye_sigma = (86.0 * (base_slot / 40.0).clamp(0.65, 1.0)).max(54.0);

        if update_app_fisheye_springs(
            pos,
            self.dock_rect,
            apps_start,
            base_slot,
            fisheye_sigma,
            self.mouse_pos,
            self.is_hidden,
            dragging,
            cfg,
            dt,
            &mut self.icon_springs,
        ) {
            animating = true;
        }

        // Liquid Lift & Pulse app-opening animations (auto-removes settled entries for 0% idle GPU)
        if !cfg.launch_animation_enabled {
            self.launch_anims.clear();
        } else if step_launch_anims(&mut self.launch_anims, dt, items) {
            animating = true;
        }

        // Liquid Glass Hover Droplet spring physics (glides along X on Bottom/Top or Y on Left/Right)
        let hovered_target = if cfg.liquid_lens_enabled && !dragging && !self.is_hidden {
            self.mouse_pos.and_then(|(mx, my)| {
                self.hits.iter().find_map(|z| {
                    if point_in_rect(mx, my, z.rect) {
                        Some(droplet_target_for_zone(z, cfg.dock_height, vertical))
                    } else {
                        None
                    }
                })
            })
        } else {
            None
        };

        if let Some((tx, ty, tw, th, (ar, ag, ab))) = hovered_target {
            if !self.droplet_initialized {
                self.droplet_x.snap(tx);
                self.droplet_y.snap(ty);
                self.droplet_w.snap(tw);
                self.droplet_h.snap(th);
                self.droplet_color[0].snap(ar);
                self.droplet_color[1].snap(ag);
                self.droplet_color[2].snap(ab);
                self.droplet_initialized = true;
            } else {
                self.droplet_x.target = tx;
                self.droplet_y.target = ty;
                self.droplet_w.target = tw;
                self.droplet_h.target = th;
                self.droplet_color[0].target = ar;
                self.droplet_color[1].target = ag;
                self.droplet_color[2].target = ab;
            }
            self.droplet_alpha.target = 1.0;
        } else {
            self.droplet_alpha.target = 0.0;
            self.droplet_press.target = 0.0;
        }

        if self.droplet_alpha.step(dt) {
            animating = true;
        }
        if self.droplet_press.step(dt) {
            animating = true;
        }
        if self.droplet_alpha.value > 0.004 || self.droplet_alpha.target > 0.004 {
            if self.droplet_x.step(dt) {
                animating = true;
            }
            if self.droplet_y.step(dt) {
                animating = true;
            }
            if self.droplet_w.step(dt) {
                animating = true;
            }
            if self.droplet_h.step(dt) {
                animating = true;
            }
            for c in &mut self.droplet_color {
                if c.step(dt) {
                    animating = true;
                }
            }
        } else if self.droplet_alpha.target <= 0.0 {
            self.droplet_initialized = false;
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
        self.prune_stack_custom_icons(&cfg.dock_stacks);

        if cfg.dock_position.is_vertical() {
            self.render_vertical(cfg, items, audio, stats, popup_open);
        } else {
            self.render_horizontal(cfg, items, audio, stats, popup_open);
        }
    }

    fn render_horizontal(
        &mut self,
        cfg: &AppConfig,
        items: &[DockAppItem],
        audio: AudioState,
        stats: &SystemSnapshot,
        popup_open: bool,
    ) {
        let pos = cfg.dock_position;
        let dock_h = cfg.dock_height;
        let left_controls_w = 88.0f32; // Start + Search + divider
        let audio_w = 44.0f32;
        let stats_w = 113.0f32;
        let clock_w = 96.0f32;
        let right_controls_w = 78.0f32; // divider + tray + recycle bin
        let stacks_w = compute_stack_strip_len(cfg.dock_stacks.len(), false);
        let pad_x = 12.0f32;
        let fixed_w = pad_x * 2.0
            + left_controls_w
            + 8.0
            + audio_w
            + stats_w
            + clock_w
            + right_controls_w
            + stacks_w;
        let avail_apps_w = (self.host_width - 16.0 - fixed_w).max(60.0);
        let (base_slot, icon_base, mag_gain) =
            compute_app_slot_metrics(items.len(), avail_apps_w, dock_h, false);
        self.current_base_slot = base_slot;

        // Calculate live slot widths (so dock sides glide smoothly in exact lockstep with icons!)
        let mut slot_widths: Vec<f32> = Vec::with_capacity(items.len());
        let mut apps_total_w = 0.0f32;
        let mut extra_w = 0.0f32;
        for i in 0..items.len() {
            let sc = self.icon_springs.get(i).map(|s| s.value).unwrap_or(1.0);
            let grow = (sc - 1.0) * mag_gain;
            extra_w += grow;
            slot_widths.push(base_slot + grow);
            apps_total_w += base_slot + grow;
        }
        // Keep magnified horizontal dock strictly inside monitor bounds on very crowded docks
        if apps_total_w > avail_apps_w && extra_w > 0.5 {
            let rest_w = items.len() as f32 * base_slot;
            let allowed_extra = (avail_apps_w - rest_w).max(0.0);
            let scale = (allowed_extra / extra_w).clamp(0.0, 1.0);
            apps_total_w = 0.0;
            for w in &mut slot_widths {
                *w = base_slot + (*w - base_slot) * scale;
                apps_total_w += *w;
            }
        }

        let total_w = fixed_w + apps_total_w;
        self.dock_rect = compute_dock_capsule_rect(
            pos,
            self.host_width,
            self.host_height,
            total_w,
            dock_h,
            cfg.dock_bottom_gap,
            self.hide_spring.value,
        );
        let x0 = self.dock_rect.left;
        let y0 = self.dock_rect.top;

        self.hits.clear();
        self.hovered_tooltip = None;
        self.tooltip_rect = None;

        self.surface.begin_draw();

        if self.hide_spring.value < 0.99 {
            let tokens = ThemeTokens::from_config(cfg);
            let is_liquid = cfg.is_liquid_glass();
            self.draw_capsule_and_droplet(cfg, false);

            let mut cx = x0 + pad_x;
            let mid_y = y0 + dock_h * 0.5;
            let util_max_h = (dock_h - 10.0).clamp(28.0, 36.0);
            let is_top = pos.is_top();
            let hit_y_top = if is_top { 0.0 } else { y0 };
            let hit_y_h = if is_top {
                y0 + dock_h
            } else {
                self.host_height - y0
            };

            // 1. Windows Start button
            let start_h = util_max_h.min(36.0);
            let start_rect = rect_f(cx, mid_y - start_h * 0.5, 36.0, start_h);
            let start_hit = rect_f(cx - 4.0, hit_y_top, 42.0, hit_y_h);
            if self.is_hovered(start_hit) {
                if !cfg.liquid_lens_enabled {
                    self.draw_hover_pill(cfg, start_rect, 9.0);
                }
                self.hovered_tooltip = Some(("Start".into(), start_rect.left + 18.0, mid_y, 0.0));
            }
            self.draw_start_glyph(start_rect.left + 18.0, mid_y);
            self.hits.push(HitZone {
                rect: start_hit,
                visual_rect: start_rect,
                action: DockAction::ToggleStartMenu,
                accent: (0.18, 0.62, 1.0),
                tooltip: Some("Start".into()),
            });
            cx += 38.0;

            // 2. Search button
            let search_h = util_max_h.min(34.0);
            let search_rect = rect_f(cx, mid_y - search_h * 0.5, 34.0, search_h);
            let search_hit = rect_f(cx, hit_y_top, 38.0, hit_y_h);
            if self.is_hovered(search_hit) {
                if !cfg.liquid_lens_enabled {
                    self.draw_hover_pill(cfg, search_rect, 9.0);
                }
                self.hovered_tooltip =
                    Some(("Search (Alt+Space)".into(), search_rect.left + 17.0, mid_y, 0.0));
            }
            let glyph_col = if is_liquid {
                (1.0, 1.0, 1.0, 0.96)
            } else {
                (0.94, 0.95, 0.97, 0.92)
            };
            self.draw_search_glyph(search_rect.left + 17.0, mid_y, glyph_col);
            self.hits.push(HitZone {
                rect: search_hit,
                visual_rect: search_rect,
                action: DockAction::ToggleSpotlight,
                accent: DEFAULT_PLATINUM_ACCENT,
                tooltip: Some("Search".into()),
            });
            cx += 38.0;

            // Hairline divider
            let div_col = if is_liquid {
                (1.0, 1.0, 1.0, 0.28)
            } else {
                (1.0, 1.0, 1.0, 0.18)
            };
            self.surface
                .draw_line(cx + 4.0, y0 + 13.0, cx + 4.0, y0 + dock_h - 13.0, 1.0, div_col);
            cx += 12.0;

            self.apps_start_axis = cx;
            self.pinned_slot_centers.clear();
            let active_drag: Option<(String, f32)> = self
                .pointer
                .drag
                .as_ref()
                .filter(|d| d.active && !d.vertical)
                .map(|d| (d.id.clone(), d.drag_pos));

            // 3. Pinned + Running Apps with smooth fisheye magnification & inward lift
            for (i, item) in items.iter().enumerate() {
                let sw = slot_widths[i];
                if item.is_pinned {
                    self.pinned_slot_centers.push((item.id.clone(), cx + sw * 0.5));
                }
                let sc = self.icon_springs.get(i).map(|s| s.value).unwrap_or(1.0);
                let launch = self.launch_anims.get(&item.id);
                let launch_scale = launch.map(|a| a.scale_factor()).unwrap_or(1.0);
                let launch_lift = launch.map(|a| a.lift.value).unwrap_or(0.0);
                let draw_size = icon_base * sc * launch_scale;
                let lift = (sc - 1.0) * 20.0 + launch_lift;
                let (lift_dx, lift_dy) = inward_lift_offset(pos, lift);
                let base_bias_y = if is_top { 1.0 } else { -1.0 };
                let slot_cx = cx + sw * 0.5;
                let slot_cy = mid_y + base_bias_y;
                let ix = slot_cx - draw_size * 0.5 + lift_dx;
                let iy = slot_cy - draw_size * 0.5 + lift_dy;

                let hit = if is_top {
                    rect_f(cx, 0.0, sw, y0 + dock_h + 14.0)
                } else {
                    rect_f(cx, y0 - 14.0, sw, self.host_height - (y0 - 14.0))
                };
                let is_dragged_slot = active_drag
                    .as_ref()
                    .map(|(did, _)| did == &item.id)
                    .unwrap_or(false);

                if is_dragged_slot {
                    let slot_r = rect_f(
                        cx + (sw - icon_base) * 0.5,
                        mid_y - icon_base * 0.5 + base_bias_y,
                        icon_base,
                        icon_base,
                    );
                    self.surface
                        .fill_rounded_rect(slot_r, 9.0, (1.0, 1.0, 1.0, 0.06));
                    self.surface
                        .stroke_rounded_rect(slot_r, 9.0, 1.0, (1.0, 1.0, 1.0, 0.18));
                } else {
                    if self.is_hovered(hit) {
                        let protrusion = if is_top {
                            ((iy + draw_size) - self.dock_rect.bottom).max(0.0)
                        } else {
                            (self.dock_rect.top - iy).max(0.0)
                        };
                        self.hovered_tooltip =
                            Some((item.name.clone(), cx + sw * 0.5, mid_y, protrusion));
                    }

                    if let Some(anim) = launch {
                        self.draw_launch_fx(
                            slot_cx,
                            slot_cy,
                            pos,
                            icon_base,
                            anim,
                            is_liquid,
                        );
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

                    if item.is_running {
                        let dot_a = if is_liquid {
                            if item.is_active { 1.0 } else { 0.72 }
                        } else if item.is_active {
                            0.96
                        } else {
                            0.54
                        };
                        let dot_y = if is_top {
                            y0 + 2.3
                        } else {
                            y0 + dock_h - 5.5
                        };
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

                let drop_w = (icon_base + 8.0).min(sw - 2.0).max(26.0);
                let drop_h = (dock_h - 6.0).max(32.0);
                let app_visual_rect = rect_f(
                    cx + (sw - drop_w) * 0.5,
                    mid_y - drop_h * 0.5,
                    drop_w,
                    drop_h,
                );
                let app_accent = self
                    .icon_accents
                    .get(&item.id)
                    .copied()
                    .unwrap_or(DEFAULT_PLATINUM_ACCENT);
                self.hits.push(HitZone {
                    rect: hit,
                    visual_rect: app_visual_rect,
                    action: DockAction::ActivateApp(i),
                    accent: app_accent,
                    tooltip: Some(item.name.clone()),
                });
                cx += sw;
            }

            cx += 8.0;

            // 4. Icon-only Control Center button
            let audio_h = util_max_h.min(34.0);
            let audio_rect = rect_f(cx - 1.0, mid_y - audio_h * 0.5, 34.0, audio_h);
            let audio_hit = rect_f(cx - 2.0, hit_y_top, 38.0, hit_y_h);
            let vol_pct = (audio.volume * 100.0).round() as i32;
            if self.is_hovered(audio_hit) {
                if !cfg.liquid_lens_enabled {
                    self.draw_hover_pill(cfg, audio_rect, 9.0);
                }
                let tip = if audio.muted {
                    "Control Center · Muted".to_string()
                } else {
                    format!("Control Center · {vol_pct}%")
                };
                self.hovered_tooltip = Some((tip, audio_rect.left + 17.0, mid_y, 0.0));
            }
            self.draw_control_center_glyph(audio_rect.left + 17.0, mid_y, audio.muted, is_liquid);
            self.hits.push(HitZone {
                rect: audio_hit,
                visual_rect: audio_rect,
                action: DockAction::ToggleAudioPopup,
                accent: DEFAULT_PLATINUM_ACCENT,
                tooltip: Some("Control Center".into()),
            });
            cx += audio_w;

            // 5. System Stats (CPU / RAM / GPU)
            let stats_rect = rect_f(cx - 6.0, y0 + 5.0, stats_w + 1.0, dock_h - 10.0);
            let stats_hit = rect_f(cx - 6.0, hit_y_top, stats_w + 1.0, hit_y_h);
            if self.is_hovered(stats_hit) {
                if !cfg.liquid_lens_enabled {
                    self.draw_hover_pill(cfg, stats_rect, 9.0);
                }
                self.hovered_tooltip = Some((
                    "System Monitor".into(),
                    (stats_rect.left + stats_rect.right) * 0.5,
                    mid_y,
                    0.0,
                ));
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
                let val_col = stat_value_color(pct, is_liquid);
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
                visual_rect: stats_rect,
                action: DockAction::ToggleStatsPopup,
                accent: (0.84, 0.90, 1.0),
                tooltip: Some("System Monitor".into()),
            });
            cx += 2.0;

            // 6. Compact Clock
            let clock_rect = rect_f(cx, y0 + 5.0, clock_w - 4.0, dock_h - 10.0);
            let clock_hit = rect_f(cx, hit_y_top, clock_w - 4.0, hit_y_h);
            if self.is_hovered(clock_hit) {
                if !cfg.liquid_lens_enabled {
                    self.draw_hover_pill(cfg, clock_rect, 9.0);
                }
                self.hovered_tooltip = Some((
                    "Clock & Calendar".into(),
                    clock_rect.left + (clock_w - 4.0) * 0.5,
                    mid_y,
                    0.0,
                ));
            }
            let cl_cx = cx + 12.0;
            let cl_col = if is_liquid {
                (1.0, 1.0, 1.0, 0.96)
            } else {
                (0.88, 0.91, 0.96, 0.90)
            };
            self.surface
                .stroke_ellipse(cl_cx, mid_y, 5.8, 5.8, 1.35, cl_col);
            self.surface
                .draw_line(cl_cx, mid_y, cl_cx, mid_y - 3.3, 1.3, cl_col);
            self.surface
                .draw_line(cl_cx, mid_y, cl_cx + 2.6, mid_y + 1.4, 1.3, cl_col);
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
                visual_rect: clock_rect,
                action: DockAction::ToggleClockPopup,
                accent: DEFAULT_PLATINUM_ACCENT,
                tooltip: Some("Clock & Calendar".into()),
            });
            cx += clock_w;

            // Divider
            self.surface
                .draw_line(cx + 2.0, y0 + 13.0, cx + 2.0, y0 + dock_h - 13.0, 1.0, div_col);
            cx += 10.0;

            // 7. System Tray chevron (^ on Bottom, v on Top)
            let tray_h = util_max_h.min(30.0);
            let tray_rect = rect_f(cx, mid_y - tray_h * 0.5, 30.0, tray_h);
            let tray_hit = rect_f(cx, hit_y_top, 31.0, hit_y_h);
            if self.is_hovered(tray_hit) {
                if !cfg.liquid_lens_enabled {
                    self.draw_hover_pill(cfg, tray_rect, 8.0);
                }
                self.hovered_tooltip = Some(("System Tray".into(), tray_rect.left + 15.0, mid_y, 0.0));
            }
            self.draw_tray_chevron(tray_rect.left + 15.0, mid_y, pos, glyph_col);
            self.hits.push(HitZone {
                rect: tray_hit,
                visual_rect: tray_rect,
                action: DockAction::ToggleTrayPopup,
                accent: DEFAULT_PLATINUM_ACCENT,
                tooltip: Some("System Tray".into()),
            });
            cx += 32.0;

            // 7b. Pinned Folder Stacks (stationary utility icons right before Recycle Bin)
            if !cfg.dock_stacks.is_empty() {
                cx += STACK_STRIP_GAP;
                let stack_zones = build_stack_hit_zones(
                    &cfg.dock_stacks,
                    false,
                    cx,
                    mid_y,
                    util_max_h,
                    hit_y_top,
                    hit_y_h,
                    HORIZ_STACK_SLOT,
                );
                let stack_sz = (dock_h - 14.0).clamp(22.0, 29.0);
                for (stack_idx, zone) in stack_zones.into_iter().enumerate() {
                    let hovered = self.is_hovered(zone.rect);
                    let scx = (zone.visual_rect.left + zone.visual_rect.right) * 0.5;
                    let scy = (zone.visual_rect.top + zone.visual_rect.bottom) * 0.5;
                    if hovered {
                        if !cfg.liquid_lens_enabled {
                            self.draw_hover_pill(cfg, zone.visual_rect, 8.5);
                        }
                        if let Some(ref tip) = zone.tooltip {
                            self.hovered_tooltip = Some((tip.clone(), scx, mid_y, 0.0));
                        }
                    }
                    if let Some(stack) = cfg.dock_stacks.get(stack_idx) {
                        let custom_bmp = stack
                            .custom_icon_path
                            .as_deref()
                            .map(str::trim)
                            .filter(|p| !p.is_empty())
                            .and_then(|p| self.stack_custom_icons.get(p));
                        self.draw_stack_folder_icon(
                            scx, scy, stack_sz, is_liquid, hovered, stack, custom_bmp,
                        );
                    }
                    self.hits.push(zone);
                    cx += HORIZ_STACK_SLOT;
                }
            }

            // 8. Recycle Bin (stationary utility icon)
            let bin_h = util_max_h.min(34.0);
            let bin_rect = rect_f(cx, mid_y - bin_h * 0.5, 34.0, bin_h);
            let bin_hit = rect_f(cx, hit_y_top, 38.0, hit_y_h);
            let bin_cx = bin_rect.left + 17.0;
            if self.is_hovered(bin_hit) {
                if !cfg.liquid_lens_enabled {
                    self.draw_hover_pill(cfg, bin_rect, 8.0);
                }
                self.hovered_tooltip = Some(("Recycle Bin".into(), bin_cx, mid_y, 0.0));
            }
            if let Some(bmp) = &self.recycle_bmp {
                self.surface.draw_bitmap(
                    bmp,
                    rect_f(bin_cx - 14.0, mid_y - 14.0, 28.0, 28.0),
                    1.0,
                );
            }
            self.hits.push(HitZone {
                rect: bin_hit,
                visual_rect: bin_rect,
                action: DockAction::OpenRecycleBin,
                accent: self.recycle_accent,
                tooltip: Some("Recycle Bin".into()),
            });

            // Dragged pinned icon rendered on top (lifted inward at 1.16x)
            if let Some((ref drag_id, drag_x)) = active_drag {
                let draw_size = icon_base * 1.16;
                let (lift_dx, lift_dy) = inward_lift_offset(pos, 6.0);
                let ix = drag_x - draw_size * 0.5 + lift_dx;
                let iy = mid_y - draw_size * 0.5 + lift_dy;
                self.draw_dragged_icon(drag_id, ix, iy, draw_size);
            }

            if !popup_open && active_drag.is_none() {
                self.draw_hover_tooltip(cfg);
            }
        }

        self.surface.end_draw();
    }

    fn render_vertical(
        &mut self,
        cfg: &AppConfig,
        items: &[DockAppItem],
        audio: AudioState,
        stats: &SystemSnapshot,
        popup_open: bool,
    ) {
        let pos = cfg.dock_position;
        let dock_w = cfg.dock_height;
        let pad_y = 10.0f32;
        let top_controls_h = 78.0f32; // Start (34) + Search (34) + divider (10)
        let audio_h = 36.0f32;
        let stats_h = 48.0f32; // compact stacked CPU / RAM / GPU
        let clock_h = 36.0f32; // compact 2-line Clock
        let bottom_controls_h = 72.0f32; // divider (10) + tray (28) + recycle bin (34)
        let fixed_non_item_h = pad_y * 2.0
            + top_controls_h
            + 6.0
            + audio_h
            + stats_h
            + clock_h
            + bottom_controls_h;
        let max_dock_h = (self.host_height - 16.0).max(fixed_non_item_h);
        let avail_items_h = (max_dock_h - fixed_non_item_h).max(0.0);
        let budget = compute_vertical_dock_budget(
            items.len(),
            cfg.dock_stacks.len(),
            avail_items_h,
            dock_w,
        );
        let base_slot = budget.app_slot;
        let icon_base = budget.app_icon_base;
        let mag_gain = budget.mag_gain;
        let avail_apps_h = budget.avail_apps_h;
        let fixed_h = fixed_non_item_h + budget.stacks_total_h;
        self.current_base_slot = base_slot;

        // Calculate live slot heights with auto-clamped magnification so nothing clips top/bottom
        let mut slot_heights: Vec<f32> = Vec::with_capacity(items.len());
        let mut apps_total_h = 0.0f32;
        let mut extra_h = 0.0f32;
        for i in 0..items.len() {
            let sc = self.icon_springs.get(i).map(|s| s.value).unwrap_or(1.0);
            let grow = (sc - 1.0) * mag_gain;
            extra_h += grow;
            slot_heights.push(base_slot + grow);
            apps_total_h += base_slot + grow;
        }
        if apps_total_h > avail_apps_h && extra_h > 0.5 {
            let rest_h = items.len() as f32 * base_slot;
            let allowed_extra = (avail_apps_h - rest_h).max(0.0);
            let scale = (allowed_extra / extra_h).clamp(0.0, 1.0);
            apps_total_h = 0.0;
            for h in &mut slot_heights {
                *h = base_slot + (*h - base_slot) * scale;
                apps_total_h += *h;
            }
        }

        let total_h = fixed_h + apps_total_h;
        self.dock_rect = compute_dock_capsule_rect(
            pos,
            self.host_width,
            self.host_height,
            total_h,
            dock_w,
            cfg.dock_bottom_gap,
            self.hide_spring.value,
        );
        let x0 = self.dock_rect.left;
        let y0 = self.dock_rect.top;

        self.hits.clear();
        self.hovered_tooltip = None;
        self.tooltip_rect = None;

        self.surface.begin_draw();

        if self.hide_spring.value < 0.99 {
            let is_liquid = cfg.is_liquid_glass();
            self.draw_capsule_and_droplet(cfg, true);

            let mut cy = y0 + pad_y;
            let mid_x = x0 + dock_w * 0.5;
            let util_max_w = (dock_w - 8.0).clamp(28.0, 36.0);
            let is_left = matches!(pos, DockPosition::Left);
            let hit_x_left = if is_left { 0.0 } else { x0 };
            let hit_x_w = if is_left {
                x0 + dock_w
            } else {
                self.host_width - x0
            };

            // 1. Windows Start button
            let start_w = util_max_w.min(34.0);
            let start_rect = rect_f(mid_x - start_w * 0.5, cy, start_w, 32.0);
            let start_hit = rect_f(hit_x_left, cy - 2.0, hit_x_w, 34.0);
            if self.is_hovered(start_hit) {
                if !cfg.liquid_lens_enabled {
                    self.draw_hover_pill(cfg, start_rect, 9.0);
                }
                self.hovered_tooltip = Some(("Start".into(), mid_x, start_rect.top + 16.0, 0.0));
            }
            self.draw_start_glyph(mid_x, start_rect.top + 16.0);
            self.hits.push(HitZone {
                rect: start_hit,
                visual_rect: start_rect,
                action: DockAction::ToggleStartMenu,
                accent: (0.18, 0.62, 1.0),
                tooltip: Some("Start".into()),
            });
            cy += 34.0;

            // 2. Search button
            let search_w = util_max_w.min(34.0);
            let search_rect = rect_f(mid_x - search_w * 0.5, cy, search_w, 32.0);
            let search_hit = rect_f(hit_x_left, cy, hit_x_w, 34.0);
            if self.is_hovered(search_hit) {
                if !cfg.liquid_lens_enabled {
                    self.draw_hover_pill(cfg, search_rect, 9.0);
                }
                self.hovered_tooltip =
                    Some(("Search (Alt+Space)".into(), mid_x, search_rect.top + 16.0, 0.0));
            }
            let glyph_col = if is_liquid {
                (1.0, 1.0, 1.0, 0.96)
            } else {
                (0.94, 0.95, 0.97, 0.92)
            };
            self.draw_search_glyph(mid_x, search_rect.top + 16.0, glyph_col);
            self.hits.push(HitZone {
                rect: search_hit,
                visual_rect: search_rect,
                action: DockAction::ToggleSpotlight,
                accent: DEFAULT_PLATINUM_ACCENT,
                tooltip: Some("Search".into()),
            });
            cy += 34.0;

            // Horizontal hairline divider
            let div_col = if is_liquid {
                (1.0, 1.0, 1.0, 0.28)
            } else {
                (1.0, 1.0, 1.0, 0.18)
            };
            self.surface
                .draw_line(x0 + 11.0, cy + 4.0, x0 + dock_w - 11.0, cy + 4.0, 1.0, div_col);
            cy += 10.0;

            self.apps_start_axis = cy;
            self.pinned_slot_centers.clear();
            let active_drag: Option<(String, f32)> = self
                .pointer
                .drag
                .as_ref()
                .filter(|d| d.active && d.vertical)
                .map(|d| (d.id.clone(), d.drag_pos));

            // 3. Pinned + Running Apps stacked vertically with smooth Y-fisheye & inward X-lift
            for (i, item) in items.iter().enumerate() {
                let sh = slot_heights[i];
                if item.is_pinned {
                    self.pinned_slot_centers.push((item.id.clone(), cy + sh * 0.5));
                }
                let sc = self.icon_springs.get(i).map(|s| s.value).unwrap_or(1.0);
                let launch = self.launch_anims.get(&item.id);
                let launch_scale = launch.map(|a| a.scale_factor()).unwrap_or(1.0);
                let launch_lift = launch.map(|a| a.lift.value).unwrap_or(0.0);
                let draw_size = icon_base * sc * launch_scale;
                let lift = (sc - 1.0) * 18.0 + launch_lift;
                let (lift_dx, lift_dy) = inward_lift_offset(pos, lift);
                let base_bias_x = if is_left { 1.0 } else { -1.0 };
                let slot_cx = mid_x + base_bias_x;
                let slot_cy = cy + sh * 0.5;
                let ix = slot_cx - draw_size * 0.5 + lift_dx;
                let iy = slot_cy - draw_size * 0.5 + lift_dy;

                let hit = if is_left {
                    rect_f(0.0, cy, x0 + dock_w + 14.0, sh)
                } else {
                    rect_f(x0 - 14.0, cy, self.host_width - (x0 - 14.0), sh)
                };
                let is_dragged_slot = active_drag
                    .as_ref()
                    .map(|(did, _)| did == &item.id)
                    .unwrap_or(false);

                if is_dragged_slot {
                    let slot_r = rect_f(
                        mid_x - icon_base * 0.5 + base_bias_x,
                        cy + (sh - icon_base) * 0.5,
                        icon_base,
                        icon_base,
                    );
                    self.surface
                        .fill_rounded_rect(slot_r, 9.0, (1.0, 1.0, 1.0, 0.06));
                    self.surface
                        .stroke_rounded_rect(slot_r, 9.0, 1.0, (1.0, 1.0, 1.0, 0.18));
                } else {
                    if self.is_hovered(hit) {
                        let protrusion = if is_left {
                            ((ix + draw_size) - self.dock_rect.right).max(0.0)
                        } else {
                            (self.dock_rect.left - ix).max(0.0)
                        };
                        self.hovered_tooltip =
                            Some((item.name.clone(), mid_x, cy + sh * 0.5, protrusion));
                    }

                    if let Some(anim) = launch {
                        self.draw_launch_fx(
                            slot_cx,
                            slot_cy,
                            pos,
                            icon_base,
                            anim,
                            is_liquid,
                        );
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

                    // Edge-side vertical running indicator pill(s)
                    if item.is_running {
                        let dot_a = if is_liquid {
                            if item.is_active { 1.0 } else { 0.72 }
                        } else if item.is_active {
                            0.96
                        } else {
                            0.54
                        };
                        let dot_x = if is_left {
                            x0 + 2.3
                        } else {
                            x0 + dock_w - 5.5
                        };
                        if item.hwnds.len() > 1 {
                            let ph = if item.is_active { 6.5 } else { 4.2 };
                            let gap = 2.6;
                            let total = ph * 2.0 + gap;
                            let sy = cy + (sh - total) * 0.5;
                            self.surface.fill_rounded_rect(
                                rect_f(dot_x, sy, 3.2, ph),
                                1.6,
                                (1.0, 1.0, 1.0, dot_a),
                            );
                            self.surface.fill_rounded_rect(
                                rect_f(dot_x, sy + ph + gap, 3.2, ph),
                                1.6,
                                (1.0, 1.0, 1.0, dot_a * 0.82),
                            );
                        } else {
                            let dot_h = if item.is_active { 10.0 } else { 4.5 };
                            self.surface.fill_rounded_rect(
                                rect_f(dot_x, cy + (sh - dot_h) * 0.5, 3.2, dot_h),
                                1.6,
                                (1.0, 1.0, 1.0, dot_a),
                            );
                        }
                    }
                }

                let drop_w = (dock_w - 6.0).max(30.0);
                let drop_h = (icon_base + 8.0).min(sh - 2.0).max(26.0);
                let app_visual_rect = rect_f(
                    mid_x - drop_w * 0.5,
                    cy + (sh - drop_h) * 0.5,
                    drop_w,
                    drop_h,
                );
                let app_accent = self
                    .icon_accents
                    .get(&item.id)
                    .copied()
                    .unwrap_or(DEFAULT_PLATINUM_ACCENT);
                self.hits.push(HitZone {
                    rect: hit,
                    visual_rect: app_visual_rect,
                    action: DockAction::ActivateApp(i),
                    accent: app_accent,
                    tooltip: Some(item.name.clone()),
                });
                cy += sh;
            }

            cy += 6.0;

            // 4. Control Center button
            let audio_w = util_max_w.min(34.0);
            let audio_rect = rect_f(mid_x - audio_w * 0.5, cy + 1.0, audio_w, 34.0);
            let audio_hit = rect_f(hit_x_left, cy, hit_x_w, audio_h);
            let vol_pct = (audio.volume * 100.0).round() as i32;
            if self.is_hovered(audio_hit) {
                if !cfg.liquid_lens_enabled {
                    self.draw_hover_pill(cfg, audio_rect, 9.0);
                }
                let tip = if audio.muted {
                    "Control Center · Muted".to_string()
                } else {
                    format!("Control Center · {vol_pct}%")
                };
                self.hovered_tooltip = Some((tip, mid_x, audio_rect.top + 17.0, 0.0));
            }
            self.draw_control_center_glyph(mid_x, audio_rect.top + 17.0, audio.muted, is_liquid);
            self.hits.push(HitZone {
                rect: audio_hit,
                visual_rect: audio_rect,
                action: DockAction::ToggleAudioPopup,
                accent: DEFAULT_PLATINUM_ACCENT,
                tooltip: Some("Control Center".into()),
            });
            cy += audio_h;

            // 5. Compact stacked System Stats (C / R / G %)
            let stats_rect = rect_f(x0 + 4.0, cy + 1.0, dock_w - 8.0, stats_h - 2.0);
            let stats_hit = rect_f(hit_x_left, cy, hit_x_w, stats_h);
            if self.is_hovered(stats_hit) {
                if !cfg.liquid_lens_enabled {
                    self.draw_hover_pill(cfg, stats_rect, 9.0);
                }
                let tip = format!(
                    "CPU {}% · RAM {}% · GPU {}%",
                    stats.cpu_pct, stats.ram_pct, stats.gpu_pct
                );
                self.hovered_tooltip = Some((tip, mid_x, cy + stats_h * 0.5, 0.0));
            }
            let rows = [
                ("C", stats.cpu_pct),
                ("R", stats.ram_pct),
                ("G", stats.gpu_pct),
            ];
            let row_h = (stats_h - 6.0) / 3.0;
            for (idx, (tag, pct)) in rows.into_iter().enumerate() {
                let val_col = stat_value_color(pct, is_liquid);
                let text = format!("{tag} {pct}%");
                self.surface.draw_text_themed(
                    cfg,
                    &text,
                    &self.fmt_side_stat,
                    rect_f(x0 + 2.0, cy + 3.0 + idx as f32 * row_h, dock_w - 4.0, row_h),
                    val_col,
                );
            }
            self.hits.push(HitZone {
                rect: stats_hit,
                visual_rect: stats_rect,
                action: DockAction::ToggleStatsPopup,
                accent: (0.84, 0.90, 1.0),
                tooltip: Some("System Monitor".into()),
            });
            cy += stats_h;

            // 6. Compact 2-line Clock
            let clock_rect = rect_f(x0 + 4.0, cy + 1.0, dock_w - 8.0, clock_h - 2.0);
            let clock_hit = rect_f(hit_x_left, cy, hit_x_w, clock_h);
            if self.is_hovered(clock_hit) {
                if !cfg.liquid_lens_enabled {
                    self.draw_hover_pill(cfg, clock_rect, 9.0);
                }
                self.hovered_tooltip = Some((
                    format!("Clock · {}", stats.clock_text),
                    mid_x,
                    cy + clock_h * 0.5,
                    0.0,
                ));
            }
            let (time_line, suffix_line) = split_clock_lines(&stats.clock_text);
            let clock_fg = if is_liquid {
                (1.0, 1.0, 1.0, 1.0)
            } else {
                (0.97, 0.97, 0.99, 0.98)
            };
            if let Some(suffix) = suffix_line {
                self.surface.draw_text_themed(
                    cfg,
                    time_line,
                    &self.fmt_side_clock_top,
                    rect_f(x0 + 2.0, cy + 4.0, dock_w - 4.0, 16.0),
                    clock_fg,
                );
                self.surface.draw_text_themed(
                    cfg,
                    suffix,
                    &self.fmt_side_clock_sub,
                    rect_f(x0 + 2.0, cy + 19.0, dock_w - 4.0, 13.0),
                    if is_liquid {
                        (0.90, 0.94, 1.0, 0.88)
                    } else {
                        (0.72, 0.75, 0.82, 0.88)
                    },
                );
            } else {
                self.surface.draw_text_themed(
                    cfg,
                    time_line,
                    &self.fmt_side_clock_top,
                    rect_f(x0 + 2.0, cy + 4.0, dock_w - 4.0, clock_h - 8.0),
                    clock_fg,
                );
            }
            self.hits.push(HitZone {
                rect: clock_hit,
                visual_rect: clock_rect,
                action: DockAction::ToggleClockPopup,
                accent: DEFAULT_PLATINUM_ACCENT,
                tooltip: Some("Clock & Calendar".into()),
            });
            cy += clock_h;

            // Horizontal hairline divider
            self.surface
                .draw_line(x0 + 11.0, cy + 4.0, x0 + dock_w - 11.0, cy + 4.0, 1.0, div_col);
            cy += 10.0;

            // 7. System Tray chevron (> on Left, < on Right)
            let tray_w = util_max_w.min(30.0);
            let tray_rect = rect_f(mid_x - tray_w * 0.5, cy + 1.0, tray_w, 26.0);
            let tray_hit = rect_f(hit_x_left, cy, hit_x_w, 28.0);
            if self.is_hovered(tray_hit) {
                if !cfg.liquid_lens_enabled {
                    self.draw_hover_pill(cfg, tray_rect, 8.0);
                }
                self.hovered_tooltip = Some(("System Tray".into(), mid_x, cy + 14.0, 0.0));
            }
            self.draw_tray_chevron(mid_x, cy + 14.0, pos, glyph_col);
            self.hits.push(HitZone {
                rect: tray_hit,
                visual_rect: tray_rect,
                action: DockAction::ToggleTrayPopup,
                accent: DEFAULT_PLATINUM_ACCENT,
                tooltip: Some("System Tray".into()),
            });
            cy += 28.0;

            // 7b. Pinned Folder Stacks (stationary utility icons right before Recycle Bin)
            if !cfg.dock_stacks.is_empty() {
                cy += budget.stack_gap;
                let stack_zones = build_stack_hit_zones(
                    &cfg.dock_stacks,
                    true,
                    cy,
                    mid_x,
                    util_max_w,
                    hit_x_left,
                    hit_x_w,
                    budget.stack_slot,
                );
                let stack_sz = (dock_w - 14.0).clamp(22.0, 28.0).min(budget.stack_icon_base);
                for (stack_idx, zone) in stack_zones.into_iter().enumerate() {
                    let hovered = self.is_hovered(zone.rect);
                    let scx = (zone.visual_rect.left + zone.visual_rect.right) * 0.5;
                    let scy = (zone.visual_rect.top + zone.visual_rect.bottom) * 0.5;
                    if hovered {
                        if !cfg.liquid_lens_enabled {
                            self.draw_hover_pill(cfg, zone.visual_rect, 8.5);
                        }
                        if let Some(ref tip) = zone.tooltip {
                            self.hovered_tooltip = Some((tip.clone(), mid_x, scy, 0.0));
                        }
                    }
                    if let Some(stack) = cfg.dock_stacks.get(stack_idx) {
                        let custom_bmp = stack
                            .custom_icon_path
                            .as_deref()
                            .map(str::trim)
                            .filter(|p| !p.is_empty())
                            .and_then(|p| self.stack_custom_icons.get(p));
                        self.draw_stack_folder_icon(
                            scx, scy, stack_sz, is_liquid, hovered, stack, custom_bmp,
                        );
                    }
                    self.hits.push(zone);
                    cy += budget.stack_slot;
                }
            }

            // 8. Recycle Bin (stationary utility icon)
            let bin_w = util_max_w.min(34.0);
            let bin_rect = rect_f(mid_x - bin_w * 0.5, cy + 1.0, bin_w, 32.0);
            let bin_hit = rect_f(hit_x_left, cy, hit_x_w, 34.0);
            let bin_cy = cy + 17.0;
            if self.is_hovered(bin_hit) {
                if !cfg.liquid_lens_enabled {
                    self.draw_hover_pill(cfg, bin_rect, 8.0);
                }
                self.hovered_tooltip = Some(("Recycle Bin".into(), mid_x, bin_cy, 0.0));
            }
            if let Some(bmp) = &self.recycle_bmp {
                self.surface.draw_bitmap(
                    bmp,
                    rect_f(mid_x - 14.0, bin_cy - 14.0, 28.0, 28.0),
                    1.0,
                );
            }
            self.hits.push(HitZone {
                rect: bin_hit,
                visual_rect: bin_rect,
                action: DockAction::OpenRecycleBin,
                accent: self.recycle_accent,
                tooltip: Some("Recycle Bin".into()),
            });

            // Dragged pinned icon rendered on top along Y (lifted inward along X at 1.16x)
            if let Some((ref drag_id, drag_y)) = active_drag {
                let draw_size = icon_base * 1.16;
                let (lift_dx, lift_dy) = inward_lift_offset(pos, 6.0);
                let ix = mid_x - draw_size * 0.5 + lift_dx;
                let iy = drag_y - draw_size * 0.5 + lift_dy;
                self.draw_dragged_icon(drag_id, ix, iy, draw_size);
            }

            if !popup_open && active_drag.is_none() {
                self.draw_hover_tooltip(cfg);
            }
        }

        self.surface.end_draw();
    }

    fn draw_capsule_and_droplet(&self, cfg: &AppConfig, vertical: bool) {
        let dock_thickness = cfg.dock_height;
        let drop_alpha = if cfg.liquid_lens_enabled {
            self.droplet_alpha.value.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let max_cross = (dock_thickness - 4.0).max(28.0);
        let (base_w, base_h) = if vertical {
            (
                self.droplet_w.value.clamp(28.0, max_cross),
                self.droplet_h.value.clamp(28.0, 64.0),
            )
        } else {
            (
                self.droplet_w.value.clamp(28.0, 150.0),
                self.droplet_h.value.clamp(28.0, max_cross),
            )
        };
        let raw_vel = if vertical {
            self.droplet_y.velocity.abs()
        } else {
            self.droplet_x.velocity.abs()
        };
        let raw_stretch = if raw_vel < 8.0 {
            0.0
        } else {
            ((raw_vel - 8.0) / 1400.0).clamp(0.0, 0.22)
        };
        let primary_extent = if vertical { base_h } else { base_w };
        let stretch_cap = if primary_extent <= 38.0 { 0.14 } else { 0.22 };
        let stretch = raw_stretch.min(stretch_cap);
        let bulge_strength = drop_alpha * (1.0 + stretch * 0.25).min(1.15);
        let bulge_axis = if vertical {
            self.droplet_y.value
        } else {
            self.droplet_x.value
        };

        self.surface.draw_themed_glass_with_bulge(
            cfg,
            SurfaceRole::DockCapsule,
            self.dock_rect,
            cfg.dock_corner_radius,
            cfg.dock_opacity,
            true,
            bulge_axis,
            bulge_strength,
            vertical,
        );

        if drop_alpha > 0.005 {
            let press_scale = 1.0 - self.droplet_press.value.clamp(-0.2, 1.0) * 0.08;
            let (scale_x, scale_y) = if vertical {
                (
                    (1.0 / (1.0 + stretch * 0.72)) * press_scale,
                    (1.0 + stretch) * press_scale,
                )
            } else {
                (
                    (1.0 + stretch) * press_scale,
                    (1.0 / (1.0 + stretch * 0.72)) * press_scale,
                )
            };
            let draw_w = base_w * scale_x;
            let draw_h = base_h * scale_y;
            let dock_w = self.dock_rect.right - self.dock_rect.left;
            let dock_h = self.dock_rect.bottom - self.dock_rect.top;
            let (drop_cx, drop_cy) = if vertical {
                let min_cy = self.dock_rect.top + (draw_h * 0.5).min(dock_h * 0.5) + 2.0;
                let max_cy = self.dock_rect.bottom - (draw_h * 0.5).min(dock_h * 0.5) - 2.0;
                let cy = if max_cy > min_cy {
                    self.droplet_y.value.clamp(min_cy, max_cy)
                } else {
                    self.dock_rect.top + dock_h * 0.5
                };
                (self.dock_rect.left + dock_w * 0.5, cy)
            } else {
                let min_cx = self.dock_rect.left + (draw_w * 0.5).min(dock_w * 0.5) + 2.0;
                let max_cx = self.dock_rect.right - (draw_w * 0.5).min(dock_w * 0.5) - 2.0;
                let cx = if max_cx > min_cx {
                    self.droplet_x.value.clamp(min_cx, max_cx)
                } else {
                    self.dock_rect.left + dock_w * 0.5
                };
                (cx, self.dock_rect.top + dock_h * 0.5)
            };
            let drop_rect = rect_f(
                drop_cx - draw_w * 0.5,
                drop_cy - draw_h * 0.5,
                draw_w,
                draw_h,
            );
            let drop_radius = (draw_h * 0.5).min(draw_w * 0.5);
            let accent = (
                self.droplet_color[0].value.clamp(0.0, 1.0),
                self.droplet_color[1].value.clamp(0.0, 1.0),
                self.droplet_color[2].value.clamp(0.0, 1.0),
            );
            self.surface.draw_liquid_droplet(
                cfg,
                LiquidDropletParams {
                    rect: drop_rect,
                    radius: drop_radius,
                    opacity: drop_alpha,
                    accent_rgb: accent,
                    accent_strength: 0.92,
                    sheer_center: 0.0,
                },
            );
        }
    }

    fn draw_start_glyph(&self, cx: f32, cy: f32) {
        let wx = cx - 9.0;
        let wy = cy - 9.0;
        let pane = (0.0, 0.47, 0.84, 1.0); // Official Windows blue
        self.surface
            .fill_rounded_rect(rect_f(wx, wy, 8.2, 8.2), 1.2, pane);
        self.surface
            .fill_rounded_rect(rect_f(wx + 9.6, wy, 8.2, 8.2), 1.2, pane);
        self.surface
            .fill_rounded_rect(rect_f(wx, wy + 9.6, 8.2, 8.2), 1.2, pane);
        self.surface
            .fill_rounded_rect(rect_f(wx + 9.6, wy + 9.6, 8.2, 8.2), 1.2, pane);
    }

    fn draw_search_glyph(&self, cx: f32, cy: f32, col: (f32, f32, f32, f32)) {
        let sx = cx - 7.0;
        let sy = cy - 7.0;
        self.surface
            .stroke_rounded_rect(rect_f(sx, sy, 11.5, 11.5), 5.75, 1.8, col);
        self.surface
            .draw_line(sx + 10.0, sy + 10.0, sx + 14.5, sy + 14.5, 1.9, col);
    }

    fn draw_control_center_glyph(&self, ctrl_cx: f32, mid_y: f32, muted: bool, is_liquid: bool) {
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

        self.surface
            .fill_rounded_rect(rect_f(track_x, top_y - 1.0, track_w, 2.0), 1.0, track_col);
        self.surface
            .fill_ellipse(ctrl_cx - 3.5, top_y, 2.5, 2.5, knob_col);

        self.surface
            .fill_rounded_rect(rect_f(track_x, bot_y - 1.0, track_w, 2.0), 1.0, track_col);
        self.surface
            .fill_ellipse(ctrl_cx + 3.5, bot_y, 2.5, 2.5, knob_col);

        if muted {
            self.surface.fill_ellipse(
                ctrl_cx + 9.0,
                mid_y - 6.2,
                2.2,
                2.2,
                (0.95, 0.38, 0.38, 0.98),
            );
        }
    }

    fn draw_tray_chevron(
        &self,
        cx: f32,
        cy: f32,
        pos: DockPosition,
        col: (f32, f32, f32, f32),
    ) {
        match pos {
            DockPosition::Bottom => {
                self.surface
                    .draw_line(cx - 5.0, cy + 2.5, cx, cy - 2.5, 1.8, col);
                self.surface
                    .draw_line(cx, cy - 2.5, cx + 5.0, cy + 2.5, 1.8, col);
            }
            DockPosition::Top => {
                self.surface
                    .draw_line(cx - 5.0, cy - 2.5, cx, cy + 2.5, 1.8, col);
                self.surface
                    .draw_line(cx, cy + 2.5, cx + 5.0, cy - 2.5, 1.8, col);
            }
            DockPosition::Left => {
                self.surface
                    .draw_line(cx - 2.5, cy - 5.0, cx + 2.5, cy, 1.8, col);
                self.surface
                    .draw_line(cx + 2.5, cy, cx - 2.5, cy + 5.0, 1.8, col);
            }
            DockPosition::Right => {
                self.surface
                    .draw_line(cx + 2.5, cy - 5.0, cx - 2.5, cy, 1.8, col);
                self.surface
                    .draw_line(cx - 2.5, cy, cx + 2.5, cy + 5.0, 1.8, col);
            }
        }
    }

    fn draw_launch_fx(
        &self,
        slot_cx: f32,
        slot_cy: f32,
        pos: DockPosition,
        icon_base: f32,
        anim: &LaunchAnim,
        is_liquid: bool,
    ) {
        let (ar, ag, ab) = anim.accent;
        let lift_norm = (anim.lift.value.max(0.0) / 16.0).clamp(0.0, 1.0);
        let ripple_rem = (1.0 - anim.ripple_t).clamp(0.0, 1.0);
        let fade = ripple_rem * ripple_rem * ripple_rem;

        // 1. Soft icon-accent radial halo glow beneath the lifted icon
        let halo_strength = (lift_norm * 0.72).max(fade * 0.85);
        if halo_strength > 0.01 {
            let (ldx, ldy) = inward_lift_offset(pos, anim.lift.value.max(0.0) * 0.35);
            let hx = slot_cx + ldx;
            let hy = slot_cy + ldy;
            let base_r = icon_base * (0.58 + 0.14 * lift_norm);
            let boost = if is_liquid { 1.15 } else { 1.0 };
            self.surface.fill_ellipse(
                hx,
                hy,
                base_r * 1.18,
                base_r * 1.18,
                (ar, ag, ab, (0.09 * halo_strength * boost).min(0.26)),
            );
            self.surface.fill_ellipse(
                hx,
                hy,
                base_r * 0.82,
                base_r * 0.82,
                (
                    (ar * 0.75 + 0.25).min(1.0),
                    (ag * 0.75 + 0.25).min(1.0),
                    (ab * 0.75 + 0.25).min(1.0),
                    (0.18 * halo_strength * boost).min(0.36),
                ),
            );
        }

        // 2. Translucent Liquid Glass specular shockwave ring (0.60x..1.65x icon size)
        if anim.ripple_t < 1.0 && fade > 0.005 {
            let ease = 1.0 - fade;
            let ring_radius = icon_base * (0.30 + 0.525 * ease);
            let outer_stroke = (2.1 - 1.0 * ease).max(0.9);
            self.surface.stroke_ellipse(
                slot_cx,
                slot_cy,
                ring_radius,
                ring_radius,
                outer_stroke,
                (ar, ag, ab, (0.44 * fade).min(0.65)),
            );
            let inner_r = (ring_radius - 0.85).max(2.0);
            self.surface.stroke_ellipse(
                slot_cx,
                slot_cy,
                inner_r,
                inner_r,
                1.05,
                (0.95, 0.97, 1.0, (0.76 * fade).min(0.85)),
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_stack_folder_icon(
        &self,
        cx: f32,
        cy: f32,
        size: f32,
        is_liquid: bool,
        hovered: bool,
        stack: &DockStackConfig,
        custom_bmp: Option<&ID2D1Bitmap1>,
    ) {
        let s = size.clamp(14.0, 64.0);
        let resolved_icon = stack.icon.resolve_for_folder(&stack.name, &stack.path);
        let (top_rgb, bot_rgb) = stack.color.gradient_rgb(resolved_icon);

        let front_w = s * 0.88;
        let front_h = s * 0.78;
        let front_x = cx - front_w * 0.5;
        let front_y = cy - front_h * 0.5 + s * 0.09;
        let front_r = (s * 0.24).clamp(4.0, 14.0);

        // Card 2 (furthest back peeking stack sheet, softly color-tinted)
        let c2_w = s * 0.66;
        let c2_h = s * 0.50;
        let c2_r = (front_r - 1.2).max(2.6);
        let c2 = rect_f(cx - c2_w * 0.5, front_y - s * 0.175, c2_w, c2_h);
        self.surface.fill_rounded_rect(
            c2,
            c2_r,
            (
                top_rgb.0,
                top_rgb.1,
                top_rgb.2,
                if hovered { 0.28 } else { 0.22 },
            ),
        );
        self.surface.stroke_rounded_rect(
            c2,
            c2_r,
            0.8,
            (1.0, 1.0, 1.0, if hovered { 0.34 } else { 0.22 }),
        );

        // Card 1 (mid peeking stack sheet, softly color-tinted)
        let c1_w = s * 0.78;
        let c1_h = s * 0.58;
        let c1_r = (front_r - 0.6).max(3.0);
        let c1 = rect_f(cx - c1_w * 0.5, front_y - s * 0.09, c1_w, c1_h);
        self.surface.fill_rounded_rect(
            c1,
            c1_r,
            (
                top_rgb.0,
                top_rgb.1,
                top_rgb.2,
                if hovered { 0.42 } else { 0.34 },
            ),
        );
        self.surface.stroke_rounded_rect(
            c1,
            c1_r,
            0.9,
            (1.0, 1.0, 1.0, if hovered { 0.44 } else { 0.30 }),
        );

        // Soft separation drop shadow directly under the front squircle
        let shadow = rect_f(front_x, front_y + 0.8, front_w, front_h);
        self.surface
            .fill_rounded_rect(shadow, front_r, (0.0, 0.0, 0.0, 0.22));

        // Front vibrant glossy color-coded squircle
        let front = rect_f(front_x, front_y, front_w, front_h);
        let body_alpha = if is_liquid {
            if hovered { 0.98 } else { 0.94 }
        } else {
            0.98
        };
        draw_glossy_stack_squircle(
            &self.surface,
            front,
            front_r,
            top_rgb,
            bot_rgb,
            body_alpha,
            hovered,
        );

        let front_cy = front_y + front_h * 0.5;
        if let Some(bmp) = custom_bmp {
            let bmp_sz = (s * 0.64).min(front_h * 0.84).min(front_w * 0.84);
            let dst = rect_f(cx - bmp_sz * 0.5, front_cy - bmp_sz * 0.5, bmp_sz, bmp_sz);
            let bmp_r = (bmp_sz * 0.18).clamp(2.0, 5.0);
            self.surface
                .draw_bitmap_rounded(bmp, dst, bmp_r, if hovered { 1.0 } else { 0.96 });
        } else {
            let glyph_sz = (front_h * 0.64).clamp(9.0, 28.0);
            // Soft dark micro-shadow (+0.8px Y) so crisp white glyph pops on bright amber/gold/teal
            draw_stack_glyph_preview(
                &self.surface,
                resolved_icon,
                cx,
                front_cy + 0.8,
                glyph_sz,
                (0.0, 0.0, 0.0, 0.28),
            );
            draw_stack_glyph_preview(
                &self.surface,
                resolved_icon,
                cx,
                front_cy,
                glyph_sz,
                (1.0, 1.0, 1.0, 0.98),
            );
        }
    }

    fn draw_dragged_icon(&self, drag_id: &str, ix: f32, iy: f32, draw_size: f32) {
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
    }

    fn draw_hover_tooltip(&mut self, cfg: &AppConfig) {
        let Some((ref tip, anchor_x, anchor_y, extra_inward)) = self.hovered_tooltip else {
            return;
        };
        let desired_w = (tip.len() as f32 * 7.2 + 22.0).clamp(54.0, 190.0);
        let tip_r = compute_tooltip_rect_with_clearance(
            cfg.dock_position,
            self.dock_rect,
            self.host_width,
            self.host_height,
            anchor_x,
            anchor_y,
            desired_w,
            extra_inward,
        );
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
        self.surface
            .draw_text_themed(cfg, tip, &self.fmt_tip, tip_r, (0.98, 0.99, 1.0, 1.0));
    }

    fn draw_hover_pill(&self, cfg: &AppConfig, rect: D2D_RECT_F, radius: f32) {
        if cfg.liquid_lens_enabled {
            return;
        }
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

fn stat_value_color(pct: u32, is_liquid: bool) -> (f32, f32, f32, f32) {
    if pct >= 85 {
        (0.96, 0.40, 0.38, 1.0)
    } else if pct >= 70 {
        (0.96, 0.76, 0.30, 1.0)
    } else if is_liquid {
        (1.0, 1.0, 1.0, 1.0)
    } else {
        (0.95, 0.96, 0.98, 0.96)
    }
}

const MAX_CUSTOM_ICON_BYTES: u64 = 4 * 1024 * 1024;
const MAX_CUSTOM_ICON_SRC_DIM: u32 = 4096;
const MAX_CUSTOM_ICON_OUT_DIM: u32 = 64;
const MAX_CUSTOM_ICO_DIM: u32 = 256;

struct CustomIconCache<T> {
    entries: HashMap<String, T>,
}

impl<T> Default for CustomIconCache<T> {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
        }
    }
}

impl<T> CustomIconCache<T> {
    fn set(&mut self, path: &str, value: Option<T>) {
        let key = path.trim();
        if key.is_empty() {
            return;
        }
        match value {
            Some(v) => {
                self.entries.insert(key.to_string(), v);
            }
            None => {
                self.entries.remove(key);
            }
        }
    }

    fn invalidate(&mut self, path: &str) {
        let key = path.trim();
        if !key.is_empty() {
            self.entries.remove(key);
        }
    }

    fn clear(&mut self) {
        self.entries.clear();
    }

    fn get(&self, path: &str) -> Option<&T> {
        let key = path.trim();
        if key.is_empty() {
            None
        } else {
            self.entries.get(key)
        }
    }

    fn contains(&self, path: &str) -> bool {
        let key = path.trim();
        !key.is_empty() && self.entries.contains_key(key)
    }

    fn len(&self) -> usize {
        self.entries.len()
    }

    fn retain_active(&mut self, active: &HashSet<&str>) {
        self.entries.retain(|k, _| active.contains(k.as_str()));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CustomIconKind {
    Ico,
    Raster,
}

fn classify_custom_icon_ext(path: &Path) -> Option<CustomIconKind> {
    let ext = path.extension()?.to_str()?;
    if ext.eq_ignore_ascii_case("ico") {
        Some(CustomIconKind::Ico)
    } else if ext.eq_ignore_ascii_case("png")
        || ext.eq_ignore_ascii_case("jpg")
        || ext.eq_ignore_ascii_case("jpeg")
        || ext.eq_ignore_ascii_case("bmp")
    {
        Some(CustomIconKind::Raster)
    } else {
        None
    }
}

fn is_valid_ico_header(bytes: &[u8]) -> bool {
    bytes.len() >= 6
        && bytes[0] == 0
        && bytes[1] == 0
        && bytes[2] == 1
        && bytes[3] == 0
        && u16::from_le_bytes([bytes[4], bytes[5]]) > 0
}

fn is_valid_raw_icon(raw: &RawIcon, max_dim: u32) -> bool {
    if raw.width == 0 || raw.height == 0 || raw.width > max_dim || raw.height > max_dim {
        return false;
    }
    let expected = (raw.width as usize)
        .checked_mul(raw.height as usize)
        .and_then(|px| px.checked_mul(4));
    expected == Some(raw.bgra.len())
}

fn fit_icon_dimensions(src_w: u32, src_h: u32, max_dim: u32) -> (u32, u32) {
    let max_dim = max_dim.max(1);
    if src_w <= max_dim && src_h <= max_dim {
        return (src_w.max(1), src_h.max(1));
    }
    if src_w >= src_h {
        let dst_w = max_dim;
        let dst_h = ((u64::from(src_h) * u64::from(max_dim) + u64::from(src_w) / 2)
            / u64::from(src_w))
        .clamp(1, u64::from(max_dim)) as u32;
        (dst_w, dst_h)
    } else {
        let dst_h = max_dim;
        let dst_w = ((u64::from(src_w) * u64::from(max_dim) + u64::from(src_h) / 2)
            / u64::from(src_h))
        .clamp(1, u64::from(max_dim)) as u32;
        (dst_w, dst_h)
    }
}

struct ComStaGuard(bool);

impl ComStaGuard {
    fn init() -> Option<Self> {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if hr.is_ok() {
            Some(Self(true))
        } else if hr == RPC_E_CHANGED_MODE {
            Some(Self(false))
        } else {
            None
        }
    }
}

impl Drop for ComStaGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

fn read_bounded_icon_bytes(path: &Path) -> Option<Vec<u8>> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_CUSTOM_ICON_BYTES {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    let mut bytes = Vec::with_capacity(meta.len().min(MAX_CUSTOM_ICON_BYTES) as usize);
    file.take(MAX_CUSTOM_ICON_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.is_empty() || bytes.len() as u64 > MAX_CUSTOM_ICON_BYTES {
        return None;
    }
    Some(bytes)
}

fn decode_wic_bytes(bytes: &[u8]) -> Option<RawIcon> {
    let _com = ComStaGuard::init()?;
    unsafe {
        let wic: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let stream = wic.CreateStream().ok()?;
        stream.InitializeFromMemory(bytes).ok()?;
        let decoder = wic
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad)
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let mut src_w = 0u32;
        let mut src_h = 0u32;
        frame.GetSize(&mut src_w, &mut src_h).ok()?;
        if src_w == 0
            || src_h == 0
            || src_w > MAX_CUSTOM_ICON_SRC_DIM
            || src_h > MAX_CUSTOM_ICON_SRC_DIM
        {
            return None;
        }

        let (dst_w, dst_h) = fit_icon_dimensions(src_w, src_h, MAX_CUSTOM_ICON_OUT_DIM);
        let converter = wic.CreateFormatConverter().ok()?;
        if dst_w != src_w || dst_h != src_h {
            let scaler = wic.CreateBitmapScaler().ok()?;
            scaler
                .Initialize(&frame, dst_w, dst_h, WICBitmapInterpolationModeFant)
                .ok()?;
            converter
                .Initialize(
                    &scaler,
                    &GUID_WICPixelFormat32bppPBGRA,
                    WICBitmapDitherTypeNone,
                    None,
                    0.0,
                    WICBitmapPaletteTypeCustom,
                )
                .ok()?;
        } else {
            converter
                .Initialize(
                    &frame,
                    &GUID_WICPixelFormat32bppPBGRA,
                    WICBitmapDitherTypeNone,
                    None,
                    0.0,
                    WICBitmapPaletteTypeCustom,
                )
                .ok()?;
        }

        let stride = dst_w.checked_mul(4)?;
        let buf_len = (stride as usize).checked_mul(dst_h as usize)?;
        let mut bgra = vec![0u8; buf_len];
        converter
            .CopyPixels(std::ptr::null(), stride, &mut bgra)
            .ok()?;

        Some(RawIcon {
            width: dst_w,
            height: dst_h,
            bgra,
        })
    }
}

/// Validates and decodes a custom stack icon on a background thread into premultiplied BGRA pixels.
/// Only `.ico`, `.png`, `.jpg`, `.jpeg`, and `.bmp` regular files up to 4 MiB are accepted.
pub fn decode_custom_stack_icon(path: &Path) -> Option<RawIcon> {
    let kind = classify_custom_icon_ext(path)?;
    let bytes = read_bounded_icon_bytes(path)?;
    match kind {
        CustomIconKind::Ico => {
            if !is_valid_ico_header(&bytes) {
                return None;
            }
            let _com = ComStaGuard::init()?;
            if let Some(path_str) = path.to_str() {
                if let Some(raw) = extract_icon(path_str, MAX_CUSTOM_ICON_OUT_DIM as i32) {
                    if is_valid_raw_icon(&raw, MAX_CUSTOM_ICO_DIM) {
                        return Some(raw);
                    }
                }
            }
            decode_wic_bytes(&bytes)
        }
        CustomIconKind::Raster => decode_wic_bytes(&bytes),
    }
}

fn fill_rounded_rect_v_gradient(
    surface: &CompositionSurface,
    rect: D2D_RECT_F,
    radius: f32,
    top_rgba: (f32, f32, f32, f32),
    bot_rgba: (f32, f32, f32, f32),
) {
    let stops = [
        D2D1_GRADIENT_STOP {
            position: 0.0,
            color: D2D1_COLOR_F {
                r: top_rgba.0,
                g: top_rgba.1,
                b: top_rgba.2,
                a: top_rgba.3,
            },
        },
        D2D1_GRADIENT_STOP {
            position: 1.0,
            color: D2D1_COLOR_F {
                r: bot_rgba.0,
                g: bot_rgba.1,
                b: bot_rgba.2,
                a: bot_rgba.3,
            },
        },
    ];
    let cx = (rect.left + rect.right) * 0.5;
    let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
        startPoint: D2D_POINT_2F { x: cx, y: rect.top },
        endPoint: D2D_POINT_2F {
            x: cx,
            y: rect.bottom,
        },
    };
    let rr = D2D1_ROUNDED_RECT {
        rect,
        radiusX: radius,
        radiusY: radius,
    };
    unsafe {
        if let Ok(collection) = surface.dc.CreateGradientStopCollection(
            &stops,
            D2D1_COLOR_SPACE_SRGB,
            D2D1_COLOR_SPACE_SRGB,
            D2D1_BUFFER_PRECISION_8BPC_UNORM,
            D2D1_EXTEND_MODE_CLAMP,
            D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED,
        ) {
            if let Ok(brush) = surface
                .dc
                .CreateLinearGradientBrush(&props, None, &collection)
            {
                surface.dc.FillRoundedRectangle(&rr, &brush);
                return;
            }
        }
    }
    surface.fill_rounded_rect(
        rect,
        radius,
        (
            (top_rgba.0 + bot_rgba.0) * 0.5,
            (top_rgba.1 + bot_rgba.1) * 0.5,
            (top_rgba.2 + bot_rgba.2) * 0.5,
            (top_rgba.3 + bot_rgba.3) * 0.5,
        ),
    );
}

fn stroke_rounded_rect_top_left_specular(
    surface: &CompositionSurface,
    rect: D2D_RECT_F,
    radius: f32,
    width: f32,
    top_left_a: f32,
    bot_right_a: f32,
) {
    let stops = [
        D2D1_GRADIENT_STOP {
            position: 0.0,
            color: D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: top_left_a,
            },
        },
        D2D1_GRADIENT_STOP {
            position: 0.55,
            color: D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: (top_left_a + bot_right_a) * 0.45,
            },
        },
        D2D1_GRADIENT_STOP {
            position: 1.0,
            color: D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: bot_right_a,
            },
        },
    ];
    let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
        startPoint: D2D_POINT_2F {
            x: rect.left,
            y: rect.top,
        },
        endPoint: D2D_POINT_2F {
            x: rect.right,
            y: rect.bottom,
        },
    };
    let rr = D2D1_ROUNDED_RECT {
        rect,
        radiusX: radius,
        radiusY: radius,
    };
    unsafe {
        if let Ok(collection) = surface.dc.CreateGradientStopCollection(
            &stops,
            D2D1_COLOR_SPACE_SRGB,
            D2D1_COLOR_SPACE_SRGB,
            D2D1_BUFFER_PRECISION_8BPC_UNORM,
            D2D1_EXTEND_MODE_CLAMP,
            D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED,
        ) {
            if let Ok(brush) = surface
                .dc
                .CreateLinearGradientBrush(&props, None, &collection)
            {
                surface.dc.DrawRoundedRectangle(&rr, &brush, width, None);
                return;
            }
        }
    }
    surface.stroke_rounded_rect(rect, radius, width, (1.0, 1.0, 1.0, top_left_a));
}

/// Renders a vibrant glossy color-coded squircle with vertical linear gradient,
/// upper-half specular sheen, and crisp 1px top-left specular rim.
/// Shared by Dock Stacks, `StackPopup` header badge, and Settings stack pills.
pub fn draw_glossy_stack_squircle(
    surface: &CompositionSurface,
    rect: D2D_RECT_F,
    radius: f32,
    top_rgb: (f32, f32, f32),
    bot_rgb: (f32, f32, f32),
    alpha: f32,
    hovered: bool,
) {
    let lift = if hovered { 0.06 } else { 0.0 };
    let t_rgb = (
        (top_rgb.0 + (1.0 - top_rgb.0) * lift).min(1.0),
        (top_rgb.1 + (1.0 - top_rgb.1) * lift).min(1.0),
        (top_rgb.2 + (1.0 - top_rgb.2) * lift).min(1.0),
    );
    let b_rgb = (
        (bot_rgb.0 + (1.0 - bot_rgb.0) * (lift * 0.65)).min(1.0),
        (bot_rgb.1 + (1.0 - bot_rgb.1) * (lift * 0.65)).min(1.0),
        (bot_rgb.2 + (1.0 - bot_rgb.2) * (lift * 0.65)).min(1.0),
    );

    // 1. Vibrant vertical linear gradient body
    fill_rounded_rect_v_gradient(
        surface,
        rect,
        radius,
        (t_rgb.0, t_rgb.1, t_rgb.2, alpha),
        (b_rgb.0, b_rgb.1, b_rgb.2, alpha),
    );

    // 2. Upper-half glossy specular highlight (rgba(255,255,255,0.28 -> 0.0))
    let w = (rect.right - rect.left).max(0.0);
    let h = (rect.bottom - rect.top).max(0.0);
    if w >= 6.0 && h >= 6.0 {
        let sheen_a = (if hovered { 0.34 } else { 0.28 }) * alpha;
        let sheen_r = rect_f(rect.left, rect.top, w, h * 0.52);
        if surface.push_rounded_clip(rect, radius) {
            fill_rounded_rect_v_gradient(
                surface,
                sheen_r,
                0.0,
                (1.0, 1.0, 1.0, sheen_a),
                (1.0, 1.0, 1.0, 0.0),
            );
            surface.pop_rounded_clip();
        }
    }

    // 3. Crisp 1px bright top-left specular rim
    let inset = rect_f(
        rect.left + 0.5,
        rect.top + 0.5,
        (w - 1.0).max(1.0),
        (h - 1.0).max(1.0),
    );
    let rim_r = (radius - 0.5).max(1.2);
    let rim_w = if w < 18.0 { 0.85 } else { 1.0 };
    stroke_rounded_rect_top_left_specular(
        surface,
        inset,
        rim_r,
        rim_w,
        (if hovered { 0.52 } else { 0.38 }) * alpha,
        (if hovered { 0.22 } else { 0.14 }) * alpha,
    );
}

/// Renders a crisp monochrome vector glyph for any `StackIcon` centered at `(cx, cy)`.
/// Shared by Dock Stacks, `StackPopup` header icon badge, and Settings stack rows.
pub fn draw_stack_glyph_preview(
    surface: &CompositionSurface,
    icon: StackIcon,
    cx: f32,
    cy: f32,
    size: f32,
    col: (f32, f32, f32, f32),
) {
    let s = size.clamp(8.0, 64.0);
    let u = s * 0.5;
    let sw = (s * 0.105).clamp(1.15, 2.2);
    let soft = (col.0, col.1, col.2, col.3 * 0.18);
    let mid = (col.0, col.1, col.2, col.3 * 0.74);

    match icon {
        StackIcon::Folder | StackIcon::Auto => {
            let tab_r = (s * 0.09).clamp(1.2, 2.8);
            surface.fill_rounded_rect(
                rect_f(cx - u * 0.90, cy - u * 0.68, u * 0.80, u * 0.38),
                tab_r,
                (col.0 * 0.84, col.1 * 0.86, col.2 * 0.90, col.3 * 0.92),
            );
            let pocket_r = (s * 0.13).clamp(1.6, 4.0);
            surface.fill_rounded_rect(
                rect_f(cx - u * 0.90, cy - u * 0.36, u * 1.80, u * 1.08),
                pocket_r,
                col,
            );
            surface.draw_line(
                cx - u * 0.72,
                cy - u * 0.24,
                cx + u * 0.72,
                cy - u * 0.24,
                (sw * 0.62).max(0.8),
                (1.0, 1.0, 1.0, col.3 * 0.44),
            );
        }
        StackIcon::Downloads => {
            let arrow_sw = sw * 1.12;
            // Downward arrow shaft + chevron head
            surface.draw_line(cx, cy - u * 0.82, cx, cy + u * 0.28, arrow_sw, col);
            surface.draw_line(cx - u * 0.46, cy - u * 0.12, cx, cy + u * 0.32, arrow_sw, col);
            surface.draw_line(cx + u * 0.46, cy - u * 0.12, cx, cy + u * 0.32, arrow_sw, col);
            // Crisp U-shaped tray bracket
            let tray_sw = sw * 1.08;
            surface.draw_line(cx - u * 0.82, cy + u * 0.34, cx - u * 0.82, cy + u * 0.78, tray_sw, col);
            surface.draw_line(cx - u * 0.82, cy + u * 0.78, cx + u * 0.82, cy + u * 0.78, tray_sw, col);
            surface.draw_line(cx + u * 0.82, cy + u * 0.34, cx + u * 0.82, cy + u * 0.78, tray_sw, col);
        }
        StackIcon::Documents => {
            let page_r = (s * 0.08).clamp(1.0, 2.4);
            surface.fill_rounded_rect(
                rect_f(cx - u * 0.66, cy - u * 0.82, u * 1.32, u * 1.64),
                page_r,
                soft,
            );
            // Folded-corner page outline
            surface.draw_line(cx - u * 0.66, cy - u * 0.82, cx - u * 0.66, cy + u * 0.82, sw, col);
            surface.draw_line(cx - u * 0.66, cy + u * 0.82, cx + u * 0.66, cy + u * 0.82, sw, col);
            surface.draw_line(cx + u * 0.66, cy + u * 0.82, cx + u * 0.66, cy - u * 0.32, sw, col);
            surface.draw_line(cx - u * 0.66, cy - u * 0.82, cx + u * 0.16, cy - u * 0.82, sw, col);
            surface.draw_line(cx + u * 0.16, cy - u * 0.82, cx + u * 0.66, cy - u * 0.32, sw, col);
            // Inner dog-ear fold crease
            surface.draw_line(cx + u * 0.16, cy - u * 0.82, cx + u * 0.16, cy - u * 0.32, sw * 0.85, mid);
            surface.draw_line(cx + u * 0.16, cy - u * 0.32, cx + u * 0.66, cy - u * 0.32, sw * 0.85, mid);
            // Two interior text lines
            surface.draw_line(cx - u * 0.36, cy + u * 0.08, cx + u * 0.36, cy + u * 0.08, sw * 0.90, col);
            surface.draw_line(cx - u * 0.36, cy + u * 0.44, cx + u * 0.18, cy + u * 0.44, sw * 0.90, col);
        }
        StackIcon::Code => {
            let b_sw = sw * 1.10;
            // Left angle bracket `<`
            surface.draw_line(cx - u * 0.44, cy - u * 0.46, cx - u * 0.90, cy, b_sw, col);
            surface.draw_line(cx - u * 0.90, cy, cx - u * 0.44, cy + u * 0.46, b_sw, col);
            // Center slash `/`
            surface.draw_line(cx + u * 0.16, cy - u * 0.66, cx - u * 0.16, cy + u * 0.66, sw * 1.05, col);
            // Right angle bracket `>`
            surface.draw_line(cx + u * 0.44, cy - u * 0.46, cx + u * 0.90, cy, b_sw, col);
            surface.draw_line(cx + u * 0.90, cy, cx + u * 0.44, cy + u * 0.46, b_sw, col);
        }
        StackIcon::Pictures => {
            let frame = rect_f(cx - u * 0.86, cy - u * 0.70, u * 1.72, u * 1.40);
            let frame_r = (s * 0.15).clamp(1.8, 3.6);
            surface.fill_rounded_rect(frame, frame_r, soft);
            surface.stroke_rounded_rect(frame, frame_r, sw, col);
            let sun_r = (u * 0.17).max(1.2);
            surface.fill_ellipse(cx - u * 0.38, cy - u * 0.26, sun_r, sun_r, col);
            surface.fill_triangle(
                (cx - u * 0.70, cy + u * 0.56),
                (cx - u * 0.32, cy + u * 0.06),
                (cx - u * 0.04, cy + u * 0.56),
                mid,
            );
            surface.fill_triangle(
                (cx - u * 0.06, cy + u * 0.56),
                (cx + u * 0.28, cy - u * 0.16),
                (cx + u * 0.70, cy + u * 0.56),
                col,
            );
        }
        StackIcon::Music => {
            let rx = (u * 0.26).max(1.6);
            let ry = (u * 0.20).max(1.3);
            surface.fill_ellipse(cx - u * 0.46, cy + u * 0.54, rx, ry, col);
            surface.fill_ellipse(cx + u * 0.42, cy + u * 0.38, rx, ry, col);
            surface.draw_line(cx - u * 0.22, cy + u * 0.50, cx - u * 0.22, cy - u * 0.54, sw * 1.05, col);
            surface.draw_line(cx + u * 0.66, cy + u * 0.34, cx + u * 0.66, cy - u * 0.72, sw * 1.05, col);
            surface.draw_line(cx - u * 0.22, cy - u * 0.54, cx + u * 0.66, cy - u * 0.72, sw * 1.55, col);
        }
        StackIcon::Videos => {
            let frame = rect_f(cx - u * 0.86, cy - u * 0.68, u * 1.72, u * 1.36);
            let frame_r = (s * 0.18).clamp(2.0, 4.0);
            surface.fill_rounded_rect(frame, frame_r, soft);
            surface.stroke_rounded_rect(frame, frame_r, sw, col);
            surface.fill_triangle(
                (cx - u * 0.24, cy - u * 0.36),
                (cx - u * 0.24, cy + u * 0.36),
                (cx + u * 0.44, cy),
                col,
            );
        }
        StackIcon::Desktop => {
            let screen = rect_f(cx - u * 0.88, cy - u * 0.74, u * 1.76, u * 1.12);
            let screen_r = (s * 0.13).clamp(1.6, 3.2);
            surface.fill_rounded_rect(screen, screen_r, soft);
            surface.stroke_rounded_rect(screen, screen_r, sw, col);
            surface.draw_line(cx, cy + u * 0.38, cx, cy + u * 0.76, sw * 1.12, col);
            surface.draw_line(cx - u * 0.44, cy + u * 0.78, cx + u * 0.44, cy + u * 0.78, sw * 1.12, col);
        }
        StackIcon::Games => {
            let body = rect_f(cx - u * 0.90, cy - u * 0.46, u * 1.80, u * 0.96);
            let body_r = u * 0.44;
            surface.fill_rounded_rect(body, body_r, soft);
            surface.stroke_rounded_rect(body, body_r, sw, col);
            // Subtle shoulder bumpers
            surface.draw_line(cx - u * 0.54, cy - u * 0.62, cx - u * 0.26, cy - u * 0.62, sw * 0.85, mid);
            surface.draw_line(cx + u * 0.26, cy - u * 0.62, cx + u * 0.54, cy - u * 0.62, sw * 0.85, mid);
            // D-pad cross on left
            let dy = cy + u * 0.02;
            surface.draw_line(cx - u * 0.62, dy, cx - u * 0.22, dy, sw * 0.95, col);
            surface.draw_line(cx - u * 0.42, dy - u * 0.20, cx - u * 0.42, dy + u * 0.20, sw * 0.95, col);
            // Action button dots on right
            let dot_r = (u * 0.13).max(1.1);
            surface.fill_ellipse(cx + u * 0.48, cy - u * 0.10, dot_r, dot_r, col);
            surface.fill_ellipse(cx + u * 0.24, cy + u * 0.16, dot_r, dot_r, col);
        }
        StackIcon::Star => {
            let outer_r = u * 0.88;
            let inner_r = u * 0.38;
            surface.fill_ellipse(cx, cy, inner_r * 0.85, inner_r * 0.85, soft);
            let mut pts = [(0.0f32, 0.0f32); 10];
            for (i, pt) in pts.iter_mut().enumerate() {
                let angle = -std::f32::consts::FRAC_PI_2
                    + (i as f32) * (std::f32::consts::PI / 5.0);
                let r = if i % 2 == 0 { outer_r } else { inner_r };
                *pt = (cx + r * angle.cos(), cy + r * angle.sin());
            }
            for i in 0..10 {
                let (x0, y0) = pts[i];
                let (x1, y1) = pts[(i + 1) % 10];
                surface.draw_line(x0, y0, x1, y1, sw * 1.02, col);
            }
        }
    }
}

/// Computes an inward-facing tooltip rect guaranteed to stay inside the Dock host window bounds.
#[cfg(test)]
fn compute_tooltip_rect(
    pos: DockPosition,
    dock_rect: D2D_RECT_F,
    host_w: f32,
    host_h: f32,
    anchor_x: f32,
    anchor_y: f32,
    desired_w: f32,
) -> D2D_RECT_F {
    compute_tooltip_rect_with_clearance(
        pos, dock_rect, host_w, host_h, anchor_x, anchor_y, desired_w, 0.0,
    )
}

#[allow(clippy::too_many_arguments)]
fn compute_tooltip_rect_with_clearance(
    pos: DockPosition,
    dock_rect: D2D_RECT_F,
    host_w: f32,
    host_h: f32,
    anchor_x: f32,
    anchor_y: f32,
    desired_w: f32,
    extra_inward: f32,
) -> D2D_RECT_F {
    let tip_h = 24.0;
    let pad = extra_inward.max(0.0);
    match pos {
        DockPosition::Bottom => {
            let tip_w = desired_w.min((host_w - 8.0).max(48.0));
            let tip_x = (anchor_x - tip_w * 0.5).clamp(4.0, (host_w - tip_w - 4.0).max(4.0));
            let tip_y = (dock_rect.top - 34.0 - pad).max(2.0);
            rect_f(tip_x, tip_y, tip_w, tip_h)
        }
        DockPosition::Top => {
            let tip_w = desired_w.min((host_w - 8.0).max(48.0));
            let tip_x = (anchor_x - tip_w * 0.5).clamp(4.0, (host_w - tip_w - 4.0).max(4.0));
            let tip_y = (dock_rect.bottom + 10.0 + pad).min((host_h - tip_h - 2.0).max(2.0));
            rect_f(tip_x, tip_y, tip_w, tip_h)
        }
        DockPosition::Left => {
            let tip_x = (dock_rect.right + 10.0 + pad).min((host_w - 52.0).max(4.0));
            let max_w = (host_w - tip_x - 4.0).max(48.0);
            let tip_w = desired_w.min(max_w);
            let tip_y = (anchor_y - tip_h * 0.5).clamp(4.0, (host_h - tip_h - 4.0).max(4.0));
            rect_f(tip_x, tip_y, tip_w, tip_h)
        }
        DockPosition::Right => {
            let max_w = (dock_rect.left - 14.0 - pad).max(48.0);
            let tip_w = desired_w.min(max_w);
            let tip_x = (dock_rect.left - 10.0 - pad - tip_w).max(4.0);
            let tip_y = (anchor_y - tip_h * 0.5).clamp(4.0, (host_h - tip_h - 4.0).max(4.0));
            rect_f(tip_x, tip_y, tip_w, tip_h)
        }
    }
}

/// Computes the Liquid Glass droplet target `(center_x, center_y, width, height, accent_rgb)`
/// for a hovered Dock item on either horizontal (`Bottom`/`Top`) or vertical (`Left`/`Right`) docks.
fn droplet_target_for_zone(
    z: &HitZone,
    dock_thickness: f32,
    vertical: bool,
) -> (f32, f32, f32, f32, (f32, f32, f32)) {
    let cx = (z.visual_rect.left + z.visual_rect.right) * 0.5;
    let cy = (z.visual_rect.top + z.visual_rect.bottom) * 0.5;
    let raw_w = z.visual_rect.right - z.visual_rect.left;
    let raw_h = z.visual_rect.bottom - z.visual_rect.top;
    let max_cross = (dock_thickness - 4.0).max(28.0);
    let (w, h) = match z.action {
        DockAction::ToggleStartMenu
        | DockAction::ToggleSpotlight
        | DockAction::ToggleAudioPopup
        | DockAction::ToggleTrayPopup
        | DockAction::ToggleStack(_)
        | DockAction::OpenRecycleBin => {
            if vertical {
                let d = raw_w.min(raw_h).clamp(28.0, 36.0).min(max_cross);
                (d, d)
            } else {
                let w = raw_w.clamp(30.0, 36.0);
                let h = raw_h.clamp(30.0, 36.0).min(w);
                (w, h)
            }
        }
        DockAction::ToggleStatsPopup | DockAction::ToggleClockPopup => {
            if vertical {
                (raw_w.clamp(28.0, max_cross), raw_h.clamp(28.0, 60.0))
            } else {
                (raw_w.clamp(28.0, 150.0), raw_h.clamp(28.0, max_cross))
            }
        }
        DockAction::ActivateApp(_) | DockAction::AdjustVolume(_) => {
            if vertical {
                (raw_w.clamp(28.0, max_cross), raw_h.clamp(26.0, 56.0))
            } else {
                (raw_w.clamp(26.0, 150.0), raw_h.clamp(28.0, max_cross))
            }
        }
    };
    (cx, cy, w, h, z.accent)
}

/// Extracts the dominant vibrant RGB accent color from a premultiplied BGRA app icon
/// using hue-bucketed chromatic weighting so warm/vivid brand colors glow cleanly on glass.
fn extract_dominant_accent(raw: &RawIcon) -> (f32, f32, f32) {
    let w = raw.width as usize;
    let h = raw.height as usize;
    if w == 0 || h == 0 || raw.bgra.len() < w.saturating_mul(h).saturating_mul(4) {
        return DEFAULT_PLATINUM_ACCENT;
    }

    // 12 hue buckets (30° each) prevent opposite colors from cancelling into grey
    let mut bucket_w = [0.0f32; 12];
    let mut bucket_r = [0.0f32; 12];
    let mut bucket_g = [0.0f32; 12];
    let mut bucket_b = [0.0f32; 12];

    let step = if w >= 32 { 2 } else { 1 };
    let mut y = 0;
    while y < h {
        let mut x = 0;
        while x < w {
            let idx = (y * w + x) * 4;
            let a_u8 = raw.bgra[idx + 3];
            if a_u8 >= 48 {
                let a = a_u8 as f32 / 255.0;
                let b = (raw.bgra[idx] as f32 / 255.0 / a).clamp(0.0, 1.0);
                let g = (raw.bgra[idx + 1] as f32 / 255.0 / a).clamp(0.0, 1.0);
                let r = (raw.bgra[idx + 2] as f32 / 255.0 / a).clamp(0.0, 1.0);

                let max_c = r.max(g).max(b);
                let min_c = r.min(g).min(b);
                let delta = max_c - min_c;
                let sat = if max_c > 1e-4 { delta / max_c } else { 0.0 };

                if sat > 0.18 && max_c > 0.14 {
                    let hue = if delta <= 1e-4 {
                        0.0
                    } else if (max_c - r).abs() < 1e-5 {
                        ((g - b) / delta).rem_euclid(6.0) * 60.0
                    } else if (max_c - g).abs() < 1e-5 {
                        (((b - r) / delta) + 2.0) * 60.0
                    } else {
                        (((r - g) / delta) + 4.0) * 60.0
                    };
                    let bin = ((hue / 30.0).floor() as usize).min(11);
                    let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                    let lum_w = (1.0 - (lum - 0.52).abs() * 1.1).clamp(0.25, 1.0);
                    let weight = a * sat * sat * lum_w;
                    bucket_w[bin] += weight;
                    bucket_r[bin] += r * weight;
                    bucket_g[bin] += g * weight;
                    bucket_b[bin] += b * weight;
                }
            }
            x += step;
        }
        y += step;
    }

    let mut best_bin = 0usize;
    let mut best_w = 0.0f32;
    for (i, &weight) in bucket_w.iter().enumerate() {
        if weight > best_w {
            best_w = weight;
            best_bin = i;
        }
    }

    if best_w <= 0.15 {
        return DEFAULT_PLATINUM_ACCENT;
    }

    let r = (bucket_r[best_bin] / best_w).clamp(0.0, 1.0);
    let g = (bucket_g[best_bin] / best_w).clamp(0.0, 1.0);
    let b = (bucket_b[best_bin] / best_w).clamp(0.0, 1.0);

    // Gently lift dark saturated colors so they read clearly as luminous glass rim light
    let peak = r.max(g).max(b).max(0.001);
    let lift = if peak < 0.88 { 0.88 / peak } else { 1.0 };
    (
        (r * lift).clamp(0.0, 1.0),
        (g * lift).clamp(0.0, 1.0),
        (b * lift).clamp(0.0, 1.0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::StackColor;

    #[test]
    fn drag_from_magnified_slot_does_not_jump_at_threshold_and_reorders_past_midpoint() {
        let slots = vec![
            ("pin:a".to_string(), 100.0),
            ("pin:b".to_string(), 146.0),
            ("pin:c".to_string(), 202.0), // magnified icon center
            ("pin:d".to_string(), 258.0),
        ];

        assert_eq!(compute_drag_target_index(209.0, &slots), Some(2));
        assert_eq!(compute_drag_target_index(195.0, &slots), Some(2));
        assert_eq!(compute_drag_target_index(229.0, &slots), Some(2));
        assert_eq!(compute_drag_target_index(231.0, &slots), Some(3));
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
                visual_rect: rect_f(100.0, 20.0, 40.0, 40.0),
                action: DockAction::ActivateApp(0),
                accent: DEFAULT_PLATINUM_ACCENT,
                tooltip: None,
            },
            HitZone {
                rect: rect_f(140.0, 20.0, 40.0, 40.0),
                visual_rect: rect_f(140.0, 20.0, 40.0, 40.0),
                action: DockAction::ActivateApp(1),
                accent: DEFAULT_PLATINUM_ACCENT,
                tooltip: None,
            },
        ];
        let slots = vec![("pin:a".to_string(), 120.0), ("pin:b".to_string(), 160.0)];

        let mut ptr = DockPointerState::default();
        assert!(ptr.on_mouse_down(120.0, 40.0, false, &hits, &items));
        let (became_active, _) = ptr.on_mouse_move(130.0, 40.0, true, &items, &slots, 100.0, 40.0);
        assert!(became_active);
        assert!(ptr.is_dragging());

        let (_, reorder) = ptr.on_mouse_move(165.0, 40.0, false, &items, &slots, 100.0, 40.0);
        assert!(reorder.is_none());
        assert!(!ptr.is_dragging());
        assert!(!ptr.press_active);
    }

    #[test]
    fn vertical_drag_to_reorder_tracks_y_axis_and_reorders_past_midpoint() {
        let items = vec![dummy_item("pin:a"), dummy_item("pin:b"), dummy_item("pin:c")];
        let hits = vec![
            HitZone {
                rect: rect_f(0.0, 100.0, 60.0, 40.0),
                visual_rect: rect_f(8.0, 102.0, 48.0, 36.0),
                action: DockAction::ActivateApp(0),
                accent: DEFAULT_PLATINUM_ACCENT,
                tooltip: None,
            },
            HitZone {
                rect: rect_f(0.0, 140.0, 60.0, 40.0),
                visual_rect: rect_f(8.0, 142.0, 48.0, 36.0),
                action: DockAction::ActivateApp(1),
                accent: DEFAULT_PLATINUM_ACCENT,
                tooltip: None,
            },
            HitZone {
                rect: rect_f(0.0, 180.0, 60.0, 40.0),
                visual_rect: rect_f(8.0, 182.0, 48.0, 36.0),
                action: DockAction::ActivateApp(2),
                accent: DEFAULT_PLATINUM_ACCENT,
                tooltip: None,
            },
        ];
        let slots = vec![
            ("pin:a".to_string(), 120.0),
            ("pin:b".to_string(), 160.0),
            ("pin:c".to_string(), 200.0),
        ];

        let mut ptr = DockPointerState::default();
        assert!(ptr.on_mouse_down(24.0, 120.0, true, &hits, &items));
        // Small X jitter must NOT activate a vertical drag
        let (active_x, _) = ptr.on_mouse_move(44.0, 122.0, true, &items, &slots, 100.0, 40.0);
        assert!(!active_x);
        assert!(!ptr.is_dragging());

        // Moving >= 6px along Y activates vertical drag; past midpoint 140 reorders to index 1
        let (active_y, reorder) = ptr.on_mouse_move(24.0, 152.0, true, &items, &slots, 100.0, 40.0);
        assert!(active_y);
        assert!(ptr.is_dragging());
        assert_eq!(reorder, Some(("pin:a".to_string(), 1)));
    }

    #[test]
    fn mouse_up_after_cancel_drag_does_not_fire_click() {
        let items = vec![dummy_item("pin:a")];
        let hits = vec![HitZone {
            rect: rect_f(100.0, 20.0, 40.0, 40.0),
            visual_rect: rect_f(100.0, 20.0, 40.0, 40.0),
            action: DockAction::ActivateApp(0),
            accent: DEFAULT_PLATINUM_ACCENT,
            tooltip: None,
        }];

        let mut ptr = DockPointerState::default();
        assert!(ptr.on_mouse_down(120.0, 40.0, false, &hits, &items));
        assert!(ptr.press_active);

        ptr.cancel_drag();
        assert!(!ptr.press_active);
        assert!(!ptr.is_dragging());

        let (was_drag, act) = ptr.on_mouse_up(Some(DockAction::ActivateApp(0)));
        assert!(!was_drag);
        assert_eq!(act, None);

        let (was_drag2, act2) = ptr.on_mouse_up(Some(DockAction::ToggleStartMenu));
        assert!(!was_drag2);
        assert_eq!(act2, None);
    }

    #[test]
    fn dominant_accent_extracts_vibrant_color_and_falls_back_for_monochrome() {
        let mut orange_bgra = Vec::with_capacity(8 * 8 * 4);
        for _ in 0..(8 * 8) {
            orange_bgra.extend_from_slice(&[20, 120, 245, 255]);
        }
        let orange = extract_dominant_accent(&RawIcon {
            width: 8,
            height: 8,
            bgra: orange_bgra,
        });
        assert!(orange.0 > 0.85 && orange.1 > 0.35 && orange.1 < 0.75 && orange.2 < 0.25);

        let mut grey_bgra = Vec::with_capacity(8 * 8 * 4);
        for _ in 0..(8 * 8) {
            grey_bgra.extend_from_slice(&[190, 190, 190, 255]);
        }
        let mono = extract_dominant_accent(&RawIcon {
            width: 8,
            height: 8,
            bgra: grey_bgra,
        });
        assert_eq!(mono, DEFAULT_PLATINUM_ACCENT);

        let empty = extract_dominant_accent(&RawIcon {
            width: 4,
            height: 4,
            bgra: vec![0u8; 4 * 4 * 4],
        });
        assert_eq!(empty, DEFAULT_PLATINUM_ACCENT);
    }

    #[test]
    fn droplet_targets_fit_utility_orbs_wide_pills_and_apps_cleanly() {
        let dock_h = 48.0;
        let audio_zone = HitZone {
            rect: rect_f(498.0, 10.0, 38.0, 56.0),
            visual_rect: rect_f(499.0, 17.0, 34.0, 34.0),
            action: DockAction::ToggleAudioPopup,
            accent: DEFAULT_PLATINUM_ACCENT,
            tooltip: None,
        };
        let stats_zone = HitZone {
            rect: rect_f(538.0, 10.0, 114.0, 56.0),
            visual_rect: rect_f(538.0, 15.0, 114.0, 38.0),
            action: DockAction::ToggleStatsPopup,
            accent: DEFAULT_PLATINUM_ACCENT,
            tooltip: None,
        };
        let clock_zone = HitZone {
            rect: rect_f(657.0, 10.0, 92.0, 56.0),
            visual_rect: rect_f(657.0, 15.0, 92.0, 38.0),
            action: DockAction::ToggleClockPopup,
            accent: DEFAULT_PLATINUM_ACCENT,
            tooltip: None,
        };
        let app_zone = HitZone {
            rect: rect_f(200.0, 0.0, 40.0, 60.0),
            visual_rect: rect_f(201.0, 13.0, 38.0, 42.0),
            action: DockAction::ActivateApp(0),
            accent: DEFAULT_PLATINUM_ACCENT,
            tooltip: None,
        };

        let (acx, _, aw, ah, _) = droplet_target_for_zone(&audio_zone, dock_h, false);
        assert_eq!(aw, 34.0);
        assert_eq!(ah, 34.0);
        assert!(acx + aw * 0.5 < stats_zone.visual_rect.left);

        let (_, _, sw, sh, _) = droplet_target_for_zone(&stats_zone, dock_h, false);
        assert_eq!(sw, 114.0);
        assert_eq!(sh, 38.0);
        let (_, _, cw, ch, _) = droplet_target_for_zone(&clock_zone, dock_h, false);
        assert_eq!(cw, 92.0);
        assert_eq!(ch, 38.0);

        let (_, _, app_w, app_h, _) = droplet_target_for_zone(&app_zone, dock_h, false);
        assert_eq!(app_w, 38.0);
        assert_eq!(app_h, 42.0);
    }

    #[test]
    fn vertical_droplet_targets_and_inward_tooltips_stay_within_bounds() {
        let dock_w = 48.0;
        let side_stats = HitZone {
            rect: rect_f(0.0, 420.0, 56.0, 48.0),
            visual_rect: rect_f(12.0, 421.0, 40.0, 46.0),
            action: DockAction::ToggleStatsPopup,
            accent: DEFAULT_PLATINUM_ACCENT,
            tooltip: None,
        };
        let (cx, cy, w, h, _) = droplet_target_for_zone(&side_stats, dock_w, true);
        assert_eq!(cx, 32.0);
        assert_eq!(cy, 444.0);
        assert_eq!(w, 40.0);
        assert_eq!(h, 46.0);

        // Left dock tooltip opens strictly right of dock and stays inside 240px host
        let left_dock = compute_dock_capsule_rect(DockPosition::Left, 240.0, 900.0, 520.0, 48.0, 8.0, 0.0);
        let left_tip = compute_tooltip_rect(DockPosition::Left, left_dock, 240.0, 900.0, 32.0, 300.0, 140.0);
        assert!(left_tip.left >= left_dock.right + 9.0);
        assert!(left_tip.right <= 236.0);

        // Right dock tooltip opens strictly left of dock and stays >= 4px
        let right_dock = compute_dock_capsule_rect(DockPosition::Right, 240.0, 900.0, 520.0, 48.0, 8.0, 0.0);
        let right_tip = compute_tooltip_rect(DockPosition::Right, right_dock, 240.0, 900.0, 208.0, 300.0, 140.0);
        assert!(right_tip.right <= right_dock.left - 9.0);
        assert!(right_tip.left >= 4.0);

        // Top dock tooltip opens below dock; Bottom opens above dock
        let top_dock = compute_dock_capsule_rect(DockPosition::Top, 1920.0, 136.0, 720.0, 48.0, 8.0, 0.0);
        let top_tip = compute_tooltip_rect(DockPosition::Top, top_dock, 1920.0, 136.0, 960.0, 32.0, 100.0);
        assert!(top_tip.top >= top_dock.bottom + 9.0);
        assert!(top_tip.bottom <= 134.0);

        let bot_dock = compute_dock_capsule_rect(DockPosition::Bottom, 1920.0, 136.0, 720.0, 48.0, 8.0, 0.0);
        let bot_tip = compute_tooltip_rect(DockPosition::Bottom, bot_dock, 1920.0, 136.0, 960.0, 104.0, 100.0);
        assert!(bot_tip.bottom <= bot_dock.top - 9.0);
        assert!(bot_tip.top >= 2.0);
    }

    #[test]
    fn dock_capsule_rect_slides_off_active_edge_and_vertical_auto_shrink_prevents_clip() {
        // Hidden slide direction pushes capsule off its active edge
        let bot_hidden = compute_dock_capsule_rect(DockPosition::Bottom, 1920.0, 136.0, 600.0, 48.0, 8.0, 1.0);
        assert!(bot_hidden.top >= 136.0);
        let top_hidden = compute_dock_capsule_rect(DockPosition::Top, 1920.0, 136.0, 600.0, 48.0, 8.0, 1.0);
        assert!(top_hidden.bottom <= 0.0);
        let left_hidden = compute_dock_capsule_rect(DockPosition::Left, 240.0, 1080.0, 500.0, 48.0, 8.0, 1.0);
        assert!(left_hidden.right <= 0.0);
        let right_hidden = compute_dock_capsule_rect(DockPosition::Right, 240.0, 1080.0, 500.0, 48.0, 8.0, 1.0);
        assert!(right_hidden.left >= 240.0);

        // Inward lift directions
        assert_eq!(inward_lift_offset(DockPosition::Bottom, 10.0), (0.0, -10.0));
        assert_eq!(inward_lift_offset(DockPosition::Top, 10.0), (0.0, 10.0));
        assert_eq!(inward_lift_offset(DockPosition::Left, 10.0), (10.0, 0.0));
        assert_eq!(inward_lift_offset(DockPosition::Right, 10.0), (-10.0, 0.0));

        // 18 pinned apps on a 768px tall screen must auto-shrink to fit strictly within [8, 760]
        let fixed_h = 296.0;
        let avail_apps_h = 768.0 - 16.0 - fixed_h;
        let (slot, icon, _) = compute_app_slot_metrics(18, avail_apps_h, 48.0, true);
        assert!(slot < 40.0);
        assert!(slot >= 22.0);
        assert!(icon <= slot);
        assert!(fixed_h + 18.0 * slot <= 768.0 - 16.0 + 0.5);
    }

    #[test]
    fn liquid_lift_and_pulse_directions_settle_and_disabled_noop() {
        let mut items = vec![dummy_item("pin:code")];
        let accents = HashMap::new();

        // Disabled config must be a no-op
        let disabled_cfg = AppConfig {
            launch_animation_enabled: false,
            ..AppConfig::default()
        };
        let mut anims = HashMap::new();
        trigger_launch_anim_in(&mut anims, 0, &items, &accents, &disabled_cfg);
        assert!(anims.is_empty());

        // Enabled config triggers animation
        let enabled_cfg = AppConfig {
            launch_animation_enabled: true,
            ..AppConfig::default()
        };
        trigger_launch_anim_in(&mut anims, 0, &items, &accents, &enabled_cfg);
        assert_eq!(anims.len(), 1);

        // During first 75ms: tactile press dip (negative lift, scale < 1.0)
        for _ in 0..3 {
            assert!(step_launch_anims(&mut anims, 0.016, &items));
        }
        let press_anim = anims.get("pin:code").unwrap();
        assert!(press_anim.lift.value < 0.0, "expected initial press dip, got {}", press_anim.lift.value);
        assert!(press_anim.scale_factor() < 1.0, "expected initial compression, got {}", press_anim.scale_factor());

        // Advance to peak inward lift (~220ms) and verify all 4 dock edge directions
        for _ in 0..12 {
            assert!(step_launch_anims(&mut anims, 0.016, &items));
        }
        let peak_anim = anims.get("pin:code").unwrap();
        assert!(peak_anim.lift.value > 6.0, "expected upward surge, got {}", peak_anim.lift.value);
        assert!(peak_anim.lift_offset(DockPosition::Bottom).1 < -6.0);
        assert!(peak_anim.lift_offset(DockPosition::Top).1 > 6.0);
        assert!(peak_anim.lift_offset(DockPosition::Left).0 > 6.0);
        assert!(peak_anim.lift_offset(DockPosition::Right).0 < -6.0);

        // Advance past 1.35s and verify animation settles cleanly and removes itself (0% idle GPU)
        let mut still_running = true;
        for _ in 0..180 {
            still_running = step_launch_anims(&mut anims, 1.0 / 60.0, &items);
            if !still_running {
                break;
            }
        }
        assert!(!still_running);
        assert!(anims.is_empty());

        // Early settle when a new window HWND appears
        trigger_launch_anim_in(&mut anims, 0, &items, &accents, &enabled_cfg);
        for _ in 0..15 {
            step_launch_anims(&mut anims, 1.0 / 60.0, &items);
        }
        items[0].hwnds.push(HWND(std::ptr::dangling_mut()));
        let mut steps_after_open = 0usize;
        while step_launch_anims(&mut anims, 1.0 / 60.0, &items) && steps_after_open < 120 {
            steps_after_open += 1;
        }
        assert!(anims.is_empty());
        assert!(steps_after_open < 90, "should settle promptly after window opens");
    }

    #[test]
    fn dock_stack_hit_zones_and_anchor_rect_work_on_horizontal_and_vertical_docks() {
        let stacks = vec![
            DockStackConfig {
                id: "stack:dl".into(),
                name: "Downloads".into(),
                path: r"C:\Users\demo\Downloads".into(),
                icon: StackIcon::Auto,
                color: StackColor::Auto,
                custom_icon_path: None,
            },
            DockStackConfig {
                id: "stack:docs".into(),
                name: "Documents".into(),
                path: r"C:\Users\demo\Documents".into(),
                icon: StackIcon::Auto,
                color: StackColor::Auto,
                custom_icon_path: None,
            },
        ];

        assert_eq!(compute_stack_strip_len(0, false), 0.0);
        assert_eq!(compute_stack_strip_len(2, false), STACK_STRIP_GAP + 2.0 * HORIZ_STACK_SLOT);
        assert_eq!(compute_stack_strip_len(2, true), STACK_STRIP_GAP + 2.0 * VERT_STACK_SLOT);

        let h_zones = build_stack_hit_zones(
            &stacks,
            false,
            600.0,
            100.0,
            36.0,
            76.0,
            60.0,
            HORIZ_STACK_SLOT,
        );
        assert_eq!(h_zones.len(), 2);
        assert_eq!(h_zones[0].action, DockAction::ToggleStack(0));
        assert_eq!(h_zones[1].action, DockAction::ToggleStack(1));
        let a0 = stack_anchor_rect_from_hits(&h_zones, 0).expect("stack 0 anchor");
        let a1 = stack_anchor_rect_from_hits(&h_zones, 1).expect("stack 1 anchor");
        assert!(a1.left > a0.right);
        assert!(stack_anchor_rect_from_hits(&h_zones, 2).is_none());

        let v_zones = build_stack_hit_zones(
            &stacks,
            true,
            500.0,
            32.0,
            36.0,
            0.0,
            56.0,
            VERT_STACK_SLOT,
        );
        assert_eq!(v_zones.len(), 2);
        let va0 = stack_anchor_rect_from_hits(&v_zones, 0).expect("vertical stack 0 anchor");
        let va1 = stack_anchor_rect_from_hits(&v_zones, 1).expect("vertical stack 1 anchor");
        assert!(va1.top > va0.bottom);

        // Droplet target wraps ToggleStack cleanly
        let (_, _, dw, dh, _) = droplet_target_for_zone(&h_zones[0], 48.0, false);
        assert!((30.0..=36.0).contains(&dw));
        assert!((30.0..=36.0).contains(&dh));
    }

    #[test]
    fn hovered_running_app_returns_some_only_for_running_non_dragged_apps() {
        let mut running = dummy_item("pin:code");
        running.is_running = true;
        running.hwnds.push(HWND(42 as *mut _));

        let idle = dummy_item("pin:notes");

        let mut running_no_hwnds = dummy_item("pin:ghost");
        running_no_hwnds.is_running = true;

        let items = vec![running, idle, running_no_hwnds];
        let hits = vec![
            HitZone {
                rect: rect_f(100.0, 60.0, 40.0, 56.0),
                visual_rect: rect_f(101.0, 70.0, 38.0, 42.0),
                action: DockAction::ActivateApp(0),
                accent: DEFAULT_PLATINUM_ACCENT,
                tooltip: None,
            },
            HitZone {
                rect: rect_f(140.0, 60.0, 40.0, 56.0),
                visual_rect: rect_f(141.0, 70.0, 38.0, 42.0),
                action: DockAction::ActivateApp(1),
                accent: DEFAULT_PLATINUM_ACCENT,
                tooltip: None,
            },
            HitZone {
                rect: rect_f(180.0, 60.0, 40.0, 56.0),
                visual_rect: rect_f(181.0, 70.0, 38.0, 42.0),
                action: DockAction::ActivateApp(2),
                accent: DEFAULT_PLATINUM_ACCENT,
                tooltip: None,
            },
        ];

        // Running app with HWND -> Some
        let anchor = hovered_running_app_from_hits(&hits, Some((120.0, 85.0)), false, &items)
            .expect("expected hovered running app");
        assert_eq!(anchor.item_idx, 0);
        assert_eq!(anchor.rect.left, 101.0);

        // While dragging -> None
        assert!(hovered_running_app_from_hits(&hits, Some((120.0, 85.0)), true, &items).is_none());

        // Non-running app -> None
        assert!(hovered_running_app_from_hits(&hits, Some((160.0, 85.0)), false, &items).is_none());

        // Running app with empty hwnds -> None
        assert!(hovered_running_app_from_hits(&hits, Some((200.0, 85.0)), false, &items).is_none());

        // Mouse outside -> None
        assert!(hovered_running_app_from_hits(&hits, None, false, &items).is_none());
    }

    #[test]
    fn vertical_dock_budgets_stacks_and_apps_together_on_short_scaled_display() {
        // 1080p @ 150% DPI = 720 logical px tall; 4 pinned stacks + 12 apps
        let host_h = 720.0_f32;
        let dock_w = 48.0_f32;
        let fixed_non_item_h = 296.0_f32; // pad_y*2 + top(78) + 6 + audio(36) + stats(48) + clock(36) + bottom(72)
        let max_dock_h = host_h - 16.0;
        let avail_items_h = max_dock_h - fixed_non_item_h;

        let budget = compute_vertical_dock_budget(12, 4, avail_items_h, dock_w);
        assert!(budget.app_slot < 40.0);
        assert!(budget.stack_slot < VERT_STACK_SLOT);
        // App and stack slots scale proportionally together
        let app_ratio = budget.app_slot / 40.0;
        let stack_ratio = budget.stack_slot / VERT_STACK_SLOT;
        assert!((app_ratio - stack_ratio).abs() < 0.01);
        assert!(budget.app_icon_base <= budget.app_slot);
        assert!(budget.stack_icon_base <= budget.stack_slot);

        let total_h = fixed_non_item_h + budget.stacks_total_h + 12.0 * budget.app_slot;
        assert!(
            total_h <= max_dock_h + 0.5,
            "total vertical dock height ({total_h}) must fit within {max_dock_h} without clipping utility controls"
        );

        let capsule = compute_dock_capsule_rect(
            DockPosition::Left,
            240.0,
            host_h,
            total_h,
            dock_w,
            8.0,
            0.0,
        );
        assert!(capsule.top >= 8.0 - 0.5);
        assert!(capsule.bottom <= host_h - 8.0 + 0.5);

        // Even heavier case (4 stacks + 16 apps on 720px height) still fits strictly inside work area
        let dense = compute_vertical_dock_budget(16, 4, avail_items_h, dock_w);
        let dense_total_h = fixed_non_item_h + dense.stacks_total_h + 16.0 * dense.app_slot;
        assert!(dense_total_h <= max_dock_h + 0.5);
    }

    #[test]
    fn only_pinned_or_open_apps_magnify_and_launch_animate_utilities_stay_stationary() {
        let cfg = AppConfig {
            magnification_enabled: true,
            magnification_max_scale: 1.48,
            launch_animation_enabled: true,
            ..AppConfig::default()
        };
        let pinned_app = dummy_item("pin:code");
        let mut open_app = dummy_item("run:notepad");
        open_app.is_pinned = false;
        open_app.is_running = true;
        let items = vec![pinned_app, open_app];
        let base_slot = 40.0_f32;
        let fisheye_sigma = 86.0_f32;

        for pos in [
            DockPosition::Bottom,
            DockPosition::Top,
            DockPosition::Left,
            DockPosition::Right,
        ] {
            let vertical = pos.is_vertical();
            let (host_w, host_h, dock_len) = if vertical {
                (240.0, 900.0, 520.0)
            } else {
                (1920.0, 136.0, 760.0)
            };
            let dock_rect = compute_dock_capsule_rect(pos, host_w, host_h, dock_len, 48.0, 8.0, 0.0);
            let apps_start = if vertical {
                dock_rect.top + 88.0
            } else {
                dock_rect.left + 100.0
            };

            let (app0_center, stack_center, bin_center) = if vertical {
                let mid_x = (dock_rect.left + dock_rect.right) * 0.5;
                let stack_y = dock_rect.bottom - 10.0 - 34.0 - VERT_STACK_SLOT * 0.5;
                let bin_y = dock_rect.bottom - 10.0 - 17.0;
                (
                    (mid_x, apps_start + base_slot * 0.5),
                    (mid_x, stack_y),
                    (mid_x, bin_y),
                )
            } else {
                let mid_y = (dock_rect.top + dock_rect.bottom) * 0.5;
                let stack_x = dock_rect.right - 12.0 - 34.0 - HORIZ_STACK_SLOT * 0.5;
                let bin_x = dock_rect.right - 12.0 - 17.0;
                (
                    (apps_start + base_slot * 0.5, mid_y),
                    (stack_x, mid_y),
                    (bin_x, mid_y),
                )
            };

            let mut icon_springs = vec![Spring::dock_fisheye(1.0); items.len()];

            // 1. Hovering a pinned/open app magnifies it along all 4 edges
            for _ in 0..180 {
                update_app_fisheye_springs(
                    pos,
                    dock_rect,
                    apps_start,
                    base_slot,
                    fisheye_sigma,
                    Some(app0_center),
                    false,
                    false,
                    &cfg,
                    1.0 / 60.0,
                    &mut icon_springs,
                );
            }
            assert!(
                (icon_springs[0].value - cfg.magnification_max_scale).abs() < 0.01,
                "{pos:?}: expected app 0 magnification near {}, got {}",
                cfg.magnification_max_scale,
                icon_springs[0].value
            );

            // 2. Hovering Folder Stack or Recycle Bin leaves all magnification springs flat at 1.0
            for utility_pos in [stack_center, bin_center] {
                for _ in 0..180 {
                    update_app_fisheye_springs(
                        pos,
                        dock_rect,
                        apps_start,
                        base_slot,
                        fisheye_sigma,
                        Some(utility_pos),
                        false,
                        false,
                        &cfg,
                        1.0 / 60.0,
                        &mut icon_springs,
                    );
                }
                assert!(
                    icon_springs
                        .iter()
                        .all(|s| s.is_settled() && (s.value - 1.0).abs() < 1e-4),
                    "{pos:?}: hovering utility icon must not trigger magnification"
                );
            }
        }

        // 3. Liquid Lift & Pulse launch animations only accept real DockAppItem indices
        let accents = HashMap::new();
        let mut anims = HashMap::new();
        trigger_launch_anim_in(&mut anims, 0, &items, &accents, &cfg);
        trigger_launch_anim_in(&mut anims, 1, &items, &accents, &cfg);
        trigger_launch_anim_in(&mut anims, 99, &items, &accents, &cfg);
        assert_eq!(anims.len(), 2);
        assert!(anims.contains_key("pin:code"));
        assert!(anims.contains_key("run:notepad"));

        // Verify they lift and settle cleanly
        for _ in 0..15 {
            assert!(step_launch_anims(&mut anims, 0.016, &items));
        }
        assert!(anims["pin:code"].lift.value > 6.0);
        assert!(anims["run:notepad"].lift.value > 6.0);
        for _ in 0..180 {
            if !step_launch_anims(&mut anims, 1.0 / 60.0, &items) {
                break;
            }
        }
        assert!(anims.is_empty());

        // 4. Folder Stack & Recycle Bin still get clean stationary hover droplet targets
        let stack_zone = HitZone {
            rect: rect_f(600.0, 76.0, HORIZ_STACK_SLOT, 56.0),
            visual_rect: rect_f(601.0, 83.0, 34.0, 34.0),
            action: DockAction::ToggleStack(0),
            accent: DEFAULT_PLATINUM_ACCENT,
            tooltip: Some("Downloads".into()),
        };
        let bin_zone = HitZone {
            rect: rect_f(636.0, 76.0, 38.0, 56.0),
            visual_rect: rect_f(636.0, 83.0, 34.0, 34.0),
            action: DockAction::OpenRecycleBin,
            accent: DEFAULT_PLATINUM_ACCENT,
            tooltip: Some("Recycle Bin".into()),
        };
        let (_, _, sw, sh, _) = droplet_target_for_zone(&stack_zone, 48.0, false);
        let (_, _, bw, bh, _) = droplet_target_for_zone(&bin_zone, 48.0, false);
        assert!((30.0..=36.0).contains(&sw) && (30.0..=36.0).contains(&sh));
        assert!((30.0..=36.0).contains(&bw) && (30.0..=36.0).contains(&bh));
    }

    #[test]
    fn dock_stacks_resolve_distinct_explicit_and_auto_icons_in_hit_zones() {
        let stacks = vec![
            DockStackConfig {
                id: "stack:dl".into(),
                name: "Downloads".into(),
                path: r"C:\Users\demo\Downloads".into(),
                icon: StackIcon::Auto,
                color: StackColor::Auto,
                custom_icon_path: None,
            },
            DockStackConfig {
                id: "stack:dev".into(),
                name: "Projects".into(),
                path: r"D:\Work\Projects".into(),
                icon: StackIcon::Auto,
                color: StackColor::Auto,
                custom_icon_path: None,
            },
            DockStackConfig {
                id: "stack:fav".into(),
                name: "Favorites".into(),
                path: r"D:\Stuff".into(),
                icon: StackIcon::Star,
                color: StackColor::Pink,
                custom_icon_path: Some(r"C:\Icons\star.png".into()),
            },
            DockStackConfig {
                id: "stack:misc".into(),
                name: "Archive".into(),
                path: r"D:\Archive".into(),
                icon: StackIcon::Auto,
                color: StackColor::Auto,
                custom_icon_path: None,
            },
        ];

        assert_eq!(
            stacks[0].icon.resolve_for_folder(&stacks[0].name, &stacks[0].path),
            StackIcon::Downloads
        );
        assert_eq!(
            stacks[1].icon.resolve_for_folder(&stacks[1].name, &stacks[1].path),
            StackIcon::Code
        );
        assert_eq!(
            stacks[2].icon.resolve_for_folder(&stacks[2].name, &stacks[2].path),
            StackIcon::Star
        );
        assert_eq!(
            stacks[3].icon.resolve_for_folder(&stacks[3].name, &stacks[3].path),
            StackIcon::Folder
        );

        let zones = build_stack_hit_zones(
            &stacks,
            false,
            500.0,
            100.0,
            36.0,
            76.0,
            56.0,
            HORIZ_STACK_SLOT,
        );
        assert_eq!(zones.len(), 4);
        for (idx, zone) in zones.iter().enumerate() {
            assert_eq!(zone.action, DockAction::ToggleStack(idx));
            assert_eq!(zone.tooltip.as_deref(), Some(stacks[idx].name.as_str()));
            let resolved = stacks[idx]
                .icon
                .resolve_for_folder(&stacks[idx].name, &stacks[idx].path);
            assert_eq!(zone.accent, stacks[idx].color.accent_rgb(resolved));
        }
    }

    #[test]
    fn custom_icon_cache_overwrites_and_invalidates_without_stale_entries() {
        let mut cache: CustomIconCache<u32> = CustomIconCache::default();
        let path = r"C:\Icons\folder.png";

        // Initial upload
        cache.set(path, Some(101));
        assert_eq!(cache.get(path), Some(&101));
        assert!(cache.contains(path));

        // Overwrite at exact same path immediately replaces stale pixels
        cache.set(path, Some(202));
        assert_eq!(cache.get(path), Some(&202));

        // Setting None removes entry (never leaves a sticky None)
        cache.set(path, None);
        assert_eq!(cache.get(path), None);
        assert!(!cache.contains(path));

        // Reselecting after None uploads fresh pixels cleanly
        cache.set(path, Some(303));
        assert_eq!(cache.get(path), Some(&303));

        // Explicit invalidate removes entry
        cache.invalidate(path);
        assert_eq!(cache.get(path), None);
        assert!(!cache.contains(path));
    }

    fn make_solid_24bpp_bmp(width: u32, height: u32, bgr: [u8; 3]) -> Vec<u8> {
        let row_bytes = width * 3;
        let row_stride = (row_bytes + 3) & !3;
        let pixel_size = row_stride * height;
        let file_size = 54 + pixel_size;
        let mut out = Vec::with_capacity(file_size as usize);
        out.extend_from_slice(b"BM");
        out.extend_from_slice(&file_size.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&54u32.to_le_bytes());
        out.extend_from_slice(&40u32.to_le_bytes());
        out.extend_from_slice(&(width as i32).to_le_bytes());
        out.extend_from_slice(&(height as i32).to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&24u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&pixel_size.to_le_bytes());
        out.extend_from_slice(&2835u32.to_le_bytes());
        out.extend_from_slice(&2835u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        let pad = (row_stride - row_bytes) as usize;
        for _ in 0..height {
            for _ in 0..width {
                out.extend_from_slice(&bgr);
            }
            out.resize(out.len() + pad, 0);
        }
        out
    }

    #[test]
    fn decode_custom_stack_icon_validates_ext_size_and_downscales_via_wic() {
        assert_eq!(fit_icon_dimensions(128, 96, 64), (64, 48));
        assert_eq!(fit_icon_dimensions(96, 128, 64), (48, 64));
        assert_eq!(fit_icon_dimensions(32, 32, 64), (32, 32));

        let temp_dir = std::env::temp_dir().join(format!(
            "chalzdock_stack_icon_test_{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&temp_dir);

        // Disallowed extensions rejected (exe/dll/lnk/txt)
        for name in ["app.exe", "lib.dll", "shortcut.lnk", "note.txt", "noext"] {
            let p = temp_dir.join(name);
            std::fs::write(&p, b"MZfake").unwrap();
            assert!(
                decode_custom_stack_icon(&p).is_none(),
                "expected {name} to be rejected"
            );
        }

        // Empty file rejected
        let empty_png = temp_dir.join("empty.png");
        std::fs::write(&empty_png, b"").unwrap();
        assert!(decode_custom_stack_icon(&empty_png).is_none());

        // Oversized (> 4 MiB) file rejected before decoding
        let big_png = temp_dir.join("oversized.png");
        std::fs::write(&big_png, vec![0u8; (MAX_CUSTOM_ICON_BYTES + 1) as usize]).unwrap();
        assert!(decode_custom_stack_icon(&big_png).is_none());

        // Corrupt .ico and corrupt .png rejected
        let bad_ico = temp_dir.join("corrupt.ico");
        std::fs::write(&bad_ico, b"not an icon").unwrap();
        assert!(decode_custom_stack_icon(&bad_ico).is_none());

        let bad_png = temp_dir.join("corrupt.png");
        std::fs::write(&bad_png, b"not a png").unwrap();
        assert!(decode_custom_stack_icon(&bad_png).is_none());

        // Directory with .png suffix rejected
        let dir_png = temp_dir.join("folder.png");
        let _ = std::fs::create_dir_all(&dir_png);
        assert!(decode_custom_stack_icon(&dir_png).is_none());

        // Valid 128x96 BMP decodes via WIC and downscales to 64x48 BGRA
        let bmp_path = temp_dir.join("valid_UPPER.BMP");
        std::fs::write(&bmp_path, make_solid_24bpp_bmp(128, 96, [0x10, 0x80, 0xF0])).unwrap();
        let decoded = decode_custom_stack_icon(&bmp_path).expect("valid BMP should decode");
        assert_eq!(decoded.width, 64);
        assert_eq!(decoded.height, 48);
        assert_eq!(decoded.bgra.len(), 64 * 48 * 4);
        // Premultiplied BGRA opaque pixel check
        assert_eq!(decoded.bgra[3], 255);

        let _ = std::fs::remove_dir_all(&temp_dir);
    }
}
