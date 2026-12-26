//! Radial window snapping: wheel hit testing, the hold/tap session, and the two overlay views.

use std::time::Duration;

use crate::config::AppConfig;
use crate::gfx::dcomp::{
    rect_f, CompositionSurface, FontWeight, GfxContext, SurfaceRole, TextAlign,
};
use crate::gfx::spring::Spring;
use crate::i18n::tr;
use crate::shell::snap::{compute_snap_target_rect, RadialSnapAction, SnapZone};
use windows::core::{Interface, Result};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED,
    D2D1_FIGURE_END_OPEN, D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Factory1, ID2D1PathGeometry1, ID2D1StrokeStyle, D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_LARGE,
    D2D1_ARC_SIZE_SMALL, D2D1_CAP_STYLE_ROUND, D2D1_LINE_JOIN_ROUND,
    D2D1_QUADRATIC_BEZIER_SEGMENT, D2D1_STROKE_STYLE_PROPERTIES1, D2D1_SWEEP_DIRECTION_CLOCKWISE,
    D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
};
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;

type Rgba = (f32, f32, f32, f32);

pub const WHEEL_W: i32 = 320;
pub const WHEEL_H: i32 = 368;
/// Wheel center inside its window, in DIPs.
const CENTER_X: f32 = 160.0;
const CENTER_Y: f32 = 160.0;

const HUB_R: f32 = 32.0;
const INNER_R: (f32, f32) = (35.0, 84.0);
const OUTER_R: (f32, f32) = (88.0, 132.0);
const DISC_R: f32 = 136.0;
const PILL_W: f32 = 176.0;
const PILL_H: f32 = 42.0;
const PILL_Y: f32 = 308.0;

const TAP_MAX: Duration = Duration::from_millis(220);
const SWEEP_DIP: f32 = 18.0;
const MOVE_SLOP_DIP: f32 = 4.0;

const ENTER_SECS: f32 = 0.14;
const EXIT_SECS: f32 = 0.09;

const PLATINUM: Rgba = (0.894, 0.894, 0.906, 0.96);
const OBSIDIAN_INK: Rgba = (0.071, 0.075, 0.090, 1.0);
const INK: Rgba = (0.961, 0.969, 0.984, 0.96);
const MUTED_INK: Rgba = (0.72, 0.74, 0.79, 0.96);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RadialHit {
    Center,
    /// Clockwise from 12 o'clock.
    Inner(usize),
    /// Clockwise from 12 o'clock.
    Outer(usize),
    /// Between rings or on the rim: keeps whatever was hovered before.
    Gap,
    Outside,
}

impl RadialHit {
    pub fn action(self) -> Option<RadialSnapAction> {
        match self {
            Self::Center => Some(RadialSnapAction::CENTER),
            Self::Inner(i) => Some(RadialSnapAction::INNER_RING[i]),
            Self::Outer(i) => Some(RadialSnapAction::OUTER_RING[i]),
            Self::Gap | Self::Outside => None,
        }
    }

    fn slot(self) -> Option<usize> {
        match self {
            Self::Center => Some(0),
            Self::Inner(i) => Some(1 + i),
            Self::Outer(i) => Some(9 + i),
            Self::Gap | Self::Outside => None,
        }
    }
}

/// `dx`, `dy`: offset from the wheel center in DIPs, y pointing down.
pub fn hit_test_radial_wheel(dx: f32, dy: f32) -> RadialHit {
    let r = dx.hypot(dy);
    let wedge = (((dx.atan2(-dy).to_degrees() + 22.5).rem_euclid(360.0)) / 45.0) as usize % 8;
    if r <= HUB_R {
        RadialHit::Center
    } else if (INNER_R.0..=INNER_R.1).contains(&r) {
        RadialHit::Inner(wedge)
    } else if (OUTER_R.0..=OUTER_R.1).contains(&r) {
        RadialHit::Outer(wedge)
    } else if r <= DISC_R {
        RadialHit::Gap
    } else {
        RadialHit::Outside
    }
}

pub fn wheel_size_px(scale: f32) -> (i32, i32) {
    (
        (WHEEL_W as f32 * scale).round() as i32,
        (WHEEL_H as f32 * scale).round() as i32,
    )
}

/// Top-left of the wheel window: centered on the cursor, pushed inside the work area.
pub fn clamp_wheel_origin(cursor: POINT, work: RECT, scale: f32) -> POINT {
    let (w, h) = wheel_size_px(scale);
    let x = cursor.x - (CENTER_X * scale).round() as i32;
    let y = cursor.y - (CENTER_Y * scale).round() as i32;
    POINT {
        x: x.min(work.right - w).max(work.left),
        y: y.min(work.bottom - h).max(work.top),
    }
}

#[derive(Debug, Clone, Copy)]
pub struct RadialInput {
    pub cursor: POINT,
    /// Time since the wheel became visible.
    pub elapsed: Duration,
    pub modifiers_down: bool,
    pub left_down: bool,
    pub right_down: bool,
    pub escape_down: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RadialOutcome {
    Open,
    Commit(RadialSnapAction),
    Cancel,
}

/// Reports a click on release, so the button-up never lands on the app under the wheel.
/// A button already down when the wheel opened does not count.
#[derive(Debug, Clone, Copy)]
struct ClickTracker {
    down: bool,
    armed: bool,
}

impl ClickTracker {
    fn clicked(&mut self, down: bool) -> bool {
        let clicked = self.armed && !down;
        self.armed = down && (self.armed || !self.down);
        self.down = down;
        clicked
    }
}

/// Decides when the wheel commits or cancels. Holding the shortcut and releasing commits; a
/// quick tap leaves the wheel open for a click.
#[derive(Debug, Clone, Copy)]
pub struct RadialSnapSession {
    center: (f32, f32),
    opened_at_cursor: (f32, f32),
    scale: f32,
    holding: bool,
    moved: bool,
    swept: bool,
    left: ClickTracker,
    right: ClickTracker,
    hover: RadialHit,
}

impl RadialSnapSession {
    pub fn new(
        origin: POINT,
        cursor: POINT,
        scale: f32,
        left_down: bool,
        right_down: bool,
    ) -> Self {
        let tracker = |down| ClickTracker { down, armed: false };
        Self {
            center: (
                origin.x as f32 + CENTER_X * scale,
                origin.y as f32 + CENTER_Y * scale,
            ),
            opened_at_cursor: (cursor.x as f32, cursor.y as f32),
            scale,
            holding: true,
            moved: false,
            swept: false,
            left: tracker(left_down),
            right: tracker(right_down),
            hover: RadialHit::Center,
        }
    }

