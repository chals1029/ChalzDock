use crate::config::AppConfig;
use crate::gfx::dcomp::{
    apply_dwm_acrylic, point_in_rect, rect_f, CompositionSurface, FontWeight, GfxContext,
    SurfaceRole, TextAlign, ThemeTokens,
};
use crate::i18n::{tr, tr_fmt};
use crate::overlays::catalog::{
    evaluate_math, evaluate_unit_conversion, match_spotlight_commands, AppCatalog,
    SpotlightCommandKind,
};
use crate::sys::file_search::{FileSearchHit, FileSearchService};
use std::collections::{HashMap, HashSet};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{
    ID2D1Bitmap1, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_LAYER_OPTIONS1_NONE,
    D2D1_LAYER_PARAMETERS1,
};
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;

pub const SPOTLIGHT_W: u32 = 560;
/// Fits `MAX_ROWS` rows plus every section header, so the list never needs to scroll.
pub const SPOTLIGHT_H: u32 = 532;

const MAX_ROWS: usize = 8;
const MAX_WINDOW_ROWS: usize = 3;
const MAX_FILE_ROWS: usize = 5;
const LIST_TOP: f32 = 66.0;
const ROW_H: f32 = 40.0;
const ROW_PITCH: f32 = 44.0;
const SECTION_H: f32 = 24.0;
/// Separates the web fallback from the section above it.
const FALLBACK_GAP: f32 = 8.0;

/// Brushed platinum used by the file glyphs.
const PLATINUM: (f32, f32, f32, f32) = (0.894, 0.894, 0.906, 0.94);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpotlightAction {
    FocusWindow {
        hwnd: isize,
        pid: u32,
    },
    OpenFile(String),
    RevealFile(String),
    Launch(String, String),
    CopyMath(String),
    CopyConversion(String),
    RunCommand(SpotlightCommandKind),
    KillApp {
        pid: u32,
        creation_time: u64,
        name: String,
        exe_stem: String,
    },
    WebSearch(String),
}

/// Open top-level window captured when Spotlight opens, most recently used first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpotOpenWindow {
    pub hwnd: isize,
    pub pid: u32,
    pub title: String,
    pub app_name: String,
    /// Executable path or shell target the app icon is extracted from.
    pub icon_target: String,
    pub is_minimized: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FileGlyph {
    Folder,
    Code,
    Text,
    Pdf,
    Sheet,
    Image,
    Media,
    Archive,
    Generic,
}

