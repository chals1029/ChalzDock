use crate::config::{AppConfig, DockPosition};
use crate::gfx::dcomp::{
    point_in_rect, rect_f, CompositionSurface, FontWeight, GfxContext, SurfaceRole, TextAlign,
    ThemeTokens,
};
use crate::gfx::spring::Spring;
use crate::shell::icons::{extract_icon, RawIcon};
use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::io::ErrorKind;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::UNIX_EPOCH;
use windows::core::Interface;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};

pub const MAX_STACK_ENTRIES: usize = 24;
pub const STACK_WIDTH: i32 = 364;
pub const MAX_STACK_HEIGHT: i32 = 392;

const GRID_COLS: usize = 4;
const MAX_VISIBLE_ROWS: usize = 4;
const SIDE_PAD: f32 = 10.0;
const HEADER_H: f32 = 44.0;
const GRID_TOP_PAD: f32 = 6.0;
const GRID_TOP: f32 = HEADER_H + GRID_TOP_PAD;
const BOTTOM_PAD: f32 = 12.0;
const TILE_W: f32 = 80.0;
const TILE_H: f32 = 84.0;
const COL_GAP: f32 = 8.0;
const ROW_GAP: f32 = 8.0;
const ICON_SIZE: f32 = 36.0;
const HEADER_BTN_SIZE: f32 = 26.0;
const HEADER_BTN_GAP: f32 = 6.0;
const STACK_RISE_OFFSET_PX: f32 = 16.0;
const TILE_ROW_STAGGER_SECS: f32 = 0.045;
const TILE_REVEAL_DURATION_SECS: f32 = 0.24;
const TILE_FAN_OFFSET_PX: f32 = 10.0;

const FILE_ATTRIBUTE_HIDDEN: u32 = 0x0000_0002;
const FILE_ATTRIBUTE_SYSTEM: u32 = 0x0000_0004;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StackSortMode {
    #[default]
    Recent,
    Name,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StackAction {
    OpenPath(PathBuf),
    OpenFolder(PathBuf),
    UnpinStack(String),
}

#[derive(Clone)]
pub struct StackEntry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub modified_unix: u64,
    pub icon: Option<RawIcon>,
}