    pub fn hover(&self) -> RadialHit {
        self.hover
    }

    pub fn update(&mut self, input: RadialInput) -> RadialOutcome {
        let (x, y) = (input.cursor.x as f32, input.cursor.y as f32);
        // Near a screen edge the wheel is pushed away from the cursor, so travel is measured from
        // where the cursor was and the hub stays selected until it moves.
        let travel = (x - self.opened_at_cursor.0).hypot(y - self.opened_at_cursor.1) / self.scale;
        self.moved |= travel >= MOVE_SLOP_DIP;
        self.swept |= travel > SWEEP_DIP;
        if self.moved {
            let hit = hit_test_radial_wheel(
                (x - self.center.0) / self.scale,
                (y - self.center.1) / self.scale,
            );
            if hit != RadialHit::Gap {
                self.hover = hit;
            }
        }

        let left_clicked = self.left.clicked(input.left_down);
        let right_clicked = self.right.clicked(input.right_down);
        if input.escape_down || right_clicked {
            return RadialOutcome::Cancel;
        }
        let released_hold = self.holding
            && !input.modifiers_down
            && (input.elapsed > TAP_MAX || self.swept);
        self.holding &= input.modifiers_down;
        if left_clicked || released_hold {
            return self
                .hover
                .action()
                .map_or(RadialOutcome::Cancel, RadialOutcome::Commit);
        }
        RadialOutcome::Open
    }
}

fn action_label(action: RadialSnapAction) -> &'static str {
    match action {
        RadialSnapAction::Zone(zone) => match zone {
            SnapZone::LeftHalf => tr("radial_snap.left_half"),
            SnapZone::RightHalf => tr("radial_snap.right_half"),
            SnapZone::TopHalf => tr("radial_snap.top_half"),
            SnapZone::BottomHalf => tr("radial_snap.bottom_half"),
            SnapZone::TopLeft => tr("radial_snap.top_left"),
            SnapZone::TopRight => tr("radial_snap.top_right"),
            SnapZone::BottomLeft => tr("radial_snap.bottom_left"),
            SnapZone::BottomRight => tr("radial_snap.bottom_right"),
            SnapZone::LeftThird => tr("radial_snap.left_third"),
            SnapZone::CenterThird => tr("radial_snap.center_third"),
            SnapZone::RightThird => tr("radial_snap.right_third"),
            SnapZone::Center => tr("radial_snap.center"),
            SnapZone::MaximizeToggle => tr("radial_snap.maximize"),
        },
        RadialSnapAction::NextMonitor => tr("radial_snap.next_monitor"),
        RadialSnapAction::PrevMonitor => tr("radial_snap.prev_monitor"),
        RadialSnapAction::Minimize => tr("radial_snap.minimize"),
        RadialSnapAction::UndoSnap => tr("radial_snap.undo"),
    }
}

fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// Moves `value` linearly to 0 or 1. Returns true while it is still moving.
fn step_progress(value: &mut f32, on: bool, dt: f32, enter: f32, exit: f32) -> bool {
    let before = *value;
    *value = if on {
        (*value + dt / enter).min(1.0)
    } else {
        (*value - dt / exit).max(0.0)
    };
    *value != before
}

fn fade(c: Rgba, alpha: f32) -> Rgba {
    (c.0, c.1, c.2, c.3 * alpha)
}

fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let lerp = |x: f32, y: f32| x + (y - x) * t;
    (
        lerp(a.0, b.0),
        lerp(a.1, b.1),
        lerp(a.2, b.2),
        lerp(a.3, b.3),
    )
}

/// Point at `radius`, `deg` clockwise from 12 o'clock around the wheel center.
fn polar(radius: f32, deg: f32) -> D2D_POINT_2F {
    let (sin, cos) = deg.to_radians().sin_cos();
    D2D_POINT_2F {
        x: CENTER_X + radius * sin,
        y: CENTER_Y - radius * cos,
    }
}

fn slot_center(slot: usize) -> D2D_POINT_2F {
    match slot {
        0 => polar(0.0, 0.0),
        1..=8 => polar((INNER_R.0 + INNER_R.1) * 0.5, (slot - 1) as f32 * 45.0),
        _ => polar((OUTER_R.0 + OUTER_R.1) * 0.5, (slot - 9) as f32 * 45.0),
    }
}

