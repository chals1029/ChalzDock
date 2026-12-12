use crate::config::{
    AppConfig, DockPosition, DockStackConfig, SpotlightHotkey, StackColor, StackIcon, ThemePreset,
    MAX_DOCK_STACKS,
};
use crate::dock::{draw_glossy_stack_squircle, draw_stack_glyph_preview};
use crate::gfx::dcomp::{
    apply_dwm_acrylic, point_in_rect, rect_f, CompositionSurface, FontWeight, GfxContext,
    GlassButtonStyle, LiquidDropletParams, SurfaceRole, TextAlign, ThemeTokens,
};
use crate::gfx::spring::Spring;
use crate::shell::scanner::{ScanCategory, ScannedApp, MAX_SCAN_RESULTS};
use crate::sys::updater::UpdateStatus;
use std::collections::{HashMap, HashSet};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;

pub const SETTINGS_W: u32 = 660;
pub const SETTINGS_H: u32 = 476;

const HEADER_H: f32 = 52.0;

// Left navigation sidebar geometry (x: 0..188)
const SIDEBAR_W: f32 = 188.0;
const NAV_X: f32 = 12.0;
const NAV_W: f32 = 164.0;
const NAV_START_Y: f32 = 66.0;
const NAV_ITEM_H: f32 = 40.0;
const NAV_ITEM_GAP: f32 = 6.0;
const SIDEBAR_FOOTER_Y: f32 = 426.0;
const SIDEBAR_FOOTER_H: f32 = 32.0;
const SIDEBAR_FOOTER_GAP: f32 = 6.0;

// Right content pane geometry (x: 212..638)
const CONTENT_X: f32 = 212.0;
const CONTENT_W: f32 = 426.0;
const PREVIEW_Y: f32 = 60.0;
const PREVIEW_H: f32 = 76.0;
const DOCK_PREVIEW_H: f32 = 52.0;
const DOCK_GROUP_GAP: f32 = 8.0;
const DOCK_LABEL_TO_CARD_GAP: f32 = 4.0;
const DOCK_ROW_H: f32 = 30.0;
const DOCK_STACKS_H: f32 = 32.0;
const GENERAL_BRAND_H: f32 = 46.0;
const GENERAL_GROUP_GAP: f32 = 7.0;
const GENERAL_LABEL_TO_CARD_GAP: f32 = 4.0;
const GENERAL_ROW_H: f32 = 28.0;
const GENERAL_LEGEND_H: f32 = 96.0;
const GENERAL_MAINT_H: f32 = 34.0;
const SECTION_LABEL_H: f32 = 14.0;
const LABEL_TO_CARD_GAP: f32 = 6.0;
const GROUP_GAP: f32 = 14.0;
const ROW_H: f32 = 40.0;

const CLOSE_BTN_X: f32 = 618.0;
const CLOSE_BTN_Y: f32 = 14.0;
const CLOSE_BTN_SIZE: f32 = 26.0;

// Surfaces & hairlines (clear smoked glass matching System Monitor & Dock)
const PANE_DIVIDER: (f32, f32, f32, f32) = (1.0, 1.0, 1.0, 0.10);
const OUTER_SPECULAR: (f32, f32, f32, f32) = (1.0, 1.0, 1.0, 0.14);

const CARD_RADIUS: f32 = 12.0;
const CARD_FILL: (f32, f32, f32, f32) = (0.045, 0.048, 0.058, 0.40);
const CARD_BORDER: (f32, f32, f32, f32) = (1.0, 1.0, 1.0, 0.12);
const ROW_DIVIDER: (f32, f32, f32, f32) = (1.0, 1.0, 1.0, 0.055);
const STAGE_FILL: (f32, f32, f32, f32) = (0.03, 0.035, 0.045, 0.52);

// Monochrome obsidian + brushed platinum palette
const TEXT_HERO: (f32, f32, f32, f32) = (0.969, 0.973, 0.980, 1.0); // #F7F8FA
const TEXT_BRAND: (f32, f32, f32, f32) = (0.957, 0.957, 0.965, 1.0); // #F4F4F6
const TEXT_PRIMARY: (f32, f32, f32, f32) = (0.925, 0.933, 0.949, 1.0); // #ECEEF2
const TEXT_HOVER: (f32, f32, f32, f32) = (0.863, 0.875, 0.902, 1.0); // #DCDFE6
const TEXT_VALUE: (f32, f32, f32, f32) = (0.894, 0.894, 0.906, 1.0); // #E4E4E7
const TEXT_MUTED: (f32, f32, f32, f32) = (0.84, 0.87, 0.93, 0.92);
const TEXT_SECTION: (f32, f32, f32, f32) = (0.72, 0.76, 0.84, 0.92);
const ICON_GLYPH: (f32, f32, f32, f32) = (0.659, 0.675, 0.722, 1.0); // #A8ACB8

const PLATINUM_FILL: (f32, f32, f32, f32) = (0.90, 0.91, 0.94, 0.96);
const PLATINUM_HOVER: (f32, f32, f32, f32) = (0.96, 0.97, 0.99, 1.0);
const OBSIDIAN_INK: (f32, f32, f32, f32) = (0.08, 0.09, 0.11, 1.0);

// Slider horizontal layout inside card (CONTENT_X..CONTENT_X + CONTENT_W)
const SLIDER_TRACK_X: f32 = CONTENT_X + 162.0; // 374.0
const SLIDER_TRACK_W: f32 = 186.0; // 374.0..560.0
const SLIDER_TRACK_H: f32 = 5.0;
const PLATINUM_TRACK_FILL: (f32, f32, f32, f32) = (0.894, 0.894, 0.906, 0.96); // #E4E4E7
const VALUE_PILL_W: f32 = 50.0;
const VALUE_PILL_H: f32 = 22.0;

// Auto-Scan tab layout geometry (fits strictly within y: 56..456 <= 464.0)
const SCAN_CAT_LABEL_Y: f32 = 56.0;
const SCAN_CHIP_Y: f32 = 74.0;
const SCAN_CHIP_H: f32 = 30.0;
const SCAN_CHIP_GAP: f32 = 6.0;
const SCAN_ACTION_Y: f32 = 148.0;
const SCAN_ACTION_H: f32 = 32.0;
const SCAN_BTN_W: f32 = 126.0;
const SCAN_QUICK_PIN_W: f32 = 138.0;
const SCAN_UNDO_SIZE: f32 = 32.0;
const SCAN_MATCH_LABEL_Y: f32 = 190.0;
const SCAN_CARD_Y: f32 = 208.0;
const SCAN_CARD_H: f32 = 180.0;
const SCAN_GRID_ROWS: usize = 5;
const SCAN_GRID_COLS: usize = 2;
const SCAN_CELL_H: f32 = 36.0;
const SCAN_APPLY_Y: f32 = 398.0;
const SCAN_APPLY_H: f32 = 34.0;
const SCAN_MERGE_W: f32 = 142.0;
const SCAN_REPLACE_W: f32 = 124.0;
const SCAN_STATUS_Y: f32 = 438.0;
const SCAN_STATUS_H: f32 = 18.0;
const TEXT_CHIP_IDLE: (f32, f32, f32, f32) = (0.706, 0.722, 0.769, 1.0); // #B4B8C4
const TEXT_STATUS_NOTE: (f32, f32, f32, f32) = (0.588, 0.604, 0.659, 1.0); // #969AA8
const TEXT_CAT_TAG: (f32, f32, f32, f32) = (0.518, 0.533, 0.588, 1.0); // #848896

pub struct ScanUiState<'a> {
    pub version: u64,
    pub scanning: bool,
    pub results: &'a [ScannedApp],
    pub checked_ids: &'a HashSet<String>,
    pub can_undo: bool,
    pub status_note: Option<&'a str>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SettingsAction {
    Close,
    SetDockPosition(DockPosition),
    SetDockHeight(f32),
    SetDockRadius(f32),
    SetDockBottomGap(f32),
    SetDockOpacity(f32),
    ToggleMagnification,
    SetMagnificationScale(f32),
    ToggleSmartAutoHide,
    ToggleLiquidLens,
    SetLaunchAnimation(bool),
    SetWindowPreview(bool),
    AddDockStack,
    RemoveDockStack(String),
    OpenStackCustomizer(String),
    ToggleAcrylic,
    SetTheme(ThemePreset),
    ToggleGlassLiveRefraction,
    SetGlassRefraction(f32),
    SetGlassDispersion(f32),
    SetGlassFrost(f32),
    SetGlassTint(f32),
    ResetThemeGlass,
    ToggleIslandEnabled,
    ToggleIslandHideFullscreen,
    ToggleIslandNotifications,
    ToggleSuppressNativeToasts,
    SetIslandScale(f32),
    SetIslandOpacity(f32),
    ToggleStartWithWindows,
    ToggleAiBlur,
    ToggleInterceptWinKey,
    ToggleInterceptWinR,
    SetInterceptWinA(bool),
    SetGlobalShortcuts(bool),
    SetSpotlightHotkey(SpotlightHotkey),
    ToggleAutoCheckUpdates,
    CheckForUpdates,
    OpenUpdateRelease(String),
    TriggerAutoScan {
        categories: Vec<ScanCategory>,
        quick_pin: bool,
    },
    ToggleScanApp(String),
    ApplyScannedApps {
        ids: Vec<String>,
        replace: bool,
    },
    UndoAutoScan,
    ResetDefaults,
    ExitChalzDock,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SettingsTab {
    Dock,
    Island,
    Themes,
    Surface,
    Scan,
    General,
}

impl SettingsTab {
    const ALL: [Self; 6] = [
        Self::Dock,
        Self::Island,
        Self::Themes,
        Self::Surface,
        Self::Scan,
        Self::General,
    ];

