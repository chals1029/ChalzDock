use crate::ai::oauth::{start_sign_in, AuthToastEvent};
use crate::ai::quota::AiQuotaManager;
use crate::ai::store::{AccountSlot, AiAccountStore, AiProvider, MAX_SLOTS_PER_PROVIDER};
use crate::config::AppConfig;
use crate::gfx::dcomp::{
    point_in_rect, rect_f, CompositionSurface, FontWeight, GfxContext, SurfaceRole, TextAlign,
};
use crate::gfx::spring::Spring;
use crate::shell::windows::launch_target;
use crate::sys::audio::AudioState;
use crate::sys::media::MediaSnapshot;
use crate::sys::power::PowerEvent;
use crate::sys::shelf::{ShelfKind, ShelfStore, MAX_SHELF_ITEMS};
use crate::sys::updater::UpdateStatus;
pub use crate::sys::weather::{WeatherLocation, WeatherSearchState};
use crate::sys::weather::{WeatherKind, WeatherSnapshot};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;

pub const ISLAND_HOST_W: u32 = 460;
pub const ISLAND_HOST_H: u32 = 410;

const IDLE_NOTCH_W: f32 = 128.0;
const IDLE_NOTCH_H: f32 = 34.0;
const IDLE_NOTCH_TOP_Y: f32 = -14.0;
const COMPACT_W: f32 = 308.0;
const COMPACT_H: f32 = 46.0;
const EXPANDED_W: f32 = 420.0;
const MEDIA_EXPANDED_H: f32 = 216.0;
const WEATHER_EXPANDED_H: f32 = 382.0;
const TIMER_EXPANDED_H: f32 = 226.0;
const WIDGET_EXPANDED_H: f32 = 302.0;
const SHELF_EXPANDED_H: f32 = 326.0;
const SHELF_VISIBLE_ROWS: usize = 5;
const SHELF_ROW_H: f32 = 40.0;
const SHELF_ROW_GAP: f32 = 5.0;
const WEATHER_SEARCH_MAX_QUERY_CHARS: usize = 48;
const WEATHER_SEARCH_CARET_BLINK_MS: u128 = 530;
const WEATHER_SEARCH_ROW_H: f32 = 38.0;
const WEATHER_SEARCH_ROW_GAP: f32 = 4.0;
const VK_BACK: u32 = 0x08;
const VK_RETURN: u32 = 0x0D;
const VK_ESCAPE: u32 = 0x1B;
const VK_UP: u32 = 0x26;
const VK_DOWN: u32 = 0x28;
const TOAST_W: f32 = 348.0;
const TOAST_H: f32 = 52.0;
const TOAST_NOTIF_W: f32 = 372.0;
const TOAST_NOTIF_H: f32 = 58.0;
const TOP_MARGIN: f32 = 10.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IslandPage {
    Media,
    Weather,
    Timer,
    QuickSettings,
    Antigravity,
    Codex,
    Claude,
    Shelf,
}

impl IslandPage {
    const ALL: [IslandPage; 8] = [
        IslandPage::Media,
        IslandPage::Weather,
        IslandPage::Timer,
        IslandPage::QuickSettings,
        IslandPage::Antigravity,
        IslandPage::Codex,
        IslandPage::Claude,
        IslandPage::Shelf,
    ];

    const SHELF_INDEX: usize = 7;

    fn ai_provider(self) -> Option<AiProvider> {
        match self {
            IslandPage::Antigravity => Some(AiProvider::Antigravity),
            IslandPage::Codex => Some(AiProvider::Codex),
            IslandPage::Claude => Some(AiProvider::Claude),
            _ => None,
        }
    }
}

#[cfg(test)]
pub fn page_index_of(page: IslandPage) -> usize {
    IslandPage::ALL
        .iter()
        .position(|&p| p == page)
        .unwrap_or(0)
}

#[derive(Debug, Clone)]
pub struct IslandToast {
    pub title: String,
    pub subtitle: String,
    pub progress: Option<f32>,
    pub muted_speaker: bool,
    pub is_volume: bool,
    pub is_power: bool,
    pub is_charging: bool,
    pub is_notification: bool,
    pub app_name: Option<String>,
    pub accent: (f32, f32, f32),
    pub expires_at: Instant,
}

#[derive(Debug, Clone)]
pub enum IslandAction {
    ToggleExpand,
    SelectPage(usize),
    MediaToggle,
    MediaPrev,
    MediaNext,
    MediaSeek(f64),
    ToggleMute,
    SetVolume(f32),
    ToggleSmartAutoHide,
    ToggleAcrylic,
    ToggleMagnification,
    SetDockOpacity(f32),
    SetDockRadius(f32),
    SelectSettingsTab(usize),
    TimerToggle,
    TimerReset,
    TimerSetPreset(u32),
    RefreshWeather,
    SearchWeatherLocations(String),
    SelectWeatherLocation(WeatherLocation),
    ResetWeatherLocationAuto,
    WeatherSearchFocusChanged(bool),
    ExitChalzDock,
    OpenWindowsSettings,
    OpenAppSettings,
    CheckOrOpenUpdate,
    LockPc,
    SelectAiAccount(AiProvider, String),
    RemoveAiAccount(AiProvider, String),
    AddAiAccount(AiProvider),
    SignInAiAccount(AiProvider, AccountSlot),
    ToggleAiBlur,
    RefreshAi(AiProvider),
    OpenAiDashboard(AiProvider),
    ShelfActivateItem(u64),
    ShelfRemoveItem(u64),
    ShelfClearAll,
    DismissToast,
}

struct HitBox {
    rect: D2D_RECT_F,
    action: IslandAction,
}

struct FocusTimerState {
    total_secs: u32,
    remaining: f32,
    running: bool,
    end_at: Option<Instant>,
    last_whole_sec: u32,
}

impl FocusTimerState {
    fn new(mins: u32) -> Self {
        let secs = mins.saturating_mul(60).max(60);
        Self {
            total_secs: secs,
            remaining: secs as f32,
            running: false,
            end_at: None,
            last_whole_sec: secs,
        }
    }

    /// Toggles pause/resume. Returns `true` if the running timer had already reached
    /// its deadline at `now` so the caller can emit the completion toast cleanly.
    fn toggle_at(&mut self, now: Instant) -> bool {
        if self.running {
            let (completed, _) = self.advance(now);
            if completed {
                return true;
            }
            self.running = false;
            self.end_at = None;
            false
        } else {
            if self.remaining <= 0.5 {
                self.remaining = self.total_secs as f32;
                self.last_whole_sec = self.total_secs;
            }
            self.running = true;
            self.end_at = Some(now + Duration::from_secs_f32(self.remaining));
            false
        }
    }

    fn reset(&mut self) {
        self.running = false;
        self.end_at = None;
        self.remaining = self.total_secs as f32;
        self.last_whole_sec = self.total_secs;
    }

    fn set_preset(&mut self, mins: u32) {
        let secs = mins.saturating_mul(60).max(60);
        self.total_secs = secs;
        self.remaining = secs as f32;
        self.last_whole_sec = secs;
        self.running = false;
        self.end_at = None;
    }

    /// Advances the countdown using monotonic wall-clock `now`.
    /// Returns `(completed, whole_sec_changed)`.
    fn advance(&mut self, now: Instant) -> (bool, bool) {
        if !self.running {
            return (false, false);
        }
        let end = *self
            .end_at
            .get_or_insert_with(|| now + Duration::from_secs_f32(self.remaining));
        let rem = end.saturating_duration_since(now).as_secs_f32();
        self.remaining = rem;
        let whole = rem.ceil() as u32;
        let mut changed = false;
        if whole != self.last_whole_sec {
            self.last_whole_sec = whole;
            changed = true;
        }
        if rem <= 0.0 {
            self.running = false;
            self.end_at = None;
            return (true, true);
        }
        (false, changed)
    }
}

pub struct DynamicIslandView {
    pub surface: CompositionSurface,
    pub host_w: f32,
    pub pill_rect: D2D_RECT_F,
    pub page_index: usize,
    pub expanded: bool,
    pub settings_tab: usize,
    pub is_hidden: bool,
    timer: FocusTimerState,
    hide_spring: Spring,
    top_y_spring: Spring,
    width_spring: Spring,
    height_spring: Spring,
    expand_alpha: Spring,
    toast: Option<IslandToast>,
    toast_avatar: Option<ID2D1Bitmap1>,
    notif_hover_anchor: Option<Instant>,
    wave_phase: f32,
    mouse_pos: Option<(f32, f32)>,
    hits: Vec<HitBox>,
    hits_dirty: bool,
    ai_logos: HashMap<AiProvider, ID2D1Bitmap1>,
    shelf_version: u64,
    shelf_bitmaps: HashMap<u64, ID2D1Bitmap1>,
    shelf_scroll: usize,
    shelf_len: usize,
    auto_expanded_for_drag: bool,
    drag_in_progress: bool,
    weather_search_open: bool,
    weather_search_query: String,
    weather_search_results: Vec<WeatherLocation>,
    weather_search_loading: bool,
    weather_search_error: Option<String>,
    weather_search_selected: usize,
    weather_search_version: u64,
    weather_search_caret_epoch: Instant,
    weather_search_caret_on: bool,
    art_key: String,
    art_bmp: Option<ID2D1Bitmap1>,
    fmt_title: IDWriteTextFormat,
    fmt_title_lg: IDWriteTextFormat,
    fmt_timer_hero: IDWriteTextFormat,
    fmt_temp_hero: IDWriteTextFormat,
    fmt_sub: IDWriteTextFormat,
    fmt_tiny: IDWriteTextFormat,
    fmt_tiny_center: IDWriteTextFormat,
    fmt_center: IDWriteTextFormat,
    fmt_right: IDWriteTextFormat,
    fmt_notif_title: IDWriteTextFormat,
    fmt_notif_app: IDWriteTextFormat,
    fmt_notif_body: IDWriteTextFormat,
}

impl DynamicIslandView {
    pub fn new(
        gfx: &GfxContext,
        hwnd: HWND,
        dpi_scale: f32,
    ) -> windows::core::Result<Self> {
        let w = (ISLAND_HOST_W as f32 * dpi_scale).round() as u32;
        let h = (ISLAND_HOST_H as f32 * dpi_scale).round() as u32;
        let surface = CompositionSurface::new(gfx, hwnd, w, h, dpi_scale)?;

        let mut ai_logos = HashMap::new();
        for prov in AiProvider::ALL {
            if let Ok(bmp) = gfx.load_bitmap_from_bytes(&surface.dc, prov.icon_png_bytes()) {
                ai_logos.insert(prov, bmp);
            }
        }

        Ok(Self {
            fmt_title: gfx.create_text_format(12.5, FontWeight::SemiBold, TextAlign::Left, false)?,
            fmt_title_lg: gfx.create_text_format(15.0, FontWeight::SemiBold, TextAlign::Left, false)?,
            fmt_timer_hero: gfx.create_text_format(41.0, FontWeight::SemiBold, TextAlign::Left, false)?,
            fmt_temp_hero: gfx.create_text_format(37.0, FontWeight::SemiBold, TextAlign::Right, false)?,
            fmt_sub: gfx.create_text_format(11.0, FontWeight::Normal, TextAlign::Left, false)?,
            fmt_tiny: gfx.create_text_format(9.5, FontWeight::SemiBold, TextAlign::Left, false)?,
            fmt_tiny_center: gfx.create_text_format(9.5, FontWeight::SemiBold, TextAlign::Center, false)?,
            fmt_center: gfx.create_text_format(11.0, FontWeight::SemiBold, TextAlign::Center, false)?,
            fmt_right: gfx.create_text_format(11.5, FontWeight::SemiBold, TextAlign::Right, false)?,
            fmt_notif_title: gfx.create_text_format(12.5, FontWeight::Bold, TextAlign::Left, false)?,
            fmt_notif_app: gfx.create_text_format(10.5, FontWeight::Normal, TextAlign::Right, false)?,
            fmt_notif_body: gfx.create_text_format(11.5, FontWeight::Normal, TextAlign::Left, false)?,
            surface,
            host_w: ISLAND_HOST_W as f32,
            pill_rect: rect_f(
                (ISLAND_HOST_W as f32 - IDLE_NOTCH_W) * 0.5,
                IDLE_NOTCH_TOP_Y,
                IDLE_NOTCH_W,
                IDLE_NOTCH_H,
            ),
            page_index: 0,
            expanded: false,
            settings_tab: 0,
            is_hidden: false,
            timer: FocusTimerState::new(25),
            hide_spring: Spring::smooth(0.0),
            top_y_spring: Spring::island_morph(IDLE_NOTCH_TOP_Y),
            width_spring: Spring::island_morph(IDLE_NOTCH_W),
            height_spring: Spring::island_morph(IDLE_NOTCH_H),
            expand_alpha: Spring::smooth(0.0),
            toast: None,
            toast_avatar: None,
            notif_hover_anchor: None,
            wave_phase: 0.0,
            mouse_pos: None,
            hits: Vec::new(),
            hits_dirty: false,
            ai_logos,
            shelf_version: u64::MAX,
            shelf_bitmaps: HashMap::new(),
            shelf_scroll: 0,
            shelf_len: 0,
            auto_expanded_for_drag: false,
            drag_in_progress: false,
            weather_search_open: false,
            weather_search_query: String::new(),
            weather_search_results: Vec::new(),
            weather_search_loading: false,
            weather_search_error: None,
            weather_search_selected: 0,
            weather_search_version: u64::MAX,
            weather_search_caret_epoch: Instant::now(),
            weather_search_caret_on: true,
            art_key: String::new(),
            art_bmp: None,
        })
    }

    pub fn current_page(&self) -> IslandPage {
        IslandPage::ALL[self.page_index % IslandPage::ALL.len()]
    }

    pub fn set_mouse(&mut self, pos: Option<(f32, f32)>) {
        self.mouse_pos = pos;
        let hovering_pill = self
            .mouse_pos
            .map(|(mx, my)| point_in_rect(mx, my, self.pill_rect))
            .unwrap_or(false);
        if let Some(ref mut t) = self.toast {
            sync_notification_hover_pause(
                t,
                hovering_pill,
                Instant::now(),
                &mut self.notif_hover_anchor,
            );
        } else {
            self.notif_hover_anchor = None;
        }
    }

    pub fn is_fully_hidden(&self) -> bool {
        self.is_hidden && self.hide_spring.value >= 0.98
    }

    pub fn set_scale(
        &mut self,
        _gfx: &GfxContext,
        _hwnd: HWND,
        scale: f32,
    ) -> windows::core::Result<()> {
        let w = (ISLAND_HOST_W as f32 * scale).round().max(1.0) as u32;
        let h = (ISLAND_HOST_H as f32 * scale).round().max(1.0) as u32;
        self.surface.resize(w, h, scale)?;
        self.hits_dirty = true;
        Ok(())
    }

    pub fn timer_toggle(&mut self) {
        if self.timer.toggle_at(Instant::now()) {
            self.post_toast(
                "Timer Complete".into(),
                "Focus session finished".into(),
                4000,
            );
        }
    }

    pub fn timer_reset(&mut self) {
        self.timer.reset();
    }

    pub fn timer_set_preset(&mut self, mins: u32) {
        self.timer.set_preset(mins);
    }

    pub fn post_volume_hud(&mut self, audio: AudioState) {
        let pct = audio.volume.clamp(0.0, 1.0);
        self.expanded = false;
        self.close_weather_search();
        self.toast_avatar = None;
        self.notif_hover_anchor = None;
        self.toast = Some(IslandToast {
            title: if audio.muted { "Sound Muted" } else { "Volume" }.into(),
            subtitle: if audio.muted { "Output silenced" } else { "System audio" }.into(),
            progress: Some(if audio.muted { 0.0 } else { pct }),
            muted_speaker: audio.muted || pct <= 0.005,
            is_volume: true,
            is_power: false,
            is_charging: false,
            is_notification: false,
            app_name: None,
            accent: if audio.muted {
                (0.94, 0.27, 0.27)
            } else {
                (0.96, 0.97, 0.99)
            },
            expires_at: Instant::now() + Duration::from_millis(1800),
        });
    }

    pub fn post_power_hud(&mut self, ev: PowerEvent) {
        self.expanded = false;
        self.close_weather_search();
        self.toast_avatar = None;
        self.notif_hover_anchor = None;
        let (title, sub, pct, charging, accent) = match ev {
            PowerEvent::PluggedIn(p) => (
                "Charging".to_string(),
                "Power adapter connected".to_string(),
                p,
                true,
                (0.24, 0.84, 0.52),
            ),
            PowerEvent::Unplugged(p) => (
                "On Battery".to_string(),
                "Running on battery".to_string(),
                p,
                false,
                (0.92, 0.94, 0.98),
            ),
            PowerEvent::LowBattery(p) => (
                "Low Battery".to_string(),
                "Connect power soon".to_string(),
                p,
                false,
                (0.95, 0.34, 0.34),
            ),
        };
        self.toast = Some(IslandToast {
            title,
            subtitle: sub,
            progress: Some((pct as f32 / 100.0).clamp(0.0, 1.0)),
            muted_speaker: false,
            is_volume: false,
            is_power: true,
            is_charging: charging,
            is_notification: false,
            app_name: None,
            accent,
            expires_at: Instant::now() + Duration::from_millis(2800),
        });
    }

    pub fn post_toast(&mut self, title: String, subtitle: String, ms: u64) {
        self.expanded = false;
        self.close_weather_search();
        self.toast_avatar = None;
        self.notif_hover_anchor = None;
        self.toast = Some(IslandToast {
            title,
            subtitle,
            progress: None,
            muted_speaker: false,
            is_volume: false,
            is_power: false,
            is_charging: false,
            is_notification: false,
            app_name: None,
            accent: (0.94, 0.95, 0.98),
            expires_at: Instant::now() + Duration::from_millis(ms),
        });
    }

    pub fn post_notification(
        &mut self,
        gfx: &GfxContext,
        notif: &crate::sys::notifications::SystemNotification,
    ) {
        self.toast_avatar = notif
            .avatar_bgra
            .as_ref()
            .filter(|(w, h, pixels)| {
                *w > 0
                    && *h > 0
                    && pixels.len() == (*w as usize).saturating_mul(*h as usize).saturating_mul(4)
            })
            .and_then(|(w, h, pixels)| {
                gfx.load_bitmap_from_bgra(&self.surface.dc, *w, *h, pixels)
                    .ok()
            });
        let now = Instant::now();
        let hovering_pill = self
            .mouse_pos
            .map(|(mx, my)| point_in_rect(mx, my, self.pill_rect))
            .unwrap_or(false);
        self.notif_hover_anchor = if hovering_pill { Some(now) } else { None };
        self.toast = Some(IslandToast {
            title: notif.title.clone(),
            subtitle: notif.body.clone(),
            progress: None,
            muted_speaker: false,
            is_volume: false,
            is_power: false,
            is_charging: false,
            is_notification: true,
            app_name: if notif.app_name.is_empty() {
                None
            } else {
                Some(notif.app_name.clone())
            },
            accent: (0.90, 0.91, 0.94),
            expires_at: now + Duration::from_millis(4500),
        });
    }

    pub fn has_any_toast(&self) -> bool {
        self.toast.is_some()
    }

    pub fn has_notification_toast(&self) -> bool {
        self.toast.as_ref().is_some_and(|t| t.is_notification)
    }

    pub fn dismiss_notification_toast(&mut self) {
        if self.has_notification_toast() {
            self.toast = None;
            self.toast_avatar = None;
            self.notif_hover_anchor = None;
        }
    }

    pub fn dismiss_toast(&mut self) {
        self.toast = None;
        self.toast_avatar = None;
        self.notif_hover_anchor = None;
    }

    pub fn move_page(&mut self, delta: isize) {
        let n = IslandPage::ALL.len() as isize;
        let next = ((self.page_index as isize + delta).rem_euclid(n)) as usize;
        if next != self.page_index {
            self.page_index = next;
            if self.current_page() != IslandPage::Weather {
                self.close_weather_search();
            }
            self.hits.clear();
            self.hits_dirty = true;
        }
    }

    pub fn select_page(&mut self, idx: usize) {
        let next = idx % IslandPage::ALL.len();
        if next != self.page_index {
            self.page_index = next;
            if self.current_page() != IslandPage::Weather {
                self.close_weather_search();
            }
            self.hits.clear();
            self.hits_dirty = true;
        }
    }

    pub fn is_weather_search_open(&self) -> bool {
        self.weather_search_open
    }

    pub fn sync_weather_search(&mut self, state: &WeatherSearchState) {
        if weather_search_sync(
            &mut self.weather_search_open,
            &self.weather_search_query,
            &mut self.weather_search_results,
            &mut self.weather_search_loading,
            &mut self.weather_search_error,
            &mut self.weather_search_selected,
            &mut self.weather_search_version,
            state,
        ) {
            self.hits.clear();
            self.hits_dirty = true;
        }
    }

    pub fn close_weather_search(&mut self) {
        if weather_search_close(
            &mut self.weather_search_open,
            &mut self.weather_search_query,
            &mut self.weather_search_results,
            &mut self.weather_search_loading,
            &mut self.weather_search_error,
            &mut self.weather_search_selected,
            &mut self.weather_search_version,
        ) {
            self.hits.clear();
            self.hits_dirty = true;
        }
    }

    fn open_weather_search(&mut self) {
        let was_open = self.weather_search_open;
        self.weather_search_open = true;
        self.weather_search_selected = 0;
        self.weather_search_caret_epoch = Instant::now();
        self.weather_search_caret_on = true;
        if !was_open {
            self.weather_search_version = u64::MAX;
            self.hits.clear();
            self.hits_dirty = true;
        }
    }

    pub fn on_char(&mut self, ch: char) -> Option<IslandAction> {
        let act = weather_search_on_char(
            self.weather_search_open,
            &mut self.weather_search_query,
            &mut self.weather_search_results,
            &mut self.weather_search_loading,
            &mut self.weather_search_error,
            &mut self.weather_search_selected,
            ch,
        );
        if act.is_some() {
            self.hits.clear();
            self.hits_dirty = true;
            self.weather_search_caret_epoch = Instant::now();
            self.weather_search_caret_on = true;
        }
        act
    }

    pub fn on_key_down(&mut self, vk: u32) -> Option<IslandAction> {
        let was_open = self.weather_search_open;
        let act = weather_search_on_key_down(
            &mut self.weather_search_open,
            &mut self.weather_search_query,
            &mut self.weather_search_results,
            &mut self.weather_search_loading,
            &mut self.weather_search_error,
            &mut self.weather_search_selected,
            &mut self.weather_search_version,
            vk,
        );
        if was_open && !self.weather_search_open {
            self.hits.clear();
            self.hits_dirty = true;
        } else if vk == VK_BACK && act.is_some() {
            self.hits.clear();
            self.hits_dirty = true;
            self.weather_search_caret_epoch = Instant::now();
            self.weather_search_caret_on = true;
        }
        act
    }

    pub fn select_shelf_page(&mut self) {
        self.select_page(IslandPage::SHELF_INDEX);
    }

    pub fn expand_to_shelf_for_drag(&mut self) {
        self.drag_in_progress = true;
        self.dismiss_toast();
        self.close_weather_search();
        if apply_drag_enter(
            &mut self.expanded,
            &mut self.page_index,
            &mut self.auto_expanded_for_drag,
        ) {
            self.hits.clear();
            self.hits_dirty = true;
        }
    }

    pub fn collapse_after_drag_leave_if_auto(&mut self) {
        self.drag_in_progress = false;
        if apply_drag_leave(&mut self.expanded, &mut self.auto_expanded_for_drag) {
            self.close_weather_search();
            self.hits.clear();
            self.hits_dirty = true;
        }
    }

    pub fn clear_drag_hover(&mut self) {
        self.auto_expanded_for_drag = false;
        self.drag_in_progress = false;
    }

    pub fn drag_hover_active(&self) -> bool {
        self.auto_expanded_for_drag
    }

    pub fn is_drag_active(&self) -> bool {
        self.drag_in_progress || self.drag_hover_active()
    }

    pub fn show_shelf_toast(&mut self, title: &str, subtitle: &str) {
        self.auto_expanded_for_drag = false;
        self.post_toast(title.to_owned(), subtitle.to_owned(), 2500);
    }

    pub fn scroll_shelf(&mut self, delta: isize) {
        let max_scroll = self.shelf_len.saturating_sub(SHELF_VISIBLE_ROWS);
        let next = if delta < 0 {
            self.shelf_scroll.saturating_sub(delta.unsigned_abs())
        } else {
            self.shelf_scroll.saturating_add(delta as usize)
        };
        self.shelf_scroll = next.min(max_scroll);
    }

    fn sync_shelf_bitmaps(&mut self, gfx: &GfxContext, shelf: &ShelfStore) {
        if shelf.version() == self.shelf_version {
            return;
        }
        self.shelf_version = shelf.version();
        // Rebuild up to 8 GPU bitmaps on version changes so restaged files never retain stale icons.
        self.shelf_bitmaps.clear();

        for item in shelf.items().iter().take(MAX_SHELF_ITEMS) {
            let pixels = match &item.kind {
                ShelfKind::Image {
                    thumb_w,
                    thumb_h,
                    thumb_bgra,
                    ..
                } => (*thumb_w > 0
                    && *thumb_h > 0
                    && thumb_bgra.len() == (*thumb_w as usize) * (*thumb_h as usize) * 4)
                    .then_some((*thumb_w, *thumb_h, thumb_bgra.as_slice())),
                ShelfKind::File {
                    icon: Some(icon), ..
                } => (icon.width > 0
                    && icon.height > 0
                    && icon.bgra.len() == (icon.width as usize) * (icon.height as usize) * 4)
                    .then_some((icon.width, icon.height, icon.bgra.as_slice())),
                _ => None,
            };
            if let Some((w, h, bgra)) = pixels {
                if let Ok(bmp) = gfx.load_bitmap_from_bgra(&self.surface.dc, w, h, bgra) {
                    self.shelf_bitmaps.insert(item.id, bmp);
                }
            }
        }
    }

    pub fn handle_click(&mut self, x: f32, y: f32) -> Option<IslandAction> {
        let action = resolve_island_click(
            x,
            y,
            self.expanded,
            self.toast.is_some(),
            self.hits_dirty,
            self.pill_rect,
            &self.hits,
        );
        match action {
            Some(IslandAction::DismissToast) => {
                self.dismiss_toast();
            }
            Some(IslandAction::WeatherSearchFocusChanged(true)) => {
                self.open_weather_search();
            }
            Some(IslandAction::WeatherSearchFocusChanged(false)) => {
                self.close_weather_search();
            }
            Some(IslandAction::SearchWeatherLocations(ref q)) if q.is_empty() => {
                self.weather_search_query.clear();
                self.weather_search_results.clear();
                self.weather_search_loading = false;
                self.weather_search_error = None;
                self.weather_search_selected = 0;
                self.weather_search_caret_epoch = Instant::now();
                self.weather_search_caret_on = true;
                self.hits_dirty = true;
            }
            Some(IslandAction::SelectWeatherLocation(_))
                if !weather_search_can_select(
                    self.weather_search_loading,
                    &self.weather_search_results,
                ) =>
            {
                return None;
            }
            Some(IslandAction::SelectWeatherLocation(_))
            | Some(IslandAction::ResetWeatherLocationAuto) => {
                self.close_weather_search();
            }
            Some(IslandAction::ToggleExpand) if self.expanded && self.weather_search_open => {
                self.close_weather_search();
            }
            _ => {}
        }
        action
    }