/// Annular wedge with rounded corners and an even gap to its neighbours.
fn wedge_geometry(
    factory: &ID2D1Factory1,
    (r0, r1): (f32, f32),
    index: usize,
) -> Result<ID2D1PathGeometry1> {
    const HALF_GAP: f32 = 1.5;
    const CORNER: f32 = 5.0;
    let mid = index as f32 * 45.0;
    let half_at = |r: f32| 22.5 - (HALF_GAP / r).asin().to_degrees();
    let corner_deg = |r: f32| (CORNER / r).to_degrees();
    let (h0, h1) = (half_at(r0), half_at(r1));
    let (c0, c1) = (corner_deg(r0), corner_deg(r1));
    let arc = |r: f32, deg: f32, clockwise: bool| D2D1_ARC_SEGMENT {
        point: polar(r, deg),
        size: D2D_SIZE_F {
            width: r,
            height: r,
        },
        rotationAngle: 0.0,
        sweepDirection: if clockwise {
            D2D1_SWEEP_DIRECTION_CLOCKWISE
        } else {
            D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE
        },
        arcSize: D2D1_ARC_SIZE_SMALL,
    };
    let corner = |r: f32, deg: f32, end: D2D_POINT_2F| D2D1_QUADRATIC_BEZIER_SEGMENT {
        point1: polar(r, deg),
        point2: end,
    };
    let (near0, near1) = (half_at(r0 + CORNER), half_at(r1 - CORNER));
    unsafe {
        let path = factory.CreatePathGeometry()?;
        let sink = path.Open()?;
        sink.BeginFigure(polar(r1, mid - h1 + c1), D2D1_FIGURE_BEGIN_FILLED);
        sink.AddArc(&arc(r1, mid + h1 - c1, true));
        sink.AddQuadraticBezier(&corner(r1, mid + h1, polar(r1 - CORNER, mid + near1)));
        sink.AddLine(polar(r0 + CORNER, mid + near0));
        sink.AddQuadraticBezier(&corner(r0, mid + h0, polar(r0, mid + h0 - c0)));
        sink.AddArc(&arc(r0, mid - h0 + c0, false));
        sink.AddQuadraticBezier(&corner(r0, mid - h0, polar(r0 + CORNER, mid - near0)));
        sink.AddLine(polar(r1 - CORNER, mid - near1));
        sink.AddQuadraticBezier(&corner(r1, mid - h1, polar(r1, mid - h1 + c1)));
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        sink.Close()?;
        Ok(path)
    }
}

/// Counter-clockwise return arrow centered on `c`.
fn undo_geometry(factory: &ID2D1Factory1, c: D2D_POINT_2F) -> Result<ID2D1PathGeometry1> {
    const R: f32 = 6.6;
    let at = |x: f32, y: f32| D2D_POINT_2F {
        x: c.x + x,
        y: c.y + y,
    };
    let (sin, cos) = 60f32.to_radians().sin_cos();
    unsafe {
        let path = factory.CreatePathGeometry()?;
        let sink = path.Open()?;
        sink.BeginFigure(at(-R, 1.0), D2D1_FIGURE_BEGIN_HOLLOW);
        sink.AddArc(&D2D1_ARC_SEGMENT {
            point: at(R * cos, 1.0 + R * sin),
            size: D2D_SIZE_F {
                width: R,
                height: R,
            },
            rotationAngle: 0.0,
            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
            arcSize: D2D1_ARC_SIZE_LARGE,
        });
        sink.EndFigure(D2D1_FIGURE_END_OPEN);
        sink.BeginFigure(at(-R - 3.4, -2.2), D2D1_FIGURE_BEGIN_HOLLOW);
        sink.AddLine(at(-R, 1.4));
        sink.AddLine(at(-R + 3.6, -2.2));
        sink.EndFigure(D2D1_FIGURE_END_OPEN);
        sink.Close()?;
        Ok(path)
    }
}

pub struct RadialWheelView {
    surface: CompositionSurface,
    fmt_label: IDWriteTextFormat,
    fmt_hint: IDWriteTextFormat,
    /// Inner ring, then outer ring.
    wedges: Vec<ID2D1PathGeometry1>,
    undo_arrow: ID2D1PathGeometry1,
    round_stroke: ID2D1StrokeStyle,
    /// Hub, inner ring, outer ring.
    highlight: [f32; 17],
    hover: RadialHit,
    /// A wedge that has nothing to do right now is drawn dimmed.
    can_undo: bool,
    can_switch_monitor: bool,
    appear: f32,
    pub visible: bool,
    dirty: bool,
}

