use crate::config::AppConfig;
use crate::gfx::dcomp::{
    point_in_rect, rect_f, CompositionSurface, FontWeight, GfxContext, SurfaceRole, TextAlign,
    ThemeTokens,
};
use crate::gfx::spring::Spring;
use crate::shell::icons::RawIcon;
use windows::core::Interface;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;
use windows::Win32::Graphics::Dwm::{
    DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmUnregisterThumbnail,
    DwmUpdateThumbnailProperties, DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY,
    DWM_TNP_RECTDESTINATION, DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE,
};

pub const MAX_PREVIEW_CARDS: usize = 4;

const CARD_W: f32 = 220.0;
const CARD_H: f32 = 152.0;
const CARD_GAP: f32 = 10.0;
const OUTER_PAD: f32 = 10.0;
const OVERFLOW_FOOTER_H: f32 = 22.0;
const CARD_HEADER_H: f32 = 32.0;
const SLOT_INSET: f32 = 8.0;
const CLOSE_BTN_SIZE: f32 = 20.0;
const CLOSE_BTN_MARGIN: f32 = 6.0;

#[derive(Debug, Clone)]
pub struct PreviewWindowInfo {
    pub hwnd: HWND,
    pub title: String,
    pub is_active: bool,
    pub is_minimized: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewAction {
    FocusWindow(isize),
    CloseWindow(isize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PreviewHit {
    CardBody(usize),
    CloseButton(usize),
}

struct PreviewCardSlot {
    info: PreviewWindowInfo,
    thumb_handle: Option<isize>,
    thumb_registered: bool,
    last_rc_dest: Option<RECT>,
    last_opacity: Option<u8>,
    hover_t: f32,
    close_hover_t: f32,
}

struct PreviewTextFormats {
    title: IDWriteTextFormat,
    muted: IDWriteTextFormat,
    badge: IDWriteTextFormat,
}

impl PreviewTextFormats {
    fn new(gfx: &GfxContext) -> windows::core::Result<Self> {
        Ok(Self {
            title: gfx.create_text_format(11.5, FontWeight::SemiBold, TextAlign::Left, false)?,
            muted: gfx.create_text_format(10.5, FontWeight::Normal, TextAlign::Center, false)?,
            badge: gfx.create_text_format(10.0, FontWeight::SemiBold, TextAlign::Center, false)?,
        })
    }
}

pub struct WindowPreviewPopup {
    app_id: Option<String>,
    app_name: String,
    app_icon_raw: Option<RawIcon>,
    app_icon_bmp: Option<ID2D1Bitmap1>,
    app_icon_dc_ptr: usize,
    app_icon_dirty: bool,
    cards: Vec<PreviewCardSlot>,
    overflow_count: usize,
    vertical_dock: bool,
    last_host_hwnd: Option<HWND>,
    last_dpi_scale: f32,
    thumbnails_dirty: bool,
    open_anim: Spring,
    ticked_this_frame: bool,
    mouse_pos: Option<(f32, f32)>,
    hovered: Option<PreviewHit>,
    pressed: Option<PreviewHit>,
    formats: Option<PreviewTextFormats>,
}

impl Default for WindowPreviewPopup {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for WindowPreviewPopup {
    fn drop(&mut self) {
        self.unregister_all_thumbnails();
    }
}

impl WindowPreviewPopup {
    pub fn new() -> Self {
        Self {
            app_id: None,
            app_name: String::new(),
            app_icon_raw: None,
            app_icon_bmp: None,
            app_icon_dc_ptr: 0,
            app_icon_dirty: false,
            cards: Vec::new(),
            overflow_count: 0,
            vertical_dock: false,
            last_host_hwnd: None,
            last_dpi_scale: 1.0,
            thumbnails_dirty: false,
            open_anim: Spring::liquid_morph(0.0),
            ticked_this_frame: false,
            mouse_pos: None,
            hovered: None,
            pressed: None,
            formats: None,
        }
    }

    pub fn app_id(&self) -> Option<&str> {
        self.app_id.as_deref()
    }

    pub fn window_count(&self) -> usize {
        self.cards.len() + self.overflow_count
    }

    pub fn set_target(
        &mut self,
        app_id: String,
        app_name: String,
        app_icon: Option<RawIcon>,
        windows: Vec<PreviewWindowInfo>,
        vertical_dock: bool,
    ) {
        let app_changed = self.app_id.as_deref() != Some(app_id.as_str());
        let overflow_count = windows.len().saturating_sub(MAX_PREVIEW_CARDS);

        struct ReusedThumb {
            hwnd: HWND,
            handle: isize,
            registered: bool,
            last_rc_dest: Option<RECT>,
            last_opacity: Option<u8>,
        }

        // Preserve still-valid DWM thumbnail handles when refreshing the same app to avoid flicker,
        // and immediately unregister every handle that is no longer displayed.
        let mut reused_handles: Vec<ReusedThumb> = Vec::new();
        if app_changed {
            self.unregister_all_thumbnails();
        } else {
            for mut old in self.cards.drain(..) {
                if let Some(handle) = old.thumb_handle.take() {
                    reused_handles.push(ReusedThumb {
                        hwnd: old.info.hwnd,
                        handle,
                        registered: old.thumb_registered,
                        last_rc_dest: old.last_rc_dest,
                        last_opacity: old.last_opacity,
                    });
                }
            }
        }

        let mut next_cards = Vec::with_capacity(windows.len().min(MAX_PREVIEW_CARDS));
        for info in windows.into_iter().take(MAX_PREVIEW_CARDS) {
            let mut thumb_handle = None;
            let mut thumb_registered = false;
            let mut last_rc_dest = None;
            let mut last_opacity = None;
            if let Some(pos) = reused_handles.iter().position(|r| r.hwnd == info.hwnd) {
                let reused = reused_handles.swap_remove(pos);
                thumb_handle = Some(reused.handle);
                thumb_registered = reused.registered;
                last_rc_dest = reused.last_rc_dest;
                last_opacity = reused.last_opacity;
            }
            next_cards.push(PreviewCardSlot {
                info,
                thumb_handle,
                thumb_registered,
                last_rc_dest,
                last_opacity,
                hover_t: 0.0,
                close_hover_t: 0.0,
            });
        }

        // Unregister any leftover handles from windows that closed or fell past MAX_PREVIEW_CARDS.
        for reused in reused_handles {
            if reused.handle != 0 {
                unsafe {
                    let _ = DwmUnregisterThumbnail(reused.handle);
                }
            }
        }

        self.app_id = Some(app_id);
        self.app_name = app_name;
        if app_changed || (self.app_icon_raw.is_none() && app_icon.is_some()) {
            self.app_icon_raw = app_icon;
            self.app_icon_bmp = None;
            self.app_icon_dirty = true;
        }
        self.cards = next_cards;
        self.overflow_count = overflow_count;
        self.vertical_dock = vertical_dock;
        self.mouse_pos = None;
        self.hovered = None;
        self.pressed = None;
        self.thumbnails_dirty = true;

        if app_changed {
            self.open_anim = Spring::liquid_morph(0.25);
            self.open_anim.target = 1.0;
        }
    }

    pub fn clear(&mut self) {
        self.unregister_all_thumbnails();
        self.app_id = None;
        self.app_name.clear();
        self.app_icon_raw = None;
        self.app_icon_bmp = None;
        self.app_icon_dirty = false;
        self.cards.clear();
        self.overflow_count = 0;
        self.last_host_hwnd = None;
        self.thumbnails_dirty = false;
        self.open_anim.snap(0.0);
        self.ticked_this_frame = false;
        self.mouse_pos = None;
        self.hovered = None;
        self.pressed = None;
    }

    pub fn desired_size(&self) -> (i32, i32) {
        desired_size_for(self.cards.len(), self.overflow_count, self.vertical_dock)
    }

    pub fn sync_thumbnails(&mut self, host_hwnd: HWND, dpi_scale: f32) {
        let dpi_scale = dpi_scale.clamp(0.5, 4.0);
        if host_hwnd.0.is_null() || self.cards.is_empty() {
            self.unregister_all_thumbnails();
            self.last_host_hwnd = None;
            self.thumbnails_dirty = false;
            return;
        }

        if self.last_host_hwnd != Some(host_hwnd) {
            self.unregister_all_thumbnails();
            self.last_host_hwnd = Some(host_hwnd);
            self.thumbnails_dirty = true;
        }

        let dpi_changed = (self.last_dpi_scale - dpi_scale).abs() > 0.001;
        let opacity = (self.open_anim.value.clamp(0.0, 1.0) * 255.0).round() as u8;
        let count = self.cards.len();
        let vertical = self.vertical_dock;

        for (idx, card) in self.cards.iter_mut().enumerate() {
            let src_hwnd = card.info.hwnd;
            if src_hwnd.0.is_null() || src_hwnd == host_hwnd {
                unregister_thumb_handle(&mut card.thumb_handle);
                card.thumb_registered = false;
                card.last_rc_dest = None;
                card.last_opacity = None;
                continue;
            }

            if card.thumb_handle.is_none() {
                match unsafe { DwmRegisterThumbnail(host_hwnd, src_hwnd) } {
                    Ok(handle) if handle != 0 => {
                        card.thumb_handle = Some(handle);
                        card.last_rc_dest = None;
                        card.last_opacity = None;
                    }
                    _ => {
                        card.thumb_registered = false;
                        continue;
                    }
                }
            }

            let Some(handle) = card.thumb_handle else {
                card.thumb_registered = false;
                continue;
            };

            let src_size = unsafe { DwmQueryThumbnailSourceSize(handle) };
            let Ok(sz) = src_size else {
                unregister_thumb_handle(&mut card.thumb_handle);
                card.thumb_registered = false;
                card.last_rc_dest = None;
                card.last_opacity = None;
                continue;
            };

            if sz.cx <= 0 || sz.cy <= 0 {
                // Keep unregistered-fallback rendering active if source has no live surface.
                let hide_props = DWM_THUMBNAIL_PROPERTIES {
                    dwFlags: DWM_TNP_VISIBLE,
                    rcDestination: RECT::default(),
                    rcSource: RECT::default(),
                    opacity: 0,
                    fVisible: false.into(),
                    fSourceClientAreaOnly: false.into(),
                };
                let _ = unsafe { DwmUpdateThumbnailProperties(handle, &hide_props) };
                card.thumb_registered = false;
                card.last_rc_dest = None;
                card.last_opacity = None;
                continue;
            }

            let card_rect = card_rect_for(idx, count, vertical);
            let slot_rect = thumbnail_slot_rect(card_rect);
            let rc_dest = compute_aspect_fit_rect_px(slot_rect, sz.cx, sz.cy, dpi_scale);

            let needs_update = self.thumbnails_dirty
                || dpi_changed
                || !card.thumb_registered
                || card.last_rc_dest != Some(rc_dest)
                || card.last_opacity != Some(opacity);

            if needs_update {
                let props = DWM_THUMBNAIL_PROPERTIES {
                    dwFlags: DWM_TNP_RECTDESTINATION
                        | DWM_TNP_OPACITY
                        | DWM_TNP_VISIBLE
                        | DWM_TNP_SOURCECLIENTAREAONLY,
                    rcDestination: rc_dest,
                    rcSource: RECT::default(),
                    opacity,
                    fVisible: true.into(),
                    fSourceClientAreaOnly: false.into(),
                };
                match unsafe { DwmUpdateThumbnailProperties(handle, &props) } {
                    Ok(()) => {
                        card.thumb_registered = true;
                        card.last_rc_dest = Some(rc_dest);
                        card.last_opacity = Some(opacity);
                    }
                    Err(_) => {
                        unregister_thumb_handle(&mut card.thumb_handle);
                        card.thumb_registered = false;
                        card.last_rc_dest = None;
                        card.last_opacity = None;
                    }
                }
            }
        }

        self.last_dpi_scale = dpi_scale;
        self.thumbnails_dirty = false;
    }

    pub fn tick(&mut self, dt: f32) -> bool {
        self.ticked_this_frame = true;
        self.step_animations(dt)
    }

    fn step_animations(&mut self, dt: f32) -> bool {
        let dt = dt.clamp(0.0, 0.05);
        let mut active = false;

        if !self.open_anim.is_settled() {
            let before = self.open_anim.value;
            if self.open_anim.step(dt) {
                active = true;
            }
            if (self.open_anim.value - before).abs() > 0.001 {
                self.thumbnails_dirty = true;
                active = true;
            }
        }

        let alpha = 1.0 - (-18.0 * dt).exp();
        for (idx, card) in self.cards.iter_mut().enumerate() {
            let target_card = match self.hovered {
                Some(PreviewHit::CardBody(i)) | Some(PreviewHit::CloseButton(i)) if i == idx => 1.0,
                _ => 0.0,
            };
            let target_close = match self.hovered {
                Some(PreviewHit::CloseButton(i)) if i == idx => 1.0,
                _ => 0.0,
            };
            if step_lerp(&mut card.hover_t, target_card, alpha) {
                active = true;
            }
            if step_lerp(&mut card.close_hover_t, target_close, alpha) {
                active = true;
            }
        }

        active
    }

    pub fn render(
        &mut self,
        gfx: &GfxContext,
        surface: &mut CompositionSurface,
        cfg: &AppConfig,
        width: f32,
        height: f32,
        dt: f32,
    ) {
        if !self.ticked_this_frame && dt > 0.0 {
            self.step_animations(dt);
        }
        self.ticked_this_frame = false;

        if self.formats.is_none() {
            self.formats = PreviewTextFormats::new(gfx).ok();
        }
        self.ensure_icon_bitmap(gfx, surface);

        surface.begin_draw();

        if self.cards.is_empty() || width <= 2.0 || height <= 2.0 {
            surface.end_draw();
            return;
        }

        let tokens = ThemeTokens::from_config(cfg);
        let open_t = self.open_anim.value.clamp(0.0, 1.0);
        let base_alpha = if cfg.acrylic_backdrop {
            0.22
        } else {
            cfg.dock_opacity.clamp(0.46, 0.90)
        };
        let radius = if cfg.acrylic_backdrop { 12.0 } else { 16.0 };
        let outer_rect = rect_f(0.0, 0.0, width, height);

        surface.draw_themed_glass(
            cfg,
            SurfaceRole::DenseOverlay,
            outer_rect,
            radius,
            (base_alpha * open_t).max(0.16),
            false,
        );

        let count = self.cards.len();
        let vertical = self.vertical_dock;

        for (idx, card) in self.cards.iter().enumerate() {
            let card_r = card_rect_for(idx, count, vertical);
            let close_r = close_button_rect(card_r);
            let slot_r = thumbnail_slot_rect(card_r);
            let hovered = card.hover_t > 0.35;
            let active = card.info.is_active;

            // Card container surface (recessed obsidian well / Liquid Glass card, platinum rim on hover)
            if tokens.is_liquid {
                surface.draw_themed_card(cfg, card_r, 12.0, hovered);
                if active || card.hover_t > 0.01 {
                    let rim_a = if active {
                        0.34 + 0.16 * card.hover_t
                    } else {
                        0.28 * card.hover_t
                    };
                    surface.stroke_rounded_rect(
                        inset_rect(card_r, 0.5),
                        11.5,
                        1.0,
                        (0.92, 0.94, 0.98, rim_a * open_t),
                    );
                }
            } else {
                let fill_a = (0.64 + 0.14 * card.hover_t + if active { 0.06 } else { 0.0 }) * open_t;
                surface.fill_rounded_rect(card_r, 12.0, (0.094, 0.094, 0.106, fill_a));
                let rim_a = if active {
                    0.26 + 0.18 * card.hover_t
                } else {
                    0.09 + 0.28 * card.hover_t
                };
                surface.stroke_rounded_rect(
                    inset_rect(card_r, 0.5),
                    11.5,
                    1.0,
                    (0.894, 0.894, 0.906, rim_a * open_t),
                );
            }

            // Card header: 16x16 app icon + optional active dot + truncated title + icon-only × close button
            let icon_r = rect_f(card_r.left + 9.0, card_r.top + 8.0, 16.0, 16.0);
            if let Some(ref bmp) = self.app_icon_bmp {
                surface.draw_bitmap(bmp, icon_r, open_t);
            } else {
                surface.fill_rounded_rect(icon_r, 4.0, (1.0, 1.0, 1.0, 0.12 * open_t));
                if let Some(ref fmts) = self.formats {
                    let initial = self.app_name.chars().next().unwrap_or('•').to_string();
                    surface.draw_text(
                        &initial,
                        &fmts.badge,
                        icon_r,
                        scale_alpha(tokens.text_primary, open_t),
                    );
                }
            }

            let mut title_x = card_r.left + 31.0;
            if active {
                // Subtle luminous platinum active dot (never a one-sided bar per DESIGN.md)
                let dot_cx = title_x + 3.0;
                let dot_cy = card_r.top + 16.0;
                surface.fill_ellipse(dot_cx, dot_cy, 4.5, 4.5, (1.0, 1.0, 1.0, 0.16 * open_t));
                surface.fill_ellipse(dot_cx, dot_cy, 2.3, 2.3, (0.94, 0.96, 1.0, 0.96 * open_t));
                title_x += 11.0;
            }

            let title_w = (close_r.left - title_x - 6.0).max(20.0);
            let title_r = rect_f(title_x, card_r.top + 6.0, title_w, 20.0);
            let title_str = if card.info.title.trim().is_empty() {
                self.app_name.as_str()
            } else {
                card.info.title.as_str()
            };
            if let Some(ref fmts) = self.formats {
                let ink = if active || hovered {
                    tokens.text_primary
                } else {
                    tokens.text_secondary
                };
                surface.draw_text_themed(
                    cfg,
                    title_str,
                    &fmts.title,
                    title_r,
                    scale_alpha(ink, open_t),
                );
            }

            // Icon-only × close button (per DESIGN.md rule #2)
            let close_bg_a = (0.04 + 0.08 * card.hover_t) * open_t;
            if card.close_hover_t > 0.02 {
                surface.fill_rounded_rect(
                    close_r,
                    6.0,
                    (0.88, 0.24, 0.26, (0.86 * card.close_hover_t) * open_t),
                );
            } else if close_bg_a > 0.01 {
                surface.fill_rounded_rect(close_r, 6.0, (1.0, 1.0, 1.0, close_bg_a));
            }
            let cx = (close_r.left + close_r.right) * 0.5;
            let cy = (close_r.top + close_r.bottom) * 0.5;
            let cross_col = if card.close_hover_t > 0.3 {
                (1.0, 0.97, 0.97, 0.98 * open_t)
            } else {
                (
                    0.82,
                    0.85,
                    0.90,
                    (0.62 + 0.30 * card.hover_t) * open_t,
                )
            };
            surface.draw_line(cx - 3.4, cy - 3.4, cx + 3.4, cy + 3.4, 1.35, cross_col);
            surface.draw_line(cx + 3.4, cy - 3.4, cx - 3.4, cy + 3.4, 1.35, cross_col);

            // Recessed thumbnail well (subtle frame behind live DWM thumbnail)
            let well_fill = if tokens.is_liquid {
                (0.04, 0.06, 0.10, 0.48 * open_t)
            } else {
                (0.04, 0.045, 0.055, 0.72 * open_t)
            };
            surface.fill_rounded_rect(slot_r, 8.0, well_fill);
            surface.stroke_rounded_rect(
                inset_rect(slot_r, 0.5),
                7.5,
                0.85,
                (1.0, 1.0, 1.0, (0.07 + 0.06 * card.hover_t) * open_t),
            );

            // Graceful fallback when DWM thumbnail is unavailable (elevated/protected/minimized-without-surface)
            if !card.thumb_registered {
                let slot_cx = (slot_r.left + slot_r.right) * 0.5;
                let slot_cy = (slot_r.top + slot_r.bottom) * 0.5 - 10.0;
                let fb_icon = rect_f(slot_cx - 14.0, slot_cy - 14.0, 28.0, 28.0);
                if let Some(ref bmp) = self.app_icon_bmp {
                    surface.draw_bitmap(bmp, fb_icon, 0.88 * open_t);
                } else {
                    draw_window_placeholder_glyph(
                        surface,
                        slot_cx,
                        slot_cy,
                        scale_alpha(tokens.text_muted, open_t),
                    );
                }
                if let Some(ref fmts) = self.formats {
                    let msg = if card.info.is_minimized {
                        "Minimized"
                    } else {
                        "Preview unavailable"
                    };
                    let lbl_r = rect_f(slot_r.left + 8.0, slot_cy + 18.0, slot_r.right - slot_r.left - 16.0, 18.0);
                    surface.draw_text_themed(
                        cfg,
                        msg,
                        &fmts.muted,
                        lbl_r,
                        scale_alpha(tokens.text_muted, open_t),
                    );
                }
            }
        }

        // Compact overflow footer hint when an app has more than MAX_PREVIEW_CARDS windows
        if self.overflow_count > 0 {
            if let Some(ref fmts) = self.formats {
                let label = if self.overflow_count == 1 {
                    "+1 more window".to_string()
                } else {
                    format!("+{} more windows", self.overflow_count)
                };
                let footer_r = rect_f(
                    OUTER_PAD,
                    (height - OVERFLOW_FOOTER_H - 4.0).max(0.0),
                    (width - OUTER_PAD * 2.0).max(20.0),
                    OVERFLOW_FOOTER_H,
                );
                surface.draw_text_themed(
                    cfg,
                    &label,
                    &fmts.muted,
                    footer_r,
                    scale_alpha(tokens.text_muted, open_t),
                );
            }
        }

        surface.end_draw();
    }

    pub fn on_mouse_move(&mut self, x: f32, y: f32) -> bool {
        self.mouse_pos = Some((x, y));
        let next = self.hit_test(x, y);
        if next != self.hovered {
            self.hovered = next;
            true
        } else {
            false
        }
    }

    pub fn on_mouse_down(&mut self, x: f32, y: f32) -> bool {
        self.mouse_pos = Some((x, y));
        let hit = self.hit_test(x, y);
        self.hovered = hit;
        self.pressed = hit;
        hit.is_some()
    }

    pub fn on_mouse_up(&mut self, x: f32, y: f32) -> Option<PreviewAction> {
        self.mouse_pos = Some((x, y));
        let released = self.hit_test(x, y);
        self.hovered = released;
        let pressed = self.pressed.take()?;
        if released != Some(pressed) {
            return None;
        }
        match pressed {
            PreviewHit::CloseButton(idx) => self
                .cards
                .get(idx)
                .map(|c| PreviewAction::CloseWindow(c.info.hwnd.0 as isize)),
            PreviewHit::CardBody(idx) => self
                .cards
                .get(idx)
                .map(|c| PreviewAction::FocusWindow(c.info.hwnd.0 as isize)),
        }
    }

    pub fn on_mouse_leave(&mut self) -> bool {
        let had_state =
            self.mouse_pos.is_some() || self.hovered.is_some() || self.pressed.is_some();
        self.mouse_pos = None;
        self.hovered = None;
        self.pressed = None;
        had_state
    }

    fn hit_test(&self, x: f32, y: f32) -> Option<PreviewHit> {
        let count = self.cards.len();
        if count == 0 {
            return None;
        }
        let vertical = self.vertical_dock;
        for idx in 0..count {
            let card_r = card_rect_for(idx, count, vertical);
            if !point_in_rect(x, y, card_r) {
                continue;
            }
            let close_r = close_button_rect(card_r);
            if point_in_rect(x, y, close_r) {
                return Some(PreviewHit::CloseButton(idx));
            }
            return Some(PreviewHit::CardBody(idx));
        }
        None
    }

    fn ensure_icon_bitmap(&mut self, gfx: &GfxContext, surface: &CompositionSurface) {
        let dc_ptr = surface.dc.as_raw() as usize;
        if self.app_icon_dc_ptr != dc_ptr {
            self.app_icon_bmp = None;
            self.app_icon_dc_ptr = dc_ptr;
            self.app_icon_dirty = true;
        }
        if self.app_icon_dirty {
            self.app_icon_dirty = false;
            self.app_icon_bmp = self.app_icon_raw.as_ref().and_then(|raw| {
                gfx.load_bitmap_from_bgra(&surface.dc, raw.width, raw.height, &raw.bgra)
                    .ok()
            });
        }
    }

    fn unregister_all_thumbnails(&mut self) {
        for card in &mut self.cards {
            unregister_thumb_handle(&mut card.thumb_handle);
            card.thumb_registered = false;
            card.last_rc_dest = None;
            card.last_opacity = None;
        }
    }
}

fn unregister_thumb_handle(handle: &mut Option<isize>) {
    if let Some(h) = handle.take() {
        if h != 0 {
            unsafe {
                let _ = DwmUnregisterThumbnail(h);
            }
        }
    }
}

fn grid_dimensions(card_count: usize, vertical_dock: bool) -> (usize, usize) {
    let n = card_count.min(MAX_PREVIEW_CARDS);
    if n == 0 {
        return (0, 0);
    }
    if !vertical_dock {
        (n, 1)
    } else if n <= 2 {
        (1, n)
    } else {
        // 3..=4 windows use a compact 2x2 grid for Left/Right docks so height never overflows screen
        (2, n.div_ceil(2))
    }
}

fn desired_size_for(card_count: usize, overflow_count: usize, vertical_dock: bool) -> (i32, i32) {
    let (cols, rows) = grid_dimensions(card_count, vertical_dock);
    if cols == 0 || rows == 0 {
        return (0, 0);
    }
    let w = OUTER_PAD * 2.0 + cols as f32 * CARD_W + (cols - 1) as f32 * CARD_GAP;
    let footer = if overflow_count > 0 {
        OVERFLOW_FOOTER_H
    } else {
        0.0
    };
    let h = OUTER_PAD * 2.0 + rows as f32 * CARD_H + (rows - 1) as f32 * CARD_GAP + footer;
    (w.round() as i32, h.round() as i32)
}

fn card_rect_for(index: usize, card_count: usize, vertical_dock: bool) -> D2D_RECT_F {
    let (cols, _) = grid_dimensions(card_count, vertical_dock);
    let cols = cols.max(1);
    let col = index % cols;
    let row = index / cols;
    let x = OUTER_PAD + col as f32 * (CARD_W + CARD_GAP);
    let y = OUTER_PAD + row as f32 * (CARD_H + CARD_GAP);
    rect_f(x, y, CARD_W, CARD_H)
}

fn close_button_rect(card_r: D2D_RECT_F) -> D2D_RECT_F {
    rect_f(
        card_r.right - CLOSE_BTN_MARGIN - CLOSE_BTN_SIZE,
        card_r.top + CLOSE_BTN_MARGIN,
        CLOSE_BTN_SIZE,
        CLOSE_BTN_SIZE,
    )
}

fn thumbnail_slot_rect(card_r: D2D_RECT_F) -> D2D_RECT_F {
    D2D_RECT_F {
        left: card_r.left + SLOT_INSET,
        top: card_r.top + CARD_HEADER_H,
        right: card_r.right - SLOT_INSET,
        bottom: card_r.bottom - SLOT_INSET,
    }
}

pub(crate) fn compute_aspect_fit_rect_px(
    slot_logical: D2D_RECT_F,
    src_w: i32,
    src_h: i32,
    dpi_scale: f32,
) -> RECT {
    let dpi = dpi_scale.clamp(0.5, 4.0);
    let dst_l = slot_logical.left * dpi;
    let dst_t = slot_logical.top * dpi;
    let dst_r = slot_logical.right * dpi;
    let dst_b = slot_logical.bottom * dpi;
    let slot_w = (dst_r - dst_l).max(1.0);
    let slot_h = (dst_b - dst_t).max(1.0);

    if src_w <= 0 || src_h <= 0 {
        return RECT {
            left: dst_l.round() as i32,
            top: dst_t.round() as i32,
            right: dst_r.round() as i32,
            bottom: dst_b.round() as i32,
        };
    }

    let sw = src_w as f32;
    let sh = src_h as f32;
    let scale = (slot_w / sw).min(slot_h / sh);
    let fit_w = (sw * scale).clamp(1.0, slot_w);
    let fit_h = (sh * scale).clamp(1.0, slot_h);

    let min_l = dst_l.floor() as i32;
    let min_t = dst_t.floor() as i32;
    let max_r = dst_r.ceil() as i32;
    let max_b = dst_b.ceil() as i32;

    let left = ((dst_l + (slot_w - fit_w) * 0.5).round() as i32).clamp(min_l, max_r - 1);
    let top = ((dst_t + (slot_h - fit_h) * 0.5).round() as i32).clamp(min_t, max_b - 1);
    let right = (left + (fit_w.round() as i32).max(1)).min(max_r);
    let bottom = (top + (fit_h.round() as i32).max(1)).min(max_b);

    RECT {
        left,
        top,
        right,
        bottom,
    }
}

fn draw_window_placeholder_glyph(
    surface: &CompositionSurface,
    cx: f32,
    cy: f32,
    rgba: (f32, f32, f32, f32),
) {
    let r = rect_f(cx - 12.0, cy - 9.0, 24.0, 18.0);
    surface.stroke_rounded_rect(r, 3.5, 1.35, rgba);
    surface.draw_line(r.left + 1.0, r.top + 5.0, r.right - 1.0, r.top + 5.0, 1.1, rgba);
    surface.fill_ellipse(r.left + 4.5, r.top + 2.6, 1.0, 1.0, rgba);
    surface.fill_ellipse(r.left + 7.5, r.top + 2.6, 1.0, 1.0, rgba);
}

fn inset_rect(r: D2D_RECT_F, delta: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.left + delta,
        top: r.top + delta,
        right: r.right - delta,
        bottom: r.bottom - delta,
    }
}

fn scale_alpha(rgba: (f32, f32, f32, f32), factor: f32) -> (f32, f32, f32, f32) {
    (rgba.0, rgba.1, rgba.2, (rgba.3 * factor).clamp(0.0, 1.0))
}

fn step_lerp(current: &mut f32, target: f32, alpha: f32) -> bool {
    let diff = target - *current;
    if diff.abs() < 0.004 {
        if *current != target {
            *current = target;
            return true;
        }
        return false;
    }
    *current += diff * alpha;
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_window(id: isize, active: bool) -> PreviewWindowInfo {
        PreviewWindowInfo {
            hwnd: HWND(id as *mut std::ffi::c_void),
            title: format!("Window {id}"),
            is_active: active,
            is_minimized: false,
        }
    }

    #[test]
    fn desired_size_covers_one_to_six_windows_horizontal_and_vertical() {
        let mut popup = WindowPreviewPopup::new();
        assert_eq!(popup.desired_size(), (0, 0));

        // Horizontal (Bottom/Top dock)
        let horiz_expected = [
            (1usize, (240, 172)),
            (2, (470, 172)),
            (3, (700, 172)),
            (4, (930, 172)),
            (5, (930, 194)), // capped at 4 cards + 22px overflow footer
            (6, (930, 194)),
        ];
        for (count, expected) in horiz_expected {
            let wins: Vec<_> = (1..=count as isize).map(|i| fake_window(i, i == 1)).collect();
            popup.set_target("app.test".into(), "Test".into(), None, wins, false);
            assert_eq!(popup.desired_size(), expected, "horizontal count={count}");
            assert_eq!(popup.window_count(), count);
        }

        // Vertical (Left/Right dock): 1-2 stack vertically, 3-4 use 2x2 grid capped in height
        let vert_expected = [
            (1usize, (240, 172)),
            (2, (240, 334)),
            (3, (470, 334)),
            (4, (470, 334)),
            (5, (470, 356)),
            (6, (470, 356)),
        ];
        for (count, expected) in vert_expected {
            let wins: Vec<_> = (1..=count as isize).map(|i| fake_window(i, i == 1)).collect();
            popup.set_target("app.vert".into(), "Vert".into(), None, wins, true);
            assert_eq!(popup.desired_size(), expected, "vertical count={count}");
        }
    }

    #[test]
    fn aspect_fit_centers_wide_and_tall_sources_within_physical_slot() {
        let card = card_rect_for(0, 1, false);
        let slot = thumbnail_slot_rect(card); // 204x112 logical -> 306x168 at 1.5x DPI

        // 16:9 widescreen window (1920x1080) inside 306x168 slot -> height-limited (~299x168)
        let wide = compute_aspect_fit_rect_px(slot, 1920, 1080, 1.5);
        let wide_w = wide.right - wide.left;
        let wide_h = wide.bottom - wide.top;
        assert!((wide_h - 168).abs() <= 1, "expected full height, got {wide_h}");
        assert!((wide_w as f32 / wide_h as f32 - 16.0 / 9.0).abs() < 0.03);
        assert!(wide.left >= (slot.left * 1.5).floor() as i32);
        assert!(wide.right <= (slot.right * 1.5).ceil() as i32);

        // Portrait window (600x1200) inside 204x112 slot at 1.0x DPI -> height-limited (56x112), centered horizontally
        let tall = compute_aspect_fit_rect_px(slot, 600, 1200, 1.0);
        assert_eq!(tall.bottom - tall.top, 112);
        assert_eq!(tall.right - tall.left, 56);
        let left_margin = tall.left - slot.left.round() as i32;
        let right_margin = slot.right.round() as i32 - tall.right;
        assert!((left_margin - right_margin).abs() <= 1);
    }

    #[test]
    fn press_and_release_hit_testing_distinguishes_focus_close_and_cancel() {
        let mut popup = WindowPreviewPopup::new();
        popup.set_target(
            "app.code".into(),
            "Code".into(),
            None,
            vec![fake_window(101, true), fake_window(202, false)],
            false,
        );

        let card0 = card_rect_for(0, 2, false);
        let card1 = card_rect_for(1, 2, false);
        let close1 = close_button_rect(card1);

        // Clicking card 0 body -> FocusWindow(101)
        let bx = (card0.left + card0.right) * 0.5;
        let by = (card0.top + card0.bottom) * 0.5;
        assert!(popup.on_mouse_down(bx, by));
        assert_eq!(popup.on_mouse_up(bx, by), Some(PreviewAction::FocusWindow(101)));

        // Clicking card 1 close × -> CloseWindow(202)
        let cx = (close1.left + close1.right) * 0.5;
        let cy = (close1.top + close1.bottom) * 0.5;
        assert!(popup.on_mouse_down(cx, cy));
        assert_eq!(popup.on_mouse_up(cx, cy), Some(PreviewAction::CloseWindow(202)));

        // Pressing on card 0 body but dragging to close button on card 1 -> cancelled (None)
        assert!(popup.on_mouse_down(bx, by));
        assert_eq!(popup.on_mouse_up(cx, cy), None);

        // Mouse leave clears active press
        assert!(popup.on_mouse_down(cx, cy));
        assert!(popup.on_mouse_leave());
        assert_eq!(popup.on_mouse_up(cx, cy), None);
    }
}