    fn target_size(&self, media: &MediaSnapshot) -> (f32, f32, f32) {
        if let Some(ref t) = self.toast {
            let (w, h) = toast_target_size(t);
            return (w, h, TOP_MARGIN);
        }
        if self.expanded {
            let h = match self.current_page() {
                IslandPage::Media => MEDIA_EXPANDED_H,
                IslandPage::Weather => WEATHER_EXPANDED_H,
                IslandPage::Timer => TIMER_EXPANDED_H,
                IslandPage::Shelf => SHELF_EXPANDED_H,
                _ => WIDGET_EXPANDED_H,
            };
            return (EXPANDED_W, h, TOP_MARGIN);
        }
        if self.is_compact_timer_pill(media) {
            return (188.0, 38.0, TOP_MARGIN);
        }
        if self.is_idle_notch(media) {
            if self.mouse_pos.is_some() {
                return (
                    IDLE_NOTCH_W + 10.0,
                    IDLE_NOTCH_H + 3.0,
                    IDLE_NOTCH_TOP_Y + 1.0,
                );
            }
            return (IDLE_NOTCH_W, IDLE_NOTCH_H, IDLE_NOTCH_TOP_Y);
        }
        (COMPACT_W, COMPACT_H, TOP_MARGIN)
    }

    fn compact_mode_is_idle_notch(&self, media: &MediaSnapshot) -> bool {
        self.toast.is_none()
            && !self.timer.running
            && self.current_page() == IslandPage::Media
            && !media.has_session
    }

    fn compact_mode_is_timer_pill(&self, media: &MediaSnapshot) -> bool {
        self.toast.is_none()
            && self.timer.running
            && (self.current_page() == IslandPage::Timer
                || (self.current_page() == IslandPage::Media && !media.has_session))
    }

    fn is_idle_notch(&self, media: &MediaSnapshot) -> bool {
        !self.expanded && self.compact_mode_is_idle_notch(media)
    }

    fn is_compact_timer_pill(&self, media: &MediaSnapshot) -> bool {
        !self.expanded && self.compact_mode_is_timer_pill(media)
    }

    /// Returns `(spring_animating, wave_active, timer_redraw)`:
    /// - `spring_animating`: requires smooth 60fps VSync (`DwmFlush`)
    /// - `wave_active`: gentle ~18fps equalizer pulse when playing on Media page
    /// - `timer_redraw`: 1-Hz tick when Focus Timer whole second changes
    pub fn tick(
        &mut self,
        dt: f32,
        media: &MediaSnapshot,
        dock_hidden: bool,
        cursor_at_top_edge: bool,
    ) -> (bool, bool, bool) {
        let mut animating = false;
        let (completed, timer_redraw) = self.timer.advance(Instant::now());
        if completed {
            self.post_toast(
                "Timer Complete".into(),
                "Focus session finished".into(),
                4000,
            );
            animating = true;
        }

        let now = Instant::now();
        let hovering_pill = self
            .mouse_pos
            .map(|(mx, my)| point_in_rect(mx, my, self.pill_rect))
            .unwrap_or(false);
        let mut expired = false;
        if let Some(ref mut t) = self.toast {
            sync_notification_hover_pause(t, hovering_pill, now, &mut self.notif_hover_anchor);
            if now >= t.expires_at {
                expired = true;
            }
        } else {
            self.notif_hover_anchor = None;
        }
        if expired {
            self.dismiss_toast();
            animating = true;
        }

        // Sync Smart Auto-Hide with the bottom Dock (stay revealed when hovered, expanded, top-edge peek, or toast active)
        let want_hide = dock_hidden
            && !self.expanded
            && self.mouse_pos.is_none()
            && !cursor_at_top_edge
            && self.toast.is_none();
        self.is_hidden = want_hide;
        self.hide_spring.target = if want_hide { 1.0 } else { 0.0 };
        if self.hide_spring.step(dt) {
            animating = true;
        }

        let (tw, th, ty) = self.target_size(media);

        self.width_spring.target = tw;
        self.height_spring.target = th;
        self.top_y_spring.target = ty;
        self.expand_alpha.target = if self.expanded && self.toast.is_none() { 1.0 } else { 0.0 };

        if self.width_spring.step(dt) {
            animating = true;
        }
        if self.height_spring.step(dt) {
            animating = true;
        }
        if self.top_y_spring.step(dt) {
            animating = true;
        }
        if self.expand_alpha.step(dt) {
            animating = true;
        }

        // Auto-close weather search whenever collapsed, toast shown, or switched away from Weather
        if !self.expanded || self.current_page() != IslandPage::Weather || self.toast.is_some() {
            self.close_weather_search();
        }

        // Smooth 5-bar waveform ticks ONLY when visible, playing & on Media page (paced at ~18fps when springs are idle!)
        let mut wave_active = false;
        if self.hide_spring.value < 0.98
            && media.is_playing
            && self.current_page() == IslandPage::Media
            && self.toast.is_none()
        {
            self.wave_phase += dt * 7.2;
            wave_active = true;
        }

        let mut caret_redraw = false;
        if self.weather_search_open && self.hide_spring.value < 0.98 {
            let caret_on = (self.weather_search_caret_epoch.elapsed().as_millis()
                / WEATHER_SEARCH_CARET_BLINK_MS)
                .is_multiple_of(2);
            if caret_on != self.weather_search_caret_on {
                self.weather_search_caret_on = caret_on;
                caret_redraw = true;
            }
        }

        (animating, wave_active, timer_redraw || caret_redraw)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        gfx: &GfxContext,
        cfg: &AppConfig,
        media: &MediaSnapshot,
        audio: AudioState,
        ai: &AiQuotaManager,
        weather: &WeatherSnapshot,
        shelf: &ShelfStore,
        update_status: &UpdateStatus,
    ) {
        self.sync_shelf_bitmaps(gfx, shelf);
        self.shelf_len = shelf.items().len();
        let (_, _, _) = shelf_visible_range(self.shelf_len, self.shelf_scroll, SHELF_VISIBLE_ROWS);
        self.shelf_scroll = self
            .shelf_scroll
            .min(self.shelf_len.saturating_sub(SHELF_VISIBLE_ROWS));

        // Sync album art bitmap when track changes
        if media.art_key != self.art_key {
            self.art_key = media.art_key.clone();
            self.art_bmp = media
                .art_bytes
                .as_deref()
                .map(|v| v.as_slice())
                .and_then(|b| gfx.load_bitmap_from_bytes(&self.surface.dc, b).ok());
        }

        let idle_notch = self.is_idle_notch(media);
        let w = self.width_spring.value;
        let h = self.height_spring.value;
        let x0 = (self.host_w - w) * 0.5;
        let base_y = self.top_y_spring.value;
        let slide_up = self.hide_spring.value * (h + base_y.max(0.0) + 24.0);
        let y0 = base_y - slide_up;
        self.pill_rect = rect_f(x0, y0, w, h);
        let radius = if self.toast.is_some() {
            h * 0.5
        } else if h > COMPACT_H + 14.0 {
            26.0
        } else if idle_notch || base_y < 0.0 {
            14.0
        } else {
            h * 0.5
        };

        self.hits.clear();
        self.hits_dirty = false;
        self.surface.begin_draw();

        if self.hide_spring.value >= 0.99 {
            self.surface.end_draw();
            return;
        }

        // Pure GPU glass floating pill / top-docked MacBook peek notch
        let glass_op = if idle_notch {
            (cfg.dynamic_island_opacity + 0.08).min(0.94)
        } else {
            cfg.dynamic_island_opacity
        };
        self.surface.draw_themed_glass(
            cfg,
            SurfaceRole::IslandPill,
            self.pill_rect,
            radius,
            glass_op,
            true,
        );

        let clipped = self.surface.push_rounded_clip(self.pill_rect, radius);

        if let Some(toast) = self.toast.clone() {
            self.draw_toast(&toast, x0, y0, w, h);
        } else {
            let page = self.current_page();
            let (compact_alpha, expanded_alpha) = crossfade_alphas(self.expand_alpha.value);

            // Compact layer: fades out cleanly before expanded layer fades in (zero overlap)
            if page == IslandPage::QuickSettings {
                if w > 210.0 {
                    self.draw_compact_header(
                        page,
                        x0,
                        y0,
                        w,
                        media,
                        ai,
                        weather,
                        shelf,
                        1.0,
                        compact_alpha,
                    );
                }
            } else if compact_alpha > 0.01 {
                if self.compact_mode_is_timer_pill(media) {
                    self.draw_compact_timer_pill(x0, y0, w, h, compact_alpha);
                } else if self.compact_mode_is_idle_notch(media) {
                    self.draw_idle_notch(x0, y0, w, h, compact_alpha);
                } else if w > 210.0 {
                    self.draw_compact_header(
                        page,
                        x0,
                        y0,
                        w,
                        media,
                        ai,
                        weather,
                        shelf,
                        compact_alpha,
                        compact_alpha,
                    );
                }
            }

            // Expanded layer: clip content strictly above the 8-icon dock capsule so content never paints behind nav
            if expanded_alpha > 0.01 {
                let content_bottom = y0 + h - 42.0;
                let content_bounds = rect_f(
                    self.pill_rect.left,
                    self.pill_rect.top,
                    self.pill_rect.right - self.pill_rect.left,
                    (content_bottom - self.pill_rect.top).max(0.0),
                );
                let content_clipped = self.surface.push_rounded_clip(content_bounds, 0.0);
                match page {
                    IslandPage::Media => {
                        self.draw_expanded_media(x0, y0, w, h, expanded_alpha, cfg, media, audio)
                    }
                    IslandPage::Weather => {
                        self.draw_expanded_weather(gfx, x0, y0, w, h, expanded_alpha, weather)
                    }
                    IslandPage::Timer => {
                        self.draw_expanded_timer(x0, y0, w, h, expanded_alpha)
                    }
                    IslandPage::QuickSettings => self.draw_expanded_quick_settings(
                        x0,
                        y0,
                        w,
                        h,
                        expanded_alpha,
                        cfg,
                        audio,
                        update_status,
                    ),
                    IslandPage::Antigravity | IslandPage::Codex | IslandPage::Claude => {
                        if let Some(prov) = page.ai_provider() {
                            self.draw_expanded_ai(
                                prov,
                                x0,
                                y0 + 12.0,
                                w,
                                h - 12.0,
                                expanded_alpha,
                                ai,
                            );
                        }
                    }
                    IslandPage::Shelf => {
                        self.draw_expanded_shelf(x0, y0, w, h, expanded_alpha, shelf);
                    }
                }
                if content_clipped {
                    self.surface.pop_rounded_clip();
                }
                // Clip all expanded content hits strictly above the 7-icon dock capsule (zero overlap during morph)
                self.hits.retain_mut(|h| {
                    if let Some(clamped) = clip_hit_rect(h.rect, content_bounds) {
                        h.rect = clamped;
                        true
                    } else {
                        false
                    }
                });

                let nav_hit_start = self.hits.len();
                self.draw_page_nav(x0, y0 + h - 36.0, w, expanded_alpha, weather);

                if !self.expanded || expanded_alpha < 0.25 {
                    self.hits.clear();
                } else {
                    let bounds = self.pill_rect;
                    let mut idx = nav_hit_start;
                    while idx < self.hits.len() {
                        if let Some(clamped) = clip_hit_rect(self.hits[idx].rect, bounds) {
                            self.hits[idx].rect = clamped;
                            idx += 1;
                        } else {
                            self.hits.remove(idx);
                        }
                    }
                }
            }
        }

        if clipped {
            self.surface.pop_rounded_clip();
        }
        self.surface.end_draw();
    }

    fn draw_toast(&mut self, toast: &IslandToast, x0: f32, y0: f32, w: f32, h: f32) {
        if toast.is_notification {
            self.draw_notification_toast(toast, x0, y0, w, h);
            return;
        }
        let mid_y = y0 + h * 0.5;
        let badge = rect_f(x0 + 13.0, mid_y - 14.0, 28.0, 28.0);
        self.surface.fill_rounded_rect(
            badge,
            9.0,
            (toast.accent.0, toast.accent.1, toast.accent.2, 0.16),
        );

        let ac = (toast.accent.0, toast.accent.1, toast.accent.2, 0.96);
        if toast.is_volume {
            self.surface.draw_speaker_icon(
                badge.left + 6.0,
                mid_y,
                toast.progress.unwrap_or(0.5),
                toast.muted_speaker,
                ac,
            );
        } else if toast.is_power {
            // Crisp vector battery body + lightning bolt when charging
            let bx = badge.left + 6.0;
            let by = mid_y - 4.5;
            self.surface
                .stroke_rounded_rect(rect_f(bx, by, 14.5, 9.0), 2.2, 1.3, ac);
            self.surface
                .fill_rounded_rect(rect_f(bx + 15.0, by + 2.5, 1.8, 4.0), 0.8, ac);
            let fill_p = toast.progress.unwrap_or(0.5).clamp(0.08, 1.0);
            self.surface.fill_rounded_rect(
                rect_f(bx + 2.0, by + 2.0, 10.5 * fill_p, 5.0),
                1.0,
                ac,
            );
            if toast.is_charging {
                self.surface
                    .draw_line(bx + 8.0, by - 2.0, bx + 5.8, by + 4.5, 1.5, (1.0, 1.0, 1.0, 0.98));
                self.surface
                    .draw_line(bx + 5.8, by + 4.5, bx + 9.2, by + 4.5, 1.5, (1.0, 1.0, 1.0, 0.98));
                self.surface
                    .draw_line(bx + 9.2, by + 4.5, bx + 7.0, by + 11.0, 1.5, (1.0, 1.0, 1.0, 0.98));
            }
        } else {
            self.surface
                .fill_rounded_rect(rect_f(badge.left + 9.0, mid_y - 5.0, 10.0, 10.0), 5.0, ac);
        }

        let right_w = if toast.progress.is_some() { 112.0 } else { 22.0 };
        self.surface.draw_text(
            &toast.title,
            &self.fmt_title,
            rect_f(x0 + 51.0, y0 + 8.0, w - 58.0 - right_w, 18.0),
            (0.97, 0.98, 1.0, 0.98),
        );
        self.surface.draw_text(
            &toast.subtitle,
            &self.fmt_sub,
            rect_f(x0 + 51.0, y0 + 26.0, w - 58.0 - right_w, 16.0),
            (0.68, 0.71, 0.76, 0.9),
        );

        if let Some(p) = toast.progress {
            let track_x = x0 + w - 110.0;
            let track = rect_f(track_x, mid_y - 3.0, 62.0, 6.0);
            self.surface.fill_rounded_rect(track, 3.0, (1.0, 1.0, 1.0, 0.16));
            let fill_w = (62.0 * p.clamp(0.0, 1.0)).max(0.0);
            if fill_w > 1.0 {
                self.surface.fill_rounded_rect(rect_f(track_x, mid_y - 3.0, fill_w, 6.0), 3.0, ac);
            }
            self.surface.draw_text(
                &format!("{}%", (p * 100.0).round() as i32),
                &self.fmt_right,
                rect_f(track_x + 66.0, y0, 34.0, h),
                (0.97, 0.98, 1.0, 0.96),
            );
        }
    }

    fn draw_notification_toast(&self, toast: &IslandToast, x0: f32, y0: f32, w: f32, h: f32) {
        let alpha = ((w - 190.0) / 100.0).clamp(0.0, 1.0);
        if alpha <= 0.01 {
            return;
        }

        let hovered = self
            .mouse_pos
            .map(|(mx, my)| point_in_rect(mx, my, self.pill_rect))
            .unwrap_or(false);

        // Left circular 34x34 sender/app avatar or monochrome obsidian-platinum bell badge
        let avatar_y = y0 + (h - 34.0) * 0.5;
        let avatar_r = rect_f(x0 + 13.0, avatar_y, 34.0, 34.0);
        let acx = avatar_r.left + 17.0;
        let acy = avatar_r.top + 17.0;

        if let Some(ref bmp) = self.toast_avatar {
            let av_clip = self.surface.push_rounded_clip(avatar_r, 17.0);
            self.surface.draw_bitmap(bmp, avatar_r, alpha);
            if av_clip {
                self.surface.pop_rounded_clip();
            }
            self.surface.stroke_ellipse(
                acx,
                acy,
                16.5,
                16.5,
                1.0,
                (1.0, 1.0, 1.0, if hovered { 0.22 } else { 0.16 } * alpha),
            );
        } else {
            self.surface.fill_ellipse(
                acx,
                acy,
                17.0,
                17.0,
                (1.0, 1.0, 1.0, if hovered { 0.11 } else { 0.08 } * alpha),
            );
            self.surface.stroke_ellipse(
                acx,
                acy,
                16.5,
                16.5,
                1.0,
                (1.0, 1.0, 1.0, if hovered { 0.18 } else { 0.12 } * alpha),
            );
            self.draw_bell_icon(acx, acy, alpha);
        }

        // Right text stack (x = x0 + 57.0, 18px right margin => width = w - 75.0)
        let text_x = x0 + 57.0;
        let text_w = (w - 75.0).max(0.0);
        let has_body = !toast.subtitle.trim().is_empty();
        let line1_y = if has_body {
            y0 + 11.0
        } else {
            y0 + (h - 18.0) * 0.5
        };

        let (title_w, app_w) = notif_line1_widths(text_w, toast.app_name.as_deref());
        if title_w > 0.0 {
            self.surface.draw_text(
                &toast.title,
                &self.fmt_notif_title,
                rect_f(text_x, line1_y, title_w, 18.0),
                (0.961, 0.969, 0.984, 0.98 * alpha),
            );
        }
        if app_w > 0.0 {
            if let Some(ref app) = toast.app_name {
                self.surface.draw_text(
                    app,
                    &self.fmt_notif_app,
                    rect_f(text_x + text_w - app_w, line1_y, app_w, 18.0),
                    (0.549, 0.569, 0.620, 0.92 * alpha),
                );
            }
        }

        if has_body && text_w > 0.0 {
            self.surface.draw_text(
                &toast.subtitle,
                &self.fmt_notif_body,
                rect_f(text_x, y0 + 30.0, text_w, 17.0),
                (0.706, 0.725, 0.776, 0.94 * alpha),
            );
        }
    }

    fn draw_bell_icon(&self, cx: f32, cy: f32, alpha: f32) {
        let cy = cy + 0.3;
        let col = (0.90, 0.92, 0.96, alpha);
        let fill = (0.90, 0.92, 0.96, 0.14 * alpha);

        // Soft sculpted interior weight
        self.surface.fill_ellipse(cx, cy - 1.5, 3.6, 3.6, fill);
        self.surface
            .fill_rounded_rect(rect_f(cx - 4.5, cy - 1.5, 9.0, 4.9), 1.2, fill);

        // Crown knob + upper dome
        self.surface.fill_ellipse(cx, cy - 6.6, 1.3, 1.3, col);
        self.surface
            .draw_arc(cx, cy - 1.5, 4.3, 180.0, 180.0, 1.55, col);

        // Tapered bell sides & flared lip
        self.surface
            .draw_line(cx - 4.3, cy - 1.5, cx - 5.2, cy + 2.6, 1.55, col);
        self.surface
            .draw_line(cx + 4.3, cy - 1.5, cx + 5.2, cy + 2.6, 1.55, col);
        self.surface
            .draw_line(cx - 5.2, cy + 2.6, cx - 6.2, cy + 3.7, 1.55, col);
        self.surface
            .draw_line(cx + 5.2, cy + 2.6, cx + 6.2, cy + 3.7, 1.55, col);

        // Crisp rounded bottom rim + clapper arc
        self.surface
            .fill_rounded_rect(rect_f(cx - 6.6, cy + 3.1, 13.2, 1.6), 0.8, col);
        self.surface
            .draw_arc(cx, cy + 4.8, 1.8, 15.0, 150.0, 1.45, col);
    }