impl RadialWheelView {
    pub fn new(gfx: &GfxContext, hwnd: HWND, scale: f32) -> Result<Self> {
        let (w, h) = wheel_size_px(scale);
        let factory = &gfx.d2d_factory;
        let mut wedges = Vec::with_capacity(16);
        for ring in [INNER_R, OUTER_R] {
            for index in 0..8 {
                wedges.push(wedge_geometry(factory, ring, index)?);
            }
        }
        let undo_index = RadialSnapAction::OUTER_RING
            .iter()
            .position(|action| *action == RadialSnapAction::UndoSnap)
            .unwrap_or(0);
        let round_stroke = unsafe {
            factory.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES1 {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    miterLimit: 10.0,
                    ..Default::default()
                },
                None,
            )?
        };
        Ok(Self {
            surface: CompositionSurface::new(gfx, hwnd, w as u32, h as u32, scale)?,
            fmt_label: gfx.create_text_format(14.0, FontWeight::SemiBold, TextAlign::Center, false)?,
            fmt_hint: gfx.create_text_format(10.5, FontWeight::Normal, TextAlign::Center, false)?,
            wedges,
            undo_arrow: undo_geometry(factory, slot_center(9 + undo_index))?,
            round_stroke: round_stroke.cast()?,
            highlight: [0.0; 17],
            hover: RadialHit::Center,
            can_undo: false,
            can_switch_monitor: false,
            appear: 0.0,
            visible: false,
            dirty: true,
        })
    }

    pub fn open(&mut self, scale: f32, can_undo: bool, can_switch_monitor: bool) -> Result<()> {
        let (w, h) = wheel_size_px(scale);
        self.surface.resize(w as u32, h as u32, scale)?;
        self.highlight = [0.0; 17];
        self.hover = RadialHit::Center;
        self.can_undo = can_undo;
        self.can_switch_monitor = can_switch_monitor;
        self.appear = 0.0;
        self.visible = true;
        self.dirty = true;
        Ok(())
    }

    /// Redraw on the next frame, e.g. because the desktop behind the glass changed.
    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    pub fn set_hover(&mut self, hover: RadialHit) {
        self.dirty |= self.hover != hover;
        self.hover = hover;
    }

    /// Advances and draws. Returns true while another frame is needed.
    pub fn frame(&mut self, cfg: &AppConfig, dt: f32) -> bool {
        let mut moving = step_progress(&mut self.appear, self.visible, dt, ENTER_SECS, EXIT_SECS);
        let hovered = self.hover.slot();
        for (slot, level) in self.highlight.iter_mut().enumerate() {
            moving |= step_progress(level, hovered == Some(slot), dt, ENTER_SECS, ENTER_SECS);
        }
        if moving || self.dirty {
            self.dirty = false;
            self.render(cfg);
        }
        moving
    }

    pub fn faded_out(&self) -> bool {
        !self.visible && self.appear <= 0.0
    }

    pub fn release_backdrop(&self) {
        self.surface.release_refract_snap();
    }

    fn enabled(&self, action: RadialSnapAction) -> bool {
        match action {
            RadialSnapAction::UndoSnap => self.can_undo,
            RadialSnapAction::NextMonitor | RadialSnapAction::PrevMonitor => {
                self.can_switch_monitor
            }
            RadialSnapAction::Zone(_) | RadialSnapAction::Minimize => true,
        }
    }

    fn render(&self, cfg: &AppConfig) {
        let s = &self.surface;
        let alpha = ease_out(self.appear);
        let zoom = 0.95 + 0.05 * alpha;
        s.begin_draw();
        unsafe {
            s.dc.SetTransform(&Matrix3x2 {
                M11: zoom,
                M12: 0.0,
                M21: 0.0,
                M22: zoom,
                M31: CENTER_X * (1.0 - zoom),
                M32: CENTER_Y * (1.0 - zoom),
            });
        }
        self.draw_wheel(cfg, alpha);
        self.draw_label_pill(cfg, alpha);
        unsafe { s.dc.SetTransform(&Matrix3x2::identity()) };
        s.end_draw();
    }

    fn draw_wheel(&self, cfg: &AppConfig, alpha: f32) {
        let s = &self.surface;
        let disc = rect_f(
            CENTER_X - DISC_R,
            CENTER_Y - DISC_R,
            DISC_R * 2.0,
            DISC_R * 2.0,
        );
        draw_glass(s, cfg, disc, DISC_R, alpha);

        let well = if cfg.is_liquid_glass() {
            (0.05, 0.08, 0.14, 0.34)
        } else {
            (0.03, 0.035, 0.05, 0.36)
        };
        s.fill_ellipse(CENTER_X, CENTER_Y, HUB_R, HUB_R, fade(well, alpha));
        for (index, wedge) in self.wedges.iter().enumerate() {
            let lit = ease_out(self.highlight[1 + index]);
            let fill = mix(well, PLATINUM, lit);
            if let Some(b) = s.brush(fill.0, fill.1, fill.2, fill.3 * alpha) {
                unsafe { s.dc.FillGeometry(wedge, &b, None) };
            }
        }
        let hub_lit = ease_out(self.highlight[0]);
        s.fill_ellipse(
            CENTER_X,
            CENTER_Y,
            HUB_R,
            HUB_R,
            fade(PLATINUM, hub_lit * alpha),
        );
        s.stroke_ellipse(
            CENTER_X,
            CENTER_Y,
            HUB_R - 0.5,
            HUB_R - 0.5,
            1.0,
            (1.0, 1.0, 1.0, 0.12 * alpha),
        );

        let hits = std::iter::once(RadialHit::Center)
            .chain((0..8).map(RadialHit::Inner))
            .chain((0..8).map(RadialHit::Outer));
        for (slot, action) in hits.filter_map(RadialHit::action).enumerate() {
            let lit = ease_out(self.highlight[slot]);
            let strength = if self.enabled(action) { 1.0 } else { 0.36 };
            let ink = fade(mix(INK, OBSIDIAN_INK, lit), strength * alpha);
            self.draw_glyph(action, slot_center(slot), ink);
        }
    }

    fn draw_glyph(&self, action: RadialSnapAction, c: D2D_POINT_2F, ink: Rgba) {
        let s = &self.surface;
        match action {
            RadialSnapAction::Zone(zone) => {
                draw_window_frame(s, c, ink);
                let r = zone_glyph_rect(zone, c);
                s.fill_rounded_rect(r, 1.4, ink);
            }
            RadialSnapAction::Minimize => {
                draw_window_frame(s, c, ink);
                s.fill_rounded_rect(rect_f(c.x - 5.5, c.y + 2.6, 11.0, 2.4), 1.2, ink);
            }
            RadialSnapAction::NextMonitor => draw_monitor_swap(s, c, 1.0, ink),
            RadialSnapAction::PrevMonitor => draw_monitor_swap(s, c, -1.0, ink),
            RadialSnapAction::UndoSnap => {
                if let Some(b) = s.brush(ink.0, ink.1, ink.2, ink.3) {
                    unsafe {
                        s.dc.DrawGeometry(&self.undo_arrow, &b, 1.6, &self.round_stroke);
                    }
                }
            }
        }
    }

    fn draw_label_pill(&self, cfg: &AppConfig, alpha: f32) {
        let s = &self.surface;
        let x = CENTER_X - PILL_W * 0.5;
        draw_glass(
            s,
            cfg,
            rect_f(x, PILL_Y, PILL_W, PILL_H),
            PILL_H * 0.5,
            alpha,
        );
        let label = self
            .hover
            .action()
            .map_or_else(|| tr("radial_snap.cancel"), action_label);
        s.draw_text_themed(
            cfg,
            label,
            &self.fmt_label,
            rect_f(x + 10.0, PILL_Y + 4.0, PILL_W - 20.0, 20.0),
            fade(INK, alpha),
        );
        s.draw_text_themed(
            cfg,
            tr("radial_snap.hint"),
            &self.fmt_hint,
            rect_f(x + 10.0, PILL_Y + 21.5, PILL_W - 20.0, 15.0),
            fade(MUTED_INK, alpha),
        );
    }
}

