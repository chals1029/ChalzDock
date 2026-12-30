//! Live Activities: taskbar progress from any app, as a ring on the collapsed Island and as tiles
//! under the Home Hub grid.

use super::*;
use crate::shell::progress::{LiveActivityItem, ProgressState};

const LIVE_TILE_H: f32 = 44.0;
const LIVE_MAX_TILES: usize = 4;
const LIVE_RING_R: f32 = 6.6;
/// Ring slot on the collapsed Island, wide enough for the ring and its stroke.
const LIVE_RING_W: f32 = 16.0;
const LIVE_LABEL_GAP: f32 = 6.0;
const LIVE_MORE_GAP: f32 = 5.0;
const LIVE_DIVIDER_GAP: f32 = 9.0;
const LIVE_NAME_MAX_W: f32 = 92.0;
const LIVE_ORBITS_PER_SEC: f32 = 0.85;

/// Muted tint for a job's state, shared by the Island and the Dock.
pub(crate) fn live_state_rgb(state: ProgressState) -> (f32, f32, f32) {
    match state {
        ProgressState::Paused => (0.87, 0.71, 0.45),
        ProgressState::Error => (0.87, 0.48, 0.46),
        ProgressState::Completed => (0.69, 0.88, 0.79),
        _ => (0.894, 0.894, 0.906),
    }
}

fn live_status_label(state: ProgressState) -> &'static str {
    match state {
        ProgressState::Paused => tr("island.live.paused"),
        ProgressState::Error => tr("island.live.error"),
        ProgressState::Completed => tr("island.live.done"),
        _ => tr("island.live.working"),
    }
}

fn live_percent(progress: f32) -> String {
    format!("{}%", (progress.clamp(0.0, 1.0) * 100.0).round() as u32)
}

fn live_display_name(item: &LiveActivityItem) -> &str {
    if item.app_name.trim().is_empty() {
        item.title.trim()
    } else {
        item.app_name.trim()
    }
}

/// Text beside the compact ring: the percentage while it is known, the app name otherwise.
fn live_compact_label(item: &LiveActivityItem) -> String {
    match item.state {
        ProgressState::Normal => live_percent(item.progress),
        ProgressState::Paused | ProgressState::Error if item.progress >= 0.005 => {
            live_percent(item.progress)
        }
        ProgressState::Paused | ProgressState::Error => live_status_label(item.state).to_string(),
        _ => live_display_name(item).to_string(),
    }
}

/// Status on a Hub tile, where the app name already has its own place.
fn live_tile_status(item: &LiveActivityItem) -> String {
    if item.state == ProgressState::Normal {
        live_percent(item.progress)
    } else {
        live_status_label(item.state).to_string()
    }
}

struct LiveRing {
    progress: Spring,
    /// Scale that settles at `1.0` after a job appears or completes.
    pop: Spring,
}

/// Where Live Activities are on screen, which decides what has to animate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LiveScope {
    Hidden,
    Compact,
    Strip,
}

/// How the live segment shares the collapsed Island with what is already there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LiveSlot {
    /// Home / idle clock: ring and label lead, and the clock steps back.
    Lead,
    /// Focus Timer keeps the front; ring and label follow.
    Trail,
    /// A widget the user scrolled to keeps the front; only the ring follows.
    TrailRing,
}

/// Toasts, drags and the Ticker own the whole pill. Everything else shares it.
pub(super) fn live_compact_slot(
    has_items: bool,
    pill_is_owned: bool,
    timer_pill: bool,
    idle_pill: bool,
) -> Option<LiveSlot> {
    if !has_items || pill_is_owned {
        None
    } else if timer_pill {
        Some(LiveSlot::Trail)
    } else if idle_pill {
        Some(LiveSlot::Lead)
    } else {
        Some(LiveSlot::TrailRing)
    }
}

/// Measured live segment, relative to the left edge of the collapsed Island.
pub(super) struct LiveSegment {
    hwnd: isize,
    slot: LiveSlot,
    label: String,
    label_w: f32,
    more: String,
    ring_cx: f32,
    divider: f32,
}