    /// Compact live Focus Timer pill shown at top-center while a timer is counting down.
    fn draw_compact_timer_pill(&self, x0: f32, y0: f32, w: f32, h: f32, alpha: f32) {
        let a = alpha.clamp(0.0, 1.0);
        let mid_y = y0 + h * 0.5;
        let amber = (0.98, 0.72, 0.24, 0.96 * a);
        let cx = x0 + 21.0;
        let frac = if self.timer.total_secs > 0 {
            (self.timer.remaining / self.timer.total_secs as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.surface
            .stroke_ellipse(cx, mid_y, 7.5, 7.5, 2.0, (1.0, 1.0, 1.0, 0.14 * a));
        self.surface
            .draw_arc(cx, mid_y, 7.5, -90.0, 360.0 * frac, 2.0, amber);

        self.surface.draw_text(
            "Focus",
            &self.fmt_sub,
            rect_f(x0 + 36.0, y0, 52.0, h),
            (0.76, 0.80, 0.88, 0.92 * a),
        );
        self.surface.draw_text(
            &format_mmss(self.timer.remaining as f64),
            &self.fmt_right,
            rect_f(x0 + w - 74.0, y0, 58.0, h),
            amber,
        );
    }

    /// Sleek MacBook-style top-docked peek notch shown when idle with no active media.
    fn draw_idle_notch(&self, x0: f32, y0: f32, w: f32, h: f32, alpha: f32) {
        let a = alpha.clamp(0.0, 1.0);
        let vis_top = y0.max(0.0);
        let vis_bot = y0 + h;
        if vis_bot <= vis_top + 4.0 {
            return;
        }
        let hovered = self.mouse_pos.is_some();
        let mid_y = (vis_top + vis_bot) * 0.5 - 1.5;

        // Subtle recessed hardware sensor slit on left-center
        let slit_w = 24.0;
        self.surface.fill_rounded_rect(
            rect_f(x0 + 24.0, mid_y - 1.5, slit_w, 3.0),
            1.5,
            (1.0, 1.0, 1.0, (if hovered { 0.17 } else { 0.11 }) * a),
        );

        // Iconic optical camera lens dot on right side
        let cam_cx = x0 + w - 25.0;
        let cam_cy = mid_y;
        self.surface
            .fill_ellipse(cam_cx, cam_cy, 4.6, 4.6, (0.04, 0.05, 0.08, 0.96 * a));
        self.surface
            .stroke_ellipse(cam_cx, cam_cy, 4.6, 4.6, 0.9, (1.0, 1.0, 1.0, 0.14 * a));
        self.surface
            .fill_ellipse(cam_cx, cam_cy, 2.5, 2.5, (0.10, 0.20, 0.38, 0.92 * a));
        self.surface.fill_ellipse(
            cam_cx - 0.95,
            cam_cy - 0.95,
            0.85,
            0.85,
            (0.78, 0.90, 1.0, 0.68 * a),
        );

        // Subtle bottom-center peek handle pill (brightens softly on hover)
        let handle_w = if hovered { 30.0 } else { 22.0 };
        self.surface.fill_rounded_rect(
            rect_f(x0 + (w - handle_w) * 0.5, vis_bot - 5.2, handle_w, 2.2),
            1.1,
            (1.0, 1.0, 1.0, (if hovered { 0.46 } else { 0.22 }) * a),
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_compact_header(
        &self,
        page: IslandPage,
        x0: f32,
        y0: f32,
        w: f32,
        media: &MediaSnapshot,
        ai: &AiQuotaManager,
        weather: &WeatherSnapshot,
        shelf: &ShelfStore,
        alpha: f32,
        hint_alpha: f32,
    ) {
        let h = COMPACT_H;
        let mid_y = y0 + h * 0.5;
        let a = alpha.clamp(0.0, 1.0);

        match page {
            IslandPage::Media => {
                // Rounded album art
                let art_r = rect_f(x0 + 13.0, mid_y - 14.0, 28.0, 28.0);
                if let Some(bmp) = &self.art_bmp {
                    self.surface.draw_bitmap_rounded(bmp, art_r, 7.0, a);
                } else {
                    self.surface.fill_rounded_rect(
                        art_r,
                        8.0,
                        (media.accent_rgb.0, media.accent_rgb.1, media.accent_rgb.2, 0.35 * a),
                    );
                }

                let title = if media.has_session {
                    media.title.as_str()
                } else {
                    "No Media Playing"
                };
                let artist = if media.has_session {
                    media.artist.as_str()
                } else {
                    "Click to browse pages"
                };

                self.surface.draw_text(
                    title,
                    &self.fmt_title,
                    rect_f(x0 + 50.0, y0 + 6.0, w - 98.0, 18.0),
                    (0.97, 0.98, 1.0, 0.98 * a),
                );
                self.surface.draw_text(
                    artist,
                    &self.fmt_sub,
                    rect_f(x0 + 50.0, y0 + 23.0, w - 98.0, 15.0),
                    (0.68, 0.71, 0.76, 0.85 * a),
                );

                self.draw_waveform(x0 + w - 42.0, mid_y, media.is_playing, media.accent_rgb, a);
            }
            IslandPage::Weather => {
                let kind = if weather.has_data {
                    weather.kind
                } else {
                    WeatherKind::PartlyCloudyDay
                };
                self.draw_weather_icon(x0 + 25.0, mid_y, 0.76, kind, a);
                let title = if weather.has_data && !weather.city.is_empty() {
                    weather.city.as_str()
                } else {
                    "Weather"
                };
                let now_unix = crate::sys::weather::now_unix_secs();
                let stale = weather.is_hourly_stale(now_unix);
                let offline = weather.error.is_some();
                let (right_txt, right_col) = if weather.has_data {
                    if offline {
                        (
                            format!("{}° · Offline", weather.temp_c),
                            (0.95, 0.74, 0.34, 0.88 * a),
                        )
                    } else if stale {
                        (
                            format!("{}° · Cached", weather.temp_c),
                            (0.70, 0.74, 0.82, 0.86 * a),
                        )
                    } else {
                        (format!("{}°", weather.temp_c), (0.96, 0.97, 1.0, 0.96 * a))
                    }
                } else if weather.loading {
                    ("···".to_string(), (0.76, 0.80, 0.88, 0.88 * a))
                } else {
                    ("—".to_string(), (0.76, 0.80, 0.88, 0.88 * a))
                };
                self.surface.draw_text(
                    title,
                    &self.fmt_title,
                    rect_f(x0 + 46.0, y0, w - 176.0, h),
                    (0.97, 0.98, 1.0, 0.98 * a),
                );
                self.surface.draw_text(
                    &right_txt,
                    &self.fmt_right,
                    rect_f(x0 + w - 128.0, y0, 112.0, h),
                    right_col,
                );
            }
            IslandPage::QuickSettings => {
                // Crisp vector sliders badge icon (no empty grey square!)
                let bx = x0 + 15.0;
                let by = mid_y - 9.0;
                self.surface.fill_rounded_rect(
                    rect_f(bx, by, 20.0, 18.0),
                    6.0,
                    (1.0, 1.0, 1.0, 0.13 * a),
                );
                let ic = (0.94, 0.96, 1.0, 0.95 * a);
                self.surface.draw_line(bx + 4.0, by + 6.0, bx + 16.0, by + 6.0, 1.3, ic);
                self.surface.fill_rounded_rect(rect_f(bx + 10.5, by + 4.0, 3.6, 4.0), 1.8, ic);
                self.surface.draw_line(bx + 4.0, by + 12.0, bx + 16.0, by + 12.0, 1.3, ic);
                self.surface.fill_rounded_rect(rect_f(bx + 5.5, by + 10.0, 3.6, 4.0), 1.8, ic);

                self.surface.draw_text(
                    if self.expanded && self.settings_tab == 1 {
                        "ChalzDock Settings"
                    } else {
                        "Quick Settings"
                    },
                    &self.fmt_title,
                    rect_f(x0 + 43.0, y0, 165.0, h),
                    (0.97, 0.98, 1.0, 0.98 * a),
                );
                if hint_alpha > 0.01 {
                    self.surface.draw_text(
                        "Quick • App",
                        &self.fmt_right,
                        rect_f(x0 + w - 104.0, y0, 88.0, h),
                        (0.68, 0.71, 0.76, 0.85 * hint_alpha.clamp(0.0, 1.0)),
                    );
                }
            }
            IslandPage::Timer => {
                let cx = x0 + 24.0;
                let col = if self.timer.running {
                    (0.98, 0.72, 0.24, 0.96 * a)
                } else {
                    (0.88, 0.91, 0.96, 0.92 * a)
                };
                let frac = if self.timer.total_secs > 0 {
                    (self.timer.remaining / self.timer.total_secs as f32).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                self.surface
                    .stroke_ellipse(cx, mid_y, 7.5, 7.5, 1.9, (1.0, 1.0, 1.0, 0.14 * a));
                self.surface
                    .draw_arc(cx, mid_y, 7.5, -90.0, 360.0 * frac, 1.9, col);
                self.surface.draw_text(
                    "Focus Timer",
                    &self.fmt_title,
                    rect_f(x0 + 42.0, y0, 140.0, h),
                    (0.97, 0.98, 1.0, 0.98 * a),
                );
                self.surface.draw_text(
                    &format_mmss(self.timer.remaining as f64),
                    &self.fmt_right,
                    rect_f(x0 + w - 92.0, y0, 76.0, h),
                    col,
                );
            }
            IslandPage::Antigravity | IslandPage::Codex | IslandPage::Claude => {
                let prov = page.ai_provider().unwrap();
                if let Some(bmp) = self.ai_logos.get(&prov) {
                    self.surface
                        .draw_bitmap(bmp, rect_f(x0 + 15.0, mid_y - 9.5, 19.0, 19.0), a);
                }
                self.surface.draw_text(
                    prov.short_name(),
                    &self.fmt_title,
                    rect_f(x0 + 42.0, y0, 115.0, h),
                    (0.97, 0.98, 1.0, 0.98 * a),
                );

                // Inline compact summary on right
                let slot = AiAccountStore::get_active_slot(prov);
                let st = ai.get_state(prov, &slot.id);
                if let Some(first) = st.windows.first() {
                    let pct = (first.used * 100.0).round() as i32;
                    let bar_x = x0 + w - 102.0;
                    self.surface.fill_rounded_rect(
                        rect_f(bar_x, mid_y - 2.5, 48.0, 5.0),
                        2.5,
                        (1.0, 1.0, 1.0, 0.16 * a),
                    );
                    let fill_col = usage_color(first.used);
                    self.surface.fill_rounded_rect(
                        rect_f(bar_x, mid_y - 2.5, (48.0 * first.used).max(2.0), 5.0),
                        2.5,
                        (fill_col.0, fill_col.1, fill_col.2, fill_col.3 * a),
                    );
                    self.surface.draw_text(
                        &format!("{pct}%"),
                        &self.fmt_right,
                        rect_f(bar_x + 52.0, y0, 36.0, h),
                        (0.96, 0.97, 0.99, 0.95 * a),
                    );
                } else {
                    let tag = if st.needs_sign_in { "Sign in" } else { "—" };
                    self.surface.draw_text(
                        tag,
                        &self.fmt_right,
                        rect_f(x0 + w - 92.0, y0, 76.0, h),
                        (0.70, 0.73, 0.78, 0.85 * a),
                    );
                }
            }
            IslandPage::Shelf => {
                let bx = x0 + 15.0;
                let by = mid_y - 9.0;
                self.surface.fill_rounded_rect(
                    rect_f(bx, by, 20.0, 18.0),
                    6.0,
                    (1.0, 1.0, 1.0, 0.13 * a),
                );
                self.draw_shelf_tray_icon(
                    bx + 10.0,
                    mid_y,
                    0.85,
                    (0.894, 0.894, 0.906, 0.95 * a),
                );
                self.surface.draw_text(
                    "Shelf",
                    &self.fmt_title,
                    rect_f(x0 + 43.0, y0, 140.0, h),
                    (0.97, 0.98, 1.0, 0.98 * a),
                );
                self.surface.draw_text(
                    &format!("{}/{}", shelf.items().len(), MAX_SHELF_ITEMS),
                    &self.fmt_right,
                    rect_f(x0 + w - 92.0, y0, 76.0, h),
                    (0.76, 0.79, 0.84, 0.90 * a),
                );
            }
        }
    }

    fn draw_shelf_tray_icon(
        &self,
        cx: f32,
        cy: f32,
        scale: f32,
        rgba: (f32, f32, f32, f32),
    ) {
        self.surface.draw_line(
            cx - 3.6 * scale,
            cy - 4.0 * scale,
            cx + 3.6 * scale,
            cy - 4.0 * scale,
            1.25,
            rgba,
        );
        self.surface.stroke_rounded_rect(
            rect_f(
                cx - 5.8 * scale,
                cy - 1.3 * scale,
                11.6 * scale,
                6.4 * scale,
            ),
            2.2 * scale,
            1.35,
            rgba,
        );
        self.surface.draw_line(
            cx - 2.4 * scale,
            cy + 1.5 * scale,
            cx + 2.4 * scale,
            cy + 1.5 * scale,
            1.2,
            rgba,
        );
    }

    fn draw_expanded_shelf(
        &mut self,
        x0: f32,
        y0: f32,
        w: f32,
        _h: f32,
        alpha: f32,
        shelf: &ShelfStore,
    ) {
        let a = alpha.clamp(0.0, 1.0);
        let pad = 16.0;
        let items = shelf.items();
        let (clamped_scroll, vis_start, vis_end) =
            shelf_visible_range(items.len(), self.shelf_scroll, SHELF_VISIBLE_ROWS);
        self.shelf_scroll = clamped_scroll;

        // Top bar: "Shelf" title + "{}/8" count pill on left, icon-only Trash / Clear All on right
        self.surface.draw_text(
            "Shelf",
            &self.fmt_title_lg,
            rect_f(x0 + pad, y0 + 13.0, 56.0, 24.0),
            (0.96, 0.97, 0.99, a),
        );
        let count_r = rect_f(x0 + pad + 48.0, y0 + 15.0, 38.0, 20.0);
        self.surface
            .fill_rounded_rect(count_r, 10.0, (1.0, 1.0, 1.0, 0.08 * a));
        self.surface
            .stroke_rounded_rect(count_r, 10.0, 0.8, (1.0, 1.0, 1.0, 0.12 * a));
        self.surface.draw_text(
            &format!("{}/{}", items.len(), MAX_SHELF_ITEMS),
            &self.fmt_tiny_center,
            count_r,
            (0.894, 0.894, 0.906, 0.94 * a),
        );

        if items.len() > SHELF_VISIBLE_ROWS {
            self.surface.draw_text(
                &format!("{}–{}", vis_start + 1, vis_end),
                &self.fmt_tiny,
                rect_f(count_r.right + 8.0, y0 + 15.0, 44.0, 20.0),
                (0.62, 0.65, 0.70, 0.84 * a),
            );
        }

        if !items.is_empty() {
            let clear_r = rect_f(x0 + w - pad - 24.0, y0 + 13.0, 24.0, 24.0);
            let clear_hov = self
                .mouse_pos
                .map(|(mx, my)| point_in_rect(mx, my, clear_r))
                .unwrap_or(false);
            let ccx = clear_r.left + 12.0;
            let ccy = clear_r.top + 12.0;
            self.surface.fill_ellipse(
                ccx,
                ccy,
                12.0,
                12.0,
                (1.0, 1.0, 1.0, if clear_hov { 0.16 } else { 0.08 } * a),
            );
            self.surface.stroke_ellipse(
                ccx,
                ccy,
                12.0,
                12.0,
                0.8,
                (1.0, 1.0, 1.0, if clear_hov { 0.22 } else { 0.10 } * a),
            );
            let tc = (0.894, 0.894, 0.906, a);
            // Crisp vector trash glyph
            self.surface
                .draw_line(ccx - 1.6, ccy - 5.0, ccx + 1.6, ccy - 5.0, 1.2, tc);
            self.surface
                .draw_line(ccx - 4.6, ccy - 3.2, ccx + 4.6, ccy - 3.2, 1.3, tc);
            self.surface.stroke_rounded_rect(
                rect_f(ccx - 3.4, ccy - 2.5, 6.8, 7.4),
                1.4,
                1.25,
                tc,
            );
            self.surface
                .draw_line(ccx - 1.2, ccy - 0.7, ccx - 1.2, ccy + 3.0, 1.05, tc);
            self.surface
                .draw_line(ccx + 1.2, ccy - 0.7, ccx + 1.2, ccy + 3.0, 1.05, tc);
            self.hits.push(HitBox {
                rect: clear_r,
                action: IslandAction::ShelfClearAll,
            });
        }

        if items.is_empty() {
            let drop_r = rect_f(x0 + pad, y0 + 50.0, w - pad * 2.0, 218.0);
            self.surface.fill_rounded_rect(
                drop_r,
                14.0,
                (0.094, 0.094, 0.106, 0.55 * a),
            );
            self.surface.stroke_rounded_rect(
                drop_r,
                14.0,
                1.0,
                (0.894, 0.894, 0.906, 0.14 * a),
            );
            let dcx = drop_r.left + (drop_r.right - drop_r.left) * 0.5;
            let dcy = drop_r.top + (drop_r.bottom - drop_r.top) * 0.5 - 12.0;
            self.surface
                .fill_ellipse(dcx, dcy, 19.0, 19.0, (1.0, 1.0, 1.0, 0.07 * a));
            self.surface
                .stroke_ellipse(dcx, dcy, 19.0, 19.0, 0.9, (1.0, 1.0, 1.0, 0.14 * a));
            let ic = (0.894, 0.894, 0.906, 0.92 * a);
            self.surface
                .draw_line(dcx, dcy - 6.5, dcx, dcy + 1.8, 1.5, ic);
            self.surface
                .draw_line(dcx - 3.4, dcy - 1.2, dcx, dcy + 2.2, 1.5, ic);
            self.surface
                .draw_line(dcx + 3.4, dcy - 1.2, dcx, dcy + 2.2, 1.5, ic);
            self.surface
                .draw_line(dcx - 6.2, dcy + 3.2, dcx - 6.2, dcy + 6.0, 1.35, ic);
            self.surface
                .draw_line(dcx - 6.2, dcy + 6.0, dcx + 6.2, dcy + 6.0, 1.35, ic);
            self.surface
                .draw_line(dcx + 6.2, dcy + 6.0, dcx + 6.2, dcy + 3.2, 1.35, ic);
            self.surface.draw_text(
                "Drop files or copy text / images",
                &self.fmt_center,
                rect_f(drop_r.left + 16.0, dcy + 26.0, drop_r.right - drop_r.left - 32.0, 22.0),
                (0.74, 0.76, 0.80, 0.90 * a),
            );
            return;
        }

        for (row_idx, item) in items[vis_start..vis_end].iter().enumerate() {
            let (row_r, activate_r, remove_r) = shelf_row_rects(x0, y0, w, row_idx);
            let row_hov = self
                .mouse_pos
                .map(|(mx, my)| point_in_rect(mx, my, row_r))
                .unwrap_or(false);
            let remove_hov = self
                .mouse_pos
                .map(|(mx, my)| point_in_rect(mx, my, remove_r))
                .unwrap_or(false);

            self.surface.fill_rounded_rect(
                row_r,
                11.0,
                (1.0, 1.0, 1.0, if row_hov { 0.11 } else { 0.055 } * a),
            );
            self.surface.stroke_rounded_rect(
                row_r,
                11.0,
                0.85,
                (1.0, 1.0, 1.0, if row_hov { 0.14 } else { 0.07 } * a),
            );

            let thumb_r = rect_f(row_r.left + 8.0, row_r.top + 7.0, 26.0, 26.0);
            match &item.kind {
                ShelfKind::Image { .. } => {
                    if let Some(bmp) = self.shelf_bitmaps.get(&item.id) {
                        self.surface.draw_bitmap_rounded(bmp, thumb_r, 6.0, a);
                    } else {
                        self.surface.fill_rounded_rect(
                            thumb_r,
                            7.0,
                            (0.894, 0.894, 0.906, 0.14 * a),
                        );
                        self.surface.stroke_rounded_rect(
                            rect_f(thumb_r.left + 5.0, thumb_r.top + 6.0, 16.0, 14.0),
                            2.5,
                            1.2,
                            (0.894, 0.894, 0.906, 0.85 * a),
                        );
                    }
                }
                ShelfKind::File { is_dir, .. } => {
                    if let Some(bmp) = self.shelf_bitmaps.get(&item.id) {
                        self.surface.draw_bitmap_rounded(bmp, thumb_r, 6.0, a);
                    } else {
                        self.surface.fill_rounded_rect(
                            thumb_r,
                            7.0,
                            (0.894, 0.894, 0.906, 0.10 * a),
                        );
                        let fc = (0.894, 0.894, 0.906, 0.88 * a);
                        if *is_dir {
                            self.surface.fill_rounded_rect(
                                rect_f(thumb_r.left + 5.5, thumb_r.top + 7.0, 7.0, 3.0),
                                1.2,
                                fc,
                            );
                            self.surface.stroke_rounded_rect(
                                rect_f(thumb_r.left + 5.5, thumb_r.top + 8.5, 15.0, 10.5),
                                2.0,
                                1.2,
                                fc,
                            );
                        } else {
                            self.surface.stroke_rounded_rect(
                                rect_f(thumb_r.left + 7.0, thumb_r.top + 5.5, 12.0, 15.0),
                                2.0,
                                1.2,
                                fc,
                            );
                            self.surface.draw_line(
                                thumb_r.left + 9.5,
                                thumb_r.top + 10.5,
                                thumb_r.left + 16.5,
                                thumb_r.top + 10.5,
                                1.0,
                                fc,
                            );
                            self.surface.draw_line(
                                thumb_r.left + 9.5,
                                thumb_r.top + 14.0,
                                thumb_r.left + 14.5,
                                thumb_r.top + 14.0,
                                1.0,
                                fc,
                            );
                        }
                    }
                }
                ShelfKind::Text { .. } => {
                    self.surface.fill_rounded_rect(
                        thumb_r,
                        7.0,
                        (0.894, 0.894, 0.906, 0.14 * a),
                    );
                    self.surface.stroke_rounded_rect(
                        thumb_r,
                        7.0,
                        0.8,
                        (0.894, 0.894, 0.906, 0.22 * a),
                    );
                    self.surface.draw_text(
                        "Aa",
                        &self.fmt_center,
                        thumb_r,
                        (0.894, 0.894, 0.906, 0.96 * a),
                    );
                }
            }

            let title_text: std::borrow::Cow<'_, str> = match &item.kind {
                ShelfKind::Text { preview, .. } => std::borrow::Cow::Borrowed(preview.as_str()),
                ShelfKind::File { name, .. } => std::borrow::Cow::Borrowed(name.as_str()),
                ShelfKind::Image { width, height, .. } => {
                    std::borrow::Cow::Owned(format!("Image · {width}×{height}"))
                }
            };
            let text_x = thumb_r.right + 10.0;
            let text_w = (remove_r.left - 8.0 - text_x).max(40.0);
            self.surface.draw_text(
                &title_text,
                &self.fmt_title,
                rect_f(text_x, row_r.top + 5.0, text_w, 16.0),
                (0.96, 0.97, 0.99, 0.98 * a),
            );
            self.surface.draw_text(
                &item.meta_label,
                &self.fmt_sub,
                rect_f(text_x, row_r.top + 21.0, text_w, 14.0),
                (0.62, 0.65, 0.70, 0.88 * a),
            );

            // Push outer row body hitbox BEFORE inner remove button hitbox (and keep them disjoint)
            self.hits.push(HitBox {
                rect: activate_r,
                action: IslandAction::ShelfActivateItem(item.id),
            });

            let rcx = remove_r.left + 12.0;
            let rcy = remove_r.top + 12.0;
            self.surface.fill_ellipse(
                rcx,
                rcy,
                11.0,
                11.0,
                (1.0, 1.0, 1.0, if remove_hov { 0.18 } else { 0.07 } * a),
            );
            let xc = (0.894, 0.894, 0.906, if remove_hov { 0.98 } else { 0.76 } * a);
            self.surface
                .draw_line(rcx - 3.3, rcy - 3.3, rcx + 3.3, rcy + 3.3, 1.35, xc);
            self.surface
                .draw_line(rcx - 3.3, rcy + 3.3, rcx + 3.3, rcy - 3.3, 1.35, xc);
            self.hits.push(HitBox {
                rect: remove_r,
                action: IslandAction::ShelfRemoveItem(item.id),
            });
        }

        // Subtle platinum scroll track when > 5 items
        if items.len() > SHELF_VISIBLE_ROWS {
            let track_h = SHELF_VISIBLE_ROWS as f32 * SHELF_ROW_H
                + (SHELF_VISIBLE_ROWS - 1) as f32 * SHELF_ROW_GAP;
            let track_x = x0 + w - 10.0;
            let track_y = y0 + 50.0;
            self.surface.fill_rounded_rect(
                rect_f(track_x, track_y, 3.0, track_h),
                1.5,
                (1.0, 1.0, 1.0, 0.08 * a),
            );
            let frac_vis = SHELF_VISIBLE_ROWS as f32 / items.len() as f32;
            let thumb_h = (track_h * frac_vis).max(24.0);
            let max_scroll = (items.len() - SHELF_VISIBLE_ROWS) as f32;
            let scroll_frac = if max_scroll > 0.0 {
                vis_start as f32 / max_scroll
            } else {
                0.0
            };
            let thumb_y = track_y + (track_h - thumb_h) * scroll_frac;
            self.surface.fill_rounded_rect(
                rect_f(track_x, thumb_y, 3.0, thumb_h),
                1.5,
                (0.894, 0.894, 0.906, 0.45 * a),
            );
        }
    }

    fn draw_waveform(
        &self,
        start_x: f32,
        mid_y: f32,
        playing: bool,
        rgb: (f32, f32, f32),
        alpha: f32,
    ) {
        let a = alpha.clamp(0.0, 1.0);
        let base_heights = [5.0f32, 11.0, 15.0, 9.0, 5.0];
        let phase_offsets = [0.0f32, 1.2, 2.4, 3.6, 4.8];
        for i in 0..5 {
            let bh = if playing {
                let s = ((self.wave_phase + phase_offsets[i]).sin() + 1.0) * 0.5;
                4.0 + s * 13.0
            } else {
                base_heights[i] * 0.45
            };
            let bx = start_x + i as f32 * 5.4;
            self.surface.fill_rounded_rect(
                rect_f(bx, mid_y - bh * 0.5, 3.0, bh),
                1.5,
                (rgb.0, rgb.1, rgb.2, 0.95 * a),
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_expanded_media(
        &mut self,
        x0: f32,
        y0: f32,
        w: f32,
        _h: f32,
        alpha: f32,
        cfg: &AppConfig,
        media: &MediaSnapshot,
        audio: AudioState,
    ) {
        let pad = 16.0;
        let art = rect_f(x0 + pad, y0 + 16.0, 58.0, 58.0);
        if let Some(bmp) = &self.art_bmp {
            self.surface.draw_bitmap_rounded(bmp, art, 11.0, alpha);
        } else {
            self.surface
                .fill_rounded_rect(art, 12.0, (1.0, 1.0, 1.0, 0.08 * alpha));
            self.surface
                .stroke_rounded_rect(art, 12.0, 1.0, (1.0, 1.0, 1.0, 0.14 * alpha));
            // Crisp vector beamed eighth-note icon (no empty grey square!)
            let nc = (0.90, 0.93, 0.98, 0.86 * alpha);
            let nx = art.left + 19.0;
            let ny = art.top + 16.0;
            self.surface.draw_line(nx + 4.0, ny + 22.0, nx + 4.0, ny + 4.0, 1.9, nc);
            self.surface.draw_line(nx + 18.0, ny + 19.0, nx + 18.0, ny + 1.0, 1.9, nc);
            self.surface.draw_line(nx + 3.5, ny + 4.0, nx + 18.5, ny + 1.0, 2.4, nc);
            self.surface.fill_ellipse(nx + 1.5, ny + 22.5, 4.0, 3.0, nc);
            self.surface.fill_ellipse(nx + 15.5, ny + 19.5, 4.0, 3.0, nc);
        }

        let title = if media.has_session {
            media.title.as_str()
        } else {
            "Not Playing"
        };
        let artist = if media.has_session {
            media.artist.as_str()
        } else {
            "Play something in Spotify or Brave"
        };
        self.surface.draw_text(
            title,
            &self.fmt_title_lg,
            rect_f(x0 + 88.0, y0 + 22.0, w - 146.0, 22.0),
            (0.98, 0.98, 1.0, alpha),
        );
        self.surface.draw_text(
            artist,
            &self.fmt_sub,
            rect_f(x0 + 88.0, y0 + 46.0, w - 146.0, 18.0),
            (0.68, 0.71, 0.76, 0.9 * alpha),
        );
        self.draw_waveform(x0 + w - 46.0, y0 + 45.0, media.is_playing, media.accent_rgb, alpha);

        // Timeline scrubber bar
        let bar_y = y0 + 92.0;
        let bar_x = x0 + 52.0;
        let bar_w = w - 104.0;
        let elapsed = if media.is_playing {
            (media.position_secs + media.sampled_at.elapsed().as_secs_f64())
                .min(media.duration_secs.max(media.position_secs))
        } else {
            media.position_secs
        };
        let frac = if media.duration_secs > 0.1 {
            (elapsed / media.duration_secs).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        self.surface.draw_text(
            &format_mmss(elapsed),
            &self.fmt_tiny,
            rect_f(x0 + pad, bar_y - 6.0, 36.0, 16.0),
            (0.66, 0.69, 0.74, alpha),
        );
        self.surface
            .fill_rounded_rect(rect_f(bar_x, bar_y, bar_w, 4.5), 2.25, (1.0, 1.0, 1.0, 0.16 * alpha));
        self.surface.fill_rounded_rect(
            rect_f(bar_x, bar_y, bar_w * frac, 4.5),
            2.25,
            (media.accent_rgb.0, media.accent_rgb.1, media.accent_rgb.2, 0.95 * alpha),
        );
        self.surface.draw_text(
            &format_mmss(media.duration_secs),
            &self.fmt_tiny,
            rect_f(x0 + w - pad - 34.0, bar_y - 6.0, 36.0, 16.0),
            (0.66, 0.69, 0.74, alpha),
        );
        if media.duration_secs > 1.0 {
            if let Some((mx, _)) = self.mouse_pos {
                let seek_frac = ((mx - bar_x) / bar_w).clamp(0.0, 1.0) as f64;
                self.hits.push(HitBox {
                    rect: rect_f(bar_x, bar_y - 8.0, bar_w, 20.0),
                    action: IslandAction::MediaSeek(seek_frac * media.duration_secs),
                });
            }
        }

        // Dead-center circular Play/Pause + Prev + Next + inline Volume bar (crisp pure-white vectors)
        let ctrl_y = y0 + 114.0;
        let center_x = x0 + w * 0.5;
        let play_r = rect_f(center_x - 20.0, ctrl_y, 40.0, 40.0);
        let prev_r = rect_f(center_x - 68.0, ctrl_y + 4.0, 34.0, 32.0);
        let next_r = rect_f(center_x + 34.0, ctrl_y + 4.0, 34.0, 32.0);

        if cfg.is_liquid_glass() {
            let play_hov = self
                .mouse_pos
                .is_some_and(|(mx, my)| point_in_rect(mx, my, play_r));
            let prev_hov = self
                .mouse_pos
                .is_some_and(|(mx, my)| point_in_rect(mx, my, prev_r));
            let next_hov = self
                .mouse_pos
                .is_some_and(|(mx, my)| point_in_rect(mx, my, next_r));
            for (r, hov) in [(prev_r, prev_hov), (next_r, next_hov)] {
                self.surface.fill_rounded_rect(
                    r,
                    16.0,
                    (1.0, 1.0, 1.0, if hov { 0.16 } else { 0.08 } * alpha),
                );
                self.surface.stroke_rounded_rect(
                    r,
                    16.0,
                    0.9,
                    (1.0, 1.0, 1.0, if hov { 0.34 } else { 0.18 } * alpha),
                );
            }
            self.surface.fill_rounded_rect(
                play_r,
                20.0,
                (1.0, 1.0, 1.0, if play_hov { 0.28 } else { 0.20 } * alpha),
            );
            self.surface.stroke_lg_rim(
                play_r,
                20.0,
                1.0,
                0.5,
                if play_hov { 0.92 } else { 0.68 } * alpha,
            );
        } else {
            self.surface
                .fill_rounded_rect(play_r, 20.0, (1.0, 1.0, 1.0, 0.18 * alpha));
        }
        let white = (0.98, 0.99, 1.0, alpha);
        let soft_w = (0.92, 0.94, 0.98, 0.94 * alpha);
        let py = ctrl_y + 20.0;
        if media.is_playing {
            self.surface
                .fill_rounded_rect(rect_f(center_x - 5.5, py - 6.5, 3.6, 13.0), 1.4, white);
            self.surface
                .fill_rounded_rect(rect_f(center_x + 1.9, py - 6.5, 3.6, 13.0), 1.4, white);
        } else {
            self.surface.fill_triangle(
                (center_x - 4.5, py - 7.0),
                (center_x - 4.5, py + 7.0),
                (center_x + 7.5, py),
                white,
            );
        }
        // Previous icon: vertical bar + left-pointing triangle
        let prx = prev_r.left + 17.0;
        self.surface
            .fill_rounded_rect(rect_f(prx - 7.0, py - 5.5, 2.2, 11.0), 0.9, soft_w);
        self.surface
            .fill_triangle((prx + 5.5, py - 6.0), (prx + 5.5, py + 6.0), (prx - 4.2, py), soft_w);
        // Next icon: right-pointing triangle + vertical bar
        let nrx = next_r.left + 17.0;
        self.surface
            .fill_triangle((nrx - 5.5, py - 6.0), (nrx - 5.5, py + 6.0), (nrx + 4.2, py), soft_w);
        self.surface
            .fill_rounded_rect(rect_f(nrx + 4.8, py - 5.5, 2.2, 11.0), 0.9, soft_w);

        self.hits.push(HitBox { rect: play_r, action: IslandAction::MediaToggle });
        self.hits.push(HitBox { rect: prev_r, action: IslandAction::MediaPrev });
        self.hits.push(HitBox { rect: next_r, action: IslandAction::MediaNext });

        // Compact speaker toggle + volume bar on right
        let sp_btn = rect_f(x0 + w - 114.0, ctrl_y + 8.0, 24.0, 24.0);
        let sp_col = if audio.muted {
            (0.95, 0.40, 0.40, alpha)
        } else {
            (0.86, 0.89, 0.95, 0.9 * alpha)
        };
        self.surface
            .draw_speaker_icon(sp_btn.left + 3.0, ctrl_y + 20.0, audio.volume, audio.muted, sp_col);
        self.hits.push(HitBox {
            rect: sp_btn,
            action: IslandAction::ToggleMute,
        });

        let vol_x = x0 + w - 86.0;
        let vol_y = ctrl_y + 18.0;
        self.surface
            .fill_rounded_rect(rect_f(vol_x, vol_y, 68.0, 5.0), 2.5, (1.0, 1.0, 1.0, 0.16 * alpha));
        let v_fill = if audio.muted { 0.0 } else { 68.0 * audio.volume };
        self.surface.fill_rounded_rect(
            rect_f(vol_x, vol_y, v_fill, 5.0),
            2.5,
            (media.accent_rgb.0, media.accent_rgb.1, media.accent_rgb.2, 0.95 * alpha),
        );
        if let Some((mx, _)) = self.mouse_pos {
            let v_target = ((mx - vol_x) / 68.0).clamp(0.0, 1.0);
            self.hits.push(HitBox {
                rect: rect_f(vol_x, vol_y - 9.0, 68.0, 22.0),
                action: IslandAction::SetVolume(v_target),
            });
        }
    }

    fn draw_gear_icon(&self, cx: f32, cy: f32, scale: f32, rgba: (f32, f32, f32, f32)) {
        self.surface
            .stroke_ellipse(cx, cy, 2.3 * scale, 2.3 * scale, 1.4, rgba);
        self.surface
            .stroke_ellipse(cx, cy, 5.2 * scale, 5.2 * scale, 1.5, rgba);
        for t in 0..6 {
            let a = (t as f32 * 60.0).to_radians();
            self.surface.draw_line(
                cx + 5.2 * scale * a.cos(),
                cy + 5.2 * scale * a.sin(),
                cx + 7.2 * scale * a.cos(),
                cy + 7.2 * scale * a.sin(),
                1.55,
                rgba,
            );
        }
    }

    fn draw_update_icon(&self, cx: f32, cy: f32, rgba: (f32, f32, f32, f32)) {
        // Vertical shaft + downward chevron into a subtle bottom tray line
        self.surface
            .draw_line(cx, cy - 5.2, cx, cy + 1.8, 1.5, rgba);
        self.surface
            .draw_line(cx - 3.2, cy - 1.0, cx, cy + 2.2, 1.5, rgba);
        self.surface
            .draw_line(cx + 3.2, cy - 1.0, cx, cy + 2.2, 1.5, rgba);
        self.surface
            .draw_line(cx - 4.5, cy + 5.0, cx + 4.5, cy + 5.0, 1.5, rgba);
        self.surface
            .draw_line(cx - 4.5, cy + 3.6, cx - 4.5, cy + 5.0, 1.5, rgba);
        self.surface
            .draw_line(cx + 4.5, cy + 3.6, cx + 4.5, cy + 5.0, 1.5, rgba);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_expanded_quick_settings(
        &mut self,
        x0: f32,
        y0: f32,
        w: f32,
        _h: f32,
        alpha: f32,
        cfg: &AppConfig,
        audio: AudioState,
        update_status: &UpdateStatus,
    ) {
        let pad = 16.0;

        // Refined macOS pill segmented switcher in header top-right: Quick | App,
        // with circular Settings [⚙] and Update icon buttons cleanly to its left.
        let (update_r, gear_r, seg) = quick_settings_header_rects(x0, y0, w);
        let (show_update_btn, show_gear_btn) = quick_settings_header_buttons_fit(x0, y0, w);

        if show_update_btn {
            let update_hov = self
                .mouse_pos
                .map(|(mx, my)| point_in_rect(mx, my, update_r))
                .unwrap_or(false);
            let ucx = update_r.left + 12.0;
            let ucy = update_r.top + 12.0;
            let update_available = matches!(update_status, UpdateStatus::Available(_));
            let update_checking = matches!(update_status, UpdateStatus::Checking);
            let update_busy = matches!(
                update_status,
                UpdateStatus::Downloading(_) | UpdateStatus::Installing(_)
            );
            let (u_fill, u_border, u_icon) = if update_available {
                (
                    (0.26, 0.70, 0.98, if update_hov { 0.34 } else { 0.24 } * alpha),
                    (0.34, 0.76, 1.0, if update_hov { 0.75 } else { 0.55 } * alpha),
                    (0.95, 0.98, 1.0, alpha),
                )
            } else if update_busy {
                (
                    (0.26, 0.70, 0.98, 0.20 * alpha),
                    (0.34, 0.78, 1.0, 0.62 * alpha),
                    (0.88, 0.96, 1.0, alpha),
                )
            } else if update_checking {
                (
                    (0.26, 0.70, 0.98, 0.12 * alpha),
                    (0.34, 0.76, 1.0, 0.28 * alpha),
                    (0.68, 0.85, 0.98, 0.72 * alpha),
                )
            } else {
                (
                    (1.0, 1.0, 1.0, if update_hov { 0.16 } else { 0.08 } * alpha),
                    (1.0, 1.0, 1.0, if update_hov { 0.22 } else { 0.10 } * alpha),
                    (0.92, 0.94, 0.98, alpha),
                )
            };
            self.surface.fill_ellipse(ucx, ucy, 12.0, 12.0, u_fill);
            self.surface
                .stroke_ellipse(ucx, ucy, 12.0, 12.0, 0.8, u_border);
            if update_busy {
                self.surface.stroke_ellipse(
                    ucx,
                    ucy,
                    13.5,
                    13.5,
                    1.0,
                    (0.34, 0.78, 1.0, 0.42 * alpha),
                );
            }
            self.draw_update_icon(ucx, ucy, u_icon);
            if update_available {
                self.surface.fill_ellipse(
                    ucx + 8.5,
                    ucy - 8.5,
                    2.6,
                    2.6,
                    (0.34, 0.78, 1.0, 0.98 * alpha),
                );
            }
            self.hits.push(HitBox {
                rect: update_r,
                action: IslandAction::CheckOrOpenUpdate,
            });
        }

        // Icon-first circular Settings / Customize button cleanly to the left of Quick | App
        if show_gear_btn {
            let gear_hov = self
                .mouse_pos
                .map(|(mx, my)| point_in_rect(mx, my, gear_r))
                .unwrap_or(false);
            let gcx = gear_r.left + 12.0;
            let gcy = gear_r.top + 12.0;
            self.surface.fill_ellipse(
                gcx,
                gcy,
                12.0,
                12.0,
                (1.0, 1.0, 1.0, if gear_hov { 0.16 } else { 0.08 } * alpha),
            );
            self.surface.stroke_ellipse(
                gcx,
                gcy,
                12.0,
                12.0,
                0.8,
                (1.0, 1.0, 1.0, if gear_hov { 0.22 } else { 0.10 } * alpha),
            );
            self.draw_gear_icon(gcx, gcy, 0.82, (0.92, 0.94, 0.98, alpha));
            self.hits.push(HitBox {
                rect: gear_r,
                action: IslandAction::OpenAppSettings,
            });
        }
        self.surface
            .fill_rounded_rect(seg, 12.0, (1.0, 1.0, 1.0, 0.06 * alpha));
        self.surface
            .stroke_rounded_rect(seg, 12.0, 0.8, (1.0, 1.0, 1.0, 0.08 * alpha));
        let t_quick = rect_f(seg.left + 2.0, seg.top + 2.0, 54.0, 20.0);
        let t_app = rect_f(seg.left + 56.0, seg.top + 2.0, 54.0, 20.0);
        for (idx, r, lbl) in [(0usize, t_quick, "Quick"), (1usize, t_app, "App")] {
            let active = self.settings_tab == idx;
            let hov = self
                .mouse_pos
                .map(|(mx, my)| point_in_rect(mx, my, r))
                .unwrap_or(false);
            if active {
                self.surface
                    .fill_rounded_rect(r, 10.0, (1.0, 1.0, 1.0, 0.18 * alpha));
            } else if hov {
                self.surface
                    .fill_rounded_rect(r, 10.0, (1.0, 1.0, 1.0, 0.07 * alpha));
            }
            self.surface.draw_text(
                lbl,
                &self.fmt_center,
                r,
                if active {
                    (0.98, 0.99, 1.0, alpha)
                } else {
                    (0.68, 0.72, 0.80, 0.88 * alpha)
                },
            );
            self.hits.push(HitBox {
                rect: r,
                action: IslandAction::SelectSettingsTab(idx),
            });
        }

        let content_y = y0 + 48.0;

        if self.settings_tab == 0 {
            // QUICK CONTROLS TAB: clean 3x2 macOS Control Center icon grid (zero 2-line subtitle clutter)
            let tile_gap = 8.0f32;
            let tile_w = (w - pad * 2.0 - tile_gap * 2.0) / 3.0;
            let tile_h = 68.0f32;
            let tiles: [(&str, bool, u8, IslandAction); 6] = [
                ("Audio", !audio.muted, 0, IslandAction::ToggleMute),
                ("Auto-Hide", cfg.smart_auto_hide, 1, IslandAction::ToggleSmartAutoHide),
                ("Acrylic", cfg.acrylic_backdrop, 2, IslandAction::ToggleAcrylic),
                ("Privacy", AiAccountStore::is_blur_enabled(), 3, IslandAction::ToggleAiBlur),
                ("Settings", false, 4, IslandAction::OpenWindowsSettings),
                ("Lock", false, 5, IslandAction::LockPc),
            ];

            for (i, (title, on, icon_kind, action)) in tiles.into_iter().enumerate() {
                let col = (i % 3) as f32;
                let row = (i / 3) as f32;
                let r = rect_f(
                    x0 + pad + col * (tile_w + tile_gap),
                    content_y + 6.0 + row * (tile_h + tile_gap),
                    tile_w,
                    tile_h,
                );
                let hov = self
                    .mouse_pos
                    .map(|(mx, my)| point_in_rect(mx, my, r))
                    .unwrap_or(false);
                let bg_a = match (on, hov) {
                    (true, true) => 0.16,
                    (true, false) => 0.11,
                    (false, true) => 0.09,
                    (false, false) => 0.05,
                };
                if cfg.is_liquid_glass() {
                    self.surface.fill_rounded_rect(
                        r,
                        14.0,
                        (1.0, 1.0, 1.0, (bg_a + 0.05) * alpha),
                    );
                    self.surface.stroke_lg_rim(
                        r,
                        14.0,
                        1.0,
                        0.5,
                        if on { 0.78 } else if hov { 0.66 } else { 0.42 } * alpha,
                    );
                } else {
                    self.surface
                        .fill_rounded_rect(r, 14.0, (1.0, 1.0, 1.0, bg_a * alpha));
                    self.surface.stroke_rounded_rect(
                        r,
                        14.0,
                        0.9,
                        (1.0, 1.0, 1.0, if on { 0.15 } else { 0.07 } * alpha),
                    );
                }

                // Prominent centered 34x34 circular icon badge
                let icx = r.left + tile_w * 0.5;
                let icy = r.top + 25.0;
                self.surface.fill_ellipse(
                    icx,
                    icy,
                    17.0,
                    17.0,
                    if on {
                        (0.96, 0.97, 1.0, 0.94 * alpha)
                    } else {
                        (1.0, 1.0, 1.0, 0.10 * alpha)
                    },
                );
                let ic = if on {
                    (0.08, 0.09, 0.12, alpha)
                } else {
                    (0.92, 0.94, 0.98, 0.92 * alpha)
                };
                match icon_kind {
                    0 => self.surface.draw_speaker_icon(icx - 7.5, icy, audio.volume, audio.muted, ic),
                    1 => {
                        self.surface.fill_rounded_rect(rect_f(icx - 7.2, icy + 3.0, 14.4, 3.0), 1.5, ic);
                        self.surface.draw_line(icx, icy - 6.0, icx, icy + 0.2, 1.55, ic);
                        self.surface.draw_line(icx - 3.2, icy - 2.6, icx, icy + 0.4, 1.55, ic);
                        self.surface.draw_line(icx + 3.2, icy - 2.6, icx, icy + 0.4, 1.55, ic);
                    }
                    2 => {
                        self.surface.stroke_rounded_rect(rect_f(icx - 6.4, icy - 6.4, 9.4, 9.4), 2.6, 1.45, ic);
                        self.surface.fill_rounded_rect(
                            rect_f(icx - 2.6, icy - 2.6, 9.4, 9.4),
                            2.6,
                            (ic.0, ic.1, ic.2, 0.72 * alpha),
                        );
                    }
                    3 => {
                        self.surface.stroke_ellipse(icx, icy, 6.8, 4.2, 1.45, ic);
                        self.surface.fill_ellipse(icx, icy, 2.0, 2.0, ic);
                        if on {
                            self.surface.draw_line(icx - 5.8, icy + 5.2, icx + 5.8, icy - 5.2, 1.55, ic);
                        }
                    }
                    4 => self.draw_gear_icon(icx, icy, 1.0, ic),
                    _ => {
                        self.surface.draw_arc(icx, icy - 2.2, 3.3, 180.0, 180.0, 1.5, ic);
                        self.surface.draw_line(icx - 3.3, icy - 2.2, icx - 3.3, icy - 0.6, 1.5, ic);
                        self.surface.draw_line(icx + 3.3, icy - 2.2, icx + 3.3, icy - 0.6, 1.5, ic);
                        self.surface.fill_rounded_rect(rect_f(icx - 5.4, icy - 0.8, 10.8, 7.4), 2.2, ic);
                    }
                }

                self.surface.draw_text(
                    title,
                    &self.fmt_center,
                    rect_f(r.left + 4.0, r.top + 46.0, tile_w - 8.0, 17.0),
                    if on {
                        (0.98, 0.99, 1.0, alpha)
                    } else {
                        (0.74, 0.78, 0.86, 0.88 * alpha)
                    },
                );

                self.hits.push(HitBox { rect: r, action });
            }
        } else {
            // APP SETTINGS TAB: single unified macOS Inset Grouped list + tactile capsule sliders + real iOS toggle
            let row_w = w - pad * 2.0;
            let group_y = content_y + 2.0;
            let group_h = 152.0;
            let group_r = rect_f(x0 + pad, group_y, row_w, group_h);
            if cfg.is_liquid_glass() {
                self.surface
                    .fill_rounded_rect(group_r, 14.0, (1.0, 1.0, 1.0, 0.09 * alpha));
                self.surface
                    .stroke_lg_rim(group_r, 14.0, 1.0, 0.5, 0.62 * alpha);
            } else {
                self.surface
                    .fill_rounded_rect(group_r, 14.0, (1.0, 1.0, 1.0, 0.055 * alpha));
                self.surface
                    .stroke_rounded_rect(group_r, 14.0, 0.9, (1.0, 1.0, 1.0, 0.085 * alpha));
            }

            let inner_l = group_r.left + 14.0;
            let inner_w = row_w - 28.0;

            // Row 1 (56px): Glass Opacity with macOS Control Center capsule slider
            let r1_y = group_y;
            let ic1 = (0.86, 0.90, 0.97, 0.86 * alpha);
            // Clean dual-circle opacity glyph
            self.surface.stroke_ellipse(inner_l + 6.0, r1_y + 16.0, 5.0, 5.0, 1.3, ic1);
            self.surface.fill_ellipse(inner_l + 8.0, r1_y + 16.0, 3.2, 3.2, (ic1.0, ic1.1, ic1.2, 0.55 * alpha));
            self.surface.draw_text(
                "Opacity",
                &self.fmt_title,
                rect_f(inner_l + 19.0, r1_y + 7.0, 160.0, 18.0),
                (0.95, 0.96, 0.99, alpha),
            );
            self.surface.draw_text(
                &format!("{}%", (cfg.dock_opacity * 100.0).round() as i32),
                &self.fmt_right,
                rect_f(group_r.right - 64.0, r1_y + 7.0, 50.0, 18.0),
                (0.70, 0.74, 0.82, 0.95 * alpha),
            );
            let op_track = rect_f(inner_l, r1_y + 30.0, inner_w, 16.0);
            let op_frac = ((cfg.dock_opacity - 0.35) / 0.60).clamp(0.0, 1.0);
            self.surface
                .fill_rounded_rect(op_track, 8.0, (1.0, 1.0, 1.0, 0.09 * alpha));
            self.surface
                .stroke_rounded_rect(op_track, 8.0, 0.8, (1.0, 1.0, 1.0, 0.10 * alpha));
            let op_fill_w = (16.0 + (inner_w - 16.0) * op_frac).clamp(16.0, inner_w);
            self.surface.fill_rounded_rect(
                rect_f(op_track.left, op_track.top, op_fill_w, 16.0),
                8.0,
                (0.95, 0.96, 0.99, 0.92 * alpha),
            );
            // Tactile inner knob detent at leading edge
            self.surface.fill_ellipse(
                op_track.left + op_fill_w - 8.0,
                op_track.top + 8.0,
                5.5,
                5.5,
                (1.0, 1.0, 1.0, alpha),
            );
            self.surface.stroke_ellipse(
                op_track.left + op_fill_w - 8.0,
                op_track.top + 8.0,
                5.5,
                5.5,
                0.8,
                (0.0, 0.0, 0.0, 0.18 * alpha),
            );
            if let Some((mx, _)) = self.mouse_pos {
                let next_op = 0.35 + ((mx - op_track.left) / inner_w).clamp(0.0, 1.0) * 0.60;
                self.hits.push(HitBox {
                    rect: rect_f(op_track.left, op_track.top - 4.0, inner_w, 24.0),
                    action: IslandAction::SetDockOpacity(next_op),
                });
            }

            // Inset hairline divider 1
            let div1_y = group_y + 56.0;
            self.surface.draw_line(
                inner_l,
                div1_y,
                group_r.right - 14.0,
                div1_y,
                1.0,
                (1.0, 1.0, 1.0, 0.075 * alpha),
            );

            // Row 2 (56px): Corner Radius with matching capsule slider
            let r2_y = div1_y;
            self.surface.stroke_rounded_rect(
                rect_f(inner_l + 1.0, r2_y + 11.0, 10.5, 10.5),
                3.5,
                1.35,
                ic1,
            );
            self.surface.draw_text(
                "Radius",
                &self.fmt_title,
                rect_f(inner_l + 19.0, r2_y + 7.0, 160.0, 18.0),
                (0.95, 0.96, 0.99, alpha),
            );
            self.surface.draw_text(
                &format!("{} px", cfg.dock_corner_radius.round() as i32),
                &self.fmt_right,
                rect_f(group_r.right - 64.0, r2_y + 7.0, 50.0, 18.0),
                (0.70, 0.74, 0.82, 0.95 * alpha),
            );
            let cr_track = rect_f(inner_l, r2_y + 30.0, inner_w, 16.0);
            let cr_frac = ((cfg.dock_corner_radius - 6.0) / 16.0).clamp(0.0, 1.0);
            self.surface
                .fill_rounded_rect(cr_track, 8.0, (1.0, 1.0, 1.0, 0.09 * alpha));
            self.surface
                .stroke_rounded_rect(cr_track, 8.0, 0.8, (1.0, 1.0, 1.0, 0.10 * alpha));
            let cr_fill_w = (16.0 + (inner_w - 16.0) * cr_frac).clamp(16.0, inner_w);
            self.surface.fill_rounded_rect(
                rect_f(cr_track.left, cr_track.top, cr_fill_w, 16.0),
                8.0,
                (0.95, 0.96, 0.99, 0.92 * alpha),
            );
            self.surface.fill_ellipse(
                cr_track.left + cr_fill_w - 8.0,
                cr_track.top + 8.0,
                5.5,
                5.5,
                (1.0, 1.0, 1.0, alpha),
            );
            self.surface.stroke_ellipse(
                cr_track.left + cr_fill_w - 8.0,
                cr_track.top + 8.0,
                5.5,
                5.5,
                0.8,
                (0.0, 0.0, 0.0, 0.18 * alpha),
            );
            if let Some((mx, _)) = self.mouse_pos {
                let next_rad = (6.0 + ((mx - cr_track.left) / inner_w).clamp(0.0, 1.0) * 16.0).round();
                self.hits.push(HitBox {
                    rect: rect_f(cr_track.left, cr_track.top - 4.0, inner_w, 24.0),
                    action: IslandAction::SetDockRadius(next_rad),
                });
            }

            // Inset hairline divider 2
            let div2_y = group_y + 112.0;
            self.surface.draw_line(
                inner_l,
                div2_y,
                group_r.right - 14.0,
                div2_y,
                1.0,
                (1.0, 1.0, 1.0, 0.075 * alpha),
            );

            // Row 3 (40px): Icon Magnification with authentic macOS/iOS pill switch
            let mag_row = rect_f(group_r.left, div2_y, row_w, 40.0);
            let mag_hov = self
                .mouse_pos
                .map(|(mx, my)| point_in_rect(mx, my, mag_row))
                .unwrap_or(false);
            if mag_hov {
                self.surface.fill_rounded_rect(
                    rect_f(group_r.left + 4.0, div2_y + 3.0, row_w - 8.0, 34.0),
                    10.0,
                    (1.0, 1.0, 1.0, 0.06 * alpha),
                );
            }
            // Subtle magnifying lens glyph
            self.surface.stroke_ellipse(inner_l + 5.5, div2_y + 19.0, 4.2, 4.2, 1.35, ic1);
            self.surface.draw_line(inner_l + 8.6, div2_y + 22.1, inner_l + 11.4, div2_y + 24.9, 1.4, ic1);
            self.surface.draw_text(
                "Magnify",
                &self.fmt_title,
                rect_f(inner_l + 19.0, div2_y, 180.0, 40.0),
                (0.95, 0.96, 0.99, alpha),
            );
            // Authentic pill toggle switch (36x20)
            let sw_r = rect_f(group_r.right - 50.0, div2_y + 10.0, 36.0, 20.0);
            self.surface.fill_rounded_rect(
                sw_r,
                10.0,
                if cfg.magnification_enabled {
                    (0.20, 0.78, 0.46, 0.92 * alpha)
                } else {
                    (1.0, 1.0, 1.0, 0.16 * alpha)
                },
            );
            let knob_x = if cfg.magnification_enabled {
                sw_r.right - 10.0
            } else {
                sw_r.left + 10.0
            };
            self.surface
                .fill_ellipse(knob_x, sw_r.top + 10.0, 7.6, 7.6, (1.0, 1.0, 1.0, alpha));
            self.hits.push(HitBox {
                rect: mag_row,
                action: IslandAction::ToggleMagnification,
            });

            // Bottom row: side-by-side All Settings (62%) + Quit (38%)
            let btn_gap = 8.0;
            let avail_w = row_w - btn_gap;
            let all_w = (avail_w * 0.62).round();
            let quit_w = avail_w - all_w;
            let btn_y = group_y + group_h + 10.0;

            let all_r = rect_f(x0 + pad, btn_y, all_w, 34.0);
            let all_hov = self
                .mouse_pos
                .map(|(mx, my)| point_in_rect(mx, my, all_r))
                .unwrap_or(false);
            self.surface.fill_rounded_rect(
                all_r,
                11.0,
                (1.0, 1.0, 1.0, if all_hov { 0.13 } else { 0.06 } * alpha),
            );
            self.surface.stroke_rounded_rect(
                all_r,
                11.0,
                0.9,
                (1.0, 1.0, 1.0, if all_hov { 0.22 } else { 0.10 } * alpha),
            );
            let ac = if all_hov {
                (0.98, 0.99, 1.0, alpha)
            } else {
                (0.86, 0.89, 0.95, 0.95 * alpha)
            };
            let acx = all_r.left + all_w * 0.5 - 38.0;
            let acy = all_r.top + 17.0;
            self.draw_gear_icon(acx, acy, 0.82, ac);
            self.surface.draw_text(
                "All Settings",
                &self.fmt_center,
                rect_f(all_r.left + 14.0, all_r.top, all_w - 14.0, 34.0),
                ac,
            );
            self.hits.push(HitBox {
                rect: all_r,
                action: IslandAction::OpenAppSettings,
            });

            let quit_r = rect_f(all_r.right + btn_gap, btn_y, quit_w, 34.0);
            let quit_hov = self
                .mouse_pos
                .map(|(mx, my)| point_in_rect(mx, my, quit_r))
                .unwrap_or(false);
            self.surface.fill_rounded_rect(
                quit_r,
                11.0,
                if quit_hov {
                    (0.90, 0.24, 0.26, 0.22 * alpha)
                } else {
                    (1.0, 1.0, 1.0, 0.045 * alpha)
                },
            );
            self.surface.stroke_rounded_rect(
                quit_r,
                11.0,
                0.9,
                if quit_hov {
                    (0.96, 0.36, 0.38, 0.38 * alpha)
                } else {
                    (1.0, 1.0, 1.0, 0.07 * alpha)
                },
            );
            let qc = if quit_hov {
                (1.0, 0.72, 0.74, alpha)
            } else {
                (0.76, 0.80, 0.88, 0.92 * alpha)
            };
            // Power glyph + centered concise label
            let qcx = quit_r.left + quit_w * 0.5 - 18.0;
            let qcy = quit_r.top + 17.0;
            self.surface
                .draw_arc(qcx, qcy + 0.5, 4.6, -50.0, 280.0, 1.45, qc);
            self.surface
                .draw_line(qcx, qcy - 5.2, qcx, qcy - 0.8, 1.5, qc);
            self.surface.draw_text(
                "Quit",
                &self.fmt_center,
                rect_f(quit_r.left + 12.0, quit_r.top, quit_w - 12.0, 34.0),
                qc,
            );
            self.hits.push(HitBox {
                rect: quit_r,
                action: IslandAction::ExitChalzDock,
            });
        }
    }

    fn draw_expanded_timer(&mut self, x0: f32, y0: f32, w: f32, _h: f32, alpha: f32) {
        let amber = (0.98, 0.72, 0.24, alpha);
        let frac = if self.timer.total_secs > 0 {
            (self.timer.remaining / self.timer.total_secs as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };

        // Left column: sculptural Apple Watch Chronograph radial dial
        let cx = x0 + 78.0;
        let cy = y0 + 104.0;

        // 12 precision outer bezel tick dots (brighter at 12 / 3 / 6 / 9 o'clock)
        for i in 0..12 {
            let angle = (i as f32 * 30.0 - 90.0).to_radians();
            let tx = cx + 51.0 * angle.cos();
            let ty = cy + 51.0 * angle.sin();
            let cardinal = i % 3 == 0;
            let dot_r = if cardinal { 1.4 } else { 1.05 };
            let dot_a = if cardinal { 0.36 } else { 0.16 };
            self.surface
                .fill_ellipse(tx, ty, dot_r, dot_r, (1.0, 1.0, 1.0, dot_a * alpha));
        }

        // Quiet glass track ellipse + warm amber progress arc
        self.surface
            .stroke_ellipse(cx, cy, 44.0, 44.0, 5.2, (1.0, 1.0, 1.0, 0.08 * alpha));
        if frac > 0.002 {
            if self.timer.running {
                self.surface.draw_arc(
                    cx,
                    cy,
                    44.0,
                    -90.0,
                    360.0 * frac,
                    9.0,
                    (0.98, 0.72, 0.24, 0.12 * alpha),
                );
            }
            self.surface
                .draw_arc(cx, cy, 44.0, -90.0, 360.0 * frac, 5.2, amber);
        }

        // Tactile circular Play / Pause icon button centered inside the dial (52x52)
        let play_r = rect_f(cx - 26.0, cy - 26.0, 52.0, 52.0);
        let p_hov = self
            .mouse_pos
            .map(|(mx, my)| {
                let dx = mx - cx;
                let dy = my - cy;
                dx * dx + dy * dy <= 27.0 * 27.0
            })
            .unwrap_or(false);
        let btn_radius = if p_hov { 27.0 } else { 26.0 };
        if self.timer.running {
            self.surface.fill_ellipse(
                cx,
                cy,
                btn_radius,
                btn_radius,
                (0.98, 0.72, 0.24, if p_hov { 0.30 } else { 0.22 } * alpha),
            );
            // Crisp amber double-bar Pause icon
            self.surface
                .fill_rounded_rect(rect_f(cx - 6.5, cy - 8.0, 4.2, 16.0), 1.6, amber);
            self.surface
                .fill_rounded_rect(rect_f(cx + 2.3, cy - 8.0, 4.2, 16.0), 1.6, amber);
        } else {
            self.surface.fill_ellipse(
                cx,
                cy,
                btn_radius,
                btn_radius,
                (0.98, 0.72, 0.24, if p_hov { 1.0 } else { 0.94 } * alpha),
            );
            // Crisp pure-dark Play triangle (optically offset +1.5px right)
            let dark = (0.07, 0.08, 0.10, alpha);
            self.surface
                .fill_triangle((cx - 5.0, cy - 8.5), (cx - 5.0, cy + 8.5), (cx + 9.0, cy), dark);
        }
        self.hits.push(HitBox {
            rect: play_r,
            action: IslandAction::TimerToggle,
        });

        // Right column: direct figure-ground hierarchy on dark glass (zero bordered cards)
        let rx = x0 + 152.0;
        let right_edge = x0 + w - 18.0;
        let rw = right_edge - rx;

        // Top header row: small stopwatch icon + quiet status label on left, circular Reset icon button on right
        let hy = y0 + 44.0;
        let hmid = hy + 14.0;
        let hdr_col = if self.timer.running {
            amber
        } else {
            (0.70, 0.74, 0.82, 0.90 * alpha)
        };
        let icx = rx + 6.5;
        self.surface.stroke_ellipse(icx, hmid, 5.5, 5.5, 1.35, hdr_col);
        self.surface
            .draw_line(icx, hmid, icx, hmid - 3.0, 1.25, hdr_col);
        self.surface
            .draw_line(icx, hmid, icx + 2.4, hmid + 1.2, 1.25, hdr_col);

        self.surface.draw_text(
            "Focus",
            &self.fmt_title,
            rect_f(rx + 18.0, hy, 44.0, 28.0),
            hdr_col,
        );
        if self.timer.running {
            self.surface
                .fill_ellipse(rx + 62.0, hmid, 2.8, 2.8, amber);
        }

        // Subtle circular Reset icon button (28x28)
        let reset_r = rect_f(right_edge - 28.0, hy, 28.0, 28.0);
        let r_hov = self
            .mouse_pos
            .map(|(mx, my)| point_in_rect(mx, my, reset_r))
            .unwrap_or(false);
        let rcx = reset_r.left + 14.0;
        let rcy = reset_r.top + 14.0;
        self.surface.fill_ellipse(
            rcx,
            rcy,
            14.0,
            14.0,
            (1.0, 1.0, 1.0, if r_hov { 0.14 } else { 0.06 } * alpha),
        );
        let r_col = if r_hov {
            (0.98, 0.99, 1.0, alpha)
        } else {
            (0.76, 0.80, 0.88, 0.88 * alpha)
        };
        self.surface
            .draw_arc(rcx, rcy, 5.8, -130.0, 275.0, 1.5, r_col);
        // Tiny arrowhead at counter-clockwise rewind start (-130 deg)
        let tip_x = rcx + 5.8 * (-130.0f32).to_radians().cos();
        let tip_y = rcy + 5.8 * (-130.0f32).to_radians().sin();
        self.surface.fill_triangle(
            (tip_x - 2.6, tip_y + 1.8),
            (tip_x + 2.6, tip_y + 1.4),
            (tip_x - 0.6, tip_y - 2.8),
            r_col,
        );
        self.hits.push(HitBox {
            rect: reset_r,
            action: IslandAction::TimerReset,
        });

        // Hero optical tabular countdown numerals directly on the glass
        self.surface.draw_text(
            &format_mmss(self.timer.remaining as f64),
            &self.fmt_timer_hero,
            rect_f(rx - 2.0, y0 + 74.0, rw + 4.0, 52.0),
            (0.98, 0.99, 1.0, alpha),
        );

        // Inline borderless preset strip (5m, 15m, 25m, 45m)
        let py = y0 + 132.0;
        let presets: [u32; 4] = [5, 15, 25, 45];
        for (i, mins) in presets.into_iter().enumerate() {
            let pr = rect_f(rx + i as f32 * (44.0 + 6.0), py, 44.0, 24.0);
            let active = self.timer.total_secs == mins * 60;
            let hov = self
                .mouse_pos
                .map(|(mx, my)| point_in_rect(mx, my, pr))
                .unwrap_or(false);
            if active {
                self.surface
                    .fill_rounded_rect(pr, 12.0, (0.98, 0.72, 0.24, 0.18 * alpha));
            } else if hov {
                self.surface
                    .fill_rounded_rect(pr, 12.0, (1.0, 1.0, 1.0, 0.09 * alpha));
            }
            self.surface.draw_text(
                &format!("{mins}m"),
                &self.fmt_center,
                pr,
                if active {
                    (0.98, 0.75, 0.28, alpha)
                } else if hov {
                    (0.92, 0.95, 1.0, 0.92 * alpha)
                } else {
                    (0.74, 0.78, 0.85, 0.72 * alpha)
                },
            );
            self.hits.push(HitBox {
                rect: pr,
                action: IslandAction::TimerSetPreset(mins),
            });
        }
    }

    fn draw_map_pin_icon(&self, cx: f32, cy: f32, scale: f32, col: (f32, f32, f32, f32)) {
        let s = scale;
        self.surface
            .fill_ellipse(cx, cy - 1.2 * s, 3.6 * s, 3.6 * s, col);
        self.surface.fill_triangle(
            (cx - 3.0 * s, cy + 0.4 * s),
            (cx + 3.0 * s, cy + 0.4 * s),
            (cx, cy + 5.8 * s),
            col,
        );
        self.surface.fill_ellipse(
            cx,
            cy - 1.2 * s,
            1.4 * s,
            1.4 * s,
            (0.06, 0.065, 0.075, col.3),
        );
    }

    fn draw_search_icon(&self, cx: f32, cy: f32, scale: f32, col: (f32, f32, f32, f32)) {
        let s = scale;
        self.surface
            .stroke_ellipse(cx - 1.2 * s, cy - 1.2 * s, 4.0 * s, 4.0 * s, 1.45, col);
        self.surface.draw_line(
            cx + 1.8 * s,
            cy + 1.8 * s,
            cx + 4.9 * s,
            cy + 4.9 * s,
            1.55,
            col,
        );
    }

    fn draw_crosshair_icon(&self, cx: f32, cy: f32, scale: f32, col: (f32, f32, f32, f32)) {
        let s = scale;
        self.surface
            .stroke_ellipse(cx, cy, 4.1 * s, 4.1 * s, 1.35, col);
        self.surface.fill_ellipse(cx, cy, 1.35 * s, 1.35 * s, col);
        let inner = 4.1 * s;
        let outer = 6.3 * s;
        self.surface
            .draw_line(cx, cy - outer, cx, cy - inner, 1.3, col);
        self.surface
            .draw_line(cx, cy + inner, cx, cy + outer, 1.3, col);
        self.surface
            .draw_line(cx - outer, cy, cx - inner, cy, 1.3, col);
        self.surface
            .draw_line(cx + inner, cy, cx + outer, cy, 1.3, col);
    }

    fn draw_close_x_icon(&self, cx: f32, cy: f32, half: f32, col: (f32, f32, f32, f32)) {
        self.surface
            .draw_line(cx - half, cy - half, cx + half, cy + half, 1.45, col);
        self.surface
            .draw_line(cx + half, cy - half, cx - half, cy + half, 1.45, col);
    }

    fn draw_weather_header_actions(
        &mut self,
        x0: f32,
        y0: f32,
        w: f32,
        alpha: f32,
        is_custom: bool,
        include_refresh: bool,
    ) {
        let (auto_opt, search_r, ref_r) = weather_header_button_rects(x0, y0, w, is_custom);

        if let Some(auto_r) = auto_opt {
            let auto_hov = self
                .mouse_pos
                .map(|(mx, my)| point_in_rect(mx, my, auto_r))
                .unwrap_or(false);
            let acx = auto_r.left + 12.0;
            let acy = auto_r.top + 12.0;
            self.surface.fill_ellipse(
                acx,
                acy,
                12.0,
                12.0,
                (1.0, 1.0, 1.0, if auto_hov { 0.14 } else { 0.06 } * alpha),
            );
            let a_col = if auto_hov {
                (0.96, 0.97, 0.99, alpha)
            } else {
                (0.76, 0.78, 0.84, 0.88 * alpha)
            };
            self.draw_crosshair_icon(acx, acy, 0.92, a_col);
            self.hits.push(HitBox {
                rect: auto_r,
                action: IslandAction::ResetWeatherLocationAuto,
            });
        }

        let search_hov = self
            .mouse_pos
            .map(|(mx, my)| point_in_rect(mx, my, search_r))
            .unwrap_or(false);
        let scx = search_r.left + 12.0;
        let scy = search_r.top + 12.0;
        let search_fill_a = if self.weather_search_open {
            if search_hov { 0.22 } else { 0.16 }
        } else if search_hov {
            0.14
        } else {
            0.06
        };
        self.surface
            .fill_ellipse(scx, scy, 12.0, 12.0, (1.0, 1.0, 1.0, search_fill_a * alpha));
        if self.weather_search_open {
            self.surface
                .stroke_ellipse(scx, scy, 11.5, 11.5, 0.9, (1.0, 1.0, 1.0, 0.18 * alpha));
        }
        let s_col = if self.weather_search_open || search_hov {
            (0.96, 0.97, 0.99, alpha)
        } else {
            (0.76, 0.78, 0.84, 0.88 * alpha)
        };
        self.draw_search_icon(scx, scy, 0.92, s_col);
        self.hits.push(HitBox {
            rect: search_r,
            action: IslandAction::WeatherSearchFocusChanged(!self.weather_search_open),
        });

        if include_refresh {
            let ref_hov = self
                .mouse_pos
                .map(|(mx, my)| point_in_rect(mx, my, ref_r))
                .unwrap_or(false);
            let rcx = ref_r.left + 12.0;
            let rcy = ref_r.top + 12.0;
            self.surface.fill_ellipse(
                rcx,
                rcy,
                12.0,
                12.0,
                (1.0, 1.0, 1.0, if ref_hov { 0.14 } else { 0.06 } * alpha),
            );
            let r_col = if ref_hov {
                (0.96, 0.97, 0.99, alpha)
            } else {
                (0.76, 0.78, 0.84, 0.88 * alpha)
            };
            self.surface
                .draw_arc(rcx, rcy, 5.0, -50.0, 275.0, 1.4, r_col);
            let tip_x = rcx + 5.0 * (-50.0f32).to_radians().cos();
            let tip_y = rcy + 5.0 * (-50.0f32).to_radians().sin();
            self.surface.fill_triangle(
                (tip_x - 2.4, tip_y + 1.0),
                (tip_x + 2.0, tip_y + 1.8),
                (tip_x + 0.8, tip_y - 2.4),
                r_col,
            );
            self.hits.push(HitBox {
                rect: ref_r,
                action: IslandAction::RefreshWeather,
            });
        }
    }

    fn draw_weather_search_panel(
        &mut self,
        gfx: &GfxContext,
        x0: f32,
        y0: f32,
        w: f32,
        alpha: f32,
        weather: &WeatherSnapshot,
    ) {
        let (input_r, clear_r, list_y) = weather_search_layout_rects(x0, y0, w);

        // Recessed monochrome obsidian glass input well (#18181B)
        self.surface
            .fill_rounded_rect(input_r, 11.0, (0.094, 0.094, 0.106, 0.84 * alpha));
        self.surface
            .stroke_rounded_rect(input_r, 11.0, 1.0, (1.0, 1.0, 1.0, 0.16 * alpha));

        // Left monochrome magnifying glass glyph inside input well
        self.draw_search_icon(
            input_r.left + 16.0,
            input_r.top + (input_r.bottom - input_r.top) * 0.5,
            0.85,
            (0.62, 0.64, 0.69, 0.90 * alpha),
        );

        let text_left = input_r.left + 32.0;
        let text_w = (clear_r.left - 8.0 - text_left).max(24.0);
        let text_r = rect_f(text_left, input_r.top + 8.0, text_w, 18.0);
        let caret_top = input_r.top + 9.0;
        let caret_bot = input_r.bottom - 9.0;

        if self.weather_search_query.is_empty() {
            self.surface.draw_text(
                "Search city...",
                &self.fmt_title,
                text_r,
                (0.62, 0.64, 0.69, 0.74 * alpha),
            );
            if self.weather_search_caret_on {
                self.surface.draw_line(
                    text_r.left + 0.5,
                    caret_top,
                    text_r.left + 0.5,
                    caret_bot,
                    1.5,
                    (0.90, 0.91, 0.94, 0.92 * alpha),
                );
            }
        } else {
            self.surface.draw_text(
                &self.weather_search_query,
                &self.fmt_title,
                text_r,
                (0.96, 0.97, 0.99, alpha),
            );
            if self.weather_search_caret_on {
                let measured_w =
                    measure_text_width_with_trailing(gfx, &self.weather_search_query, &self.fmt_title);
                let caret_x = (text_r.left + measured_w + 1.5).min(text_r.right - 1.5);
                self.surface.draw_line(
                    caret_x,
                    caret_top,
                    caret_x,
                    caret_bot,
                    1.5,
                    (0.90, 0.91, 0.94, 0.95 * alpha),
                );
            }
        }

        // Push input pill hitbox first so the clear/close button on top wins in reverse hit-test
        self.hits.push(HitBox {
            rect: input_r,
            action: IslandAction::WeatherSearchFocusChanged(true),
        });

        // Right icon-only `×` clear/close button
        let clear_hov = self
            .mouse_pos
            .map(|(mx, my)| point_in_rect(mx, my, clear_r))
            .unwrap_or(false);
        let ccx = (clear_r.left + clear_r.right) * 0.5;
        let ccy = (clear_r.top + clear_r.bottom) * 0.5;
        self.surface.fill_ellipse(
            ccx,
            ccy,
            10.5,
            10.5,
            (1.0, 1.0, 1.0, if clear_hov { 0.16 } else { 0.06 } * alpha),
        );
        self.draw_close_x_icon(
            ccx,
            ccy,
            3.6,
            if clear_hov {
                (0.96, 0.97, 0.99, alpha)
            } else {
                (0.68, 0.70, 0.75, 0.90 * alpha)
            },
        );
        let clear_action = if self.weather_search_query.is_empty() {
            IslandAction::WeatherSearchFocusChanged(false)
        } else {
            IslandAction::SearchWeatherLocations(String::new())
        };
        self.hits.push(HitBox {
            rect: clear_r,
            action: clear_action,
        });

        // Results list or quiet helper states
        let trimmed = self.weather_search_query.trim();
        let pad = 18.0;
        let strip_w = w - pad * 2.0;

        if trimmed.is_empty() {
            if weather.is_custom_location {
                let auto_row = weather_search_row_rect(x0, y0, w, 0);
                let hov = self
                    .mouse_pos
                    .map(|(mx, my)| point_in_rect(mx, my, auto_row))
                    .unwrap_or(false);
                self.surface.fill_rounded_rect(
                    auto_row,
                    10.0,
                    if hov {
                        (0.141, 0.141, 0.161, 0.90 * alpha)
                    } else {
                        (0.094, 0.094, 0.106, 0.58 * alpha)
                    },
                );
                self.surface.stroke_rounded_rect(
                    auto_row,
                    10.0,
                    0.9,
                    (1.0, 1.0, 1.0, if hov { 0.14 } else { 0.08 } * alpha),
                );
                self.draw_crosshair_icon(
                    auto_row.left + 17.0,
                    auto_row.top + WEATHER_SEARCH_ROW_H * 0.5,
                    0.88,
                    if hov {
                        (0.96, 0.97, 0.99, alpha)
                    } else {
                        (0.84, 0.86, 0.90, 0.92 * alpha)
                    },
                );
                self.surface.draw_text(
                    "Use Automatic Location",
                    &self.fmt_title,
                    rect_f(auto_row.left + 32.0, auto_row.top + 10.0, strip_w - 44.0, 18.0),
                    (0.92, 0.93, 0.96, alpha),
                );
                self.hits.push(HitBox {
                    rect: auto_row,
                    action: IslandAction::ResetWeatherLocationAuto,
                });

                self.surface.draw_text(
                    "Type a city name",
                    &self.fmt_center,
                    rect_f(x0 + pad, auto_row.bottom + 26.0, strip_w, 20.0),
                    (0.62, 0.64, 0.69, 0.78 * alpha),
                );
            } else {
                self.surface.draw_text(
                    "Type a city name",
                    &self.fmt_center,
                    rect_f(x0 + pad, list_y + 44.0, strip_w, 20.0),
                    (0.62, 0.64, 0.69, 0.78 * alpha),
                );
            }
            return;
        }

        if trimmed.chars().count() < 2 {
            self.surface.draw_text(
                "Type a city name",
                &self.fmt_center,
                rect_f(x0 + pad, list_y + 44.0, strip_w, 20.0),
                (0.62, 0.64, 0.69, 0.78 * alpha),
            );
            return;
        }

        if self.weather_search_loading || self.weather_search_results.is_empty() {
            let helper = if self.weather_search_loading {
                "Searching cities..."
            } else if let Some(ref err) = self.weather_search_error {
                if err.is_empty() {
                    "Search unavailable"
                } else {
                    err.as_str()
                }
            } else {
                "No matching cities"
            };
            self.surface.draw_text(
                helper,
                &self.fmt_center,
                rect_f(x0 + pad, list_y + 44.0, strip_w, 20.0),
                (0.62, 0.64, 0.69, 0.84 * alpha),
            );
            return;
        }

        let visible_results: Vec<WeatherLocation> =
            self.weather_search_results.iter().take(5).cloned().collect();
        for (i, loc) in visible_results.into_iter().enumerate() {
            let row_r = weather_search_row_rect(x0, y0, w, i);
            let hov = self
                .mouse_pos
                .map(|(mx, my)| point_in_rect(mx, my, row_r))
                .unwrap_or(false);
            let selected = i == self.weather_search_selected;
            let active = selected || hov;

            let fill_col = if active {
                (0.141, 0.141, 0.161, if hov { 0.92 } else { 0.84 } * alpha)
            } else {
                (0.094, 0.094, 0.106, 0.44 * alpha)
            };
            let border_col = if active {
                (1.0, 1.0, 1.0, if hov { 0.15 } else { 0.11 } * alpha)
            } else {
                (1.0, 1.0, 1.0, 0.05 * alpha)
            };
            self.surface.fill_rounded_rect(row_r, 10.0, fill_col);
            self.surface
                .stroke_rounded_rect(row_r, 10.0, 0.85, border_col);

            let pin_col = if active {
                (0.90, 0.91, 0.94, 0.95 * alpha)
            } else {
                (0.62, 0.64, 0.69, 0.82 * alpha)
            };
            self.draw_map_pin_icon(
                row_r.left + 15.0,
                row_r.top + WEATHER_SEARCH_ROW_H * 0.5 - 1.0,
                0.82,
                pin_col,
            );

            let sub = loc.subtitle();
            if sub.is_empty() {
                self.surface.draw_text(
                    &loc.city,
                    &self.fmt_title,
                    rect_f(row_r.left + 29.0, row_r.top + 10.0, strip_w - 40.0, 18.0),
                    (0.96, 0.97, 0.99, alpha),
                );
            } else {
                self.surface.draw_text(
                    &loc.city,
                    &self.fmt_title,
                    rect_f(row_r.left + 29.0, row_r.top + 4.0, strip_w - 40.0, 16.0),
                    (0.96, 0.97, 0.99, alpha),
                );
                self.surface.draw_text(
                    &sub,
                    &self.fmt_sub,
                    rect_f(row_r.left + 29.0, row_r.top + 20.0, strip_w - 40.0, 14.0),
                    (0.62, 0.64, 0.69, 0.90 * alpha),
                );
            }

            self.hits.push(HitBox {
                rect: row_r,
                action: IslandAction::SelectWeatherLocation(loc),
            });
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_expanded_weather(
        &mut self,
        gfx: &GfxContext,
        x0: f32,
        y0: f32,
        w: f32,
        _h: f32,
        alpha: f32,
        weather: &WeatherSnapshot,
    ) {
        let pad = 18.0;

        // Cold-boot loading or offline state when no cached data is available yet
        if !weather.has_data {
            if self.weather_search_open {
                let header_title = if weather.city.is_empty() {
                    "Weather"
                } else {
                    weather.city.as_str()
                };
                if weather.is_custom_location {
                    self.draw_map_pin_icon(
                        x0 + pad + 5.0,
                        y0 + 27.0,
                        1.0,
                        (0.84, 0.86, 0.90, 0.92 * alpha),
                    );
                }
                let title_x = if weather.is_custom_location {
                    x0 + pad + 15.0
                } else {
                    x0 + pad
                };
                self.surface.draw_text(
                    header_title,
                    &self.fmt_title_lg,
                    rect_f(title_x, y0 + 17.0, 220.0, 22.0),
                    (0.96, 0.97, 0.99, alpha),
                );
                self.surface.draw_text(
                    "Choose a city or switch to Auto",
                    &self.fmt_sub,
                    rect_f(x0 + pad, y0 + 44.0, 240.0, 18.0),
                    (0.62, 0.64, 0.69, 0.88 * alpha),
                );
                self.draw_weather_header_actions(x0, y0, w, alpha, weather.is_custom_location, true);
                self.draw_weather_search_panel(gfx, x0, y0, w, alpha, weather);
                return;
            }

            self.draw_weather_header_actions(
                x0,
                y0,
                w,
                alpha,
                weather.is_custom_location,
                !weather.loading,
            );

            if weather.loading {
                self.draw_weather_icon(
                    x0 + w * 0.5,
                    y0 + 76.0,
                    1.5,
                    WeatherKind::PartlyCloudyDay,
                    alpha,
                );
                self.surface.draw_text(
                    "Detecting local weather...",
                    &self.fmt_center,
                    rect_f(x0 + 24.0, y0 + 114.0, w - 48.0, 22.0),
                    (0.76, 0.80, 0.88, 0.92 * alpha),
                );
                return;
            }

            self.draw_weather_icon(x0 + w * 0.5, y0 + 66.0, 1.35, WeatherKind::Cloudy, alpha * 0.85);
            let err_txt = weather
                .error
                .as_deref()
                .unwrap_or("Unable to load local weather");
            self.surface.draw_text(
                err_txt,
                &self.fmt_center,
                rect_f(x0 + 24.0, y0 + 100.0, w - 48.0, 20.0),
                (0.74, 0.78, 0.86, 0.92 * alpha),
            );
            let retry_r = rect_f(x0 + (w - 88.0) * 0.5, y0 + 130.0, 88.0, 28.0);
            let hov = self
                .mouse_pos
                .map(|(mx, my)| point_in_rect(mx, my, retry_r))
                .unwrap_or(false);
            self.surface.fill_rounded_rect(
                retry_r,
                14.0,
                (1.0, 1.0, 1.0, if hov { 0.20 } else { 0.12 } * alpha),
            );
            self.surface.draw_text(
                "Retry",
                &self.fmt_center,
                retry_r,
                (0.97, 0.98, 1.0, alpha),
            );
            self.hits.push(HitBox {
                rect: retry_r,
                action: IslandAction::RefreshWeather,
            });
            return;
        }

        // Hero Top Row: Optional custom pin + City + Condition/H-L on left; Vector sky art + Hero Temp + Icon Actions on right
        let is_custom = weather.is_custom_location;
        if is_custom {
            self.draw_map_pin_icon(
                x0 + pad + 5.0,
                y0 + 27.0,
                1.0,
                (0.84, 0.86, 0.90, 0.92 * alpha),
            );
        }

        let city = if weather.city.is_empty() {
            "Local Weather"
        } else {
            weather.city.as_str()
        };
        let (city_x, city_w, sub_w, hero_icon_cx, hero_icon_scale, temp_r) =
            weather_header_hero_geometry(x0, y0, w, is_custom);
        self.surface.draw_text(
            city,
            &self.fmt_title_lg,
            rect_f(city_x, y0 + 17.0, city_w, 22.0),
            (0.98, 0.99, 1.0, alpha),
        );

        let now_unix = crate::sys::weather::now_unix_secs();
        let today_iso = if now_unix > 0 {
            crate::sys::weather::forecast_today_iso(now_unix, weather.utc_offset_secs)
        } else {
            let st = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
            format!("{:04}-{:02}-{:02}", st.wYear, st.wMonth, st.wDay)
        };
        let daily_rows = crate::sys::weather::visible_daily_forecasts(&weather.daily, &today_iso, 5);
        let (hero_high, hero_low) = daily_rows
            .first()
            .filter(|(d, _)| d.iso_date == today_iso)
            .map(|(d, _)| (d.high_c, d.low_c))
            .unwrap_or((weather.high_c, weather.low_c));

        let sub_line = format!(
            "{}  ·  H:{}°  L:{}°",
            weather.condition, hero_high, hero_low
        );
        self.surface.draw_text(
            &sub_line,
            &self.fmt_sub,
            rect_f(x0 + pad, y0 + 44.0, sub_w, 18.0),
            (0.70, 0.74, 0.82, 0.90 * alpha),
        );

        // Hero weather illustration + Hero temperature
        self.draw_weather_icon(hero_icon_cx, y0 + 43.0, hero_icon_scale, weather.kind, alpha);
        self.surface.draw_text(
            &format!("{}°", weather.temp_c),
            &self.fmt_temp_hero,
            temp_r,
            (0.98, 0.99, 1.0, alpha),
        );

        // Top-right icon-only actions: [Auto-Locate (when custom)] [Search] [Refresh]
        self.draw_weather_header_actions(x0, y0, w, alpha, is_custom, true);

        // When city search is open, replace the lower forecast region cleanly
        if self.weather_search_open {
            self.draw_weather_search_panel(gfx, x0, y0, w, alpha, weather);
            return;
        }

        // Sunken 5-Hour Forecast Band (honest outdated cue when cached hourly is stale)
        let strip_w = w - pad * 2.0;
        let band_r = rect_f(x0 + pad, y0 + 78.0, strip_w, 68.0);
        self.surface
            .fill_rounded_rect(band_r, 12.0, (1.0, 1.0, 1.0, 0.045 * alpha));
        self.surface
            .stroke_rounded_rect(band_r, 12.0, 0.8, (1.0, 1.0, 1.0, 0.07 * alpha));

        if weather.is_hourly_stale(now_unix) || weather.hourly.is_empty() {
            self.surface.draw_text(
                "Forecast outdated · Tap ↻ to refresh",
                &self.fmt_center,
                band_r,
                (0.70, 0.74, 0.82, 0.88 * alpha),
            );
            self.hits.push(HitBox {
                rect: band_r,
                action: IslandAction::RefreshWeather,
            });
        } else {
            let col_w = strip_w / 5.0;
            for (i, slot) in weather.hourly.iter().take(5).enumerate() {
                let col_x = band_r.left + i as f32 * col_w;
                let col_cx = col_x + col_w * 0.5;
                let is_now = i == 0;

                self.surface.draw_text(
                    &slot.label,
                    &self.fmt_tiny_center,
                    rect_f(col_x, band_r.top + 6.0, col_w, 14.0),
                    if is_now {
                        (0.96, 0.97, 1.0, 0.96 * alpha)
                    } else {
                        (0.68, 0.72, 0.80, 0.84 * alpha)
                    },
                );
                self.draw_weather_icon(col_cx, band_r.top + 33.0, 0.66, slot.kind, alpha);
                self.surface.draw_text(
                    &format!("{}°", slot.temp_c),
                    &self.fmt_center,
                    rect_f(col_x, band_r.top + 47.0, col_w, 16.0),
                    (0.96, 0.97, 1.0, 0.95 * alpha),
                );
            }
        }

        // 5-Day Forecast Rows with horizontal temperature range bars
        if !daily_rows.is_empty() {
            let week_min = daily_rows.iter().map(|(d, _)| d.low_c).min().unwrap_or(0);
            let week_max = daily_rows.iter().map(|(d, _)| d.high_c).max().unwrap_or(1);
            let list_y = y0 + 154.0;
            let row_h = 31.0f32;
            let bar_x = x0 + pad + 132.0;
            let bar_w = (x0 + w - pad - 44.0) - bar_x;

            for (i, (day, day_label)) in daily_rows.iter().enumerate() {
                let ry = list_y + i as f32 * row_h;
                let rmid = ry + row_h * 0.5;
                if i > 0 {
                    self.surface.draw_line(
                        x0 + pad,
                        ry,
                        x0 + w - pad,
                        ry,
                        1.0,
                        (1.0, 1.0, 1.0, 0.06 * alpha),
                    );
                }

                // Day label
                self.surface.draw_text(
                    day_label,
                    &self.fmt_title,
                    rect_f(x0 + pad, ry, 52.0, row_h),
                    if day_label == "Today" {
                        (0.98, 0.99, 1.0, alpha)
                    } else {
                        (0.76, 0.80, 0.88, 0.92 * alpha)
                    },
                );

                // Mini weather vector icon
                self.draw_weather_icon(x0 + pad + 69.0, rmid, 0.62, day.kind, alpha);

                // Low temp (muted)
                self.surface.draw_text(
                    &format!("{}°", day.low_c),
                    &self.fmt_right,
                    rect_f(x0 + pad + 88.0, ry, 34.0, row_h),
                    (0.66, 0.70, 0.78, 0.88 * alpha),
                );

                // Temperature range track + warm sky-to-amber pill segment
                let track_y = rmid - 2.25;
                self.surface.fill_rounded_rect(
                    rect_f(bar_x, track_y, bar_w, 4.5),
                    2.25,
                    (1.0, 1.0, 1.0, 0.10 * alpha),
                );
                let (f_start, f_end) =
                    temp_range_bar_fraction(day.low_c, day.high_c, week_min, week_max);
                let seg_x = bar_x + f_start * bar_w;
                let seg_w = ((f_end - f_start) * bar_w)
                    .max(10.0)
                    .min((bar_w - (seg_x - bar_x)).max(4.0));
                // Base cool-sky to warm-amber split pill
                self.surface.fill_rounded_rect(
                    rect_f(seg_x, track_y, seg_w, 4.5),
                    2.25,
                    (0.46, 0.76, 0.98, 0.92 * alpha),
                );
                if seg_w > 12.0 {
                    let warm_x = seg_x + seg_w * 0.42;
                    let warm_w = seg_w - (warm_x - seg_x);
                    self.surface.fill_rounded_rect(
                        rect_f(warm_x, track_y, warm_w, 4.5),
                        2.25,
                        (0.98, 0.74, 0.28, 0.94 * alpha),
                    );
                }

                // High temp (crisp bright white)
                self.surface.draw_text(
                    &format!("{}°", day.high_c),
                    &self.fmt_right,
                    rect_f(x0 + w - pad - 36.0, ry, 36.0, row_h),
                    (0.98, 0.99, 1.0, 0.98 * alpha),
                );
            }
        }

        // Whisper-quiet icon-first metadata footer line ([thermometer] XX° · [droplet] XX% · [wind] XX km/h)
        let fy = y0 + 318.0;
        let fmid = fy + 9.0;
        let meta_col = (0.66, 0.70, 0.78, 0.86 * alpha);
        let glyph_col = (0.64, 0.76, 0.92, 0.86 * alpha);

        // Crisp vector thermometer glyph (vertical stem + bottom bulb)
        let tx = x0 + pad + 3.5;
        self.surface
            .draw_line(tx, fmid - 4.8, tx, fmid + 1.4, 1.5, glyph_col);
        self.surface
            .fill_ellipse(tx, fmid + 2.4, 2.3, 2.3, glyph_col);
        self.surface.draw_text(
            &format!("{}°", weather.feels_like_c),
            &self.fmt_sub,
            rect_f(tx + 7.0, fy, 30.0, 18.0),
            meta_col,
        );
        self.surface
            .fill_ellipse(tx + 38.0, fmid, 1.3, 1.3, (1.0, 1.0, 1.0, 0.28 * alpha));

        // Tiny vector water droplet glyph
        let dx = tx + 50.0;
        self.surface.fill_triangle(
            (dx, fmid - 4.8),
            (dx - 3.0, fmid + 1.0),
            (dx + 3.0, fmid + 1.0),
            glyph_col,
        );
        self.surface.fill_ellipse(dx, fmid + 1.4, 3.0, 2.8, glyph_col);
        self.surface.draw_text(
            &format!("{}%", weather.humidity_pct),
            &self.fmt_sub,
            rect_f(dx + 7.5, fy, 34.0, 18.0),
            meta_col,
        );
        self.surface
            .fill_ellipse(dx + 45.0, fmid, 1.3, 1.3, (1.0, 1.0, 1.0, 0.28 * alpha));

        // Tiny vector wind streaks glyph
        let wx = dx + 56.0;
        self.surface
            .draw_line(wx, fmid - 2.6, wx + 8.5, fmid - 2.6, 1.25, glyph_col);
        self.surface
            .draw_line(wx + 1.5, fmid + 0.6, wx + 11.0, fmid + 0.6, 1.25, glyph_col);
        self.surface
            .draw_line(wx, fmid + 3.6, wx + 7.0, fmid + 3.6, 1.25, glyph_col);
        self.surface.draw_text(
            &format!("{} km/h", weather.wind_kmh),
            &self.fmt_sub,
            rect_f(wx + 15.0, fy, 64.0, 18.0),
            meta_col,
        );

        if let Some(fresh) = weather.freshness_label(now_unix) {
            let fresh_col = if weather.error.is_some() {
                (0.96, 0.74, 0.34, 0.88 * alpha)
            } else {
                (0.64, 0.68, 0.76, 0.82 * alpha)
            };
            self.surface.draw_text(
                &fresh,
                &self.fmt_right,
                rect_f(x0 + w - pad - 156.0, fy, 156.0, 18.0),
                fresh_col,
            );
        }
    }

    fn draw_cloud_shape(&self, cx: f32, cy: f32, scale: f32, rgba: (f32, f32, f32, f32)) {
        let s = scale;
        self.surface.fill_ellipse(cx - 4.2 * s, cy + 0.8 * s, 4.4 * s, 3.8 * s, rgba);
        self.surface.fill_ellipse(cx + 0.6 * s, cy - 1.8 * s, 5.2 * s, 4.6 * s, rgba);
        self.surface.fill_ellipse(cx + 5.2 * s, cy + 1.0 * s, 3.8 * s, 3.4 * s, rgba);
        self.surface.fill_rounded_rect(
            rect_f(cx - 8.4 * s, cy + 0.2 * s, 17.2 * s, 4.6 * s),
            2.3 * s,
            rgba,
        );
    }

    fn draw_weather_icon(&self, cx: f32, cy: f32, scale: f32, kind: WeatherKind, alpha: f32) {
        let s = scale;
        let sun_gold = (1.0, 0.80, 0.26, alpha);
        let moon_silver = (0.88, 0.93, 1.0, alpha);
        let moon_glow = (0.68, 0.80, 1.0, 0.32 * alpha);
        let cloud_light = (0.94, 0.96, 1.0, 0.96 * alpha);
        let cloud_slate = (0.78, 0.83, 0.92, 0.94 * alpha);
        let cloud_dark = (0.64, 0.70, 0.80, 0.82 * alpha);
        let rain_blue = (0.42, 0.76, 1.0, 0.95 * alpha);

        match kind {
            WeatherKind::ClearDay => {
                self.surface
                    .fill_ellipse(cx, cy, 10.8 * s, 10.8 * s, (1.0, 0.78, 0.24, 0.14 * alpha));
                self.surface
                    .fill_ellipse(cx, cy, 7.6 * s, 7.6 * s, (1.0, 0.80, 0.26, 0.22 * alpha));
                self.surface.fill_ellipse(cx, cy, 5.5 * s, 5.5 * s, sun_gold);
                for i in 0..8 {
                    let a = (i as f32 * 45.0).to_radians();
                    let r0 = 7.4 * s;
                    let r1 = 9.8 * s;
                    self.surface.draw_line(
                        cx + r0 * a.cos(),
                        cy + r0 * a.sin(),
                        cx + r1 * a.cos(),
                        cy + r1 * a.sin(),
                        (1.35 * s).max(1.0),
                        (1.0, 0.84, 0.36, 0.92 * alpha),
                    );
                }
            }
            WeatherKind::ClearNight => {
                // Crisp arc-drawn crescent moon with soft inner glow (zero solid-black cutout)
                self.surface
                    .draw_arc(cx, cy, 5.8 * s, 32.0, 224.0, (4.2 * s).max(2.2), moon_glow);
                self.surface
                    .draw_arc(cx, cy, 5.8 * s, 36.0, 216.0, (2.4 * s).max(1.4), moon_silver);
                self.surface.draw_arc(
                    cx - 1.1 * s,
                    cy + 0.5 * s,
                    4.4 * s,
                    58.0,
                    172.0,
                    (1.35 * s).max(0.9),
                    (0.82, 0.89, 1.0, 0.85 * alpha),
                );
                self.surface.fill_ellipse(
                    cx + 6.4 * s,
                    cy - 5.2 * s,
                    1.15 * s,
                    1.15 * s,
                    (0.92, 0.96, 1.0, 0.90 * alpha),
                );
                self.surface.fill_ellipse(
                    cx + 8.2 * s,
                    cy + 0.8 * s,
                    0.85 * s,
                    0.85 * s,
                    (0.84, 0.90, 1.0, 0.72 * alpha),
                );
            }
            WeatherKind::PartlyCloudyDay => {
                let sx = cx + 4.4 * s;
                let sy = cy - 3.6 * s;
                self.surface
                    .fill_ellipse(sx, sy, 7.2 * s, 7.2 * s, (1.0, 0.78, 0.24, 0.18 * alpha));
                self.surface.fill_ellipse(sx, sy, 4.6 * s, 4.6 * s, sun_gold);
                self.draw_cloud_shape(cx - 1.4 * s, cy + 2.2 * s, s * 0.95, cloud_light);
            }
            WeatherKind::PartlyCloudyNight => {
                let mx = cx + 4.2 * s;
                let my = cy - 4.0 * s;
                self.surface
                    .draw_arc(mx, my, 4.2 * s, 34.0, 220.0, (3.1 * s).max(1.8), moon_glow);
                self.surface
                    .draw_arc(mx, my, 4.2 * s, 38.0, 212.0, (1.9 * s).max(1.2), moon_silver);
                self.draw_cloud_shape(cx - 1.4 * s, cy + 2.2 * s, s * 0.95, cloud_slate);
            }
            WeatherKind::Cloudy => {
                self.draw_cloud_shape(cx + 2.4 * s, cy - 2.2 * s, s * 0.82, cloud_dark);
                self.draw_cloud_shape(cx - 1.2 * s, cy + 1.6 * s, s * 0.96, cloud_light);
            }
            WeatherKind::Fog => {
                self.draw_cloud_shape(cx, cy - 2.4 * s, s * 0.88, cloud_slate);
                let mist = (0.76, 0.82, 0.92, 0.70 * alpha);
                self.surface.fill_rounded_rect(
                    rect_f(cx - 7.5 * s, cy + 4.2 * s, 14.0 * s, 1.6 * s),
                    0.8 * s,
                    mist,
                );
                self.surface.fill_rounded_rect(
                    rect_f(cx - 5.2 * s, cy + 7.2 * s, 12.2 * s, 1.6 * s),
                    0.8 * s,
                    (0.76, 0.82, 0.92, 0.50 * alpha),
                );
            }
            WeatherKind::Drizzle | WeatherKind::Rain | WeatherKind::Showers => {
                self.draw_cloud_shape(cx, cy - 2.6 * s, s * 0.92, cloud_slate);
                let drop_len = if matches!(kind, WeatherKind::Drizzle) {
                    3.2 * s
                } else {
                    4.8 * s
                };
                let stroke = (1.45 * s).max(1.0);
                for dx in [-4.4 * s, 0.2 * s, 4.8 * s] {
                    self.surface.draw_line(
                        cx + dx,
                        cy + 3.8 * s,
                        cx + dx - 1.4 * s,
                        cy + 3.8 * s + drop_len,
                        stroke,
                        rain_blue,
                    );
                }
            }
            WeatherKind::Snow => {
                self.draw_cloud_shape(cx, cy - 2.6 * s, s * 0.92, cloud_light);
                let snow = (0.88, 0.95, 1.0, 0.95 * alpha);
                let r = (1.3 * s).max(1.0);
                for (dx, dy) in [(-4.8, 5.2), (-0.8, 7.2), (3.0, 5.0), (5.8, 7.6)] {
                    self.surface
                        .fill_ellipse(cx + dx * s, cy + dy * s, r, r, snow);
                }
            }
            WeatherKind::Thunderstorm => {
                self.draw_cloud_shape(cx, cy - 3.0 * s, s * 0.92, cloud_dark);
                let bolt = (1.0, 0.82, 0.22, alpha);
                self.surface.fill_triangle(
                    (cx + 0.8 * s, cy + 1.8 * s),
                    (cx - 2.6 * s, cy + 6.4 * s),
                    (cx + 0.6 * s, cy + 6.4 * s),
                    bolt,
                );
                self.surface.fill_triangle(
                    (cx - 0.4 * s, cy + 5.6 * s),
                    (cx + 2.8 * s, cy + 5.6 * s),
                    (cx - 1.2 * s, cy + 10.6 * s),
                    bolt,
                );
                let stroke = (1.3 * s).max(1.0);
                self.surface.draw_line(
                    cx - 5.2 * s,
                    cy + 4.0 * s,
                    cx - 6.4 * s,
                    cy + 7.8 * s,
                    stroke,
                    rain_blue,
                );
                self.surface.draw_line(
                    cx + 5.2 * s,
                    cy + 4.0 * s,
                    cx + 4.0 * s,
                    cy + 7.8 * s,
                    stroke,
                    rain_blue,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_expanded_ai(
        &mut self,
        provider: AiProvider,
        x0: f32,
        y0: f32,
        w: f32,
        h: f32,
        alpha: f32,
        ai: &AiQuotaManager,
    ) {
        let pad = 16.0;
        let slots = AiAccountStore::get_slots(provider);
        let active = AiAccountStore::get_active_slot(provider);
        let blur_on = AiAccountStore::is_blur_enabled();
        let state = ai.get_state(provider, &active.id);

        // Header row: Logo + Provider Name + Plan + Status + Dashboard button
        let mut hx = x0 + pad;
        if let Some(bmp) = self.ai_logos.get(&provider) {
            self.surface
                .draw_bitmap(bmp, rect_f(hx, y0 + 4.0, 18.0, 18.0), alpha);
            hx += 24.0;
        }
        self.surface.draw_text(
            provider.display_name(),
            &self.fmt_title,
            rect_f(hx, y0 + 2.0, 130.0, 22.0),
            (0.98, 0.98, 1.0, alpha),
        );

        let healthy_live = !state.windows.is_empty() && !state.stale && !state.needs_sign_in;
        let status_lbl: Option<&str> = if state.needs_sign_in {
            Some("Sign in")
        } else if !state.windows.is_empty() && state.stale {
            Some(if state.loading { "Syncing" } else { "Cached" })
        } else if healthy_live {
            None
        } else if state.loading {
            Some("Syncing")
        } else {
            Some("Offline")
        };
        let status_col = if healthy_live {
            (0.32, 0.85, 0.56, alpha)
        } else {
            (0.95, 0.72, 0.28, alpha)
        };
        if let Some(lbl) = status_lbl {
            self.surface
                .fill_ellipse(x0 + w - 122.0, y0 + 13.0, 3.0, 3.0, status_col);
            self.surface.draw_text(
                lbl,
                &self.fmt_sub,
                rect_f(x0 + w - 114.0, y0 + 4.0, 44.0, 18.0),
                (0.75, 0.78, 0.83, alpha),
            );
        } else {
            self.surface
                .fill_ellipse(x0 + w - 80.0, y0 + 13.0, 3.2, 3.2, status_col);
        }

        // Clean top-right circular vector icon buttons: Refresh + Dashboard
        let ref_btn = rect_f(x0 + w - 68.0, y0 + 1.0, 24.0, 24.0);
        let ref_hov = self
            .mouse_pos
            .map(|(mx, my)| point_in_rect(mx, my, ref_btn))
            .unwrap_or(false);
        let rcx = ref_btn.left + 12.0;
        let rcy = ref_btn.top + 12.0;
        self.surface.fill_ellipse(
            rcx,
            rcy,
            12.0,
            12.0,
            (1.0, 1.0, 1.0, if ref_hov { 0.16 } else { 0.08 } * alpha),
        );
        let r_col = (0.90, 0.92, 0.97, alpha);
        self.surface
            .draw_arc(rcx, rcy, 4.8, -50.0, 275.0, 1.4, r_col);
        let tip_x = rcx + 4.8 * (-50.0f32).to_radians().cos();
        let tip_y = rcy + 4.8 * (-50.0f32).to_radians().sin();
        self.surface.fill_triangle(
            (tip_x - 2.3, tip_y + 0.9),
            (tip_x + 1.9, tip_y + 1.7),
            (tip_x + 0.8, tip_y - 2.3),
            r_col,
        );
        self.hits.push(HitBox {
            rect: ref_btn,
            action: IslandAction::RefreshAi(provider),
        });

        let dash_btn = rect_f(x0 + w - 40.0, y0 + 1.0, 24.0, 24.0);
        let dash_hov = self
            .mouse_pos
            .map(|(mx, my)| point_in_rect(mx, my, dash_btn))
            .unwrap_or(false);
        let dcx = dash_btn.left + 12.0;
        let dcy = dash_btn.top + 12.0;
        self.surface.fill_ellipse(
            dcx,
            dcy,
            12.0,
            12.0,
            (1.0, 1.0, 1.0, if dash_hov { 0.16 } else { 0.08 } * alpha),
        );
        // Crisp external-link box + diagonal arrow-up-right
        self.surface
            .draw_line(dcx - 4.5, dcy - 2.5, dcx - 4.5, dcy + 4.5, 1.35, r_col);
        self.surface
            .draw_line(dcx - 4.5, dcy + 4.5, dcx + 2.5, dcy + 4.5, 1.35, r_col);
        self.surface
            .draw_line(dcx - 1.0, dcy + 1.0, dcx + 4.5, dcy - 4.5, 1.45, r_col);
        self.surface
            .draw_line(dcx + 0.6, dcy - 4.5, dcx + 4.5, dcy - 4.5, 1.4, r_col);
        self.surface
            .draw_line(dcx + 4.5, dcy - 4.5, dcx + 4.5, dcy - 0.6, 1.4, r_col);
        self.hits.push(HitBox {
            rect: dash_btn,
            action: IslandAction::OpenAiDashboard(provider),
        });

        // Account switcher bar: windowed chips always keeping active account + [x] + right-anchored [+] & [eye]
        let mut cx = x0 + pad;
        let cy = y0 + 32.0;
        let chip_h = 24.0;
        let strip_max_w = (w - pad * 2.0 - 58.0).max(60.0);
        let (win_start, win_end) = visible_account_window(&slots, &active.id, strip_max_w);

        if win_start > 0 {
            let prev_r = rect_f(cx, cy, 20.0, chip_h);
            let prev_hov = self
                .mouse_pos
                .map(|(mx, my)| point_in_rect(mx, my, prev_r))
                .unwrap_or(false);
            self.surface.fill_rounded_rect(
                prev_r,
                8.0,
                (1.0, 1.0, 1.0, if prev_hov { 0.16 } else { 0.07 } * alpha),
            );
            let pcx = prev_r.left + 10.0;
            let pcy = prev_r.top + 12.0;
            let cc = (0.86, 0.90, 0.96, alpha);
            self.surface.draw_line(pcx + 2.0, pcy - 3.6, pcx - 1.8, pcy, 1.4, cc);
            self.surface.draw_line(pcx - 1.8, pcy, pcx + 2.0, pcy + 3.6, 1.4, cc);
            self.hits.push(HitBox {
                rect: prev_r,
                action: IslandAction::SelectAiAccount(provider, slots[win_start - 1].id.clone()),
            });
            cx += 24.0;
        }

        for slot in &slots[win_start..win_end] {
            let is_act = slot.id.eq_ignore_ascii_case(&active.id);
            let chip_w = account_chip_base_width(slot);
            let r = rect_f(cx, cy, chip_w, chip_h);
            self.surface.fill_rounded_rect(
                r,
                8.0,
                if is_act {
                    (1.0, 1.0, 1.0, 0.20 * alpha)
                } else {
                    (1.0, 1.0, 1.0, 0.08 * alpha)
                },
            );
            self.surface.stroke_rounded_rect(r, 8.0, 1.0, (1.0, 1.0, 1.0, 0.14 * alpha));

            let txt_col = if is_act {
                (0.98, 0.98, 1.0, alpha)
            } else {
                (0.74, 0.77, 0.82, alpha)
            };
            if blur_on && slot.is_sensitive_label() {
                self.surface
                    .draw_blurred_text(&slot.label, &self.fmt_center, r, txt_col, 3.6);
            } else {
                self.surface.draw_text(&slot.label, &self.fmt_center, r, txt_col);
            }
            self.hits.push(HitBox {
                rect: r,
                action: IslandAction::SelectAiAccount(provider, slot.id.clone()),
            });
            cx += chip_w + 5.0;

            if !slot.is_default && is_act {
                let del_r = rect_f(cx, cy + 1.0, 22.0, 22.0);
                let del_hov = self
                    .mouse_pos
                    .map(|(mx, my)| point_in_rect(mx, my, del_r))
                    .unwrap_or(false);
                let xcx = del_r.left + 11.0;
                let xcy = del_r.top + 11.0;
                self.surface.fill_ellipse(
                    xcx,
                    xcy,
                    11.0,
                    11.0,
                    (1.0, 1.0, 1.0, if del_hov { 0.18 } else { 0.09 } * alpha),
                );
                let xc = (0.88, 0.90, 0.95, alpha);
                self.surface
                    .draw_line(xcx - 3.3, xcy - 3.3, xcx + 3.3, xcy + 3.3, 1.45, xc);
                self.surface
                    .draw_line(xcx + 3.3, xcy - 3.3, xcx - 3.3, xcy + 3.3, 1.45, xc);
                self.hits.push(HitBox {
                    rect: del_r,
                    action: IslandAction::RemoveAiAccount(provider, slot.id.clone()),
                });
                cx += 26.0;
            }
        }

        if win_end < slots.len() {
            let next_r = rect_f(cx, cy, 20.0, chip_h);
            let next_hov = self
                .mouse_pos
                .map(|(mx, my)| point_in_rect(mx, my, next_r))
                .unwrap_or(false);
            self.surface.fill_rounded_rect(
                next_r,
                8.0,
                (1.0, 1.0, 1.0, if next_hov { 0.16 } else { 0.07 } * alpha),
            );
            let ncx = next_r.left + 10.0;
            let ncy = next_r.top + 12.0;
            let cc = (0.86, 0.90, 0.96, alpha);
            self.surface.draw_line(ncx - 2.0, ncy - 3.6, ncx + 1.8, ncy, 1.4, cc);
            self.surface.draw_line(ncx + 1.8, ncy, ncx - 2.0, ncy + 3.6, 1.4, cc);
            self.hits.push(HitBox {
                rect: next_r,
                action: IslandAction::SelectAiAccount(provider, slots[win_end].id.clone()),
            });
        }

        // Right-anchored circular + Add icon button (24x24) — dimmed/disabled at MAX_SLOTS_PER_PROVIDER
        let at_limit = slots.len() >= MAX_SLOTS_PER_PROVIDER;
        let add_r = rect_f(x0 + w - pad - 53.0, cy, 24.0, 24.0);
        let add_hov = !at_limit
            && self
                .mouse_pos
                .map(|(mx, my)| point_in_rect(mx, my, add_r))
                .unwrap_or(false);
        let acx = add_r.left + 12.0;
        let acy = add_r.top + 12.0;
        if at_limit {
            self.surface
                .fill_ellipse(acx, acy, 12.0, 12.0, (1.0, 1.0, 1.0, 0.04 * alpha));
            self.surface
                .stroke_ellipse(acx, acy, 12.0, 12.0, 0.9, (1.0, 1.0, 1.0, 0.06 * alpha));
        } else {
            self.surface.fill_ellipse(
                acx,
                acy,
                12.0,
                12.0,
                (1.0, 1.0, 1.0, if add_hov { 0.18 } else { 0.09 } * alpha),
            );
        }
        let ac_col = (0.90, 0.92, 0.96, if at_limit { 0.28 } else { 1.0 } * alpha);
        self.surface
            .draw_line(acx - 4.2, acy, acx + 4.2, acy, 1.5, ac_col);
        self.surface
            .draw_line(acx, acy - 4.2, acx, acy + 4.2, 1.5, ac_col);
        if !at_limit {
            self.hits.push(HitBox {
                rect: add_r,
                action: IslandAction::AddAiAccount(provider),
            });
        }

        // Right-anchored circular vector Eye blur toggle button (24x24)
        let eye_r = rect_f(x0 + w - pad - 24.0, cy, 24.0, 24.0);
        let eye_hov = self
            .mouse_pos
            .map(|(mx, my)| point_in_rect(mx, my, eye_r))
            .unwrap_or(false);
        let ecx = eye_r.left + 12.0;
        let ecy = eye_r.top + 12.0;
        self.surface.fill_ellipse(
            ecx,
            ecy,
            12.0,
            12.0,
            if blur_on {
                (1.0, 1.0, 1.0, if eye_hov { 0.24 } else { 0.18 } * alpha)
            } else {
                (1.0, 1.0, 1.0, if eye_hov { 0.16 } else { 0.08 } * alpha)
            },
        );
        let ec_col = (0.95, 0.96, 0.99, alpha);
        self.surface.stroke_ellipse(ecx, ecy, 5.6, 3.5, 1.35, ec_col);
        self.surface.fill_ellipse(ecx, ecy, 1.7, 1.7, ec_col);
        if blur_on {
            self.surface
                .draw_line(ecx - 4.8, ecy + 4.4, ecx + 4.8, ecy - 4.4, 1.45, ec_col);
        }
        self.hits.push(HitBox {
            rect: eye_r,
            action: IslandAction::ToggleAiBlur,
        });

        // Body: Sign-in CTA OR Quota Bars
        let mut by = cy + 32.0;
        if state.needs_sign_in {
            let msg = state
                .error_message
                .as_deref()
                .unwrap_or("Sign in to track quota for this account.");
            self.surface.draw_text(
                msg,
                &self.fmt_sub,
                rect_f(x0 + pad, by, w - pad * 2.0, 22.0),
                (0.72, 0.75, 0.80, alpha),
            );
            let safe_lbl = if blur_on && active.is_sensitive_label() {
                "Account"
            } else {
                &active.label
            };
            let btn = rect_f(x0 + pad, by + 28.0, 132.0, 30.0);
            self.surface
                .fill_rounded_rect(btn, 9.0, (1.0, 1.0, 1.0, 0.18 * alpha));
            self.surface
                .stroke_rounded_rect(btn, 9.0, 1.0, (1.0, 1.0, 1.0, 0.22 * alpha));
            self.surface.draw_text(
                &format!("Sign in ({safe_lbl})"),
                &self.fmt_center,
                btn,
                (0.98, 0.99, 1.0, alpha),
            );
            self.hits.push(HitBox {
                rect: btn,
                action: IslandAction::SignInAiAccount(provider, active),
            });
        } else if state.windows.is_empty() {
            // Never render an empty black void when offline at boot or syncing!
            let msg = if state.loading {
                format!("Syncing {} quota...", provider.display_name())
            } else {
                state
                    .error_message
                    .clone()
                    .unwrap_or_else(|| "Waiting for network connection...".into())
            };
            self.surface.draw_text(
                &msg,
                &self.fmt_sub,
                rect_f(x0 + pad, by + 6.0, w - pad * 2.0, 20.0),
                (0.72, 0.76, 0.84, alpha),
            );
            if !state.loading {
                let retry_btn = rect_f(x0 + pad, by + 34.0, 96.0, 28.0);
                let r_hov = self
                    .mouse_pos
                    .map(|(mx, my)| point_in_rect(mx, my, retry_btn))
                    .unwrap_or(false);
                self.surface.fill_rounded_rect(
                    retry_btn,
                    9.0,
                    (1.0, 1.0, 1.0, if r_hov { 0.22 } else { 0.12 } * alpha),
                );
                self.surface.stroke_rounded_rect(
                    retry_btn,
                    9.0,
                    0.9,
                    (1.0, 1.0, 1.0, 0.16 * alpha),
                );
                self.surface.draw_text(
                    "Retry Now",
                    &self.fmt_center,
                    retry_btn,
                    (0.96, 0.97, 1.0, alpha),
                );
                self.hits.push(HitBox {
                    rect: retry_btn,
                    action: IslandAction::RefreshAi(provider),
                });
            }
        } else {
            let max_content_y = y0 + h - 62.0;
            let mut last_group: Option<&str> = None;
            for win in state.windows.iter().take(3) {
                let needs_group_hdr = win
                    .group
                    .as_deref()
                    .map(|g| last_group != Some(g))
                    .unwrap_or(false);
                let has_reset = !win.reset_text.is_empty();
                let needed_h = (if needs_group_hdr { 14.0 } else { 0.0 })
                    + if has_reset { 38.0 } else { 26.0 };
                if by + needed_h > max_content_y {
                    break;
                }
                if let Some(ref g) = win.group {
                    if needs_group_hdr {
                        last_group = Some(g.as_str());
                        self.surface.draw_text(
                            g,
                            &self.fmt_tiny,
                            rect_f(x0 + pad, by, w - pad * 2.0, 13.0),
                            (0.68, 0.72, 0.78, alpha),
                        );
                        by += 13.5;
                    }
                }
                self.surface.draw_text(
                    &win.label,
                    &self.fmt_title,
                    rect_f(x0 + pad, by, w - 90.0, 15.0),
                    (0.95, 0.96, 0.98, alpha),
                );
                self.surface.draw_text(
                    &format!("{}%", (win.used * 100.0).round() as i32),
                    &self.fmt_right,
                    rect_f(x0 + w - 72.0, by, 56.0, 15.0),
                    (0.96, 0.97, 0.99, alpha),
                );
                let bw = w - pad * 2.0;
                self.surface.fill_rounded_rect(
                    rect_f(x0 + pad, by + 18.0, bw, 4.5),
                    2.25,
                    (1.0, 1.0, 1.0, 0.14 * alpha),
                );
                let col = usage_color(win.used);
                self.surface.fill_rounded_rect(
                    rect_f(x0 + pad, by + 18.0, (bw * win.used).max(2.0), 4.5),
                    2.25,
                    (col.0, col.1, col.2, alpha),
                );
                if !win.reset_text.is_empty() {
                    self.surface.draw_text(
                        &win.reset_text,
                        &self.fmt_tiny,
                        rect_f(x0 + pad, by + 24.0, bw, 13.0),
                        (0.60, 0.64, 0.70, alpha),
                    );
                    by += 39.0;
                } else {
                    by += 29.0;
                }
            }
        }

        // Quiet footer timestamp (raised 6px so full 18-DIP box sits strictly inside content_bounds)
        let fy = y0 + h - 60.0;
        if !state.updated_label.is_empty() {
            let foot = if state.stale {
                format!("Cached {} • retrying", state.updated_label)
            } else {
                format!("Updated {}", state.updated_label)
            };
            self.surface.draw_text(
                &foot,
                &self.fmt_tiny,
                rect_f(x0 + pad, fy, w - pad * 2.0, 18.0),
                (0.58, 0.62, 0.68, alpha),
            );
        }
    }

    /// Sleek centered 8-Icon Dock capsule (zero arrows, zero text — mouse wheel + direct icon clicks).
    fn draw_page_nav(
        &mut self,
        x0: f32,
        y: f32,
        w: f32,
        alpha: f32,
        weather: &WeatherSnapshot,
    ) {
        let item_w = 34.0f32;
        let item_h = 22.0f32;
        let gap = 4.0f32;
        let pad_x = 4.0f32;
        let cap_h = 28.0f32;
        let cap_w = page_nav_capsule_width(IslandPage::ALL.len());
        let cap_x = x0 + (w - cap_w) * 0.5;
        let cap_r = rect_f(cap_x, y - 2.0, cap_w, cap_h);

        self.surface
            .fill_rounded_rect(cap_r, 14.0, (1.0, 1.0, 1.0, 0.055 * alpha));
        self.surface
            .stroke_rounded_rect(cap_r, 14.0, 0.85, (1.0, 1.0, 1.0, 0.10 * alpha));

        let mut px = cap_x + pad_x;
        let py = cap_r.top + (cap_h - item_h) * 0.5;
        for (i, page) in IslandPage::ALL.iter().enumerate() {
            let active = i == self.page_index;
            let pr = rect_f(px, py, item_w, item_h);
            let hov = self
                .mouse_pos
                .map(|(mx, my)| point_in_rect(mx, my, pr))
                .unwrap_or(false);

            if active {
                self.surface
                    .fill_rounded_rect(pr, 11.0, (1.0, 1.0, 1.0, 0.18 * alpha));
            } else if hov {
                self.surface
                    .fill_rounded_rect(pr, 11.0, (1.0, 1.0, 1.0, 0.08 * alpha));
            }

            let icon_a = if active {
                alpha
            } else if hov {
                0.88 * alpha
            } else {
                0.50 * alpha
            };
            let ic = (0.96, 0.97, 1.0, icon_a);
            let icx = pr.left + item_w * 0.5;
            let icy = pr.top + item_h * 0.5;

            match *page {
                IslandPage::Media => {
                    // Crisp beamed eighth-note vector icon
                    self.surface
                        .draw_line(icx - 2.2, icy + 3.6, icx - 2.2, icy - 4.0, 1.35, ic);
                    self.surface
                        .draw_line(icx + 4.0, icy + 2.4, icx + 4.0, icy - 5.2, 1.35, ic);
                    self.surface
                        .draw_line(icx - 2.5, icy - 4.0, icx + 4.3, icy - 5.2, 1.8, ic);
                    self.surface.fill_ellipse(icx - 3.8, icy + 3.8, 2.2, 1.7, ic);
                    self.surface.fill_ellipse(icx + 2.4, icy + 2.6, 2.2, 1.7, ic);
                }
                IslandPage::Weather => {
                    let kind = if weather.has_data {
                        weather.kind
                    } else {
                        WeatherKind::PartlyCloudyDay
                    };
                    self.draw_weather_icon(icx, icy, 0.52, kind, icon_a);
                }
                IslandPage::Timer => {
                    let tc = if self.timer.running {
                        (0.98, 0.72, 0.24, icon_a)
                    } else {
                        ic
                    };
                    self.surface.stroke_ellipse(icx, icy + 0.4, 5.2, 5.2, 1.35, tc);
                    self.surface
                        .draw_line(icx, icy + 0.4, icx, icy - 2.6, 1.25, tc);
                    self.surface
                        .draw_line(icx, icy + 0.4, icx + 2.4, icy + 1.4, 1.25, tc);
                    self.surface
                        .draw_line(icx - 1.8, icy - 6.0, icx + 1.8, icy - 6.0, 1.35, tc);
                }
                IslandPage::QuickSettings => {
                    self.surface
                        .draw_line(icx - 5.5, icy - 2.6, icx + 5.5, icy - 2.6, 1.25, ic);
                    self.surface
                        .fill_ellipse(icx + 2.0, icy - 2.6, 1.8, 1.8, ic);
                    self.surface
                        .draw_line(icx - 5.5, icy + 2.6, icx + 5.5, icy + 2.6, 1.25, ic);
                    self.surface
                        .fill_ellipse(icx - 2.2, icy + 2.6, 1.8, 1.8, ic);
                }
                IslandPage::Antigravity | IslandPage::Codex | IslandPage::Claude => {
                    if let Some(prov) = page.ai_provider() {
                        if let Some(bmp) = self.ai_logos.get(&prov) {
                            self.surface.draw_bitmap(
                                bmp,
                                rect_f(icx - 7.0, icy - 7.0, 14.0, 14.0),
                                icon_a,
                            );
                        }
                    }
                }
                IslandPage::Shelf => {
                    self.draw_shelf_tray_icon(icx, icy, 0.96, ic);
                }
            }

            self.hits.push(HitBox {
                rect: pr,
                action: IslandAction::SelectPage(i),
            });
            px += item_w + gap;
        }
    }

    pub fn trigger_ai_signin(
        provider: AiProvider,
        slot: AccountSlot,
        auth_tx: std::sync::mpsc::Sender<AuthToastEvent>,
    ) {
        start_sign_in(provider, slot, auth_tx);
    }

    pub fn open_ai_dashboard(provider: AiProvider) {
        launch_target(provider.dashboard_url());
    }
}

fn temp_range_bar_fraction(low: i32, high: i32, week_min: i32, week_max: i32) -> (f32, f32) {
    let span = (week_max - week_min) as f32;
    if span <= 0.0 {
        return (0.0, 1.0);
    }
    let lo = ((low.min(high) - week_min) as f32 / span).clamp(0.0, 1.0);
    let hi = ((high.max(low) - week_min) as f32 / span).clamp(lo, 1.0);
    (lo, hi)
}

fn account_chip_base_width(slot: &AccountSlot) -> f32 {
    (slot.label.len() as f32 * 6.8 + 18.0).clamp(44.0, 96.0)
}

fn account_window_width(slots: &[AccountSlot], start: usize, end: usize, active_idx: usize) -> f32 {
    let mut total = 0.0f32;
    if start > 0 {
        total += 24.0; // left chevron + gap
    }
    for (idx, slot) in slots.iter().enumerate().take(end).skip(start) {
        total += account_chip_base_width(slot) + 5.0;
        if idx == active_idx && !slot.is_default {
            total += 26.0; // circular remove button + gap
        }
    }
    if end < slots.len() {
        total += 24.0; // right chevron + gap
    }
    total
}

/// Computes a contiguous visible window `(start, end)` of `slots` fitting inside `max_w`
/// that ALWAYS includes the active account slot (and its remove button when non-default).
fn visible_account_window(slots: &[AccountSlot], active_id: &str, max_w: f32) -> (usize, usize) {
    if slots.is_empty() {
        return (0, 0);
    }
    let active_idx = slots
        .iter()
        .position(|s| s.id.eq_ignore_ascii_case(active_id))
        .unwrap_or(0);
    let mut start = active_idx;
    let mut end = active_idx + 1;

    loop {
        let mut grew = false;
        if end < slots.len() && account_window_width(slots, start, end + 1, active_idx) <= max_w {
            end += 1;
            grew = true;
        }
        if start > 0 && account_window_width(slots, start - 1, end, active_idx) <= max_w {
            start -= 1;
            grew = true;
        }
        if !grew {
            break;
        }
    }
    (start, end)
}

fn resolve_island_click(
    x: f32,
    y: f32,
    expanded: bool,
    has_toast: bool,
    hits_dirty: bool,
    pill_rect: D2D_RECT_F,
    hits: &[HitBox],
) -> Option<IslandAction> {
    if hits_dirty {
        return None;
    }
    if expanded && !has_toast {
        for h in hits.iter().rev() {
            if point_in_rect(x, y, h.rect) {
                return Some(h.action.clone());
            }
        }
    }
    if point_in_rect(x, y, pill_rect) {
        if has_toast {
            return Some(IslandAction::DismissToast);
        }
        return Some(IslandAction::ToggleExpand);
    }
    None
}

fn crossfade_alphas(expand_alpha: f32) -> (f32, f32) {
    let compact = ((0.38 - expand_alpha) / 0.38).clamp(0.0, 1.0);
    let expanded = ((expand_alpha - 0.38) / 0.62).clamp(0.0, 1.0);
    (compact, expanded)
}

fn clip_hit_rect(rect: D2D_RECT_F, bounds: D2D_RECT_F) -> Option<D2D_RECT_F> {
    let left = rect.left.max(bounds.left);
    let top = rect.top.max(bounds.top);
    let right = rect.right.min(bounds.right);
    let bottom = rect.bottom.min(bounds.bottom);
    if right > left && bottom > top {
        Some(D2D_RECT_F {
            left,
            top,
            right,
            bottom,
        })
    } else {
        None
    }
}

fn usage_color(used: f32) -> (f32, f32, f32, f32) {
    if used >= 0.90 {
        (0.95, 0.36, 0.36, 1.0)
    } else if used >= 0.75 {
        (0.95, 0.72, 0.26, 1.0)
    } else {
        (0.92, 0.94, 0.98, 0.92)
    }
}

fn toast_target_size(toast: &IslandToast) -> (f32, f32) {
    if toast.is_notification {
        (TOAST_NOTIF_W, TOAST_NOTIF_H)
    } else {
        (TOAST_W, TOAST_H)
    }
}

fn notif_line1_widths(total_w: f32, app_name: Option<&str>) -> (f32, f32) {
    let total_w = total_w.max(0.0);
    let Some(app) = app_name.map(str::trim).filter(|s| !s.is_empty()) else {
        return (total_w, 0.0);
    };
    const TAG_GAP: f32 = 8.0;
    let max_app_w = (total_w * 0.38).min((total_w - TAG_GAP).max(0.0));
    if max_app_w <= 12.0 {
        return (total_w, 0.0);
    }
    let app_w = (app.chars().count() as f32 * 6.4 + 6.0)
        .clamp(28.0, 108.0)
        .min(max_app_w);
    let title_w = (total_w - app_w - TAG_GAP).max(0.0);
    (title_w, app_w)
}

fn sync_notification_hover_pause(
    toast: &mut IslandToast,
    hovered: bool,
    now: Instant,
    hover_anchor: &mut Option<Instant>,
) {
    if !toast.is_notification {
        *hover_anchor = None;
        return;
    }
    if hovered {
        if let Some(prev) = *hover_anchor {
            toast.expires_at += now.saturating_duration_since(prev);
        }
        *hover_anchor = Some(now);
    } else if let Some(prev) = hover_anchor.take() {
        toast.expires_at += now.saturating_duration_since(prev);
    }
}

fn apply_drag_enter(
    expanded: &mut bool,
    page_index: &mut usize,
    auto_expanded_for_drag: &mut bool,
) -> bool {
    if !*expanded {
        *auto_expanded_for_drag = true;
    }
    let changed = !*expanded || *page_index != IslandPage::SHELF_INDEX;
    *expanded = true;
    *page_index = IslandPage::SHELF_INDEX;
    changed
}

fn apply_drag_leave(expanded: &mut bool, auto_expanded_for_drag: &mut bool) -> bool {
    if !*auto_expanded_for_drag {
        return false;
    }
    *auto_expanded_for_drag = false;
    let changed = *expanded;
    *expanded = false;
    changed
}

fn page_nav_capsule_width(count: usize) -> f32 {
    if count == 0 {
        return 8.0;
    }
    let c = count as f32;
    4.0 * 2.0 + c * 34.0 + (c - 1.0) * 4.0
}

fn shelf_visible_range(total: usize, scroll: usize, visible_rows: usize) -> (usize, usize, usize) {
    let max_scroll = total.saturating_sub(visible_rows);
    let clamped = scroll.min(max_scroll);
    let end = (clamped + visible_rows).min(total);
    (clamped, clamped, end)
}

fn quick_settings_header_rects(
    x0: f32,
    y0: f32,
    w: f32,
) -> (D2D_RECT_F, D2D_RECT_F, D2D_RECT_F) {
    let seg = rect_f(x0 + w - 128.0, y0 + 11.0, 112.0, 24.0);
    let gear_r = rect_f(seg.left - 30.0, y0 + 11.0, 24.0, 24.0);
    let update_r = rect_f(gear_r.left - 30.0, y0 + 11.0, 24.0, 24.0);
    (update_r, gear_r, seg)
}

fn quick_settings_header_buttons_fit(x0: f32, y0: f32, w: f32) -> (bool, bool) {
    let (update_r, gear_r, _) = quick_settings_header_rects(x0, y0, w);
    let title_end = x0 + 43.0 + 165.0;
    (update_r.left >= title_end, gear_r.left >= title_end)
}

fn shelf_row_rects(
    x0: f32,
    y0: f32,
    w: f32,
    row_idx: usize,
) -> (D2D_RECT_F, D2D_RECT_F, D2D_RECT_F) {
    let pad = 16.0;
    let row_x = x0 + pad;
    let row_w = (w - pad * 2.0).max(80.0);
    let row_y = y0 + 50.0 + (row_idx as f32) * (SHELF_ROW_H + SHELF_ROW_GAP);
    let row_r = rect_f(row_x, row_y, row_w, SHELF_ROW_H);
    let remove_r = rect_f(row_r.right - 32.0, row_r.top + 8.0, 24.0, 24.0);
    let activate_r = rect_f(
        row_r.left,
        row_r.top,
        (remove_r.left - 4.0 - row_r.left).max(0.0),
        SHELF_ROW_H,
    );
    (row_r, activate_r, remove_r)
}

fn format_mmss(secs: f64) -> String {
    let total = secs.max(0.0).floor() as u64;
    format!("{}:{:02}", total / 60, total % 60)
}

fn measure_text_width_with_trailing(
    gfx: &GfxContext,
    text: &str,
    fmt: &IDWriteTextFormat,
) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let wide: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        let Ok(layout) = gfx.dwrite.CreateTextLayout(&wide, fmt, 10_000.0, 30.0) else {
            return (text.chars().count() as f32) * 6.8;
        };
        let mut metrics = windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_METRICS::default();
        if layout.GetMetrics(&mut metrics).is_ok() {
            metrics.widthIncludingTrailingWhitespace.max(metrics.width)
        } else {
            (text.chars().count() as f32) * 6.8
        }
    }
}

fn weather_header_button_rects(
    x0: f32,
    y0: f32,
    w: f32,
    is_custom: bool,
) -> (Option<D2D_RECT_F>, D2D_RECT_F, D2D_RECT_F) {
    let ref_r = rect_f(x0 + w - 18.0 - 24.0, y0 + 16.0, 24.0, 24.0);
    let search_r = rect_f(ref_r.left - 6.0 - 24.0, y0 + 16.0, 24.0, 24.0);
    let auto_r = if is_custom {
        Some(rect_f(search_r.left - 6.0 - 24.0, y0 + 16.0, 24.0, 24.0))
    } else {
        None
    };
    (auto_r, search_r, ref_r)
}

fn weather_header_hero_geometry(
    x0: f32,
    y0: f32,
    w: f32,
    is_custom: bool,
) -> (f32, f32, f32, f32, f32, D2D_RECT_F) {
    let pad = 18.0;
    let (auto_opt, search_r, _) = weather_header_button_rects(x0, y0, w, is_custom);
    let buttons_left = auto_opt.map(|r| r.left).unwrap_or(search_r.left);
    let temp_w = if is_custom { 66.0 } else { 72.0 };
    let temp_r = rect_f(buttons_left - 8.0 - temp_w, y0 + 18.0, temp_w, 48.0);
    let hero_icon_scale = if is_custom { 1.30 } else { 1.48 };
    let hero_icon_cx = temp_r.left - if is_custom { 16.0 } else { 18.0 };
    let left_limit = hero_icon_cx - if is_custom { 22.0 } else { 24.0 };
    let city_x = if is_custom { x0 + pad + 15.0 } else { x0 + pad };
    let city_w = (left_limit - city_x).max(60.0);
    let sub_w = (left_limit - (x0 + pad)).max(80.0);
    (city_x, city_w, sub_w, hero_icon_cx, hero_icon_scale, temp_r)
}

fn weather_search_layout_rects(x0: f32, y0: f32, w: f32) -> (D2D_RECT_F, D2D_RECT_F, f32) {
    let pad = 18.0;
    let strip_w = (w - pad * 2.0).max(80.0);
    let input_r = rect_f(x0 + pad, y0 + 76.0, strip_w, 34.0);
    let clear_r = rect_f(input_r.right - 29.0, input_r.top + 6.0, 22.0, 22.0);
    let list_y = input_r.bottom + 8.0;
    (input_r, clear_r, list_y)
}

fn weather_search_row_rect(x0: f32, y0: f32, w: f32, idx: usize) -> D2D_RECT_F {
    let pad = 18.0;
    let strip_w = (w - pad * 2.0).max(80.0);
    let (_, _, list_y) = weather_search_layout_rects(x0, y0, w);
    let ry = list_y + idx as f32 * (WEATHER_SEARCH_ROW_H + WEATHER_SEARCH_ROW_GAP);
    rect_f(x0 + pad, ry, strip_w, WEATHER_SEARCH_ROW_H)
}

fn weather_search_can_select(loading: bool, results: &[WeatherLocation]) -> bool {
    !loading && !results.is_empty()
}

#[allow(clippy::too_many_arguments)]
fn weather_search_sync(
    open: &mut bool,
    local_query: &str,
    results: &mut Vec<WeatherLocation>,
    loading: &mut bool,
    error: &mut Option<String>,
    selected: &mut usize,
    version: &mut u64,
    state: &WeatherSearchState,
) -> bool {
    if !*open {
        return false;
    }
    if state.version == *version {
        return false;
    }
    if state.query != local_query.trim() {
        return false;
    }
    *version = state.version;
    *results = if state.loading {
        Vec::new()
    } else {
        state.results.iter().take(5).cloned().collect()
    };
    *loading = state.loading;
    *error = state.error.clone();
    if results.is_empty() {
        *selected = 0;
    } else {
        *selected = (*selected).min(results.len() - 1);
    }
    true
}

fn weather_search_close(
    open: &mut bool,
    query: &mut String,
    results: &mut Vec<WeatherLocation>,
    loading: &mut bool,
    error: &mut Option<String>,
    selected: &mut usize,
    version: &mut u64,
) -> bool {
    let was_dirty = *open
        || !query.is_empty()
        || !results.is_empty()
        || *loading
        || error.is_some();
    if !was_dirty {
        return false;
    }
    *open = false;
    query.clear();
    results.clear();
    *loading = false;
    *error = None;
    *selected = 0;
    *version = u64::MAX;
    true
}

fn weather_search_on_char(
    open: bool,
    query: &mut String,
    results: &mut Vec<WeatherLocation>,
    loading: &mut bool,
    error: &mut Option<String>,
    selected: &mut usize,
    ch: char,
) -> Option<IslandAction> {
    if !open || ch.is_control() {
        return None;
    }
    if query.chars().count() >= WEATHER_SEARCH_MAX_QUERY_CHARS {
        return None;
    }
    query.push(ch);
    results.clear();
    *selected = 0;
    *error = None;
    *loading = query.trim().chars().count() >= 2;
    Some(IslandAction::SearchWeatherLocations(query.clone()))
}

#[allow(clippy::too_many_arguments)]
fn weather_search_on_key_down(
    open: &mut bool,
    query: &mut String,
    results: &mut Vec<WeatherLocation>,
    loading: &mut bool,
    error: &mut Option<String>,
    selected: &mut usize,
    version: &mut u64,
    vk: u32,
) -> Option<IslandAction> {
    if !*open {
        return None;
    }
    match vk {
        VK_ESCAPE => {
            weather_search_close(open, query, results, loading, error, selected, version);
            Some(IslandAction::WeatherSearchFocusChanged(false))
        }
        VK_BACK => {
            if query.pop().is_some() {
                results.clear();
                *selected = 0;
                *error = None;
                *loading = query.trim().chars().count() >= 2;
                Some(IslandAction::SearchWeatherLocations(query.clone()))
            } else {
                None
            }
        }
        VK_UP => {
            if !results.is_empty() {
                *selected = selected.saturating_sub(1);
            }
            None
        }
        VK_DOWN => {
            if !results.is_empty() {
                *selected = (*selected + 1).min(results.len() - 1);
            }
            None
        }
        VK_RETURN => {
            if !weather_search_can_select(*loading, results) {
                return None;
            }
            let loc = results.get(*selected).cloned()?;
            weather_search_close(open, query, results, loading, error, selected, version);
            Some(IslandAction::SelectWeatherLocation(loc))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_order_and_indices_match_spec() {
        assert_eq!(IslandPage::ALL.len(), 8);
        assert_eq!(page_index_of(IslandPage::Media), 0);
        assert_eq!(page_index_of(IslandPage::Weather), 1);
        assert_eq!(page_index_of(IslandPage::Timer), 2);
        assert_eq!(page_index_of(IslandPage::QuickSettings), 3);
        assert_eq!(page_index_of(IslandPage::Antigravity), 4);
        assert_eq!(page_index_of(IslandPage::Codex), 5);
        assert_eq!(page_index_of(IslandPage::Claude), 6);
        assert_eq!(page_index_of(IslandPage::Shelf), 7);
    }

    #[test]
    fn format_mmss_formats_cleanly() {
        assert_eq!(format_mmss(0.0), "0:00");
        assert_eq!(format_mmss(59.9), "0:59");
        assert_eq!(format_mmss(1500.0), "25:00");
    }

    #[test]
    fn focus_timer_tracks_wall_clock_across_pause_resume_reset_and_long_gaps() {
        let t0 = Instant::now();
        let mut timer = FocusTimerState::new(1); // 60s
        assert_eq!(timer.total_secs, 60);
        assert!(!timer.running);

        // Start at t0
        timer.toggle_at(t0);
        assert!(timer.running);

        // Simulated 10-second stall/frame gap drops remaining by full 10s (not clamped to 50ms)
        let (completed, changed) = timer.advance(t0 + Duration::from_secs(10));
        assert!(!completed);
        assert!(changed);
        assert!((timer.remaining - 50.0).abs() < 0.05);

        // Pause at t0 + 15s freezes remaining at 45s
        timer.toggle_at(t0 + Duration::from_secs(15));
        assert!(!timer.running);
        assert!((timer.remaining - 45.0).abs() < 0.05);

        // Advancing while paused does nothing even across 30s
        let (completed, changed) = timer.advance(t0 + Duration::from_secs(45));
        assert!(!completed);
        assert!(!changed);
        assert!((timer.remaining - 45.0).abs() < 0.05);

        // Resume at t0 + 45s and jump 50s past end -> completes once cleanly
        timer.toggle_at(t0 + Duration::from_secs(45));
        assert!(timer.running);
        let (completed, changed) = timer.advance(t0 + Duration::from_secs(95));
        assert!(completed);
        assert!(changed);
        assert!(!timer.running);
        assert_eq!(timer.remaining, 0.0);

        // Further ticks after completion do not re-fire
        let (completed2, _) = timer.advance(t0 + Duration::from_secs(100));
        assert!(!completed2);

        // Reset restores full duration
        timer.reset();
        assert!(!timer.running);
        assert_eq!(timer.remaining, 60.0);
    }

    #[test]
    fn focus_timer_toggle_after_deadline_emits_completion_instead_of_swallowing() {
        let t0 = Instant::now();
        let mut timer = FocusTimerState::new(1); // 60s
        assert!(!timer.toggle_at(t0));
        assert!(timer.running);

        // User clicks pause right after the deadline has passed (before next tick)
        let completed = timer.toggle_at(t0 + Duration::from_secs(62));
        assert!(completed, "toggle after deadline must emit completion");
        assert!(!timer.running);
        assert_eq!(timer.remaining, 0.0);

        // Clicking again now starts a fresh full countdown cleanly
        assert!(!timer.toggle_at(t0 + Duration::from_secs(63)));
        assert!(timer.running);
        assert_eq!(timer.remaining, 60.0);
    }

    #[test]
    fn crossfade_alphas_are_mutually_exclusive_and_bounded() {
        let (c0, e0) = crossfade_alphas(0.0);
        assert!((c0 - 1.0).abs() < 1e-6);
        assert_eq!(e0, 0.0);

        let (c1, e1) = crossfade_alphas(1.0);
        assert_eq!(c1, 0.0);
        assert!((e1 - 1.0).abs() < 1e-6);

        // Sweep across 0.0..=1.0 including the split point 0.38: never both > 0.0
        for step in 0..=100 {
            let t = step as f32 / 100.0;
            let (c, e) = crossfade_alphas(t);
            assert!((0.0..=1.0).contains(&c));
            assert!((0.0..=1.0).contains(&e));
            assert!(
                !(c > 0.0 && e > 0.0),
                "compact ({c}) and expanded ({e}) must never overlap at t={t}"
            );
        }
    }

    #[test]
    fn clip_hit_rect_rejects_outside_and_clamps_partial() {
        let pill = rect_f(76.0, 10.0, 308.0, 46.0); // 76..384, 10..56

        // Completely below the collapsed pill -> rejected
        let below = rect_f(100.0, 180.0, 120.0, 24.0);
        assert!(clip_hit_rect(below, pill).is_none());

        // Partially overlapping bottom edge -> clamped cleanly inside pill
        let partial = rect_f(60.0, 40.0, 100.0, 40.0); // 60..160, 40..80
        let clamped = clip_hit_rect(partial, pill).expect("partial rect should clamp");
        assert_eq!(clamped.left, 76.0);
        assert_eq!(clamped.top, 40.0);
        assert_eq!(clamped.right, 160.0);
        assert_eq!(clamped.bottom, 56.0);
    }

    #[test]
    fn visible_account_window_always_includes_active_across_12_accounts() {
        let slots: Vec<AccountSlot> = (0..12)
            .map(|i| AccountSlot {
                id: format!("acc_{i}"),
                label: format!("user{i}@example.com"),
                cred_dir: None,
                is_default: i == 0,
            })
            .collect();

        let max_w = 330.0;
        for active_idx in 0..12 {
            let active_id = format!("acc_{active_idx}");
            let (start, end) = visible_account_window(&slots, &active_id, max_w);
            assert!(
                start <= active_idx && active_idx < end,
                "active index {active_idx} must be inside window ({start}..{end})"
            );
            assert!(
                account_window_width(&slots, start, end, active_idx) <= max_w,
                "window ({start}..{end}) for active {active_idx} must fit inside {max_w}"
            );
        }
    }

    #[test]
    fn three_worst_case_account_slots_fit_without_chevrons() {
        let slots: Vec<AccountSlot> = (0..3)
            .map(|i| AccountSlot {
                id: format!("acc_{i}"),
                label: format!("very_long_account_name_{i}@example.com"),
                cred_dir: None,
                is_default: i == 0,
            })
            .collect();

        let strip_max_w = 374.0;
        for active_idx in 0..3 {
            let active_id = format!("acc_{active_idx}");
            let (win_start, win_end) = visible_account_window(&slots, &active_id, strip_max_w);
            assert_eq!(
                (win_start, win_end),
                (0, 3),
                "3 worst-case slots must fit inside strip_max_w={strip_max_w} without chevrons"
            );
            assert!(account_window_width(&slots, win_start, win_end, active_idx) <= strip_max_w);
        }
    }

    #[test]
    fn hits_dirty_consumes_queued_clicks_until_cleared() {
        let pill = rect_f(20.0, 10.0, 420.0, 226.0);
        let hits = vec![HitBox {
            rect: rect_f(100.0, 100.0, 50.0, 50.0),
            action: IslandAction::TimerToggle,
        }];

        // Immediately after page change (hits_dirty = true), queued click is consumed cleanly
        // rather than falling through to ToggleExpand or stale hits
        assert!(resolve_island_click(120.0, 120.0, true, false, true, pill, &hits).is_none());
        assert!(resolve_island_click(30.0, 20.0, true, false, true, pill, &hits).is_none());

        // Once render clears hits_dirty = false, control hits and pill toggle dispatch normally
        assert!(matches!(
            resolve_island_click(120.0, 120.0, true, false, false, pill, &hits),
            Some(IslandAction::TimerToggle)
        ));
        assert!(matches!(
            resolve_island_click(30.0, 20.0, true, false, false, pill, &hits),
            Some(IslandAction::ToggleExpand)
        ));
    }

    #[test]
    fn temp_range_bar_fraction_handles_normal_equal_and_clamped_ranges() {
        // Normal range: 25..31 inside 20..35 (span 15)
        let (lo, hi) = temp_range_bar_fraction(25, 31, 20, 35);
        assert!((lo - 5.0 / 15.0).abs() < 1e-5);
        assert!((hi - 11.0 / 15.0).abs() < 1e-5);

        // Equal week_min and week_max -> full bar (0.0, 1.0) without divide-by-zero
        assert_eq!(temp_range_bar_fraction(28, 28, 28, 28), (0.0, 1.0));

        // Out-of-bounds clamped cleanly to 0.0..=1.0
        assert_eq!(temp_range_bar_fraction(10, 50, 20, 30), (0.0, 1.0));

        // Inverted low/high still yields ordered lo <= hi
        let (lo2, hi2) = temp_range_bar_fraction(30, 24, 20, 40);
        assert!((lo2 - 0.2).abs() < 1e-5);
        assert!((hi2 - 0.5).abs() < 1e-5);
    }

    #[test]
    fn notification_toast_target_size_and_layout_never_overlap() {
        let now = Instant::now();
        let notif_toast = IslandToast {
            title: "Chinay".into(),
            subtitle: "Hey, are you ready for the review?".into(),
            progress: None,
            muted_speaker: false,
            is_volume: false,
            is_power: false,
            is_charging: false,
            is_notification: true,
            app_name: Some("Discord".into()),
            accent: (0.90, 0.91, 0.94),
            expires_at: now + Duration::from_millis(4500),
        };
        assert_eq!(toast_target_size(&notif_toast), (372.0, 58.0));

        let vol_toast = IslandToast {
            is_notification: false,
            is_volume: true,
            app_name: None,
            ..notif_toast.clone()
        };
        assert_eq!(toast_target_size(&vol_toast), (348.0, 52.0));

        // Text stack width at 372px pill with 57px left + 18px right = 297px
        let text_w = TOAST_NOTIF_W - 75.0;
        assert_eq!(notif_line1_widths(text_w, None), (text_w, 0.0));
        assert_eq!(notif_line1_widths(text_w, Some("   ")), (text_w, 0.0));

        for app in ["X", "Discord", "Snipping Tool", "Windows Security", "A Very Long Application Name That Exceeds Bounds"] {
            let (title_w, app_w) = notif_line1_widths(text_w, Some(app));
            assert!(title_w > 0.0, "title width must stay positive for {app}");
            assert!(app_w > 0.0, "app width must stay positive for {app}");
            assert!(
                title_w + 8.0 + app_w <= text_w + 1e-3,
                "title ({title_w}) and app tag ({app_w}) must keep >= 8px gap inside {text_w}"
            );
        }
    }

    #[test]
    fn notification_toast_hover_extends_deadline_and_click_dismisses() {
        let t0 = Instant::now();
        let initial_rem = Duration::from_millis(3800);
        let mut toast = IslandToast {
            title: "Build Complete".into(),
            subtitle: "Release binary succeeded".into(),
            progress: None,
            muted_speaker: false,
            is_volume: false,
            is_power: false,
            is_charging: false,
            is_notification: true,
            app_name: Some("Cargo".into()),
            accent: (0.90, 0.91, 0.94),
            expires_at: t0 + initial_rem,
        };
        let mut anchor = None;

        // Hover starts with 3.8s remaining; across multiple ticks (even past original 4.5s), remaining stays 3.8s
        sync_notification_hover_pause(&mut toast, true, t0, &mut anchor);
        assert_eq!(toast.expires_at.saturating_duration_since(t0), initial_rem);

        let t1 = t0 + Duration::from_millis(900);
        sync_notification_hover_pause(&mut toast, true, t1, &mut anchor);
        assert_eq!(toast.expires_at.saturating_duration_since(t1), initial_rem);

        let t2 = t0 + Duration::from_millis(6000);
        sync_notification_hover_pause(&mut toast, true, t2, &mut anchor);
        assert_eq!(toast.expires_at.saturating_duration_since(t2), initial_rem);
        assert!(t2 < toast.expires_at);

        // Mouse leaves at t3: full 3.8s still remain from t3, then countdown resumes normally
        let t3 = t0 + Duration::from_millis(6400);
        sync_notification_hover_pause(&mut toast, false, t3, &mut anchor);
        assert!(anchor.is_none());
        assert_eq!(toast.expires_at.saturating_duration_since(t3), initial_rem);

        let t4 = t3 + Duration::from_millis(1000);
        sync_notification_hover_pause(&mut toast, false, t4, &mut anchor);
        assert_eq!(
            toast.expires_at.saturating_duration_since(t4),
            Duration::from_millis(2800)
        );
        assert!(t3 + initial_rem >= toast.expires_at);

        // Non-notification toasts are never paused on hover
        let mut vol_toast = IslandToast {
            is_notification: false,
            is_volume: true,
            expires_at: t0 + Duration::from_millis(1800),
            ..toast.clone()
        };
        let mut vol_anchor = Some(t0);
        sync_notification_hover_pause(
            &mut vol_toast,
            true,
            t0 + Duration::from_millis(1000),
            &mut vol_anchor,
        );
        assert!(vol_anchor.is_none());
        assert_eq!(vol_toast.expires_at, t0 + Duration::from_millis(1800));

        // Clicking inside notification pill dispatches DismissToast
        let pill = rect_f(44.0, 10.0, TOAST_NOTIF_W, TOAST_NOTIF_H);
        assert!(matches!(
            resolve_island_click(120.0, 35.0, false, true, false, pill, &[]),
            Some(IslandAction::DismissToast)
        ));
    }

    #[test]
    fn shelf_drag_expand_collapse_and_clear_preserve_manual_open() {
        // Case 1: collapsed -> drag enter auto-expands to Shelf; drag leave collapses back
        let mut expanded = false;
        let mut page_index = 0;
        let mut auto_drag = false;

        assert!(apply_drag_enter(&mut expanded, &mut page_index, &mut auto_drag));
        assert!(expanded);
        assert_eq!(page_index, page_index_of(IslandPage::Shelf));
        assert!(auto_drag);

        assert!(apply_drag_leave(&mut expanded, &mut auto_drag));
        assert!(!expanded);
        assert!(!auto_drag);

        // Case 2: collapsed -> drag enter -> clear_drag_hover (drop succeeded) -> drag leave keeps open
        assert!(apply_drag_enter(&mut expanded, &mut page_index, &mut auto_drag));
        auto_drag = false; // clear_drag_hover()
        assert!(!apply_drag_leave(&mut expanded, &mut auto_drag));
        assert!(expanded);

        // Case 3: already manually expanded on Weather -> drag enter switches to Shelf without auto flag;
        // drag leave leaves it expanded.
        expanded = true;
        page_index = page_index_of(IslandPage::Weather);
        auto_drag = false;
        assert!(apply_drag_enter(&mut expanded, &mut page_index, &mut auto_drag));
        assert!(expanded);
        assert_eq!(page_index, page_index_of(IslandPage::Shelf));
        assert!(!auto_drag);
        assert!(!apply_drag_leave(&mut expanded, &mut auto_drag));
        assert!(expanded);
    }

    #[test]
    fn shelf_layout_bounds_switcher_and_hitboxes_are_clean_and_disjoint() {
        // 8-icon page switcher capsule fits comfortably inside EXPANDED_W = 420.0
        let cap_w = page_nav_capsule_width(IslandPage::ALL.len());
        assert_eq!(cap_w, 308.0);
        assert!(cap_w < EXPANDED_W);

        // Shelf expanded height fits inside host window height with TOP_MARGIN
        assert!(TOP_MARGIN + SHELF_EXPANDED_H <= ISLAND_HOST_H as f32);

        // Scroll window clamping across 0..=8 items
        assert_eq!(shelf_visible_range(0, 0, SHELF_VISIBLE_ROWS), (0, 0, 0));
        assert_eq!(shelf_visible_range(3, 5, SHELF_VISIBLE_ROWS), (0, 0, 3));
        assert_eq!(shelf_visible_range(8, 0, SHELF_VISIBLE_ROWS), (0, 0, 5));
        assert_eq!(shelf_visible_range(8, 2, SHELF_VISIBLE_ROWS), (2, 2, 7));
        assert_eq!(shelf_visible_range(8, 99, SHELF_VISIBLE_ROWS), (3, 3, 8));

        // 5 visible rows fit strictly above the nav capsule (y0 + SHELF_EXPANDED_H - 42.0)
        let x0 = (ISLAND_HOST_W as f32 - EXPANDED_W) * 0.5;
        let y0 = TOP_MARGIN;
        let content_bottom = y0 + SHELF_EXPANDED_H - 42.0;
        let pill = rect_f(x0, y0, EXPANDED_W, SHELF_EXPANDED_H);

        for row_idx in 0..SHELF_VISIBLE_ROWS {
            let (row_r, activate_r, remove_r) = shelf_row_rects(x0, y0, EXPANDED_W, row_idx);
            assert!(row_r.left >= x0 + 16.0);
            assert!(row_r.right <= x0 + EXPANDED_W - 16.0);
            assert!(row_r.bottom <= content_bottom);
            assert!(
                activate_r.right < remove_r.left,
                "row body hitbox and remove button must be disjoint"
            );

            let hits = vec![
                HitBox {
                    rect: activate_r,
                    action: IslandAction::ShelfActivateItem(100 + row_idx as u64),
                },
                HitBox {
                    rect: remove_r,
                    action: IslandAction::ShelfRemoveItem(100 + row_idx as u64),
                },
            ];

            let rem_cx = (remove_r.left + remove_r.right) * 0.5;
            let rem_cy = (remove_r.top + remove_r.bottom) * 0.5;
            assert!(matches!(
                resolve_island_click(rem_cx, rem_cy, true, false, false, pill, &hits),
                Some(IslandAction::ShelfRemoveItem(id)) if id == 100 + row_idx as u64
            ));

            let body_cx = (activate_r.left + activate_r.right) * 0.5;
            let body_cy = (activate_r.top + activate_r.bottom) * 0.5;
            assert!(matches!(
                resolve_island_click(body_cx, body_cy, true, false, false, pill, &hits),
                Some(IslandAction::ShelfActivateItem(id)) if id == 100 + row_idx as u64
            ));
        }

        // Empty ShelfStore initializes cleanly
        let store = ShelfStore::new();
        assert!(store.items().is_empty());
    }

    #[test]
    fn quick_settings_update_button_sits_cleanly_left_of_gear_without_overlap() {
        let x0 = (ISLAND_HOST_W as f32 - EXPANDED_W) * 0.5;
        let y0 = TOP_MARGIN;
        let title_r = rect_f(x0 + 43.0, y0, 165.0, 44.0);
        let (update_r, gear_r, seg_r) = quick_settings_header_rects(x0, y0, EXPANDED_W);

        // Same 24x24 circular footprint as the Settings gear button
        assert_eq!(update_r.right - update_r.left, 24.0);
        assert_eq!(update_r.bottom - update_r.top, 24.0);
        assert_eq!(gear_r.right - gear_r.left, 24.0);
        assert_eq!(gear_r.bottom - gear_r.top, 24.0);

        // Cleanly between title on the left and [⚙] gear on the right with zero overlap
        assert!(title_r.right < update_r.left);
        assert!(update_r.right < gear_r.left);
        assert!(gear_r.right < seg_r.left);
        assert!((gear_r.left - update_r.right - 6.0).abs() < 0.01);

        let pill = rect_f(x0, y0, EXPANDED_W, WIDGET_EXPANDED_H);
        let hits = [
            HitBox {
                rect: update_r,
                action: IslandAction::CheckOrOpenUpdate,
            },
            HitBox {
                rect: gear_r,
                action: IslandAction::OpenAppSettings,
            },
        ];
        let ucx = (update_r.left + update_r.right) * 0.5;
        let ucy = (update_r.top + update_r.bottom) * 0.5;
        assert!(matches!(
            resolve_island_click(ucx, ucy, true, false, false, pill, &hits),
            Some(IslandAction::CheckOrOpenUpdate)
        ));

        // Both buttons fit at full expanded width, and hide cleanly when cramped mid-spring
        assert_eq!(quick_settings_header_buttons_fit(x0, y0, EXPANDED_W), (true, true));
        assert_eq!(quick_settings_header_buttons_fit(x0, y0, 330.0), (false, false));
        assert_eq!(quick_settings_header_buttons_fit(x0, y0, COMPACT_W), (false, false));
    }

    #[test]
    fn weather_search_typing_backspace_navigation_enter_escape_and_page_switch() {
        struct Harness {
            page_index: usize,
            expanded: bool,
            open: bool,
            query: String,
            results: Vec<WeatherLocation>,
            loading: bool,
            error: Option<String>,
            selected: usize,
            version: u64,
        }
        impl Harness {
            fn new() -> Self {
                Self {
                    page_index: page_index_of(IslandPage::Weather),
                    expanded: true,
                    open: false,
                    query: String::new(),
                    results: Vec::new(),
                    loading: false,
                    error: None,
                    selected: 0,
                    version: u64::MAX,
                }
            }
            fn close(&mut self) -> bool {
                weather_search_close(
                    &mut self.open,
                    &mut self.query,
                    &mut self.results,
                    &mut self.loading,
                    &mut self.error,
                    &mut self.selected,
                    &mut self.version,
                )
            }
            fn select_page(&mut self, idx: usize) {
                self.page_index = idx % IslandPage::ALL.len();
                if IslandPage::ALL[self.page_index] != IslandPage::Weather {
                    self.close();
                }
            }
            fn on_char(&mut self, ch: char) -> Option<IslandAction> {
                weather_search_on_char(
                    self.open,
                    &mut self.query,
                    &mut self.results,
                    &mut self.loading,
                    &mut self.error,
                    &mut self.selected,
                    ch,
                )
            }
            fn on_key_down(&mut self, vk: u32) -> Option<IslandAction> {
                weather_search_on_key_down(
                    &mut self.open,
                    &mut self.query,
                    &mut self.results,
                    &mut self.loading,
                    &mut self.error,
                    &mut self.selected,
                    &mut self.version,
                    vk,
                )
            }
            fn sync(&mut self, state: &WeatherSearchState) {
                weather_search_sync(
                    &mut self.open,
                    &self.query,
                    &mut self.results,
                    &mut self.loading,
                    &mut self.error,
                    &mut self.selected,
                    &mut self.version,
                    state,
                );
            }
        }

        let mut h = Harness::new();
        // Closed search ignores typing & keys
        assert!(h.on_char('T').is_none());
        assert!(h.on_key_down(VK_ESCAPE).is_none());

        // Open search & type "To" (control chars ignored)
        h.open = true;
        assert!(h.on_char('\n').is_none());
        assert!(h.on_char('\x1b').is_none());
        assert!(matches!(
            h.on_char('T'),
            Some(IslandAction::SearchWeatherLocations(q)) if q == "T"
        ));
        assert!(!h.loading, "single char must not enter loading state");
        assert!(matches!(
            h.on_char('o'),
            Some(IslandAction::SearchWeatherLocations(q)) if q == "To"
        ));
        assert!(h.loading);

        // Sync results for "To"
        let tokyo = WeatherLocation {
            city: "Tokyo".into(),
            region: "Tokyo".into(),
            country: "Japan".into(),
            lat: 35.6762,
            lon: 139.6503,
        };
        let toronto = WeatherLocation {
            city: "Toronto".into(),
            region: "Ontario".into(),
            country: "Canada".into(),
            lat: 43.6532,
            lon: -79.3832,
        };
        h.sync(&WeatherSearchState {
            query: "To".into(),
            results: vec![tokyo.clone(), toronto.clone()],
            loading: false,
            error: None,
            version: 1,
        });
        assert!(!h.loading);
        assert_eq!(h.results.len(), 2);
        assert_eq!(h.selected, 0);

        // Arrow navigation clamps cleanly
        assert!(h.on_key_down(VK_UP).is_none());
        assert_eq!(h.selected, 0);
        assert!(h.on_key_down(VK_DOWN).is_none());
        assert_eq!(h.selected, 1);
        assert!(h.on_key_down(VK_DOWN).is_none());
        assert_eq!(h.selected, 1);

        // Enter selects highlighted result (Toronto) and closes search
        assert!(matches!(
            h.on_key_down(VK_RETURN),
            Some(IslandAction::SelectWeatherLocation(loc)) if loc == toronto
        ));
        assert!(!h.open);
        assert!(h.query.is_empty());
        assert!(h.results.is_empty());

        // Re-open, type 48+ chars -> capped at 48, backspace trims and updates query
        h.open = true;
        for _ in 0..55 {
            h.on_char('a');
        }
        assert_eq!(h.query.chars().count(), WEATHER_SEARCH_MAX_QUERY_CHARS);
        assert!(matches!(
            h.on_key_down(VK_BACK),
            Some(IslandAction::SearchWeatherLocations(q)) if q.chars().count() == WEATHER_SEARCH_MAX_QUERY_CHARS - 1
        ));

        // Escape closes search and emits WeatherSearchFocusChanged(false)
        assert!(matches!(
            h.on_key_down(VK_ESCAPE),
            Some(IslandAction::WeatherSearchFocusChanged(false))
        ));
        assert!(!h.open);
        assert!(h.query.is_empty());

        // Switching away from Weather page auto-closes search
        h.open = true;
        h.on_char('M');
        h.on_char('a');
        h.select_page(page_index_of(IslandPage::Media));
        assert!(!h.open);
        assert!(h.query.is_empty());

        // Collapsing closes search cleanly
        h.select_page(page_index_of(IslandPage::Weather));
        h.open = true;
        h.expanded = false;
        if !h.expanded {
            h.close();
        }
        assert!(!h.open);
    }

    #[test]
    fn weather_search_layout_and_header_buttons_never_overlap_or_clip() {
        let x0 = (ISLAND_HOST_W as f32 - EXPANDED_W) * 0.5;
        let y0 = TOP_MARGIN;
        let content_bottom = y0 + WEATHER_EXPANDED_H - 42.0;

        // Check both auto and custom header layouts
        for is_custom in [false, true] {
            let (auto_opt, search_r, ref_r) =
                weather_header_button_rects(x0, y0, EXPANDED_W, is_custom);
            assert_eq!(auto_opt.is_some(), is_custom);
            assert!(search_r.right < ref_r.left);
            assert!(ref_r.right <= x0 + EXPANDED_W - 18.0 + 0.01);
            if let Some(auto_r) = auto_opt {
                assert!(auto_r.right < search_r.left);
            }

            let (city_x, city_w, _sub_w, hero_icon_cx, _scale, temp_r) =
                weather_header_hero_geometry(x0, y0, EXPANDED_W, is_custom);
            let leftmost_btn = auto_opt.map(|r| r.left).unwrap_or(search_r.left);
            assert!(temp_r.right < leftmost_btn, "temp must stay left of action icons");
            assert!(hero_icon_cx < temp_r.left, "hero icon must stay left of temp");
            assert!(city_x + city_w < hero_icon_cx, "city label must stay left of hero icon");
        }

        // Check search input pill and all 5 result rows stay strictly above nav capsule
        let (input_r, clear_r, list_y) = weather_search_layout_rects(x0, y0, EXPANDED_W);
        assert!(input_r.top >= y0 + 74.0);
        assert!(clear_r.left > input_r.left && clear_r.right < input_r.right);
        assert!(list_y > input_r.bottom);

        for idx in 0..5 {
            let row_r = weather_search_row_rect(x0, y0, EXPANDED_W, idx);
            assert_eq!(row_r.bottom - row_r.top, WEATHER_SEARCH_ROW_H);
            assert!(row_r.left >= x0 + 18.0);
            assert!(row_r.right <= x0 + EXPANDED_W - 18.0);
            assert!(
                row_r.bottom <= content_bottom,
                "row {idx} bottom ({}) must fit above nav capsule ({content_bottom})",
                row_r.bottom
            );
        }
    }

    #[test]
    fn weather_search_editing_query_clears_stale_results_and_blocks_stale_selection() {
        let mut open = true;
        let mut query = "To".to_string();
        let tokyo = WeatherLocation {
            city: "Tokyo".into(),
            region: "Tokyo".into(),
            country: "Japan".into(),
            lat: 35.6762,
            lon: 139.6503,
        };
        let toronto = WeatherLocation {
            city: "Toronto".into(),
            region: "Ontario".into(),
            country: "Canada".into(),
            lat: 43.6532,
            lon: -79.3832,
        };
        let mut results = vec![tokyo.clone(), toronto.clone()];
        let mut loading = false;
        let mut error = None;
        let mut selected = 1usize;
        let mut version = 1u64;

        // 1. Typing another character ("Tor") immediately clears old results, resets selection, sets loading
        assert!(matches!(
            weather_search_on_char(
                open,
                &mut query,
                &mut results,
                &mut loading,
                &mut error,
                &mut selected,
                'r',
            ),
            Some(IslandAction::SearchWeatherLocations(q)) if q == "Tor"
        ));
        assert!(results.is_empty());
        assert_eq!(selected, 0);
        assert!(loading);
        assert!(!weather_search_can_select(loading, &results));

        // 2. Pressing Enter while loading / cleared must NOT select a stale result
        assert!(weather_search_on_key_down(
            &mut open,
            &mut query,
            &mut results,
            &mut loading,
            &mut error,
            &mut selected,
            &mut version,
            VK_RETURN,
        )
        .is_none());
        assert!(open);

        // 3. Stale sync for old query "To" is ignored
        assert!(!weather_search_sync(
            &mut open,
            &query,
            &mut results,
            &mut loading,
            &mut error,
            &mut selected,
            &mut version,
            &WeatherSearchState {
                query: "To".into(),
                results: vec![tokyo.clone()],
                loading: false,
                error: None,
                version: 2,
            },
        ));
        assert!(results.is_empty());
        assert!(loading);

        // 4. Matching sync with loading=true still keeps results empty and blocks selection
        assert!(weather_search_sync(
            &mut open,
            &query,
            &mut results,
            &mut loading,
            &mut error,
            &mut selected,
            &mut version,
            &WeatherSearchState {
                query: "Tor".into(),
                results: vec![tokyo.clone()],
                loading: true,
                error: None,
                version: 3,
            },
        ));
        assert!(results.is_empty());
        assert!(loading);
        assert!(!weather_search_can_select(loading, &results));

        // 5. Matching final results arrive -> selection allowed again
        assert!(weather_search_sync(
            &mut open,
            &query,
            &mut results,
            &mut loading,
            &mut error,
            &mut selected,
            &mut version,
            &WeatherSearchState {
                query: "Tor".into(),
                results: vec![toronto.clone()],
                loading: false,
                error: None,
                version: 4,
            },
        ));
        assert!(!loading);
        assert_eq!(results, vec![toronto.clone()]);
        assert!(weather_search_can_select(loading, &results));

        // 6. Backspacing ("Tor" -> "To") immediately clears results and blocks Enter/click again
        assert!(matches!(
            weather_search_on_key_down(
                &mut open,
                &mut query,
                &mut results,
                &mut loading,
                &mut error,
                &mut selected,
                &mut version,
                VK_BACK,
            ),
            Some(IslandAction::SearchWeatherLocations(q)) if q == "To"
        ));
        assert!(results.is_empty());
        assert!(loading);
        assert!(!weather_search_can_select(loading, &results));
        assert!(weather_search_on_key_down(
            &mut open,
            &mut query,
            &mut results,
            &mut loading,
            &mut error,
            &mut selected,
            &mut version,
            VK_RETURN,
        )
        .is_none());
    }
}