fn draw_glass(s: &CompositionSurface, cfg: &AppConfig, rect: D2D_RECT_F, radius: f32, alpha: f32) {
    let opacity = cfg.dock_opacity.clamp(0.42, 0.90);
    let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
    if cfg.is_liquid_glass() {
        s.draw_themed_glass_faded(
            cfg,
            SurfaceRole::DenseOverlay,
            rect,
            radius,
            opacity,
            alpha,
            true,
        );
    } else {
        for i in (1..=4).rev() {
            let spread = i as f32 * 2.8;
            s.fill_rounded_rect(
                rect_f(
                    rect.left - spread,
                    rect.top - spread + i as f32 * 1.4,
                    w + spread * 2.0,
                    h + spread * 2.0,
                ),
                radius + spread,
                (0.0, 0.0, 0.0, 0.021 * (5 - i) as f32 * alpha),
            );
        }
        s.fill_rounded_rect(rect, radius, (0.055, 0.058, 0.064, opacity * alpha));
        s.stroke_rounded_rect(
            rect_f(rect.left + 0.5, rect.top + 0.5, w - 1.0, h - 1.0),
            radius - 0.5,
            1.0,
            (1.0, 1.0, 1.0, 0.14 * alpha),
        );
        // Specular lip: a cached gradient, brightest at the top.
        s.stroke_lg_rim(rect, radius, 1.0, 1.0, 0.5 * alpha);
    }
}

const FRAME_W: f32 = 25.0;
const FRAME_H: f32 = 17.0;

fn draw_window_frame(s: &CompositionSurface, c: D2D_POINT_2F, ink: Rgba) {
    s.stroke_rounded_rect(
        rect_f(c.x - FRAME_W * 0.5, c.y - FRAME_H * 0.5, FRAME_W, FRAME_H),
        3.6,
        1.2,
        fade(ink, 0.62),
    );
}

/// The zone's share of the mini window, taken from the same math that places real windows.
fn zone_glyph_rect(zone: SnapZone, c: D2D_POINT_2F) -> D2D_RECT_F {
    const UNITS: i32 = 1200;
    const PAD: f32 = 2.4;
    let screen = RECT {
        left: 0,
        top: 0,
        right: UNITS,
        bottom: UNITS,
    };
    let r = compute_snap_target_rect(screen, zone).unwrap_or(screen);
    let (w, h) = (FRAME_W - PAD * 2.0, FRAME_H - PAD * 2.0);
    let (left, top) = (c.x - w * 0.5, c.y - h * 0.5);
    let part = |v: i32, len: f32| v as f32 / UNITS as f32 * len;
    D2D_RECT_F {
        left: left + part(r.left, w),
        top: top + part(r.top, h),
        right: left + part(r.right, w),
        bottom: top + part(r.bottom, h),
    }
}

/// Two displays with a chevron pointing at the filled destination. `dir`: 1 right, -1 left.
fn draw_monitor_swap(s: &CompositionSurface, c: D2D_POINT_2F, dir: f32, ink: Rgba) {
    for side in [-1.0, 1.0] {
        let x = c.x + side * 10.5;
        let display = rect_f(x - 5.75, c.y - 5.5, 11.5, 8.5);
        if side == dir {
            s.fill_rounded_rect(display, 2.0, ink);
        } else {
            s.stroke_rounded_rect(display, 2.0, 1.2, fade(ink, 0.62));
        }
        let stand = fade(ink, if side == dir { 1.0 } else { 0.62 });
        s.draw_line(x - 2.6, c.y + 5.4, x + 2.6, c.y + 5.4, 1.2, stand);
    }
    let tip = (c.x + dir * 1.7, c.y - 1.25);
    for dy in [-3.0, 3.0] {
        s.draw_line(c.x - dir * 1.4, tip.1 + dy, tip.0, tip.1, 1.4, ink);
    }
}

/// Click-through rectangle that glides to where the window would land.
pub struct RadialPreviewView {
    surface: CompositionSurface,
    bounds: RECT,
    /// Left, top, right, bottom relative to `bounds`, in px.
    edges: [Spring; 4],
    alpha: f32,
    pub visible: bool,
}

impl RadialPreviewView {
    pub fn new(gfx: &GfxContext, hwnd: HWND, bounds: RECT, scale: f32) -> Result<Self> {
        let (w, h) = (bounds.right - bounds.left, bounds.bottom - bounds.top);
        Ok(Self {
            surface: CompositionSurface::new(gfx, hwnd, w as u32, h as u32, scale)?,
            bounds,
            edges: [Spring::dock_fisheye(0.0); 4],
            alpha: 0.0,
            visible: false,
        })
    }

    /// Glides to `target`, or fades in just inside it when nothing is showing on that monitor.
    /// Returns true in the second case: the window must then be placed over `bounds`.
    pub fn show(
        &mut self,
        cfg: &AppConfig,
        bounds: RECT,
        target: RECT,
        scale: f32,
    ) -> Result<bool> {
        let (w, h) = (bounds.right - bounds.left, bounds.bottom - bounds.top);
        self.surface.resize(w as u32, h as u32, scale)?;
        let edges = [
            target.left - bounds.left,
            target.top - bounds.top,
            target.right - bounds.left,
            target.bottom - bounds.top,
        ]
        .map(|edge| edge as f32);
        let restart = self.alpha <= 0.0 || self.bounds != bounds;
        if restart {
            self.alpha = 0.0;
            let (dx, dy) = ((edges[2] - edges[0]) * 0.03, (edges[3] - edges[1]) * 0.03);
            for ((spring, edge), inset) in self.edges.iter_mut().zip(edges).zip([dx, dy, -dx, -dy])
            {
                spring.snap(edge + inset);
            }
        }
        for (spring, edge) in self.edges.iter_mut().zip(edges) {
            spring.target = edge;
        }
        self.bounds = bounds;
        self.visible = true;
        if restart {
            self.render(cfg);
        }
        Ok(restart)
    }

    /// Advances and draws. Returns true while another frame is needed.
    pub fn frame(&mut self, cfg: &AppConfig, dt: f32) -> bool {
        let mut moving = step_progress(&mut self.alpha, self.visible, dt, ENTER_SECS, EXIT_SECS);
        for spring in &mut self.edges {
            if !spring.is_settled() {
                moving = true;
                spring.step(dt);
                // These are pixels: skip the long sub-pixel tail.
                if (spring.value - spring.target).abs() < 0.25 && spring.velocity.abs() < 8.0 {
                    spring.snap(spring.target);
                }
            }
        }
        if moving {
            self.render(cfg);
        }
        moving
    }