/// `(total width, content offset, ring slot left edge, divider)`
fn live_segment_layout(content_w: f32, segment_w: f32, lead: bool) -> (f32, f32, f32, f32) {
    if lead {
        let divider = NOTCH_PAD + segment_w + LIVE_DIVIDER_GAP;
        let content_x = divider + LIVE_DIVIDER_GAP - NOTCH_PAD;
        (content_x + content_w, content_x, NOTCH_PAD, divider)
    } else {
        let divider = content_w - NOTCH_PAD + LIVE_DIVIDER_GAP;
        let ring = divider + LIVE_DIVIDER_GAP;
        (ring + segment_w + NOTCH_PAD, 0.0, ring, divider)
    }
}

pub(super) struct LiveUi {
    /// In the order the jobs were first seen, so rows never swap places under the cursor.
    items: Vec<LiveActivityItem>,
    rings: HashMap<isize, LiveRing>,
    /// Running job shown on the collapsed Island. It stays until that job ends.
    leader: isize,
    /// Orbit position of indeterminate rings, `0.0..1.0`.
    orbit: f32,
    orbiting: bool,
    first_tile: usize,
}

impl LiveUi {
    pub(super) fn new() -> Self {
        Self {
            items: Vec::new(),
            rings: HashMap::new(),
            leader: 0,
            orbit: 0.0,
            orbiting: false,
            first_tile: 0,
        }
    }

    pub(super) fn is_active(&self) -> bool {
        !self.items.is_empty()
    }

    pub(super) fn len(&self) -> usize {
        self.items.len()
    }

    pub(super) fn is_orbiting(&self) -> bool {
        self.orbiting
    }

    /// Returns `true` when anything visible changed.
    fn set_items(&mut self, incoming: &[LiveActivityItem]) -> bool {
        let shows_same = |a: &LiveActivityItem, b: &LiveActivityItem| {
            a.pid == b.pid
                && a.state == b.state
                && a.progress == b.progress
                && a.app_name == b.app_name
                && a.title == b.title
        };
        let before = self.items.len();
        self.items
            .retain(|old| incoming.iter().any(|new| new.hwnd == old.hwnd));
        let mut changed = self.items.len() != before;

        for new in incoming {
            let done = new.state == ProgressState::Completed;
            let target = if done { 1.0 } else { new.progress.clamp(0.0, 1.0) };
            if let Some(old) = self.items.iter_mut().find(|it| it.hwnd == new.hwnd) {
                changed |= !shows_same(old, new);
                let was_done = old.state == ProgressState::Completed;
                *old = new.clone();
                if let Some(ring) = self.rings.get_mut(&new.hwnd) {
                    if done && !was_done {
                        ring.pop = Spring::liquid_thumb(0.72);
                        ring.pop.target = 1.0;
                    } else if was_done && !done {
                        // A new job in the same window starts over instead of running backwards.
                        ring.progress.snap(target);
                    }
                    ring.progress.target = target;
                }
            } else {
                changed = true;
                self.items.push(new.clone());
                let mut pop = Spring::liquid_thumb(0.82);
                pop.target = 1.0;
                self.rings.insert(
                    new.hwnd,
                    LiveRing {
                        progress: Spring::smooth(target),
                        pop,
                    },
                );
            }
        }
        let items = &self.items;
        self.rings
            .retain(|hwnd, _| items.iter().any(|it| it.hwnd == *hwnd));

        let running = |it: &&LiveActivityItem| it.state != ProgressState::Completed;
        if !items.iter().filter(running).any(|it| it.hwnd == self.leader) {
            self.leader = items.iter().find(running).map_or(0, |it| it.hwnd);
        }
        if self.items.len() <= LIVE_MAX_TILES {
            self.first_tile = 0;
        }
        changed
    }

    /// Job on the collapsed Island: a fresh completion takes its moment, then the leader returns.
    fn primary(&self) -> Option<&LiveActivityItem> {
        self.items
            .iter()
            .filter(|it| it.state == ProgressState::Completed)
            .max_by_key(|it| it.completed_at)
            .or_else(|| self.items.iter().find(|it| it.hwnd == self.leader))
            .or_else(|| self.items.first())
    }