impl FileGlyph {
    fn for_file(ext: &str, is_dir: bool) -> Self {
        if is_dir {
            return Self::Folder;
        }
        match ext {
            "rs" | "js" | "jsx" | "ts" | "tsx" | "py" | "c" | "h" | "cc" | "cpp" | "hpp" | "cs"
            | "go" | "java" | "kt" | "swift" | "rb" | "php" | "lua" | "luau" | "sh" | "ps1"
            | "bat" | "cmd" | "sql" | "html" | "htm" | "css" | "scss" | "vue" | "svelte"
            | "json" | "toml" | "yaml" | "yml" | "xml" | "ini" => Self::Code,
            "txt" | "md" | "rtf" | "log" | "doc" | "docx" | "odt" | "pages" | "epub" => Self::Text,
            "pdf" => Self::Pdf,
            "xls" | "xlsx" | "xlsm" | "csv" | "tsv" | "ods" => Self::Sheet,
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "ico" | "heic" | "avif"
            | "tif" | "tiff" | "psd" => Self::Image,
            "mp4" | "mkv" | "mov" | "avi" | "webm" | "wmv" | "m4v" | "mp3" | "wav" | "flac"
            | "m4a" | "ogg" | "aac" | "opus" => Self::Media,
            "zip" | "7z" | "rar" | "tar" | "gz" | "xz" | "bz2" | "zst" | "iso" | "cab" => {
                Self::Archive
            }
            _ => Self::Generic,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SpotKind {
    Conversion,
    Math,
    Command,
    Kill,
    Window { minimized: bool },
    App,
    File(FileGlyph),
    Web,
}

const FILE_GROUP: u8 = 6;

impl SpotKind {
    /// Position of the row's group in the list, top to bottom.
    fn group(self) -> u8 {
        match self {
            Self::Conversion => 0,
            Self::Math => 1,
            Self::Kill => 2,
            Self::Command => 3,
            Self::Window { .. } => 4,
            Self::App => 5,
            Self::File(_) => FILE_GROUP,
            Self::Web => 7,
        }
    }

    /// Section label drawn above the first row of a group while a query is typed.
    fn section(self) -> Option<&'static str> {
        match self {
            Self::Window { .. } => Some(tr("spotlight.section.windows")),
            Self::App => Some(tr("spotlight.section.apps")),
            Self::File(_) => Some(tr("spotlight.section.files")),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
struct SpotRow {
    kind: SpotKind,
    title: String,
    subtitle: String,
    badge: String,
    icon_target: Option<String>,
    action: SpotlightAction,
}

pub struct SpotlightView {
    pub visible: bool,
    pub surface: CompositionSurface,
    pub w: f32,
    pub h: f32,
    open_anim: f32,
    query: String,
    cached_query: String,
    cached_entries_ver: u64,
    cached_files_ver: u64,
    mouse_pos: Option<(f32, f32)>,
    results: SpotResults,
    row_rects: Vec<D2D_RECT_F>,
    running_apps: Vec<(u32, u64, String, String)>,
    open_windows: Vec<SpotOpenWindow>,
    gpu_icons: HashMap<String, ID2D1Bitmap1>,
    fmt_input: IDWriteTextFormat,
    fmt_title: IDWriteTextFormat,
    fmt_sub: IDWriteTextFormat,
    fmt_sub_right: IDWriteTextFormat,
    fmt_section: IDWriteTextFormat,
    fmt_badge: IDWriteTextFormat,
}

impl SpotlightView {
    pub fn new(gfx: &GfxContext, hwnd: HWND, dpi_scale: f32, acrylic: bool) -> windows::core::Result<Self> {
        let pw = (SPOTLIGHT_W as f32 * dpi_scale).round() as u32;
        let ph = (SPOTLIGHT_H as f32 * dpi_scale).round() as u32;
        let surface = CompositionSurface::new(gfx, hwnd, pw, ph, dpi_scale)?;
        if acrylic {
            apply_dwm_acrylic(hwnd, true);
        }

        Ok(Self {
            visible: false,
            surface,
            w: SPOTLIGHT_W as f32,
            h: SPOTLIGHT_H as f32,
            open_anim: 1.0,
            query: String::new(),
            cached_query: String::new(),
            cached_entries_ver: u64::MAX,
            cached_files_ver: u64::MAX,
            mouse_pos: None,
            results: SpotResults::default(),
            row_rects: Vec::new(),
            running_apps: Vec::new(),
            open_windows: Vec::new(),
            gpu_icons: HashMap::new(),
            fmt_input: gfx.create_text_format(16.0, FontWeight::Normal, TextAlign::Left, false)?,
            fmt_title: gfx.create_text_format(13.0, FontWeight::SemiBold, TextAlign::Left, false)?,
            fmt_sub: gfx.create_text_format(11.0, FontWeight::Normal, TextAlign::Left, false)?,
            fmt_sub_right: gfx.create_text_format(11.0, FontWeight::Normal, TextAlign::Right, false)?,
            fmt_section: gfx.create_text_format(10.5, FontWeight::SemiBold, TextAlign::Left, false)?,
            fmt_badge: gfx.create_text_format(10.5, FontWeight::SemiBold, TextAlign::Right, false)?,
        })
    }

    pub fn reset_open(&mut self) {
        self.query.clear();
        self.cached_entries_ver = u64::MAX;
        self.results.reset_selection();
        self.mouse_pos = None;
        self.open_anim = 0.0;
        self.visible = true;
    }

    pub fn tick(&mut self, dt: f32) -> bool {
        step_open_anim(&mut self.open_anim, dt, 26.0)
    }

    pub fn invalidate_catalog(&mut self) {
        self.cached_entries_ver = u64::MAX;
    }

    pub fn set_running_apps(&mut self, apps: Vec<(u32, u64, String, String)>) {
        if self.running_apps != apps {
            self.running_apps = apps;
            self.cached_entries_ver = u64::MAX;
        }
    }

    pub fn set_open_windows(&mut self, windows: Vec<SpotOpenWindow>) {
        if self.open_windows != windows {
            self.open_windows = windows;
            self.cached_entries_ver = u64::MAX;
        }
    }

    /// Hovered row, plus whether the pointer is on that row's reveal button.
    fn hovered_part(&self) -> Option<(usize, bool)> {
        let (mx, my) = self.hover_point()?;
        let i = self
            .row_rects
            .iter()
            .position(|r| point_in_rect(mx, my, *r))?;
        let on_reveal = self.results.rows.get(i).is_some_and(SpotRow::is_file)
            && point_in_rect(mx, my, reveal_button_rect(self.row_rects[i]));
        Some((i, on_reveal))
    }

    fn hover_point(&self) -> Option<(f32, f32)> {
        self.mouse_pos.map(|(x, y)| self.inverse_open_point(x, y))
    }

    fn inverse_open_point(&self, x: f32, y: f32) -> (f32, f32) {
        inverse_spotlight_open_point(x, y, self.w, self.h, self.open_anim)
    }

    pub fn set_mouse(&mut self, pos: Option<(f32, f32)>) -> bool {
        let old_hov = self.hovered_part();
        self.mouse_pos = pos;
        let new_hov = self.hovered_part();
        old_hov != new_hov
    }

    pub fn on_char(&mut self, ch: char) {
        if ch == '\x08' {
            self.query.pop();
        } else if !ch.is_control() && self.query.len() < 72 {
            self.query.push(ch);
        } else {
            return;
        }
        self.results.reset_selection();
    }

    pub fn move_selection(&mut self, delta: isize) {
        self.results.move_selection(delta);
    }

    /// `reveal` (Ctrl+Enter) shows a selected file in Explorer; other rows ignore it.
    pub fn activate_selected(&self, reveal: bool) -> Option<SpotlightAction> {
        self.results.activate_selected(reveal)
    }

    pub fn on_click(&self, x: f32, y: f32) -> Option<SpotlightAction> {
        let (x, y) = self.inverse_open_point(x, y);
        spotlight_action_at(&self.results.rows, &self.row_rects, x, y)
    }

    /// Right-clicking a file row reveals it in Explorer.
    pub fn reveal_action_at(&self, x: f32, y: f32) -> Option<SpotlightAction> {
        let (x, y) = self.inverse_open_point(x, y);
        let i = self.row_rects.iter().position(|r| point_in_rect(x, y, *r))?;
        self.results.rows
            .get(i)
            .filter(|row| row.is_file())
            .map(|row| row.activate(true))
    }

    pub fn app_entry_at(&self, x: f32, y: f32) -> Option<(String, String)> {
        spotlight_app_entry_at(
            &self.results.rows,
            &self.row_rects,
            x,
            y,
            self.w,
            self.h,
            self.open_anim,
        )
    }

    fn rebuild_rows(&mut self, catalog: &AppCatalog, file_search: &FileSearchService) {
        let files = if searches_files(&self.query) {
            file_search.search(&self.query, MAX_FILE_ROWS)
        } else {
            Vec::new()
        };
        let rows = build_spotlight_rows(
            &self.query,
            catalog,
            &self.running_apps,
            std::process::id(),
            &self.open_windows,
            &files,
        );
        // Rows of another query are no selection worth keeping
        if self.query != self.cached_query {
            self.results.reset_selection();
        }
        self.results.refresh(rows);
    }

    pub fn render(
        &mut self,
        gfx: &GfxContext,
        cfg: &AppConfig,
        catalog: &mut AppCatalog,
        file_search: &FileSearchService,
    ) {
        let entries_ver = catalog.entries_version();
        let files_ver = file_search.index_version();
        if self.query != self.cached_query
            || entries_ver != self.cached_entries_ver
            || files_ver != self.cached_files_ver
        {
            self.rebuild_rows(catalog, file_search);
            self.cached_query = self.query.clone();
            self.cached_entries_ver = entries_ver;
            self.cached_files_ver = files_ver;
        }

        for row in &self.results.rows {
            if let Some(ref tgt) = row.icon_target {
                if !self.gpu_icons.contains_key(tgt) {
                    if let Some(raw) = catalog.get_icon_async(tgt) {
                        if let Ok(bmp) = gfx.load_bitmap_from_bgra(
                            &self.surface.dc,
                            raw.width,
                            raw.height,
                            &raw.bgra,
                        ) {
                            self.gpu_icons.insert(tgt.clone(), bmp);
                        }
                    }
                }
            }
        }

        let typed = !self.query.trim().is_empty();
        let layout = layout_rows(&self.results.rows, self.w, typed);
        self.row_rects = layout.rows;
        let hovered_part = self.hovered_part();
        self.surface.begin_draw();

        let animating_open = self.open_anim < 0.999;
        if animating_open {
            let t = self.open_anim.clamp(0.0, 1.0);
            let scale = 0.96 + 0.04 * t;
            let slide_y = (1.0 - t) * -10.0;
            let opacity = (t * 1.15).clamp(0.0, 1.0);
            let cx = self.w * 0.5;
            let cy = self.h * 0.35;
            let m = Matrix3x2 {
                M11: scale,
                M12: 0.0,
                M21: 0.0,
                M22: scale,
                M31: cx * (1.0 - scale),
                M32: cy * (1.0 - scale) + slide_y,
            };
            let params = D2D1_LAYER_PARAMETERS1 {
                contentBounds: rect_f(0.0, 0.0, self.w, self.h),
                geometricMask: std::mem::ManuallyDrop::new(None),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2::identity(),
                opacity,
                opacityBrush: std::mem::ManuallyDrop::new(None),
                layerOptions: D2D1_LAYER_OPTIONS1_NONE,
            };
            unsafe {
                self.surface.dc.SetTransform(&m);
                self.surface.dc.PushLayer(&params, None);
            }
        }

        let tokens = ThemeTokens::from_config(cfg);
        let alpha = if cfg.acrylic_backdrop { 0.20 } else { cfg.dock_opacity.clamp(0.42, 0.90) };
        let radius = if cfg.acrylic_backdrop { 10.0 } else { 16.0 };
        self.surface.draw_themed_glass(
            cfg,
            SurfaceRole::DenseOverlay,
            rect_f(0.0, 0.0, self.w, self.h),
            radius,
            alpha,
            false,
        );

        // Spotlight input row
        let search_col = if tokens.is_liquid {
            tokens.text_primary
        } else {
            (0.86, 0.89, 0.96, 0.95)
        };
        self.surface.stroke_ellipse(30.0, 29.0, 7.0, 7.0, 1.8, search_col);
        self.surface
            .draw_line(35.2, 34.2, 40.5, 39.5, 1.9, search_col);

        let placeholder = self.query.is_empty();
        let display_q = if placeholder {
            tr("spotlight.placeholder")
        } else {
            &self.query
        };
        self.surface.draw_text_themed(
            cfg,
            display_q,
            &self.fmt_input,
            rect_f(52.0, 10.0, self.w - 110.0, 42.0),
            if placeholder {
                tokens.text_muted
            } else {
                tokens.text_primary
            },
        );

        // Esc hint chip
        self.surface
            .fill_rounded_rect(rect_f(self.w - 54.0, 19.0, 38.0, 22.0), 6.0, (1.0, 1.0, 1.0, if tokens.is_liquid { 0.14 } else { 0.08 }));
        self.surface.draw_text_themed(
            cfg,
            "ESC",
            &self.fmt_badge,
            rect_f(self.w - 58.0, 19.0, 36.0, 22.0),
            tokens.text_secondary,
        );

        self.surface
            .draw_line(16.0, 58.0, self.w - 16.0, 58.0, 1.0, tokens.divider);

        // Results list
        for (y, label) in &layout.sections {
            self.surface.draw_text_themed(
                cfg,
                label,
                &self.fmt_section,
                rect_f(22.0, y + 5.0, self.w - 44.0, 16.0),
                tokens.text_muted,
            );
        }
        for (i, row) in self.results.rows.iter().enumerate() {
            let r = self.row_rects[i];
            let hovered = hovered_part.is_some_and(|(h, _)| h == i);
            let active = i == self.results.selected || hovered;

            if active {
                if tokens.is_liquid {
                    self.surface.draw_themed_card(cfg, r, 10.0, hovered);
                } else {
                    self.surface
                        .fill_rounded_rect(r, 10.0, (1.0, 1.0, 1.0, 0.12));
                    self.surface
                        .stroke_rounded_rect(r, 10.0, 1.0, (1.0, 1.0, 1.0, 0.14));
                }
            }

            let icon_r = rect_f(r.left + 10.0, r.top + 6.0, 28.0, 28.0);
            if let Some(bmp) = row.icon_target.as_ref().and_then(|t| self.gpu_icons.get(t)) {
                let minimized = row.kind == SpotKind::Window { minimized: true };
                self.surface
                    .draw_bitmap(bmp, icon_r, if minimized { 0.55 } else { 1.0 });
            } else {
                self.surface
                    .fill_rounded_rect(icon_r, 8.0, (1.0, 1.0, 1.0, 0.10));
                let cx = icon_r.left + 14.0;
                let cy = icon_r.top + 14.0;
                match row.kind {
                    SpotKind::Conversion => {
                        // Monochrome opposing arrows for offline unit conversion
                        self.surface.draw_line(cx - 5.5, cy - 2.6, cx + 5.5, cy - 2.6, 1.35, tokens.text_primary);
                        self.surface.draw_line(cx + 2.8, cy - 5.0, cx + 5.5, cy - 2.6, 1.35, tokens.text_primary);
                        self.surface.draw_line(cx + 5.5, cy + 2.6, cx - 5.5, cy + 2.6, 1.35, tokens.text_primary);
                        self.surface.draw_line(cx - 2.8, cy + 5.0, cx - 5.5, cy + 2.6, 1.35, tokens.text_primary);
                    }
                    SpotKind::Command => {
                        // Monochrome terminal prompt `>_`
                        self.surface.draw_line(cx - 5.2, cy - 3.6, cx - 1.2, cy, 1.45, tokens.text_primary);
                        self.surface.draw_line(cx - 5.2, cy + 3.6, cx - 1.2, cy, 1.45, tokens.text_primary);
                        self.surface.draw_line(cx + 0.5, cy + 3.6, cx + 5.2, cy + 3.6, 1.45, tokens.text_primary);
                    }
                    SpotKind::Kill => {
                        // Monochrome terminate cross inside ring
                        self.surface.stroke_ellipse(cx, cy, 6.2, 6.2, 1.3, tokens.text_primary);
                        self.surface.draw_line(cx - 2.8, cy - 2.8, cx + 2.8, cy + 2.8, 1.35, tokens.text_primary);
                        self.surface.draw_line(cx + 2.8, cy - 2.8, cx - 2.8, cy + 2.8, 1.35, tokens.text_primary);
                    }
                    SpotKind::File(glyph) => draw_file_glyph(&self.surface, glyph, cx, cy, PLATINUM),
                    SpotKind::Math | SpotKind::Web | SpotKind::App | SpotKind::Window { .. } => {
                        let glyph = match row.kind {
                            SpotKind::Math => "=".to_string(),
                            SpotKind::Web => "G".to_string(),
                            _ => row
                                .title
                                .chars()
                                .next()
                                .map(|c| c.to_ascii_uppercase().to_string())
                                .unwrap_or_else(|| "•".to_string()),
                        };
                        self.surface.draw_text_themed(
                            cfg,
                            &glyph,
                            &self.fmt_title,
                            rect_f(icon_r.left + 9.0, icon_r.top, 20.0, 28.0),
                            tokens.text_primary,
                        );
                    }
                }
            }

            self.surface.draw_text_themed(
                cfg,
                &row.title,
                &self.fmt_title,
                rect_f(r.left + 48.0, r.top + 3.0, r.right - r.left - 126.0, 18.0),
                tokens.text_primary,
            );
            self.surface.draw_text_themed(
                cfg,
                &row.subtitle,
                &self.fmt_sub,
                rect_f(r.left + 48.0, r.top + 21.0, r.right - r.left - 126.0, 16.0),
                tokens.text_secondary,
            );
            if active && row.is_file() {
                let button = reveal_button_rect(r);
                let on_reveal = hovered_part == Some((i, true));
                if on_reveal {
                    self.surface
                        .fill_rounded_rect(button, 8.0, tokens.active_pill_fill);
                }
                draw_reveal_glyph(
                    &self.surface,
                    (button.left + button.right) * 0.5,
                    (button.top + button.bottom) * 0.5,
                    if on_reveal {
                        tokens.text_primary
                    } else {
                        tokens.text_muted
                    },
                );
            } else {
                self.surface.draw_text_themed(
                    cfg,
                    &row.badge,
                    &self.fmt_badge,
                    rect_f(r.right - 74.0, r.top + 11.0, 62.0, 18.0),
                    tokens.text_muted,
                );
            }
        }

        // Quiet keyboard shortcut footer (Raycast / macOS Spotlight craft)
        let foot_y = self.h - 26.0;
        self.surface.draw_line(
            16.0,
            foot_y - 4.0,
            self.w - 16.0,
            foot_y - 4.0,
            1.0,
            tokens.divider,
        );
        let file_selected = self.results.rows.get(self.results.selected).is_some_and(SpotRow::is_file);
        self.surface.draw_text_themed(
            cfg,
            if file_selected {
                tr("spotlight.footer_hint_file")
            } else {
                tr("spotlight.footer_hint")
            },
            &self.fmt_sub,
            rect_f(18.0, foot_y, self.w - 150.0, 18.0),
            tokens.text_muted,
        );
        if searches_files(&self.query) && file_search.is_indexing() {
            self.surface.draw_text_themed(
                cfg,
                tr("spotlight.indexing"),
                &self.fmt_sub_right,
                rect_f(self.w - 130.0, foot_y, 100.0, 18.0),
                tokens.text_muted,
            );
            self.surface
                .fill_ellipse(self.w - 21.0, foot_y + 9.5, 2.2, 2.2, PLATINUM);
        }

        if animating_open {
            unsafe {
                self.surface.dc.PopLayer();
                self.surface.dc.SetTransform(&Matrix3x2::identity());
            }
        }

        self.surface.end_draw();
    }
}

impl SpotRow {
    fn is_file(&self) -> bool {
        matches!(self.kind, SpotKind::File(_))
    }

    fn activate(&self, reveal: bool) -> SpotlightAction {
        match &self.action {
            SpotlightAction::OpenFile(path) if reveal => SpotlightAction::RevealFile(path.clone()),
            action => action.clone(),
        }
    }
}

/// Rows on screen and the one `Enter` activates.
#[derive(Default)]
struct SpotResults {
    rows: Vec<SpotRow>,
    selected: usize,
    /// The user moved off the default row, so late results must not steal the selection.
    moved: bool,
}

impl SpotResults {
    fn reset_selection(&mut self) {
        self.selected = 0;
        self.moved = false;
    }

    fn move_selection(&mut self, delta: isize) {
        if self.rows.is_empty() {
            return;
        }
        let n = self.rows.len() as isize;
        self.selected = ((self.selected as isize + delta).rem_euclid(n)) as usize;
        self.moved = true;
    }

    fn activate_selected(&self, reveal: bool) -> Option<SpotlightAction> {
        self.rows.get(self.selected).map(|r| r.activate(reveal))
    }

    /// Takes fresh results for the same query. A row the user moved to stays selected, even when
    /// late results leave no room for it, so `Enter` never lands on a different row.
    fn refresh(&mut self, rows: Vec<SpotRow>) {
        let mut old = std::mem::replace(&mut self.rows, rows);
        if !self.moved || self.selected >= old.len() {
            self.selected = 0;
            return;
        }
        let kept = old.swap_remove(self.selected);
        self.selected = match self.rows.iter().position(|r| r.action == kept.action) {
            Some(at) => at,
            None => insert_kept_row(&mut self.rows, kept),
        };
    }
}

/// Puts `kept` back at the end of its own group and returns its index. On a full list the last file
/// row makes room, unless it is the only one; then the last row of the kept group does.
fn insert_kept_row(rows: &mut Vec<SpotRow>, kept: SpotRow) -> usize {
    if rows.len() >= MAX_ROWS {
        let last_of = |group: u8| rows.iter().rposition(|r| r.kind.group() == group);
        let victim = last_of(FILE_GROUP)
            .filter(|_| rows.iter().filter(|r| r.is_file()).count() > 1)
            .or_else(|| last_of(kept.kind.group()))
            .unwrap_or(rows.len() - 1);
        rows.remove(victim);
    }
    let at = rows
        .iter()
        .position(|r| r.kind.group() > kept.kind.group())
        .unwrap_or(rows.len());
    rows.insert(at, kept);
    at
}

struct SpotLayout {
    rows: Vec<D2D_RECT_F>,
    sections: Vec<(f32, &'static str)>,
}

fn layout_rows(rows: &[SpotRow], w: f32, show_sections: bool) -> SpotLayout {
    let mut layout = SpotLayout {
        rows: Vec::with_capacity(rows.len()),
        sections: Vec::new(),
    };
    let mut y = LIST_TOP;
    let mut current = None;
    for row in rows {
        let section = row.kind.section().filter(|_| show_sections);
        if section != current {
            match section {
                Some(label) => {
                    layout.sections.push((y, label));
                    y += SECTION_H;
                }
                None => y += FALLBACK_GAP,
            }
            current = section;
        }
        layout.rows.push(rect_f(12.0, y, w - 24.0, ROW_H));
        y += ROW_PITCH;
    }
    layout
}

fn reveal_button_rect(row: D2D_RECT_F) -> D2D_RECT_F {
    rect_f(row.right - 38.0, row.top + 6.0, 28.0, 28.0)
}

fn spotlight_action_at(
    rows: &[SpotRow],
    row_rects: &[D2D_RECT_F],
    x: f32,
    y: f32,
) -> Option<SpotlightAction> {
    let i = row_rects.iter().position(|r| point_in_rect(x, y, *r))?;
    let on_reveal = point_in_rect(x, y, reveal_button_rect(row_rects[i]));
    rows.get(i).map(|row| row.activate(on_reveal))
}

fn is_kill_query(query: &str) -> bool {
    query
        .trim_start()
        .get(..5)
        .is_some_and(|p| p.eq_ignore_ascii_case("kill "))
}

fn searches_files(query: &str) -> bool {
    query.trim().chars().nth(1).is_some() && !is_kill_query(query)
}

/// Exact > prefix > word start > substring. Both sides are already lowercase.
fn text_match_score(query: &str, text: &str) -> i32 {
    if query.is_empty() || text.is_empty() {
        return 0;
    }
    if text == query {
        return 100;
    }
    if text.starts_with(query) {
        return 85;
    }
    let mut found = false;
    for (at, _) in text.match_indices(query) {
        found = true;
        if text[..at]
            .chars()
            .next_back()
            .is_some_and(|c| !c.is_alphanumeric())
        {
            return 72;
        }
    }
    // One Latin letter occurs inside nearly every title, so it only matches word starts.
    let too_broad = query.len() == 1;
    if found && !too_broad {
        54
    } else {
        0
    }
}

/// Best matching windows; equal scores keep the most recently used window first.
fn match_open_windows<'a>(query: &str, windows: &'a [SpotOpenWindow]) -> Vec<&'a SpotOpenWindow> {
    let q = query.trim().to_lowercase();
    let mut scored: Vec<(i32, &SpotOpenWindow)> = windows
        .iter()
        .filter_map(|w| {
            let score = text_match_score(&q, &w.title.to_lowercase())
                .max(text_match_score(&q, &w.app_name.to_lowercase()));
            (score > 0).then_some((score, w))
        })
        .collect();
    scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    scored
        .into_iter()
        .take(MAX_WINDOW_ROWS)
        .map(|(_, w)| w)
        .collect()
}

/// Splits the free rows between `[commands, windows, apps, files]` so that every matching group
/// stays on screen, then hands leftovers out in the same order of importance.
fn share_rows(free: usize, available: [usize; 4]) -> [usize; 4] {
    const CMD: usize = 0;
    const WIN: usize = 1;
    const APP: usize = 2;
    const FILE: usize = 3;
    const TURNS: [usize; 20] = [
        CMD, WIN, APP, FILE, WIN, APP, FILE, WIN, FILE, APP, FILE, CMD, APP, FILE, CMD, APP, CMD,
        APP, APP, APP,
    ];
    let mut shares = [0; 4];
    let mut free = free;
    for group in TURNS {
        if free > 0 && shares[group] < available[group] {
            shares[group] += 1;
            free -= 1;
        }
    }
    shares
}

fn build_spotlight_rows(
    raw_query: &str,
    catalog: &AppCatalog,
    running_apps: &[(u32, u64, String, String)],
    self_pid: u32,
    open_windows: &[SpotOpenWindow],
    files: &[FileSearchHit],
) -> Vec<SpotRow> {
    let mut rows = Vec::new();
    let q = raw_query.trim();

    if let Some(conv) = evaluate_unit_conversion(q) {
        rows.push(SpotRow {
            kind: SpotKind::Conversion,
            title: conv.display,
            subtitle: conv.subtitle,
            badge: "CONV".to_string(),
            icon_target: None,
            action: SpotlightAction::CopyConversion(conv.copy_value),
        });
    }

    if let Some(ans) = evaluate_math(q) {
        rows.push(SpotRow {
            kind: SpotKind::Math,
            title: format!("= {}", ans),
            subtitle: tr_fmt("spotlight.calc_subtitle", &[("query", q)]),
            badge: "CALC".to_string(),
            icon_target: None,
            action: SpotlightAction::CopyMath(ans),
        });
    }

    let q_lower = q.to_ascii_lowercase();
    if let Some(filter_raw) = q_lower.strip_prefix("kill ") {
        let filter = filter_raw.trim();
        if !filter.is_empty() {
            let mut seen_pids = HashSet::new();
            for (pid, creation_time, name, exe_stem) in running_apps {
                if *pid == 0
                    || *pid == self_pid
                    || *creation_time == 0
                    || !seen_pids.insert(*pid)
                {
                    continue;
                }
                if name.to_ascii_lowercase().contains(filter)
                    || exe_stem.to_ascii_lowercase().contains(filter)
                {
                    let pid_str = pid.to_string();
                    rows.push(SpotRow {
                        kind: SpotKind::Kill,
                        title: tr_fmt("spotlight.kill_title", &[("name", name)]),
                        subtitle: tr_fmt("spotlight.kill_subtitle", &[("pid", &pid_str)]),
                        badge: "KILL".to_string(),
                        icon_target: None,
                        action: SpotlightAction::KillApp {
                            pid: *pid,
                            creation_time: *creation_time,
                            name: name.clone(),
                            exe_stem: exe_stem.clone(),
                        },
                    });
                    if seen_pids.len() >= 4 || rows.len() >= MAX_ROWS {
                        break;
                    }
                }
            }
        }
    }

    let kill_mode = is_kill_query(raw_query);
    let commands = match_spotlight_commands(q);
    let windows = if q.is_empty() || kill_mode {
        Vec::new()
    } else {
        match_open_windows(q, open_windows)
    };
    let files = if searches_files(raw_query) { files } else { &[] };
    let mut apps = catalog.search(q, MAX_ROWS + 3);
    // Destructive power commands must only match via exact aliases in match_spotlight_commands.
    apps.retain(|m| {
        !matches!(
            m.target.as_str(),
            "action:lock" | "action:restart" | "action:shutdown"
        )
    });

    let free = MAX_ROWS.saturating_sub(rows.len());
    let [command_rows, window_rows, app_rows, file_rows] = share_rows(
        free,
        [commands.len(), windows.len(), apps.len(), files.len()],
    );

    for cmd in commands.into_iter().take(command_rows) {
        rows.push(SpotRow {
            kind: SpotKind::Command,
            title: cmd.title,
            subtitle: cmd.subtitle,
            badge: "CMD".to_string(),
            icon_target: None,
            action: SpotlightAction::RunCommand(cmd.kind),
        });
    }

    for win in windows.into_iter().take(window_rows) {
        rows.push(SpotRow {
            kind: SpotKind::Window {
                minimized: win.is_minimized,
            },
            title: win.title.clone(),
            subtitle: if win.is_minimized {
                tr_fmt("spotlight.window_minimized", &[("app", &win.app_name)])
            } else {
                win.app_name.clone()
            },
            badge: tr("spotlight.badge_switch").to_string(),
            icon_target: Some(win.icon_target.clone()),
            action: SpotlightAction::FocusWindow {
                hwnd: win.hwnd,
                pid: win.pid,
            },
        });
    }

    for m in apps.into_iter().take(app_rows) {
        let badge = if m.is_pinned {
            "PINNED"
        } else if m.is_system {
            "SYSTEM"
        } else {
            "APP"
        };
        rows.push(SpotRow {
            kind: SpotKind::App,
            title: m.name.clone(),
            subtitle: m.subtitle.clone(),
            badge: badge.to_string(),
            icon_target: Some(m.target.clone()),
            action: SpotlightAction::Launch(m.target, m.name),
        });
    }

    for hit in files.iter().take(file_rows) {
        rows.push(SpotRow {
            kind: SpotKind::File(FileGlyph::for_file(&hit.ext, hit.is_dir)),
            title: hit.name.clone(),
            subtitle: hit.parent_display.clone(),
            badge: if hit.is_dir {
                tr("spotlight.badge_folder").to_string()
            } else if hit.ext.chars().count() <= 6 {
                hit.ext.to_uppercase()
            } else {
                String::new()
            },
            icon_target: None,
            action: SpotlightAction::OpenFile(hit.path.clone()),
        });
    }

    if !q.is_empty() && rows.len() < MAX_ROWS {
        rows.push(SpotRow {
            kind: SpotKind::Web,
            title: tr_fmt("spotlight.web_title", &[("query", q)]),
            subtitle: tr("spotlight.web_subtitle").to_string(),
            badge: "WEB".to_string(),
            icon_target: None,
            action: SpotlightAction::WebSearch(q.to_string()),
        });
    }

    rows
}

type Rgba = (f32, f32, f32, f32);

fn draw_polyline(s: &CompositionSurface, points: &[(f32, f32)], width: f32, col: Rgba) {
    for pair in points.windows(2) {
        s.draw_line(pair[0].0, pair[0].1, pair[1].0, pair[1].1, width, col);
    }
}

/// Monochrome file-type glyph centred on `(cx, cy)`, about 14px tall.
fn draw_file_glyph(s: &CompositionSurface, glyph: FileGlyph, cx: f32, cy: f32, col: Rgba) {
    const W: f32 = 1.25;
    let line = |x0: f32, y0: f32, x1: f32, y1: f32| {
        s.draw_line(cx + x0, cy + y0, cx + x1, cy + y1, W, col);
    };
    match glyph {
        FileGlyph::Folder => {
            s.stroke_rounded_rect(rect_f(cx - 7.0, cy - 3.6, 14.0, 9.4), 1.8, W, col);
            draw_polyline(
                s,
                &[
                    (cx - 6.4, cy - 3.2),
                    (cx - 6.4, cy - 5.8),
                    (cx - 1.8, cy - 5.8),
                    (cx + 0.4, cy - 3.6),
                ],
                W,
                col,
            );
            return;
        }
        FileGlyph::Image => {
            s.stroke_rounded_rect(rect_f(cx - 7.0, cy - 5.5, 14.0, 11.0), 2.2, W, col);
            s.fill_ellipse(cx - 3.2, cy - 2.0, 1.25, 1.25, col);
            draw_polyline(
                s,
                &[
                    (cx - 5.2, cy + 4.0),
                    (cx - 1.4, cy + 0.6),
                    (cx + 0.6, cy + 2.4),
                    (cx + 3.0, cy - 0.6),
                    (cx + 6.2, cy + 3.0),
                ],
                W,
                col,
            );
            return;
        }
        FileGlyph::Media => {
            s.stroke_rounded_rect(rect_f(cx - 7.0, cy - 5.5, 14.0, 11.0), 2.2, W, col);
            s.fill_triangle(
                (cx - 1.8, cy - 2.7),
                (cx - 1.8, cy + 2.7),
                (cx + 2.8, cy),
                col,
            );
            return;
        }
        FileGlyph::Archive => {
            s.stroke_rounded_rect(rect_f(cx - 7.0, cy - 5.8, 14.0, 4.0), 1.2, W, col);
            draw_polyline(
                s,
                &[
                    (cx - 5.8, cy - 1.8),
                    (cx - 5.8, cy + 5.8),
                    (cx + 5.8, cy + 5.8),
                    (cx + 5.8, cy - 1.8),
                ],
                W,
                col,
            );
            line(-2.0, 1.2, 2.0, 1.2);
            return;
        }
        _ => {}
    }

    // Page with a folded corner
    draw_polyline(
        s,
        &[
            (cx + 1.6, cy - 7.0),
            (cx - 5.4, cy - 7.0),
            (cx - 5.4, cy + 7.0),
            (cx + 5.4, cy + 7.0),
            (cx + 5.4, cy - 3.2),
            (cx + 1.6, cy - 7.0),
            (cx + 1.6, cy - 3.2),
            (cx + 5.4, cy - 3.2),
        ],
        W,
        col,
    );
    match glyph {
        FileGlyph::Code => {
            draw_polyline(
                s,
                &[(cx - 1.0, cy - 0.4), (cx - 3.2, cy + 1.9), (cx - 1.0, cy + 4.2)],
                W,
                col,
            );
            draw_polyline(
                s,
                &[(cx + 1.0, cy - 0.4), (cx + 3.2, cy + 1.9), (cx + 1.0, cy + 4.2)],
                W,
                col,
            );
        }
        FileGlyph::Text => {
            line(-3.0, -0.4, 3.0, -0.4);
            line(-3.0, 2.0, 3.0, 2.0);
            line(-3.0, 4.4, 1.0, 4.4);
        }
        FileGlyph::Pdf => {
            // Solid title band over one text line sets a PDF apart from plain documents
            s.fill_rounded_rect(rect_f(cx - 3.4, cy - 0.8, 6.8, 3.2), 0.8, col);
            line(-3.0, 4.6, 3.0, 4.6);
        }
        FileGlyph::Sheet => {
            s.stroke_rounded_rect(rect_f(cx - 3.2, cy - 0.8, 6.4, 5.4), 0.6, 1.1, col);
            line(0.0, -0.8, 0.0, 4.6);
            line(-3.2, 1.9, 3.2, 1.9);
        }
        _ => {}
    }
}

/// Folder with an arrow: "show in Explorer".
fn draw_reveal_glyph(s: &CompositionSurface, cx: f32, cy: f32, col: Rgba) {
    const W: f32 = 1.3;
    draw_polyline(
        s,
        &[
            (cx - 0.6, cy + 5.4),
            (cx - 6.6, cy + 5.4),
            (cx - 6.6, cy - 5.4),
            (cx - 2.2, cy - 5.4),
            (cx - 0.2, cy - 3.2),
            (cx + 6.0, cy - 3.2),
            (cx + 6.0, cy - 0.8),
        ],
        W,
        col,
    );
    s.draw_line(cx - 1.4, cy + 2.4, cx + 6.6, cy + 2.4, W, col);
    draw_polyline(
        s,
        &[(cx + 3.8, cy - 0.4), (cx + 6.6, cy + 2.4), (cx + 3.8, cy + 5.2)],
        W,
        col,
    );
}

fn inverse_spotlight_open_point(x: f32, y: f32, w: f32, h: f32, open_anim: f32) -> (f32, f32) {
    if open_anim >= 0.999 {
        return (x, y);
    }
    let t = open_anim.clamp(0.0, 1.0);
    let scale = 0.96 + 0.04 * t;
    let slide_y = (1.0 - t) * -10.0;
    let cx = w * 0.5;
    let cy = h * 0.35;
    (cx + (x - cx) / scale, cy + (y - slide_y - cy) / scale)
}

fn spotlight_app_entry_at(
    rows: &[SpotRow],
    row_rects: &[D2D_RECT_F],
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    open_anim: f32,
) -> Option<(String, String)> {
    let (x, y) = inverse_spotlight_open_point(x, y, w, h, open_anim);
    for (i, r) in row_rects.iter().enumerate() {
        if point_in_rect(x, y, *r) {
            if let Some(SpotRow {
                action: SpotlightAction::Launch(target, name),
                ..
            }) = rows.get(i)
            {
                let trimmed = target.trim();
                if !trimmed.is_empty() && !trimmed.to_ascii_lowercase().starts_with("action:") {
                    return Some((target.clone(), name.clone()));
                }
            }
            return None;
        }
    }
    None
}

fn step_open_anim(open_anim: &mut f32, dt: f32, rate: f32) -> bool {
    if *open_anim >= 1.0 {
        return false;
    }
    let dt_c = dt.clamp(0.0, 0.05);
    *open_anim += (1.0 - *open_anim) * (1.0 - (-rate * dt_c).exp());
    if *open_anim >= 0.996 {
        *open_anim = 1.0;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::{
        build_spotlight_rows, layout_rows, match_open_windows, reveal_button_rect, searches_files,
        share_rows, spotlight_action_at, spotlight_app_entry_at, step_open_anim, FileGlyph,
        SpotKind, SpotOpenWindow, SpotResults, SpotRow, SpotlightAction, MAX_ROWS, SPOTLIGHT_H,
        SPOTLIGHT_W,
    };
    use crate::overlays::catalog::{AppCatalog, SpotlightCommandKind};
    use crate::sys::file_search::FileSearchHit;

    fn window(hwnd: isize, title: &str, app: &str) -> SpotOpenWindow {
        SpotOpenWindow {
            hwnd,
            pid: 7,
            title: title.into(),
            app_name: app.into(),
            icon_target: format!(r"C:\Apps\{app}.exe"),
            is_minimized: false,
        }
    }

    fn file(name: &str) -> FileSearchHit {
        FileSearchHit {
            name: name.into(),
            path: format!(r"C:\Users\me\Documents\{name}"),
            parent_display: "Documents".into(),
            ext: name.rsplit_once('.').map(|(_, e)| e.into()).unwrap_or_default(),
            is_dir: !name.contains('.'),
            modified_secs: 0,
            score: 1,
        }
    }

    #[test]
    fn open_windows_rank_exact_prefix_word_then_substring() {
        let windows = [
            window(1, "Unreported", "Word"),
            window(2, "Q3 report - Draft", "Word"),
            window(3, "Report card", "Excel"),
            window(4, "report", "Notepad"),
            window(5, "Inbox", "Mail"),
        ];
        let ids = |q: &str| -> Vec<isize> {
            match_open_windows(q, &windows).iter().map(|w| w.hwnd).collect()
        };
        assert_eq!(ids("Report"), [4, 3, 2], "three best matches, best first");
        assert_eq!(ids("mail"), [5], "app names match too");
        assert_eq!(ids("word"), [1, 2], "ties keep most recently used order");
        assert_eq!(ids("d"), [2], "one letter only matches word starts");
        assert!(ids("").is_empty());

        let chinese = [window(9, "季度报告", "记事本")];
        assert_eq!(match_open_windows("报", &chinese).len(), 1);
    }

    #[test]
    fn window_rows_need_a_query_and_switch_to_their_window() {
        let catalog = AppCatalog::default();
        let mut windows = vec![window(41, "Budget.xlsx", "Excel"), window(42, "Notes", "Notepad")];
        windows[0].is_minimized = true;

        assert!(build_spotlight_rows("", &catalog, &[], 1, &windows, &[]).is_empty());

        let rows = build_spotlight_rows("b", &catalog, &[], 1, &windows, &[]);
        assert_eq!(rows[0].kind, SpotKind::Window { minimized: true });
        assert_eq!(rows[0].title, "Budget.xlsx");
        assert_eq!(rows[0].subtitle, "Excel  •  Minimized");
        assert_eq!(rows[0].badge, "Switch");
        assert_eq!(
            rows[0].activate(true),
            SpotlightAction::FocusWindow { hwnd: 41, pid: 7 },
            "Ctrl+Enter only changes file rows"
        );

        let kill = build_spotlight_rows("kill notes", &catalog, &[], 1, &windows, &[file("notes.txt")]);
        assert!(!kill
            .iter()
            .any(|r| r.is_file() || matches!(r.kind, SpotKind::Window { .. })));
    }

    #[test]
    fn file_rows_open_on_enter_and_reveal_on_ctrl_enter() {
        assert!(!searches_files("a"));
        assert!(!searches_files(" kill notes"));
        assert!(searches_files("ab"));

        let catalog = AppCatalog::default();
        let hits = [file("plan.pdf"), file("plans"), file("plan.rs")];
        let rows = build_spotlight_rows("plan", &catalog, &[], 1, &[], &hits);
        assert_eq!(rows.len(), 4, "three files and the web fallback");
        assert_eq!(rows[0].kind, SpotKind::File(FileGlyph::Pdf));
        assert_eq!(rows[0].badge, "PDF");
        assert_eq!(rows[0].subtitle, "Documents");
        assert_eq!(rows[1].kind, SpotKind::File(FileGlyph::Folder));
        assert_eq!(rows[1].badge, "Folder");
        assert_eq!(rows[2].kind, SpotKind::File(FileGlyph::Code));

        let path = r"C:\Users\me\Documents\plan.pdf".to_string();
        assert_eq!(rows[0].activate(false), SpotlightAction::OpenFile(path.clone()));
        assert_eq!(rows[0].activate(true), SpotlightAction::RevealFile(path.clone()));

        // The row body opens the file; its inline folder button reveals it.
        let rects = layout_rows(&rows, SPOTLIGHT_W as f32, true).rows;
        let button = reveal_button_rect(rects[0]);
        let y = (button.top + button.bottom) * 0.5;
        assert_eq!(
            spotlight_action_at(&rows, &rects, 100.0, y),
            Some(SpotlightAction::OpenFile(path.clone()))
        );
        assert_eq!(
            spotlight_action_at(&rows, &rects, button.left + 14.0, y),
            Some(SpotlightAction::RevealFile(path))
        );
    }

    #[test]
    fn every_matching_group_stays_visible_and_fits_the_panel() {
        assert_eq!(share_rows(8, [4, 3, 8, 5]), [1, 3, 2, 2]);
        assert_eq!(share_rows(8, [0, 0, 8, 5]), [0, 0, 4, 4]);
        assert_eq!(share_rows(8, [0, 0, 8, 0]), [0, 0, 8, 0]);
        assert_eq!(share_rows(8, [1, 0, 0, 2]), [1, 0, 0, 2]);

        let row = |kind| SpotRow {
            kind,
            title: String::new(),
            subtitle: String::new(),
            badge: String::new(),
            icon_target: None,
            action: SpotlightAction::CopyMath(String::new()),
        };
        // Tallest possible list: every section header plus the web fallback gap.
        let mut kinds = vec![SpotKind::Math, SpotKind::Window { minimized: false }];
        kinds.extend([SpotKind::App; 2]);
        kinds.extend([SpotKind::File(FileGlyph::Text); 3]);
        kinds.push(SpotKind::Web);
        assert_eq!(kinds.len(), MAX_ROWS);
        let rows: Vec<_> = kinds.into_iter().map(row).collect();
        let layout = layout_rows(&rows, SPOTLIGHT_W as f32, true);
        assert_eq!(layout.sections.len(), 3);
        let footer_line = SPOTLIGHT_H as f32 - 30.0;
        assert!(layout.rows.last().unwrap().bottom <= footer_line - 4.0);

        assert!(layout_rows(&rows, SPOTLIGHT_W as f32, false).sections.is_empty());
    }

    #[test]
    fn late_results_keep_the_selected_row() {
        let catalog = AppCatalog::default();
        let before = build_spotlight_rows("plan", &catalog, &[], 1, &[], &[file("plan.pdf")]);
        let after =
            build_spotlight_rows("plan", &catalog, &[], 1, &[], &[file("plan"), file("plan.pdf")]);
        let picked = before[0].action.clone();

        // Untouched: the best match stays selected
        let mut results = SpotResults::default();
        results.refresh(before.clone());
        results.refresh(after.clone());
        assert_eq!(results.selected, 0);

        // Moved away and back onto the first row: the selection follows it down
        results.refresh(before);
        results.move_selection(1);
        results.move_selection(-1);
        results.refresh(after);
        assert_eq!(results.selected, 1);
        assert_eq!(results.activate_selected(false), Some(picked));
    }

    #[test]
    fn late_file_results_never_redirect_enter_from_a_lower_app_row() {
        let catalog = AppCatalog::default();
        for i in 1..=8 {
            catalog.scan_apps_folder_entry_for_test(&format!("Plan {i}"), &format!("Plan{i}!App"));
        }
        let build = |files: &[FileSearchHit]| {
            build_spotlight_rows("plan", &catalog, &[], 1, &[], files)
        };
        let is_app = |r: &&SpotRow| r.kind == SpotKind::App;
        let files: Vec<_> = (1..=5).map(|i| file(&format!("plan{i}.pdf"))).collect();
        let late = build(&files);
        assert_eq!(late.iter().filter(is_app).count(), 4, "files take half of the list");

        for row in 4..8 {
            let mut results = SpotResults::default();
            results.refresh(build(&[]));
            assert_eq!(results.rows.iter().filter(is_app).count(), 8);
            results.move_selection(row);
            let picked = results.activate_selected(false);
            assert_eq!(picked, Some(results.rows[row as usize].action.clone()));
            assert!(late.iter().all(|r| Some(&r.action) != picked.as_ref()), "evicted");

            // The index keeps publishing versions while it is being built
            for _ in 0..3 {
                results.refresh(build(&files));
                assert_eq!(results.activate_selected(false), picked);
                assert_eq!(results.rows.len(), MAX_ROWS);
                assert_eq!(results.selected, 4, "at the end of the app section");
                assert_eq!(results.rows.iter().filter(is_app).count(), 5);
                assert_eq!(results.rows.iter().filter(|r| r.is_file()).count(), 3);
                assert_eq!(layout_rows(&results.rows, SPOTLIGHT_W as f32, true).sections.len(), 2);
            }

            // A single late file stays visible too
            results.refresh(build(&files[..1]));
            assert_eq!(results.activate_selected(false), picked);
            assert_eq!(results.rows.iter().filter(|r| r.is_file()).count(), 1);
            assert_eq!(results.rows.len(), MAX_ROWS);
        }

        // Typing starts over at the best match
        let mut results = SpotResults::default();
        results.refresh(build(&[]));
        results.move_selection(5);
        results.reset_selection();
        results.refresh(build(&files));
        assert_eq!(results.selected, 0);
    }

    #[test]
    fn spotlight_open_anim_settles_to_idle() {
        let mut anim = 0.0f32;
        let mut frames = 0;
        while step_open_anim(&mut anim, 1.0 / 60.0, 26.0) {
            frames += 1;
            assert!(frames < 60, "open_anim should settle well under 1s");
        }
        assert_eq!(anim, 1.0);
        assert!(
            (9..=18).contains(&frames),
            "expected ~170ms (9-18 frames at 60fps), got {frames}"
        );
        assert!(!step_open_anim(&mut anim, 1.0 / 60.0, 26.0));
    }

    #[test]
    fn spotlight_rows_include_conv_cmd_and_safe_kill() {
        let catalog = AppCatalog::start(&[]);
        let running = vec![
            (0, 100, "System Idle".to_string(), "idle".to_string()),
            (4242, 200, "ChalzDock".to_string(), "chalzdock".to_string()),
            (1001, 300, "Notepad".to_string(), "notepad".to_string()),
            (1001, 300, "Notepad Duplicate".to_string(), "notepad".to_string()),
            (1002, 400, "Notepad++".to_string(), "notepad++".to_string()),
            (1003, 0, "Unknown Time App".to_string(), "notepad".to_string()),
        ];

        // CONV row appears at top
        let conv_rows = build_spotlight_rows("10 km to mi", &catalog, &running, 4242, &[], &[]);
        assert_eq!(conv_rows[0].badge, "CONV");
        assert!(matches!(conv_rows[0].action, SpotlightAction::CopyConversion(ref v) if v == "6.2137"));

        // Destructive power commands MUST NOT leak from fuzzy catalog matches (e.g. "resta" / "shut")
        let partial_restart = build_spotlight_rows("resta", &catalog, &running, 4242, &[], &[]);
        assert!(
            !partial_restart
                .iter()
                .any(|r| matches!(r.action, SpotlightAction::RunCommand(SpotlightCommandKind::Restart))
                    || matches!(&r.action, SpotlightAction::Launch(t, _) if t == "action:restart")),
            "partial query 'resta' must never surface Restart"
        );
        let partial_shutdown = build_spotlight_rows("shut", &catalog, &running, 4242, &[], &[]);
        assert!(
            !partial_shutdown
                .iter()
                .any(|r| matches!(r.action, SpotlightAction::RunCommand(SpotlightCommandKind::Shutdown))
                    || matches!(&r.action, SpotlightAction::Launch(t, _) if t == "action:shutdown")),
            "partial query 'shut' must never surface Shutdown"
        );

        // CMD row appears for exact system commands
        let cmd_rows = build_spotlight_rows("empty bin", &catalog, &running, 4242, &[], &[]);
        assert_eq!(cmd_rows[0].badge, "CMD");
        assert_eq!(
            cmd_rows[0].action,
            SpotlightAction::RunCommand(SpotlightCommandKind::EmptyRecycleBin)
        );

        // KILL row requires explicit "kill " prefix
        let no_kill = build_spotlight_rows("notepad", &catalog, &running, 4242, &[], &[]);
        assert!(!no_kill.iter().any(|r| r.badge == "KILL"));

        // KILL row skips pid 0, self_pid, and zero creation_time; deduplicates by pid
        let kill_self = build_spotlight_rows("kill chalz", &catalog, &running, 4242, &[], &[]);
        assert!(!kill_self.iter().any(|r| r.badge == "KILL"));

        let kill_notes = build_spotlight_rows("kill note", &catalog, &running, 4242, &[], &[]);
        let kills: Vec<_> = kill_notes.iter().filter(|r| r.badge == "KILL").collect();
        assert_eq!(kills.len(), 2);
        assert_eq!(kills[0].title, "Quit Notepad");
        assert_eq!(
            kills[0].action,
            SpotlightAction::KillApp {
                pid: 1001,
                creation_time: 300,
                name: "Notepad".to_string(),
                exe_stem: "notepad".to_string(),
            }
        );
        assert_eq!(kills[1].title, "Quit Notepad++");
    }

    #[test]
    fn spotlight_rows_never_exceed_the_panel_when_all_categories_match() {
        let catalog = AppCatalog::start(&[]);
        let running = vec![
            (101, 500, "Settings Helper".to_string(), "settings".to_string()),
            (102, 600, "Settings Sync".to_string(), "sync".to_string()),
        ];
        // Matches multiple built-in apps + commands + web fallback
        let rows = build_spotlight_rows("se", &catalog, &running, 4242, &[], &[]);
        assert!(rows.len() <= MAX_ROWS, "expected at most {MAX_ROWS} rows, got {}", rows.len());
        let empty_rows = build_spotlight_rows("", &catalog, &running, 4242, &[], &[]);
        assert!(
            empty_rows.len() <= MAX_ROWS,
            "expected at most {MAX_ROWS} rows on empty query, got {}",
            empty_rows.len()
        );
    }

    #[test]
    fn spotlight_right_click_hits_only_real_launch_app_rows() {
        let rows = vec![
            SpotRow {
                kind: SpotKind::Math,
                title: "= 4".into(),
                subtitle: "2+2".into(),
                badge: "CALC".into(),
                icon_target: None,
                action: SpotlightAction::CopyMath("4".into()),
            },
            SpotRow {
                kind: SpotKind::Command,
                title: "Empty Recycle Bin".into(),
                subtitle: "Command".into(),
                badge: "CMD".into(),
                icon_target: None,
                action: SpotlightAction::RunCommand(SpotlightCommandKind::EmptyRecycleBin),
            },
            SpotRow {
                kind: SpotKind::App,
                title: "Notepad".into(),
                subtitle: "App".into(),
                badge: "APP".into(),
                icon_target: Some(r"C:\Windows\notepad.exe".into()),
                action: SpotlightAction::Launch(r"C:\Windows\notepad.exe".into(), "Notepad".into()),
            },
            SpotRow {
                kind: SpotKind::App,
                title: "Color Picker".into(),
                subtitle: "Quick Tool".into(),
                badge: "SYSTEM".into(),
                icon_target: Some("action:color_picker".into()),
                action: SpotlightAction::Launch("action:color_picker".into(), "Color Picker".into()),
            },
            SpotRow {
                kind: SpotKind::Web,
                title: "Search Google".into(),
                subtitle: "Web".into(),
                badge: "WEB".into(),
                icon_target: None,
                action: SpotlightAction::WebSearch("notepad".into()),
            },
        ];
        let w = SPOTLIGHT_W as f32;
        let h = SPOTLIGHT_H as f32;
        let rects = layout_rows(&rows, w, true).rows;

        let center_of = |i: usize| {
            (
                (rects[i].left + rects[i].right) * 0.5,
                (rects[i].top + rects[i].bottom) * 0.5,
            )
        };

        // Math, Command, internal action:*, and Web rows return None
        let (mx, my) = center_of(0);
        assert_eq!(spotlight_app_entry_at(&rows, &rects, mx, my, w, h, 1.0), None);
        let (cx, cy) = center_of(1);
        assert_eq!(spotlight_app_entry_at(&rows, &rects, cx, cy, w, h, 1.0), None);
        let (tx, ty) = center_of(3);
        assert_eq!(spotlight_app_entry_at(&rows, &rects, tx, ty, w, h, 1.0), None);
        let (wx, wy) = center_of(4);
        assert_eq!(spotlight_app_entry_at(&rows, &rects, wx, wy, w, h, 1.0), None);

        // Real Launch app row returns Some((target, name))
        let (ax, ay) = center_of(2);
        assert_eq!(
            spotlight_app_entry_at(&rows, &rects, ax, ay, w, h, 1.0),
            Some((r"C:\Windows\notepad.exe".into(), "Notepad".into()))
        );

        // Respects inverse_open_point mid-animation
        let t = 0.5f32;
        let scale = 0.96 + 0.04 * t;
        let slide_y = (1.0 - t) * -10.0;
        let screen_x = w * 0.5 + (ax - w * 0.5) * scale;
        let screen_y = h * 0.35 + (ay - h * 0.35) * scale + slide_y;
        assert_eq!(
            spotlight_app_entry_at(&rows, &rects, screen_x, screen_y, w, h, t),
            Some((r"C:\Windows\notepad.exe".into(), "Notepad".into()))
        );
    }
}