    pub fn faded_out(&self) -> bool {
        !self.visible && self.alpha <= 0.0
    }

    /// Skips the fade, so the next `show` starts fresh and places the window again.
    pub fn hide_now(&mut self) {
        self.visible = false;
        self.alpha = 0.0;
    }

    fn render(&self, cfg: &AppConfig) {
        const RADIUS: f32 = 14.0;
        const INSET: f32 = 5.0;
        let s = &self.surface;
        let alpha = ease_out(self.alpha);
        let [left, top, right, bottom] = self.edges.map(|edge| edge.value / s.dpi_scale);
        let rect = rect_f(
            left + INSET,
            top + INSET,
            (right - left - INSET * 2.0).max(1.0),
            (bottom - top - INSET * 2.0).max(1.0),
        );
        let fill = if cfg.is_liquid_glass() {
            (0.10, 0.13, 0.19, 0.38)
        } else {
            (0.055, 0.058, 0.064, 0.44)
        };
        s.begin_draw();
        s.fill_rounded_rect(rect, RADIUS, fade(fill, alpha));
        s.fill_rounded_rect(rect, RADIUS, (1.0, 1.0, 1.0, 0.07 * alpha));
        // The dark hairline keeps the platinum rim readable on light desktops.
        s.stroke_rounded_rect(rect, RADIUS, 3.5, (0.0, 0.0, 0.0, 0.26 * alpha));
        s.stroke_rounded_rect(rect, RADIUS, 1.5, fade(PLATINUM, 0.92 * alpha));
        s.end_draw();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ThemePreset;
    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::GENERIC_WRITE;
    use windows::Win32::Graphics::Direct3D11::{
        ID3D11Texture2D, D3D11_CPU_ACCESS_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ,
        D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
    };
    use windows::Win32::Graphics::Imaging::{
        GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA, WICBitmapEncoderNoCache,
    };
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
        WS_EX_TOOLWINDOW, WS_POPUP,
    };

    const HOLD: Duration = Duration::from_millis(221);
    const TAP: Duration = Duration::from_millis(120);
    const BOTTOM_HALF: RadialSnapAction = RadialSnapAction::Zone(SnapZone::BottomHalf);

    fn at(radius: f32, deg: f32) -> RadialHit {
        let (sin, cos) = deg.to_radians().sin_cos();
        hit_test_radial_wheel(radius * sin, -radius * cos)
    }

    #[test]
    fn wheel_hit_test_covers_hub_rings_gaps_and_outside() {
        assert_eq!(hit_test_radial_wheel(0.0, 0.0), RadialHit::Center);
        for deg in [0.0, 45.0, 137.0, 270.0] {
            assert_eq!(at(31.9, deg), RadialHit::Center);
            assert_eq!(at(33.5, deg), RadialHit::Gap);
            assert_eq!(at(86.0, deg), RadialHit::Gap);
            assert_eq!(at(134.0, deg), RadialHit::Gap);
            assert_eq!(at(136.5, deg), RadialHit::Outside);
            assert_eq!(at(900.0, deg), RadialHit::Outside);
        }
        assert_eq!(RadialHit::Gap.action(), None);
        assert_eq!(RadialHit::Outside.action(), None);
    }

    #[test]
    fn wheel_wedges_map_clockwise_from_north_to_the_specified_actions() {
        use RadialSnapAction::*;
        let inner = [
            SnapZone::TopHalf,
            SnapZone::TopRight,
            SnapZone::RightHalf,
            SnapZone::BottomRight,
            SnapZone::BottomHalf,
            SnapZone::BottomLeft,
            SnapZone::LeftHalf,
            SnapZone::TopLeft,
        ]
        .map(Zone);
        let outer = [
            Zone(SnapZone::CenterThird),
            NextMonitor,
            Zone(SnapZone::RightThird),
            Minimize,
            Zone(SnapZone::Center),
            UndoSnap,
            Zone(SnapZone::LeftThird),
            PrevMonitor,
        ];
        assert_eq!(
            hit_test_radial_wheel(3.0, -5.0).action(),
            Some(Zone(SnapZone::MaximizeToggle))
        );
        for i in 0..8 {
            let mid = i as f32 * 45.0;
            for deg in [mid - 22.0, mid, mid + 22.0] {
                assert_eq!(at(60.0, deg).action(), Some(inner[i]), "inner {deg}");
                assert_eq!(at(110.0, deg).action(), Some(outer[i]), "outer {deg}");
            }
            // Each boundary splits this wedge from the next one clockwise.
            assert_eq!(at(60.0, mid + 22.4), RadialHit::Inner(i));
            assert_eq!(at(60.0, mid + 22.6), RadialHit::Inner((i + 1) % 8));
            assert_eq!(at(110.0, mid + 22.4), RadialHit::Outer(i));
            assert_eq!(at(110.0, mid + 22.6), RadialHit::Outer((i + 1) % 8));
        }
    }