    /// Returns `true` while a ring still moves. Orbits are reported by `is_orbiting`.
    pub(super) fn advance(&mut self, dt: f32, scope: LiveScope) -> bool {
        self.orbiting = false;
        if self.items.is_empty() {
            return false;
        }
        if scope == LiveScope::Hidden {
            for ring in self.rings.values_mut() {
                ring.progress.snap(ring.progress.target);
                ring.pop.snap(1.0);
            }
            return false;
        }
        // Only jobs on screen may ask for frames; the rest settle at once.
        let on_screen: Vec<&LiveActivityItem> = match scope {
            LiveScope::Compact => self.primary().into_iter().collect(),
            _ => self.tiles().0,
        };
        let orbiting = on_screen
            .iter()
            .any(|it| it.state == ProgressState::Indeterminate);
        let on_screen: Vec<isize> = on_screen.iter().map(|it| it.hwnd).collect();
        self.orbiting = orbiting;
        let mut moving = false;
        for (hwnd, ring) in &mut self.rings {
            if on_screen.contains(hwnd) {
                moving |= ring.progress.step(dt);
                moving |= ring.pop.step(dt);
            } else {
                ring.progress.snap(ring.progress.target);
                ring.pop.snap(1.0);
            }
        }
        if self.orbiting {
            self.orbit = (self.orbit + dt * LIVE_ORBITS_PER_SEC).fract();
        }
        moving
    }

    /// Jobs shown as tiles, and how many more wait behind the last one.
    fn tiles(&self) -> (Vec<&LiveActivityItem>, usize) {
        let n = self.items.len();
        if n <= LIVE_MAX_TILES {
            return (self.items.iter().collect(), 0);
        }
        let shown = LIVE_MAX_TILES - 1;
        let tiles = (0..shown)
            .map(|i| &self.items[(self.first_tile + i) % n])
            .collect();
        (tiles, n - shown)
    }

    pub(super) fn show_next_tiles(&mut self) {
        if self.items.len() > LIVE_MAX_TILES {
            self.first_tile = (self.first_tile + LIVE_MAX_TILES - 1) % self.items.len();
        }
    }
}

/// Extra Hub height for `count` jobs. Zero when nothing runs, so the Hub keeps its normal size.
pub(super) fn live_strip_height(count: usize) -> f32 {
    let rows = count.min(LIVE_MAX_TILES).div_ceil(2);
    rows as f32 * (HUB_GAP + LIVE_TILE_H)
}

/// Two tiles per row on the Hub's own columns; an odd last tile takes the full width.
fn live_strip_rects(x: f32, top: f32, w: f32, count: usize) -> Vec<D2D_RECT_F> {
    let count = count.min(LIVE_MAX_TILES);
    let half = (w - HUB_GAP) * 0.5;
    (0..count)
        .map(|i| {
            let alone = i % 2 == 0 && i + 1 == count;
            rect_f(
                x + (i % 2) as f32 * (half + HUB_GAP),
                top + (i / 2) as f32 * (LIVE_TILE_H + HUB_GAP),
                if alone { w } else { half },
                LIVE_TILE_H,
            )
        })
        .collect()
}

fn focus_target(item: &LiveActivityItem) -> HitTarget {
    HitTarget::External(IslandAction::FocusLiveActivity {
        hwnd: item.hwnd,
        pid: item.pid,
    })
}

impl DynamicIslandView {
    /// Feeds the running and freshly completed jobs. Returns `true` when a redraw is due.
    pub fn set_live_activities(&mut self, items: &[LiveActivityItem]) -> bool {
        let changed = self.live.set_items(items);
        if changed {
            self.render_dirty = true;
        }
        changed
    }

    /// An indeterminate ring is on screen and needs a steady, gentle frame rate.
    pub fn has_live_orbit(&self) -> bool {
        self.live.is_orbiting()
    }

    pub(super) fn live_scope(&self) -> LiveScope {
        let on_screen = self.effectively_visible
            && self.hide_spring.value < 0.98
            && !self.is_minimized
            && self.toast.is_none()
            && !self.drag_in_progress;
        if !on_screen {
            LiveScope::Hidden
        } else if self.expanded {
            if self.current_page() == IslandPage::Hub {
                LiveScope::Strip
            } else {
                LiveScope::Hidden
            }
        } else if self.ticker_ui.is_active() {
            LiveScope::Hidden
        } else {
            LiveScope::Compact
        }
    }

    pub(super) fn live_slot(&self, media: &MediaSnapshot) -> Option<LiveSlot> {
        live_compact_slot(
            self.live.is_active(),
            self.toast.is_some() || self.drag_in_progress || self.ticker_ui.is_active(),
            self.compact_mode_is_timer_pill(media),
            self.current_page() == IslandPage::Hub || self.compact_mode_is_idle_pill(media),
        )
    }