impl fmt::Debug for StackEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StackEntry")
            .field("name", &self.name)
            .field("path", &self.path)
            .field("is_dir", &self.is_dir)
            .field("modified_unix", &self.modified_unix)
            .field(
                "icon",
                &self.icon.as_ref().map(|i| (i.width, i.height)),
            )
            .finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StackHit {
    SortButton,
    OpenFolderButton,
    UnpinButton,
    EntryTile(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum PressTarget {
    SortButton,
    OpenFolderButton,
    UnpinButton,
    Tile(PathBuf),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScanState {
    Idle,
    Loading,
    Ready,
    Missing,
    Error,
}

struct ScanReply {
    generation: u64,
    result: Result<Vec<StackEntry>, Option<ErrorKind>>,
}

struct StackTextFormats {
    header: IDWriteTextFormat,
    badge: IDWriteTextFormat,
    tile_label: IDWriteTextFormat,
    muted: IDWriteTextFormat,
}

impl StackTextFormats {
    fn new(gfx: &GfxContext) -> windows::core::Result<Self> {
        Ok(Self {
            header: gfx.create_text_format(13.0, FontWeight::SemiBold, TextAlign::Left, false)?,
            badge: gfx.create_text_format(10.5, FontWeight::SemiBold, TextAlign::Center, false)?,
            tile_label: gfx.create_text_format(10.5, FontWeight::Normal, TextAlign::Center, true)?,
            muted: gfx.create_text_format(11.0, FontWeight::Normal, TextAlign::Center, false)?,
        })
    }
}

struct ComStaGuard {
    initialized: bool,
}

impl ComStaGuard {
    fn enter() -> Self {
        let initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().is_ok() };
        Self { initialized }
    }
}

impl Drop for ComStaGuard {
    fn drop(&mut self) {
        if self.initialized {
            unsafe {
                CoUninitialize();
            }
        }
    }
}

pub struct StackPopup {
    stack_id: Option<String>,
    title: String,
    folder: Option<PathBuf>,
    sort_mode: StackSortMode,
    scan_state: ScanState,
    scan_generation: u64,
    scan_rx: Option<Receiver<ScanReply>>,
    entries: Vec<StackEntry>,
    tile_hover_t: Vec<f32>,
    btn_hover_t: [f32; 3],
    gpu_icons: HashMap<PathBuf, ID2D1Bitmap1>,
    dc_ptr: usize,
    scroll_y: f32,
    target_scroll_y: f32,
    open_anim: Spring,
    cards_reveal_elapsed: f32,
    spinner_phase: f32,
    ticked_this_frame: bool,
    mouse_pos: Option<(f32, f32)>,
    hovered: Option<StackHit>,
    pressed: Option<PressTarget>,
    formats: Option<StackTextFormats>,
}

impl Default for StackPopup {
    fn default() -> Self {
        Self::new()
    }
}

impl StackPopup {
    pub fn new() -> Self {
        Self {
            stack_id: None,
            title: String::new(),
            folder: None,
            sort_mode: StackSortMode::Recent,
            scan_state: ScanState::Idle,
            scan_generation: 0,
            scan_rx: None,
            entries: Vec::new(),
            tile_hover_t: Vec::new(),
            btn_hover_t: [0.0; 3],
            gpu_icons: HashMap::new(),
            dc_ptr: 0,
            scroll_y: 0.0,
            target_scroll_y: 0.0,
            open_anim: Spring::liquid_morph(0.0),
            cards_reveal_elapsed: 0.0,
            spinner_phase: 0.0,
            ticked_this_frame: false,
            mouse_pos: None,
            hovered: None,
            pressed: None,
            formats: None,
        }
    }

    pub fn stack_id(&self) -> Option<&str> {
        self.stack_id.as_deref()
    }

    pub fn open_folder(&mut self, stack_id: String, title: String, folder: PathBuf) {
        self.stack_id = Some(stack_id);
        self.title = title;
        self.folder = Some(folder.clone());
        self.entries.clear();
        self.tile_hover_t.clear();
        self.gpu_icons.clear();
        self.scroll_y = 0.0;
        self.target_scroll_y = 0.0;
        self.mouse_pos = None;
        self.hovered = None;
        self.pressed = None;
        self.spinner_phase = 0.0;
        self.open_anim = Spring::liquid_morph(0.05);
        self.open_anim.target = 1.0;
        self.cards_reveal_elapsed = 0.0;

        self.start_background_scan(folder, true);
    }

    pub fn poll_scan(&mut self) -> bool {
        let Some(rx) = self.scan_rx.as_ref() else {
            return false;
        };

        let mut latest_matching: Option<ScanReply> = None;
        let mut disconnected = false;
        loop {
            match rx.try_recv() {
                Ok(reply) => {
                    if reply.generation == self.scan_generation {
                        latest_matching = Some(reply);
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    disconnected = true;
                    break;
                }
            }
        }

        if let Some(reply) = latest_matching {
            let was_loading = self.scan_state == ScanState::Loading;
            self.scan_rx = None;
            self.hovered = None;
            self.pressed = None;
            match reply.result {
                Ok(entries) => {
                    self.tile_hover_t = vec![0.0; entries.len()];
                    self.entries = entries;
                    self.scan_state = ScanState::Ready;
                    if was_loading {
                        self.cards_reveal_elapsed = 0.0;
                    }
                    self.gpu_icons.clear();
                    let max_scroll = self.max_scroll_px();
                    self.target_scroll_y = self.target_scroll_y.clamp(0.0, max_scroll);
                    self.scroll_y = self.scroll_y.clamp(0.0, max_scroll);
                }
                Err(Some(ErrorKind::NotFound)) => {
                    self.entries.clear();
                    self.tile_hover_t.clear();
                    self.gpu_icons.clear();
                    self.scan_state = ScanState::Missing;
                    self.scroll_y = 0.0;
                    self.target_scroll_y = 0.0;
                }
                Err(_) => {
                    self.entries.clear();
                    self.tile_hover_t.clear();
                    self.gpu_icons.clear();
                    self.scan_state = ScanState::Error;
                    self.scroll_y = 0.0;
                    self.target_scroll_y = 0.0;
                }
            }
            return true;
        }

        if disconnected {
            self.scan_rx = None;
            if self.scan_state == ScanState::Loading {
                self.hovered = None;
                self.pressed = None;
                self.scan_state = ScanState::Error;
                return true;
            }
        }

        false
    }

    pub fn desired_size(&self) -> (i32, i32) {
        desired_size_for_count(self.entries.len())
    }

    pub fn on_scroll(&mut self, delta: f32) -> bool {
        if !delta.is_finite() || delta.abs() < 0.001 {
            return false;
        }
        let max_scroll = self.max_scroll_px();
        if max_scroll <= 0.0 {
            return false;
        }
        let step = (delta / 120.0) * (TILE_H + ROW_GAP) * 0.85;
        let next = (self.target_scroll_y - step).clamp(0.0, max_scroll);
        if (next - self.target_scroll_y).abs() > 0.01 {
            self.target_scroll_y = next;
            true
        } else {
            false
        }
    }

    pub fn tick(&mut self, dt: f32) -> bool {
        self.ticked_this_frame = true;
        self.step_animations(dt)
    }

    fn step_animations(&mut self, dt: f32) -> bool {
        let dt = dt.clamp(0.0, 0.05);
        let mut active = false;

        if !self.open_anim.is_settled() && self.open_anim.step(dt) {
            active = true;
        }

        let max_reveal = self.max_cards_reveal_secs();
        if self.scan_state == ScanState::Ready
            && !self.entries.is_empty()
            && self.cards_reveal_elapsed < max_reveal
        {
            self.cards_reveal_elapsed = (self.cards_reveal_elapsed + dt).min(max_reveal);
            active = true;
        }

        if self.scan_state == ScanState::Loading {
            self.spinner_phase = (self.spinner_phase + dt * 360.0) % 360.0;
            active = true;
        }

        let max_scroll = self.max_scroll_px();
        self.target_scroll_y = self.target_scroll_y.clamp(0.0, max_scroll);
        let scroll_diff = self.target_scroll_y - self.scroll_y;
        if scroll_diff.abs() < 0.35 {
            if self.scroll_y != self.target_scroll_y {
                self.scroll_y = self.target_scroll_y;
                active = true;
            }
        } else {
            let alpha = 1.0 - (-18.0 * dt).exp();
            self.scroll_y += scroll_diff * alpha;
            active = true;
        }

        let hover_alpha = 1.0 - (-18.0 * dt).exp();
        if self.tile_hover_t.len() != self.entries.len() {
            self.tile_hover_t.resize(self.entries.len(), 0.0);
        }
        for (idx, val) in self.tile_hover_t.iter_mut().enumerate() {
            let target = if self.hovered == Some(StackHit::EntryTile(idx)) {
                1.0
            } else {
                0.0
            };
            if step_lerp(val, target, hover_alpha) {
                active = true;
            }
        }

        let btn_targets = [
            if self.hovered == Some(StackHit::SortButton) {
                1.0
            } else {
                0.0
            },
            if self.hovered == Some(StackHit::OpenFolderButton) {
                1.0
            } else {
                0.0
            },
            if self.hovered == Some(StackHit::UnpinButton) {
                1.0
            } else {
                0.0
            },
        ];
        for (val, target) in self.btn_hover_t.iter_mut().zip(btn_targets) {
            if step_lerp(val, target, hover_alpha) {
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
            self.formats = StackTextFormats::new(gfx).ok();
        }
        self.sync_gpu_icons(gfx, surface);

        surface.begin_draw();

        if width <= 2.0 || height <= 2.0 {
            surface.end_draw();
            return;
        }

        let open_transform = stack_open_transform(cfg.dock_position, self.open_anim.value, width, height);
        if let Some(ref m) = open_transform {
            unsafe {
                surface.dc.SetTransform(m);
            }
        }

        let tokens = ThemeTokens::from_config(cfg);
        let open_t = self.open_anim.value.clamp(0.0, 1.0);
        let base_alpha = if cfg.acrylic_backdrop {
            0.22
        } else {
            cfg.dock_opacity.clamp(0.46, 0.90)
        };
        let radius = if cfg.acrylic_backdrop { 12.0 } else { 16.0 };
        let shell_r = rect_f(0.0, 0.0, width, height);

        surface.draw_themed_glass(
            cfg,
            SurfaceRole::DenseOverlay,
            shell_r,
            radius,
            (base_alpha * open_t).max(0.16),
            false,
        );

        let header = header_layout(width);

        // Header title
        if let Some(ref fmts) = self.formats {
            let title_text = if self.title.trim().is_empty() {
                "Stack"
            } else {
                self.title.as_str()
            };
            surface.draw_text_themed(
                cfg,
                title_text,
                &fmts.header,
                header.title_rect,
                scale_alpha(tokens.text_primary, open_t),
            );

            // Tabular item count pill (shown once scanned)
            if self.scan_state == ScanState::Ready {
                let pill_a = if tokens.is_liquid { 0.16 } else { 0.085 } * open_t;
                surface.fill_rounded_rect(header.count_pill, 7.0, (1.0, 1.0, 1.0, pill_a));
                surface.draw_text_themed(
                    cfg,
                    &format!("{}", self.entries.len()),
                    &fmts.badge,
                    header.count_pill,
                    scale_alpha(tokens.text_secondary, open_t),
                );
            }
        }

        // 3 icon-only header action buttons (per DESIGN.md rule #2 — NEVER text labels)
        self.draw_header_button(
            surface,
            cfg,
            &tokens,
            header.sort_btn,
            self.btn_hover_t[0],
            false,
            open_t,
        );
        draw_sort_icon(
            surface,
            header.sort_btn,
            self.sort_mode,
            scale_alpha(
                if self.btn_hover_t[0] > 0.3 {
                    tokens.text_primary
                } else {
                    tokens.text_secondary
                },
                open_t,
            ),
        );

        self.draw_header_button(
            surface,
            cfg,
            &tokens,
            header.open_folder_btn,
            self.btn_hover_t[1],
            false,
            open_t,
        );
        draw_open_folder_icon(
            surface,
            header.open_folder_btn,
            scale_alpha(
                if self.btn_hover_t[1] > 0.3 {
                    tokens.text_primary
                } else {
                    tokens.text_secondary
                },
                open_t,
            ),
        );

        self.draw_header_button(
            surface,
            cfg,
            &tokens,
            header.unpin_btn,
            self.btn_hover_t[2],
            true,
            open_t,
        );
        let unpin_ink = if self.btn_hover_t[2] > 0.3 {
            (1.0, 0.78, 0.80, 0.98 * open_t)
        } else {
            scale_alpha(tokens.text_secondary, open_t)
        };
        draw_unpin_icon(surface, header.unpin_btn, unpin_ink);

        // Header hairline divider
        surface.draw_line(
            12.0,
            HEADER_H,
            width - 12.0,
            HEADER_H,
            1.0,
            scale_alpha(tokens.divider, open_t),
        );

        let viewport_r = grid_viewport_rect(width, height);
        match &self.scan_state {
            ScanState::Loading => {
                let cx = (viewport_r.left + viewport_r.right) * 0.5;
                let cy = (viewport_r.top + viewport_r.bottom) * 0.5 - 10.0;
                surface.stroke_ellipse(cx, cy, 10.0, 10.0, 1.6, (1.0, 1.0, 1.0, 0.14 * open_t));
                surface.draw_arc(
                    cx,
                    cy,
                    10.0,
                    self.spinner_phase,
                    105.0,
                    1.8,
                    (0.92, 0.94, 0.98, 0.90 * open_t),
                );
                if let Some(ref fmts) = self.formats {
                    surface.draw_text_themed(
                        cfg,
                        "Loading folder...",
                        &fmts.muted,
                        rect_f(viewport_r.left + 12.0, cy + 16.0, viewport_r.right - viewport_r.left - 24.0, 18.0),
                        scale_alpha(tokens.text_muted, open_t),
                    );
                }
            }
            ScanState::Missing => {
                let cx = (viewport_r.left + viewport_r.right) * 0.5;
                let cy = (viewport_r.top + viewport_r.bottom) * 0.5 - 10.0;
                draw_folder_vector_icon(surface, cx, cy, (0.94, 0.62, 0.64, 0.82 * open_t));
                if let Some(ref fmts) = self.formats {
                    surface.draw_text_themed(
                        cfg,
                        "Folder not found",
                        &fmts.muted,
                        rect_f(viewport_r.left + 12.0, cy + 18.0, viewport_r.right - viewport_r.left - 24.0, 18.0),
                        (0.96, 0.72, 0.74, 0.92 * open_t),
                    );
                }
            }
            ScanState::Error => {
                let cx = (viewport_r.left + viewport_r.right) * 0.5;
                let cy = (viewport_r.top + viewport_r.bottom) * 0.5 - 10.0;
                draw_folder_vector_icon(surface, cx, cy, scale_alpha(tokens.text_muted, open_t));
                if let Some(ref fmts) = self.formats {
                    surface.draw_text_themed(
                        cfg,
                        "Unable to read folder",
                        &fmts.muted,
                        rect_f(viewport_r.left + 12.0, cy + 18.0, viewport_r.right - viewport_r.left - 24.0, 18.0),
                        scale_alpha(tokens.text_muted, open_t),
                    );
                }
            }
            ScanState::Idle | ScanState::Ready if self.entries.is_empty() => {
                let cx = (viewport_r.left + viewport_r.right) * 0.5;
                let cy = (viewport_r.top + viewport_r.bottom) * 0.5 - 10.0;
                draw_folder_vector_icon(surface, cx, cy, scale_alpha(tokens.text_muted, open_t));
                if let Some(ref fmts) = self.formats {
                    surface.draw_text_themed(
                        cfg,
                        "Folder is empty",
                        &fmts.muted,
                        rect_f(viewport_r.left + 12.0, cy + 18.0, viewport_r.right - viewport_r.left - 24.0, 18.0),
                        scale_alpha(tokens.text_muted, open_t),
                    );
                }
            }
            ScanState::Idle | ScanState::Ready => {
                let clipped = surface.push_rounded_clip(viewport_r, 8.0);
                for (idx, entry) in self.entries.iter().enumerate() {
                    let row = idx / GRID_COLS;
                    let tile_t = tile_reveal_progress(row, self.cards_reveal_elapsed);
                    if tile_t <= 0.005 {
                        continue;
                    }
                    let tile_alpha = open_t * tile_t;
                    let tile_y_shift = (1.0 - tile_t) * TILE_FAN_OFFSET_PX;
                    let base_tile_r = tile_rect_for(idx, self.scroll_y);
                    let tile_r = D2D_RECT_F {
                        left: base_tile_r.left,
                        top: base_tile_r.top + tile_y_shift,
                        right: base_tile_r.right,
                        bottom: base_tile_r.bottom + tile_y_shift,
                    };
                    if tile_r.bottom < viewport_r.top - 4.0 || tile_r.top > viewport_r.bottom + 4.0 {
                        continue;
                    }
                    let hover_t = self.tile_hover_t.get(idx).copied().unwrap_or(0.0);
                    let is_hovered = hover_t > 0.35;

                    // Tile surface: subtle obsidian hover well or Liquid Glass specular highlight
                    if hover_t > 0.01 {
                        if tokens.is_liquid {
                            surface.draw_themed_card(cfg, tile_r, 11.0, is_hovered);
                        } else {
                            surface.fill_rounded_rect(
                                tile_r,
                                11.0,
                                (1.0, 1.0, 1.0, (0.11 * hover_t) * tile_alpha),
                            );
                            surface.stroke_rounded_rect(
                                inset_rect(tile_r, 0.5),
                                10.5,
                                0.9,
                                (0.92, 0.94, 0.98, (0.24 * hover_t) * tile_alpha),
                            );
                        }
                        // Crisp top specular highlight glint on hover
                        surface.draw_line(
                            tile_r.left + 12.0,
                            tile_r.top + 1.0,
                            tile_r.right - 12.0,
                            tile_r.top + 1.0,
                            1.0,
                            (1.0, 1.0, 1.0, (0.26 * hover_t) * tile_alpha),
                        );
                    }

                    // 36x36 crisp Shell icon (with subtle vertical hover lift) or vector fallback
                    let lift = 2.0 * hover_t;
                    let ix = tile_r.left + (TILE_W - ICON_SIZE) * 0.5;
                    let iy = tile_r.top + 9.0 - lift;
                    let icon_r = rect_f(ix, iy, ICON_SIZE, ICON_SIZE);
                    if let Some(bmp) = self.gpu_icons.get(&entry.path) {
                        surface.draw_bitmap(bmp, icon_r, tile_alpha);
                    } else {
                        let icx = ix + ICON_SIZE * 0.5;
                        let icy = iy + ICON_SIZE * 0.5;
                        let glyph_col = scale_alpha(
                            if is_hovered {
                                tokens.text_primary
                            } else {
                                tokens.text_secondary
                            },
                            tile_alpha,
                        );
                        if entry.is_dir {
                            draw_folder_vector_icon(surface, icx, icy, glyph_col);
                        } else {
                            draw_file_vector_icon(surface, icx, icy, glyph_col);
                        }
                    }

                    // 2-line ellipsized filename
                    if let Some(ref fmts) = self.formats {
                        let lbl_r = rect_f(tile_r.left + 4.0, tile_r.top + 49.0, TILE_W - 8.0, 31.0);
                        let ink = if is_hovered {
                            tokens.text_primary
                        } else {
                            tokens.text_secondary
                        };
                        surface.draw_text_themed(
                            cfg,
                            &entry.name,
                            &fmts.tile_label,
                            lbl_r,
                            scale_alpha(ink, tile_alpha),
                        );
                    }
                }
                if clipped {
                    surface.pop_rounded_clip();
                }

                // Slim platinum scrollbar thumb when entries overflow visible viewport
                let max_scroll = self.max_scroll_px_for_height(height);
                if max_scroll > 0.5 {
                    let vp_h = (viewport_r.bottom - viewport_r.top).max(1.0);
                    let content_h = content_height_for_count(self.entries.len()).max(vp_h);
                    let thumb_h = (vp_h * (vp_h / content_h)).clamp(24.0, vp_h - 8.0);
                    let frac = (self.scroll_y / max_scroll).clamp(0.0, 1.0);
                    let thumb_y = viewport_r.top + (vp_h - thumb_h) * frac;
                    surface.fill_rounded_rect(
                        rect_f(width - 5.5, thumb_y, 2.5, thumb_h),
                        1.25,
                        (0.92, 0.94, 0.98, 0.30 * open_t),
                    );
                }
            }
        }

        if open_transform.is_some() {
            unsafe {
                surface.dc.SetTransform(&Matrix3x2::identity());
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

    fn press_target_for_hit(&self, hit: StackHit) -> Option<PressTarget> {
        match hit {
            StackHit::SortButton => Some(PressTarget::SortButton),
            StackHit::OpenFolderButton => Some(PressTarget::OpenFolderButton),
            StackHit::UnpinButton => Some(PressTarget::UnpinButton),
            StackHit::EntryTile(idx) => self
                .entries
                .get(idx)
                .map(|entry| PressTarget::Tile(entry.path.clone())),
        }
    }

    pub fn on_mouse_down(&mut self, x: f32, y: f32) -> bool {
        self.mouse_pos = Some((x, y));
        let hit = self.hit_test(x, y);
        self.hovered = hit;
        self.pressed = hit.and_then(|h| self.press_target_for_hit(h));
        hit.is_some()
    }

    pub fn on_mouse_up(&mut self, x: f32, y: f32) -> Option<StackAction> {
        self.mouse_pos = Some((x, y));
        let released = self.hit_test(x, y);
        self.hovered = released;
        let pressed = self.pressed.take()?;
        let released_target = released.and_then(|h| self.press_target_for_hit(h))?;
        if released_target != pressed {
            return None;
        }
        match pressed {
            PressTarget::SortButton => {
                self.toggle_sort_mode();
                None
            }
            PressTarget::OpenFolderButton => self.folder.clone().map(StackAction::OpenFolder),
            PressTarget::UnpinButton => self.stack_id.clone().map(StackAction::UnpinStack),
            PressTarget::Tile(path) => Some(StackAction::OpenPath(path)),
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

    fn toggle_sort_mode(&mut self) {
        self.sort_mode = match self.sort_mode {
            StackSortMode::Recent => StackSortMode::Name,
            StackSortMode::Name => StackSortMode::Recent,
        };
        sort_entries(&mut self.entries, self.sort_mode);
        self.hovered = None;
        self.pressed = None;
        self.scroll_y = 0.0;
        self.target_scroll_y = 0.0;

        // Rescan asynchronously so folders with >24 files pull the true top-24 in the new sort order
        if let Some(folder) = self.folder.clone() {
            self.start_background_scan(folder, false);
        }
    }

    fn start_background_scan(&mut self, folder: PathBuf, show_loading: bool) {
        self.scan_generation = self.scan_generation.wrapping_add(1);
        let generation = self.scan_generation;
        let sort_mode = self.sort_mode;
        if show_loading {
            self.scan_state = ScanState::Loading;
        }
        let (tx, rx) = mpsc::channel();
        self.scan_rx = Some(rx);

        let spawned = std::thread::Builder::new()
            .name("stack-scanner".into())
            .spawn(move || {
                let _com = ComStaGuard::enter();
                let result = scan_stack_entries_sync(&folder, sort_mode).map_err(|e| Some(e.kind()));
                let _ = tx.send(ScanReply { generation, result });
            });
        if spawned.is_err() {
            self.scan_rx = None;
            self.scan_state = ScanState::Error;
        }
    }

    fn hit_test(&self, x: f32, y: f32) -> Option<StackHit> {
        let (dw, dh) = self.desired_size();
        let w = dw as f32;
        let h = dh as f32;
        let header = header_layout(w);

        if point_in_rect(x, y, header.sort_btn) {
            return Some(StackHit::SortButton);
        }
        if point_in_rect(x, y, header.open_folder_btn) {
            return Some(StackHit::OpenFolderButton);
        }
        if point_in_rect(x, y, header.unpin_btn) {
            return Some(StackHit::UnpinButton);
        }

        let viewport_r = grid_viewport_rect(w, h);
        if !point_in_rect(x, y, viewport_r) {
            return None;
        }

        for idx in 0..self.entries.len() {
            let tile_r = tile_rect_for(idx, self.scroll_y);
            if point_in_rect(x, y, tile_r) {
                return Some(StackHit::EntryTile(idx));
            }
        }
        None
    }

    fn max_scroll_px(&self) -> f32 {
        let h = self.desired_size().1 as f32;
        self.max_scroll_px_for_height(h)
    }

    fn max_cards_reveal_secs(&self) -> f32 {
        if self.entries.is_empty() {
            return 0.0;
        }
        let visible_rows = self.entries.len().div_ceil(GRID_COLS).clamp(1, MAX_VISIBLE_ROWS);
        (visible_rows.saturating_sub(1) as f32) * TILE_ROW_STAGGER_SECS + TILE_REVEAL_DURATION_SECS
    }

    fn max_scroll_px_for_height(&self, height: f32) -> f32 {
        let viewport_h = (height - GRID_TOP - BOTTOM_PAD).max(TILE_H);
        let content_h = content_height_for_count(self.entries.len());
        (content_h - viewport_h).max(0.0)
    }

    fn sync_gpu_icons(&mut self, gfx: &GfxContext, surface: &CompositionSurface) {
        let dc_ptr = surface.dc.as_raw() as usize;
        if self.dc_ptr != dc_ptr {
            self.gpu_icons.clear();
            self.dc_ptr = dc_ptr;
        }
        for entry in &self.entries {
            if self.gpu_icons.contains_key(&entry.path) {
                continue;
            }
            if let Some(ref raw) = entry.icon {
                if let Ok(bmp) =
                    gfx.load_bitmap_from_bgra(&surface.dc, raw.width, raw.height, &raw.bgra)
                {
                    self.gpu_icons.insert(entry.path.clone(), bmp);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_header_button(
        &self,
        surface: &CompositionSurface,
        cfg: &AppConfig,
        tokens: &ThemeTokens,
        rect: D2D_RECT_F,
        hover_t: f32,
        danger: bool,
        open_t: f32,
    ) {
        if danger && hover_t > 0.02 {
            surface.fill_rounded_rect(rect, 7.0, (0.88, 0.24, 0.26, (0.28 * hover_t) * open_t));
            surface.stroke_rounded_rect(
                inset_rect(rect, 0.5),
                6.5,
                0.85,
                (0.96, 0.42, 0.44, (0.45 * hover_t) * open_t),
            );
            return;
        }

        if tokens.is_liquid {
            surface.draw_themed_card(cfg, rect, 7.0, hover_t > 0.35);
        } else {
            let fill_a = (0.055 + 0.095 * hover_t) * open_t;
            let rim_a = (0.085 + 0.14 * hover_t) * open_t;
            surface.fill_rounded_rect(rect, 7.0, (1.0, 1.0, 1.0, fill_a));
            surface.stroke_rounded_rect(inset_rect(rect, 0.5), 6.5, 0.85, (1.0, 1.0, 1.0, rim_a));
        }
    }
}

pub fn scan_stack_entries_sync(
    folder: &Path,
    sort: StackSortMode,
) -> std::io::Result<Vec<StackEntry>> {
    let read_dir = fs::read_dir(folder)?;
    let mut entries = Vec::new();

    for dir_entry in read_dir.flatten() {
        let name = dir_entry.file_name().to_string_lossy().to_string();
        if is_ignored_entry_name(&name) {
            continue;
        }
        let Ok(meta) = dir_entry.metadata() else {
            continue;
        };
        let attrs = meta.file_attributes();
        if (attrs & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM)) != 0 {
            continue;
        }
        let modified_unix = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);

        entries.push(StackEntry {
            name,
            path: dir_entry.path(),
            is_dir: meta.is_dir(),
            modified_unix,
            icon: None,
        });
    }

    sort_entries(&mut entries, sort);
    entries.truncate(MAX_STACK_ENTRIES);

    for entry in &mut entries {
        let path_str = entry.path.to_string_lossy();
        entry.icon = extract_icon(&path_str, 64);
    }

    Ok(entries)
}

fn is_ignored_entry_name(name: &str) -> bool {
    if name.is_empty() || name.starts_with('.') || name.starts_with("~$") {
        return true;
    }
    let lower = name.to_ascii_lowercase();
    matches!(lower.as_str(), "desktop.ini" | "thumbs.db")
}

fn sort_entries(entries: &mut [StackEntry], sort: StackSortMode) {
    match sort {
        StackSortMode::Recent => {
            entries.sort_by(|a, b| {
                b.modified_unix
                    .cmp(&a.modified_unix)
                    .then_with(|| {
                        a.name
                            .to_ascii_lowercase()
                            .cmp(&b.name.to_ascii_lowercase())
                    })
                    .then_with(|| a.name.cmp(&b.name))
            });
        }
        StackSortMode::Name => {
            entries.sort_by(|a, b| {
                a.name
                    .to_ascii_lowercase()
                    .cmp(&b.name.to_ascii_lowercase())
                    .then_with(|| a.name.cmp(&b.name))
            });
        }
    }
}

struct HeaderLayout {
    title_rect: D2D_RECT_F,
    count_pill: D2D_RECT_F,
    sort_btn: D2D_RECT_F,
    open_folder_btn: D2D_RECT_F,
    unpin_btn: D2D_RECT_F,
}

fn header_layout(width: f32) -> HeaderLayout {
    let btn_y = (HEADER_H - HEADER_BTN_SIZE) * 0.5;
    let unpin_x = width - SIDE_PAD - HEADER_BTN_SIZE;
    let open_x = unpin_x - HEADER_BTN_GAP - HEADER_BTN_SIZE;
    let sort_x = open_x - HEADER_BTN_GAP - HEADER_BTN_SIZE;

    let count_w = 26.0;
    let count_h = 18.0;
    let count_x = sort_x - 8.0 - count_w;
    let count_y = (HEADER_H - count_h) * 0.5;

    let title_x = 14.0;
    let title_w = (count_x - title_x - 8.0).max(40.0);

    HeaderLayout {
        title_rect: rect_f(title_x, 11.0, title_w, 22.0),
        count_pill: rect_f(count_x, count_y, count_w, count_h),
        sort_btn: rect_f(sort_x, btn_y, HEADER_BTN_SIZE, HEADER_BTN_SIZE),
        open_folder_btn: rect_f(open_x, btn_y, HEADER_BTN_SIZE, HEADER_BTN_SIZE),
        unpin_btn: rect_f(unpin_x, btn_y, HEADER_BTN_SIZE, HEADER_BTN_SIZE),
    }
}

fn grid_viewport_rect(width: f32, height: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: 0.0,
        top: GRID_TOP,
        right: width,
        bottom: (height - BOTTOM_PAD).max(GRID_TOP),
    }
}

fn content_height_for_count(entry_count: usize) -> f32 {
    let rows = entry_count.div_ceil(GRID_COLS).max(1);
    rows as f32 * TILE_H + rows.saturating_sub(1) as f32 * ROW_GAP
}

fn desired_size_for_count(entry_count: usize) -> (i32, i32) {
    let rows = entry_count.div_ceil(GRID_COLS).clamp(1, MAX_VISIBLE_ROWS);
    let grid_h = rows as f32 * TILE_H + rows.saturating_sub(1) as f32 * ROW_GAP;
    let height = (HEADER_H + GRID_TOP_PAD + grid_h + BOTTOM_PAD).round() as i32;
    (STACK_WIDTH, height.min(MAX_STACK_HEIGHT))
}

fn tile_rect_for(index: usize, scroll_y: f32) -> D2D_RECT_F {
    let col = index % GRID_COLS;
    let row = index / GRID_COLS;
    let x = SIDE_PAD + col as f32 * (TILE_W + COL_GAP);
    let y = GRID_TOP + row as f32 * (TILE_H + ROW_GAP) - scroll_y;
    rect_f(x, y, TILE_W, TILE_H)
}

fn draw_sort_icon(
    surface: &CompositionSurface,
    btn: D2D_RECT_F,
    mode: StackSortMode,
    col: (f32, f32, f32, f32),
) {
    let cx = (btn.left + btn.right) * 0.5;
    let cy = (btn.top + btn.bottom) * 0.5;
    match mode {
        StackSortMode::Recent => {
            // Crisp single-weight clock glyph (Recent sort)
            surface.stroke_ellipse(cx, cy, 5.8, 5.8, 1.3, col);
            surface.draw_line(cx, cy, cx, cy - 3.4, 1.3, col);
            surface.draw_line(cx, cy, cx + 2.8, cy + 1.4, 1.3, col);
        }
        StackSortMode::Name => {
            // Crisp ascending horizontal sort bars + downward arrow (A-Z sort)
            let lx = cx - 5.6;
            surface.draw_line(lx, cy - 4.0, lx + 6.4, cy - 4.0, 1.35, col);
            surface.draw_line(lx, cy, lx + 4.8, cy, 1.35, col);
            surface.draw_line(lx, cy + 4.0, lx + 3.2, cy + 4.0, 1.35, col);
            let ax = cx + 3.8;
            surface.draw_line(ax, cy - 4.2, ax, cy + 4.2, 1.3, col);
            surface.draw_line(ax - 2.3, cy + 1.9, ax, cy + 4.2, 1.3, col);
            surface.draw_line(ax + 2.3, cy + 1.9, ax, cy + 4.2, 1.3, col);
        }
    }
}

fn draw_open_folder_icon(
    surface: &CompositionSurface,
    btn: D2D_RECT_F,
    col: (f32, f32, f32, f32),
) {
    let cx = (btn.left + btn.right) * 0.5;
    let cy = (btn.top + btn.bottom) * 0.5;
    let s = 1.25;
    // Compact folder outline (bottom-left) + open-out diagonal arrow (top-right)
    surface.draw_line(cx - 5.6, cy - 3.6, cx - 5.6, cy + 4.8, s, col);
    surface.draw_line(cx - 5.6, cy + 4.8, cx + 4.4, cy + 4.8, s, col);
    surface.draw_line(cx + 4.4, cy + 4.8, cx + 4.4, cy + 0.8, s, col);
    surface.draw_line(cx - 5.6, cy - 3.6, cx - 1.6, cy - 3.6, s, col);
    surface.draw_line(cx - 1.6, cy - 3.6, cx - 0.3, cy - 2.1, s, col);
    // Diagonal external open arrow
    surface.draw_line(cx - 0.5, cy + 1.2, cx + 5.4, cy - 4.7, s, col);
    surface.draw_line(cx + 1.8, cy - 4.7, cx + 5.4, cy - 4.7, s, col);
    surface.draw_line(cx + 5.4, cy - 4.7, cx + 5.4, cy - 1.1, s, col);
}

fn draw_unpin_icon(
    surface: &CompositionSurface,
    btn: D2D_RECT_F,
    col: (f32, f32, f32, f32),
) {
    let x = (btn.left + btn.right) * 0.5 - 6.5;
    let y = (btn.top + btn.bottom) * 0.5 - 6.5;
    let s = 1.25;
    let soft = (col.0, col.1, col.2, col.3 * 0.70);
    // Minimal upright thumbtack + diagonal slash (matches app_menu.rs Unpin glyph)
    surface.draw_line(x + 3.8, y + 1.8, x + 9.2, y + 1.8, s, soft);
    surface.draw_line(x + 4.8, y + 1.8, x + 4.0, y + 6.8, s, soft);
    surface.draw_line(x + 8.2, y + 1.8, x + 9.0, y + 6.8, s, soft);
    surface.draw_line(x + 2.8, y + 6.8, x + 10.2, y + 6.8, s, soft);
    surface.draw_line(x + 6.5, y + 6.8, x + 6.5, y + 11.6, s, soft);
    surface.draw_line(x + 1.6, y + 1.6, x + 11.4, y + 11.4, s + 0.1, col);
}

fn draw_folder_vector_icon(
    surface: &CompositionSurface,
    cx: f32,
    cy: f32,
    col: (f32, f32, f32, f32),
) {
    let body = rect_f(cx - 13.0, cy - 7.5, 26.0, 17.5);
    surface.fill_rounded_rect(body, 3.5, (col.0, col.1, col.2, col.3 * 0.14));
    surface.stroke_rounded_rect(body, 3.5, 1.4, col);
    let tab = rect_f(cx - 13.0, cy - 11.0, 11.0, 5.0);
    surface.fill_rounded_rect(tab, 2.0, (col.0, col.1, col.2, col.3 * 0.22));
    surface.stroke_rounded_rect(tab, 2.0, 1.3, col);
}

fn draw_file_vector_icon(
    surface: &CompositionSurface,
    cx: f32,
    cy: f32,
    col: (f32, f32, f32, f32),
) {
    let page = rect_f(cx - 10.0, cy - 12.0, 20.0, 24.0);
    surface.fill_rounded_rect(page, 3.0, (col.0, col.1, col.2, col.3 * 0.12));
    surface.stroke_rounded_rect(page, 3.0, 1.35, col);
    // Crisp interior text lines
    let line_col = (col.0, col.1, col.2, col.3 * 0.65);
    surface.draw_line(cx - 5.5, cy - 4.5, cx + 5.5, cy - 4.5, 1.2, line_col);
    surface.draw_line(cx - 5.5, cy, cx + 5.5, cy, 1.2, line_col);
    surface.draw_line(cx - 5.5, cy + 4.5, cx + 2.5, cy + 4.5, 1.2, line_col);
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

fn stack_open_offset(pos: DockPosition, open_val: f32) -> (f32, f32) {
    let rem = 1.0 - open_val.clamp(0.0, 1.06);
    match pos {
        DockPosition::Bottom => (0.0, STACK_RISE_OFFSET_PX * rem),
        DockPosition::Top => (0.0, -STACK_RISE_OFFSET_PX * rem),
        DockPosition::Left => (-STACK_RISE_OFFSET_PX * rem, 0.0),
        DockPosition::Right => (STACK_RISE_OFFSET_PX * rem, 0.0),
    }
}

fn stack_open_transform(
    pos: DockPosition,
    open_val: f32,
    width: f32,
    height: f32,
) -> Option<Matrix3x2> {
    if (open_val - 1.0).abs() < 0.002 {
        return None;
    }
    let (dx, dy) = stack_open_offset(pos, open_val);
    let scale = 0.96 + 0.04 * open_val.clamp(0.0, 1.04);
    let (px, py) = match pos {
        DockPosition::Bottom => (width * 0.5, height),
        DockPosition::Top => (width * 0.5, 0.0),
        DockPosition::Left => (0.0, height * 0.5),
        DockPosition::Right => (width, height * 0.5),
    };
    Some(Matrix3x2 {
        M11: scale,
        M12: 0.0,
        M21: 0.0,
        M22: scale,
        M31: px * (1.0 - scale) + dx,
        M32: py * (1.0 - scale) + dy,
    })
}

fn tile_reveal_progress(row: usize, reveal_elapsed: f32) -> f32 {
    let row_delay = (row.min(MAX_VISIBLE_ROWS) as f32) * TILE_ROW_STAGGER_SECS;
    let raw = ((reveal_elapsed - row_delay) / TILE_REVEAL_DURATION_SECS).clamp(0.0, 1.0);
    1.0 - (1.0 - raw).powi(3)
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
    use std::time::{Duration, SystemTime};

    fn dummy_entry(name: &str, modified_unix: u64) -> StackEntry {
        StackEntry {
            name: name.to_string(),
            path: PathBuf::from(format!(r"C:\Test\{name}")),
            is_dir: false,
            modified_unix,
            icon: None,
        }
    }

    #[test]
    fn scan_stack_entries_filters_system_temp_files_caps_at_24_and_sorts() {
        let unique = format!(
            "chalzdock_stack_test_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or(Duration::ZERO)
                .as_nanos()
        );
        let dir = std::env::temp_dir().join(unique);
        fs::create_dir_all(&dir).unwrap();

        // Ignored entries that must never appear in stack results
        fs::write(dir.join("desktop.ini"), b"[.ShellClassInfo]").unwrap();
        fs::write(dir.join("Thumbs.db"), b"thumb").unwrap();
        fs::write(dir.join("~$Report.docx"), b"lock").unwrap();
        fs::write(dir.join(".gitignore"), b"target/").unwrap();

        // Create 28 valid files (more than MAX_STACK_ENTRIES = 24)
        for i in 0..28u32 {
            let name = format!("file_{i:02}.txt");
            fs::write(dir.join(name), format!("content {i}")).unwrap();
        }
        fs::create_dir(dir.join("AlphaFolder")).unwrap();

        let by_name = scan_stack_entries_sync(&dir, StackSortMode::Name).unwrap();
        assert_eq!(by_name.len(), MAX_STACK_ENTRIES);
        assert_eq!(by_name[0].name, "AlphaFolder");
        assert!(by_name[0].is_dir);
        assert_eq!(by_name[1].name, "file_00.txt");
        assert!(!by_name.iter().any(|e| {
            let l = e.name.to_ascii_lowercase();
            l == "desktop.ini" || l == "thumbs.db" || l.starts_with("~$") || l.starts_with('.')
        }));

        let by_recent = scan_stack_entries_sync(&dir, StackSortMode::Recent).unwrap();
        assert_eq!(by_recent.len(), MAX_STACK_ENTRIES);
        // Verify non-increasing modified_unix ordering
        for pair in by_recent.windows(2) {
            assert!(pair[0].modified_unix >= pair[1].modified_unix);
        }

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn desired_size_scales_by_rows_and_caps_at_392_height() {
        assert_eq!(desired_size_for_count(0), (364, 146));
        assert_eq!(desired_size_for_count(1), (364, 146));
        assert_eq!(desired_size_for_count(4), (364, 146));
        assert_eq!(desired_size_for_count(5), (364, 238));
        assert_eq!(desired_size_for_count(8), (364, 238));
        assert_eq!(desired_size_for_count(9), (364, 330));
        assert_eq!(desired_size_for_count(12), (364, 330));
        assert_eq!(desired_size_for_count(13), (364, 392));
        assert_eq!(desired_size_for_count(16), (364, 392));
        assert_eq!(desired_size_for_count(24), (364, 392));
    }

    #[test]
    fn hit_testing_covers_header_buttons_and_grid_tiles() {
        let mut popup = StackPopup::new();
        popup.stack_id = Some("stack:downloads".to_string());
        popup.title = "Downloads".to_string();
        popup.folder = Some(PathBuf::from(r"C:\Users\Test\Downloads"));
        popup.scan_state = ScanState::Ready;
        popup.entries = vec![
            dummy_entry("Zeta.pdf", 200),
            dummy_entry("Alpha.png", 100),
        ];

        let header = header_layout(STACK_WIDTH as f32);

        // 1. Click Sort button -> toggles Recent -> Name and returns None
        let sx = (header.sort_btn.left + header.sort_btn.right) * 0.5;
        let sy = (header.sort_btn.top + header.sort_btn.bottom) * 0.5;
        assert_eq!(popup.sort_mode, StackSortMode::Recent);
        assert!(popup.on_mouse_down(sx, sy));
        assert_eq!(popup.on_mouse_up(sx, sy), None);
        assert_eq!(popup.sort_mode, StackSortMode::Name);
        assert_eq!(popup.entries[0].name, "Alpha.png");

        // 2. Click Open Folder button -> StackAction::OpenFolder
        let ox = (header.open_folder_btn.left + header.open_folder_btn.right) * 0.5;
        let oy = (header.open_folder_btn.top + header.open_folder_btn.bottom) * 0.5;
        assert!(popup.on_mouse_down(ox, oy));
        assert_eq!(
            popup.on_mouse_up(ox, oy),
            Some(StackAction::OpenFolder(PathBuf::from(
                r"C:\Users\Test\Downloads"
            )))
        );

        // 3. Click Unpin button -> StackAction::UnpinStack
        let ux = (header.unpin_btn.left + header.unpin_btn.right) * 0.5;
        let uy = (header.unpin_btn.top + header.unpin_btn.bottom) * 0.5;
        assert!(popup.on_mouse_down(ux, uy));
        assert_eq!(
            popup.on_mouse_up(ux, uy),
            Some(StackAction::UnpinStack("stack:downloads".to_string()))
        );

        // 4. Click tile 1 -> StackAction::OpenPath
        let tile1 = tile_rect_for(1, 0.0);
        let tx = (tile1.left + tile1.right) * 0.5;
        let ty = (tile1.top + tile1.bottom) * 0.5;
        assert!(popup.on_mouse_down(tx, ty));
        assert_eq!(
            popup.on_mouse_up(tx, ty),
            Some(StackAction::OpenPath(PathBuf::from(r"C:\Test\Zeta.pdf")))
        );

        // 5. Press on tile 1, drag to header -> cancelled (None)
        assert!(popup.on_mouse_down(tx, ty));
        assert_eq!(popup.on_mouse_up(ox, oy), None);
    }

    #[test]
    fn pressing_tile_across_rescan_or_sort_does_not_open_replacement_file() {
        let mut popup = StackPopup::new();
        popup.stack_id = Some("stack:docs".to_string());
        popup.title = "Docs".to_string();
        popup.scan_state = ScanState::Ready;
        popup.scan_generation = 7;
        popup.entries = vec![
            dummy_entry("Zeta.pdf", 200),
            dummy_entry("Alpha.png", 100),
        ];

        let tile0 = tile_rect_for(0, 0.0);
        let t0x = (tile0.left + tile0.right) * 0.5;
        let t0y = (tile0.top + tile0.bottom) * 0.5;

        // Case 1: Press tile 0 (Zeta.pdf), then rescan replaces index 0 with Alpha.png -> release must NOT open Alpha.png
        assert!(popup.on_mouse_down(t0x, t0y));
        assert_eq!(
            popup.pressed,
            Some(PressTarget::Tile(PathBuf::from(r"C:\Test\Zeta.pdf")))
        );

        let (tx, rx) = mpsc::channel();
        popup.scan_rx = Some(rx);
        tx.send(ScanReply {
            generation: 7,
            result: Ok(vec![
                dummy_entry("Alpha.png", 300),
                dummy_entry("Zeta.pdf", 200),
            ]),
        })
        .unwrap();
        assert!(popup.poll_scan());
        assert!(popup.pressed.is_none());
        assert!(popup.hovered.is_none());
        assert_eq!(popup.on_mouse_up(t0x, t0y), None);

        // Case 2: Press tile 0 (Alpha.png), then sort toggles order (Recent -> Name / Name -> Recent) -> release must NOT open new index 0
        popup.sort_mode = StackSortMode::Name;
        popup.entries = vec![
            dummy_entry("Alpha.png", 100),
            dummy_entry("Zeta.pdf", 500),
        ];
        assert!(popup.on_mouse_down(t0x, t0y));
        popup.toggle_sort_mode();
        assert_eq!(popup.entries[0].name, "Zeta.pdf");
        assert!(popup.pressed.is_none());
        assert_eq!(popup.on_mouse_up(t0x, t0y), None);

        // Case 3: Even if entries reorder directly while pressed holds the old PathBuf, path mismatch blocks release
        assert!(popup.on_mouse_down(t0x, t0y));
        assert_eq!(
            popup.pressed,
            Some(PressTarget::Tile(PathBuf::from(r"C:\Test\Zeta.pdf")))
        );
        popup.entries.swap(0, 1);
        assert_eq!(popup.entries[0].name, "Alpha.png");
        assert_eq!(popup.on_mouse_up(t0x, t0y), None);
    }

    #[test]
    fn stack_popup_spring_rise_directions_tile_stagger_and_settle() {
        // Opening offset points away from each dock edge and reaches (0, 0) when open_t == 1.0
        assert_eq!(stack_open_offset(DockPosition::Bottom, 0.0), (0.0, 16.0));
        assert_eq!(stack_open_offset(DockPosition::Top, 0.0), (0.0, -16.0));
        assert_eq!(stack_open_offset(DockPosition::Left, 0.0), (-16.0, 0.0));
        assert_eq!(stack_open_offset(DockPosition::Right, 0.0), (16.0, 0.0));
        for pos in [
            DockPosition::Bottom,
            DockPosition::Top,
            DockPosition::Left,
            DockPosition::Right,
        ] {
            assert_eq!(stack_open_offset(pos, 1.0), (0.0, 0.0));
            assert!(stack_open_transform(pos, 0.2, 364.0, 238.0).is_some());
            assert!(stack_open_transform(pos, 1.0, 364.0, 238.0).is_none());
        }

        // Row stagger delays lower rows by 45ms per row and eases smoothly to 1.0
        let t_mid = 0.09;
        let r0 = tile_reveal_progress(0, t_mid);
        let r1 = tile_reveal_progress(1, t_mid);
        let r2 = tile_reveal_progress(2, t_mid);
        assert!(r0 > r1 && r1 > r2 && r2 == 0.0);
        assert!((tile_reveal_progress(3, 1.0) - 1.0).abs() < 1e-5);

        // Open spring + staggered card reveal tick to full settle (0% idle GPU)
        let mut popup = StackPopup::new();
        popup.scan_state = ScanState::Ready;
        popup.entries = (0..10).map(|i| dummy_entry(&format!("f{i}.txt"), i as u64)).collect();
        popup.open_anim = Spring::liquid_morph(0.05);
        popup.open_anim.target = 1.0;
        popup.cards_reveal_elapsed = 0.0;

        let mut active = true;
        for _ in 0..120 {
            active = popup.tick(1.0 / 60.0);
            if !active {
                break;
            }
        }
        assert!(!active, "stack popup open animation should settle cleanly");
        assert!(popup.open_anim.is_settled());
        assert!((tile_reveal_progress(2, popup.cards_reveal_elapsed) - 1.0).abs() < 1e-5);
    }
}