    fn nav_label(self) -> &'static str {
        match self {
            Self::Dock => "Dock",
            Self::Island => "Island",
            Self::Themes => "Themes",
            Self::Surface => "Surface",
            Self::Scan => "Scan",
            Self::General => "General",
        }
    }

    fn header_title(self) -> &'static str {
        match self {
            Self::Dock => "Dock",
            Self::Island => "Dynamic Island",
            Self::Themes => "Themes",
            Self::Surface => "Surface",
            Self::Scan => "Auto-Scan",
            Self::General => "General",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum SliderKind {
    DockHeight,
    DockRadius,
    DockBottomGap,
    DockOpacity,
    MagnificationScale,
    IslandScale,
    IslandOpacity,
    GlassRefraction,
    GlassDispersion,
    GlassFrost,
    GlassTint,
}

impl SliderKind {
    fn range(self) -> (f32, f32) {
        match self {
            Self::DockHeight => (38.0, 64.0),
            Self::DockRadius => (6.0, 22.0),
            Self::DockBottomGap => (0.0, 24.0),
            Self::DockOpacity => (0.35, 0.95),
            Self::MagnificationScale => (1.10, 1.80),
            Self::IslandScale => (0.80, 1.25),
            Self::IslandOpacity => (0.45, 0.95),
            Self::GlassRefraction => (0.0, 2.0),
            Self::GlassDispersion => (0.0, 1.5),
            Self::GlassFrost => (0.0, 1.0),
            Self::GlassTint => (0.50, 1.35),
        }
    }

    fn value_to_frac(self, value: f32) -> f32 {
        let (min, max) = self.range();
        if (max - min).abs() <= f32::EPSILON {
            return 0.0;
        }
        ((value - min) / (max - min)).clamp(0.0, 1.0)
    }

    fn frac_to_value(self, frac: f32) -> f32 {
        let (min, max) = self.range();
        let raw = min + frac.clamp(0.0, 1.0) * (max - min);
        match self {
            Self::DockHeight | Self::DockRadius | Self::DockBottomGap => raw.round(),
            Self::DockOpacity
            | Self::IslandOpacity
            | Self::MagnificationScale
            | Self::IslandScale
            | Self::GlassRefraction
            | Self::GlassDispersion
            | Self::GlassFrost
            | Self::GlassTint => (raw * 100.0).round() / 100.0,
        }
    }

    fn action(self, value: f32) -> SettingsAction {
        match self {
            Self::DockHeight => SettingsAction::SetDockHeight(value),
            Self::DockRadius => SettingsAction::SetDockRadius(value),
            Self::DockBottomGap => SettingsAction::SetDockBottomGap(value),
            Self::DockOpacity => SettingsAction::SetDockOpacity(value),
            Self::MagnificationScale => SettingsAction::SetMagnificationScale(value),
            Self::IslandScale => SettingsAction::SetIslandScale(value),
            Self::IslandOpacity => SettingsAction::SetIslandOpacity(value),
            Self::GlassRefraction => SettingsAction::SetGlassRefraction(value),
            Self::GlassDispersion => SettingsAction::SetGlassDispersion(value),
            Self::GlassFrost => SettingsAction::SetGlassFrost(value),
            Self::GlassTint => SettingsAction::SetGlassTint(value),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct SliderHit {
    kind: SliderKind,
    track: D2D_RECT_F,
    hit: D2D_RECT_F,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum SegmentedKind {
    DockPosition,
    IslandPreset,
    SpotlightHotkey,
    ThemePreset,
}

#[derive(Debug, Clone)]
enum HitTarget {
    Tab(SettingsTab),
    Action(SettingsAction),
    Toggle {
        key: &'static str,
        action: SettingsAction,
    },
    Segmented {
        kind: SegmentedKind,
        index: usize,
        action: SettingsAction,
    },
    ToggleScanCategory(ScanCategory),
}

#[derive(Debug, Clone, Copy)]
enum RowIcon {
    Position,
    Height,
    Radius,
    Gap,
    Opacity,
    Magnify,
    Zoom,
    AutoHide,
    LiquidLens,
    LaunchAnim,
    WindowPreview,
    Folder,
    Acrylic,
    LiveRefract,
    Refraction,
    Chromatic,
    Frost,
    ShowIsland,
    HideFullscreen,
    Notifications,
    SuppressToasts,
    IslandSize,
    Presets,
    Startup,
    AiBlur,
    WinKey,
    Run,
    ControlCenter,
    Shortcut,
    Update,
    Radar,
    QuickPin,
    Undo,
    Reset,
    Quit,
}

pub fn is_header_drag_point(lx: f32, ly: f32) -> bool {
    (0.0..HEADER_H).contains(&ly) && !point_in_rect(lx, ly, close_button_rect())
}

const THEMES_SECTION_Y: f32 = 56.0;
const THEMES_CARD_Y: f32 = 74.0;
const THEMES_CARD_W: f32 = 207.0;
const THEMES_CARD_H: f32 = 148.0;
const THEMES_CARD_GAP: f32 = 12.0;
const THEMES_TUNING_LABEL_Y: f32 = 234.0;
const THEMES_TUNING_CARD_Y: f32 = 254.0;
const THEMES_TUNING_ROW_H: f32 = 40.0;
const THEMES_TUNING_ROWS: usize = 5;

#[derive(Debug, Clone, Copy)]
struct SliderAnimState {
    pos: Spring,
    lens_open: Spring,
}

#[derive(Debug, Clone, Copy)]
struct ToggleAnimState {
    pos: Spring,
    morph: Spring,
}

#[derive(Debug, Clone, Copy)]
struct SegmentedAnimState {
    index: Spring,
    travel: Spring,
    visible: Spring,
}

impl SegmentedAnimState {
    fn new(initial_idx: f32, initially_visible: bool) -> Self {
        Self {
            index: Spring::liquid_droplet(initial_idx),
            travel: Spring::liquid_morph(0.0),
            visible: Spring::liquid_morph(if initially_visible { 1.0 } else { 0.0 }),
        }
    }

    fn step(&mut self, dt: f32, is_pressed: bool) -> bool {
        let mut moving = self.index.step(dt);
        let in_flight =
            (self.index.value - self.index.target).abs() > 0.05 || self.index.velocity.abs() > 0.40;
        self.travel.target = if in_flight || is_pressed { 1.0 } else { 0.0 };
        if self.travel.step(dt) {
            moving = true;
        }
        if self.visible.step(dt) {
            moving = true;
        }
        moving
    }

    fn is_settled(&self) -> bool {
        self.index.is_settled() && self.travel.is_settled() && self.visible.is_settled()
    }
}

pub struct SettingsWindowView {
    pub surface: CompositionSurface,
    pub w: f32,
    pub h: f32,
    tab: SettingsTab,
    icon_dock: Option<ID2D1Bitmap1>,
    icon_island: Option<ID2D1Bitmap1>,
    icon_themes: Option<ID2D1Bitmap1>,
    icon_surface: Option<ID2D1Bitmap1>,
    icon_scan: Option<ID2D1Bitmap1>,
    icon_general: Option<ID2D1Bitmap1>,
    selected_categories: Vec<ScanCategory>,
    scan_icon_bitmaps: HashMap<String, ID2D1Bitmap1>,
    cached_scan_version: u64,
    mouse_pos: Option<(f32, f32)>,
    dragging_slider: Option<SliderKind>,
    pressed_toggle: Option<&'static str>,
    pressed_segmented: Option<SegmentedKind>,
    slider_anims: HashMap<SliderKind, SliderAnimState>,
    toggle_anims: HashMap<&'static str, ToggleAnimState>,
    segmented_anims: HashMap<SegmentedKind, SegmentedAnimState>,
    hits: Vec<(D2D_RECT_F, HitTarget)>,
    sliders: Vec<SliderHit>,
    fmt_brand: IDWriteTextFormat,
    fmt_header: IDWriteTextFormat,
    fmt_tab: IDWriteTextFormat,
    fmt_tab_active: IDWriteTextFormat,
    fmt_section: IDWriteTextFormat,
    fmt_label: IDWriteTextFormat,
    fmt_meta: IDWriteTextFormat,
    fmt_value: IDWriteTextFormat,
    fmt_chip: IDWriteTextFormat,
    fmt_btn: IDWriteTextFormat,
    fmt_btn_left: IDWriteTextFormat,
    fmt_center_muted: IDWriteTextFormat,
    fmt_monogram: IDWriteTextFormat,
    fmt_cat_tag: IDWriteTextFormat,
    fmt_stage_tag: IDWriteTextFormat,
}

impl SettingsWindowView {
    pub fn new(
        gfx: &GfxContext,
        hwnd: HWND,
        dpi_scale: f32,
        acrylic: bool,
    ) -> windows::core::Result<Self> {
        let pw = (SETTINGS_W as f32 * dpi_scale).round() as u32;
        let ph = (SETTINGS_H as f32 * dpi_scale).round() as u32;
        let surface = CompositionSurface::new(gfx, hwnd, pw, ph, dpi_scale)?;

        if acrylic {
            apply_dwm_acrylic(hwnd, true);
        }

        let icon_dock = gfx
            .load_bitmap_from_bytes(
                &surface.dc,
                include_bytes!("../../assets/chalzdock-icon-dock.png"),
            )
            .ok();
        let icon_island = gfx
            .load_bitmap_from_bytes(
                &surface.dc,
                include_bytes!("../../assets/chalzdock-icon-island.png"),
            )
            .ok();
        let icon_themes = gfx
            .load_bitmap_from_bytes(
                &surface.dc,
                include_bytes!("../../assets/chalzdock-icon-themes.png"),
            )
            .ok();
        let icon_surface = gfx
            .load_bitmap_from_bytes(
                &surface.dc,
                include_bytes!("../../assets/chalzdock-icon-appearance.png"),
            )
            .ok();
        let icon_scan = gfx
            .load_bitmap_from_bytes(
                &surface.dc,
                include_bytes!("../../assets/chalzdock-icon-scan.png"),
            )
            .ok();
        let icon_general = gfx
            .load_bitmap_from_bytes(
                &surface.dc,
                include_bytes!("../../assets/chalzdock-settings-icon.png"),
            )
            .ok();

        Ok(Self {
            surface,
            w: SETTINGS_W as f32,
            h: SETTINGS_H as f32,
            tab: SettingsTab::Dock,
            icon_dock,
            icon_island,
            icon_themes,
            icon_surface,
            icon_scan,
            icon_general,
            selected_categories: vec![ScanCategory::Ai, ScanCategory::Dev],
            scan_icon_bitmaps: HashMap::new(),
            cached_scan_version: u64::MAX,
            mouse_pos: None,
            dragging_slider: None,
            pressed_toggle: None,
            pressed_segmented: None,
            slider_anims: HashMap::new(),
            toggle_anims: HashMap::new(),
            segmented_anims: HashMap::new(),
            hits: Vec::new(),
            sliders: Vec::new(),
            fmt_brand: gfx.create_text_format(14.5, FontWeight::SemiBold, TextAlign::Left, false)?,
            fmt_header: gfx.create_text_format(16.5, FontWeight::SemiBold, TextAlign::Left, false)?,
            fmt_tab: gfx.create_text_format(13.0, FontWeight::Normal, TextAlign::Left, false)?,
            fmt_tab_active: gfx.create_text_format(
                13.0,
                FontWeight::SemiBold,
                TextAlign::Left,
                false,
            )?,
            fmt_section: gfx.create_text_format(
                10.5,
                FontWeight::SemiBold,
                TextAlign::Left,
                false,
            )?,
            fmt_label: gfx.create_text_format(13.0, FontWeight::Normal, TextAlign::Left, false)?,
            fmt_meta: gfx.create_text_format(12.0, FontWeight::Normal, TextAlign::Left, false)?,
            fmt_value: gfx.create_text_format(
                11.5,
                FontWeight::SemiBold,
                TextAlign::Center,
                false,
            )?,
            fmt_chip: gfx.create_text_format(
                11.5,
                FontWeight::SemiBold,
                TextAlign::Center,
                false,
            )?,
            fmt_btn: gfx.create_text_format(12.0, FontWeight::SemiBold, TextAlign::Center, false)?,
            fmt_btn_left: gfx.create_text_format(
                12.0,
                FontWeight::SemiBold,
                TextAlign::Left,
                false,
            )?,
            fmt_center_muted: gfx.create_text_format(
                12.5,
                FontWeight::Normal,
                TextAlign::Center,
                false,
            )?,
            fmt_monogram: gfx.create_text_format(
                10.0,
                FontWeight::SemiBold,
                TextAlign::Center,
                false,
            )?,
            fmt_cat_tag: gfx.create_text_format(
                9.5,
                FontWeight::SemiBold,
                TextAlign::Right,
                false,
            )?,
            fmt_stage_tag: gfx.create_text_format(
                10.5,
                FontWeight::SemiBold,
                TextAlign::Center,
                false,
            )?,
        })
    }

    pub fn resize_scale(&mut self, scale: f32) -> windows::core::Result<()> {
        let pw = (SETTINGS_W as f32 * scale).round().max(1.0) as u32;
        let ph = (SETTINGS_H as f32 * scale).round().max(1.0) as u32;
        self.surface.resize(pw, ph, scale)
    }

    pub fn is_header_drag(&self, lx: f32, ly: f32) -> bool {
        is_header_drag_point(lx, ly)
    }

    pub fn step_animations(&mut self, dt: f32) -> bool {
        let mut animating = false;
        let dragging = self.dragging_slider;
        for (kind, anim) in &mut self.slider_anims {
            anim.lens_open.target = if dragging == Some(*kind) { 1.0 } else { 0.0 };
            if anim.pos.step(dt) {
                animating = true;
            }
            if anim.lens_open.step(dt) {
                animating = true;
            }
        }
        let pressed_toggle = self.pressed_toggle;
        for (key, anim) in &mut self.toggle_anims {
            if anim.pos.step(dt) {
                animating = true;
            }
            let in_flight =
                (anim.pos.value - anim.pos.target).abs() > 0.045 || anim.pos.velocity.abs() > 0.35;
            let is_pressed = pressed_toggle == Some(*key);
            anim.morph.target = if in_flight || is_pressed { 1.0 } else { 0.0 };
            if anim.morph.step(dt) {
                animating = true;
            }
        }
        let pressed_seg = self.pressed_segmented;
        for (kind, anim) in &mut self.segmented_anims {
            if anim.step(dt, pressed_seg == Some(*kind)) {
                animating = true;
            }
        }
        animating
    }

    pub fn has_active_animations(&self) -> bool {
        self.slider_anims
            .values()
            .any(|a| !a.pos.is_settled() || !a.lens_open.is_settled())
            || self
                .toggle_anims
                .values()
                .any(|a| !a.pos.is_settled() || !a.morph.is_settled())
            || self.segmented_anims.values().any(|a| !a.is_settled())
    }

    #[allow(dead_code)]
    pub fn is_animating(&self) -> bool {
        self.has_active_animations()
    }

    pub fn on_mouse_move(&mut self, lx: f32, ly: f32) -> Option<SettingsAction> {
        self.mouse_pos = Some((lx, ly));
        if let Some(kind) = self.dragging_slider {
            if let Some(sl) = self.sliders.iter().find(|s| s.kind == kind) {
                let frac = slider_x_to_frac(lx, sl.track);
                let anim = self.slider_anims.entry(kind).or_insert_with(|| SliderAnimState {
                    pos: Spring::liquid_thumb(frac),
                    lens_open: Spring::liquid_morph(0.0),
                });
                anim.pos.target = frac;
                anim.lens_open.target = 1.0;
                return Some(kind.action(kind.frac_to_value(frac)));
            }
        }
        None
    }

    pub fn on_mouse_down(&mut self, lx: f32, ly: f32) -> Option<SettingsAction> {
        self.mouse_pos = Some((lx, ly));
        for sl in &self.sliders {
            if point_in_rect(lx, ly, sl.hit) {
                self.dragging_slider = Some(sl.kind);
                let frac = slider_x_to_frac(lx, sl.track);
                let anim = self
                    .slider_anims
                    .entry(sl.kind)
                    .or_insert_with(|| SliderAnimState {
                        pos: Spring::liquid_thumb(frac),
                        lens_open: Spring::liquid_morph(0.0),
                    });
                anim.pos.target = frac;
                anim.lens_open.target = 1.0;
                return Some(sl.kind.action(sl.kind.frac_to_value(frac)));
            }
        }
        let hit_target = self
            .hits
            .iter()
            .rev()
            .find(|(rect, _)| point_in_rect(lx, ly, *rect))
            .map(|(_, target)| target.clone());
        if let Some(target) = hit_target {
            match target {
                HitTarget::Tab(tab) => {
                    self.tab = tab;
                    return None;
                }
                HitTarget::Action(action) => return Some(action),
                HitTarget::Toggle { key, action } => {
                    self.pressed_toggle = Some(key);
                    if let Some(anim) = self.toggle_anims.get_mut(key) {
                        anim.morph.target = 1.0;
                    }
                    return Some(action);
                }
                HitTarget::Segmented {
                    kind,
                    index,
                    action,
                } => {
                    self.pressed_segmented = Some(kind);
                    let anim = self
                        .segmented_anims
                        .entry(kind)
                        .or_insert_with(|| SegmentedAnimState::new(index as f32, true));
                    anim.index.target = index as f32;
                    anim.travel.target = 1.0;
                    anim.visible.target = 1.0;
                    return Some(action);
                }
                HitTarget::ToggleScanCategory(cat) => {
                    if let Some(pos) = self.selected_categories.iter().position(|c| *c == cat) {
                        self.selected_categories.remove(pos);
                    } else {
                        self.selected_categories.push(cat);
                    }
                    return None;
                }
            }
        }
        None
    }

    pub fn on_mouse_up(&mut self) {
        self.dragging_slider = None;
        self.pressed_toggle = None;
        self.pressed_segmented = None;
        for anim in self.slider_anims.values_mut() {
            anim.lens_open.target = 0.0;
        }
        for anim in self.toggle_anims.values_mut() {
            let in_flight =
                (anim.pos.value - anim.pos.target).abs() > 0.045 || anim.pos.velocity.abs() > 0.35;
            if !in_flight {
                anim.morph.target = 0.0;
            }
        }
        for anim in self.segmented_anims.values_mut() {
            let in_flight = (anim.index.value - anim.index.target).abs() > 0.05
                || anim.index.velocity.abs() > 0.40;
            if !in_flight {
                anim.travel.target = 0.0;
            }
        }
    }

    pub fn on_right_mouse_up(&mut self, _lx: f32, _ly: f32) -> Option<SettingsAction> {
        None
    }

    pub fn on_mouse_leave(&mut self) {
        self.mouse_pos = None;
        self.on_mouse_up();
    }

    pub fn render(
        &mut self,
        gfx: &GfxContext,
        cfg: &AppConfig,
        startup_enabled: bool,
        ai_blur_enabled: bool,
        update_status: &UpdateStatus,
        scan: &ScanUiState<'_>,
    ) {
        if scan.version != self.cached_scan_version {
            self.scan_icon_bitmaps.clear();
            for app in scan.results.iter().take(MAX_SCAN_RESULTS) {
                if let Some(icon) = &app.icon {
                    let expected = (icon.width as usize)
                        .saturating_mul(icon.height as usize)
                        .saturating_mul(4);
                    if icon.width > 0 && icon.height > 0 && icon.bgra.len() >= expected {
                        if let Ok(bmp) = gfx.load_bitmap_from_bgra(
                            &self.surface.dc,
                            icon.width,
                            icon.height,
                            &icon.bgra,
                        ) {
                            self.scan_icon_bitmaps.insert(app.id.clone(), bmp);
                        }
                    }
                }
            }
            self.cached_scan_version = scan.version;
        }

        self.hits.clear();
        self.sliders.clear();
        self.surface.begin_draw();

        self.draw_glass_shell(cfg);
        self.draw_sidebar(cfg);
        self.draw_content_header(cfg);

        match self.tab {
            SettingsTab::Dock => self.draw_dock_tab(cfg),
            SettingsTab::Island => self.draw_island_tab(cfg),
            SettingsTab::Themes => self.draw_themes_tab(cfg),
            SettingsTab::Surface => self.draw_surface_tab(cfg),
            SettingsTab::Scan => self.draw_scan_tab(cfg, scan),
            SettingsTab::General => self.draw_general_tab(
                cfg,
                startup_enabled,
                ai_blur_enabled,
                cfg.intercept_win_key,
                cfg.intercept_win_r,
                cfg.intercept_win_a,
                cfg.global_shortcuts_enabled,
                cfg.spotlight_hotkey,
                cfg.auto_check_updates,
                update_status,
            ),
        }

        self.surface.end_draw();
    }

    fn tab_icon(&self, tab: SettingsTab) -> Option<&ID2D1Bitmap1> {
        match tab {
            SettingsTab::Dock => self.icon_dock.as_ref(),
            SettingsTab::Island => self.icon_island.as_ref(),
            SettingsTab::Themes => self.icon_themes.as_ref(),
            SettingsTab::Surface => self.icon_surface.as_ref(),
            SettingsTab::Scan => self.icon_scan.as_ref(),
            SettingsTab::General => self.icon_general.as_ref(),
        }
    }

    fn draw_glass_shell(&self, cfg: &AppConfig) {
        let radius = if cfg.acrylic_backdrop { 10.0 } else { 16.0 };
        let full = rect_f(0.0, 0.0, self.w, self.h);

        if cfg.is_liquid_glass() {
            // Render optical HLSL Liquid Glass BEFORE pushing any D2D clip so direct D3D11 handoff runs
            self.surface.draw_themed_glass(
                cfg,
                SurfaceRole::DenseOverlay,
                full,
                radius,
                0.85,
                false,
            );

            let clipped = self.surface.push_rounded_clip(full, radius);
            let sidebar_r = rect_f(0.0, 0.0, SIDEBAR_W, self.h);
            // Layered sidebar differentiation + crisp full-height 1px hairline divider (DESIGN.md)
            self.surface
                .fill_rounded_rect(sidebar_r, 0.0, (0.03, 0.045, 0.085, 0.24));
            self.surface
                .draw_line(SIDEBAR_W, 0.0, SIDEBAR_W, self.h, 1.0, (1.0, 1.0, 1.0, 0.16));
            if clipped {
                self.surface.pop_rounded_clip();
            }
        } else {
            let clipped = self.surface.push_rounded_clip(full, radius);
            let alpha = if cfg.acrylic_backdrop {
                0.22
            } else {
                cfg.dock_opacity.clamp(0.42, 0.90)
            };

            // Two distinct neutral smoked glass layers separated by a crisp full-height 1px hairline.
            let sidebar_glass = (0.038, 0.042, 0.050, (alpha * 1.15).clamp(0.46, 0.92));
            let canvas_glass = (0.055, 0.058, 0.064, alpha);
            self.surface
                .fill_rounded_rect(rect_f(0.0, 0.0, SIDEBAR_W, self.h), 0.0, sidebar_glass);
            self.surface.fill_rounded_rect(
                rect_f(SIDEBAR_W, 0.0, self.w - SIDEBAR_W, self.h),
                0.0,
                canvas_glass,
            );

            // Whisper-soft top bevel specular highlight across the glass rim
            self.surface
                .draw_line(0.0, 0.5, self.w, 0.5, 1.0, (1.0, 1.0, 1.0, 0.055));

            // Full-height structural 1px divider between sidebar and content canvas
            self.surface
                .draw_line(SIDEBAR_W, 0.0, SIDEBAR_W, self.h, 1.0, PANE_DIVIDER);

            if clipped {
                self.surface.pop_rounded_clip();
            }

            // Crisp 1px specular silver-white glass rim around the rounded window
            self.surface.stroke_rounded_rect(
                rect_f(0.5, 0.5, self.w - 1.0, self.h - 1.0),
                radius - 0.5,
                1.0,
                OUTER_SPECULAR,
            );
        }
    }

    fn draw_sidebar(&mut self, cfg: &AppConfig) {
        let tokens = ThemeTokens::from_config(cfg);
        // Brand header (y: 14..52, draggable)
        if let Some(bmp) = &self.icon_general {
            self.surface
                .draw_bitmap(bmp, rect_f(16.0, 15.0, 24.0, 24.0), 1.0);
        }
        self.surface.draw_text_themed(
            cfg,
            "ChalzDock",
            &self.fmt_brand,
            rect_f(48.0, 14.0, 128.0, 26.0),
            if tokens.is_liquid {
                tokens.text_primary
            } else {
                TEXT_BRAND
            },
        );

        // 6 navigation tabs (no one-sided accent bars; raised pill when active)
        for (idx, tab) in SettingsTab::ALL.into_iter().enumerate() {
            let y = NAV_START_Y + idx as f32 * (NAV_ITEM_H + NAV_ITEM_GAP);
            let r = rect_f(NAV_X, y, NAV_W, NAV_ITEM_H);
            let active = self.tab == tab;
            let hovered = self.is_hovered(r);

            if active {
                if tokens.is_liquid {
                    self.surface.draw_themed_card(cfg, r, 10.0, true);
                } else {
                    self.surface
                        .fill_rounded_rect(r, 10.0, (0.20, 0.21, 0.25, 0.86));
                    self.surface.stroke_rounded_rect(
                        rect_f(r.left + 0.5, r.top + 0.5, NAV_W - 1.0, NAV_ITEM_H - 1.0),
                        9.5,
                        1.0,
                        (1.0, 1.0, 1.0, 0.13),
                    );
                }
            } else if hovered {
                self.surface
                    .fill_rounded_rect(r, 10.0, tokens.hover_fill);
            }

            let icon_opacity = if active {
                1.0
            } else if hovered {
                0.95
            } else {
                0.85
            };
            if let Some(bmp) = self.tab_icon(tab) {
                self.surface
                    .draw_bitmap(bmp, rect_f(20.0, y + 7.0, 26.0, 26.0), icon_opacity);
            }

            let (fg, fmt) = if active {
                (
                    if tokens.is_liquid {
                        tokens.text_primary
                    } else {
                        TEXT_HERO
                    },
                    &self.fmt_tab_active,
                )
            } else if hovered {
                (
                    if tokens.is_liquid {
                        tokens.text_primary
                    } else {
                        TEXT_HOVER
                    },
                    &self.fmt_tab,
                )
            } else {
                (
                    if tokens.is_liquid {
                        tokens.text_secondary
                    } else {
                        TEXT_MUTED
                    },
                    &self.fmt_tab,
                )
            };
            self.surface.draw_text_themed(
                cfg,
                tab.nav_label(),
                fmt,
                rect_f(54.0, y, 114.0, NAV_ITEM_H),
                fg,
            );

            self.hits.push((r, HitTarget::Tab(tab)));
        }

        // Quiet bottom sidebar footer divider + compact icon-only Reset / Quit pills
        self.surface.draw_line(
            16.0,
            SIDEBAR_FOOTER_Y - 12.0,
            SIDEBAR_W - 16.0,
            SIDEBAR_FOOTER_Y - 12.0,
            1.0,
            tokens.divider,
        );

        let btn_w = (NAV_W - SIDEBAR_FOOTER_GAP) * 0.5;
        let reset_r = rect_f(NAV_X, SIDEBAR_FOOTER_Y, btn_w, SIDEBAR_FOOTER_H);
        let quit_r = rect_f(
            NAV_X + btn_w + SIDEBAR_FOOTER_GAP,
            SIDEBAR_FOOTER_Y,
            btn_w,
            SIDEBAR_FOOTER_H,
        );
        self.draw_sidebar_footer_btn(cfg, reset_r, RowIcon::Reset, false, SettingsAction::ResetDefaults);
        self.draw_sidebar_footer_btn(cfg, quit_r, RowIcon::Quit, true, SettingsAction::ExitChalzDock);
    }

    fn draw_sidebar_footer_btn(
        &mut self,
        cfg: &AppConfig,
        rect: D2D_RECT_F,
        icon: RowIcon,
        danger: bool,
        action: SettingsAction,
    ) {
        let hovered = self.is_hovered(rect);
        let tokens = ThemeTokens::from_config(cfg);
        if tokens.is_liquid && !danger {
            self.surface.draw_themed_card(cfg, rect, 9.0, hovered);
            let ix = (rect.left + rect.right) * 0.5 - 7.5;
            let iy = (rect.top + rect.bottom) * 0.5 - 7.5;
            self.draw_row_icon(
                icon,
                ix,
                iy,
                if hovered {
                    tokens.text_primary
                } else {
                    tokens.text_secondary
                },
            );
            self.hits.push((rect, HitTarget::Action(action)));
            return;
        }
        let (fill, border, fg) = if danger && hovered {
            (
                (0.86, 0.22, 0.28, 0.22),
                (0.95, 0.42, 0.48, 0.42),
                (0.99, 0.85, 0.87, 1.0),
            )
        } else if hovered {
            (
                (1.0, 1.0, 1.0, 0.10),
                (1.0, 1.0, 1.0, 0.16),
                TEXT_HERO,
            )
        } else {
            (
                (1.0, 1.0, 1.0, 0.045),
                (1.0, 1.0, 1.0, 0.08),
                if tokens.is_liquid {
                    tokens.text_secondary
                } else {
                    TEXT_MUTED
                },
            )
        };

        self.surface.fill_rounded_rect(rect, 9.0, fill);
        self.surface.stroke_rounded_rect(
            rect_f(
                rect.left + 0.5,
                rect.top + 0.5,
                rect.right - rect.left - 1.0,
                rect.bottom - rect.top - 1.0,
            ),
            8.5,
            1.0,
            border,
        );
        let ix = (rect.left + rect.right) * 0.5 - 7.5;
        let iy = (rect.top + rect.bottom) * 0.5 - 7.5;
        self.draw_row_icon(icon, ix, iy, fg);
        self.hits.push((rect, HitTarget::Action(action)));
    }

    fn draw_content_header(&mut self, cfg: &AppConfig) {
        let tokens = ThemeTokens::from_config(cfg);
        if let Some(bmp) = self.tab_icon(self.tab) {
            self.surface
                .draw_bitmap(bmp, rect_f(CONTENT_X, 13.0, 26.0, 26.0), 1.0);
        }
        self.surface.draw_text_themed(
            cfg,
            self.tab.header_title(),
            &self.fmt_header,
            rect_f(CONTENT_X + 35.0, 12.0, 320.0, 28.0),
            if tokens.is_liquid {
                tokens.text_primary
            } else {
                TEXT_HERO
            },
        );

        // Refined circular close button (26x26 at x: 618, y: 14)
        let close_r = close_button_rect();
        let close_hov = self.is_hovered(close_r);
        let cx = close_r.left + CLOSE_BTN_SIZE * 0.5;
        let cy = close_r.top + CLOSE_BTN_SIZE * 0.5;
        let radius = CLOSE_BTN_SIZE * 0.5;

        self.surface.fill_ellipse(
            cx,
            cy,
            radius,
            radius,
            if close_hov {
                (1.0, 1.0, 1.0, 0.13)
            } else {
                (1.0, 1.0, 1.0, 0.05)
            },
        );
        self.surface.stroke_ellipse(
            cx,
            cy,
            radius - 0.5,
            radius - 0.5,
            1.0,
            if close_hov {
                (1.0, 1.0, 1.0, 0.22)
            } else {
                (1.0, 1.0, 1.0, 0.09)
            },
        );

        let x_col = if close_hov { TEXT_HERO } else { TEXT_MUTED };
        self.surface
            .draw_line(cx - 4.0, cy - 4.0, cx + 4.0, cy + 4.0, 1.45, x_col);
        self.surface
            .draw_line(cx + 4.0, cy - 4.0, cx - 4.0, cy + 4.0, 1.45, x_col);

        self.hits
            .push((close_r, HitTarget::Action(SettingsAction::Close)));
    }

    // -------------------------------------------------------------------------
    // Live Miniature Preview Stages (y: 60..136)
    // -------------------------------------------------------------------------

    fn draw_preview_stage_shell(&self, glow_y: f32) -> (D2D_RECT_F, bool) {
        self.draw_preview_stage_shell_h(glow_y, PREVIEW_H)
    }

    fn draw_preview_stage_shell_h(&self, glow_y: f32, height: f32) -> (D2D_RECT_F, bool) {
        let stage = rect_f(CONTENT_X, PREVIEW_Y, CONTENT_W, height);
        let clipped = self.surface.push_rounded_clip(stage, CARD_RADIUS);

        self.surface.fill_rounded_rect(stage, 0.0, STAGE_FILL);

        // Subtle monochrome studio horizon glow
        let cx = stage.left + CONTENT_W * 0.5;
        self.surface
            .fill_ellipse(cx, glow_y, 150.0, 34.0, (0.62, 0.67, 0.78, 0.055));
        self.surface
            .fill_ellipse(cx, glow_y, 82.0, 18.0, (0.85, 0.88, 0.94, 0.04));

        (stage, clipped)
    }

    fn finish_preview_stage_shell(&self, stage: D2D_RECT_F, clipped: bool) {
        self.finish_preview_stage_shell_h(stage, clipped, PREVIEW_H);
    }

    fn finish_preview_stage_shell_h(&self, stage: D2D_RECT_F, clipped: bool, height: f32) {
        if clipped {
            self.surface.pop_rounded_clip();
        }
        self.surface.stroke_rounded_rect(
            rect_f(
                stage.left + 0.5,
                stage.top + 0.5,
                CONTENT_W - 1.0,
                height - 1.0,
            ),
            CARD_RADIUS - 0.5,
            1.0,
            CARD_BORDER,
        );
    }

    fn draw_stage_badge_at(&self, r: D2D_RECT_F, text: &str) {
        self.surface
            .fill_rounded_rect(r, 6.0, (1.0, 1.0, 1.0, 0.065));
        self.surface
            .stroke_rounded_rect(r, 6.0, 0.8, (1.0, 1.0, 1.0, 0.09));
        self.surface
            .draw_text(text, &self.fmt_stage_tag, r, TEXT_MUTED);
    }

    fn draw_stage_badge(&self, stage: D2D_RECT_F, text: &str, w: f32) {
        let r = rect_f(stage.right - w - 10.0, stage.top + 8.0, w, 18.0);
        self.draw_stage_badge_at(r, text);
    }

    fn draw_dock_preview(&self, cfg: &AppConfig) {
        let pos = cfg.dock_position;
        let glow_y = match pos {
            DockPosition::Top => PREVIEW_Y + 12.0,
            DockPosition::Bottom => PREVIEW_Y + DOCK_PREVIEW_H - 10.0,
            DockPosition::Left | DockPosition::Right => PREVIEW_Y + DOCK_PREVIEW_H * 0.5,
        };
        let (stage, clipped) = self.draw_preview_stage_shell_h(glow_y, DOCK_PREVIEW_H);

        let h_frac = SliderKind::DockHeight.value_to_frac(cfg.dock_height);
        let r_frac = SliderKind::DockRadius.value_to_frac(cfg.dock_corner_radius);
        let g_frac = SliderKind::DockBottomGap.value_to_frac(cfg.dock_bottom_gap);
        let mag_frac = SliderKind::MagnificationScale.value_to_frac(cfg.magnification_max_scale);
        let pill_alpha = (0.20 + cfg.dock_opacity * 0.72).clamp(0.24, 0.94);

        if pos.is_vertical() {
            let is_left = matches!(pos, DockPosition::Left);
            let edge_x = if is_left {
                stage.left + 2.5
            } else {
                stage.right - 2.5
            };
            self.surface.draw_line(
                edge_x,
                stage.top + 8.0,
                edge_x,
                stage.bottom - 8.0,
                1.0,
                (1.0, 1.0, 1.0, 0.08),
            );

            let mini_w = 14.0 + h_frac * 6.5; // 14..20.5px
            let mini_gap = 4.0 + g_frac * 12.0; // 4..16px
            let mini_r = (3.5 + r_frac * 6.0).min(mini_w * 0.5);
            let mini_h = (38.0 + h_frac * 5.0).min(DOCK_PREVIEW_H - 8.0);

            let dock_x = if is_left {
                stage.left + 3.0 + mini_gap
            } else {
                stage.right - 3.0 - mini_gap - mini_w
            };
            let dock_y = stage.top + (DOCK_PREVIEW_H - mini_h) * 0.5;
            let dock_r = rect_f(dock_x, dock_y, mini_w, mini_h);

            // Grounded soft shadow
            self.surface.fill_rounded_rect(
                rect_f(
                    dock_x + if is_left { 2.5 } else { -2.5 },
                    dock_y + 2.5,
                    mini_w,
                    mini_h - 4.0,
                ),
                mini_r,
                (0.0, 0.0, 0.0, 0.34),
            );
            self.surface
                .fill_rounded_rect(dock_r, mini_r, (0.11, 0.118, 0.140, pill_alpha));
            self.surface.stroke_rounded_rect(
                rect_f(dock_x + 0.5, dock_y + 0.5, mini_w - 1.0, mini_h - 1.0),
                (mini_r - 0.5).max(1.0),
                1.0,
                (1.0, 1.0, 1.0, 0.14 + cfg.dock_opacity * 0.12),
            );

            // 5 vertical monochrome app tiles with live inward magnification wave
            let base_tile = (mini_w - 6.0).clamp(6.0, 10.5);
            let spacing = (mini_h - 6.0) / 5.0;
            let start_cy = dock_y + 3.0 + spacing * 0.5;
            let dock_mid_x = dock_x + mini_w * 0.5;
            let tones: [(f32, f32, f32, f32); 5] = [
                (0.46, 0.48, 0.54, 0.92),
                (0.66, 0.68, 0.74, 0.95),
                (0.92, 0.93, 0.96, 0.98),
                (0.66, 0.68, 0.74, 0.95),
                (0.46, 0.48, 0.54, 0.92),
            ];
            for (i, tone) in tones.into_iter().enumerate() {
                let dist = (i as f32 - 2.0).abs();
                let scale = if cfg.magnification_enabled {
                    let boost = 0.14 + mag_frac * 0.28;
                    if dist < 0.5 {
                        1.0 + boost
                    } else if dist < 1.5 {
                        1.0 + boost * 0.48
                    } else {
                        1.0
                    }
                } else {
                    1.0
                };
                let sz = (base_tile * scale).min(14.5);
                let cy = start_cy + i as f32 * spacing;
                let lift = if cfg.magnification_enabled && dist < 1.5 {
                    (sz - base_tile) * 0.65
                } else {
                    0.0
                };
                let tile_x = if is_left {
                    dock_mid_x - sz * 0.5 + lift
                } else {
                    dock_mid_x - sz * 0.5 - lift
                };
                let tile_r = rect_f(tile_x, cy - sz * 0.5, sz, sz);
                let tr = (sz * 0.26).clamp(1.8, 4.5);
                if i == 2 && cfg.liquid_lens_enabled {
                    let lens_d = (sz + 5.0).min(mini_w + 5.0);
                    let lens_cx = if is_left {
                        dock_mid_x + lift * 0.25
                    } else {
                        dock_mid_x - lift * 0.25
                    };
                    let lens_r = rect_f(lens_cx - lens_d * 0.5, cy - lens_d * 0.5, lens_d, lens_d);
                    self.surface.draw_liquid_droplet(
                        cfg,
                        LiquidDropletParams {
                            rect: lens_r,
                            radius: lens_d * 0.5,
                            opacity: 0.92,
                            accent_rgb: (0.94, 0.96, 1.0),
                            accent_strength: 0.65,
                            sheer_center: 1.0,
                        },
                    );
                }
                self.surface.fill_rounded_rect(tile_r, tr, tone);
                if i == 2 {
                    let dot_x = if is_left {
                        dock_x + 1.8
                    } else {
                        dock_x + mini_w - 1.8
                    };
                    self.surface
                        .fill_ellipse(dot_x, cy, 1.25, 1.25, PLATINUM_FILL);
                }
            }

            if cfg.smart_auto_hide {
                let badge_r = if is_left {
                    rect_f(stage.right - 74.0, stage.top + 8.0, 64.0, 18.0)
                } else {
                    rect_f(stage.left + 10.0, stage.top + 8.0, 64.0, 18.0)
                };
                self.draw_stage_badge_at(badge_r, "Auto-Hide");
            }
        } else {
            let is_top = pos.is_top();
            let edge_y = if is_top {
                stage.top + 2.5
            } else {
                stage.bottom - 2.5
            };
            self.surface.draw_line(
                stage.left + 26.0,
                edge_y,
                stage.right - 26.0,
                edge_y,
                1.0,
                (1.0, 1.0, 1.0, 0.065),
            );

            let mini_h = 14.0 + h_frac * 7.5; // 14..21.5px
            let mini_gap = 2.5 + g_frac * 7.5; // 2.5..10px
            let mini_r = (3.0 + r_frac * 7.0).min(mini_h * 0.5);
            let mini_w = 168.0 + h_frac * 24.0;

            let dock_x = stage.left + (CONTENT_W - mini_w) * 0.5;
            let dock_y = if is_top {
                (stage.top + 3.0 + mini_gap).min(stage.bottom - mini_h - 10.0)
            } else {
                (stage.bottom - 3.0 - mini_gap - mini_h).max(stage.top + 10.0)
            };
            let dock_r = rect_f(dock_x, dock_y, mini_w, mini_h);

            self.surface.fill_rounded_rect(
                rect_f(dock_x + 4.0, dock_y + 3.0, mini_w - 8.0, mini_h),
                mini_r,
                (0.0, 0.0, 0.0, 0.36),
            );
            self.surface
                .fill_rounded_rect(dock_r, mini_r, (0.11, 0.118, 0.140, pill_alpha));
            self.surface.stroke_rounded_rect(
                rect_f(dock_x + 0.5, dock_y + 0.5, mini_w - 1.0, mini_h - 1.0),
                (mini_r - 0.5).max(1.0),
                1.0,
                (1.0, 1.0, 1.0, 0.14 + cfg.dock_opacity * 0.12),
            );

            let icon_count = 7usize;
            let base_tile = (mini_h - 5.0).clamp(8.0, 15.0);
            let spacing = (mini_w - 20.0) / icon_count as f32;
            let start_cx = dock_x + 10.0 + spacing * 0.5;
            let dock_mid_y = dock_y + mini_h * 0.5;

            let tones: [(f32, f32, f32, f32); 7] = [
                (0.42, 0.44, 0.50, 0.92),
                (0.56, 0.58, 0.64, 0.94),
                (0.70, 0.72, 0.78, 0.96),
                (0.92, 0.93, 0.96, 0.98),
                (0.70, 0.72, 0.78, 0.96),
                (0.56, 0.58, 0.64, 0.94),
                (0.42, 0.44, 0.50, 0.92),
            ];

            for (i, tone) in tones.into_iter().enumerate() {
                let dist = (i as f32 - 3.0).abs();
                let scale = if cfg.magnification_enabled {
                    let boost = 0.16 + mag_frac * 0.34;
                    if dist < 0.5 {
                        1.0 + boost
                    } else if dist < 1.5 {
                        1.0 + boost * 0.50
                    } else if dist < 2.5 {
                        1.0 + boost * 0.16
                    } else {
                        1.0
                    }
                } else {
                    1.0
                };

                let sz = (base_tile * scale).min(21.0);
                let cx = start_cx + i as f32 * spacing;
                let lift = if cfg.magnification_enabled && dist < 2.5 {
                    (sz - base_tile) * 0.60
                } else {
                    0.0
                };
                let tile_y = if is_top {
                    dock_y + 3.5 + lift
                } else {
                    dock_y + mini_h - 3.5 - sz - lift
                };
                let tile_r = rect_f(cx - sz * 0.5, tile_y, sz, sz);
                let tr = (sz * 0.26).clamp(2.2, 5.5);
                if i == 3 && cfg.liquid_lens_enabled {
                    let lens_d = (sz + 6.0).min(mini_h + 5.0);
                    let lens_cy = if is_top {
                        dock_mid_y + lift * 0.25
                    } else {
                        dock_mid_y - lift * 0.25
                    };
                    let lens_r = rect_f(cx - lens_d * 0.5, lens_cy - lens_d * 0.5, lens_d, lens_d);
                    self.surface.draw_liquid_droplet(
                        cfg,
                        LiquidDropletParams {
                            rect: lens_r,
                            radius: lens_d * 0.5,
                            opacity: 0.92,
                            accent_rgb: (0.94, 0.96, 1.0),
                            accent_strength: 0.65,
                            sheer_center: 1.0,
                        },
                    );
                }
                self.surface.fill_rounded_rect(tile_r, tr, tone);

                if i == 3 {
                    let dot_y = if is_top {
                        dock_y + 1.6
                    } else {
                        dock_y + mini_h - 1.6
                    };
                    self.surface
                        .fill_ellipse(cx, dot_y, 1.35, 1.35, PLATINUM_FILL);
                }
            }

            if cfg.smart_auto_hide {
                let badge_r = if is_top {
                    rect_f(stage.right - 74.0, stage.bottom - 24.0, 64.0, 18.0)
                } else {
                    rect_f(stage.right - 74.0, stage.top + 8.0, 64.0, 18.0)
                };
                self.draw_stage_badge_at(badge_r, "Auto-Hide");
            }
        }

        self.finish_preview_stage_shell_h(stage, clipped, DOCK_PREVIEW_H);
    }

    fn draw_island_preview(&self, cfg: &AppConfig) {
        let (stage, clipped) = self.draw_preview_stage_shell(PREVIEW_Y + 18.0);

        // Subtle top bezel edge hint
        self.surface.draw_line(
            stage.left + 40.0,
            stage.top + 1.5,
            stage.right - 40.0,
            stage.top + 1.5,
            1.0,
            (1.0, 1.0, 1.0, 0.08),
        );

        let mini_w = (156.0 * cfg.dynamic_island_scale).clamp(120.0, 204.0);
        let mini_h = (25.0 * cfg.dynamic_island_scale).clamp(20.0, 32.0);
        let pill_x = stage.left + (CONTENT_W - mini_w) * 0.5;
        let pill_y = stage.top + 12.0;
        let pill_r = rect_f(pill_x, pill_y, mini_w, mini_h);
        let radius = mini_h * 0.5;

        if cfg.dynamic_island_enabled && !cfg.dock_position.is_top() {
            let alpha = cfg.dynamic_island_opacity.clamp(0.45, 0.95);
            self.surface.fill_rounded_rect(
                rect_f(pill_x + 3.0, pill_y + 3.0, mini_w - 6.0, mini_h),
                radius,
                (0.0, 0.0, 0.0, 0.38),
            );
            self.surface
                .fill_rounded_rect(pill_r, radius, (0.04, 0.045, 0.055, alpha));
            self.surface.stroke_rounded_rect(
                rect_f(pill_x + 0.5, pill_y + 0.5, mini_w - 1.0, mini_h - 1.0),
                (radius - 0.5).max(1.0),
                1.0,
                (1.0, 1.0, 1.0, 0.16 + alpha * 0.08),
            );

            // Miniature Dynamic Island interior: left artwork circle + center waveform + right status dot
            let cy = pill_y + mini_h * 0.5;
            let orb_r = (mini_h * 0.25).clamp(4.0, 6.5);
            self.surface.fill_ellipse(
                pill_x + radius * 0.95,
                cy,
                orb_r,
                orb_r,
                (0.84, 0.86, 0.90, 0.92),
            );

            // Crisp monochrome waveform bars
            let bar_heights = [0.30_f32, 0.52, 0.38, 0.58, 0.28];
            let bar_w = 2.4;
            let bar_gap = 3.2;
            let total_bw = bar_heights.len() as f32 * bar_w
                + (bar_heights.len() - 1) as f32 * bar_gap;
            let bx0 = pill_x + mini_w * 0.5 - total_bw * 0.5;
            for (idx, h_ratio) in bar_heights.into_iter().enumerate() {
                let bh = (mini_h * h_ratio).max(4.0);
                let bx = bx0 + idx as f32 * (bar_w + bar_gap);
                self.surface.fill_rounded_rect(
                    rect_f(bx, cy - bh * 0.5, bar_w, bh),
                    1.2,
                    (0.86, 0.88, 0.92, if idx % 2 == 1 { 0.90 } else { 0.55 }),
                );
            }

            // Quiet right telemetry indicator dot
            self.surface.fill_ellipse(
                pill_x + mini_w - radius * 0.85,
                cy,
                2.5,
                2.5,
                (0.70, 0.73, 0.80, 0.85),
            );

            let status_text = if cfg.dynamic_island_hide_in_fullscreen {
                format!(
                    "{:.0}%  ·  Hides in Fullscreen",
                    (cfg.dynamic_island_scale * 100.0).round()
                )
            } else {
                format!(
                    "{:.0}%  ·  Always Visible",
                    (cfg.dynamic_island_scale * 100.0).round()
                )
            };
            self.surface.draw_text(
                &status_text,
                &self.fmt_stage_tag,
                rect_f(stage.left + 12.0, stage.bottom - 22.0, CONTENT_W - 24.0, 16.0),
                TEXT_SECTION,
            );
        } else {
            // Dimmed ghosted pill + badge when Dynamic Island is off or suppressed by Top Dock
            self.surface
                .fill_rounded_rect(pill_r, radius, (1.0, 1.0, 1.0, 0.03));
            self.surface.stroke_rounded_rect(
                rect_f(pill_x + 0.5, pill_y + 0.5, mini_w - 1.0, mini_h - 1.0),
                (radius - 0.5).max(1.0),
                1.0,
                (1.0, 1.0, 1.0, 0.14),
            );
            let (badge_text, badge_w) = if cfg.dock_position.is_top() {
                ("Hidden (Top Dock)", 118.0)
            } else {
                ("Hidden", 64.0)
            };
            let badge_r = rect_f(
                stage.left + (CONTENT_W - badge_w) * 0.5,
                stage.bottom - 24.0,
                badge_w,
                18.0,
            );
            self.draw_stage_badge_at(badge_r, badge_text);
        }

        self.finish_preview_stage_shell(stage, clipped);
    }

    fn draw_surface_preview(&self, cfg: &AppConfig) {
        let (stage, clipped) = self.draw_preview_stage_shell(PREVIEW_Y + PREVIEW_H * 0.5);

        // Abstract frosted studio backdrop shapes behind the miniature pills so opacity & Acrylic read immediately
        let sheen_alpha = if cfg.acrylic_backdrop { 0.11 } else { 0.055 };
        self.surface.fill_ellipse(
            stage.left + CONTENT_W * 0.32,
            stage.top + 38.0,
            92.0,
            42.0,
            (0.76, 0.80, 0.88, sheen_alpha),
        );
        self.surface.fill_ellipse(
            stage.left + CONTENT_W * 0.68,
            stage.top + 42.0,
            88.0,
            38.0,
            (0.54, 0.58, 0.68, sheen_alpha * 1.15),
        );
        if cfg.acrylic_backdrop {
            // Soft diffused frost veil across the stage when Acrylic is active
            self.surface
                .fill_rounded_rect(stage, 0.0, (0.88, 0.90, 0.96, 0.045));
        }

        // Top miniature Island pill reflecting cfg.dynamic_island_opacity
        let isl_w = 136.0;
        let isl_h = 19.0;
        let isl_x = stage.left + (CONTENT_W - isl_w) * 0.5;
        let isl_y = stage.top + 10.0;
        let isl_alpha = cfg.dynamic_island_opacity.clamp(0.45, 0.95);
        self.surface.fill_rounded_rect(
            rect_f(isl_x, isl_y, isl_w, isl_h),
            isl_h * 0.5,
            (0.05, 0.055, 0.07, isl_alpha),
        );
        self.surface.stroke_rounded_rect(
            rect_f(isl_x + 0.5, isl_y + 0.5, isl_w - 1.0, isl_h - 1.0),
            isl_h * 0.5 - 0.5,
            1.0,
            (
                1.0,
                1.0,
                1.0,
                if cfg.acrylic_backdrop { 0.24 } else { 0.15 },
            ),
        );
        self.surface.fill_ellipse(
            isl_x + 12.0,
            isl_y + isl_h * 0.5,
            3.6,
            3.6,
            (0.84, 0.86, 0.91, 0.88),
        );
        self.surface.fill_rounded_rect(
            rect_f(isl_x + 22.0, isl_y + 7.5, 42.0, 4.0),
            2.0,
            (0.80, 0.83, 0.89, 0.50),
        );

        // Bottom miniature floating Dock pill reflecting cfg.dock_opacity
        let dk_w = 196.0;
        let dk_h = 22.0;
        let dk_x = stage.left + (CONTENT_W - dk_w) * 0.5;
        let dk_y = stage.bottom - dk_h - 9.0;
        let dk_alpha = (0.18 + cfg.dock_opacity * 0.74).clamp(0.24, 0.94);
        self.surface.fill_rounded_rect(
            rect_f(dk_x, dk_y, dk_w, dk_h),
            8.5,
            (0.08, 0.085, 0.105, dk_alpha),
        );
        self.surface.stroke_rounded_rect(
            rect_f(dk_x + 0.5, dk_y + 0.5, dk_w - 1.0, dk_h - 1.0),
            8.0,
            1.0,
            (
                1.0,
                1.0,
                1.0,
                if cfg.acrylic_backdrop { 0.26 } else { 0.16 },
            ),
        );

        // 5 calm monochrome dock tiles inside the miniature glass dock
        let tile_sz = 12.0;
        let tile_gap = 12.0;
        let tiles_total = 5.0 * tile_sz + 4.0 * tile_gap;
        let tx0 = dk_x + (dk_w - tiles_total) * 0.5;
        let ty = dk_y + (dk_h - tile_sz) * 0.5;
        for i in 0..5 {
            let shade = 0.52 + (2.0 - (i as f32 - 2.0).abs()) * 0.16;
            self.surface.fill_rounded_rect(
                rect_f(tx0 + i as f32 * (tile_sz + tile_gap), ty, tile_sz, tile_sz),
                3.2,
                (shade, shade + 0.01, shade + 0.03, 0.88),
            );
        }

        self.draw_stage_badge(
            stage,
            if cfg.acrylic_backdrop {
                "Acrylic"
            } else {
                "Smoked"
            },
            54.0,
        );

        self.finish_preview_stage_shell(stage, clipped);
    }

    // -------------------------------------------------------------------------
    // Tab Content Pages
    // -------------------------------------------------------------------------

    fn draw_dock_tab(&mut self, cfg: &AppConfig) {
        self.draw_dock_preview(cfg);

        let geom = dock_tab_geometry();

        // LAYOUT card (y: 138..258, 4 x 30px: Position + Height/Width + Radius + Gap)
        self.draw_section_label(cfg, "LAYOUT", geom.layout_label_y);
        self.draw_card(
            cfg,
            rect_f(CONTENT_X, geom.layout_card_y, CONTENT_W, 4.0 * DOCK_ROW_H),
        );

        self.draw_dock_position_row(cfg, geom.layout_card_y, DOCK_ROW_H);

        let size_label = if cfg.dock_position.is_vertical() {
            "Width"
        } else {
            "Height"
        };
        let dim_rows = [
            (
                RowIcon::Height,
                size_label,
                SliderKind::DockHeight,
                cfg.dock_height,
                format!("{:.0} px", cfg.dock_height.round()),
            ),
            (
                RowIcon::Radius,
                "Radius",
                SliderKind::DockRadius,
                cfg.dock_corner_radius,
                format!("{:.0} px", cfg.dock_corner_radius.round()),
            ),
            (
                RowIcon::Gap,
                "Gap",
                SliderKind::DockBottomGap,
                cfg.dock_bottom_gap,
                format!("{:.0} px", cfg.dock_bottom_gap.round()),
            ),
        ];
        for (i, (icon, label, kind, val, val_text)) in dim_rows.into_iter().enumerate() {
            let ry = geom.layout_card_y + (i + 1) as f32 * DOCK_ROW_H;
            self.draw_row_divider(cfg, ry);
            self.draw_slider_row(cfg, ry, DOCK_ROW_H, icon, label, kind, val, &val_text, true, 1.0);
        }

        // BEHAVIOR card (y: 284..404, 4 x 30px)
        self.draw_section_label(cfg, "BEHAVIOR", geom.beh_label_y);
        self.draw_card(
            cfg,
            rect_f(CONTENT_X, geom.beh_card_y, CONTENT_W, 4.0 * DOCK_ROW_H),
        );

        // Row 0: Magnify | Auto-Hide
        self.draw_paired_toggle_row(
            cfg,
            geom.beh_card_y,
            DOCK_ROW_H,
            (
                RowIcon::Magnify,
                "Magnify",
                cfg.magnification_enabled,
                SettingsAction::ToggleMagnification,
            ),
            (
                RowIcon::AutoHide,
                "Auto-Hide",
                cfg.smart_auto_hide,
                SettingsAction::ToggleSmartAutoHide,
            ),
        );
        // Row 1: Zoom slider
        self.draw_row_divider(cfg, geom.beh_card_y + DOCK_ROW_H);
        let zoom_alpha = if cfg.magnification_enabled { 1.0 } else { 0.36 };
        self.draw_slider_row(
            cfg,
            geom.beh_card_y + DOCK_ROW_H,
            DOCK_ROW_H,
            RowIcon::Zoom,
            "Zoom",
            SliderKind::MagnificationScale,
            cfg.magnification_max_scale,
            &format!("{:.2}×", cfg.magnification_max_scale),
            cfg.magnification_enabled,
            zoom_alpha,
        );
        // Row 2: Liquid Glass Lens
        self.draw_row_divider(cfg, geom.beh_card_y + 2.0 * DOCK_ROW_H);
        self.draw_toggle_row(
            cfg,
            geom.beh_card_y + 2.0 * DOCK_ROW_H,
            DOCK_ROW_H,
            RowIcon::LiquidLens,
            "Liquid Glass Lens",
            cfg.liquid_lens_enabled,
            SettingsAction::ToggleLiquidLens,
        );
        // Row 3: Launch Animation | Window Preview
        self.draw_row_divider(cfg, geom.beh_card_y + 3.0 * DOCK_ROW_H);
        self.draw_paired_toggle_row(
            cfg,
            geom.beh_card_y + 3.0 * DOCK_ROW_H,
            DOCK_ROW_H,
            (
                RowIcon::LaunchAnim,
                "Launch Animation",
                cfg.launch_animation_enabled,
                SettingsAction::SetLaunchAnimation(!cfg.launch_animation_enabled),
            ),
            (
                RowIcon::WindowPreview,
                "Window Preview",
                cfg.window_preview_enabled,
                SettingsAction::SetWindowPreview(!cfg.window_preview_enabled),
            ),
        );

        // STACKS card (y: 430..462, 32px — strictly within 476px window with 14px breathing room)
        self.draw_section_label(cfg, "STACKS", geom.stacks_label_y);
        self.draw_dock_stacks_card(cfg, geom.stacks_card_y);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_paired_toggle_row(
        &mut self,
        cfg: &AppConfig,
        y: f32,
        h: f32,
        left: (RowIcon, &'static str, bool, SettingsAction),
        right: (RowIcon, &'static str, bool, SettingsAction),
    ) {
        let tokens = ThemeTokens::from_config(cfg);
        let (left_r, right_r) = dock_paired_toggle_rects(y, h);
        let mid_x = CONTENT_X + CONTENT_W * 0.5;
        let cy = y + h * 0.5;

        // Subtle center vertical divider between the two paired toggles
        self.surface.draw_line(
            mid_x,
            y + 6.0,
            mid_x,
            y + h - 6.0,
            1.0,
            if tokens.is_liquid {
                tokens.divider
            } else {
                ROW_DIVIDER
            },
        );

        let icon_col = if tokens.is_liquid {
            tokens.text_secondary
        } else {
            ICON_GLYPH
        };

        for (cell_r, (icon, label, on, action)) in [(left_r, left), (right_r, right)] {
            if self.is_hovered(cell_r) {
                self.surface.fill_rounded_rect(
                    cell_r,
                    7.5,
                    (1.0, 1.0, 1.0, if tokens.is_liquid { 0.10 } else { 0.045 }),
                );
            }
            let x0 = cell_r.left;
            let cell_w = cell_r.right - cell_r.left;
            self.draw_row_icon(icon, x0 + 9.0, cy - 7.5, icon_col);
            let switch_x = cell_r.right - 9.0 - 36.0;
            let label_w = (switch_x - (x0 + 29.0) - 4.0).max(40.0).min(cell_w);
            self.surface.draw_text_themed(
                cfg,
                label,
                &self.fmt_meta,
                rect_f(x0 + 29.0, y, label_w, h),
                tokens.text_primary,
            );
            self.draw_pill_switch(cfg, label, switch_x, cy - 10.0, on, 1.0);
            self.hits.push((cell_r, HitTarget::Toggle { key: label, action }));
        }
    }

    fn draw_dock_stacks_card(&mut self, cfg: &AppConfig, card_y: f32) {
        let tokens = ThemeTokens::from_config(cfg);
        let card_r = rect_f(CONTENT_X, card_y, CONTENT_W, DOCK_STACKS_H);
        self.draw_card(cfg, card_r);

        let layout = dock_stacks_layout(card_y, &cfg.dock_stacks);

        if layout.pills.is_empty() {
            let cy = card_y + DOCK_STACKS_H * 0.5;
            self.draw_row_icon(
                RowIcon::Folder,
                CONTENT_X + 14.0,
                cy - 7.5,
                if tokens.is_liquid {
                    tokens.text_muted
                } else {
                    TEXT_STATUS_NOTE
                },
            );
            self.surface.draw_text_themed(
                cfg,
                "No pinned folders",
                &self.fmt_meta,
                rect_f(CONTENT_X + 36.0, card_y, 200.0, DOCK_STACKS_H),
                if tokens.is_liquid {
                    tokens.text_muted
                } else {
                    TEXT_STATUS_NOTE
                },
            );
        } else {
            for pill in &layout.pills {
                let rm_hov = self.is_hovered(pill.remove_rect);
                let body_hov = self.is_hovered(pill.body_rect);
                let pill_hov = body_hov || rm_hov;
                self.surface.fill_rounded_rect(
                    pill.pill_rect,
                    6.5,
                    if pill_hov {
                        (1.0, 1.0, 1.0, if tokens.is_liquid { 0.14 } else { 0.085 })
                    } else {
                        (1.0, 1.0, 1.0, if tokens.is_liquid { 0.09 } else { 0.05 })
                    },
                );
                self.surface.stroke_rounded_rect(
                    pill.pill_rect,
                    6.5,
                    0.9,
                    (
                        1.0,
                        1.0,
                        1.0,
                        if body_hov {
                            if tokens.is_liquid { 0.30 } else { 0.18 }
                        } else if tokens.is_liquid {
                            0.22
                        } else {
                            0.11
                        },
                    ),
                );

                // Miniature 14x14 glossy color-coded squircle badge + folder name
                // Clicking anywhere on the pill body opens the visual Icon & Color Picker over the dock
                self.draw_stack_mini_badge(
                    pill.resolved_icon,
                    pill.stack_color,
                    pill.has_custom_icon,
                    pill.icon_rect,
                    body_hov,
                );

                let text_x = pill.icon_rect.right + 5.0;
                let text_w = (pill.remove_rect.left - text_x - 3.0).max(16.0);
                self.surface.draw_text_themed(
                    cfg,
                    &pill.display_name,
                    &self.fmt_meta,
                    rect_f(
                        text_x,
                        pill.pill_rect.top,
                        text_w,
                        pill.pill_rect.bottom - pill.pill_rect.top,
                    ),
                    tokens.text_primary,
                );

                self.hits.push((
                    pill.body_rect,
                    HitTarget::Action(SettingsAction::OpenStackCustomizer(pill.stack_id.clone())),
                ));

                // Icon-only × remove button (DESIGN.md rule #2)
                if rm_hov {
                    self.surface.fill_rounded_rect(
                        pill.remove_rect,
                        5.0,
                        (0.88, 0.24, 0.30, 0.28),
                    );
                }
                let rcx = (pill.remove_rect.left + pill.remove_rect.right) * 0.5;
                let rcy = (pill.remove_rect.top + pill.remove_rect.bottom) * 0.5;
                let x_col = if rm_hov {
                    (1.0, 0.86, 0.88, 1.0)
                } else if tokens.is_liquid {
                    tokens.text_secondary
                } else {
                    TEXT_MUTED
                };
                self.surface
                    .draw_line(rcx - 3.0, rcy - 3.0, rcx + 3.0, rcy + 3.0, 1.3, x_col);
                self.surface
                    .draw_line(rcx + 3.0, rcy - 3.0, rcx - 3.0, rcy + 3.0, 1.3, x_col);
                self.hits.push((
                    pill.remove_rect,
                    HitTarget::Action(SettingsAction::RemoveDockStack(pill.stack_id.clone())),
                ));
            }
        }

        // Icon-only + Add Folder button on the right (DESIGN.md rule #2: never text)
        let add_r = layout.add_btn_rect;
        let add_hov = layout.can_add && self.is_hovered(add_r);
        let add_dim = if layout.can_add { 1.0 } else { 0.36 };
        self.surface.fill_rounded_rect(
            add_r,
            6.5,
            if add_hov {
                PLATINUM_FILL
            } else {
                scale_alpha(
                    (1.0, 1.0, 1.0, if tokens.is_liquid { 0.14 } else { 0.08 }),
                    add_dim,
                )
            },
        );
        self.surface.stroke_rounded_rect(
            add_r,
            6.5,
            0.9,
            if add_hov {
                (1.0, 1.0, 1.0, 0.40)
            } else {
                scale_alpha(
                    (1.0, 1.0, 1.0, if tokens.is_liquid { 0.24 } else { 0.14 }),
                    add_dim,
                )
            },
        );
        let acx = (add_r.left + add_r.right) * 0.5;
        let acy = (add_r.top + add_r.bottom) * 0.5;
        let plus_col = if add_hov {
            OBSIDIAN_INK
        } else {
            scale_alpha(tokens.text_primary, add_dim)
        };
        self.surface
            .draw_line(acx - 4.0, acy, acx + 4.0, acy, 1.5, plus_col);
        self.surface
            .draw_line(acx, acy - 4.0, acx, acy + 4.0, 1.5, plus_col);
        if layout.can_add {
            self.hits
                .push((add_r, HitTarget::Action(SettingsAction::AddDockStack)));
        }
    }

    fn draw_dock_position_row(&mut self, cfg: &AppConfig, y: f32, h: f32) {
        let cy = y + h * 0.5;
        let tokens = ThemeTokens::from_config(cfg);
        self.draw_row_icon(
            RowIcon::Position,
            CONTENT_X + 14.0,
            cy - 7.5,
            if tokens.is_liquid {
                tokens.text_secondary
            } else {
                ICON_GLYPH
            },
        );
        self.surface.draw_text_themed(
            cfg,
            "Position",
            &self.fmt_label,
            rect_f(CONTENT_X + 38.0, y, 110.0, h),
            tokens.text_primary,
        );

        let trough_w = 248.0;
        let trough_h = 24.0;
        let trough_x = CONTENT_X + CONTENT_W - 14.0 - trough_w;
        let trough_y = cy - trough_h * 0.5;
        let trough = rect_f(trough_x, trough_y, trough_w, trough_h);

        let options: Vec<(&str, SettingsAction)> = DockPosition::ALL
            .into_iter()
            .map(|pos| (pos.label(), SettingsAction::SetDockPosition(pos)))
            .collect();
        let selected_idx = DockPosition::ALL
            .into_iter()
            .position(|pos| pos == cfg.dock_position);

        self.draw_segmented_control(
            cfg,
            SegmentedKind::DockPosition,
            trough,
            7.5,
            2.5,
            2.0,
            &options,
            selected_idx,
            true,
            1.0,
        );
    }

    fn draw_island_tab(&mut self, cfg: &AppConfig) {
        self.draw_island_preview(cfg);

        let island_row_h = 38.0;
        let preset_row_h = 42.0;

        // BEHAVIOR card (y: 170..322, 4 x 38px)
        let behavior_label_y = PREVIEW_Y + PREVIEW_H + GROUP_GAP; // 150.0
        self.draw_section_label(cfg, "BEHAVIOR", behavior_label_y);
        let behavior_card_y = behavior_label_y + SECTION_LABEL_H + LABEL_TO_CARD_GAP; // 170.0
        self.draw_card(
            cfg,
            rect_f(
                CONTENT_X,
                behavior_card_y,
                CONTENT_W,
                4.0 * island_row_h,
            ),
        );

        self.draw_toggle_row(
            cfg,
            behavior_card_y,
            island_row_h,
            RowIcon::ShowIsland,
            "Show Island",
            cfg.dynamic_island_enabled,
            SettingsAction::ToggleIslandEnabled,
        );
        self.draw_row_divider(cfg, behavior_card_y + island_row_h);
        self.draw_toggle_row(
            cfg,
            behavior_card_y + island_row_h,
            island_row_h,
            RowIcon::HideFullscreen,
            "Hide Fullscreen",
            cfg.dynamic_island_hide_in_fullscreen,
            SettingsAction::ToggleIslandHideFullscreen,
        );
        self.draw_row_divider(cfg, behavior_card_y + 2.0 * island_row_h);
        self.draw_toggle_row(
            cfg,
            behavior_card_y + 2.0 * island_row_h,
            island_row_h,
            RowIcon::Notifications,
            "Notifications",
            cfg.island_notifications_enabled,
            SettingsAction::ToggleIslandNotifications,
        );
        self.draw_row_divider(cfg, behavior_card_y + 3.0 * island_row_h);
        let suppress_interactive =
            cfg.dynamic_island_enabled && cfg.island_notifications_enabled;
        self.draw_toggle_row_state(
            cfg,
            behavior_card_y + 3.0 * island_row_h,
            island_row_h,
            RowIcon::SuppressToasts,
            "Hide Win Toasts",
            cfg.island_suppress_native_toasts,
            suppress_interactive,
            SettingsAction::ToggleSuppressNativeToasts,
        );

        // SIZE card (y: 356..436, Size slider 38px + Presets segmented row 42px)
        let size_label_y = behavior_card_y + 4.0 * island_row_h + GROUP_GAP; // 336.0
        self.draw_section_label(cfg, "SIZE", size_label_y);
        let size_card_y = size_label_y + SECTION_LABEL_H + LABEL_TO_CARD_GAP; // 356.0
        self.draw_card(
            cfg,
            rect_f(
                CONTENT_X,
                size_card_y,
                CONTENT_W,
                island_row_h + preset_row_h,
            ),
        );

        let interactive = cfg.dynamic_island_enabled;
        let dim = if interactive { 1.0 } else { 0.38 };

        self.draw_slider_row(
            cfg,
            size_card_y,
            island_row_h,
            RowIcon::IslandSize,
            "Size",
            SliderKind::IslandScale,
            cfg.dynamic_island_scale,
            &format!("{:.0}%", (cfg.dynamic_island_scale * 100.0).round()),
            interactive,
            dim,
        );
        self.draw_row_divider(cfg, size_card_y + island_row_h);

        // Monochrome platinum segmented preset control inside recessed obsidian trough
        let py = size_card_y + island_row_h;
        let cy = py + preset_row_h * 0.5;
        let tokens = ThemeTokens::from_config(cfg);
        self.draw_row_icon(
            RowIcon::Presets,
            CONTENT_X + 14.0,
            cy - 7.5,
            scale_alpha(
                if tokens.is_liquid {
                    tokens.text_secondary
                } else {
                    ICON_GLYPH
                },
                dim,
            ),
        );
        self.surface.draw_text_themed(
            cfg,
            "Presets",
            &self.fmt_label,
            rect_f(CONTENT_X + 38.0, py, 110.0, preset_row_h),
            scale_alpha(tokens.text_primary, dim),
        );

        let trough_w = 210.0;
        let trough_h = 28.0;
        let trough_x = CONTENT_X + CONTENT_W - 14.0 - trough_w;
        let trough_y = cy - trough_h * 0.5;
        let trough = rect_f(trough_x, trough_y, trough_w, trough_h);

        let presets = [("S 85%", 0.85_f32), ("M 100%", 1.00_f32), ("L 115%", 1.15_f32)];
        let options: Vec<(&str, SettingsAction)> = presets
            .into_iter()
            .map(|(label, scale)| (label, SettingsAction::SetIslandScale(scale)))
            .collect();
        let selected_idx = presets
            .into_iter()
            .position(|(_, scale)| (cfg.dynamic_island_scale - scale).abs() < 0.015);

        self.draw_segmented_control(
            cfg,
            SegmentedKind::IslandPreset,
            trough,
            8.0,
            3.0,
            2.0,
            &options,
            selected_idx,
            interactive,
            dim,
        );
    }

    fn draw_themes_tab(&mut self, cfg: &AppConfig) {
        self.draw_section_label(cfg, "THEME PRESETS", THEMES_SECTION_Y);

        let theme_target_idx = match cfg.theme {
            ThemePreset::SmokedObsidian => 0.0,
            ThemePreset::LiquidGlass => 1.0,
        };
        let theme_anim = self
            .segmented_anims
            .entry(SegmentedKind::ThemePreset)
            .or_insert_with(|| SegmentedAnimState::new(theme_target_idx, true));
        if (theme_anim.index.target - theme_target_idx).abs() > 0.01 {
            theme_anim.travel.target = 1.0;
        }
        theme_anim.index.target = theme_target_idx;
        theme_anim.visible.target = 1.0;
        let theme_vis_idx = theme_anim.index.value.clamp(0.0, 1.0);
        let theme_travel = theme_anim.travel.value.clamp(0.0, 1.0);
        let theme_vel_px = theme_anim.index.velocity * (THEMES_CARD_W + THEMES_CARD_GAP);

        let left_card = rect_f(CONTENT_X, THEMES_CARD_Y, THEMES_CARD_W, THEMES_CARD_H);
        let right_card = rect_f(
            CONTENT_X + THEMES_CARD_W + THEMES_CARD_GAP,
            THEMES_CARD_Y,
            THEMES_CARD_W,
            THEMES_CARD_H,
        );
        self.draw_theme_preset_card(
            cfg,
            left_card,
            0,
            ThemePreset::SmokedObsidian,
            "Smoked Obsidian",
            "Signature dark smoked glass",
            theme_travel,
        );
        self.draw_theme_preset_card(
            cfg,
            right_card,
            1,
            ThemePreset::LiquidGlass,
            "Liquid Glass",
            "Optical refraction & frosted glass",
            theme_travel,
        );

        // GlassTabs ("Travel") live refracting crystal lens gliding horizontally between Theme cards
        if theme_travel > 0.01 {
            let stride = THEMES_CARD_W + THEMES_CARD_GAP;
            let stretch_x = (theme_vel_px.abs() / 1600.0).clamp(0.0, 0.06) * theme_travel;
            let lens_w = THEMES_CARD_W * (1.0 + stretch_x);
            let lens_h = THEMES_CARD_H / (1.0 + stretch_x * 0.35);
            let lens_cx = CONTENT_X + theme_vis_idx * stride + THEMES_CARD_W * 0.5;
            let lens_cy = THEMES_CARD_Y + THEMES_CARD_H * 0.5;
            let lens_rect = rect_f(
                lens_cx - lens_w * 0.5,
                lens_cy - lens_h * 0.5,
                lens_w,
                lens_h,
            );
            self.surface.draw_liquid_lens_over_surface(
                cfg,
                LiquidDropletParams {
                    rect: lens_rect,
                    radius: 14.0,
                    opacity: theme_travel,
                    accent_rgb: (0.86, 0.90, 0.96),
                    accent_strength: 0.30,
                    sheer_center: 1.0,
                },
            );
        }

        // GLASS TUNING header + right-aligned icon-only Reset button (DESIGN.md Rule #2)
        self.draw_section_label(cfg, "GLASS TUNING", THEMES_TUNING_LABEL_Y);
        let tokens = ThemeTokens::from_config(cfg);
        let reset_btn = rect_f(
            CONTENT_X + CONTENT_W - 26.0,
            THEMES_TUNING_LABEL_Y - 4.0,
            26.0,
            20.0,
        );
        let reset_hov = self.is_hovered(reset_btn);
        self.surface.fill_rounded_rect(
            reset_btn,
            6.0,
            if reset_hov {
                (1.0, 1.0, 1.0, if tokens.is_liquid { 0.20 } else { 0.12 })
            } else {
                (1.0, 1.0, 1.0, if tokens.is_liquid { 0.10 } else { 0.05 })
            },
        );
        self.surface.stroke_rounded_rect(
            reset_btn,
            6.0,
            0.85,
            (
                1.0,
                1.0,
                1.0,
                if reset_hov {
                    if tokens.is_liquid { 0.34 } else { 0.20 }
                } else if tokens.is_liquid {
                    0.18
                } else {
                    0.10
                },
            ),
        );
        self.draw_row_icon(
            RowIcon::Reset,
            (reset_btn.left + reset_btn.right) * 0.5 - 7.5,
            (reset_btn.top + reset_btn.bottom) * 0.5 - 7.5,
            if reset_hov {
                TEXT_HERO
            } else {
                tokens.text_secondary
            },
        );
        self.hits
            .push((reset_btn, HitTarget::Action(SettingsAction::ResetThemeGlass)));

        // GLASS TUNING card (y: 254..454, 5 x 40px — zero clipping within 476px window)
        self.draw_card(
            cfg,
            rect_f(
                CONTENT_X,
                THEMES_TUNING_CARD_Y,
                CONTENT_W,
                THEMES_TUNING_ROWS as f32 * THEMES_TUNING_ROW_H,
            ),
        );

        let optical_on = cfg.is_liquid_glass();
        let optical_alpha = if optical_on { 1.0 } else { 0.38 };

        self.draw_toggle_row_state(
            cfg,
            THEMES_TUNING_CARD_Y,
            THEMES_TUNING_ROW_H,
            RowIcon::LiveRefract,
            "Live Refraction",
            cfg.glass_live_refraction,
            optical_on,
            SettingsAction::ToggleGlassLiveRefraction,
        );
        self.draw_row_divider(cfg, THEMES_TUNING_CARD_Y + THEMES_TUNING_ROW_H);
        self.draw_slider_row(
            cfg,
            THEMES_TUNING_CARD_Y + THEMES_TUNING_ROW_H,
            THEMES_TUNING_ROW_H,
            RowIcon::Refraction,
            "Refraction",
            SliderKind::GlassRefraction,
            cfg.glass_refraction,
            &format!("{:.0}%", (cfg.glass_refraction * 100.0).round()),
            optical_on,
            optical_alpha,
        );
        self.draw_row_divider(cfg, THEMES_TUNING_CARD_Y + 2.0 * THEMES_TUNING_ROW_H);
        self.draw_slider_row(
            cfg,
            THEMES_TUNING_CARD_Y + 2.0 * THEMES_TUNING_ROW_H,
            THEMES_TUNING_ROW_H,
            RowIcon::Chromatic,
            "Chromatic Rim",
            SliderKind::GlassDispersion,
            cfg.glass_dispersion,
            &format!("{:.0}%", (cfg.glass_dispersion * 100.0).round()),
            optical_on,
            optical_alpha,
        );
        self.draw_row_divider(cfg, THEMES_TUNING_CARD_Y + 3.0 * THEMES_TUNING_ROW_H);
        self.draw_slider_row(
            cfg,
            THEMES_TUNING_CARD_Y + 3.0 * THEMES_TUNING_ROW_H,
            THEMES_TUNING_ROW_H,
            RowIcon::Frost,
            "Optical Frost",
            SliderKind::GlassFrost,
            cfg.glass_frost,
            &format!("{:.0}%", (cfg.glass_frost * 100.0).round()),
            optical_on,
            optical_alpha,
        );
        self.draw_row_divider(cfg, THEMES_TUNING_CARD_Y + 4.0 * THEMES_TUNING_ROW_H);
        self.draw_slider_row(
            cfg,
            THEMES_TUNING_CARD_Y + 4.0 * THEMES_TUNING_ROW_H,
            THEMES_TUNING_ROW_H,
            RowIcon::Opacity,
            "Glass Tint",
            SliderKind::GlassTint,
            cfg.glass_tint,
            &format!("{:.0}%", (cfg.glass_tint * 100.0).round()),
            true,
            1.0,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_theme_preset_card(
        &mut self,
        cfg: &AppConfig,
        card: D2D_RECT_F,
        index: usize,
        preset: ThemePreset,
        title: &str,
        subtitle: &str,
        travel: f32,
    ) {
        let tokens = ThemeTokens::from_config(cfg);
        let active = cfg.theme == preset;
        let hovered = self.is_hovered(card);

        if cfg.is_liquid_glass() {
            self.surface.draw_themed_card(cfg, card, 14.0, hovered || active);
        } else {
            self.surface.fill_rounded_rect(
                card,
                14.0,
                if active {
                    (0.06, 0.065, 0.08, 0.56)
                } else if hovered {
                    (0.055, 0.06, 0.072, 0.50)
                } else {
                    CARD_FILL
                },
            );
        }

        // Miniature visual desktop scene inside the card
        let stage = rect_f(card.left + 8.0, card.top + 8.0, THEMES_CARD_W - 16.0, 88.0);
        let clipped = self.surface.push_rounded_clip(stage, 9.0);

        match preset {
            ThemePreset::SmokedObsidian => {
                // Dark dusk horizon backdrop
                self.surface
                    .fill_rounded_rect(stage, 0.0, (0.035, 0.040, 0.055, 0.96));
                self.surface.fill_ellipse(
                    stage.left + 94.0,
                    stage.top + 70.0,
                    82.0,
                    30.0,
                    (0.36, 0.40, 0.52, 0.14),
                );
                self.surface.fill_ellipse(
                    stage.left + 94.0,
                    stage.top + 32.0,
                    62.0,
                    22.0,
                    (0.56, 0.60, 0.72, 0.08),
                );

                // Smoked Dynamic Island
                let isl = rect_f(stage.left + 60.0, stage.top + 6.0, 70.0, 10.0);
                self.surface
                    .fill_rounded_rect(isl, 5.0, (0.03, 0.035, 0.045, 0.94));
                self.surface
                    .stroke_rounded_rect(isl, 5.0, 0.8, (1.0, 1.0, 1.0, 0.16));
                self.surface
                    .fill_ellipse(isl.left + 7.5, isl.top + 5.0, 2.2, 2.2, (0.86, 0.88, 0.92, 0.85));

                // Dark Bento widgets
                let b1 = rect_f(stage.left + 16.0, stage.top + 23.0, 76.0, 34.0);
                let b2 = rect_f(stage.left + 98.0, stage.top + 23.0, 76.0, 34.0);
                for b in [b1, b2] {
                    self.surface
                        .fill_rounded_rect(b, 6.5, (0.06, 0.065, 0.08, 0.82));
                    self.surface
                        .stroke_rounded_rect(b, 6.5, 0.8, (1.0, 1.0, 1.0, 0.10));
                }
                self.surface.fill_rounded_rect(
                    rect_f(b1.left + 8.0, b1.top + 8.0, 34.0, 5.0),
                    2.5,
                    (0.86, 0.88, 0.92, 0.72),
                );
                self.surface.fill_rounded_rect(
                    rect_f(b1.left + 8.0, b1.top + 18.0, 56.0, 7.0),
                    3.5,
                    (1.0, 1.0, 1.0, 0.14),
                );
                self.surface.fill_rounded_rect(
                    rect_f(b2.left + 8.0, b2.top + 8.0, 44.0, 5.0),
                    2.5,
                    (0.70, 0.74, 0.82, 0.50),
                );
                self.surface.fill_rounded_rect(
                    rect_f(b2.left + 8.0, b2.top + 18.0, 38.0, 7.0),
                    3.5,
                    (0.88, 0.90, 0.94, 0.84),
                );

                // Smoked Dock
                let dk = rect_f(stage.left + 33.0, stage.bottom - 20.0, 124.0, 15.0);
                self.surface
                    .fill_rounded_rect(dk, 5.5, (0.07, 0.075, 0.09, 0.90));
                self.surface
                    .stroke_rounded_rect(dk, 5.5, 0.8, (1.0, 1.0, 1.0, 0.15));
                for i in 0..5 {
                    let shade = 0.46 + (2.0 - (i as f32 - 2.0).abs()) * 0.18;
                    self.surface.fill_rounded_rect(
                        rect_f(dk.left + 14.0 + i as f32 * 21.0, dk.top + 3.0, 9.0, 9.0),
                        2.2,
                        (shade, shade + 0.02, shade + 0.04, 0.92),
                    );
                }
            }
            ThemePreset::LiquidGlass => {
                // Bright sky + warm-dawn wallpaper orbs glowing behind refracted capsules
                self.surface
                    .fill_rounded_rect(stage, 0.0, (0.08, 0.14, 0.24, 0.95));
                self.surface.fill_ellipse(
                    stage.left + 44.0,
                    stage.top + 26.0,
                    62.0,
                    34.0,
                    (0.28, 0.66, 0.98, 0.52),
                );
                self.surface.fill_ellipse(
                    stage.left + 144.0,
                    stage.top + 58.0,
                    64.0,
                    34.0,
                    (0.96, 0.58, 0.40, 0.42),
                );
                self.surface.fill_ellipse(
                    stage.left + 102.0,
                    stage.top + 20.0,
                    46.0,
                    22.0,
                    (0.58, 0.88, 1.0, 0.34),
                );

                // Dark-crystal Dynamic Island
                let isl = rect_f(stage.left + 60.0, stage.top + 6.0, 70.0, 10.0);
                self.surface
                    .fill_rounded_rect(isl, 5.0, (0.06, 0.085, 0.135, 0.58));
                self.surface.fill_lg_panel(isl, 5.0, 0.85);
                self.surface.stroke_lg_rim(isl, 5.0, 0.9, 0.45, 1.0);
                self.surface
                    .fill_ellipse(isl.left + 7.5, isl.top + 5.0, 2.2, 2.2, (1.0, 1.0, 1.0, 0.95));

                // Floating optical capsules + pure-white glass slider
                let pill_a = rect_f(stage.left + 16.0, stage.top + 22.0, 48.0, 16.0);
                self.surface
                    .fill_rounded_rect(pill_a, 8.0, (0.18, 0.54, 0.94, 0.86));
                self.surface.stroke_lg_rim(pill_a, 8.0, 0.9, 0.45, 1.0);
                self.surface.fill_ellipse(
                    pill_a.left + 12.0,
                    pill_a.top + 8.0,
                    3.2,
                    3.2,
                    (1.0, 1.0, 1.0, 0.96),
                );

                let pill_b = rect_f(stage.left + 70.0, stage.top + 22.0, 104.0, 16.0);
                self.surface
                    .fill_rounded_rect(pill_b, 8.0, (0.06, 0.09, 0.15, 0.24));
                self.surface.fill_lg_capsule(pill_b, 8.0, 0.85);
                self.surface.stroke_lg_rim(pill_b, 8.0, 0.9, 0.45, 0.90);

                // Luminous white glass slider capsule
                let sl_cap = rect_f(stage.left + 16.0, stage.top + 42.0, 158.0, 18.0);
                self.surface
                    .fill_rounded_rect(sl_cap, 9.0, (0.06, 0.09, 0.15, 0.22));
                self.surface.fill_lg_capsule(sl_cap, 9.0, 0.88);
                self.surface.stroke_lg_rim(sl_cap, 9.0, 0.9, 0.45, 0.92);
                let sl_tr = rect_f(sl_cap.left + 5.0, sl_cap.top + 5.0, 148.0, 8.0);
                self.surface
                    .fill_rounded_rect(sl_tr, 4.0, (0.05, 0.08, 0.14, 0.44));
                self.surface.fill_rounded_rect(
                    rect_f(sl_tr.left, sl_tr.top, 98.0, 8.0),
                    4.0,
                    (0.97, 0.99, 1.0, 0.95),
                );

                // Luminous Liquid Glass Dock
                let dk = rect_f(stage.left + 33.0, stage.bottom - 20.0, 124.0, 15.0);
                self.surface
                    .fill_rounded_rect(dk, 5.5, (0.07, 0.10, 0.16, 0.26));
                self.surface.fill_lg_capsule(dk, 5.5, 0.92);
                self.surface.stroke_lg_rim(dk, 5.5, 1.0, 0.5, 1.0);
                for i in 0..5 {
                    self.surface.fill_rounded_rect(
                        rect_f(dk.left + 14.0 + i as f32 * 21.0, dk.top + 3.0, 9.0, 9.0),
                        2.2,
                        (0.94, 0.97, 1.0, 0.92),
                    );
                }
            }
        }

        if clipped {
            self.surface.pop_rounded_clip();
        }
        self.surface.stroke_rounded_rect(
            stage,
            9.0,
            0.85,
            (1.0, 1.0, 1.0, if preset == ThemePreset::LiquidGlass { 0.28 } else { 0.12 }),
        );

        // Top-right Active / Apply pill inside card (GlassButtonStyle LightGlass / DarkGlass)
        let badge_r = rect_f(card.right - 60.0, card.top + 13.0, 46.0, 17.0);
        if active {
            let pill_op = (1.0 - travel * 0.55).clamp(0.35, 1.0);
            self.surface.draw_glass_button_capsule(
                cfg,
                badge_r,
                8.5,
                GlassButtonStyle::LightGlass,
                if hovered { 0.45 } else { 0.0 },
                if self.pressed_segmented == Some(SegmentedKind::ThemePreset) {
                    0.5
                } else {
                    0.0
                },
                pill_op,
            );
            self.surface
                .draw_text("Active", &self.fmt_stage_tag, badge_r, OBSIDIAN_INK);
        } else if hovered {
            self.surface.draw_glass_button_capsule(
                cfg,
                badge_r,
                8.5,
                GlassButtonStyle::DarkGlass,
                0.7,
                0.0,
                0.95,
            );
            self.surface
                .draw_text_themed(cfg, "Apply", &self.fmt_stage_tag, badge_r, tokens.text_primary);
        }

        // Card title + subtitle
        self.surface.draw_text_themed(
            cfg,
            title,
            &self.fmt_tab_active,
            rect_f(card.left + 12.0, card.top + 102.0, THEMES_CARD_W - 24.0, 18.0),
            if tokens.is_liquid {
                tokens.text_primary
            } else {
                TEXT_HERO
            },
        );
        self.surface.draw_text_themed(
            cfg,
            subtitle,
            &self.fmt_meta,
            rect_f(card.left + 12.0, card.top + 121.0, THEMES_CARD_W - 24.0, 18.0),
            tokens.text_secondary,
        );

        // Outer selection / hover border
        if active {
            self.surface.stroke_rounded_rect(
                rect_f(
                    card.left + 0.75,
                    card.top + 0.75,
                    THEMES_CARD_W - 1.5,
                    THEMES_CARD_H - 1.5,
                ),
                13.25,
                1.5,
                (0.94, 0.96, 1.0, 0.72),
            );
        } else if hovered {
            self.surface.stroke_rounded_rect(
                rect_f(
                    card.left + 0.5,
                    card.top + 0.5,
                    THEMES_CARD_W - 1.0,
                    THEMES_CARD_H - 1.0,
                ),
                13.5,
                1.0,
                (1.0, 1.0, 1.0, 0.28),
            );
        } else if !cfg.is_liquid_glass() {
            self.surface.stroke_rounded_rect(
                rect_f(
                    card.left + 0.5,
                    card.top + 0.5,
                    THEMES_CARD_W - 1.0,
                    THEMES_CARD_H - 1.0,
                ),
                13.5,
                1.0,
                CARD_BORDER,
            );
        }

        self.hits.push((
            card,
            HitTarget::Segmented {
                kind: SegmentedKind::ThemePreset,
                index,
                action: SettingsAction::SetTheme(preset),
            },
        ));
    }

    fn draw_surface_tab(&mut self, cfg: &AppConfig) {
        self.draw_surface_preview(cfg);

        // TRANSLUCENCY card (y: 170..250, 2 x 40px)
        let tr_label_y = PREVIEW_Y + PREVIEW_H + GROUP_GAP; // 150.0
        self.draw_section_label(cfg, "TRANSLUCENCY", tr_label_y);
        let tr_card_y = tr_label_y + SECTION_LABEL_H + LABEL_TO_CARD_GAP; // 170.0
        self.draw_card(cfg, rect_f(CONTENT_X, tr_card_y, CONTENT_W, 2.0 * ROW_H));

        self.draw_slider_row(
            cfg,
            tr_card_y,
            ROW_H,
            RowIcon::Opacity,
            "Dock Opacity",
            SliderKind::DockOpacity,
            cfg.dock_opacity,
            &format!("{:.0}%", (cfg.dock_opacity * 100.0).round()),
            true,
            1.0,
        );
        self.draw_row_divider(cfg, tr_card_y + ROW_H);
        self.draw_slider_row(
            cfg,
            tr_card_y + ROW_H,
            ROW_H,
            RowIcon::Opacity,
            "Island Opacity",
            SliderKind::IslandOpacity,
            cfg.dynamic_island_opacity,
            &format!("{:.0}%", (cfg.dynamic_island_opacity * 100.0).round()),
            true,
            1.0,
        );

        // MATERIAL card (y: 284..324, 1 x 40px)
        let mat_label_y = tr_card_y + 2.0 * ROW_H + GROUP_GAP; // 264.0
        self.draw_section_label(cfg, "MATERIAL", mat_label_y);
        let mat_card_y = mat_label_y + SECTION_LABEL_H + LABEL_TO_CARD_GAP; // 284.0
        self.draw_card(cfg, rect_f(CONTENT_X, mat_card_y, CONTENT_W, ROW_H));

        self.draw_toggle_row(
            cfg,
            mat_card_y,
            ROW_H,
            RowIcon::Acrylic,
            "Acrylic Popups",
            cfg.acrylic_backdrop,
            SettingsAction::ToggleAcrylic,
        );
    }

    fn draw_scan_tab(&mut self, cfg: &AppConfig, scan: &ScanUiState<'_>) {
        // Section 1: CATEGORIES (y: 56..140)
        self.draw_section_label(cfg, "CATEGORIES", SCAN_CAT_LABEL_Y);

        let chip_w = (CONTENT_W - 2.0 * SCAN_CHIP_GAP) / 3.0; // 138.0
        for (idx, cat) in ScanCategory::ALL.into_iter().enumerate() {
            let row = idx / 3;
            let col = idx % 3;
            let cx = CONTENT_X + col as f32 * (chip_w + SCAN_CHIP_GAP);
            let cy = SCAN_CHIP_Y + row as f32 * (SCAN_CHIP_H + SCAN_CHIP_GAP);
            let chip_r = rect_f(cx, cy, chip_w, SCAN_CHIP_H);

            let selected = self.selected_categories.contains(&cat);
            let hovered = self.is_hovered(chip_r);

            if selected {
                let fill = if hovered { PLATINUM_HOVER } else { PLATINUM_FILL };
                self.surface.fill_rounded_rect(chip_r, 8.5, fill);
                self.surface.stroke_rounded_rect(
                    rect_f(cx + 0.5, cy + 0.5, chip_w - 1.0, SCAN_CHIP_H - 1.0),
                    8.0,
                    1.0,
                    (1.0, 1.0, 1.0, 0.32),
                );
                self.surface
                    .draw_text(cat.label(), &self.fmt_chip, chip_r, OBSIDIAN_INK);
            } else {
                let fill = if hovered {
                    (0.11, 0.115, 0.14, 0.80)
                } else {
                    (0.06, 0.065, 0.08, 0.72)
                };
                let rim = if hovered {
                    (1.0, 1.0, 1.0, 0.18)
                } else {
                    (1.0, 1.0, 1.0, 0.10)
                };
                let fg = if hovered { TEXT_HERO } else { TEXT_CHIP_IDLE };
                self.surface.fill_rounded_rect(chip_r, 8.5, fill);
                self.surface.stroke_rounded_rect(
                    rect_f(cx + 0.5, cy + 0.5, chip_w - 1.0, SCAN_CHIP_H - 1.0),
                    8.0,
                    1.0,
                    rim,
                );
                self.surface
                    .draw_text(cat.label(), &self.fmt_chip, chip_r, fg);
            }

            self.hits.push((chip_r, HitTarget::ToggleScanCategory(cat)));
        }

        // Action Bar (y: 148..180, height 32px)
        let ordered_categories: Vec<ScanCategory> = ScanCategory::ALL
            .into_iter()
            .filter(|c| self.selected_categories.contains(c))
            .collect();
        let can_scan = !ordered_categories.is_empty() && !scan.scanning;
        let scan_dim = if can_scan { 1.0 } else { 0.38 };

        // Left: "Scan" secondary raised zinc glass pill (126x32)
        let scan_r = rect_f(CONTENT_X, SCAN_ACTION_Y, SCAN_BTN_W, SCAN_ACTION_H);
        let scan_hov = can_scan && self.is_hovered(scan_r);
        self.surface.fill_rounded_rect(
            scan_r,
            9.0,
            scale_alpha(
                if scan_hov {
                    (1.0, 1.0, 1.0, 0.12)
                } else {
                    (1.0, 1.0, 1.0, 0.065)
                },
                scan_dim,
            ),
        );
        self.surface.stroke_rounded_rect(
            rect_f(
                scan_r.left + 0.5,
                scan_r.top + 0.5,
                SCAN_BTN_W - 1.0,
                SCAN_ACTION_H - 1.0,
            ),
            8.5,
            1.0,
            scale_alpha(
                if scan_hov {
                    (1.0, 1.0, 1.0, 0.20)
                } else {
                    (1.0, 1.0, 1.0, 0.11)
                },
                scan_dim,
            ),
        );
        let scan_fg = scale_alpha(if scan_hov { TEXT_HERO } else { TEXT_PRIMARY }, scan_dim);
        self.draw_row_icon(
            RowIcon::Radar,
            scan_r.left + 35.0,
            scan_r.top + (SCAN_ACTION_H - 15.0) * 0.5,
            scan_fg,
        );
        self.surface.draw_text(
            "Scan",
            &self.fmt_btn_left,
            rect_f(scan_r.left + 56.0, scan_r.top, 60.0, SCAN_ACTION_H),
            scan_fg,
        );
        if can_scan {
            self.hits.push((
                scan_r,
                HitTarget::Action(SettingsAction::TriggerAutoScan {
                    categories: ordered_categories.clone(),
                    quick_pin: false,
                }),
            ));
        }

        // Middle: "Quick Pin" primary brushed-platinum pill (138x32)
        let quick_r = rect_f(
            CONTENT_X + SCAN_BTN_W + 8.0,
            SCAN_ACTION_Y,
            SCAN_QUICK_PIN_W,
            SCAN_ACTION_H,
        );
        let quick_hov = can_scan && self.is_hovered(quick_r);
        self.surface.fill_rounded_rect(
            quick_r,
            9.0,
            scale_alpha(
                if quick_hov {
                    PLATINUM_HOVER
                } else {
                    PLATINUM_FILL
                },
                scan_dim,
            ),
        );
        let quick_fg = scale_alpha(OBSIDIAN_INK, scan_dim);
        self.draw_row_icon(
            RowIcon::QuickPin,
            quick_r.left + 26.0,
            quick_r.top + (SCAN_ACTION_H - 15.0) * 0.5,
            quick_fg,
        );
        self.surface.draw_text(
            "Quick Pin",
            &self.fmt_btn_left,
            rect_f(quick_r.left + 46.0, quick_r.top, 82.0, SCAN_ACTION_H),
            quick_fg,
        );
        if can_scan {
            self.hits.push((
                quick_r,
                HitTarget::Action(SettingsAction::TriggerAutoScan {
                    categories: ordered_categories,
                    quick_pin: true,
                }),
            ));
        }

        // Right: ICON-ONLY Undo button (32x32, zero text per DESIGN.md / AGENTS.md Rule #2)
        let undo_r = rect_f(
            CONTENT_X + CONTENT_W - SCAN_UNDO_SIZE,
            SCAN_ACTION_Y,
            SCAN_UNDO_SIZE,
            SCAN_UNDO_SIZE,
        );
        let undo_enabled = scan.can_undo && !scan.scanning;
        let undo_hov = undo_enabled && self.is_hovered(undo_r);
        let (undo_fill, undo_border, undo_fg) = if !undo_enabled {
            (
                (1.0, 1.0, 1.0, 0.03),
                (1.0, 1.0, 1.0, 0.06),
                scale_alpha(TEXT_MUTED, 0.36),
            )
        } else if undo_hov {
            (
                (1.0, 1.0, 1.0, 0.13),
                (1.0, 1.0, 1.0, 0.22),
                TEXT_HERO,
            )
        } else {
            (
                (1.0, 1.0, 1.0, 0.065),
                (1.0, 1.0, 1.0, 0.11),
                TEXT_PRIMARY,
            )
        };
        self.surface.fill_rounded_rect(undo_r, 9.0, undo_fill);
        self.surface.stroke_rounded_rect(
            rect_f(
                undo_r.left + 0.5,
                undo_r.top + 0.5,
                SCAN_UNDO_SIZE - 1.0,
                SCAN_UNDO_SIZE - 1.0,
            ),
            8.5,
            1.0,
            undo_border,
        );
        self.draw_row_icon(
            RowIcon::Undo,
            undo_r.left + (SCAN_UNDO_SIZE - 15.0) * 0.5,
            undo_r.top + (SCAN_UNDO_SIZE - 15.0) * 0.5,
            undo_fg,
        );
        if undo_enabled {
            self.hits
                .push((undo_r, HitTarget::Action(SettingsAction::UndoAutoScan)));
        }

        // Section 2: MATCHES (y: 190..388)
        let visible = &scan.results[..scan.results.len().min(MAX_SCAN_RESULTS)];
        if visible.is_empty() {
            self.draw_section_label(cfg, "MATCHES", SCAN_MATCH_LABEL_Y);
        } else {
            let heading = format!("MATCHES · {} / {}", visible.len(), MAX_SCAN_RESULTS);
            self.draw_section_label(cfg, &heading, SCAN_MATCH_LABEL_Y);
        }

        let card_r = rect_f(CONTENT_X, SCAN_CARD_Y, CONTENT_W, SCAN_CARD_H);
        self.draw_card(cfg, card_r);

        if scan.scanning {
            let cx = CONTENT_X + CONTENT_W * 0.5;
            let cy = SCAN_CARD_Y + SCAN_CARD_H * 0.5;
            self.draw_row_icon(
                RowIcon::Radar,
                cx - 7.5,
                cy - 22.0,
                scale_alpha(ICON_GLYPH, 0.85),
            );
            self.surface.draw_text(
                "Scanning installed apps…",
                &self.fmt_center_muted,
                rect_f(CONTENT_X + 16.0, cy + 2.0, CONTENT_W - 32.0, 22.0),
                TEXT_MUTED,
            );
        } else if visible.is_empty() {
            let cx = CONTENT_X + CONTENT_W * 0.5;
            let cy = SCAN_CARD_Y + SCAN_CARD_H * 0.5;
            self.draw_row_icon(
                RowIcon::Radar,
                cx - 7.5,
                cy - 22.0,
                scale_alpha(ICON_GLYPH, 0.55),
            );
            let empty_msg = scan
                .status_note
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("Pick categories to scan (max 10)");
            self.surface.draw_text(
                empty_msg,
                &self.fmt_center_muted,
                rect_f(CONTENT_X + 16.0, cy + 2.0, CONTENT_W - 32.0, 22.0),
                TEXT_MUTED,
            );
        } else {
            let col_w = CONTENT_W / SCAN_GRID_COLS as f32; // 213.0

            // Subtle interior column & row hairlines inside the 2x5 matches grid
            self.surface.draw_line(
                CONTENT_X + col_w,
                SCAN_CARD_Y + 8.0,
                CONTENT_X + col_w,
                SCAN_CARD_Y + SCAN_CARD_H - 8.0,
                1.0,
                ROW_DIVIDER,
            );
            let rows_used = visible.len().div_ceil(SCAN_GRID_COLS).min(SCAN_GRID_ROWS);
            for row in 1..rows_used {
                let ry = SCAN_CARD_Y + row as f32 * SCAN_CELL_H;
                self.surface.draw_line(
                    CONTENT_X + 10.0,
                    ry,
                    CONTENT_X + CONTENT_W - 10.0,
                    ry,
                    1.0,
                    ROW_DIVIDER,
                );
            }

            for (idx, app) in visible.iter().enumerate() {
                let row = idx / SCAN_GRID_COLS;
                let col = idx % SCAN_GRID_COLS;
                let cell_x = CONTENT_X + col as f32 * col_w;
                let cell_y = SCAN_CARD_Y + row as f32 * SCAN_CELL_H;
                let cell_cy = cell_y + SCAN_CELL_H * 0.5;
                let cell_r = rect_f(cell_x + 3.0, cell_y + 3.0, col_w - 6.0, SCAN_CELL_H - 6.0);

                let checked = scan.checked_ids.contains(&app.id);
                let hovered = self.is_hovered(cell_r);
                if hovered {
                    self.surface
                        .fill_rounded_rect(cell_r, 8.0, (1.0, 1.0, 1.0, 0.05));
                }

                // Tactile 15x15 rounded checkbox (+10px)
                let cb_x = cell_x + 10.0;
                let cb_y = cell_cy - 7.5;
                let cb_r = rect_f(cb_x, cb_y, 15.0, 15.0);
                if checked {
                    self.surface.fill_rounded_rect(
                        cb_r,
                        4.0,
                        if hovered { PLATINUM_HOVER } else { PLATINUM_FILL },
                    );
                    self.surface.draw_line(
                        cb_x + 3.5,
                        cb_y + 7.7,
                        cb_x + 6.4,
                        cb_y + 10.6,
                        1.55,
                        OBSIDIAN_INK,
                    );
                    self.surface.draw_line(
                        cb_x + 6.4,
                        cb_y + 10.6,
                        cb_x + 11.6,
                        cb_y + 4.6,
                        1.55,
                        OBSIDIAN_INK,
                    );
                } else {
                    self.surface
                        .fill_rounded_rect(cb_r, 4.0, (0.03, 0.035, 0.05, 0.84));
                    self.surface.stroke_rounded_rect(
                        rect_f(cb_x + 0.5, cb_y + 0.5, 14.0, 14.0),
                        3.5,
                        1.1,
                        (0.85, 0.88, 0.94, if hovered { 0.52 } else { 0.34 }),
                    );
                }

                // 18x18 app icon (+31px) or clean monogram fallback tile
                let icon_r = rect_f(cell_x + 31.0, cell_cy - 9.0, 18.0, 18.0);
                if let Some(bmp) = self.scan_icon_bitmaps.get(&app.id) {
                    self.surface.draw_bitmap_rounded(
                        bmp,
                        icon_r,
                        4.0,
                        if checked { 1.0 } else { 0.55 },
                    );
                } else {
                    self.surface.fill_rounded_rect(
                        icon_r,
                        4.5,
                        (1.0, 1.0, 1.0, if checked { 0.095 } else { 0.045 }),
                    );
                    self.surface.stroke_rounded_rect(
                        rect_f(icon_r.left + 0.5, icon_r.top + 0.5, 17.0, 17.0),
                        4.0,
                        0.8,
                        (1.0, 1.0, 1.0, if checked { 0.14 } else { 0.08 }),
                    );
                    let mono: String = app
                        .name
                        .trim()
                        .chars()
                        .next()
                        .map(|c| c.to_uppercase().to_string())
                        .unwrap_or_else(|| "?".to_string());
                    self.surface.draw_text(
                        &mono,
                        &self.fmt_monogram,
                        icon_r,
                        if checked { TEXT_VALUE } else { TEXT_SECTION },
                    );
                }

                // Right-aligned compact category tag (with clean separation from optional 4px pinned dot)
                let tag_w = 30.0;
                let tag_right = if app.already_pinned {
                    cell_x + col_w - 17.0
                } else {
                    cell_x + col_w - 10.0
                };
                let tag_x = tag_right - tag_w;
                self.surface.draw_text(
                    scan_category_short_tag(app.category),
                    &self.fmt_cat_tag,
                    rect_f(tag_x, cell_y, tag_w, SCAN_CELL_H),
                    scale_alpha(TEXT_CAT_TAG, if checked { 1.0 } else { 0.55 }),
                );

                // Single-line ellipsized app name (+55px, trimmed before tag so they never overlap)
                let name_r = rect_f(
                    cell_x + 55.0,
                    cell_y,
                    (tag_x - 5.0 - (cell_x + 55.0)).max(40.0),
                    SCAN_CELL_H,
                );
                self.surface.draw_text(
                    &app.name,
                    &self.fmt_meta,
                    name_r,
                    if checked { TEXT_PRIMARY } else { TEXT_SECTION },
                );

                // Quiet 4px platinum dot when already pinned (-10px from right edge)
                if app.already_pinned {
                    self.surface.fill_ellipse(
                        cell_x + col_w - 10.0,
                        cell_cy,
                        2.0,
                        2.0,
                        (0.88, 0.90, 0.94, if checked { 0.72 } else { 0.34 }),
                    );
                }

                self.hits.push((
                    cell_r,
                    HitTarget::Action(SettingsAction::ToggleScanApp(app.id.clone())),
                ));
            }
        }

        // Bottom Apply Bar (y: 398..432) + Quiet Status Line (y: 438..456)
        if !visible.is_empty() {
            let checked_ids: Vec<String> = visible
                .iter()
                .filter(|app| scan.checked_ids.contains(&app.id))
                .map(|app| app.id.clone())
                .collect();
            let checked_count = checked_ids.len();
            let apply_enabled = checked_count > 0 && !scan.scanning;
            let apply_dim = if apply_enabled { 1.0 } else { 0.38 };

            // Left: Merge (N) primary brushed-platinum pill (142x34)
            let merge_r = rect_f(CONTENT_X, SCAN_APPLY_Y, SCAN_MERGE_W, SCAN_APPLY_H);
            let merge_hov = apply_enabled && self.is_hovered(merge_r);
            self.surface.fill_rounded_rect(
                merge_r,
                9.0,
                scale_alpha(
                    if merge_hov {
                        PLATINUM_HOVER
                    } else {
                        PLATINUM_FILL
                    },
                    apply_dim,
                ),
            );
            let merge_label = format!("Merge ({})", checked_count);
            self.surface.draw_text(
                &merge_label,
                &self.fmt_btn,
                merge_r,
                scale_alpha(OBSIDIAN_INK, apply_dim),
            );
            if apply_enabled {
                self.hits.push((
                    merge_r,
                    HitTarget::Action(SettingsAction::ApplyScannedApps {
                        ids: checked_ids.clone(),
                        replace: false,
                    }),
                ));
            }

            // Next: Replace secondary raised-glass pill (124x34)
            let replace_r = rect_f(
                CONTENT_X + SCAN_MERGE_W + 8.0,
                SCAN_APPLY_Y,
                SCAN_REPLACE_W,
                SCAN_APPLY_H,
            );
            let replace_hov = apply_enabled && self.is_hovered(replace_r);
            self.surface.fill_rounded_rect(
                replace_r,
                9.0,
                scale_alpha(
                    if replace_hov {
                        (1.0, 1.0, 1.0, 0.12)
                    } else {
                        (1.0, 1.0, 1.0, 0.065)
                    },
                    apply_dim,
                ),
            );
            self.surface.stroke_rounded_rect(
                rect_f(
                    replace_r.left + 0.5,
                    replace_r.top + 0.5,
                    SCAN_REPLACE_W - 1.0,
                    SCAN_APPLY_H - 1.0,
                ),
                8.5,
                1.0,
                scale_alpha(
                    if replace_hov {
                        (1.0, 1.0, 1.0, 0.20)
                    } else {
                        (1.0, 1.0, 1.0, 0.11)
                    },
                    apply_dim,
                ),
            );
            self.surface.draw_text(
                "Replace",
                &self.fmt_btn,
                replace_r,
                scale_alpha(if replace_hov { TEXT_HERO } else { TEXT_PRIMARY }, apply_dim),
            );
            if apply_enabled {
                self.hits.push((
                    replace_r,
                    HitTarget::Action(SettingsAction::ApplyScannedApps {
                        ids: checked_ids,
                        replace: true,
                    }),
                ));
            }

            if let Some(note) = scan.status_note.filter(|s| !s.trim().is_empty()) {
                self.surface.draw_text(
                    note,
                    &self.fmt_meta,
                    rect_f(CONTENT_X + 2.0, SCAN_STATUS_Y, CONTENT_W - 4.0, SCAN_STATUS_H),
                    TEXT_STATUS_NOTE,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_general_tab(
        &mut self,
        cfg: &AppConfig,
        startup_enabled: bool,
        ai_blur_enabled: bool,
        intercept_win_key: bool,
        intercept_win_r: bool,
        intercept_win_a: bool,
        global_shortcuts_enabled: bool,
        spotlight_hotkey: SpotlightHotkey,
        auto_check_updates: bool,
        update_status: &UpdateStatus,
    ) {
        let tokens = ThemeTokens::from_config(cfg);
        let geom = general_tab_geometry();

        // Brand summary card (y: 60..106, h = 46px)
        let brand_card = rect_f(CONTENT_X, PREVIEW_Y, CONTENT_W, GENERAL_BRAND_H);
        self.draw_card(cfg, brand_card);

        if let Some(bmp) = &self.icon_general {
            self.surface.draw_bitmap(
                bmp,
                rect_f(CONTENT_X + 12.0, PREVIEW_Y + 6.0, 34.0, 34.0),
                1.0,
            );
        }
        self.surface.draw_text_themed(
            cfg,
            "ChalzDock",
            &self.fmt_brand,
            rect_f(CONTENT_X + 56.0, PREVIEW_Y + 5.0, 260.0, 19.0),
            tokens.text_primary,
        );
        self.surface.draw_text_themed(
            cfg,
            "Native Desktop Dock & Dynamic Island",
            &self.fmt_meta,
            rect_f(CONTENT_X + 56.0, PREVIEW_Y + 24.0, 286.0, 16.0),
            tokens.text_secondary,
        );

        // True crate version badge from Cargo.toml
        let ver_badge = rect_f(
            CONTENT_X + CONTENT_W - 60.0,
            PREVIEW_Y + 13.0,
            48.0,
            20.0,
        );
        self.surface
            .fill_rounded_rect(ver_badge, 6.0, (1.0, 1.0, 1.0, 0.065));
        self.surface
            .stroke_rounded_rect(ver_badge, 6.0, 0.8, (1.0, 1.0, 1.0, 0.08));
        self.surface.draw_text_themed(
            cfg,
            concat!("v", env!("CARGO_PKG_VERSION")),
            &self.fmt_stage_tag,
            ver_badge,
            tokens.text_secondary,
        );

        // SYSTEM card (y: 132..190, 2 x 29px)
        self.draw_section_label(cfg, "SYSTEM", geom.sys_label_y);
        self.draw_card(
            cfg,
            rect_f(CONTENT_X, geom.sys_card_y, CONTENT_W, 2.0 * GENERAL_ROW_H),
        );
        self.draw_paired_toggle_row(
            cfg,
            geom.sys_card_y,
            GENERAL_ROW_H,
            (
                RowIcon::Startup,
                "Startup",
                startup_enabled,
                SettingsAction::ToggleStartWithWindows,
            ),
            (
                RowIcon::Update,
                "Auto Updates",
                auto_check_updates,
                SettingsAction::ToggleAutoCheckUpdates,
            ),
        );
        self.draw_row_divider(cfg, geom.sys_card_y + GENERAL_ROW_H);
        self.draw_toggle_row(
            cfg,
            geom.sys_card_y + GENERAL_ROW_H,
            GENERAL_ROW_H,
            RowIcon::AiBlur,
            "Hide AI Email & Plan",
            ai_blur_enabled,
            SettingsAction::ToggleAiBlur,
        );

        // SHORTCUTS card (y: 216..303, 3 x 29px)
        self.draw_section_label(cfg, "SHORTCUTS", geom.shortcuts_label_y);
        self.draw_card(
            cfg,
            rect_f(
                CONTENT_X,
                geom.shortcuts_card_y,
                CONTENT_W,
                3.0 * GENERAL_ROW_H,
            ),
        );
        self.draw_paired_toggle_row(
            cfg,
            geom.shortcuts_card_y,
            GENERAL_ROW_H,
            (
                RowIcon::WinKey,
                "Win Key",
                intercept_win_key,
                SettingsAction::ToggleInterceptWinKey,
            ),
            (
                RowIcon::Run,
                "Win+R Run",
                intercept_win_r,
                SettingsAction::ToggleInterceptWinR,
            ),
        );
        self.draw_row_divider(cfg, geom.shortcuts_card_y + GENERAL_ROW_H);
        self.draw_paired_toggle_row(
            cfg,
            geom.shortcuts_card_y + GENERAL_ROW_H,
            GENERAL_ROW_H,
            (
                RowIcon::ControlCenter,
                "Win+A Control",
                intercept_win_a,
                SettingsAction::SetInterceptWinA(!intercept_win_a),
            ),
            (
                RowIcon::Shortcut,
                "Global Hotkeys",
                global_shortcuts_enabled,
                SettingsAction::SetGlobalShortcuts(!global_shortcuts_enabled),
            ),
        );
        self.draw_row_divider(cfg, geom.shortcuts_card_y + 2.0 * GENERAL_ROW_H);
        self.draw_spotlight_hotkey_row(
            cfg,
            geom.shortcuts_card_y + 2.0 * GENERAL_ROW_H,
            GENERAL_ROW_H,
            spotlight_hotkey,
        );

        // 2-column monochrome shortcut legend strip (5 rows within GENERAL_LEGEND_H = 96px)
        self.draw_shortcut_legend_strip(
            cfg,
            geom.legend_card_y,
            intercept_win_a,
            global_shortcuts_enabled,
        );

        // MAINTENANCE bar (y: 427..461, h = 34px) — Updates status + icon-only Refresh / Reset / Quit
        self.draw_section_label(cfg, "MAINTENANCE", geom.maint_label_y);
        self.draw_card(
            cfg,
            rect_f(CONTENT_X, geom.maint_card_y, CONTENT_W, GENERAL_MAINT_H),
        );
        self.draw_updates_row(cfg, geom.maint_card_y, GENERAL_MAINT_H, update_status);
    }

    fn draw_shortcut_legend_strip(
        &self,
        cfg: &AppConfig,
        card_y: f32,
        intercept_win_a: bool,
        global_shortcuts_enabled: bool,
    ) {
        let tokens = ThemeTokens::from_config(cfg);
        let card = rect_f(CONTENT_X, card_y, CONTENT_W, GENERAL_LEGEND_H);
        let bg = if tokens.is_liquid {
            (0.03, 0.036, 0.048, 0.34)
        } else {
            STAGE_FILL
        };
        let border = if tokens.is_liquid {
            (1.0, 1.0, 1.0, 0.14)
        } else {
            CARD_BORDER
        };
        self.surface.fill_rounded_rect(card, CARD_RADIUS, bg);
        self.surface.stroke_rounded_rect(
            rect_f(
                card.left + 0.5,
                card.top + 0.5,
                CONTENT_W - 1.0,
                GENERAL_LEGEND_H - 1.0,
            ),
            CARD_RADIUS - 0.5,
            1.0,
            border,
        );

        let mid_x = CONTENT_X + CONTENT_W * 0.5;
        let div_col = if tokens.is_liquid {
            tokens.divider
        } else {
            ROW_DIVIDER
        };
        self.surface.draw_line(
            mid_x,
            card_y + 7.0,
            mid_x,
            card_y + GENERAL_LEGEND_H - 7.0,
            1.0,
            div_col,
        );

        let pad_y = 3.0;
        let row_h = (GENERAL_LEGEND_H - pad_y * 2.0) / 5.0; // 18.0
        for r in 1..5 {
            let ry = card_y + pad_y + r as f32 * row_h;
            self.surface.draw_line(
                CONTENT_X + 10.0,
                ry,
                mid_x - 8.0,
                ry,
                1.0,
                div_col,
            );
            self.surface.draw_line(
                mid_x + 8.0,
                ry,
                CONTENT_X + CONTENT_W - 10.0,
                ry,
                1.0,
                div_col,
            );
        }

        let draw_keycap = |x: f32, y: f32, w: f32, h: f32, text: &str, active: bool| {
            let dim = if active { 1.0 } else { 0.45 };
            let r = rect_f(x, y, w, h);
            self.surface.fill_rounded_rect(
                r,
                4.5,
                scale_alpha(
                    (1.0, 1.0, 1.0, if tokens.is_liquid { 0.12 } else { 0.075 }),
                    dim,
                ),
            );
            self.surface.stroke_rounded_rect(
                r,
                4.5,
                0.8,
                scale_alpha(
                    (1.0, 1.0, 1.0, if tokens.is_liquid { 0.22 } else { 0.13 }),
                    dim,
                ),
            );
            self.surface.draw_text(
                text,
                &self.fmt_monogram,
                r,
                scale_alpha(TEXT_VALUE, dim),
            );
        };

        let entries = shortcut_legend_entries(intercept_win_a, global_shortcuts_enabled);

        let half_w = CONTENT_W * 0.5;
        let cap_h = 15.0;
        for entry in entries {
            let cell_left = if entry.col == 0 { CONTENT_X } else { mid_x };
            let cell_right = cell_left + half_w;
            let ry = card_y + pad_y + entry.row as f32 * row_h;
            let cap_y = ry + (row_h - cap_h) * 0.5;
            let any_active = entry.caps.iter().any(|(_, _, a)| *a);
            self.surface.draw_text_themed(
                cfg,
                entry.label,
                &self.fmt_meta,
                rect_f(cell_left + 10.0, ry, 62.0, row_h),
                scale_alpha(
                    if tokens.is_liquid {
                        tokens.text_secondary
                    } else {
                        TEXT_MUTED
                    },
                    if any_active { 1.0 } else { 0.55 },
                ),
            );
            let mut rx = cell_right - 10.0;
            for &(key_text, key_w, active) in entry.caps.iter().rev() {
                rx -= key_w;
                draw_keycap(rx, cap_y, key_w, cap_h, key_text, active);
                rx -= 4.0;
            }
        }
    }

    fn draw_spotlight_hotkey_row(
        &mut self,
        cfg: &AppConfig,
        y: f32,
        h: f32,
        active_hotkey: SpotlightHotkey,
    ) {
        let tokens = ThemeTokens::from_config(cfg);
        let cy = y + h * 0.5;
        self.draw_row_icon(
            RowIcon::Shortcut,
            CONTENT_X + 14.0,
            cy - 7.5,
            if tokens.is_liquid {
                tokens.text_secondary
            } else {
                ICON_GLYPH
            },
        );
        self.surface.draw_text_themed(
            cfg,
            "Spotlight",
            &self.fmt_label,
            rect_f(CONTENT_X + 38.0, y, 160.0, h),
            tokens.text_primary,
        );

        let trough_w = 166.0;
        let trough_h = (h - 6.0).clamp(20.0, 24.0);
        let trough_x = CONTENT_X + CONTENT_W - 14.0 - trough_w;
        let trough_y = cy - trough_h * 0.5;
        let trough = rect_f(trough_x, trough_y, trough_w, trough_h);

        let options = [
            ("Alt+Space", SettingsAction::SetSpotlightHotkey(SpotlightHotkey::AltSpace)),
            ("Ctrl+Space", SettingsAction::SetSpotlightHotkey(SpotlightHotkey::CtrlSpace)),
        ];
        let selected_idx = match active_hotkey {
            SpotlightHotkey::AltSpace => Some(0),
            SpotlightHotkey::CtrlSpace => Some(1),
        };

        self.draw_segmented_control(
            cfg,
            SegmentedKind::SpotlightHotkey,
            trough,
            7.5,
            2.5,
            2.0,
            &options,
            selected_idx,
            true,
            1.0,
        );
    }

    fn draw_updates_row(&mut self, cfg: &AppConfig, y: f32, h: f32, update_status: &UpdateStatus) {
        let tokens = ThemeTokens::from_config(cfg);
        let cy = y + h * 0.5;
        self.draw_row_icon(
            RowIcon::Update,
            CONTENT_X + 14.0,
            cy - 7.5,
            if tokens.is_liquid {
                tokens.text_secondary
            } else {
                ICON_GLYPH
            },
        );
        self.surface.draw_text_themed(
            cfg,
            "Updates",
            &self.fmt_label,
            rect_f(CONTENT_X + 38.0, y, 76.0, h),
            tokens.text_primary,
        );

        let (status_text, status_col, btn_action, is_available) = match update_status {
            UpdateStatus::Idle => ("Ready", TEXT_MUTED, Some(SettingsAction::CheckForUpdates), false),
            UpdateStatus::Checking => ("Checking…", TEXT_MUTED, None, false),
            UpdateStatus::UpToDate => ("Up to date", TEXT_MUTED, Some(SettingsAction::CheckForUpdates), false),
            UpdateStatus::Available(info) => (
                info.tag.as_str(),
                (0.95, 0.97, 1.0, 1.0),
                Some(SettingsAction::OpenUpdateRelease(info.url.clone())),
                true,
            ),
            UpdateStatus::Downloading(_) => ("Downloading…", (0.68, 0.85, 0.98, 1.0), None, false),
            UpdateStatus::Installing(_) => ("Restarting…", (0.68, 0.85, 0.98, 1.0), None, false),
            UpdateStatus::Error(_) => (
                "Check failed",
                (0.96, 0.55, 0.55, 0.95),
                Some(SettingsAction::CheckForUpdates),
                false,
            ),
        };
        let display_status = match update_status {
            UpdateStatus::Available(info) => format!("Update {} ready", info.tag),
            UpdateStatus::Downloading(tag) => format!("Downloading {tag}…"),
            UpdateStatus::Installing(tag) => format!("Restarting to {tag}…"),
            _ => status_text.to_string(),
        };
        self.surface.draw_text(
            &display_status,
            &self.fmt_meta,
            rect_f(CONTENT_X + 114.0, y, 200.0, h),
            status_col,
        );

        // Right-aligned icon-only action buttons (Refresh/Update, Reset, Quit — DESIGN.md rule #2)
        let (update_r, reset_r, quit_r) = general_maint_button_rects(y, h);

        let upd_hov = btn_action.is_some() && self.is_hovered(update_r);
        let (upd_fill, upd_border, upd_fg) = if is_available {
            if upd_hov {
                (PLATINUM_HOVER, PLATINUM_HOVER, OBSIDIAN_INK)
            } else {
                (PLATINUM_FILL, PLATINUM_FILL, OBSIDIAN_INK)
            }
        } else if btn_action.is_none() {
            (
                (1.0, 1.0, 1.0, 0.03),
                (1.0, 1.0, 1.0, 0.06),
                scale_alpha(TEXT_MUTED, 0.45),
            )
        } else if upd_hov {
            ((1.0, 1.0, 1.0, 0.14), (1.0, 1.0, 1.0, 0.22), TEXT_HERO)
        } else {
            ((1.0, 1.0, 1.0, 0.07), (1.0, 1.0, 1.0, 0.12), TEXT_MUTED)
        };
        self.surface.fill_rounded_rect(update_r, 6.5, upd_fill);
        self.surface
            .stroke_rounded_rect(update_r, 6.5, 0.9, upd_border);
        self.draw_row_icon(
            RowIcon::Update,
            (update_r.left + update_r.right) * 0.5 - 7.5,
            (update_r.top + update_r.bottom) * 0.5 - 7.5,
            upd_fg,
        );
        if let Some(act) = btn_action {
            self.hits.push((update_r, HitTarget::Action(act)));
        }

        for (btn_r, icon, danger, act) in [
            (reset_r, RowIcon::Reset, false, SettingsAction::ResetDefaults),
            (quit_r, RowIcon::Quit, true, SettingsAction::ExitChalzDock),
        ] {
            let hov = self.is_hovered(btn_r);
            let (fill, border, fg) = if danger && hov {
                (
                    (0.88, 0.24, 0.30, 0.26),
                    (0.96, 0.44, 0.50, 0.48),
                    (1.0, 0.88, 0.90, 1.0),
                )
            } else if hov {
                (
                    (1.0, 1.0, 1.0, if tokens.is_liquid { 0.18 } else { 0.12 }),
                    (1.0, 1.0, 1.0, if tokens.is_liquid { 0.30 } else { 0.18 }),
                    TEXT_HERO,
                )
            } else {
                (
                    (1.0, 1.0, 1.0, if tokens.is_liquid { 0.10 } else { 0.06 }),
                    (1.0, 1.0, 1.0, if tokens.is_liquid { 0.18 } else { 0.10 }),
                    tokens.text_secondary,
                )
            };
            self.surface.fill_rounded_rect(btn_r, 6.5, fill);
            self.surface.stroke_rounded_rect(btn_r, 6.5, 0.9, border);
            self.draw_row_icon(
                icon,
                (btn_r.left + btn_r.right) * 0.5 - 7.5,
                (btn_r.top + btn_r.bottom) * 0.5 - 7.5,
                fg,
            );
            self.hits.push((btn_r, HitTarget::Action(act)));
        }
    }

    // -------------------------------------------------------------------------
    // Reusable Precision Controls
    // -------------------------------------------------------------------------

    fn draw_section_label(&self, cfg: &AppConfig, title: &str, y: f32) {
        let tokens = ThemeTokens::from_config(cfg);
        self.surface.draw_text_themed(
            cfg,
            title,
            &self.fmt_section,
            rect_f(CONTENT_X + 4.0, y, CONTENT_W - 8.0, SECTION_LABEL_H),
            if tokens.is_liquid {
                tokens.text_secondary
            } else {
                TEXT_SECTION
            },
        );
    }

    fn draw_card(&self, cfg: &AppConfig, rect: D2D_RECT_F) {
        self.surface.draw_themed_card(cfg, rect, CARD_RADIUS, false);
    }

    fn draw_row_divider(&self, cfg: &AppConfig, y: f32) {
        self.surface.draw_line(
            CONTENT_X + 14.0,
            y,
            CONTENT_X + CONTENT_W - 14.0,
            y,
            1.0,
            if cfg.is_liquid_glass() {
                (1.0, 1.0, 1.0, 0.11)
            } else {
                ROW_DIVIDER
            },
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_slider_row(
        &mut self,
        cfg: &AppConfig,
        y: f32,
        h: f32,
        icon: RowIcon,
        label: &str,
        kind: SliderKind,
        value: f32,
        value_text: &str,
        enabled: bool,
        alpha_mul: f32,
    ) {
        let tokens = ThemeTokens::from_config(cfg);
        let cy = y + h * 0.5;
        let fg = scale_alpha(tokens.text_primary, alpha_mul);
        let icon_col = scale_alpha(
            if tokens.is_liquid {
                tokens.text_secondary
            } else {
                ICON_GLYPH
            },
            alpha_mul,
        );
        self.draw_row_icon(icon, CONTENT_X + 14.0, cy - 7.5, icon_col);
        self.surface.draw_text_themed(
            cfg,
            label,
            &self.fmt_label,
            rect_f(CONTENT_X + 38.0, y, 120.0, h),
            fg,
        );

        let track = rect_f(
            SLIDER_TRACK_X,
            cy - SLIDER_TRACK_H * 0.5,
            SLIDER_TRACK_W,
            SLIDER_TRACK_H,
        );
        let hit = rect_f(
            track.left - 8.0,
            cy - 14.0,
            SLIDER_TRACK_W + 16.0,
            28.0,
        );
        let frac = kind.value_to_frac(value);
        let active_drag = self.dragging_slider == Some(kind);
        let hovered = enabled && (active_drag || self.is_hovered(hit));

        let anim = self
            .slider_anims
            .entry(kind)
            .or_insert_with(|| SliderAnimState {
                pos: Spring::liquid_thumb(frac),
                lens_open: Spring::liquid_morph(0.0),
            });
        anim.pos.target = frac;
        anim.lens_open.target = if active_drag { 1.0 } else { 0.0 };
        let vis_frac = anim.pos.value.clamp(0.0, 1.0);
        let lens_open = anim.lens_open.value.clamp(0.0, 1.0);
        let vel_px = anim.pos.velocity * SLIDER_TRACK_W;

        // Clean 5px monochrome obsidian/platinum slider track
        let track_r = SLIDER_TRACK_H * 0.5;
        self.surface.fill_rounded_rect(
            track,
            track_r,
            scale_alpha(tokens.recessed_well, if enabled { 1.0 } else { 0.65 }),
        );
        self.surface.stroke_rounded_rect(
            track,
            track_r,
            0.9,
            (
                1.0,
                1.0,
                1.0,
                if enabled {
                    0.14 + lens_open * 0.14
                } else {
                    0.07
                },
            ),
        );

        // Luminous brushed-platinum (#E4E4E7) active fill tracking spring position
        let fill_w = (vis_frac * SLIDER_TRACK_W).clamp(0.0, SLIDER_TRACK_W);
        if fill_w > 0.5 {
            let fill_col = if hovered {
                scale_alpha(PLATINUM_HOVER, alpha_mul)
            } else {
                scale_alpha(PLATINUM_TRACK_FILL, alpha_mul)
            };
            self.surface.fill_rounded_rect(
                rect_f(track.left, track.top, fill_w.max(SLIDER_TRACK_H), SLIDER_TRACK_H),
                track_r,
                fill_col,
            );
        }

        // Right-aligned tabular value badge pill (50x22px) drawn before the refracting lens so a dragged lens floats cleanly above it
        let pill_r = rect_f(
            CONTENT_X + CONTENT_W - 14.0 - VALUE_PILL_W,
            cy - VALUE_PILL_H * 0.5,
            VALUE_PILL_W,
            VALUE_PILL_H,
        );
        self.surface.fill_rounded_rect(
            pill_r,
            6.0,
            (
                1.0,
                1.0,
                1.0,
                if active_drag {
                    0.14
                } else if tokens.is_liquid {
                    0.10
                } else {
                    0.075
                } * alpha_mul,
            ),
        );
        self.surface.stroke_rounded_rect(
            pill_r,
            6.0,
            0.8,
            (
                1.0,
                1.0,
                1.0,
                (if tokens.is_liquid { 0.16 } else { 0.08 }) * alpha_mul,
            ),
        );
        self.surface.draw_text_themed(
            cfg,
            value_text,
            &self.fmt_value,
            pill_r,
            scale_alpha(tokens.text_primary, alpha_mul),
        );

        // liquidglass.onemorethink.dev RangeSlider thumb:
        // At rest: compact luminous white/platinum stadium pill (24x14px, r = 7px) with grounded micro-shadow.
        // While held/dragged: expands into a 44x24px + velocity squash/stretch refracting Liquid Glass lens over the live track.
        let knob_cx = track.left + vis_frac * SLIDER_TRACK_W;
        let rest_alpha = (1.0 - lens_open).powf(1.35) * alpha_mul;
        if rest_alpha > 0.01 {
            let rest_w = 24.0 + lens_open * 10.0;
            let rest_h = 14.0 + lens_open * 5.0;
            let rest_r = rest_h * 0.5;
            let rest_rect = rect_f(knob_cx - rest_w * 0.5, cy - rest_h * 0.5, rest_w, rest_h);

            // Grounded micro-shadow beneath the stadium pill
            self.surface.fill_rounded_rect(
                rect_f(
                    rest_rect.left - 1.2,
                    rest_rect.top + 1.2,
                    rest_w + 2.4,
                    rest_h + 1.4,
                ),
                rest_r + 1.0,
                (0.0, 0.0, 0.02, 0.24 * rest_alpha),
            );
            self.surface.fill_rounded_rect(
                rect_f(
                    rest_rect.left - 0.5,
                    rest_rect.top + 0.6,
                    rest_w + 1.0,
                    rest_h + 0.6,
                ),
                rest_r + 0.4,
                (0.0, 0.0, 0.02, 0.34 * rest_alpha),
            );
            let pill_fill = if hovered {
                (0.99, 0.995, 1.0, 0.99 * rest_alpha)
            } else {
                (0.95, 0.96, 0.98, 0.98 * rest_alpha)
            };
            self.surface.fill_rounded_rect(rest_rect, rest_r, pill_fill);
            self.surface.stroke_rounded_rect(
                rect_f(
                    rest_rect.left + 0.45,
                    rest_rect.top + 0.45,
                    rest_w - 0.9,
                    rest_h - 0.9,
                ),
                (rest_r - 0.45).max(0.0),
                0.85,
                (1.0, 1.0, 1.0, 0.52 * rest_alpha),
            );
        }
        if lens_open > 0.01 {
            let (lens_rect, lens_r) = slider_thumb_lens_rect(knob_cx, cy, lens_open, vel_px);
            self.surface.draw_liquid_lens_over_surface(
                cfg,
                LiquidDropletParams {
                    rect: lens_rect,
                    radius: lens_r,
                    opacity: lens_open * alpha_mul,
                    accent_rgb: (0.86, 0.90, 0.96),
                    accent_strength: 0.30,
                    sheer_center: 1.0,
                },
            );
        }

        if enabled {
            self.sliders.push(SliderHit { kind, track, hit });
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_toggle_row(
        &mut self,
        cfg: &AppConfig,
        y: f32,
        h: f32,
        icon: RowIcon,
        label: &'static str,
        on: bool,
        action: SettingsAction,
    ) {
        self.draw_toggle_row_state(cfg, y, h, icon, label, on, true, action);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_toggle_row_state(
        &mut self,
        cfg: &AppConfig,
        y: f32,
        h: f32,
        icon: RowIcon,
        label: &'static str,
        on: bool,
        enabled: bool,
        action: SettingsAction,
    ) {
        let tokens = ThemeTokens::from_config(cfg);
        let dim = if enabled { 1.0 } else { 0.38 };
        let row_r = rect_f(CONTENT_X + 3.0, y + 3.0, CONTENT_W - 6.0, h - 6.0);
        if enabled && self.is_hovered(row_r) {
            self.surface
                .fill_rounded_rect(row_r, 8.5, (1.0, 1.0, 1.0, if tokens.is_liquid { 0.10 } else { 0.045 }));
        }

        let cy = y + h * 0.5;
        self.draw_row_icon(
            icon,
            CONTENT_X + 14.0,
            cy - 7.5,
            scale_alpha(
                if tokens.is_liquid {
                    tokens.text_secondary
                } else {
                    ICON_GLYPH
                },
                dim,
            ),
        );
        self.surface.draw_text_themed(
            cfg,
            label,
            &self.fmt_label,
            rect_f(CONTENT_X + 38.0, y, 250.0, h),
            scale_alpha(tokens.text_primary, dim),
        );

        self.draw_pill_switch(cfg, label, CONTENT_X + CONTENT_W - 14.0 - 36.0, cy - 10.0, on, dim);
        if enabled {
            self.hits.push((row_r, HitTarget::Toggle { key: label, action }));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_segmented_control(
        &mut self,
        cfg: &AppConfig,
        kind: SegmentedKind,
        trough: D2D_RECT_F,
        trough_radius: f32,
        pad: f32,
        seg_gap: f32,
        options: &[(&str, SettingsAction)],
        selected_idx: Option<usize>,
        interactive: bool,
        dim: f32,
    ) {
        if options.is_empty() {
            return;
        }
        let tokens = ThemeTokens::from_config(cfg);
        let trough_w = trough.right - trough.left;
        let trough_h = trough.bottom - trough.top;

        self.surface.fill_rounded_rect(
            trough,
            trough_radius,
            scale_alpha(tokens.recessed_well, if interactive { 1.0 } else { 0.65 }),
        );
        self.surface.stroke_rounded_rect(
            rect_f(trough.left + 0.5, trough.top + 0.5, trough_w - 1.0, trough_h - 1.0),
            (trough_radius - 0.5).max(0.0),
            1.0,
            scale_alpha(tokens.recessed_rim, dim),
        );

        let count = options.len();
        let seg_w = (trough_w - pad * 2.0 - seg_gap * count.saturating_sub(1) as f32) / count as f32;
        let seg_h = trough_h - pad * 2.0;
        let seg_r = (seg_h * 0.5).min(5.5);

        let anim = self
            .segmented_anims
            .entry(kind)
            .or_insert_with(|| SegmentedAnimState::new(selected_idx.unwrap_or(0) as f32, selected_idx.is_some()));
        if let Some(idx) = selected_idx {
            let target_f = idx as f32;
            if anim.visible.value < 0.05 && anim.visible.target < 0.5 {
                anim.index.snap(target_f);
            } else if (anim.index.target - target_f).abs() > 0.01 {
                anim.travel.target = 1.0;
            }
            anim.index.target = target_f;
            anim.visible.target = 1.0;
        } else {
            anim.visible.target = 0.0;
        }

        let vis_idx = anim.index.value.clamp(0.0, count.saturating_sub(1) as f32);
        let travel = anim.travel.value.clamp(0.0, 1.0);
        let vis = anim.visible.value.clamp(0.0, 1.0);
        let vel_px = anim.index.velocity * (seg_w + seg_gap);

        // Subtle DarkGlass hover capsule on non-selected segments
        for (idx, _) in options.iter().enumerate() {
            let sr = rect_f(
                trough.left + pad + idx as f32 * (seg_w + seg_gap),
                trough.top + pad,
                seg_w,
                seg_h,
            );
            if interactive && selected_idx != Some(idx) && self.is_hovered(sr) {
                self.surface.draw_glass_button_capsule(
                    cfg,
                    sr,
                    seg_r,
                    GlassButtonStyle::DarkGlass,
                    0.65,
                    0.0,
                    0.55 * dim,
                );
            }
        }

        // Gliding luminous frosted LightGlass active capsule (settles cleanly beneath the active label)
        let capsule_alpha = vis * (1.0 - travel * 0.82) * dim;
        if capsule_alpha > 0.01 {
            let (pill_rect, pill_r) =
                segmented_pill_rect(trough, pad, seg_w, seg_gap, seg_h, vis_idx, travel, vel_px);
            let active_hov = if interactive && self.is_hovered(pill_rect) {
                0.50
            } else {
                0.0
            };
            let active_press = if self.pressed_segmented == Some(kind) {
                0.65
            } else {
                0.0
            };
            self.surface.draw_glass_button_capsule(
                cfg,
                pill_rect,
                pill_r,
                GlassButtonStyle::LightGlass,
                active_hov,
                active_press,
                capsule_alpha,
            );
        }

        // Crisp segment labels & hit targets
        for (idx, (label, action)) in options.iter().enumerate() {
            let sr = rect_f(
                trough.left + pad + idx as f32 * (seg_w + seg_gap),
                trough.top + pad,
                seg_w,
                seg_h,
            );
            let hovered = interactive && self.is_hovered(sr);
            let proximity =
                (1.0 - (idx as f32 - vis_idx).abs()).clamp(0.0, 1.0) * vis * (1.0 - travel * 0.68);
            let idle_fg = if hovered {
                TEXT_HERO
            } else {
                tokens.text_secondary
            };
            let fg = scale_alpha(lerp_rgba(idle_fg, OBSIDIAN_INK, proximity), dim);
            self.surface.draw_text(label, &self.fmt_chip, sr, fg);
            if interactive {
                self.hits.push((
                    sr,
                    HitTarget::Segmented {
                        kind,
                        index: idx,
                        action: action.clone(),
                    },
                ));
            }
        }

        // GlassTabs ("Travel") live crystal lens gliding OVER the labels while traveling or pressed
        let lens_op = travel * vis * dim;
        if lens_op > 0.01 {
            let (lens_rect, lens_r) = segmented_travel_lens_rect(
                trough, pad, seg_w, seg_gap, seg_h, vis_idx, travel, vel_px,
            );
            self.surface.draw_liquid_lens_over_surface(
                cfg,
                LiquidDropletParams {
                    rect: lens_rect,
                    radius: lens_r,
                    opacity: lens_op,
                    accent_rgb: (0.86, 0.90, 0.96),
                    accent_strength: 0.30,
                    sheer_center: 1.0,
                },
            );
        }
    }

    fn draw_pill_switch(
        &mut self,
        cfg: &AppConfig,
        key: &'static str,
        x: f32,
        y: f32,
        on: bool,
        dim: f32,
    ) {
        let target = if on { 1.0 } else { 0.0 };
        let is_pressed = self.pressed_toggle == Some(key);
        let anim = self.toggle_anims.entry(key).or_insert_with(|| ToggleAnimState {
            pos: Spring::liquid_thumb(target),
            morph: Spring::liquid_morph(0.0),
        });
        if (anim.pos.target - target).abs() > 0.5 || is_pressed {
            anim.morph.target = 1.0;
        }
        anim.pos.target = target;

        let t = anim.pos.value.clamp(0.0, 1.0);
        let morph = anim.morph.value.clamp(0.0, 1.0);
        let vel_px = anim.pos.velocity * 13.0;

        // 36x20px obsidian/brushed-platinum capsule track with subtle organic swell while pressed/transitioning
        let swell = morph * 1.2;
        let pill = rect_f(x - swell * 0.5, y - swell * 0.5, 36.0 + swell, 20.0 + swell);
        let pill_r = (20.0 + swell) * 0.5;

        // Monochrome obsidian (OFF) -> brushed platinum-titanium (ON) — never loud neon green/cyan (DESIGN.md)
        let track_col = lerp_rgba((0.045, 0.050, 0.068, 0.84), (0.62, 0.65, 0.71, 0.94), t);
        self.surface
            .fill_rounded_rect(pill, pill_r, scale_alpha(track_col, dim));
        if t > 0.02 {
            // Subtle brushed-platinum top specular lip on active track
            self.surface.draw_line(
                pill.left + pill_r * 0.75,
                pill.top + 1.2,
                pill.right - pill_r * 0.75,
                pill.top + 1.2,
                0.85,
                scale_alpha((1.0, 1.0, 1.0, 0.28 * t), dim),
            );
        }
        let border_a = 0.26 + t * 0.18 + morph * 0.18;
        self.surface.stroke_rounded_rect(
            rect_f(
                pill.left + 0.45,
                pill.top + 0.45,
                (pill.right - pill.left) - 0.9,
                (pill.bottom - pill.top) - 0.9,
            ),
            (pill_r - 0.45).max(0.0),
            1.0,
            scale_alpha((0.88, 0.91, 0.96, border_a), dim),
        );

        // liquidglass.onemorethink.dev GlassSwitch knob:
        // At rest: crisp luminous white/platinum stadium pill (17x14px, r = 7px) with grounded micro-shadow.
        // Pressed / transitioning: expands into a clear refracting glass crystal droplet via draw_liquid_lens_over_surface.
        let knob_cx = x + 11.5 + t * 13.0;
        let knob_cy = y + 10.0;
        let pill_alpha = (1.0 - morph).powf(1.35) * dim;
        if pill_alpha > 0.01 {
            let kw = 17.0 + morph * 4.0;
            let kh = 14.0 + morph * 2.0;
            let kr = kh * 0.5;
            let knob_rect = rect_f(knob_cx - kw * 0.5, knob_cy - kh * 0.5, kw, kh);

            // Grounded micro-shadow beneath switch pill knob
            self.surface.fill_rounded_rect(
                rect_f(
                    knob_rect.left - 0.6,
                    knob_rect.top + 0.9,
                    kw + 1.2,
                    kh + 0.8,
                ),
                kr + 0.5,
                (0.02, 0.025, 0.04, (0.34 + 0.12 * t) * pill_alpha),
            );
            let knob_col = lerp_rgba((0.80, 0.83, 0.88, 0.96), (0.99, 0.995, 1.0, 0.99), t);
            self.surface
                .fill_rounded_rect(knob_rect, kr, scale_alpha(knob_col, pill_alpha));
            self.surface.stroke_rounded_rect(
                rect_f(
                    knob_rect.left + 0.4,
                    knob_rect.top + 0.4,
                    kw - 0.8,
                    kh - 0.8,
                ),
                (kr - 0.4).max(0.0),
                0.8,
                (1.0, 1.0, 1.0, 0.45 * pill_alpha),
            );
        }
        if morph > 0.01 {
            let (drop_rect, drop_r) = switch_knob_lens_rect(knob_cx, knob_cy, morph, vel_px);
            self.surface.draw_liquid_lens_over_surface(
                cfg,
                LiquidDropletParams {
                    rect: drop_rect,
                    radius: drop_r,
                    opacity: morph * dim,
                    accent_rgb: (0.86, 0.90, 0.96),
                    accent_strength: 0.30,
                    sheer_center: 1.0,
                },
            );
        }
    }

    fn is_hovered(&self, rect: D2D_RECT_F) -> bool {
        self.mouse_pos
            .map(|(mx, my)| point_in_rect(mx, my, rect))
            .unwrap_or(false)
    }

    // -------------------------------------------------------------------------
    // Crisp Single-Weight Monochrome Row Glyphs (15x15)
    // -------------------------------------------------------------------------

    fn draw_row_icon(&self, icon: RowIcon, x: f32, y: f32, col: (f32, f32, f32, f32)) {
        match icon {
            RowIcon::Position => {
                self.surface.stroke_rounded_rect(
                    rect_f(x + 1.5, y + 2.2, 12.0, 10.6),
                    2.2,
                    1.3,
                    col,
                );
                self.surface
                    .fill_rounded_rect(rect_f(x + 3.8, y + 9.6, 7.4, 1.8), 0.9, col);
            }
            RowIcon::Height => {
                self.surface
                    .draw_line(x + 7.5, y + 1.8, x + 7.5, y + 13.2, 1.35, col);
                self.surface
                    .draw_line(x + 4.7, y + 4.3, x + 7.5, y + 1.8, 1.35, col);
                self.surface
                    .draw_line(x + 10.3, y + 4.3, x + 7.5, y + 1.8, 1.35, col);
                self.surface
                    .draw_line(x + 4.7, y + 10.7, x + 7.5, y + 13.2, 1.35, col);
                self.surface
                    .draw_line(x + 10.3, y + 10.7, x + 7.5, y + 13.2, 1.35, col);
            }
            RowIcon::Radius => {
                self.surface
                    .draw_arc(x + 10.5, y + 10.5, 7.0, 180.0, 90.0, 1.4, col);
                self.surface
                    .draw_line(x + 3.5, y + 10.5, x + 3.5, y + 13.2, 1.4, col);
                self.surface
                    .draw_line(x + 10.5, y + 3.5, x + 13.2, y + 3.5, 1.4, col);
            }
            RowIcon::Gap => {
                self.surface
                    .draw_line(x + 1.8, y + 12.8, x + 13.2, y + 12.8, 1.35, col);
                self.surface.stroke_rounded_rect(
                    rect_f(x + 2.8, y + 2.8, 9.4, 5.6),
                    2.0,
                    1.3,
                    col,
                );
            }
            RowIcon::Opacity => {
                self.surface
                    .stroke_ellipse(x + 7.5, y + 7.5, 5.2, 5.2, 1.35, col);
                self.surface
                    .draw_arc(x + 7.5, y + 7.5, 3.1, -90.0, 180.0, 2.0, col);
            }
            RowIcon::Magnify => {
                self.surface
                    .stroke_ellipse(x + 6.5, y + 6.5, 4.3, 4.3, 1.35, col);
                self.surface
                    .draw_line(x + 9.7, y + 9.7, x + 13.2, y + 13.2, 1.5, col);
            }
            RowIcon::Zoom => {
                self.surface
                    .stroke_ellipse(x + 6.5, y + 6.5, 4.3, 4.3, 1.35, col);
                self.surface
                    .draw_line(x + 4.8, y + 6.5, x + 8.2, y + 6.5, 1.25, col);
                self.surface
                    .draw_line(x + 6.5, y + 4.8, x + 6.5, y + 8.2, 1.25, col);
                self.surface
                    .draw_line(x + 9.7, y + 9.7, x + 13.2, y + 13.2, 1.5, col);
            }
            RowIcon::AutoHide => {
                self.surface
                    .draw_line(x + 1.8, y + 12.8, x + 13.2, y + 12.8, 1.4, col);
                self.surface
                    .draw_line(x + 7.5, y + 2.2, x + 7.5, y + 9.8, 1.35, col);
                self.surface
                    .draw_line(x + 4.7, y + 7.0, x + 7.5, y + 9.8, 1.35, col);
                self.surface
                    .draw_line(x + 10.3, y + 7.0, x + 7.5, y + 9.8, 1.35, col);
            }
            RowIcon::Acrylic => {
                self.surface.stroke_rounded_rect(
                    rect_f(x + 1.8, y + 2.2, 8.0, 8.0),
                    2.0,
                    1.3,
                    col,
                );
                self.surface.fill_rounded_rect(
                    rect_f(x + 5.2, y + 5.5, 8.0, 8.0),
                    2.0,
                    (col.0, col.1, col.2, col.3 * 0.22),
                );
                self.surface.stroke_rounded_rect(
                    rect_f(x + 5.2, y + 5.5, 8.0, 8.0),
                    2.0,
                    1.3,
                    col,
                );
            }
            RowIcon::LiveRefract => {
                // Live monitor frame + optical droplet lens inside
                self.surface.stroke_rounded_rect(
                    rect_f(x + 1.6, y + 2.4, 11.8, 8.4),
                    2.0,
                    1.3,
                    col,
                );
                self.surface
                    .draw_line(x + 5.0, y + 13.0, x + 10.0, y + 13.0, 1.35, col);
                self.surface
                    .stroke_ellipse(x + 7.5, y + 6.6, 2.2, 2.2, 1.25, col);
            }
            RowIcon::Refraction => {
                // Convex optical lens + bent light ray
                self.surface
                    .stroke_ellipse(x + 7.5, y + 7.5, 4.6, 5.6, 1.3, col);
                self.surface
                    .draw_line(x + 1.5, y + 5.0, x + 5.2, y + 6.4, 1.25, col);
                self.surface
                    .draw_line(x + 5.2, y + 6.4, x + 9.8, y + 8.6, 1.25, col);
                self.surface
                    .draw_line(x + 9.8, y + 8.6, x + 13.5, y + 10.4, 1.25, col);
            }
            RowIcon::Chromatic => {
                // Prism triangle + split dispersion rays
                self.surface
                    .draw_line(x + 7.5, y + 2.2, x + 2.4, y + 12.2, 1.3, col);
                self.surface
                    .draw_line(x + 7.5, y + 2.2, x + 11.8, y + 12.2, 1.3, col);
                self.surface
                    .draw_line(x + 2.4, y + 12.2, x + 11.8, y + 12.2, 1.3, col);
                self.surface
                    .draw_line(x + 10.2, y + 6.6, x + 13.8, y + 5.0, 1.2, col);
                self.surface
                    .draw_line(x + 10.8, y + 8.6, x + 14.0, y + 8.6, 1.2, col);
                self.surface
                    .draw_line(x + 11.2, y + 10.6, x + 13.8, y + 12.0, 1.2, col);
            }
            RowIcon::Frost => {
                // Optical frost crystal / diffused blur reticle
                self.surface
                    .draw_line(x + 7.5, y + 2.0, x + 7.5, y + 13.0, 1.3, col);
                self.surface
                    .draw_line(x + 2.0, y + 7.5, x + 13.0, y + 7.5, 1.3, col);
                self.surface
                    .draw_line(x + 3.6, y + 3.6, x + 11.4, y + 11.4, 1.25, col);
                self.surface
                    .draw_line(x + 11.4, y + 3.6, x + 3.6, y + 11.4, 1.25, col);
            }
            RowIcon::ShowIsland => {
                self.surface.stroke_rounded_rect(
                    rect_f(x + 1.5, y + 4.6, 12.0, 5.8),
                    2.9,
                    1.35,
                    col,
                );
                self.surface.fill_ellipse(x + 10.4, y + 7.5, 1.25, 1.25, col);
            }
            RowIcon::HideFullscreen => {
                self.surface
                    .draw_line(x + 2.2, y + 5.2, x + 2.2, y + 2.2, 1.35, col);
                self.surface
                    .draw_line(x + 2.2, y + 2.2, x + 5.2, y + 2.2, 1.35, col);
                self.surface
                    .draw_line(x + 9.8, y + 2.2, x + 12.8, y + 2.2, 1.35, col);
                self.surface
                    .draw_line(x + 12.8, y + 2.2, x + 12.8, y + 5.2, 1.35, col);
                self.surface
                    .draw_line(x + 2.2, y + 9.8, x + 2.2, y + 12.8, 1.35, col);
                self.surface
                    .draw_line(x + 2.2, y + 12.8, x + 5.2, y + 12.8, 1.35, col);
                self.surface
                    .draw_line(x + 9.8, y + 12.8, x + 12.8, y + 12.8, 1.35, col);
                self.surface
                    .draw_line(x + 12.8, y + 12.8, x + 12.8, y + 9.8, 1.35, col);
            }
            RowIcon::Notifications => {
                self.surface
                    .draw_line(x + 7.5, y + 1.8, x + 7.5, y + 2.7, 1.35, col);
                self.surface
                    .draw_arc(x + 7.5, y + 6.2, 3.5, 180.0, 180.0, 1.35, col);
                self.surface
                    .draw_line(x + 4.0, y + 6.2, x + 3.0, y + 10.6, 1.35, col);
                self.surface
                    .draw_line(x + 11.0, y + 6.2, x + 12.0, y + 10.6, 1.35, col);
                self.surface
                    .draw_line(x + 2.2, y + 10.6, x + 12.8, y + 10.6, 1.35, col);
                self.surface
                    .draw_arc(x + 7.5, y + 10.8, 1.5, 0.0, 180.0, 1.35, col);
            }
            RowIcon::SuppressToasts => {
                self.surface
                    .draw_arc(x + 7.5, y + 6.2, 3.5, 180.0, 180.0, 1.3, col);
                self.surface
                    .draw_line(x + 4.0, y + 6.2, x + 3.0, y + 10.6, 1.3, col);
                self.surface
                    .draw_line(x + 11.0, y + 6.2, x + 12.0, y + 10.6, 1.3, col);
                self.surface
                    .draw_line(x + 2.2, y + 10.6, x + 12.8, y + 10.6, 1.3, col);
                self.surface
                    .draw_arc(x + 7.5, y + 10.8, 1.5, 0.0, 180.0, 1.3, col);
                self.surface
                    .draw_line(x + 2.4, y + 12.6, x + 12.6, y + 2.4, 1.45, col);
            }
            RowIcon::IslandSize => {
                self.surface
                    .draw_line(x + 2.8, y + 12.2, x + 12.2, y + 2.8, 1.35, col);
                self.surface
                    .draw_line(x + 8.6, y + 2.8, x + 12.2, y + 2.8, 1.35, col);
                self.surface
                    .draw_line(x + 12.2, y + 2.8, x + 12.2, y + 6.4, 1.35, col);
                self.surface
                    .draw_line(x + 2.8, y + 8.6, x + 2.8, y + 12.2, 1.35, col);
                self.surface
                    .draw_line(x + 2.8, y + 12.2, x + 6.4, y + 12.2, 1.35, col);
            }
            RowIcon::Presets => {
                self.surface.stroke_rounded_rect(
                    rect_f(x + 1.5, y + 4.5, 12.0, 6.0),
                    2.5,
                    1.3,
                    col,
                );
                self.surface
                    .draw_line(x + 5.5, y + 4.5, x + 5.5, y + 10.5, 1.2, col);
                self.surface
                    .draw_line(x + 9.5, y + 4.5, x + 9.5, y + 10.5, 1.2, col);
            }
            RowIcon::Startup => {
                self.surface
                    .fill_rounded_rect(rect_f(x + 2.0, y + 2.0, 4.8, 4.8), 1.0, col);
                self.surface
                    .fill_rounded_rect(rect_f(x + 8.2, y + 2.0, 4.8, 4.8), 1.0, col);
                self.surface
                    .fill_rounded_rect(rect_f(x + 2.0, y + 8.2, 4.8, 4.8), 1.0, col);
                self.surface
                    .fill_rounded_rect(rect_f(x + 8.2, y + 8.2, 4.8, 4.8), 1.0, col);
            }
            RowIcon::AiBlur => {
                self.surface
                    .stroke_ellipse(x + 7.5, y + 7.5, 5.4, 3.4, 1.3, col);
                self.surface.fill_ellipse(x + 7.5, y + 7.5, 1.6, 1.6, col);
                self.surface
                    .draw_line(x + 2.8, y + 12.2, x + 12.2, y + 2.8, 1.4, col);
            }
            RowIcon::WinKey => {
                self.surface
                    .fill_rounded_rect(rect_f(x + 2.2, y + 2.2, 4.6, 4.6), 1.1, col);
                self.surface
                    .fill_rounded_rect(rect_f(x + 8.2, y + 2.2, 4.6, 4.6), 1.1, col);
                self.surface
                    .fill_rounded_rect(rect_f(x + 2.2, y + 8.2, 4.6, 4.6), 1.1, col);
                self.surface
                    .fill_rounded_rect(rect_f(x + 8.2, y + 8.2, 4.6, 4.6), 1.1, col);
            }
            RowIcon::Run => {
                self.surface
                    .draw_line(x + 2.5, y + 4.0, x + 6.5, y + 7.5, 1.35, col);
                self.surface
                    .draw_line(x + 6.5, y + 7.5, x + 2.5, y + 11.0, 1.35, col);
                self.surface
                    .draw_line(x + 8.0, y + 11.2, x + 12.8, y + 11.2, 1.35, col);
            }
            RowIcon::ControlCenter => {
                // Classic dual pill-toggle Control Center glyph
                self.surface.stroke_rounded_rect(
                    rect_f(x + 2.0, y + 2.5, 11.0, 4.4),
                    2.2,
                    1.2,
                    col,
                );
                self.surface.fill_ellipse(x + 10.6, y + 4.7, 1.4, 1.4, col);
                self.surface.stroke_rounded_rect(
                    rect_f(x + 2.0, y + 8.3, 11.0, 4.4),
                    2.2,
                    1.2,
                    col,
                );
                self.surface.fill_ellipse(x + 4.4, y + 10.5, 1.4, 1.4, col);
            }
            RowIcon::Shortcut => {
                self.surface.stroke_rounded_rect(
                    rect_f(x + 1.8, y + 3.2, 11.4, 8.6),
                    2.2,
                    1.3,
                    col,
                );
                self.surface
                    .draw_line(x + 4.4, y + 8.8, x + 10.6, y + 8.8, 1.35, col);
            }
            RowIcon::Radar => {
                self.surface
                    .stroke_ellipse(x + 7.5, y + 7.5, 5.3, 5.3, 1.3, col);
                self.surface.stroke_ellipse(
                    x + 7.5,
                    y + 7.5,
                    2.6,
                    2.6,
                    1.1,
                    scale_alpha(col, 0.72),
                );
                self.surface
                    .draw_line(x + 7.5, y + 7.5, x + 11.3, y + 3.7, 1.35, col);
                self.surface.fill_ellipse(x + 7.5, y + 7.5, 1.15, 1.15, col);
            }
            RowIcon::QuickPin => {
                self.surface.fill_triangle(
                    (x + 8.9, y + 1.6),
                    (x + 3.6, y + 8.2),
                    (x + 8.1, y + 8.2),
                    col,
                );
                self.surface.fill_triangle(
                    (x + 6.1, y + 13.4),
                    (x + 11.4, y + 6.8),
                    (x + 6.9, y + 6.8),
                    col,
                );
            }
            RowIcon::Undo => {
                self.surface
                    .draw_arc(x + 7.5, y + 7.5, 4.8, 145.0, -290.0, 1.35, col);
                self.surface
                    .draw_line(x + 3.3, y + 4.9, x + 3.5, y + 1.9, 1.35, col);
                self.surface
                    .draw_line(x + 3.3, y + 4.9, x + 6.4, y + 5.3, 1.35, col);
            }
            RowIcon::Reset => {
                self.surface
                    .draw_arc(x + 7.5, y + 7.5, 4.9, -30.0, 290.0, 1.35, col);
                self.surface
                    .draw_line(x + 9.8, y + 2.0, x + 12.2, y + 4.7, 1.35, col);
                self.surface
                    .draw_line(x + 12.2, y + 4.7, x + 9.0, y + 5.5, 1.35, col);
            }
            RowIcon::LiquidLens => {
                // Crisp monochrome convex glass droplet lens + upper specular reflection arc
                self.surface
                    .stroke_ellipse(x + 7.5, y + 7.5, 5.4, 5.4, 1.35, col);
                self.surface
                    .draw_arc(x + 7.5, y + 7.5, 3.1, -145.0, 82.0, 1.25, col);
                self.surface
                    .fill_ellipse(x + 10.2, y + 10.0, 0.95, 0.95, scale_alpha(col, 0.85));
            }
            RowIcon::LaunchAnim => {
                // Upward spring lift arrow + base shockwave arc
                self.surface
                    .draw_line(x + 7.5, y + 10.4, x + 7.5, y + 2.6, 1.4, col);
                self.surface
                    .draw_line(x + 4.5, y + 5.6, x + 7.5, y + 2.6, 1.4, col);
                self.surface
                    .draw_line(x + 10.5, y + 5.6, x + 7.5, y + 2.6, 1.4, col);
                self.surface
                    .draw_arc(x + 7.5, y + 12.6, 4.4, 200.0, 140.0, 1.25, scale_alpha(col, 0.82));
            }
            RowIcon::WindowPreview => {
                // Overlapping live window thumbnail peek glyph
                self.surface.stroke_rounded_rect(
                    rect_f(x + 1.8, y + 2.4, 9.6, 7.6),
                    1.8,
                    1.25,
                    col,
                );
                self.surface
                    .draw_line(x + 2.4, y + 4.8, x + 10.8, y + 4.8, 1.0, scale_alpha(col, 0.72));
                self.surface.fill_rounded_rect(
                    rect_f(x + 5.2, y + 6.4, 8.0, 6.2),
                    1.6,
                    scale_alpha(col, 0.22),
                );
                self.surface.stroke_rounded_rect(
                    rect_f(x + 5.2, y + 6.4, 8.0, 6.2),
                    1.6,
                    1.25,
                    col,
                );
            }
            RowIcon::Folder => {
                self.surface.stroke_rounded_rect(
                    rect_f(x + 1.8, y + 4.2, 11.4, 8.2),
                    1.8,
                    1.25,
                    col,
                );
                self.surface
                    .draw_line(x + 2.2, y + 4.2, x + 2.2, y + 2.8, 1.25, col);
                self.surface
                    .draw_line(x + 2.2, y + 2.8, x + 6.2, y + 2.8, 1.25, col);
                self.surface
                    .draw_line(x + 6.2, y + 2.8, x + 7.4, y + 4.2, 1.25, col);
            }
            RowIcon::Update => {
                self.surface
                    .draw_arc(x + 7.5, y + 7.5, 5.2, -45.0, 275.0, 1.35, col);
                self.surface
                    .draw_line(x + 11.2, y + 2.0, x + 11.2, y + 5.2, 1.35, col);
                self.surface
                    .draw_line(x + 8.0, y + 5.2, x + 11.2, y + 5.2, 1.35, col);
            }
            RowIcon::Quit => {
                self.surface
                    .draw_arc(x + 7.5, y + 8.0, 4.9, -55.0, 290.0, 1.35, col);
                self.surface
                    .draw_line(x + 7.5, y + 1.8, x + 7.5, y + 7.0, 1.45, col);
            }
        }
    }

    /// Miniature 14x14 glossy color-coded squircle badge with crisp white glyph for Settings → Dock → Stacks.
    fn draw_stack_mini_badge(
        &self,
        icon: StackIcon,
        color: StackColor,
        has_custom_icon: bool,
        rect: D2D_RECT_F,
        hovered: bool,
    ) {
        let (top_rgb, bot_rgb) = color.gradient_rgb(icon);
        draw_glossy_stack_squircle(&self.surface, rect, 3.6, top_rgb, bot_rgb, 0.98, hovered);

        let cx = (rect.left + rect.right) * 0.5;
        let cy = (rect.top + rect.bottom) * 0.5;
        if has_custom_icon {
            let white = (1.0, 1.0, 1.0, 0.96);
            self.surface
                .stroke_rounded_rect(rect_f(cx - 4.0, cy - 3.6, 8.0, 7.2), 1.6, 1.05, white);
            self.surface.fill_ellipse(cx - 1.6, cy - 1.3, 0.9, 0.9, white);
            self.surface
                .draw_line(cx - 2.8, cy + 2.4, cx - 0.3, cy + 0.2, 1.0, white);
            self.surface
                .draw_line(cx - 0.3, cy + 0.2, cx + 1.0, cy + 1.5, 1.0, white);
            self.surface
                .draw_line(cx + 1.0, cy + 1.5, cx + 2.8, cy - 0.4, 1.0, white);
            return;
        }
        draw_stack_glyph_preview(
            &self.surface,
            icon,
            cx,
            cy + 0.5,
            8.6,
            (0.0, 0.0, 0.0, 0.24),
        );
        draw_stack_glyph_preview(&self.surface, icon, cx, cy, 8.6, (1.0, 1.0, 1.0, 0.98));
    }
}

#[derive(Debug, Clone, Copy)]
struct DockTabGeometry {
    layout_label_y: f32,
    layout_card_y: f32,
    beh_label_y: f32,
    beh_card_y: f32,
    stacks_label_y: f32,
    stacks_card_y: f32,
    #[cfg_attr(not(test), allow(dead_code))]
    stacks_bottom: f32,
}

fn dock_tab_geometry() -> DockTabGeometry {
    let header_span = SECTION_LABEL_H + DOCK_LABEL_TO_CARD_GAP;
    let layout_label_y = PREVIEW_Y + DOCK_PREVIEW_H + DOCK_GROUP_GAP;
    let layout_card_y = layout_label_y + header_span;
    let beh_label_y = layout_card_y + 4.0 * DOCK_ROW_H + DOCK_GROUP_GAP;
    let beh_card_y = beh_label_y + header_span;
    let stacks_label_y = beh_card_y + 4.0 * DOCK_ROW_H + DOCK_GROUP_GAP;
    let stacks_card_y = stacks_label_y + header_span;
    let stacks_bottom = stacks_card_y + DOCK_STACKS_H;
    DockTabGeometry {
        layout_label_y,
        layout_card_y,
        beh_label_y,
        beh_card_y,
        stacks_label_y,
        stacks_card_y,
        stacks_bottom,
    }
}

fn dock_paired_toggle_rects(y: f32, h: f32) -> (D2D_RECT_F, D2D_RECT_F) {
    let half_w = CONTENT_W * 0.5;
    let left_r = rect_f(CONTENT_X + 3.0, y + 2.5, half_w - 6.0, h - 5.0);
    let right_r = rect_f(CONTENT_X + half_w + 3.0, y + 2.5, half_w - 6.0, h - 5.0);
    (left_r, right_r)
}

struct ShortcutLegendEntry {
    row: usize,
    col: usize,
    label: &'static str,
    caps: &'static [(&'static str, f32, bool)],
}

fn shortcut_legend_entries(
    intercept_win_a: bool,
    global_shortcuts_enabled: bool,
) -> [ShortcutLegendEntry; 9] {
    [
        ShortcutLegendEntry {
            row: 0,
            col: 0,
            label: "Control",
            caps: if intercept_win_a {
                if global_shortcuts_enabled {
                    &[("Win+A", 42.0, true), ("Ctrl+Alt+C", 68.0, true)]
                } else {
                    &[("Win+A", 42.0, true), ("Ctrl+Alt+C", 68.0, false)]
                }
            } else if global_shortcuts_enabled {
                &[("Win+A", 42.0, false), ("Ctrl+Alt+C", 68.0, true)]
            } else {
                &[("Win+A", 42.0, false), ("Ctrl+Alt+C", 68.0, false)]
            },
        },
        ShortcutLegendEntry {
            row: 0,
            col: 1,
            label: "Monitor",
            caps: if global_shortcuts_enabled {
                &[("Ctrl+Alt+M", 70.0, true)]
            } else {
                &[("Ctrl+Alt+M", 70.0, false)]
            },
        },
        ShortcutLegendEntry {
            row: 1,
            col: 0,
            label: "Clock",
            caps: if global_shortcuts_enabled {
                &[("Ctrl+Alt+T", 68.0, true)]
            } else {
                &[("Ctrl+Alt+T", 68.0, false)]
            },
        },
        ShortcutLegendEntry {
            row: 1,
            col: 1,
            label: "Island",
            caps: if global_shortcuts_enabled {
                &[("Ctrl+Alt+I", 66.0, true)]
            } else {
                &[("Ctrl+Alt+I", 66.0, false)]
            },
        },
        ShortcutLegendEntry {
            row: 2,
            col: 0,
            label: "Settings",
            caps: if global_shortcuts_enabled {
                &[("Ctrl+Alt+,", 66.0, true)]
            } else {
                &[("Ctrl+Alt+,", 66.0, false)]
            },
        },
        ShortcutLegendEntry {
            row: 2,
            col: 1,
            label: "Dock",
            caps: &[("Ctrl+Alt+D", 68.0, true)],
        },
        ShortcutLegendEntry {
            row: 3,
            col: 0,
            label: "Color",
            caps: if global_shortcuts_enabled {
                &[("Ctrl+Alt+P", 66.0, true)]
            } else {
                &[("Ctrl+Alt+P", 66.0, false)]
            },
        },
        ShortcutLegendEntry {
            row: 3,
            col: 1,
            label: "Snip",
            caps: if global_shortcuts_enabled {
                &[("Ctrl+Alt+S", 66.0, true)]
            } else {
                &[("Ctrl+Alt+S", 66.0, false)]
            },
        },
        ShortcutLegendEntry {
            row: 4,
            col: 0,
            label: "OCR",
            caps: if global_shortcuts_enabled {
                &[("Ctrl+Alt+O", 68.0, true)]
            } else {
                &[("Ctrl+Alt+O", 68.0, false)]
            },
        },
    ]
}

#[derive(Debug, Clone, Copy)]
struct GeneralTabGeometry {
    sys_label_y: f32,
    sys_card_y: f32,
    shortcuts_label_y: f32,
    shortcuts_card_y: f32,
    legend_card_y: f32,
    maint_label_y: f32,
    maint_card_y: f32,
    #[cfg_attr(not(test), allow(dead_code))]
    maint_bottom: f32,
}

fn general_tab_geometry() -> GeneralTabGeometry {
    let header_span = SECTION_LABEL_H + GENERAL_LABEL_TO_CARD_GAP;
    let sys_label_y = PREVIEW_Y + GENERAL_BRAND_H + GENERAL_GROUP_GAP;
    let sys_card_y = sys_label_y + header_span;
    let shortcuts_label_y = sys_card_y + 2.0 * GENERAL_ROW_H + GENERAL_GROUP_GAP;
    let shortcuts_card_y = shortcuts_label_y + header_span;
    let legend_card_y = shortcuts_card_y + 3.0 * GENERAL_ROW_H + GENERAL_GROUP_GAP;
    let maint_label_y = legend_card_y + GENERAL_LEGEND_H + GENERAL_GROUP_GAP;
    let maint_card_y = maint_label_y + header_span;
    let maint_bottom = maint_card_y + GENERAL_MAINT_H;
    GeneralTabGeometry {
        sys_label_y,
        sys_card_y,
        shortcuts_label_y,
        shortcuts_card_y,
        legend_card_y,
        maint_label_y,
        maint_card_y,
        maint_bottom,
    }
}

fn general_maint_button_rects(y: f32, h: f32) -> (D2D_RECT_F, D2D_RECT_F, D2D_RECT_F) {
    let btn_sz = 24.0;
    let gap = 6.0;
    let by = y + (h - btn_sz) * 0.5;
    let quit_x = CONTENT_X + CONTENT_W - 10.0 - btn_sz;
    let reset_x = quit_x - gap - btn_sz;
    let update_x = reset_x - gap - btn_sz;
    (
        rect_f(update_x, by, btn_sz, btn_sz),
        rect_f(reset_x, by, btn_sz, btn_sz),
        rect_f(quit_x, by, btn_sz, btn_sz),
    )
}

#[derive(Debug, Clone)]
struct DockStackPillLayout {
    pill_rect: D2D_RECT_F,
    body_rect: D2D_RECT_F,
    icon_rect: D2D_RECT_F,
    remove_rect: D2D_RECT_F,
    stack_id: String,
    display_name: String,
    resolved_icon: StackIcon,
    stack_color: StackColor,
    has_custom_icon: bool,
}

#[derive(Debug, Clone)]
struct DockStacksLayout {
    pills: Vec<DockStackPillLayout>,
    add_btn_rect: D2D_RECT_F,
    can_add: bool,
}

fn truncate_pill_label(name: &str, max_chars: usize) -> String {
    let trimmed = name.trim();
    let effective = if trimmed.is_empty() { "Folder" } else { trimmed };
    let count = effective.chars().count();
    if count <= max_chars || max_chars <= 1 {
        return effective.to_string();
    }
    let mut out: String = effective.chars().take(max_chars - 1).collect();
    out.push('…');
    out
}

fn dock_stacks_layout(stacks_card_y: f32, stacks: &[DockStackConfig]) -> DockStacksLayout {
    let pad_x = 8.0;
    let add_w = 24.0;
    let add_h = 22.0;
    let add_btn_rect = rect_f(
        CONTENT_X + CONTENT_W - pad_x - add_w,
        stacks_card_y + (DOCK_STACKS_H - add_h) * 0.5,
        add_w,
        add_h,
    );
    let can_add = stacks.len() < MAX_DOCK_STACKS;

    let strip_x = CONTENT_X + pad_x;
    let strip_w = (add_btn_rect.left - 8.0 - strip_x).max(60.0);
    let visible = stacks.len().min(MAX_DOCK_STACKS);
    let pill_gap = 6.0;
    let pill_h = 22.0;
    let pill_y = stacks_card_y + (DOCK_STACKS_H - pill_h) * 0.5;
    let rm_sz = 15.0;
    let icon_sz = 14.0;

    let mut pills = Vec::with_capacity(visible);
    if visible > 0 {
        let max_each = (strip_w - (visible - 1) as f32 * pill_gap) / visible as f32;
        let cap = match visible {
            1 => 144.0,
            2 => 136.0,
            3 => 122.0,
            _ => 90.0,
        };
        let pill_w = max_each.min(cap).max(66.0);
        let text_avail = (pill_w - 41.0).max(24.0);
        let max_chars = (text_avail / 6.5).floor().max(4.0) as usize;
        let mut px = strip_x;
        for stack in stacks.iter().take(MAX_DOCK_STACKS) {
            let pill_rect = rect_f(px, pill_y, pill_w, pill_h);
            let remove_rect = rect_f(
                px + pill_w - rm_sz - 2.5,
                pill_y + (pill_h - rm_sz) * 0.5,
                rm_sz,
                rm_sz,
            );
            let icon_rect = rect_f(px + 4.0, pill_y + (pill_h - icon_sz) * 0.5, icon_sz, icon_sz);
            let body_rect = rect_f(px, pill_y, (remove_rect.left - px - 1.5).max(16.0), pill_h);
            let resolved_icon = stack.icon.resolve_for_folder(&stack.name, &stack.path);
            let has_custom_icon = stack
                .custom_icon_path
                .as_deref()
                .is_some_and(|p| !p.trim().is_empty());
            pills.push(DockStackPillLayout {
                pill_rect,
                body_rect,
                icon_rect,
                remove_rect,
                stack_id: stack.id.clone(),
                display_name: truncate_pill_label(&stack.name, max_chars),
                resolved_icon,
                stack_color: stack.color,
                has_custom_icon,
            });
            px += pill_w + pill_gap;
        }
    }

    DockStacksLayout {
        pills,
        add_btn_rect,
        can_add,
    }
}

#[cfg(test)]
fn dock_tab_action_at(cfg: &AppConfig, lx: f32, ly: f32) -> Option<SettingsAction> {
    let geom = dock_tab_geometry();
    let (launch_r, preview_r) = dock_paired_toggle_rects(geom.beh_card_y + 3.0 * DOCK_ROW_H, DOCK_ROW_H);
    if point_in_rect(lx, ly, launch_r) {
        return Some(SettingsAction::SetLaunchAnimation(!cfg.launch_animation_enabled));
    }
    if point_in_rect(lx, ly, preview_r) {
        return Some(SettingsAction::SetWindowPreview(!cfg.window_preview_enabled));
    }
    let stacks_layout = dock_stacks_layout(geom.stacks_card_y, &cfg.dock_stacks);
    if stacks_layout.can_add && point_in_rect(lx, ly, stacks_layout.add_btn_rect) {
        return Some(SettingsAction::AddDockStack);
    }
    for pill in &stacks_layout.pills {
        if point_in_rect(lx, ly, pill.remove_rect) {
            return Some(SettingsAction::RemoveDockStack(pill.stack_id.clone()));
        }
        if point_in_rect(lx, ly, pill.body_rect) {
            return Some(SettingsAction::OpenStackCustomizer(pill.stack_id.clone()));
        }
    }
    None
}

#[cfg(test)]
fn general_tab_action_at(cfg: &AppConfig, lx: f32, ly: f32) -> Option<SettingsAction> {
    let geom = general_tab_geometry();
    let (startup_r, auto_upd_r) = dock_paired_toggle_rects(geom.sys_card_y, GENERAL_ROW_H);
    if point_in_rect(lx, ly, startup_r) {
        return Some(SettingsAction::ToggleStartWithWindows);
    }
    if point_in_rect(lx, ly, auto_upd_r) {
        return Some(SettingsAction::ToggleAutoCheckUpdates);
    }
    let (win_r, win_run_r) = dock_paired_toggle_rects(geom.shortcuts_card_y, GENERAL_ROW_H);
    if point_in_rect(lx, ly, win_r) {
        return Some(SettingsAction::ToggleInterceptWinKey);
    }
    if point_in_rect(lx, ly, win_run_r) {
        return Some(SettingsAction::ToggleInterceptWinR);
    }
    let (win_a_r, global_r) =
        dock_paired_toggle_rects(geom.shortcuts_card_y + GENERAL_ROW_H, GENERAL_ROW_H);
    if point_in_rect(lx, ly, win_a_r) {
        return Some(SettingsAction::SetInterceptWinA(!cfg.intercept_win_a));
    }
    if point_in_rect(lx, ly, global_r) {
        return Some(SettingsAction::SetGlobalShortcuts(
            !cfg.global_shortcuts_enabled,
        ));
    }
    let (_upd_r, reset_r, quit_r) =
        general_maint_button_rects(geom.maint_card_y, GENERAL_MAINT_H);
    if point_in_rect(lx, ly, reset_r) {
        return Some(SettingsAction::ResetDefaults);
    }
    if point_in_rect(lx, ly, quit_r) {
        return Some(SettingsAction::ExitChalzDock);
    }
    None
}

fn scan_category_short_tag(category: ScanCategory) -> &'static str {
    match category {
        ScanCategory::Ai => "AI",
        ScanCategory::Education => "Edu",
        ScanCategory::Dev => "Dev",
        ScanCategory::Creative => "Art",
        ScanCategory::Comms => "Chat",
        ScanCategory::Gaming => "Game",
    }
}

fn close_button_rect() -> D2D_RECT_F {
    rect_f(CLOSE_BTN_X, CLOSE_BTN_Y, CLOSE_BTN_SIZE, CLOSE_BTN_SIZE)
}

fn slider_x_to_frac(lx: f32, track: D2D_RECT_F) -> f32 {
    let w = track.right - track.left;
    if w <= f32::EPSILON {
        return 0.0;
    }
    ((lx - track.left) / w).clamp(0.0, 1.0)
}

fn slider_thumb_lens_rect(knob_cx: f32, cy: f32, lens_open: f32, vel_px: f32) -> (D2D_RECT_F, f32) {
    let open = lens_open.clamp(0.0, 1.0);
    let stretch_x = (vel_px.abs() / 1100.0).clamp(0.0, 0.24) * open;
    let base_w = 24.0 + open * 20.0; // 24px -> 44px
    let base_h = 14.0 + open * 10.0; // 14px -> 24px
    let w = base_w * (1.0 + stretch_x);
    let h = base_h / (1.0 + stretch_x * 0.52);
    let r = (h * 0.5).min(w * 0.5);
    (rect_f(knob_cx - w * 0.5, cy - h * 0.5, w, h), r)
}

fn switch_knob_lens_rect(knob_cx: f32, knob_cy: f32, morph: f32, vel_px: f32) -> (D2D_RECT_F, f32) {
    let m = morph.clamp(0.0, 1.0);
    let stretch_x = (vel_px.abs() / 280.0).clamp(0.0, 0.24) * m;
    let base_w = 17.0 + m * 8.5; // 17px -> 25.5px
    let base_h = 14.0 + m * 4.5; // 14px -> 18.5px
    let w = base_w * (1.0 + stretch_x);
    let h = base_h / (1.0 + stretch_x * 0.50);
    let r = (h * 0.5).min(w * 0.5);
    (rect_f(knob_cx - w * 0.5, knob_cy - h * 0.5, w, h), r)
}

#[allow(clippy::too_many_arguments)]
fn segmented_pill_rect(
    trough: D2D_RECT_F,
    pad: f32,
    seg_w: f32,
    seg_gap: f32,
    seg_h: f32,
    vis_idx: f32,
    travel: f32,
    vel_px: f32,
) -> (D2D_RECT_F, f32) {
    let t = travel.clamp(0.0, 1.0);
    let stretch_x = (vel_px.abs() / 900.0).clamp(0.0, 0.16) * t;
    let cx = trough.left + pad + vis_idx * (seg_w + seg_gap) + seg_w * 0.5;
    let cy = (trough.top + trough.bottom) * 0.5;
    let w = seg_w * (1.0 + stretch_x);
    let h = seg_h + t * 2.0;
    let r = (h * 0.5).min(5.5 + t * 3.0);
    (rect_f(cx - w * 0.5, cy - h * 0.5, w, h), r)
}

#[allow(clippy::too_many_arguments)]
fn segmented_travel_lens_rect(
    trough: D2D_RECT_F,
    pad: f32,
    seg_w: f32,
    seg_gap: f32,
    seg_h: f32,
    vis_idx: f32,
    travel: f32,
    vel_px: f32,
) -> (D2D_RECT_F, f32) {
    let t = travel.clamp(0.0, 1.0);
    let stretch_x = (vel_px.abs() / 850.0).clamp(0.0, 0.18) * t;
    let cx = trough.left + pad + vis_idx * (seg_w + seg_gap) + seg_w * 0.5;
    let cy = (trough.top + trough.bottom) * 0.5;
    let w = (seg_w + 4.0 * t) * (1.0 + stretch_x);
    let h = (seg_h + 4.0 * t) / (1.0 + stretch_x * 0.42);
    let r = (h * 0.5).min(w * 0.5);
    (rect_f(cx - w * 0.5, cy - h * 0.5, w, h), r)
}

fn scale_alpha(rgba: (f32, f32, f32, f32), mul: f32) -> (f32, f32, f32, f32) {
    (rgba.0, rgba.1, rgba.2, (rgba.3 * mul).clamp(0.0, 1.0))
}

fn lerp_rgba(
    a: (f32, f32, f32, f32),
    b: (f32, f32, f32, f32),
    t: f32,
) -> (f32, f32, f32, f32) {
    let t = t.clamp(0.0, 1.0);
    (
        a.0 + (b.0 - a.0) * t,
        a.1 + (b.1 - a.1) * t,
        a.2 + (b.2 - a.2) * t,
        a.3 + (b.3 - a.3) * t,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slider_x_to_frac_and_value_clamping() {
        let track = rect_f(SLIDER_TRACK_X, 180.0, SLIDER_TRACK_W, SLIDER_TRACK_H);

        assert_eq!(slider_x_to_frac(SLIDER_TRACK_X - 50.0, track), 0.0);
        assert_eq!(slider_x_to_frac(SLIDER_TRACK_X, track), 0.0);
        assert_eq!(slider_x_to_frac(SLIDER_TRACK_X + SLIDER_TRACK_W, track), 1.0);
        assert_eq!(
            slider_x_to_frac(SLIDER_TRACK_X + SLIDER_TRACK_W + 40.0, track),
            1.0
        );

        // Dock Height (38..=64)
        assert_eq!(SliderKind::DockHeight.value_to_frac(30.0), 0.0);
        assert_eq!(SliderKind::DockHeight.value_to_frac(64.0), 1.0);
        assert_eq!(SliderKind::DockHeight.frac_to_value(0.0), 38.0);
        assert_eq!(SliderKind::DockHeight.frac_to_value(1.0), 64.0);

        // Dock Radius (6..=22)
        assert_eq!(SliderKind::DockRadius.value_to_frac(0.0), 0.0);
        assert_eq!(SliderKind::DockRadius.value_to_frac(40.0), 1.0);
        assert_eq!(SliderKind::DockRadius.frac_to_value(0.0), 6.0);
        assert_eq!(SliderKind::DockRadius.frac_to_value(1.0), 22.0);

        // Dock Gap (0..=24)
        assert_eq!(SliderKind::DockBottomGap.value_to_frac(-4.0), 0.0);
        assert_eq!(SliderKind::DockBottomGap.value_to_frac(32.0), 1.0);
        assert_eq!(SliderKind::DockBottomGap.frac_to_value(0.0), 0.0);
        assert_eq!(SliderKind::DockBottomGap.frac_to_value(1.0), 24.0);

        // Island Size (0.80..=1.25)
        assert_eq!(SliderKind::IslandScale.value_to_frac(0.50), 0.0);
        assert_eq!(SliderKind::IslandScale.value_to_frac(1.50), 1.0);
        assert_eq!(SliderKind::IslandScale.frac_to_value(0.0), 0.80);
        assert_eq!(SliderKind::IslandScale.frac_to_value(1.0), 1.25);

        // Dock Opacity (0.35..=0.95)
        assert_eq!(SliderKind::DockOpacity.value_to_frac(0.10), 0.0);
        assert_eq!(SliderKind::DockOpacity.value_to_frac(1.00), 1.0);
        assert_eq!(SliderKind::DockOpacity.frac_to_value(0.0), 0.35);
        assert_eq!(SliderKind::DockOpacity.frac_to_value(1.0), 0.95);

        // Island Opacity (0.45..=0.95)
        assert_eq!(SliderKind::IslandOpacity.value_to_frac(0.20), 0.0);
        assert_eq!(SliderKind::IslandOpacity.value_to_frac(1.20), 1.0);
        assert_eq!(SliderKind::IslandOpacity.frac_to_value(0.0), 0.45);
        assert_eq!(SliderKind::IslandOpacity.frac_to_value(1.0), 0.95);

        // Magnification Scale (1.10..=1.80)
        assert_eq!(SliderKind::MagnificationScale.value_to_frac(0.90), 0.0);
        assert_eq!(SliderKind::MagnificationScale.value_to_frac(2.20), 1.0);
        assert_eq!(SliderKind::MagnificationScale.frac_to_value(0.0), 1.10);
        assert_eq!(SliderKind::MagnificationScale.frac_to_value(1.0), 1.80);

        // Glass Optical Tuning Sliders
        assert_eq!(SliderKind::GlassRefraction.value_to_frac(-0.5), 0.0);
        assert_eq!(SliderKind::GlassRefraction.value_to_frac(3.0), 1.0);
        assert_eq!(SliderKind::GlassRefraction.frac_to_value(0.0), 0.0);
        assert_eq!(SliderKind::GlassRefraction.frac_to_value(1.0), 2.0);

        assert_eq!(SliderKind::GlassDispersion.value_to_frac(-0.5), 0.0);
        assert_eq!(SliderKind::GlassDispersion.value_to_frac(3.0), 1.0);
        assert_eq!(SliderKind::GlassDispersion.frac_to_value(0.0), 0.0);
        assert_eq!(SliderKind::GlassDispersion.frac_to_value(1.0), 1.5);

        assert_eq!(SliderKind::GlassFrost.value_to_frac(-0.5), 0.0);
        assert_eq!(SliderKind::GlassFrost.value_to_frac(2.0), 1.0);
        assert_eq!(SliderKind::GlassFrost.frac_to_value(0.0), 0.0);
        assert_eq!(SliderKind::GlassFrost.frac_to_value(1.0), 1.0);

        // Glass Tint Intensity (0.50..=1.35)
        assert_eq!(SliderKind::GlassTint.value_to_frac(0.20), 0.0);
        assert_eq!(SliderKind::GlassTint.value_to_frac(1.80), 1.0);
        assert_eq!(SliderKind::GlassTint.frac_to_value(0.0), 0.50);
        assert_eq!(SliderKind::GlassTint.frac_to_value(1.0), 1.35);
    }

    #[test]
    fn header_drag_zone_excludes_close_button_and_body() {
        assert!(is_header_drag_point(40.0, 20.0));
        assert!(is_header_drag_point(300.0, 24.0));
        assert!(is_header_drag_point(600.0, 51.0));
        // Close button (618..644, 14..40) must NOT trigger window drag
        assert!(!is_header_drag_point(631.0, 27.0));
        assert!(!is_header_drag_point(618.0, 14.0));
        assert!(!is_header_drag_point(644.0, 40.0));
        // Below top header bar
        assert!(!is_header_drag_point(300.0, 52.0));
        assert!(!is_header_drag_point(100.0, 120.0));
    }

    #[test]
    fn all_tab_layout_bounds_fit_within_window() {
        let max_bottom = SETTINGS_H as f32 - 12.0; // 464.0
        assert!(max_bottom <= 464.0);

        let group_header_span = SECTION_LABEL_H + LABEL_TO_CARD_GAP;

        // Dock tab: Preview (60..112) + LAYOUT (4x30) + BEHAVIOR (4x30) + STACKS (32)
        let dock_geom = dock_tab_geometry();
        assert!(dock_geom.layout_card_y > PREVIEW_Y + DOCK_PREVIEW_H);
        assert!(dock_geom.beh_card_y > dock_geom.layout_card_y + 4.0 * DOCK_ROW_H);
        assert!(dock_geom.stacks_card_y > dock_geom.beh_card_y + 4.0 * DOCK_ROW_H);
        assert!(dock_geom.stacks_bottom <= 462.0);
        assert!(dock_geom.stacks_bottom <= max_bottom);
        assert!(SETTINGS_H as f32 - dock_geom.stacks_bottom >= 8.0);

        // Island tab: Preview (60..136) + BEHAVIOR (4x38) + SIZE (38 + 42)
        let island_row_h = 38.0;
        let island_card1_bottom =
            PREVIEW_Y + PREVIEW_H + GROUP_GAP + group_header_span + 4.0 * island_row_h;
        let island_card2_bottom =
            island_card1_bottom + GROUP_GAP + group_header_span + island_row_h + 42.0;
        assert!(island_card2_bottom <= 462.0);
        assert!(island_card2_bottom <= max_bottom);

        // Themes tab: THEME PRESETS (56..222) + GLASS TUNING (234..454, 5x40)
        const {
            assert!(THEMES_SECTION_Y + SECTION_LABEL_H < THEMES_CARD_Y);
            assert!(THEMES_CARD_Y + THEMES_CARD_H < THEMES_TUNING_LABEL_Y);
        }
        assert_eq!(THEMES_CARD_W * 2.0 + THEMES_CARD_GAP, CONTENT_W);
        assert_eq!(
            THEMES_TUNING_LABEL_Y + SECTION_LABEL_H + LABEL_TO_CARD_GAP,
            THEMES_TUNING_CARD_Y
        );
        let themes_tuning_bottom =
            THEMES_TUNING_CARD_Y + THEMES_TUNING_ROWS as f32 * THEMES_TUNING_ROW_H;
        assert!(themes_tuning_bottom <= 462.0);
        assert!(themes_tuning_bottom <= max_bottom);

        // Surface tab: Preview (60..136) + TRANSLUCENCY (2x40) + MATERIAL (1x40)
        let surface_card1_bottom =
            PREVIEW_Y + PREVIEW_H + GROUP_GAP + group_header_span + 2.0 * ROW_H;
        let surface_card2_bottom = surface_card1_bottom + GROUP_GAP + group_header_span + ROW_H;
        assert!(surface_card2_bottom <= 462.0);
        assert!(surface_card2_bottom <= max_bottom);

        // Scan tab: CATEGORIES (56..140) + Action bar (148..180) + MATCHES (190..388) + Apply (398..432) + Status (438..456)
        let scan_chips_bottom = SCAN_CHIP_Y + 2.0 * SCAN_CHIP_H + SCAN_CHIP_GAP;
        let scan_action_bottom = SCAN_ACTION_Y + SCAN_ACTION_H;
        let scan_card_bottom = SCAN_CARD_Y + SCAN_CARD_H;
        let scan_apply_bottom = SCAN_APPLY_Y + SCAN_APPLY_H;
        let scan_status_bottom = SCAN_STATUS_Y + SCAN_STATUS_H;
        const { assert!(SCAN_CAT_LABEL_Y + SECTION_LABEL_H < SCAN_CHIP_Y) };
        assert!(scan_chips_bottom < SCAN_ACTION_Y);
        assert!(scan_action_bottom < SCAN_MATCH_LABEL_Y);
        const { assert!(SCAN_MATCH_LABEL_Y + SECTION_LABEL_H < SCAN_CARD_Y) };
        assert_eq!(SCAN_GRID_ROWS as f32 * SCAN_CELL_H, SCAN_CARD_H);
        assert_eq!(SCAN_GRID_ROWS * SCAN_GRID_COLS, MAX_SCAN_RESULTS);
        assert!(scan_card_bottom < SCAN_APPLY_Y);
        assert!(scan_apply_bottom < SCAN_STATUS_Y);
        assert!(scan_status_bottom <= 462.0);
        assert!(scan_status_bottom <= max_bottom);
        const { assert!(SCAN_BTN_W + 8.0 + SCAN_QUICK_PIN_W + 8.0 + SCAN_UNDO_SIZE <= CONTENT_W) };
        const { assert!(SCAN_MERGE_W + 8.0 + SCAN_REPLACE_W <= CONTENT_W) };

        // General tab: Brand (60..106) + SYSTEM (2x28) + SHORTCUTS (3x28) + Legend (96) + MAINTENANCE (34)
        let general_geom = general_tab_geometry();
        assert!(general_geom.sys_label_y > PREVIEW_Y + GENERAL_BRAND_H);
        assert!(general_geom.shortcuts_label_y > general_geom.sys_card_y + 2.0 * GENERAL_ROW_H);
        assert!(general_geom.legend_card_y > general_geom.shortcuts_card_y + 3.0 * GENERAL_ROW_H);
        assert!(general_geom.maint_label_y > general_geom.legend_card_y + GENERAL_LEGEND_H);
        assert!(general_geom.maint_bottom <= 462.0);
        assert!(general_geom.maint_bottom <= max_bottom);
        assert!(SETTINGS_H as f32 - general_geom.maint_bottom >= 8.0);

        // Left sidebar: 6 nav tabs + bottom footer buttons
        assert_eq!(SettingsTab::ALL.len(), 6);
        let nav_bottom = NAV_START_Y
            + (SettingsTab::ALL.len() as f32 - 1.0) * (NAV_ITEM_H + NAV_ITEM_GAP)
            + NAV_ITEM_H;
        let footer_bottom = SIDEBAR_FOOTER_Y + SIDEBAR_FOOTER_H;
        assert!(nav_bottom <= SIDEBAR_FOOTER_Y - 12.0);
        assert!(footer_bottom <= 462.0);
        assert!(footer_bottom <= max_bottom);

        // Right content pane fits inside SETTINGS_W
        let content_right = CONTENT_X + CONTENT_W;
        let slider_right = SLIDER_TRACK_X + SLIDER_TRACK_W;
        let value_pill_left = content_right - 14.0 - VALUE_PILL_W;
        assert!(content_right <= SETTINGS_W as f32 - 16.0);
        assert!(slider_right + 10.0 < value_pill_left);
    }

    #[test]
    fn dock_tab_new_toggles_and_stacks_hit_testing_and_bounds() {
        let mut cfg = AppConfig {
            launch_animation_enabled: true,
            window_preview_enabled: false,
            dock_stacks: vec![
                DockStackConfig {
                    id: "stack:downloads".into(),
                    name: "Downloads".into(),
                    path: r"C:\Users\demo\Downloads".into(),
                    icon: StackIcon::Auto,
                    color: StackColor::Auto,
                    custom_icon_path: None,
                },
                DockStackConfig {
                    id: "stack:projects".into(),
                    name: "Projects".into(),
                    path: r"C:\Projects".into(),
                    icon: StackIcon::Auto,
                    color: StackColor::Auto,
                    custom_icon_path: None,
                },
            ],
            ..AppConfig::default()
        };

        let geom = dock_tab_geometry();
        let (launch_r, preview_r) =
            dock_paired_toggle_rects(geom.beh_card_y + 3.0 * DOCK_ROW_H, DOCK_ROW_H);
        assert!(launch_r.right < preview_r.left);
        assert!(preview_r.right <= CONTENT_X + CONTENT_W);

        // Hit-test Launch Animation toggle
        assert_eq!(
            dock_tab_action_at(
                &cfg,
                (launch_r.left + launch_r.right) * 0.5,
                (launch_r.top + launch_r.bottom) * 0.5,
            ),
            Some(SettingsAction::SetLaunchAnimation(false))
        );

        // Hit-test Window Preview toggle
        assert_eq!(
            dock_tab_action_at(
                &cfg,
                (preview_r.left + preview_r.right) * 0.5,
                (preview_r.top + preview_r.bottom) * 0.5,
            ),
            Some(SettingsAction::SetWindowPreview(true))
        );

        // Hit-test Add (+) and Remove (×) stack buttons
        let layout = dock_stacks_layout(geom.stacks_card_y, &cfg.dock_stacks);
        assert!(layout.can_add);
        assert_eq!(layout.pills.len(), 2);
        assert!(layout.pills[0].pill_rect.right < layout.pills[1].pill_rect.left);
        assert!(layout.pills[1].pill_rect.right < layout.add_btn_rect.left);
        assert!(layout.add_btn_rect.right <= CONTENT_X + CONTENT_W);

        assert_eq!(
            dock_tab_action_at(
                &cfg,
                (layout.add_btn_rect.left + layout.add_btn_rect.right) * 0.5,
                (layout.add_btn_rect.top + layout.add_btn_rect.bottom) * 0.5,
            ),
            Some(SettingsAction::AddDockStack)
        );
        assert_eq!(
            dock_tab_action_at(
                &cfg,
                (layout.pills[1].remove_rect.left + layout.pills[1].remove_rect.right) * 0.5,
                (layout.pills[1].remove_rect.top + layout.pills[1].remove_rect.bottom) * 0.5,
            ),
            Some(SettingsAction::RemoveDockStack("stack:projects".into()))
        );

        // At max 4 stacks: pills stay inside strip before + button, and + button becomes inactive
        cfg.dock_stacks.push(DockStackConfig {
            id: "stack:docs".into(),
            name: "Documents".into(),
            path: r"C:\Docs".into(),
            icon: StackIcon::Auto,
            color: StackColor::Auto,
            custom_icon_path: None,
        });
        cfg.dock_stacks.push(DockStackConfig {
            id: "stack:media".into(),
            name: "MediaArchiveLongName".into(),
            path: r"C:\Media".into(),
            icon: StackIcon::Auto,
            color: StackColor::Auto,
            custom_icon_path: None,
        });
        let full_layout = dock_stacks_layout(geom.stacks_card_y, &cfg.dock_stacks);
        assert!(!full_layout.can_add);
        assert_eq!(full_layout.pills.len(), 4);
        assert!(full_layout.pills[3].pill_rect.right <= full_layout.add_btn_rect.left - 7.5);
        assert_eq!(
            dock_tab_action_at(
                &cfg,
                (full_layout.add_btn_rect.left + full_layout.add_btn_rect.right) * 0.5,
                (full_layout.add_btn_rect.top + full_layout.add_btn_rect.bottom) * 0.5,
            ),
            None
        );

        // Verify clean stack pill body (OpenStackCustomizer) and × remove hit targets with zero overlap
        for pill in &full_layout.pills {
            assert!(pill.body_rect.left >= pill.pill_rect.left);
            assert!(pill.body_rect.right < pill.remove_rect.left);
            assert!(pill.remove_rect.right <= pill.pill_rect.right);
            assert!(pill.icon_rect.left >= pill.body_rect.left);
            assert!(pill.icon_rect.right <= pill.body_rect.right);
            assert!((pill.icon_rect.right - pill.icon_rect.left - 14.0).abs() < 0.01);
            assert!(pill.pill_rect.top >= geom.stacks_card_y);
            assert!(pill.pill_rect.bottom <= geom.stacks_card_y + DOCK_STACKS_H);
            assert!(pill.pill_rect.bottom <= 464.0);
        }
        let first = &full_layout.pills[0];
        assert_eq!(first.resolved_icon, StackIcon::Downloads);
        // Clicking the icon badge or label area of the pill emits OpenStackCustomizer
        assert_eq!(
            dock_tab_action_at(
                &cfg,
                (first.icon_rect.left + first.icon_rect.right) * 0.5,
                (first.icon_rect.top + first.icon_rect.bottom) * 0.5,
            ),
            Some(SettingsAction::OpenStackCustomizer("stack:downloads".into()))
        );
        assert_eq!(
            dock_tab_action_at(
                &cfg,
                (first.icon_rect.right + first.body_rect.right) * 0.5,
                (first.body_rect.top + first.body_rect.bottom) * 0.5,
            ),
            Some(SettingsAction::OpenStackCustomizer("stack:downloads".into()))
        );
        // Clicking × emits RemoveDockStack
        assert_eq!(
            dock_tab_action_at(
                &cfg,
                (first.remove_rect.left + first.remove_rect.right) * 0.5,
                (first.remove_rect.top + first.remove_rect.bottom) * 0.5,
            ),
            Some(SettingsAction::RemoveDockStack("stack:downloads".into()))
        );
    }

    #[test]
    fn general_tab_shortcuts_suite_toggles_and_bounds_fit_with_zero_overlap() {
        let cfg = AppConfig {
            intercept_win_a: true,
            global_shortcuts_enabled: false,
            ..AppConfig::default()
        };
        let geom = general_tab_geometry();
        assert!(geom.maint_bottom <= SETTINGS_H as f32 - 12.0);
        assert!(geom.maint_bottom <= 462.0);

        let (win_r, win_run_r) = dock_paired_toggle_rects(geom.shortcuts_card_y, GENERAL_ROW_H);
        let (win_a_r, global_r) =
            dock_paired_toggle_rects(geom.shortcuts_card_y + GENERAL_ROW_H, GENERAL_ROW_H);
        assert!(win_r.right < win_run_r.left);
        assert!(win_a_r.right < global_r.left);
        assert!(win_r.bottom <= win_a_r.top);
        assert!(global_r.bottom <= geom.legend_card_y);
        assert!(geom.legend_card_y + GENERAL_LEGEND_H < geom.maint_label_y);

        assert_eq!(
            general_tab_action_at(
                &cfg,
                (win_a_r.left + win_a_r.right) * 0.5,
                (win_a_r.top + win_a_r.bottom) * 0.5,
            ),
            Some(SettingsAction::SetInterceptWinA(false))
        );
        assert_eq!(
            general_tab_action_at(
                &cfg,
                (global_r.left + global_r.right) * 0.5,
                (global_r.top + global_r.bottom) * 0.5,
            ),
            Some(SettingsAction::SetGlobalShortcuts(true))
        );

        let (upd_r, reset_r, quit_r) =
            general_maint_button_rects(geom.maint_card_y, GENERAL_MAINT_H);
        assert!(upd_r.right < reset_r.left);
        assert!(reset_r.right < quit_r.left);
        assert!(quit_r.right <= CONTENT_X + CONTENT_W);
        assert!(quit_r.bottom <= geom.maint_bottom);

        // All 9 shortcut legend entries (8 Ctrl+Alt+* shortcuts incl. OCR) fit inside GENERAL_LEGEND_H with zero overlap
        let entries = shortcut_legend_entries(true, true);
        assert!(entries.iter().any(|e| e.label == "OCR" && e.caps[0].0 == "Ctrl+Alt+O"));
        let pad_y = 3.0;
        let row_h = (GENERAL_LEGEND_H - pad_y * 2.0) / 5.0;
        let cap_h = 15.0;
        let half_w = CONTENT_W * 0.5;
        let mid_x = CONTENT_X + half_w;
        assert!(row_h >= cap_h + 2.0);
        for (i, entry) in entries.iter().enumerate() {
            assert!(entry.row < 5 && entry.col < 2);
            let cell_left = if entry.col == 0 { CONTENT_X } else { mid_x };
            let cell_right = cell_left + half_w;
            let ry = geom.legend_card_y + pad_y + entry.row as f32 * row_h;
            let cap_y = ry + (row_h - cap_h) * 0.5;
            assert!(cap_y >= geom.legend_card_y + pad_y);
            assert!(cap_y + cap_h <= geom.legend_card_y + GENERAL_LEGEND_H - pad_y);
            let mut rx = cell_right - 10.0;
            for &(_, key_w, _) in entry.caps.iter().rev() {
                rx -= key_w;
                assert!(rx > cell_left + 10.0 + 62.0, "keycap overlapped label on {}", entry.label);
                rx -= 4.0;
            }
            for other in &entries[i + 1..] {
                assert!(!(other.row == entry.row && other.col == entry.col));
            }
        }
    }

    #[test]
    fn range_slider_lens_morph_dimensions_and_stretch() {
        let (rest_r, rest_rad) = slider_thumb_lens_rect(450.0, 180.0, 0.0, 0.0);
        assert!(((rest_r.right - rest_r.left) - 24.0).abs() < 1e-4);
        assert!(((rest_r.bottom - rest_r.top) - 14.0).abs() < 1e-4);
        assert!((rest_rad - 7.0).abs() < 1e-4);

        let (open_r, open_rad) = slider_thumb_lens_rect(450.0, 180.0, 1.0, 0.0);
        assert!(((open_r.right - open_r.left) - 44.0).abs() < 1e-4);
        assert!(((open_r.bottom - open_r.top) - 24.0).abs() < 1e-4);
        assert!((open_rad - 12.0).abs() < 1e-4);
        // Fits comfortably inside compact 30px Dock slider rows with zero vertical clipping
        assert!((open_r.bottom - open_r.top) <= DOCK_ROW_H - 6.0);

        let (drag_r, _) = slider_thumb_lens_rect(450.0, 180.0, 1.0, 1100.0);
        assert!(drag_r.right - drag_r.left > 44.0);
        assert!(drag_r.bottom - drag_r.top < 24.0);
    }

    #[test]
    fn glass_switch_lens_morph_dimensions_and_bounds() {
        let (rest_r, rest_rad) = switch_knob_lens_rect(580.0, 200.0, 0.0, 0.0);
        assert!(((rest_r.right - rest_r.left) - 17.0).abs() < 1e-4);
        assert!(((rest_r.bottom - rest_r.top) - 14.0).abs() < 1e-4);
        assert!((rest_rad - 7.0).abs() < 1e-4);

        let (morph_r, _) = switch_knob_lens_rect(580.0, 200.0, 1.0, 280.0);
        assert!(morph_r.right - morph_r.left > 25.0);
        assert!(morph_r.bottom - morph_r.top <= DOCK_ROW_H - 10.0);
    }

    #[test]
    fn liquid_controls_springs_travel_and_settle_to_zero_idle_gpu() {
        // Segmented GlassTabs ("Travel"): Bottom (0) -> Top (3)
        let mut seg = SegmentedAnimState::new(0.0, true);
        assert!(seg.is_settled());
        seg.index.target = 3.0;
        let mut peak_travel = 0.0f32;
        for _ in 0..120 {
            seg.step(1.0 / 60.0, false);
            peak_travel = peak_travel.max(seg.travel.value);
        }
        assert!(peak_travel > 0.55, "expected clear travel lens to open mid-glide, got {peak_travel}");
        assert!(seg.is_settled());
        assert_eq!(seg.index.value, 3.0);
        assert_eq!(seg.travel.value, 0.0);

        // Slider lens_open morph: hold -> drag -> release settles cleanly
        let mut sl = SliderAnimState {
            pos: Spring::liquid_thumb(0.2),
            lens_open: Spring::liquid_morph(0.0),
        };
        sl.pos.target = 0.85;
        sl.lens_open.target = 1.0;
        for _ in 0..45 {
            sl.pos.step(1.0 / 60.0);
            sl.lens_open.step(1.0 / 60.0);
        }
        assert!(sl.lens_open.value > 0.9);
        sl.lens_open.target = 0.0;
        for _ in 0..90 {
            sl.pos.step(1.0 / 60.0);
            sl.lens_open.step(1.0 / 60.0);
        }
        assert!(sl.pos.is_settled());
        assert!(sl.lens_open.is_settled());
        assert_eq!(sl.lens_open.value, 0.0);

        // Switch morph: press + flip -> release settles cleanly
        let mut sw = ToggleAnimState {
            pos: Spring::liquid_thumb(0.0),
            morph: Spring::liquid_morph(0.0),
        };
        sw.pos.target = 1.0;
        let mut peak_morph = 0.0f32;
        for frame in 0..120 {
            sw.pos.step(1.0 / 60.0);
            let in_flight = (sw.pos.value - sw.pos.target).abs() > 0.045 || sw.pos.velocity.abs() > 0.35;
            sw.morph.target = if in_flight || frame < 8 { 1.0 } else { 0.0 };
            sw.morph.step(1.0 / 60.0);
            peak_morph = peak_morph.max(sw.morph.value);
        }
        assert!(peak_morph > 0.45, "expected switch crystal droplet to open, got {peak_morph}");
        assert!(sw.pos.is_settled());
        assert!(sw.morph.is_settled());
        assert_eq!(sw.morph.value, 0.0);
    }
}