    /// Adds the live segment to a measured collapsed Island.
    pub(super) fn with_live_segment(
        &self,
        mut notch: CollapsedNotch,
        slot: Option<LiveSlot>,
        measure: impl Fn(&str) -> f32,
    ) -> CollapsedNotch {
        let (Some(slot), Some(item)) = (slot, self.live.primary()) else {
            return notch;
        };
        let (label, more) = if slot == LiveSlot::TrailRing {
            (String::new(), String::new())
        } else {
            let others = self.live.items.len() - 1;
            (
                live_compact_label(item),
                if others > 0 { format!("+{others}") } else { String::new() },
            )
        };
        // Every digit takes the same room, so the pill never trembles while a number counts up.
        let steady = |text: &str| {
            measure(
                &text
                    .chars()
                    .map(|c| if c.is_ascii_digit() { '0' } else { c })
                    .collect::<String>(),
            )
        };
        let label_w = if label.is_empty() {
            0.0
        } else {
            steady(&label).min(LIVE_NAME_MAX_W)
        };
        let mut segment_w = LIVE_RING_W;
        if label_w > 0.0 {
            segment_w += LIVE_LABEL_GAP + label_w;
        }
        if !more.is_empty() {
            segment_w += LIVE_MORE_GAP + steady(&more);
        }
        let (width, content_x, ring_x, divider) =
            live_segment_layout(notch.content_w, segment_w, slot == LiveSlot::Lead);
        notch.width = width;
        notch.content_x = content_x;
        notch.live = Some(LiveSegment {
            hwnd: item.hwnd,
            slot,
            label,
            label_w,
            more,
            ring_cx: ring_x + LIVE_RING_W * 0.5,
            divider,
        });
        notch
    }

    /// Draws the live segment of the collapsed Island. `x0` is the left edge of its content.
    pub(super) fn draw_live_segment(
        &mut self,
        seg: &LiveSegment,
        x0: f32,
        pill: D2D_RECT_F,
        h: f32,
        a: f32,
    ) {
        let Some(item) = self.live.items.iter().find(|it| it.hwnd == seg.hwnd) else {
            return;
        };
        let y0 = pill.top;
        let mid_y = y0 + h * 0.5;
        let divider = x0 + seg.divider;
        let lead = seg.slot == LiveSlot::Lead;
        let hit = if lead {
            rect_f(pill.left, y0, divider - pill.left, h)
        } else {
            rect_f(divider, y0, pill.right - divider, h)
        };
        if !self.expanded
            && self
                .mouse_pos
                .is_some_and(|(mx, my)| point_in_rect(mx, my, hit))
        {
            // The pill's own rounded clip shapes the outer end.
            self.surface
                .fill_rounded_rect(hit, 0.0, (1.0, 1.0, 1.0, 0.055 * a));
        }
        self.surface.draw_line(
            divider,
            mid_y - 6.0,
            divider,
            mid_y + 6.0,
            1.0,
            (1.0, 1.0, 1.0, 0.16 * a),
        );
        let ring_cx = x0 + seg.ring_cx;
        self.draw_live_ring(item, ring_cx, mid_y, LIVE_RING_R, a);
        let label_x = ring_cx + LIVE_RING_W * 0.5 + LIVE_LABEL_GAP;
        self.surface.draw_text(
            &seg.label,
            &self.fmt_idle_clock,
            rect_f(label_x, y0, seg.label_w, h),
            (0.96, 0.97, 0.99, 0.98 * a),
        );
        if !seg.more.is_empty() {
            self.surface.draw_text(
                &seg.more,
                &self.fmt_idle_clock,
                rect_f(label_x + seg.label_w + LIVE_MORE_GAP, y0, 40.0, h),
                (0.70, 0.72, 0.78, 0.96 * a),
            );
        }
        if a > 0.5 && !self.expanded {
            let target = focus_target(item);
            self.hits.push(HitBox { rect: hit, target });
        }
    }