    #[test]
    fn wheel_stays_inside_the_work_area_at_every_edge_and_corner() {
        for (work, scale) in [
            (rect(0, 0, 1920, 1040), 1.0),
            (rect(-2560, -300, 0, 1100), 1.5),
            (rect(1920, 40, 3840, 1120), 1.25),
        ] {
            let (w, h) = wheel_size_px(scale);
            let xs = [work.left, (work.left + work.right) / 2, work.right - 1];
            let ys = [work.top, (work.top + work.bottom) / 2, work.bottom - 1];
            for x in xs {
                for y in ys {
                    let o = clamp_wheel_origin(POINT { x, y }, work, scale);
                    assert!(o.x >= work.left && o.x + w <= work.right, "{o:?}");
                    assert!(o.y >= work.top && o.y + h <= work.bottom, "{o:?}");
                }
            }
            let middle = POINT { x: xs[1], y: ys[1] };
            let o = clamp_wheel_origin(middle, work, scale);
            assert_eq!(o.x + (CENTER_X * scale).round() as i32, middle.x);
            assert_eq!(o.y + (CENTER_Y * scale).round() as i32, middle.y);
        }
        // A work area smaller than the wheel pins it to the top-left.
        let tiny = rect(100, 50, 300, 250);
        let o = clamp_wheel_origin(POINT { x: 200, y: 150 }, tiny, 1.0);
        assert_eq!((o.x, o.y), (100, 50));
    }

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }

    /// Wheel opened with the cursor at its center, (1000, 500), at 100% scale.
    fn session() -> RadialSnapSession {
        let cursor = POINT { x: 1000, y: 500 };
        let origin = clamp_wheel_origin(cursor, rect(0, 0, 1920, 1040), 1.0);
        RadialSnapSession::new(origin, cursor, 1.0, false, false)
    }

    fn input(dx: i32, dy: i32, elapsed: Duration, modifiers_down: bool) -> RadialInput {
        RadialInput {
            cursor: POINT {
                x: 1000 + dx,
                y: 500 + dy,
            },
            elapsed,
            modifiers_down,
            left_down: false,
            right_down: false,
            escape_down: false,
        }
    }

    #[test]
    fn holding_past_the_tap_window_commits_on_release() {
        let mut s = session();
        assert_eq!(s.update(input(0, 0, HOLD, true)), RadialOutcome::Open);
        assert_eq!(
            s.update(input(0, 0, HOLD, false)),
            RadialOutcome::Commit(RadialSnapAction::CENTER)
        );

        let mut s = session();
        assert_eq!(s.update(input(0, 60, HOLD, true)), RadialOutcome::Open);
        assert_eq!(s.hover(), RadialHit::Inner(4));
        assert_eq!(
            s.update(input(0, 60, HOLD, false)),
            RadialOutcome::Commit(BOTTOM_HALF)
        );

        // Releasing outside the wheel cancels.
        let mut s = session();
        assert_eq!(s.update(input(300, 0, HOLD, true)), RadialOutcome::Open);
        assert_eq!(s.update(input(300, 0, HOLD, false)), RadialOutcome::Cancel);
    }

    #[test]
    fn a_fast_sweep_commits_on_release_but_a_small_nudge_does_not() {
        let mut s = session();
        assert_eq!(s.update(input(0, 60, TAP, true)), RadialOutcome::Open);
        assert_eq!(
            s.update(input(0, 60, TAP, false)),
            RadialOutcome::Commit(BOTTOM_HALF)
        );

        let mut s = session();
        assert_eq!(s.update(input(18, 0, TAP, true)), RadialOutcome::Open);
        assert_eq!(s.update(input(18, 0, TAP, false)), RadialOutcome::Open);
        let mut s = session();
        assert_eq!(
            s.update(input(19, 0, TAP, false)),
            RadialOutcome::Commit(RadialSnapAction::CENTER)
        );
    }

    #[test]
    fn a_quick_tap_stays_open_until_a_click() {
        let click = |s: &mut RadialSnapSession, dx, dy| {
            let later = Duration::from_secs(3);
            let mut press = input(dx, dy, later, false);
            press.left_down = true;
            assert_eq!(s.update(press), RadialOutcome::Open);
            s.update(input(dx, dy, later, false))
        };
        let tapped = || {
            let mut s = session();
            assert_eq!(s.update(input(0, 0, TAP, true)), RadialOutcome::Open);
            assert_eq!(
                s.update(input(0, 0, Duration::from_millis(220), false)),
                RadialOutcome::Open
            );
            // Pressing the modifiers again later must not turn the tap back into a hold.
            for modifiers_down in [false, true, false] {
                assert_eq!(
                    s.update(input(0, 60, Duration::from_secs(2), modifiers_down)),
                    RadialOutcome::Open
                );
            }
            s
        };
        assert_eq!(
            click(&mut tapped(), 0, 60),
            RadialOutcome::Commit(BOTTOM_HALF)
        );
        assert_eq!(
            click(&mut tapped(), -110, 0),
            RadialOutcome::Commit(RadialSnapAction::Zone(SnapZone::LeftThird))
        );
        assert_eq!(click(&mut tapped(), 0, -400), RadialOutcome::Cancel);
    }

    #[test]
    fn escape_and_right_click_cancel_in_both_modes() {
        for modifiers_down in [true, false] {
            let mut s = session();
            s.update(input(0, 60, TAP, true));
            let mut esc = input(0, 60, TAP, modifiers_down);
            esc.escape_down = true;
            assert_eq!(s.update(esc), RadialOutcome::Cancel);
        }
        let mut s = session();
        s.update(input(0, 0, TAP, false));
        let mut press = input(0, 60, HOLD, false);
        press.right_down = true;
        assert_eq!(s.update(press), RadialOutcome::Open);
        assert_eq!(s.update(input(0, 60, HOLD, false)), RadialOutcome::Cancel);
    }

    #[test]
    fn a_button_held_since_before_opening_is_not_a_click() {
        let cursor = POINT { x: 1000, y: 500 };
        let origin = clamp_wheel_origin(cursor, rect(0, 0, 1920, 1040), 1.0);
        let mut s = RadialSnapSession::new(origin, cursor, 1.0, true, true);
        let mut held = input(0, 0, TAP, false);
        held.left_down = true;
        held.right_down = true;
        assert_eq!(s.update(held), RadialOutcome::Open);
        assert_eq!(s.update(held), RadialOutcome::Open);
        assert_eq!(s.update(input(0, 0, TAP, false)), RadialOutcome::Open);
        // The next press is a real one.
        held.right_down = false;
        assert_eq!(s.update(held), RadialOutcome::Open);
        assert_eq!(
            s.update(input(0, 0, TAP, false)),
            RadialOutcome::Commit(RadialSnapAction::CENTER)
        );
    }

    #[test]
    fn gaps_keep_the_last_wedge_and_a_clamped_wheel_waits_for_movement() {
        let mut s = session();
        s.update(input(0, 80, TAP, true));
        s.update(input(0, 86, TAP, true));
        assert_eq!(s.hover(), RadialHit::Inner(4));
        s.update(input(0, 90, TAP, true));
        assert_eq!(s.hover(), RadialHit::Outer(4));

        // Opened in the bottom-right corner: the cursor rests over the outer ring or beyond, but
        // nothing except the hub may be picked before it moves.
        let cursor = POINT { x: 1919, y: 1039 };
        let origin = clamp_wheel_origin(cursor, rect(0, 0, 1920, 1040), 1.0);
        let mut s = RadialSnapSession::new(origin, cursor, 1.0, false, false);
        let still = RadialInput {
            cursor,
            ..input(0, 0, HOLD, true)
        };
        assert_eq!(s.update(still), RadialOutcome::Open);
        assert_eq!(s.hover(), RadialHit::Center);
        s.update(RadialInput {
            cursor: POINT {
                x: origin.x + 160,
                y: origin.y + 220,
            },
            ..still
        });
        assert_eq!(s.hover(), RadialHit::Inner(4));
    }

    #[test]
    fn zone_pictograms_stay_inside_the_mini_window() {
        let c = D2D_POINT_2F { x: 50.0, y: 40.0 };
        for hit in (0..8)
            .map(RadialHit::Inner)
            .chain((0..8).map(RadialHit::Outer))
            .chain([RadialHit::Center])
        {
            let Some(RadialSnapAction::Zone(zone)) = hit.action() else {
                continue;
            };
            let r = zone_glyph_rect(zone, c);
            assert!(r.left > c.x - FRAME_W * 0.5 && r.right < c.x + FRAME_W * 0.5);
            assert!(r.top > c.y - FRAME_H * 0.5 && r.bottom < c.y + FRAME_H * 0.5);
            assert!(r.right - r.left > 5.0 && r.bottom - r.top > 5.0);
        }
    }

    /// Hidden window that only exists to host a composition surface.
    fn hidden_window() -> HWND {
        unsafe {
            CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                0,
                0,
                2,
                2,
                None,
                None,
                None,
                None,
            )
            .unwrap()
        }
    }

    /// Reads the frame back and writes it over a dark-to-light backdrop, as on a real desktop.
    fn save_png(gfx: &GfxContext, surface: &CompositionSurface, name: &str) {
        let (w, h) = (surface.width, surface.height);
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        unsafe {
            let frame: ID3D11Texture2D = surface.swapchain.GetBuffer(0).unwrap();
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            frame.GetDesc(&mut desc);
            desc.Usage = D3D11_USAGE_STAGING;
            desc.BindFlags = 0;
            desc.MiscFlags = 0;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            let mut staging = None;
            gfx.d3d_device
                .CreateTexture2D(&desc, None, Some(&mut staging))
                .unwrap();
            let staging = staging.unwrap();
            gfx.d3d_context.CopyResource(&staging, &frame);
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            gfx.d3d_context
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut map))
                .unwrap();
            for y in 0..h as usize {
                let row = map.pData.cast::<u8>().add(y * map.RowPitch as usize);
                let row = std::slice::from_raw_parts(row, w as usize * 4);
                let start = y * w as usize * 4;
                for x in 0..w as usize {
                    let backdrop = 40.0 + 190.0 * x as f32 / w as f32;
                    let src = &row[x * 4..x * 4 + 4];
                    let through = 1.0 - src[3] as f32 / 255.0;
                    let out = &mut pixels[start + x * 4..start + x * 4 + 4];
                    for channel in 0..3 {
                        out[channel] = (src[channel] as f32 + backdrop * through).min(255.0) as u8;
                    }
                    out[3] = 255;
                }
            }
            gfx.d3d_context.Unmap(&staging, 0);

            let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
            let path = crate::gfx::dcomp::wide_null(&dir.join(name).to_string_lossy());
            let stream = gfx.wic.CreateStream().unwrap();
            stream
                .InitializeFromFilename(PCWSTR(path.as_ptr()), GENERIC_WRITE.0)
                .unwrap();
            let encoder = gfx
                .wic
                .CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())
                .unwrap();
            encoder.Initialize(&stream, WICBitmapEncoderNoCache).unwrap();
            let mut target = None;
            encoder
                .CreateNewFrame(&mut target, std::ptr::null_mut())
                .unwrap();
            let target = target.unwrap();
            target.Initialize(None).unwrap();
            target.SetSize(w, h).unwrap();
            let mut format = GUID_WICPixelFormat32bppBGRA;
            target.SetPixelFormat(&mut format).unwrap();
            target.WritePixels(h, w * 4, &pixels).unwrap();
            target.Commit().unwrap();
            encoder.Commit().unwrap();
        }
    }

    /// Writes `target/radial-wheel-preview.png` (and a Liquid Glass variant) for visual review:
    /// `cargo test render_wheel_png -- --ignored`
    #[test]
    #[ignore = "needs a GPU; writes PNGs for visual review"]
    fn render_wheel_png() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let gfx = GfxContext::new().unwrap();
        for (theme, name) in [
            (ThemePreset::SmokedObsidian, "radial-wheel-preview.png"),
            (ThemePreset::LiquidGlass, "radial-wheel-preview-liquid.png"),
        ] {
            let cfg = AppConfig {
                theme,
                ..AppConfig::default()
            };
            let hwnd = hidden_window();
            let mut view = RadialWheelView::new(&gfx, hwnd, 2.0).unwrap();
            view.open(2.0, false, true).unwrap();
            view.set_hover(RadialHit::Inner(4));
            while view.frame(&cfg, 0.05) {}
            // Both swapchain buffers must hold the settled frame before reading one back.
            view.render(&cfg);
            view.render(&cfg);
            save_png(&gfx, &view.surface, name);
            drop(view);
            unsafe { DestroyWindow(hwnd).unwrap() };
        }
    }
}