    /// Progress ring. Each state also has its own shape, so colour never carries it alone.
    fn draw_live_ring(&self, item: &LiveActivityItem, cx: f32, cy: f32, radius: f32, a: f32) {
        let (progress, pop) = self
            .live
            .rings
            .get(&item.hwnd)
            .map_or((item.progress, 1.0), |r| (r.progress.value, r.pop.value));
        let rgb = live_state_rgb(item.state);
        let tint = |alpha: f32| (rgb.0, rgb.1, rgb.2, alpha * a);
        let r = radius * pop;
        let k = r / LIVE_RING_R;
        let stroke = 1.9 * k;
        let track = (1.0, 1.0, 1.0, 0.16 * a);
        let sweep = 360.0 * progress.clamp(0.0, 1.0);

        match item.state {
            ProgressState::Completed => {
                self.surface.fill_ellipse(cx, cy, r, r, tint(0.16));
                self.surface.stroke_ellipse(cx, cy, r, r, stroke, track);
                self.surface.draw_arc(cx, cy, r, -90.0, sweep, stroke, tint(0.96));
                let (x, y) = (cx - 0.4 * k, cy + 2.2 * k);
                let ink = tint(0.98);
                self.surface
                    .draw_line(cx - 2.8 * k, cy + 0.1 * k, x, y, 1.5 * k, ink);
                self.surface
                    .draw_line(x, y, cx + 3.0 * k, cy - 2.2 * k, 1.5 * k, ink);
            }
            ProgressState::Indeterminate => {
                self.surface.stroke_ellipse(cx, cy, r, r, stroke, track);
                let start = self.live.orbit * 360.0 - 90.0;
                self.surface
                    .draw_arc(cx, cy, r, start, 96.0, stroke, tint(0.94));
            }
            ProgressState::Paused => {
                self.surface.stroke_ellipse(cx, cy, r, r, stroke, track);
                self.surface.draw_arc(cx, cy, r, -90.0, sweep, stroke, tint(0.94));
                for side in [-1.0, 1.0] {
                    self.surface.fill_rounded_rect(
                        rect_f(cx + (side * 1.4 - 0.65) * k, cy - 2.3 * k, 1.3 * k, 4.6 * k),
                        0.5 * k,
                        tint(0.94),
                    );
                }
            }
            ProgressState::Error => {
                self.surface.stroke_ellipse(cx, cy, r, r, stroke, track);
                self.surface.draw_arc(cx, cy, r, -90.0, sweep, stroke, tint(0.96));
                self.surface.fill_rounded_rect(
                    rect_f(cx - 0.75 * k, cy - 3.0 * k, 1.5 * k, 3.7 * k),
                    0.7 * k,
                    tint(0.98),
                );
                self.surface
                    .fill_ellipse(cx, cy + 2.4 * k, 0.85 * k, 0.85 * k, tint(0.98));
            }
            _ => {
                self.surface.stroke_ellipse(cx, cy, r, r, stroke, track);
                self.surface.draw_arc(cx, cy, r, -90.0, sweep, stroke, tint(0.96));
            }
        }
    }

    /// Live tiles under the Hub grid. They come last, so a job that starts never moves the grid.
    pub(super) fn draw_live_strip(
        &mut self,
        gfx: &GfxContext,
        cfg: &AppConfig,
        x0: f32,
        y0: f32,
        w: f32,
        alpha: f32,
    ) {
        if !self.live.is_active() {
            return;
        }
        let a = alpha.clamp(0.0, 1.0);
        let grid_h = hub_expanded_height_for_count(self.module_vis.visible_hub_count());
        let (tiles, more) = self.live.tiles();
        let rects = live_strip_rects(
            x0 + (w - HUB_W) * 0.5 + HUB_PAD,
            y0 + grid_h - HUB_PAD + HUB_GAP,
            HUB_W - HUB_PAD * 2.0,
            tiles.len() + usize::from(more > 0),
        );
        let hovers = |r: D2D_RECT_F| {
            self.mouse_pos
                .is_some_and(|(mx, my)| point_in_rect(mx, my, r))
        };
        let mut hits = Vec::with_capacity(rects.len());
        for (&item, &r) in tiles.iter().zip(&rects) {
            self.draw_hub_tile_glass(cfg, r, hovers(r), a);
            self.draw_live_tile(gfx, cfg, item, r, a);
            hits.push(HitBox {
                rect: r,
                target: focus_target(item),
            });
        }
        if let Some(&r) = rects.last().filter(|_| more > 0) {
            self.draw_hub_tile_glass(cfg, r, hovers(r), a);
            self.surface.draw_text_themed(
                cfg,
                &tr_fmt("island.live.more", &[("count", &more.to_string())]),
                &self.fmt_center,
                r,
                (0.70, 0.73, 0.80, 0.94 * a),
            );
            hits.push(HitBox {
                rect: r,
                target: HitTarget::LiveNextTiles,
            });
        }
        self.hits.extend(hits);
    }

    fn draw_live_tile(
        &self,
        gfx: &GfxContext,
        cfg: &AppConfig,
        item: &LiveActivityItem,
        r: D2D_RECT_F,
        a: f32,
    ) {
        const STATUS_W: f32 = 58.0;
        self.draw_live_ring(item, r.left + 22.0, (r.top + r.bottom) * 0.5, 8.6, a);

        let left = r.left + 42.0;
        let right = r.right - 14.0;
        let text_y = r.top + 9.0;
        let name = live_display_name(item);
        let title = item.title.trim();
        let span = right - STATUS_W - 8.0 - left;
        let name_w = (measure_text_width_with_trailing(gfx, name, &self.fmt_title).ceil() + 1.0)
            .min(if title.is_empty() || title == name { span } else { span * 0.62 });
        self.surface.draw_text_themed(
            cfg,
            name,
            &self.fmt_title,
            rect_f(left, text_y, name_w, 17.0),
            (0.96, 0.97, 0.99, 0.98 * a),
        );
        if title != name {
            self.surface.draw_text_themed(
                cfg,
                title,
                &self.fmt_sub,
                rect_f(left + name_w + 7.0, text_y + 0.5, (span - name_w - 7.0).max(0.0), 17.0),
                (0.64, 0.68, 0.76, 0.92 * a),
            );
        }
        let rgb = live_state_rgb(item.state);
        self.surface.draw_text_themed(
            cfg,
            &live_tile_status(item),
            &self.fmt_right,
            rect_f(right - STATUS_W, text_y, STATUS_W, 17.0),
            (rgb.0, rgb.1, rgb.2, 0.96 * a),
        );

        let track = rect_f(left, r.top + 31.5, right - left, 2.5);
        self.surface
            .fill_rounded_rect(track, 1.25, (1.0, 1.0, 1.0, 0.12 * a));
        let fill = if item.state == ProgressState::Indeterminate {
            indeterminate_sweep(track, self.live.orbit)
        } else {
            let progress = self
                .live
                .rings
                .get(&item.hwnd)
                .map_or(item.progress, |ring| ring.progress.value)
                .clamp(0.0, 1.0);
            (progress > 0.0).then(|| {
                let w = (track.right - track.left) * progress;
                rect_f(track.left, track.top, w.max(2.5), 2.5)
            })
        };
        if let Some(fill) = fill {
            self.surface
                .fill_rounded_rect(fill, 1.25, (rgb.0, rgb.1, rgb.2, 0.92 * a));
        }
    }
}

/// Band that slides through `track` once per phase. `None` while it is outside.
/// Shared with the Dock's progress capsule.
pub(crate) fn indeterminate_sweep(track: D2D_RECT_F, phase: f32) -> Option<D2D_RECT_F> {
    let w = track.right - track.left;
    let h = track.bottom - track.top;
    let band = w * 0.42;
    let start = track.left - band + (w + band) * phase.clamp(0.0, 1.0);
    let left = start.max(track.left);
    let right = (start + band).min(track.right);
    (right - left >= h).then_some(D2D_RECT_F { left, right, ..track })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(hwnd: isize, state: ProgressState, progress: f32) -> LiveActivityItem {
        let now = Instant::now();
        LiveActivityItem {
            hwnd,
            pid: hwnd as u32 + 1000,
            exe_key: format!("app{hwnd}"),
            app_name: format!("App {hwnd}"),
            title: format!("file{hwnd}.zip"),
            state,
            progress,
            updated_at: now,
            completed_at: (state == ProgressState::Completed).then_some(now),
        }
    }

    fn primary_hwnd(ui: &LiveUi) -> Option<isize> {
        ui.primary().map(|it| it.hwnd)
    }

    #[test]
    fn compact_slot_shares_the_pill_and_yields_to_owners() {
        // (items, owned, timer, idle)
        assert_eq!(live_compact_slot(false, false, false, true), None);
        assert_eq!(live_compact_slot(true, true, true, true), None, "toast, drag, ticker");
        assert_eq!(live_compact_slot(true, false, true, true), Some(LiveSlot::Trail));
        assert_eq!(live_compact_slot(true, false, false, true), Some(LiveSlot::Lead));
        assert_eq!(live_compact_slot(true, false, false, false), Some(LiveSlot::TrailRing));
    }

    #[test]
    fn segment_layout_never_overlaps_the_content_beside_it() {
        for lead in [true, false] {
            let (width, content_x, ring, divider) = live_segment_layout(90.0, 50.0, lead);
            if lead {
                assert_eq!(ring, NOTCH_PAD);
                assert!(ring + 50.0 < divider);
                assert!(divider < content_x + NOTCH_PAD);
                assert_eq!(width, content_x + 90.0);
            } else {
                assert_eq!(content_x, 0.0);
                assert!(90.0 - NOTCH_PAD < divider);
                assert!(divider < ring);
                assert_eq!(width, ring + 50.0 + NOTCH_PAD);
            }
        }
    }

    #[test]
    fn primary_job_stays_put_and_a_completion_takes_its_moment() {
        let mut ui = LiveUi::new();
        let a = job(1, ProgressState::Normal, 0.2);
        let b = job(2, ProgressState::Normal, 0.6);
        ui.set_items(&[a.clone(), b.clone()]);
        assert_eq!(primary_hwnd(&ui), Some(1));

        // The tracker sorts by last update; the Island must not flip between jobs.
        ui.set_items(&[b, a.clone()]);
        assert_eq!(primary_hwnd(&ui), Some(1));
        assert_eq!(ui.items.iter().map(|it| it.hwnd).collect::<Vec<_>>(), [1, 2]);

        ui.set_items(&[a.clone(), job(2, ProgressState::Completed, 1.0)]);
        assert_eq!(primary_hwnd(&ui), Some(2));
        ui.set_items(&[a]);
        assert_eq!(primary_hwnd(&ui), Some(1));
        ui.set_items(&[]);
        assert_eq!(primary_hwnd(&ui), None);
        assert!(!ui.is_active() && ui.rings.is_empty());
    }

    #[test]
    fn set_items_reports_only_visible_changes() {
        let mut ui = LiveUi::new();
        let mut a = job(1, ProgressState::Normal, 0.2);
        assert!(ui.set_items(std::slice::from_ref(&a)));
        a.updated_at += Duration::from_millis(250);
        assert!(!ui.set_items(std::slice::from_ref(&a)));
        a.progress = 0.21;
        assert!(ui.set_items(std::slice::from_ref(&a)));
        a.state = ProgressState::Paused;
        assert!(ui.set_items(&[a]));
        assert!(ui.set_items(&[]));
        assert!(!ui.set_items(&[]));
    }

    #[test]
    fn rings_settle_and_only_a_visible_indeterminate_job_keeps_moving() {
        let mut ui = LiveUi::new();
        ui.set_items(&[job(1, ProgressState::Normal, 0.1)]);
        ui.set_items(&[job(1, ProgressState::Completed, 1.0)]);
        assert!(ui.rings[&1].pop.value < 1.0);
        assert!(ui.advance(0.016, LiveScope::Compact));
        for _ in 0..200 {
            ui.advance(0.016, LiveScope::Compact);
        }
        assert!(!ui.advance(0.016, LiveScope::Compact));
        assert!(!ui.is_orbiting());
        assert_eq!(ui.rings[&1].progress.value, 1.0);

        ui.set_items(&[job(1, ProgressState::Normal, 0.5), job(2, ProgressState::Indeterminate, 0.0)]);
        ui.advance(0.016, LiveScope::Compact);
        assert!(!ui.is_orbiting(), "the orbiting job is not on the pill");
        ui.advance(0.016, LiveScope::Strip);
        assert!(ui.is_orbiting());
        assert!(!ui.advance(0.016, LiveScope::Hidden));
        assert!(!ui.is_orbiting());
    }

    #[test]
    fn off_page_jobs_never_ask_for_frames() {
        let mut jobs: Vec<_> = (1..=6).map(|i| job(i, ProgressState::Paused, 0.5)).collect();
        jobs[4].state = ProgressState::Indeterminate;
        let mut ui = LiveUi::new();
        ui.set_items(&jobs);
        for _ in 0..200 {
            ui.advance(0.016, LiveScope::Strip);
        }
        assert!(!ui.is_orbiting(), "job 5 waits behind the counter");

        // Progress of a job behind the counter does not animate either
        jobs[5].progress = 0.9;
        ui.set_items(&jobs);
        assert!(!ui.advance(0.016, LiveScope::Strip));
        assert_eq!(ui.rings[&6].progress.value, 0.9);

        ui.show_next_tiles();
        ui.advance(0.016, LiveScope::Strip);
        assert!(ui.is_orbiting(), "job 5 is on the second page");
        ui.advance(0.016, LiveScope::Compact);
        assert!(!ui.is_orbiting(), "the pill shows job 1");
    }

    #[test]
    fn strip_shows_four_tiles_or_three_and_a_counter_inside_the_host() {
        assert_eq!(live_strip_height(0), 0.0);
        for count in 1..=8 {
            let strip = live_strip_height(count);
            for modules in 0..=13 {
                let h = hub_expanded_height_for_count(modules) + strip;
                assert!(TOP_MARGIN + h + 17.0 <= ISLAND_HOST_H as f32, "shadow stays inside");
            }
            let rects = live_strip_rects(14.0, 8.0, 572.0, count);
            assert_eq!(rects.len(), count.min(4));
            assert!(rects.iter().all(|r| r.right <= 586.01 && r.bottom <= strip + 0.01));
            assert!((rects.last().unwrap().right - 586.0).abs() < 0.01, "no gap at the end");
        }

        let mut ui = LiveUi::new();
        let jobs: Vec<_> = (1..=6).map(|i| job(i, ProgressState::Normal, 0.5)).collect();
        ui.set_items(&jobs[..4]);
        assert_eq!((ui.tiles().0.len(), ui.tiles().1), (4, 0));
        ui.set_items(&jobs);
        let shown = |ui: &LiveUi| ui.tiles().0.iter().map(|it| it.hwnd).collect::<Vec<_>>();
        assert_eq!((shown(&ui), ui.tiles().1), (vec![1, 2, 3], 3));
        ui.show_next_tiles();
        assert_eq!((shown(&ui), ui.tiles().1), (vec![4, 5, 6], 3));
    }

    #[test]
    fn labels_name_the_state_and_clicks_target_the_owning_process() {
        assert_eq!(live_compact_label(&job(1, ProgressState::Normal, 0.684)), "68%");
        assert_eq!(live_compact_label(&job(1, ProgressState::Indeterminate, 0.0)), "App 1");
        assert_eq!(live_compact_label(&job(1, ProgressState::Error, 0.0)), "Error");
        assert_eq!(live_compact_label(&job(1, ProgressState::Paused, 0.4)), "40%");
        assert_eq!(live_tile_status(&job(1, ProgressState::Indeterminate, 0.0)), "Working");
        assert_eq!(live_tile_status(&job(1, ProgressState::Completed, 1.0)), "Done");

        let hits = [HitBox {
            rect: rect_f(0.0, 0.0, 60.0, 30.0),
            target: focus_target(&job(7, ProgressState::Normal, 0.5)),
        }];
        let pill = rect_f(0.0, 0.0, 150.0, 30.0);
        let click = |x| resolve_island_click(x, 15.0, false, false, false, pill, &hits);
        assert!(matches!(
            click(20.0),
            Some(HitTarget::External(IslandAction::FocusLiveActivity { hwnd: 7, pid: 1007 }))
        ));
        assert!(matches!(
            click(100.0),
            Some(HitTarget::External(IslandAction::ToggleExpand))
        ));
    }

    #[test]
    fn indeterminate_sweep_stays_inside_its_track() {
        let track = rect_f(10.0, 5.0, 100.0, 2.5);
        let mut seen = 0;
        for i in 0..=50 {
            if let Some(r) = indeterminate_sweep(track, i as f32 / 50.0) {
                assert!(r.left >= track.left && r.right <= track.right && r.right > r.left);
                seen += 1;
            }
        }
        assert!(seen > 35);
        assert!(indeterminate_sweep(track, 0.0).is_none());
        assert!(indeterminate_sweep(track, 1.0).is_none());
    }
}
