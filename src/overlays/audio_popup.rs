use crate::config::AppConfig;
use crate::gfx::dcomp::{
    apply_dwm_acrylic, point_in_rect, rect_f, CompositionSurface, FontWeight, GfxContext,
    LiquidDropletParams, SurfaceRole, TextAlign, ThemeTokens,
};
use crate::gfx::spring::Spring;
use crate::sys::audio::{AppAudioSession, AudioController, AudioDeviceInfo, AudioState};
use crate::sys::brightness::BrightnessController;
use crate::sys::quick_controls::{
    open_accessibility_settings, open_battery_settings, open_bluetooth_settings,
    open_wifi_settings, open_windows_settings, trigger_live_captions, QuickControlsController,
    QuickControlsSnapshot, WifiSecurity,
};
use std::collections::HashMap;
use std::time::Instant;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::Graphics::DirectWrite::{
    IDWriteFactory, IDWriteTextFormat, DWRITE_TEXT_METRICS,
};

pub const AUDIO_W: u32 = 376;
pub const AUDIO_H: u32 = 592;

const HEADER_DIVIDER_Y: f32 = 46.0;
const CONTENT_TOP_Y: f32 = 54.0;
const FOOTER_H: f32 = 40.0;
const TILE_GAP: f32 = 10.0;
const TILE_BOX_H: f32 = 38.0;
const TILE_CAP_GAP: f32 = 4.0;
const TILE_CAP_H: f32 = 15.0;
const TILE_ROW_STRIDE: f32 = TILE_BOX_H + TILE_CAP_GAP + TILE_CAP_H + 8.0;
const SLIDER_CAPSULE_H: f32 = 28.0;
const SLIDER_HEADER_H: f32 = 16.0;
const SLIDER_SEC_GAP: f32 = 4.0;
const SLIDER_ROW_STRIDE: f32 = SLIDER_HEADER_H + SLIDER_SEC_GAP + SLIDER_CAPSULE_H + 10.0;
const SLIDER_CARD_PAD_Y: f32 = 10.0;
const APP_ROW_H: f32 = 44.0;
const APP_ROW_STRIDE: f32 = 49.0;
const APP_CAPSULE_H: f32 = 16.0;
const WIFI_ROW_H: f32 = 46.0;
const WIFI_ROW_STRIDE: f32 = 52.0;
const WIFI_PASSWORD_CARD_H: f32 = 116.0;
const BT_ROW_H: f32 = 42.0;
const BT_ROW_STRIDE: f32 = 48.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioPopupOutcome {
    None,
    OpenSoundSettings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AudioTab {
    Controls,
    Devices,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ControlPage {
    Main,
    WifiPicker,
    BluetoothPicker,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum HitAction {
    SwitchTab(AudioTab),
    BackToMain,
    ToggleWifi,
    OpenWifiPicker,
    WifiScan,
    ConnectWifi {
        interface_guid: [u8; 16],
        raw_ssid: Vec<u8>,
        ssid: String,
        profile_name: Option<String>,
        has_profile: bool,
        security: WifiSecurity,
    },
    DisconnectWifi {
        interface_guid: [u8; 16],
        raw_ssid: Vec<u8>,
    },
    TogglePasswordVisibility,
    CancelWifiPassword,
    SubmitWifiPassword,
    ToggleBluetooth,
    OpenBluetoothPicker,
    RefreshQuickControls,
    ToggleNightLight,
    ToggleEnergySaver,
    TriggerLiveCaptions,
    OpenAccessibilitySettings,
    OpenWifiSettings,
    OpenBluetoothSettings,
    ToggleBluetoothDevice {
        address: u64,
        connected: bool,
    },
    OpenBatterySettings,
    OpenWindowsSettings,
    ToggleAppMute(usize),
    SelectDevice(String),
    OpenSoundSettings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum DragTarget {
    Brightness,
    Output,
    Mic,
    App(usize),
}

#[derive(Debug, Clone, Copy)]
struct SliderAnimState {
    pos: Spring,
    active: Spring,
}

#[derive(Debug, Clone, Copy)]
struct ToggleAnimState {
    pos: Spring,
    morph: Spring,
}

struct SliderTrack {
    rect: D2D_RECT_F,
    target: DragTarget,
}

fn wipe_password(s: &mut String) {
    let cap = s.capacity();
    if cap > 0 {
        unsafe {
            let ptr = s.as_mut_vec().as_mut_ptr();
            for i in 0..cap {
                std::ptr::write_volatile(ptr.add(i), 0);
            }
        }
        std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
    }
    s.clear();
}

fn can_submit_password(security: WifiSecurity, password: &str) -> bool {
    let bytes = password.as_bytes();
    if !bytes.iter().all(|b| (0x20..=0x7E).contains(b)) {
        return false;
    }
    match bytes.len() {
        8..=63 => true,
        64 if security == WifiSecurity::Wpa2Psk => bytes.iter().all(|b| b.is_ascii_hexdigit()),
        _ => false,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct WifiPasswordPrompt {
    interface_guid: [u8; 16],
    raw_ssid: Vec<u8>,
    ssid: String,
    security: WifiSecurity,
    password: String,
    show_password: bool,
}

impl Drop for WifiPasswordPrompt {
    fn drop(&mut self) {
        wipe_password(&mut self.password);
    }
}

impl WifiPasswordPrompt {
    fn new(
        interface_guid: [u8; 16],
        raw_ssid: Vec<u8>,
        ssid: String,
        security: WifiSecurity,
    ) -> Self {
        Self {
            interface_guid,
            raw_ssid,
            ssid,
            security,
            password: String::with_capacity(65),
            show_password: false,
        }
    }

    fn handle_char(&mut self, ch: char) -> bool {
        if ch == '\x08' {
            let len = self.password.len();
            if len == 0 {
                return false;
            }
            unsafe {
                let bytes = self.password.as_mut_vec();
                std::ptr::write_volatile(&mut bytes[len - 1], 0);
                std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
                bytes.set_len(len - 1);
            }
            return true;
        }
        let max_chars = if self.security == WifiSecurity::Wpa2Psk {
            64
        } else {
            63
        };
        if (' '..='~').contains(&ch) && self.password.len() < max_chars {
            self.password.push(ch);
            return true;
        }
        false
    }

    fn can_submit(&self) -> bool {
        can_submit_password(self.security, &self.password)
    }

    fn display_text(&self) -> String {
        if self.show_password {
            self.password.clone()
        } else {
            "•".repeat(self.password.chars().count())
        }
    }
}

pub struct AudioPopupView {
    pub visible: bool,
    pub surface: CompositionSurface,
    dwrite: IDWriteFactory,
    pub w: f32,
    pub h: f32,
    tab: AudioTab,
    page: ControlPage,
    wifi_password_prompt: Option<WifiPasswordPrompt>,
    caret_epoch: Instant,
    outputs: Vec<AudioDeviceInfo>,
    inputs: Vec<AudioDeviceInfo>,
    sessions: Vec<AppAudioSession>,
    gpu_icons: HashMap<String, ID2D1Bitmap1>,
    hits: Vec<(D2D_RECT_F, HitAction)>,
    sliders: Vec<SliderTrack>,
    dragging: Option<DragTarget>,
    drag_start_pos: Option<(f32, f32)>,
    drag_moved: bool,
    slider_anims: HashMap<DragTarget, SliderAnimState>,
    toggle_anims: HashMap<&'static str, ToggleAnimState>,
    pressed_action: Option<HitAction>,
    mouse_pos: Option<(f32, f32)>,
    fmt_hdr: IDWriteTextFormat,
    fmt_sec: IDWriteTextFormat,
    fmt_name: IDWriteTextFormat,
    fmt_sub: IDWriteTextFormat,
    fmt_pct: IDWriteTextFormat,
    fmt_tab: IDWriteTextFormat,
    fmt_cap: IDWriteTextFormat,
}

impl AudioPopupView {
    pub fn new(
        gfx: &GfxContext,
        hwnd: HWND,
        dpi_scale: f32,
        acrylic: bool,
    ) -> windows::core::Result<Self> {
        let pw = (AUDIO_W as f32 * dpi_scale).round() as u32;
        let ph = (AUDIO_H as f32 * dpi_scale).round() as u32;
        let surface = CompositionSurface::new(gfx, hwnd, pw, ph, dpi_scale)?;
        if acrylic {
            apply_dwm_acrylic(hwnd, true);
        }

        Ok(Self {
            visible: false,
            surface,
            dwrite: gfx.dwrite.clone(),
            w: AUDIO_W as f32,
            h: AUDIO_H as f32,
            tab: AudioTab::Controls,
            page: ControlPage::Main,
            wifi_password_prompt: None,
            caret_epoch: Instant::now(),
            outputs: Vec::new(),
            inputs: Vec::new(),
            sessions: Vec::new(),
            gpu_icons: HashMap::new(),
            hits: Vec::new(),
            sliders: Vec::new(),
            dragging: None,
            drag_start_pos: None,
            drag_moved: false,
            slider_anims: HashMap::new(),
            toggle_anims: HashMap::new(),
            pressed_action: None,
            mouse_pos: None,
            fmt_hdr: gfx.create_text_format(13.5, FontWeight::SemiBold, TextAlign::Left, false)?,
            fmt_sec: gfx.create_text_format(10.5, FontWeight::SemiBold, TextAlign::Left, false)?,
            fmt_name: gfx.create_text_format(12.0, FontWeight::SemiBold, TextAlign::Left, false)?,
            fmt_sub: gfx.create_text_format(10.5, FontWeight::Normal, TextAlign::Left, false)?,
            fmt_pct: gfx.create_text_format(11.5, FontWeight::SemiBold, TextAlign::Right, false)?,
            fmt_tab: gfx.create_text_format(11.0, FontWeight::SemiBold, TextAlign::Center, false)?,
            fmt_cap: gfx.create_text_format(10.5, FontWeight::Normal, TextAlign::Center, false)?,
        })
    }

    pub fn reset_page(&mut self) {
        self.page = ControlPage::Main;
        self.pressed_action = None;
        self.cancel_password();
    }

    pub fn has_password_prompt(&self) -> bool {
        self.wifi_password_prompt.is_some()
    }

    pub fn on_char(&mut self, ch: char) -> bool {
        let Some(ref mut prompt) = self.wifi_password_prompt else {
            return false;
        };
        let changed = prompt.handle_char(ch);
        if changed {
            self.caret_epoch = Instant::now();
        }
        changed
    }

    pub fn cancel_password(&mut self) -> bool {
        if let Some(mut prompt) = self.wifi_password_prompt.take() {
            wipe_password(&mut prompt.password);
            true
        } else {
            false
        }
    }

    pub fn submit_password(&mut self, qc: &QuickControlsController) -> bool {
        let can_submit = self
            .wifi_password_prompt
            .as_ref()
            .is_some_and(WifiPasswordPrompt::can_submit);
        if !can_submit {
            return false;
        }
        let Some(mut prompt) = self.wifi_password_prompt.take() else {
            return false;
        };
        let raw_ssid = std::mem::take(&mut prompt.raw_ssid);
        let password = std::mem::take(&mut prompt.password);
        qc.connect_wifi_with_password(
            prompt.interface_guid,
            raw_ssid,
            prompt.security,
            password,
        );
        true
    }

    pub fn step_animations(&mut self, dt: f32) -> bool {
        let mut animating = false;
        let active_drag = if self.drag_moved { self.dragging } else { None };
        for (target, anim) in &mut self.slider_anims {
            anim.active.target = if active_drag == Some(*target) {
                1.0
            } else {
                0.0
            };
            if anim.pos.step(dt) {
                animating = true;
            }
            if anim.active.step(dt) {
                animating = true;
            }
        }
        for anim in self.toggle_anims.values_mut() {
            if anim.pos.step(dt) {
                animating = true;
            }
            let in_flight =
                (anim.pos.value - anim.pos.target).abs() > 0.045 || anim.pos.velocity.abs() > 0.35;
            anim.morph.target = if in_flight { 1.0 } else { 0.0 };
            if anim.morph.step(dt) {
                animating = true;
            }
        }
        animating
    }

    pub fn has_active_animations(&self) -> bool {
        self.slider_anims
            .values()
            .any(|a| !a.pos.is_settled() || !a.active.is_settled())
            || self
                .toggle_anims
                .values()
                .any(|a| !a.pos.is_settled() || !a.morph.is_settled())
    }

    pub fn refresh(&mut self, audio: &mut AudioController) {
        self.outputs = audio.list_devices(false);
        self.inputs = audio.list_devices(true);
        self.sessions = audio.list_app_sessions();
        self.dragging = None;
        self.drag_start_pos = None;
        self.drag_moved = false;
        for anim in self.slider_anims.values_mut() {
            anim.active.target = 0.0;
        }
        self.pressed_action = None;
    }

    pub fn on_mouse_move(
        &mut self,
        x: f32,
        y: f32,
        audio: &mut AudioController,
        brightness: &BrightnessController,
    ) -> bool {
        self.mouse_pos = Some((x, y));
        if let Some(target) = self.dragging {
            if !self.drag_moved {
                let moved = self
                    .drag_start_pos
                    .map(|(sx, sy)| (x - sx).hypot(y - sy) >= 3.0)
                    .unwrap_or(true);
                if !moved {
                    return false;
                }
                self.drag_moved = true;
            }
            for sl in &self.sliders {
                if sl.target == target {
                    let frac = slider_x_to_frac(x, sl.rect);
                    let anim = self
                        .slider_anims
                        .entry(target)
                        .or_insert_with(|| SliderAnimState {
                            pos: Spring::liquid_thumb(frac),
                            active: Spring::liquid_morph(0.0),
                        });
                    anim.pos.target = frac;
                    anim.active.target = 1.0;
                    self.apply_slider(target, frac, audio, brightness);
                    return true;
                }
            }
        }
        false
    }

    pub fn on_mouse_leave(&mut self) {
        self.mouse_pos = None;
    }

    pub fn cancel_drag(&mut self) {
        self.dragging = None;
        self.drag_start_pos = None;
        self.drag_moved = false;
        for anim in self.slider_anims.values_mut() {
            anim.active.target = 0.0;
        }
        self.pressed_action = None;
    }

    pub fn on_mouse_down(
        &mut self,
        x: f32,
        y: f32,
        audio: &mut AudioController,
        brightness: &BrightnessController,
    ) -> bool {
        self.pressed_action = None;
        if self.tab == AudioTab::Controls && self.page == ControlPage::Main {
            for sl in &self.sliders {
                if matches!(sl.target, DragTarget::Brightness) && !brightness.supported() {
                    continue;
                }
                let expanded = rect_f(
                    sl.rect.left - 4.0,
                    sl.rect.top - 5.0,
                    (sl.rect.right - sl.rect.left) + 8.0,
                    (sl.rect.bottom - sl.rect.top) + 10.0,
                );
                if point_in_rect(x, y, expanded) {
                    self.dragging = Some(sl.target);
                    self.drag_start_pos = Some((x, y));
                    // Clicking the embedded left icon on Output/Mic toggles mute on release if not dragged.
                    if matches!(sl.target, DragTarget::Output | DragTarget::Mic)
                        && x <= sl.rect.left + 28.0
                    {
                        self.drag_moved = false;
                        return false;
                    }
                    self.drag_moved = true;
                    let frac = slider_x_to_frac(x, sl.rect);
                    let anim = self
                        .slider_anims
                        .entry(sl.target)
                        .or_insert_with(|| SliderAnimState {
                            pos: Spring::liquid_thumb(frac),
                            active: Spring::liquid_morph(0.0),
                        });
                    anim.pos.target = frac;
                    anim.active.target = 1.0;
                    self.apply_slider(sl.target, frac, audio, brightness);
                    return true;
                }
            }
        }
        for (r, act) in self.hits.iter().rev() {
            if point_in_rect(x, y, *r) {
                self.pressed_action = Some(act.clone());
                break;
            }
        }
        false
    }

    /// Returns an `AudioPopupOutcome` when mouse releases.
    pub fn on_mouse_up(
        &mut self,
        x: f32,
        y: f32,
        audio: &mut AudioController,
        qc: &QuickControlsController,
    ) -> AudioPopupOutcome {
        let pressed = self.pressed_action.take();
        if let Some(target) = self.dragging.take() {
            let moved = self.drag_moved;
            let start_pos = self.drag_start_pos.take();
            self.drag_moved = false;
            if let Some(anim) = self.slider_anims.get_mut(&target) {
                anim.active.target = 0.0;
            }
            if should_toggle_slider_icon_mute(target, moved, start_pos, x, y, &self.sliders) {
                match target {
                    DragTarget::Output => audio.toggle_mute(),
                    DragTarget::Mic => audio.toggle_mic_mute(),
                    _ => {}
                }
            }
            return AudioPopupOutcome::None;
        }
        let Some(matched) = resolve_release_action(pressed, &self.hits, x, y) else {
            return AudioPopupOutcome::None;
        };
        let mut outcome = AudioPopupOutcome::None;
        match matched {
            HitAction::SwitchTab(t) => {
                self.tab = t;
                self.page = ControlPage::Main;
                self.cancel_password();
            }
            HitAction::BackToMain => {
                self.page = ControlPage::Main;
                self.cancel_password();
            }
            HitAction::ToggleWifi => qc.toggle_wifi(),
            HitAction::OpenWifiPicker => {
                self.page = ControlPage::WifiPicker;
                self.cancel_password();
                qc.request_wifi_scan();
            }
            HitAction::WifiScan => qc.request_wifi_scan(),
            HitAction::ConnectWifi {
                interface_guid,
                raw_ssid,
                ssid,
                profile_name,
                has_profile,
                security,
            } => {
                if has_profile {
                    self.cancel_password();
                    qc.connect_wifi(interface_guid, raw_ssid, profile_name);
                } else if security == WifiSecurity::Open {
                    self.cancel_password();
                    qc.connect_wifi_with_password(
                        interface_guid,
                        raw_ssid,
                        WifiSecurity::Open,
                        String::new(),
                    );
                } else if security == WifiSecurity::Enterprise {
                    self.cancel_password();
                    qc.connect_wifi_with_password(
                        interface_guid,
                        raw_ssid,
                        WifiSecurity::Enterprise,
                        String::new(),
                    );
                } else {
                    self.wifi_password_prompt = Some(WifiPasswordPrompt::new(
                        interface_guid,
                        raw_ssid,
                        ssid,
                        security,
                    ));
                    self.caret_epoch = Instant::now();
                }
            }
            HitAction::DisconnectWifi {
                interface_guid,
                raw_ssid,
            } => {
                self.cancel_password();
                qc.disconnect_wifi(interface_guid, raw_ssid);
            }
            HitAction::TogglePasswordVisibility => {
                if let Some(ref mut prompt) = self.wifi_password_prompt {
                    prompt.show_password = !prompt.show_password;
                    self.caret_epoch = Instant::now();
                }
            }
            HitAction::CancelWifiPassword => {
                self.cancel_password();
            }
            HitAction::SubmitWifiPassword => {
                self.submit_password(qc);
            }
            HitAction::ToggleBluetooth => qc.toggle_bluetooth(),
            HitAction::OpenBluetoothPicker => {
                self.page = ControlPage::BluetoothPicker;
                qc.request_refresh();
            }
            HitAction::RefreshQuickControls => qc.request_refresh(),
            HitAction::ToggleNightLight => qc.toggle_night_light(),
            HitAction::ToggleEnergySaver => qc.toggle_energy_saver(),
            HitAction::TriggerLiveCaptions => trigger_live_captions(),
            HitAction::OpenAccessibilitySettings => open_accessibility_settings(),
            HitAction::OpenWifiSettings => open_wifi_settings(),
            HitAction::OpenBluetoothSettings => open_bluetooth_settings(),
            HitAction::ToggleBluetoothDevice { address, connected } => {
                qc.toggle_bluetooth_device(address, connected);
            }
            HitAction::OpenBatterySettings => open_battery_settings(),
            HitAction::OpenWindowsSettings => open_windows_settings(),
            HitAction::ToggleAppMute(i) => {
                if let Some(s) = self.sessions.get_mut(i) {
                    s.toggle_mute();
                }
            }
            HitAction::SelectDevice(id) => {
                if audio.set_default_device(&id) {
                    self.refresh(audio);
                }
            }
            HitAction::OpenSoundSettings => outcome = AudioPopupOutcome::OpenSoundSettings,
        }
        outcome
    }

    fn apply_slider(
        &mut self,
        target: DragTarget,
        frac: f32,
        audio: &mut AudioController,
        brightness: &BrightnessController,
    ) {
        match target {
            DragTarget::Brightness => {
                if brightness.supported() {
                    brightness.set_percent((frac * 100.0).round().clamp(0.0, 100.0) as u8);
                }
            }
            DragTarget::Output => audio.set_volume(frac),
            DragTarget::Mic => audio.set_mic_volume(frac),
            DragTarget::App(idx) => {
                if let Some(s) = self.sessions.get_mut(idx) {
                    s.set_volume(frac);
                }
            }
        }
    }

    fn is_hovered(&self, r: D2D_RECT_F) -> bool {
        self.mouse_pos
            .map(|(mx, my)| point_in_rect(mx, my, r))
            .unwrap_or(false)
    }

    pub fn render(
        &mut self,
        gfx: &GfxContext,
        cfg: &AppConfig,
        state: AudioState,
        brightness_pct: Option<u8>,
        qc: &QuickControlsSnapshot,
    ) {
        for s in &self.sessions {
            if !self.gpu_icons.contains_key(&s.id) {
                if let Some(ref raw) = s.icon {
                    if let Ok(bmp) =
                        gfx.load_bitmap_from_bgra(&self.surface.dc, raw.width, raw.height, &raw.bgra)
                    {
                        self.gpu_icons.insert(s.id.clone(), bmp);
                    }
                }
            }
        }

        self.hits.clear();
        self.sliders.clear();
        self.surface.begin_draw();

        let alpha = if cfg.acrylic_backdrop {
            0.20
        } else {
            cfg.dock_opacity.clamp(0.42, 0.90)
        };
        let radius = if cfg.acrylic_backdrop { 10.0 } else { 16.0 };
        self.surface.draw_themed_glass(
            cfg,
            SurfaceRole::ControlCenterTray,
            rect_f(0.0, 0.0, self.w, self.h),
            radius,
            alpha,
            false,
        );

        self.draw_header(cfg, qc);
        if !cfg.is_liquid_glass() {
            self.surface.draw_line(
                14.0,
                HEADER_DIVIDER_Y,
                self.w - 14.0,
                HEADER_DIVIDER_Y,
                1.0,
                (1.0, 1.0, 1.0, 0.12),
            );
        }

        match (self.tab, self.page) {
            (AudioTab::Devices, _) => self.draw_devices_tab(cfg),
            (AudioTab::Controls, ControlPage::Main) => {
                self.draw_controls_tab(cfg, state, brightness_pct, qc);
            }
            (AudioTab::Controls, ControlPage::WifiPicker) => self.draw_wifi_picker(cfg, qc),
            (AudioTab::Controls, ControlPage::BluetoothPicker) => self.draw_bluetooth_picker(cfg, qc),
        }

        self.draw_footer(cfg, qc);
        self.surface.end_draw();
    }

    fn draw_header(&mut self, cfg: &AppConfig, qc: &QuickControlsSnapshot) {
        let tokens = ThemeTokens::from_config(cfg);
        if self.tab == AudioTab::Controls && self.page != ControlPage::Main {
            let (title, is_wifi) = match self.page {
                ControlPage::WifiPicker => ("Wi-Fi", true),
                ControlPage::BluetoothPicker => ("Bluetooth", false),
                ControlPage::Main => unreachable!(),
            };
            let back_r = rect_f(12.0, 13.0, 132.0, 26.0);
            if self.is_hovered(back_r) {
                self.surface
                    .fill_rounded_rect(back_r, 9.0, (1.0, 1.0, 1.0, 0.09));
            }
            // Crisp back arrow vector
            let ax = back_r.left + 12.0;
            let ay = back_r.top + 13.0;
            let arrow_col = (0.94, 0.96, 1.0, 0.96);
            self.surface
                .draw_line(ax - 4.0, ay, ax + 4.5, ay, 1.5, arrow_col);
            self.surface
                .draw_line(ax - 4.0, ay, ax, ay - 4.0, 1.5, arrow_col);
            self.surface
                .draw_line(ax - 4.0, ay, ax, ay + 4.0, 1.5, arrow_col);
            self.surface.draw_text(
                title,
                &self.fmt_hdr,
                rect_f(back_r.left + 24.0, back_r.top + 1.0, 102.0, 24.0),
                (0.97, 0.98, 1.0, 1.0),
            );
            self.hits.push((back_r, HitAction::BackToMain));

            // Right-side icon-only circular reload arrow button (Scan / Refresh)
            let scan_r = rect_f(self.w - 98.0, 13.0, 26.0, 26.0);
            if self.is_hovered(scan_r) {
                self.surface
                    .fill_rounded_rect(scan_r, 8.0, (1.0, 1.0, 1.0, 0.12));
            }
            let rcx = scan_r.left + 13.0;
            let rcy = scan_r.top + 13.0;
            let rcol = if is_wifi && qc.wifi_scanning {
                (0.45, 0.82, 1.0, 0.95)
            } else {
                (0.88, 0.92, 0.98, 0.94)
            };
            self.surface.draw_arc(rcx, rcy, 5.5, -55.0, 275.0, 1.45, rcol);
            // Small arrowhead at top-right (-55°: cos=0.5736, sin=-0.8192)
            let tip_x = rcx + 5.5 * 0.5736;
            let tip_y = rcy - 5.5 * 0.8192;
            self.surface
                .draw_line(tip_x - 3.6, tip_y + 0.4, tip_x + 0.3, tip_y + 0.2, 1.4, rcol);
            self.surface
                .draw_line(tip_x + 0.3, tip_y - 3.3, tip_x + 0.3, tip_y + 0.2, 1.4, rcol);
            self.hits.push((
                scan_r,
                if is_wifi {
                    HitAction::WifiScan
                } else {
                    HitAction::RefreshQuickControls
                },
            ));

            // Right-side On/Off spring toggle switch with Liquid Glass knob morph
            let toggle_r = rect_f(self.w - 58.0, 15.0, 42.0, 22.0);
            let is_on = if is_wifi { qc.wifi_on } else { qc.bt_on };
            let toggle_key = if is_wifi { "sub_wifi" } else { "sub_bt" };
            let target = if is_on { 1.0 } else { 0.0 };
            let anim = self
                .toggle_anims
                .entry(toggle_key)
                .or_insert_with(|| ToggleAnimState {
                    pos: Spring::liquid_thumb(target),
                    morph: Spring::liquid_morph(0.0),
                });
            if (anim.pos.target - target).abs() > 0.5 {
                anim.morph.target = 1.0;
            }
            anim.pos.target = target;
            let t = anim.pos.value.clamp(0.0, 1.0);
            let morph = anim.morph.value.clamp(0.0, 1.0);
            let stretch_x = ((anim.pos.velocity * 20.0).abs() / 320.0).clamp(0.0, 0.30);

            let toggle_hov = self.is_hovered(toggle_r);
            let off_col = if toggle_hov {
                (1.0, 1.0, 1.0, 0.14)
            } else {
                (1.0, 1.0, 1.0, 0.08)
            };
            let on_col = if toggle_hov {
                (0.32, 0.74, 1.0, 0.96)
            } else {
                (0.26, 0.70, 0.98, 0.90)
            };
            let swell = morph * 1.1;
            let pill = rect_f(
                toggle_r.left - swell * 0.5,
                toggle_r.top - swell * 0.5,
                42.0 + swell,
                22.0 + swell,
            );
            let pill_r = (22.0 + swell) * 0.5;
            self.surface
                .fill_rounded_rect(pill, pill_r, lerp_rgba(off_col, on_col, t));
            self.surface.stroke_rounded_rect(
                pill,
                pill_r,
                1.0,
                (1.0, 1.0, 1.0, 0.18 + 0.18 * morph),
            );

            let knob_cx = toggle_r.left + 11.0 + t * 20.0;
            let knob_cy = toggle_r.top + 11.0;
            let disc_a = (1.0 - morph).powf(1.25);
            if disc_a > 0.01 {
                self.surface.fill_ellipse(
                    knob_cx,
                    knob_cy,
                    7.8,
                    7.8,
                    (0.98, 0.99, 1.0, 0.96 * disc_a),
                );
            }
            if morph > 0.01 {
                let rx = (8.0 + morph * 3.8) * (1.0 + stretch_x);
                let ry = (8.0 + morph * 2.2) / (1.0 + stretch_x * 0.58);
                let drop_rect = rect_f(knob_cx - rx, knob_cy - ry, rx * 2.0, ry * 2.0);
                self.surface.draw_liquid_droplet(
                    cfg,
                    LiquidDropletParams {
                        rect: drop_rect,
                        radius: ry.min(rx),
                        opacity: morph,
                        accent_rgb: (0.45, 0.82, 1.0),
                        accent_strength: 0.55 * morph,
                        sheer_center: 1.0,
                    },
                );
            }
            self.hits.push((
                toggle_r,
                if is_wifi {
                    HitAction::ToggleWifi
                } else {
                    HitAction::ToggleBluetooth
                },
            ));
            return;
        }

        self.surface.draw_text_themed(
            cfg,
            "Control Center",
            &self.fmt_hdr,
            rect_f(16.0, 14.0, 160.0, 24.0),
            tokens.text_primary,
        );

        let seg_bg = rect_f(self.w - 150.0, 14.0, 134.0, 24.0);
        if tokens.is_liquid {
            self.surface.draw_themed_card(cfg, seg_bg, 12.0, false);
        } else {
            self.surface
                .fill_rounded_rect(seg_bg, 12.0, (1.0, 1.0, 1.0, 0.06));
            self.surface
                .stroke_rounded_rect(seg_bg, 12.0, 0.8, (1.0, 1.0, 1.0, 0.08));
        }
        let tab_controls = rect_f(seg_bg.left + 2.0, seg_bg.top + 2.0, 64.0, 20.0);
        let tab_dev = rect_f(seg_bg.left + 68.0, seg_bg.top + 2.0, 64.0, 20.0);
        for (r, label, kind) in [
            (tab_controls, "Controls", AudioTab::Controls),
            (tab_dev, "Devices", AudioTab::Devices),
        ] {
            let active = self.tab == kind;
            let hov = self.is_hovered(r);
            if active {
                self.surface
                    .fill_rounded_rect(r, 10.0, tokens.active_pill_fill);
                if tokens.is_liquid {
                    self.surface
                        .stroke_rounded_rect(r, 10.0, 0.8, tokens.active_pill_rim);
                }
            } else if hov {
                self.surface
                    .fill_rounded_rect(r, 10.0, tokens.hover_fill);
            }
            self.surface.draw_text_themed(
                cfg,
                label,
                &self.fmt_tab,
                r,
                if active {
                    tokens.text_primary
                } else {
                    tokens.text_secondary
                },
            );
            self.hits.push((r, HitAction::SwitchTab(kind)));
        }
    }

    fn draw_controls_tab(
        &mut self,
        cfg: &AppConfig,
        state: AudioState,
        brightness_pct: Option<u8>,
        qc: &QuickControlsSnapshot,
    ) {
        let tokens = ThemeTokens::from_config(cfg);
        let footer_y = self.h - FOOTER_H;
        let tile_w = (self.w - 24.0 - TILE_GAP * 2.0) / 3.0;
        let mut y = CONTENT_TOP_Y;

        // Row 1: Wi-Fi (split), Bluetooth (split), Night light (toggle)
        let wifi_cap = if qc.wifi_on {
            qc.wifi_ssid
                .as_deref()
                .unwrap_or("Not connected")
                .to_string()
        } else {
            "Wi-Fi".to_string()
        };
        let bt_cap = if qc.bt_on {
            qc.bt_connected_name
                .as_deref()
                .unwrap_or("Bluetooth")
                .to_string()
        } else {
            "Bluetooth".to_string()
        };

        self.draw_split_tile(
            cfg,
            12.0,
            y,
            tile_w,
            qc.wifi_on,
            0,
            &wifi_cap,
            HitAction::ToggleWifi,
            HitAction::OpenWifiPicker,
        );
        self.draw_split_tile(
            cfg,
            12.0 + tile_w + TILE_GAP,
            y,
            tile_w,
            qc.bt_on,
            1,
            &bt_cap,
            HitAction::ToggleBluetooth,
            HitAction::OpenBluetoothPicker,
        );
        self.draw_single_tile(
            cfg,
            12.0 + (tile_w + TILE_GAP) * 2.0,
            y,
            tile_w,
            qc.night_light,
            true,
            false,
            2,
            "Night light",
            false,
            HitAction::ToggleNightLight,
        );
        y += TILE_ROW_STRIDE;

        // Row 2: Energy saver (toggle), Live captions (action), Accessibility (shortcut)
        self.draw_single_tile(
            cfg,
            12.0,
            y,
            tile_w,
            qc.energy_saver,
            false,
            true,
            3,
            "Energy saver",
            false,
            HitAction::ToggleEnergySaver,
        );
        self.draw_single_tile(
            cfg,
            12.0 + tile_w + TILE_GAP,
            y,
            tile_w,
            false,
            false,
            false,
            4,
            "Live captions",
            false,
            HitAction::TriggerLiveCaptions,
        );
        self.draw_single_tile(
            cfg,
            12.0 + (tile_w + TILE_GAP) * 2.0,
            y,
            tile_w,
            false,
            false,
            false,
            5,
            "Accessibility",
            true,
            HitAction::OpenAccessibilitySettings,
        );
        y += TILE_ROW_STRIDE + 4.0;

        let bri_supported = brightness_pct.is_some();
        let bri_pct_txt = brightness_pct
            .map(|p| format!("{p}%"))
            .unwrap_or_else(|| "N/A".to_string());
        let bri_level = brightness_pct.map(|p| f32::from(p) / 100.0).unwrap_or(0.0);

        let def_out = self
            .outputs
            .iter()
            .find(|d| d.is_default)
            .map(|d| d.name.clone())
            .unwrap_or_else(|| "Default Output".to_string());
        let out_pct_txt = if state.muted {
            "Mute".to_string()
        } else {
            format!("{}%", (state.volume * 100.0).round() as i32)
        };

        let def_in = self
            .inputs
            .iter()
            .find(|d| d.is_default)
            .map(|d| d.name.clone())
            .unwrap_or_else(|| "No Microphone".to_string());
        let mic_level = if state.has_mic { state.mic_volume } else { 0.0 };
        let mic_muted = state.mic_muted || !state.has_mic;
        let mic_pct_txt = if mic_muted {
            "Mute".to_string()
        } else {
            format!("{}%", (mic_level * 100.0).round() as i32)
        };

        if cfg.is_liquid_glass() {
            // 3 individual floating glass capsules (16px radius, 6px gap)
            let cap_h = 50.0;
            let cap_gap = 6.0;
            let cap_w = self.w - 24.0;
            let inner_x = 22.0;
            let inner_w = self.w - 44.0;
            let slider_rows = [
                ("DISPLAY", "Brightness", bri_pct_txt.as_str(), bri_level, !bri_supported, 0u8, DragTarget::Brightness),
                ("OUTPUT", def_out.as_str(), out_pct_txt.as_str(), state.volume, state.muted, 1u8, DragTarget::Output),
                ("INPUT", def_in.as_str(), mic_pct_txt.as_str(), mic_level, mic_muted, 2u8, DragTarget::Mic),
            ];
            for (i, (sec_lbl, sub_lbl, pct_lbl, val, muted_flag, icon_k, drag_t)) in
                slider_rows.into_iter().enumerate()
            {
                let row_y = y + i as f32 * (cap_h + cap_gap);
                let cap_r = rect_f(12.0, row_y, cap_w, cap_h);
                let track_hint = rect_f(inner_x, row_y + 18.0, inner_w, SLIDER_CAPSULE_H);
                let cap_hov = self.dragging == Some(drag_t)
                    || self.is_hovered(cap_r)
                    || self.is_hovered(track_hint);
                self.surface.draw_themed_card(cfg, cap_r, 16.0, cap_hov);
                self.draw_capsule_slider_section(
                    cfg,
                    inner_x,
                    row_y + 3.0,
                    inner_w,
                    sec_lbl,
                    sub_lbl,
                    pct_lbl,
                    val,
                    muted_flag,
                    icon_k,
                    drag_t,
                );
            }
            y += cap_h * 3.0 + cap_gap * 2.0 + 10.0;
        } else {
            // Cohesive Frosted Bento Card for Display, Output, and Input capsule sliders
            let card_h = SLIDER_CARD_PAD_Y * 2.0 + SLIDER_ROW_STRIDE * 3.0 - 10.0;
            let card_r = rect_f(12.0, y, self.w - 24.0, card_h);
            self.surface
                .fill_rounded_rect(card_r, 12.0, (1.0, 1.0, 1.0, 0.045));
            self.surface
                .stroke_rounded_rect(card_r, 12.0, 1.0, (1.0, 1.0, 1.0, 0.08));

            let mut sy = y + SLIDER_CARD_PAD_Y;
            let inner_x = 22.0;
            let inner_w = self.w - 44.0;

            self.draw_capsule_slider_section(
                cfg,
                inner_x,
                sy,
                inner_w,
                "DISPLAY",
                "Brightness",
                &bri_pct_txt,
                bri_level,
                !bri_supported,
                0,
                DragTarget::Brightness,
            );
            sy += SLIDER_ROW_STRIDE;

            self.draw_capsule_slider_section(
                cfg,
                inner_x,
                sy,
                inner_w,
                "OUTPUT",
                &def_out,
                &out_pct_txt,
                state.volume,
                state.muted,
                1,
                DragTarget::Output,
            );
            sy += SLIDER_ROW_STRIDE;

            self.draw_capsule_slider_section(
                cfg,
                inner_x,
                sy,
                inner_w,
                "INPUT",
                &def_in,
                &mic_pct_txt,
                mic_level,
                mic_muted,
                2,
                DragTarget::Mic,
            );

            y += card_h + 10.0;
        }

        // Per-App Volume Mixer (strictly bounded above footer_y - 8.0)
        self.surface.draw_text_themed(
            cfg,
            "APP VOLUME MIXER",
            &self.fmt_sec,
            rect_f(16.0, y, 160.0, 15.0),
            if tokens.is_liquid {
                tokens.text_secondary
            } else {
                (0.65, 0.70, 0.78, 0.9)
            },
        );
        y += 20.0;

        let max_bottom = footer_y - 8.0;
        if self.sessions.is_empty() {
            if y + 20.0 <= max_bottom {
                self.surface.draw_text_themed(
                    cfg,
                    "No active audio apps right now",
                    &self.fmt_sub,
                    rect_f(16.0, y + 6.0, self.w - 32.0, 20.0),
                    tokens.text_muted,
                );
            }
            return;
        }

        for idx in 0..self.sessions.len() {
            if y + APP_ROW_H > max_bottom {
                break;
            }
            let (id, name, vol, muted) = {
                let s = &self.sessions[idx];
                (s.id.clone(), s.name.clone(), s.volume, s.muted)
            };

            let row_bg = rect_f(12.0, y, self.w - 24.0, APP_ROW_H);
            if tokens.is_liquid {
                let row_hov = self.is_hovered(row_bg);
                self.surface.draw_themed_card(cfg, row_bg, 12.0, row_hov);
            } else {
                self.surface
                    .fill_rounded_rect(row_bg, 11.0, (1.0, 1.0, 1.0, 0.05));
                self.surface
                    .stroke_rounded_rect(row_bg, 11.0, 0.8, (1.0, 1.0, 1.0, 0.07));
            }

            let icon_r = rect_f(row_bg.left + 9.0, row_bg.top + 9.0, 26.0, 26.0);
            if let Some(bmp) = self.gpu_icons.get(&id) {
                self.surface
                    .draw_bitmap(bmp, icon_r, if muted { 0.42 } else { 1.0 });
            } else {
                self.surface
                    .fill_rounded_rect(icon_r, 7.0, (1.0, 1.0, 1.0, 0.12));
                self.surface.draw_text_themed(
                    cfg,
                    &name.chars().next().unwrap_or('A').to_string(),
                    &self.fmt_tab,
                    icon_r,
                    tokens.text_primary,
                );
            }
            self.hits.push((icon_r, HitAction::ToggleAppMute(idx)));

            self.surface.draw_text_themed(
                cfg,
                &name,
                &self.fmt_name,
                rect_f(row_bg.left + 43.0, row_bg.top + 4.0, 196.0, 17.0),
                if muted {
                    tokens.text_muted
                } else {
                    tokens.text_primary
                },
            );
            let pct_txt = if muted {
                "Muted".to_string()
            } else {
                format!("{}%", (vol * 100.0).round() as i32)
            };
            self.surface.draw_text_themed(
                cfg,
                &pct_txt,
                &self.fmt_pct,
                rect_f(row_bg.right - 56.0, row_bg.top + 4.0, 46.0, 17.0),
                if muted {
                    (0.95, 0.45, 0.45, 1.0)
                } else {
                    tokens.text_secondary
                },
            );

            let track = rect_f(
                row_bg.left + 43.0,
                row_bg.top + 23.0,
                row_bg.right - row_bg.left - 55.0,
                APP_CAPSULE_H,
            );
            self.draw_compact_capsule_slider(cfg, track, vol, muted, DragTarget::App(idx));

            y += APP_ROW_STRIDE;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_split_tile(
        &mut self,
        cfg: &AppConfig,
        x: f32,
        y: f32,
        w: f32,
        active: bool,
        icon_kind: u8,
        caption: &str,
        left_act: HitAction,
        right_act: HitAction,
    ) {
        let box_r = rect_f(x, y, w, TILE_BOX_H);
        let split_x = x + (w * 0.65).round();
        let left_r = rect_f(x, y, split_x - x, TILE_BOX_H);
        let right_r = rect_f(split_x, y, x + w - split_x, TILE_BOX_H);
        let hov_l = self.is_hovered(left_r);
        let hov_r = self.is_hovered(right_r);
        let hov_any = hov_l || hov_r;
        let is_liquid = cfg.is_liquid_glass();

        let tile_key = if icon_kind == 0 {
            "tile_wifi"
        } else {
            "tile_bt"
        };
        let target = if active { 1.0 } else { 0.0 };
        let anim = self
            .toggle_anims
            .entry(tile_key)
            .or_insert_with(|| ToggleAnimState {
                pos: Spring::liquid_thumb(target),
                morph: Spring::liquid_morph(0.0),
            });
        if (anim.pos.target - target).abs() > 0.5 {
            anim.morph.target = 1.0;
        }
        anim.pos.target = target;
        let t = anim.pos.value.clamp(0.0, 1.0);
        let morph = anim.morph.value.clamp(0.0, 1.0);

        if is_liquid {
            if t < 0.99 {
                self.surface.draw_themed_card(cfg, box_r, 19.0, hov_any);
            }
            if t > 0.01 {
                self.surface.fill_rounded_rect(
                    box_r,
                    19.0,
                    (0.18, 0.54, 0.94, (if hov_any { 0.90 } else { 0.82 }) * t),
                );
                self.surface.stroke_lg_rim(box_r, 19.0, 1.25, 0.6, t);
            }
        } else {
            let off_fill = if hov_any {
                (1.0, 1.0, 1.0, 0.12)
            } else {
                (1.0, 1.0, 1.0, 0.065)
            };
            let on_fill = if hov_any {
                (0.28, 0.72, 1.0, 0.96)
            } else {
                (0.24, 0.68, 0.98, 0.92)
            };
            self.surface
                .fill_rounded_rect(box_r, 12.0, lerp_rgba(off_fill, on_fill, t));
            self.surface.stroke_rounded_rect(
                box_r,
                12.0,
                0.9,
                (1.0, 1.0, 1.0, 0.10 + 0.16 * t + 0.12 * morph),
            );
            // Subtle top-edge glass sheen
            self.surface.draw_line(
                x + 10.0,
                y + 1.0,
                x + w - 10.0,
                y + 1.0,
                0.9,
                (1.0, 1.0, 1.0, 0.14 + 0.20 * t),
            );
        }
        if morph > 0.02 {
            let r = if is_liquid { 19.0 } else { 12.0 };
            self.surface.draw_liquid_droplet(
                cfg,
                LiquidDropletParams {
                    rect: box_r,
                    radius: r,
                    opacity: morph * 0.55,
                    accent_rgb: (0.45, 0.82, 1.0),
                    accent_strength: 0.65,
                    sheer_center: 1.0,
                },
            );
        }

        let ink = if is_liquid {
            (1.0, 1.0, 1.0, 0.98)
        } else if active {
            (0.05, 0.08, 0.12, 0.98)
        } else {
            (0.94, 0.96, 1.0, 0.96)
        };
        let div_col = if is_liquid {
            (1.0, 1.0, 1.0, if active { 0.28 } else { 0.18 })
        } else if active {
            (0.05, 0.08, 0.12, 0.20)
        } else {
            (1.0, 1.0, 1.0, 0.12)
        };
        self.surface.draw_line(
            split_x,
            y + 7.0,
            split_x,
            y + TILE_BOX_H - 7.0,
            1.0,
            div_col,
        );

        let icx = x + (split_x - x) * 0.5;
        let icy = y + TILE_BOX_H * 0.5;
        self.draw_tile_icon(icx, icy, icon_kind, ink);

        // Right chevron '>'
        let chx = split_x + (x + w - split_x) * 0.5 - 1.5;
        self.surface
            .draw_line(chx, icy - 4.0, chx + 4.0, icy, 1.45, ink);
        self.surface
            .draw_line(chx + 4.0, icy, chx, icy + 4.0, 1.45, ink);

        let cap_col = if is_liquid {
            (1.0, 1.0, 1.0, 0.96)
        } else {
            (0.86, 0.90, 0.96, 0.94)
        };
        self.surface.draw_text_themed(
            cfg,
            caption,
            &self.fmt_cap,
            rect_f(x + 2.0, y + TILE_BOX_H + TILE_CAP_GAP, w - 4.0, TILE_CAP_H),
            cap_col,
        );

        self.hits.push((left_r, left_act));
        self.hits.push((right_r, right_act));
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_single_tile(
        &mut self,
        cfg: &AppConfig,
        x: f32,
        y: f32,
        w: f32,
        active: bool,
        warm_amber: bool,
        emerald: bool,
        icon_kind: u8,
        caption: &str,
        show_chevron: bool,
        act: HitAction,
    ) {
        let box_r = rect_f(x, y, w, TILE_BOX_H);
        let hov = self.is_hovered(box_r);
        let is_liquid = cfg.is_liquid_glass();

        let tile_key = match icon_kind {
            2 => "tile_night",
            3 => "tile_energy",
            4 => "tile_captions",
            _ => "tile_access",
        };
        let target = if active { 1.0 } else { 0.0 };
        let anim = self
            .toggle_anims
            .entry(tile_key)
            .or_insert_with(|| ToggleAnimState {
                pos: Spring::liquid_thumb(target),
                morph: Spring::liquid_morph(0.0),
            });
        if (anim.pos.target - target).abs() > 0.5 {
            anim.morph.target = 1.0;
        }
        anim.pos.target = target;
        let t = anim.pos.value.clamp(0.0, 1.0);
        let morph = anim.morph.value.clamp(0.0, 1.0);

        let accent_rgb = if warm_amber {
            (0.98, 0.72, 0.28)
        } else if emerald {
            (0.30, 0.82, 0.56)
        } else {
            (0.45, 0.82, 1.0)
        };

        if is_liquid {
            if t < 0.99 {
                self.surface.draw_themed_card(cfg, box_r, 19.0, hov);
            }
            if t > 0.01 {
                let on_fill = if warm_amber {
                    (0.92, 0.62, 0.18, (if hov { 0.90 } else { 0.82 }) * t)
                } else if emerald {
                    (0.20, 0.72, 0.48, (if hov { 0.90 } else { 0.82 }) * t)
                } else {
                    (0.18, 0.54, 0.94, (if hov { 0.90 } else { 0.82 }) * t)
                };
                self.surface.fill_rounded_rect(box_r, 19.0, on_fill);
                self.surface.stroke_lg_rim(box_r, 19.0, 1.25, 0.6, t);
            }
        } else {
            let off_fill = if hov {
                (1.0, 1.0, 1.0, 0.12)
            } else {
                (1.0, 1.0, 1.0, 0.065)
            };
            let on_fill = if warm_amber {
                if hov {
                    (0.99, 0.76, 0.32, 0.96)
                } else {
                    (0.96, 0.72, 0.26, 0.92)
                }
            } else if emerald {
                if hov {
                    (0.32, 0.84, 0.58, 0.96)
                } else {
                    (0.28, 0.80, 0.54, 0.92)
                }
            } else if hov {
                (0.28, 0.72, 1.0, 0.96)
            } else {
                (0.24, 0.68, 0.98, 0.92)
            };
            self.surface
                .fill_rounded_rect(box_r, 12.0, lerp_rgba(off_fill, on_fill, t));
            self.surface.stroke_rounded_rect(
                box_r,
                12.0,
                0.9,
                (1.0, 1.0, 1.0, 0.10 + 0.16 * t + 0.12 * morph),
            );
            // Subtle top-edge glass sheen
            self.surface.draw_line(
                x + 10.0,
                y + 1.0,
                x + w - 10.0,
                y + 1.0,
                0.9,
                (1.0, 1.0, 1.0, 0.14 + 0.20 * t),
            );
        }
        if morph > 0.02 {
            let r = if is_liquid { 19.0 } else { 12.0 };
            self.surface.draw_liquid_droplet(
                cfg,
                LiquidDropletParams {
                    rect: box_r,
                    radius: r,
                    opacity: morph * 0.55,
                    accent_rgb,
                    accent_strength: 0.70,
                    sheer_center: 1.0,
                },
            );
        }

        let ink = if is_liquid {
            (1.0, 1.0, 1.0, 0.98)
        } else if active {
            (0.05, 0.08, 0.12, 0.98)
        } else {
            (0.94, 0.96, 1.0, 0.96)
        };

        let icx = if show_chevron {
            x + w * 0.5 - 7.0
        } else {
            x + w * 0.5
        };
        let icy = y + TILE_BOX_H * 0.5;
        self.draw_tile_icon(icx, icy, icon_kind, ink);

        if show_chevron {
            let chx = icx + 15.0;
            self.surface
                .draw_line(chx, icy - 3.6, chx + 3.6, icy, 1.4, ink);
            self.surface
                .draw_line(chx + 3.6, icy, chx, icy + 3.6, 1.4, ink);
        }

        let cap_col = if is_liquid {
            (1.0, 1.0, 1.0, 0.96)
        } else {
            (0.86, 0.90, 0.96, 0.94)
        };
        self.surface.draw_text_themed(
            cfg,
            caption,
            &self.fmt_cap,
            rect_f(x + 2.0, y + TILE_BOX_H + TILE_CAP_GAP, w - 4.0, TILE_CAP_H),
            cap_col,
        );

        self.hits.push((box_r, act));
    }

    fn draw_tile_icon(&self, icx: f32, icy: f32, kind: u8, col: (f32, f32, f32, f32)) {
        match kind {
            0 => {
                // Wi-Fi concentric arcs + dot
                self.surface
                    .draw_arc(icx, icy + 5.0, 9.0, -135.0, 90.0, 1.45, col);
                self.surface
                    .draw_arc(icx, icy + 5.0, 5.6, -135.0, 90.0, 1.45, col);
                self.surface.fill_ellipse(icx, icy + 5.0, 1.4, 1.4, col);
            }
            1 => {
                // Bluetooth rune
                self.surface
                    .draw_line(icx, icy - 6.5, icx, icy + 6.5, 1.4, col);
                self.surface
                    .draw_line(icx, icy - 6.5, icx + 3.8, icy - 2.8, 1.4, col);
                self.surface
                    .draw_line(icx + 3.8, icy - 2.8, icx - 3.4, icy + 3.2, 1.4, col);
                self.surface
                    .draw_line(icx, icy + 6.5, icx + 3.8, icy + 2.8, 1.4, col);
                self.surface
                    .draw_line(icx + 3.8, icy + 2.8, icx - 3.4, icy - 3.2, 1.4, col);
            }
            2 => {
                // Night light: warm crescent / half-moon + small rays
                self.surface
                    .draw_arc(icx - 1.0, icy, 6.2, 42.0, 276.0, 1.5, col);
                self.surface
                    .draw_arc(icx + 2.6, icy - 1.4, 4.4, 70.0, 190.0, 1.35, col);
            }
            3 => {
                // Energy saver: battery outline + leaf stem
                self.surface.stroke_rounded_rect(
                    rect_f(icx - 7.5, icy - 4.5, 13.5, 9.0),
                    2.2,
                    1.35,
                    col,
                );
                self.surface
                    .fill_rounded_rect(rect_f(icx + 6.5, icy - 2.0, 1.8, 4.0), 0.9, col);
                // Inner leaf diagonal
                self.surface
                    .draw_line(icx - 3.5, icy + 1.8, icx + 2.5, icy - 2.0, 1.35, col);
                self.surface
                    .draw_line(icx - 0.5, icy + 1.5, icx + 2.5, icy - 2.0, 1.35, col);
            }
            4 => {
                // Live captions: subtitle rounded box + 2 caption lines
                self.surface.stroke_rounded_rect(
                    rect_f(icx - 7.5, icy - 5.5, 15.0, 11.0),
                    2.5,
                    1.35,
                    col,
                );
                self.surface
                    .draw_line(icx - 4.5, icy - 1.5, icx + 1.0, icy - 1.5, 1.35, col);
                self.surface
                    .draw_line(icx + 2.8, icy - 1.5, icx + 4.8, icy - 1.5, 1.35, col);
                self.surface
                    .draw_line(icx - 4.5, icy + 2.0, icx - 1.5, icy + 2.0, 1.35, col);
                self.surface
                    .draw_line(icx + 0.5, icy + 2.0, icx + 4.8, icy + 2.0, 1.35, col);
            }
            _ => {
                // Accessibility: human figure inside ring
                self.surface.stroke_ellipse(icx, icy, 7.2, 7.2, 1.3, col);
                self.surface.fill_ellipse(icx, icy - 3.1, 1.35, 1.35, col);
                self.surface
                    .draw_line(icx - 3.6, icy - 0.8, icx + 3.6, icy - 0.8, 1.3, col);
                self.surface
                    .draw_line(icx, icy - 0.8, icx, icy + 2.2, 1.3, col);
                self.surface
                    .draw_line(icx, icy + 2.2, icx - 2.4, icy + 4.6, 1.3, col);
                self.surface
                    .draw_line(icx, icy + 2.2, icx + 2.4, icy + 4.6, 1.3, col);
            }
        }
    }

    fn draw_wifi_picker(&mut self, cfg: &AppConfig, qc: &QuickControlsSnapshot) {
        let tokens = ThemeTokens::from_config(cfg);
        let footer_y = self.h - FOOTER_H;
        let max_bottom = footer_y - 8.0;
        let mut y = CONTENT_TOP_Y;

        if let Some(ref ssid) = qc.wifi_connecting_ssid {
            let banner = rect_f(12.0, y, self.w - 24.0, 24.0);
            self.surface
                .fill_rounded_rect(banner, 8.0, (0.26, 0.70, 0.98, 0.20));
            self.surface.draw_text_themed(
                cfg,
                &format!("Connecting to {ssid}..."),
                &self.fmt_sub,
                rect_f(banner.left + 10.0, banner.top + 3.0, banner.right - banner.left - 20.0, 18.0),
                (0.84, 0.94, 1.0, 0.98),
            );
            y += 30.0;
        } else if let Some(ref note) = qc.status_note {
            let banner = rect_f(12.0, y, self.w - 24.0, 24.0);
            self.surface
                .fill_rounded_rect(banner, 8.0, (1.0, 1.0, 1.0, 0.08));
            self.surface.draw_text_themed(
                cfg,
                note,
                &self.fmt_sub,
                rect_f(banner.left + 10.0, banner.top + 3.0, banner.right - banner.left - 20.0, 18.0),
                tokens.text_secondary,
            );
            y += 30.0;
        }

        if !qc.wifi_on {
            let empty_y = y + 36.0;
            self.surface.draw_text_themed(
                cfg,
                "Wi-Fi is turned off",
                &self.fmt_name,
                rect_f(24.0, empty_y, self.w - 48.0, 20.0),
                tokens.text_secondary,
            );
            let btn = rect_f(24.0, empty_y + 28.0, 136.0, 32.0);
            let hov = self.is_hovered(btn);
            self.surface.fill_rounded_rect(
                btn,
                10.0,
                if hov {
                    (0.30, 0.74, 1.0, 0.94)
                } else {
                    (0.26, 0.70, 0.98, 0.88)
                },
            );
            self.surface.draw_text(
                "Turn On Wi-Fi",
                &self.fmt_tab,
                btn,
                (0.05, 0.08, 0.12, 0.98),
            );
            self.hits.push((btn, HitAction::ToggleWifi));
            return;
        }

        if let Some(prompt) = self.wifi_password_prompt.as_ref() {
            let ssid = prompt.ssid.clone();
            let mut display_text = prompt.display_text();
            let is_empty = prompt.password.is_empty();
            let show_password = prompt.show_password;
            let can_submit = prompt.can_submit();

            let card = rect_f(12.0, y, self.w - 24.0, WIFI_PASSWORD_CARD_H);
            self.surface
                .fill_rounded_rect(card, 12.0, (0.10, 0.11, 0.14, 0.88));
            self.surface
                .stroke_rounded_rect(card, 12.0, 1.0, (1.0, 1.0, 1.0, 0.12));

            self.surface.draw_text(
                &format!("Join {ssid}"),
                &self.fmt_name,
                rect_f(card.left + 12.0, card.top + 9.0, card.right - card.left - 24.0, 20.0),
                (0.96, 0.97, 1.0, 1.0),
            );

            let input_r = rect_f(
                card.left + 10.0,
                card.top + 35.0,
                card.right - card.left - 20.0,
                32.0,
            );
            self.surface
                .fill_rounded_rect(input_r, 8.0, (0.06, 0.07, 0.09, 0.92));
            self.surface
                .stroke_rounded_rect(input_r, 8.0, 1.0, (0.89, 0.90, 0.92, 0.36));

            let eye_r = rect_f(input_r.right - 30.0, input_r.top + 2.0, 28.0, 28.0);
            if self.is_hovered(eye_r) {
                self.surface
                    .fill_rounded_rect(eye_r, 6.0, (1.0, 1.0, 1.0, 0.10));
            }
            let ecx = (eye_r.left + eye_r.right) * 0.5;
            let ecy = (eye_r.top + eye_r.bottom) * 0.5;
            let ecol = (0.86, 0.90, 0.96, 0.92);
            self.surface
                .draw_arc(ecx, ecy + 3.0, 7.5, -135.0, 90.0, 1.3, ecol);
            self.surface
                .draw_arc(ecx, ecy - 3.0, 7.5, 45.0, 90.0, 1.3, ecol);
            self.surface.fill_ellipse(ecx, ecy, 2.0, 2.0, ecol);
            if !show_password {
                self.surface
                    .draw_line(ecx - 6.0, ecy + 5.0, ecx + 6.0, ecy - 5.0, 1.35, ecol);
            }
            self.hits.push((eye_r, HitAction::TogglePasswordVisibility));

            let text_r = rect_f(
                input_r.left + 10.0,
                input_r.top + 6.0,
                input_r.right - input_r.left - 44.0,
                20.0,
            );
            let caret_visible = (self.caret_epoch.elapsed().as_millis() / 530) % 2 == 0;
            if is_empty {
                self.surface.draw_text(
                    "Enter network password",
                    &self.fmt_sub,
                    rect_f(text_r.left, input_r.top + 7.5, text_r.right - text_r.left, 18.0),
                    (0.58, 0.62, 0.70, 0.85),
                );
                if caret_visible {
                    self.surface.draw_line(
                        text_r.left + 1.0,
                        input_r.top + 7.5,
                        text_r.left + 1.0,
                        input_r.bottom - 7.5,
                        1.5,
                        (0.96, 0.97, 1.0, 1.0),
                    );
                }
            } else {
                let text_w_avail = (text_r.right - text_r.left - 4.0).max(20.0);
                let (mut shown, measured_w) = fit_password_tail(&display_text, text_w_avail, |s| {
                    measure_text_width(&self.dwrite, &self.fmt_name, s)
                        .unwrap_or_else(|| s.chars().count() as f32 * 7.2)
                });
                self.surface.draw_text_sensitive(
                    &shown,
                    &self.fmt_name,
                    text_r,
                    (0.96, 0.97, 1.0, 1.0),
                );
                wipe_password(&mut shown);
                if caret_visible {
                    let caret_x =
                        (text_r.left + measured_w.max(0.0) + 1.5).min(text_r.right - 1.5);
                    self.surface.draw_line(
                        caret_x,
                        input_r.top + 7.5,
                        caret_x,
                        input_r.bottom - 7.5,
                        1.5,
                        (0.96, 0.97, 1.0, 1.0),
                    );
                }
            }

            let btn_y = card.top + 77.0;
            let connect_r = rect_f(card.right - 102.0, btn_y, 92.0, 28.0);
            let cancel_r = rect_f(connect_r.left - 90.0, btn_y, 82.0, 28.0);

            let cancel_hov = self.is_hovered(cancel_r);
            self.surface.fill_rounded_rect(
                cancel_r,
                8.0,
                if cancel_hov {
                    (1.0, 1.0, 1.0, 0.14)
                } else {
                    (1.0, 1.0, 1.0, 0.08)
                },
            );
            self.surface
                .stroke_rounded_rect(cancel_r, 8.0, 1.0, (1.0, 1.0, 1.0, 0.14));
            self.surface.draw_text(
                "Cancel",
                &self.fmt_tab,
                cancel_r,
                (0.90, 0.92, 0.96, 0.96),
            );
            self.hits.push((cancel_r, HitAction::CancelWifiPassword));

            let connect_hov = can_submit && self.is_hovered(connect_r);
            let (conn_bg, conn_fg) = if can_submit {
                (
                    if connect_hov {
                        (0.97, 0.98, 1.0, 1.0)
                    } else {
                        (0.89, 0.90, 0.93, 0.96)
                    },
                    (0.07, 0.08, 0.11, 0.98),
                )
            } else {
                ((1.0, 1.0, 1.0, 0.05), (0.62, 0.66, 0.74, 0.50))
            };
            self.surface.fill_rounded_rect(connect_r, 8.0, conn_bg);
            self.surface
                .draw_text("Connect", &self.fmt_tab, connect_r, conn_fg);
            if can_submit {
                self.hits.push((connect_r, HitAction::SubmitWifiPassword));
            }

            y += WIFI_PASSWORD_CARD_H + 8.0;
            wipe_password(&mut display_text);
        }

        if qc.wifi_networks.is_empty() {
            self.surface.draw_text(
                if qc.wifi_scanning {
                    "Scanning for nearby Wi-Fi networks…"
                } else {
                    "No Wi-Fi networks found"
                },
                &self.fmt_sub,
                rect_f(16.0, y + 14.0, self.w - 32.0, 20.0),
                (0.72, 0.76, 0.84, 0.92),
            );
            return;
        }

        for net in &qc.wifi_networks {
            if y + WIFI_ROW_H > max_bottom {
                break;
            }
            let r = rect_f(12.0, y, self.w - 24.0, WIFI_ROW_H);
            let hov = self.is_hovered(r);
            if tokens.is_liquid && !net.connected {
                self.surface.draw_themed_card(cfg, r, 12.0, hov);
            } else {
                let bg = if net.connected {
                    if hov {
                        (0.26, 0.70, 0.98, 0.24)
                    } else {
                        (0.26, 0.70, 0.98, 0.18)
                    }
                } else if hov {
                    (1.0, 1.0, 1.0, 0.10)
                } else {
                    (1.0, 1.0, 1.0, 0.05)
                };
                self.surface.fill_rounded_rect(r, 10.0, bg);
                if net.connected {
                    self.surface
                        .stroke_rounded_rect(r, 10.0, 0.9, (0.26, 0.70, 0.98, 0.55));
                }
            }

            // Signal strength arcs (1-3 arcs by signal_pct)
            let icx = r.left + 20.0;
            let icy = r.top + WIFI_ROW_H * 0.5 + 5.0;
            let active_col = if net.connected {
                (0.45, 0.82, 1.0, 1.0)
            } else {
                (0.92, 0.95, 1.0, 0.95)
            };
            let dim_col = (1.0, 1.0, 1.0, 0.22);
            self.surface.fill_ellipse(icx, icy, 1.3, 1.3, active_col);
            self.surface.draw_arc(
                icx,
                icy,
                4.8,
                -135.0,
                90.0,
                1.35,
                if net.signal_pct >= 25 { active_col } else { dim_col },
            );
            self.surface.draw_arc(
                icx,
                icy,
                8.2,
                -135.0,
                90.0,
                1.35,
                if net.signal_pct >= 55 { active_col } else { dim_col },
            );
            self.surface.draw_arc(
                icx,
                icy,
                11.6,
                -135.0,
                90.0,
                1.35,
                if net.signal_pct >= 80 { active_col } else { dim_col },
            );

            // Small lock icon if secured
            if net.secured {
                let lx = r.right - 22.0;
                let ly = r.top + 16.0;
                let lcol = (0.76, 0.80, 0.88, 0.85);
                self.surface
                    .draw_arc(lx, ly - 1.5, 2.6, -180.0, 180.0, 1.15, lcol);
                self.surface
                    .fill_rounded_rect(rect_f(lx - 3.5, ly - 0.5, 7.0, 5.5), 1.2, lcol);
            }

            let text_w = r.right - r.left - if net.secured { 74.0 } else { 52.0 };
            self.surface.draw_text(
                &net.ssid,
                &self.fmt_name,
                rect_f(r.left + 40.0, r.top + 5.0, text_w, 18.0),
                (0.96, 0.97, 1.0, 1.0),
            );

            let (sub_txt, sub_col) = if net.connected {
                ("Connected · Click to disconnect", (0.45, 0.82, 1.0, 0.98))
            } else if net.has_profile {
                ("Saved · Click to connect", (0.72, 0.76, 0.84, 0.92))
            } else if net.security == WifiSecurity::Open {
                ("Open · Click to connect", (0.72, 0.76, 0.84, 0.92))
            } else if net.security == WifiSecurity::Enterprise {
                ("Enterprise · Click to connect", (0.64, 0.68, 0.76, 0.85))
            } else {
                ("Secured · Click to enter password", (0.64, 0.68, 0.76, 0.85))
            };
            self.surface.draw_text(
                sub_txt,
                &self.fmt_sub,
                rect_f(r.left + 40.0, r.top + 24.0, text_w, 16.0),
                sub_col,
            );

            self.hits.push((
                r,
                if net.connected {
                    HitAction::DisconnectWifi {
                        interface_guid: net.interface_guid,
                        raw_ssid: net.raw_ssid.clone(),
                    }
                } else {
                    HitAction::ConnectWifi {
                        interface_guid: net.interface_guid,
                        raw_ssid: net.raw_ssid.clone(),
                        ssid: net.ssid.clone(),
                        profile_name: net.profile_name.clone(),
                        has_profile: net.has_profile,
                        security: net.security,
                    }
                },
            ));
            y += WIFI_ROW_STRIDE;
        }
    }

    fn draw_bluetooth_picker(&mut self, cfg: &AppConfig, qc: &QuickControlsSnapshot) {
        let tokens = ThemeTokens::from_config(cfg);
        let footer_y = self.h - FOOTER_H;
        let max_bottom = footer_y - 8.0;
        let mut y = CONTENT_TOP_Y;

        if !qc.bt_on {
            let empty_y = y + 36.0;
            self.surface.draw_text_themed(
                cfg,
                "Bluetooth is turned off",
                &self.fmt_name,
                rect_f(24.0, empty_y, self.w - 48.0, 20.0),
                tokens.text_secondary,
            );
            let btn = rect_f(24.0, empty_y + 28.0, 158.0, 32.0);
            let hov = self.is_hovered(btn);
            self.surface.fill_rounded_rect(
                btn,
                10.0,
                if hov {
                    (0.30, 0.74, 1.0, 0.94)
                } else {
                    (0.26, 0.70, 0.98, 0.88)
                },
            );
            self.surface.draw_text(
                "Turn On Bluetooth",
                &self.fmt_tab,
                btn,
                (0.05, 0.08, 0.12, 0.98),
            );
            self.hits.push((btn, HitAction::ToggleBluetooth));
            return;
        }

        if qc.bt_devices.is_empty() {
            self.surface.draw_text(
                "No paired Bluetooth devices",
                &self.fmt_sub,
                rect_f(16.0, y + 14.0, self.w - 32.0, 20.0),
                (0.72, 0.76, 0.84, 0.92),
            );
            return;
        }

        for dev in &qc.bt_devices {
            if y + BT_ROW_H > max_bottom {
                break;
            }
            let r = rect_f(12.0, y, self.w - 24.0, BT_ROW_H);
            let hov = self.is_hovered(r);
            if tokens.is_liquid && !dev.connected {
                self.surface.draw_themed_card(cfg, r, 12.0, hov);
            } else {
                let bg = if dev.connected {
                    if hov {
                        (0.26, 0.70, 0.98, 0.24)
                    } else {
                        (0.26, 0.70, 0.98, 0.17)
                    }
                } else if hov {
                    (1.0, 1.0, 1.0, 0.10)
                } else {
                    (1.0, 1.0, 1.0, 0.05)
                };
                self.surface.fill_rounded_rect(r, 10.0, bg);
                if dev.connected {
                    self.surface
                        .stroke_rounded_rect(r, 10.0, 0.9, (0.26, 0.70, 0.98, 0.55));
                }
            }

            let icx = r.left + 20.0;
            let icy = r.top + BT_ROW_H * 0.5;
            let bt_col = if dev.connected {
                (0.45, 0.82, 1.0, 1.0)
            } else {
                (0.88, 0.92, 0.98, 0.92)
            };
            self.draw_tile_icon(icx, icy, 1, bt_col);

            self.surface.draw_text(
                &dev.name,
                &self.fmt_name,
                rect_f(r.left + 38.0, r.top + 4.0, r.right - r.left - 50.0, 18.0),
                (0.96, 0.97, 1.0, 1.0),
            );

            let is_busy = qc.bt_busy_address == Some(dev.address);
            let (sub_txt, sub_col) = if is_busy {
                (
                    if dev.connected {
                        "Disconnecting…"
                    } else {
                        "Connecting…"
                    },
                    (0.45, 0.82, 1.0, 0.98),
                )
            } else if dev.connected {
                ("Connected · Click to disconnect", (0.45, 0.82, 1.0, 0.98))
            } else {
                ("Paired · Click to connect", (0.70, 0.74, 0.82, 0.90))
            };
            self.surface.draw_text(
                sub_txt,
                &self.fmt_sub,
                rect_f(r.left + 38.0, r.top + 22.0, r.right - r.left - 50.0, 16.0),
                sub_col,
            );

            self.hits.push((
                r,
                HitAction::ToggleBluetoothDevice {
                    address: dev.address,
                    connected: dev.connected,
                },
            ));
            y += BT_ROW_STRIDE;
        }
    }

    fn draw_footer(&mut self, cfg: &AppConfig, qc: &QuickControlsSnapshot) {
        let tokens = ThemeTokens::from_config(cfg);
        let footer_y = self.h - FOOTER_H;
        if !tokens.is_liquid {
            self.surface.draw_line(
                14.0,
                footer_y,
                self.w - 14.0,
                footer_y,
                1.0,
                (1.0, 1.0, 1.0, 0.10),
            );
        }

        let btn_y = footer_y + 6.0;
        // Right-side Sound Settings icon + Windows Settings gear
        let gear_r = rect_f(self.w - 42.0, btn_y, 28.0, 28.0);
        let gear_hov = self.is_hovered(gear_r);
        if tokens.is_liquid {
            self.surface.draw_themed_card(cfg, gear_r, 14.0, gear_hov);
        } else if gear_hov {
            self.surface
                .fill_rounded_rect(gear_r, 8.0, (1.0, 1.0, 1.0, 0.11));
        }
        let gcx = gear_r.left + 14.0;
        let gcy = gear_r.top + 14.0;
        let gcol = if tokens.is_liquid {
            (1.0, 1.0, 1.0, 0.98)
        } else {
            (0.86, 0.90, 0.96, 0.95)
        };
        self.surface.stroke_ellipse(gcx, gcy, 4.1, 4.1, 1.45, gcol);
        for i in 0..8 {
            let a = (i as f32 * 45.0).to_radians();
            self.surface.draw_line(
                gcx + 5.2 * a.cos(),
                gcy + 5.2 * a.sin(),
                gcx + 7.2 * a.cos(),
                gcy + 7.2 * a.sin(),
                1.5,
                gcol,
            );
        }
        self.hits.push((gear_r, HitAction::OpenWindowsSettings));

        let snd_r = rect_f(self.w - 76.0, btn_y, 28.0, 28.0);
        let snd_hov = self.is_hovered(snd_r);
        if tokens.is_liquid {
            self.surface.draw_themed_card(cfg, snd_r, 14.0, snd_hov);
        } else if snd_hov {
            self.surface
                .fill_rounded_rect(snd_r, 8.0, (1.0, 1.0, 1.0, 0.11));
        }
        // Compact mixer sliders icon for Sound Settings
        let scx = snd_r.left + 14.0;
        let scy = snd_r.top + 14.0;
        self.surface
            .draw_line(scx - 6.5, scy - 3.5, scx + 6.5, scy - 3.5, 1.35, gcol);
        self.surface
            .fill_ellipse(scx - 2.2, scy - 3.5, 2.0, 2.0, gcol);
        self.surface
            .draw_line(scx - 6.5, scy + 3.5, scx + 6.5, scy + 3.5, 1.35, gcol);
        self.surface
            .fill_ellipse(scx + 2.2, scy + 3.5, 2.0, 2.0, gcol);
        self.hits.push((snd_r, HitAction::OpenSoundSettings));

        if self.tab == AudioTab::Controls && self.page == ControlPage::WifiPicker {
            let link_r = rect_f(12.0, btn_y, self.w - 94.0, 28.0);
            let link_hov = self.is_hovered(link_r);
            if tokens.is_liquid {
                self.surface.draw_themed_card(cfg, link_r, 14.0, link_hov);
            } else if link_hov {
                self.surface
                    .fill_rounded_rect(link_r, 8.0, (1.0, 1.0, 1.0, 0.10));
            }
            self.surface.draw_text_themed(
                cfg,
                "More Wi-Fi Settings  ↗",
                &self.fmt_sub,
                rect_f(link_r.left + 8.0, link_r.top + 4.0, link_r.right - link_r.left - 16.0, 20.0),
                tokens.text_secondary,
            );
            self.hits.push((link_r, HitAction::OpenWifiSettings));
            return;
        }

        if self.tab == AudioTab::Controls && self.page == ControlPage::BluetoothPicker {
            let link_r = rect_f(12.0, btn_y, self.w - 94.0, 28.0);
            let link_hov = self.is_hovered(link_r);
            if tokens.is_liquid {
                self.surface.draw_themed_card(cfg, link_r, 14.0, link_hov);
            } else if link_hov {
                self.surface
                    .fill_rounded_rect(link_r, 8.0, (1.0, 1.0, 1.0, 0.10));
            }
            self.surface.draw_text_themed(
                cfg,
                "Manage Bluetooth Devices  ↗",
                &self.fmt_sub,
                rect_f(link_r.left + 8.0, link_r.top + 4.0, link_r.right - link_r.left - 16.0, 20.0),
                tokens.text_secondary,
            );
            self.hits.push((link_r, HitAction::OpenBluetoothSettings));
            return;
        }

        if let Some(pct) = qc.battery_pct {
            let bat_r = rect_f(12.0, btn_y, 82.0, 28.0);
            let bat_hov = self.is_hovered(bat_r);
            if tokens.is_liquid {
                self.surface.draw_themed_card(cfg, bat_r, 14.0, bat_hov);
            } else if bat_hov {
                self.surface
                    .fill_rounded_rect(bat_r, 8.0, (1.0, 1.0, 1.0, 0.10));
            }
            let bx = bat_r.left + 8.0;
            let by = bat_r.top + 8.5;
            let b_col = if tokens.is_liquid {
                (1.0, 1.0, 1.0, 0.98)
            } else {
                (0.90, 0.93, 0.98, 0.95)
            };
            self.surface
                .stroke_rounded_rect(rect_f(bx, by, 19.0, 11.0), 2.5, 1.2, b_col);
            self.surface
                .fill_rounded_rect(rect_f(bx + 19.5, by + 3.2, 2.0, 4.6), 1.0, b_col);
            let fill_w = (15.0 * (f32::from(pct) / 100.0)).clamp(2.0, 15.0);
            let fill_col = if qc.battery_charging {
                (0.40, 0.88, 0.62, 0.96)
            } else if pct <= 20 {
                (0.95, 0.40, 0.40, 0.96)
            } else {
                (0.94, 0.96, 1.0, 0.94)
            };
            self.surface
                .fill_rounded_rect(rect_f(bx + 2.0, by + 2.0, fill_w, 7.0), 1.2, fill_col);

            if qc.battery_charging {
                let lx = bx + 9.5;
                let ly = by + 5.5;
                let bolt = (0.05, 0.08, 0.12, 0.98);
                self.surface
                    .draw_line(lx + 1.5, ly - 3.5, lx - 1.5, ly + 0.3, 1.3, bolt);
                self.surface
                    .draw_line(lx - 1.5, ly + 0.3, lx + 1.2, ly + 0.3, 1.3, bolt);
                self.surface
                    .draw_line(lx + 1.2, ly + 0.3, lx - 1.2, ly + 3.5, 1.3, bolt);
            }

            self.surface.draw_text_themed(
                cfg,
                &format!("{pct}%"),
                &self.fmt_name,
                rect_f(bx + 25.0, bat_r.top + 4.0, 46.0, 20.0),
                b_col,
            );
            self.hits.push((bat_r, HitAction::OpenBatterySettings));

            if let Some(ref note) = qc.status_note {
                let note_r = rect_f(98.0, btn_y + 2.0, (self.w - 82.0) - 98.0, 24.0);
                self.surface
                    .fill_rounded_rect(note_r, 8.0, (1.0, 1.0, 1.0, 0.06));
                self.surface.draw_text_themed(
                    cfg,
                    note,
                    &self.fmt_sub,
                    rect_f(note_r.left + 8.0, note_r.top + 3.0, note_r.right - note_r.left - 16.0, 18.0),
                    tokens.text_secondary,
                );
            }
        } else {
            let link_r = rect_f(12.0, btn_y, 138.0, 28.0);
            let link_hov = self.is_hovered(link_r);
            if tokens.is_liquid {
                self.surface.draw_themed_card(cfg, link_r, 14.0, link_hov);
            } else if link_hov {
                self.surface
                    .fill_rounded_rect(link_r, 8.0, (1.0, 1.0, 1.0, 0.10));
            }
            self.surface.draw_text_themed(
                cfg,
                "Sound Settings  ↗",
                &self.fmt_sub,
                rect_f(link_r.left + 8.0, link_r.top + 4.0, 124.0, 20.0),
                tokens.text_secondary,
            );
            self.hits.push((link_r, HitAction::OpenSoundSettings));

            if let Some(ref note) = qc.status_note {
                let note_r = rect_f(154.0, btn_y + 2.0, (self.w - 82.0) - 154.0, 24.0);
                self.surface
                    .fill_rounded_rect(note_r, 8.0, (1.0, 1.0, 1.0, 0.06));
                self.surface.draw_text_themed(
                    cfg,
                    note,
                    &self.fmt_sub,
                    rect_f(note_r.left + 8.0, note_r.top + 3.0, note_r.right - note_r.left - 16.0, 18.0),
                    tokens.text_secondary,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_capsule_slider_section(
        &mut self,
        cfg: &AppConfig,
        x: f32,
        y: f32,
        w: f32,
        sec_label: &str,
        sub_label: &str,
        pct_txt: &str,
        val: f32,
        muted_or_unsupported: bool,
        icon_kind: u8,
        target: DragTarget,
    ) {
        let tokens = ThemeTokens::from_config(cfg);
        let sec_w = sec_label.len() as f32 * 6.8 + 10.0;
        self.surface.draw_text_themed(
            cfg,
            sec_label,
            &self.fmt_sec,
            rect_f(x + 2.0, y, sec_w, SLIDER_HEADER_H),
            if tokens.is_liquid {
                tokens.text_secondary
            } else {
                (0.65, 0.70, 0.78, 0.92)
            },
        );
        self.surface.draw_text_themed(
            cfg,
            &format!("·  {sub_label}"),
            &self.fmt_sub,
            rect_f(x + 2.0 + sec_w, y, w - sec_w - 52.0, SLIDER_HEADER_H),
            if tokens.is_liquid {
                tokens.text_primary
            } else {
                (0.76, 0.80, 0.88, 0.90)
            },
        );
        let pct_col = if muted_or_unsupported && icon_kind != 0 {
            (0.95, 0.45, 0.45, 0.96)
        } else if muted_or_unsupported {
            (0.62, 0.66, 0.74, 0.60)
        } else {
            tokens.text_primary
        };
        self.surface.draw_text_themed(
            cfg,
            pct_txt,
            &self.fmt_pct,
            rect_f(x + w - 48.0, y - 0.5, 46.0, SLIDER_HEADER_H + 1.0),
            pct_col,
        );

        let track_top = if tokens.is_liquid {
            y + 15.0
        } else {
            y + SLIDER_HEADER_H + SLIDER_SEC_GAP
        };
        let track = rect_f(x, track_top, w, SLIDER_CAPSULE_H);
        let is_active_drag = self.dragging == Some(target) && self.drag_moved;
        let is_hov = self.is_hovered(track);

        let v = val.clamp(0.0, 1.0);
        let anim = self
            .slider_anims
            .entry(target)
            .or_insert_with(|| SliderAnimState {
                pos: Spring::liquid_thumb(v),
                active: Spring::liquid_morph(0.0),
            });
        anim.pos.target = v;
        anim.active.target = if is_active_drag { 1.0 } else { 0.0 };
        let vis_v = anim.pos.value.clamp(0.0, 1.0);
        let morph = anim.active.value.clamp(0.0, 1.0);
        let vel_px = anim.pos.velocity * w;
        let stretch_x = (vel_px.abs() / 1200.0).clamp(0.0, 0.30);

        // Subtle capsule track swell while grabbing & gliding the Liquid Glass thumb
        let swell = morph * 1.8;
        let dyn_h = SLIDER_CAPSULE_H + swell * 2.0;
        let dyn_track = rect_f(track.left, track.top - swell, w, dyn_h);
        let r = dyn_h * 0.5;

        let track_fill = if tokens.is_liquid {
            if is_active_drag || is_hov {
                (0.05, 0.08, 0.14, 0.52)
            } else {
                (0.05, 0.08, 0.14, 0.44)
            }
        } else if is_active_drag || is_hov {
            (1.0, 1.0, 1.0, 0.13)
        } else {
            (1.0, 1.0, 1.0, 0.085)
        };
        let track_border = if tokens.is_liquid {
            (1.0, 1.0, 1.0, 0.18 + 0.16 * morph)
        } else {
            (1.0, 1.0, 1.0, 0.14 + 0.14 * morph)
        };
        self.surface.fill_rounded_rect(dyn_track, r, track_fill);
        self.surface
            .stroke_rounded_rect(dyn_track, r, 1.0, track_border);

        let fill_w = if vis_v > 0.001 {
            (w * vis_v).clamp(dyn_h, w)
        } else {
            0.0
        };
        if fill_w > 0.0 {
            let fill_col = if muted_or_unsupported {
                (1.0, 1.0, 1.0, 0.24)
            } else if tokens.is_liquid {
                if is_active_drag {
                    (0.99, 1.0, 1.0, 0.98)
                } else {
                    (0.97, 0.99, 1.0, 0.94)
                }
            } else if is_active_drag {
                (1.0, 1.0, 1.0, 0.99)
            } else {
                (0.95, 0.96, 0.99, 0.94)
            };
            self.surface.fill_rounded_rect(
                rect_f(dyn_track.left, dyn_track.top, fill_w, dyn_h),
                r,
                fill_col,
            );
        }

        // Morphing clear refractive Liquid Glass thumb at the leading edge while dragging
        if morph > 0.01 && !muted_or_unsupported {
            let thumb_cx = (dyn_track.left + w * vis_v)
                .clamp(dyn_track.left + 14.0, dyn_track.right - 14.0);
            let thumb_cy = dyn_track.top + dyn_h * 0.5;
            let base_rx = 14.0 + morph * 6.0;
            let base_ry = 13.0 + morph * 3.5;
            let rx = base_rx * (1.0 + stretch_x);
            let ry = base_ry / (1.0 + stretch_x * 0.55);
            let drop_rect = rect_f(thumb_cx - rx, thumb_cy - ry, rx * 2.0, ry * 2.0);
            let accent_rgb = match icon_kind {
                0 => (1.0, 0.88, 0.68), // subtle warm sunlight rim on Brightness
                1 => (0.92, 0.96, 1.0), // crisp platinum crystal rim on Volume
                _ => (0.86, 0.94, 1.0), // cool silver rim on Mic
            };
            self.surface.draw_liquid_droplet(
                cfg,
                LiquidDropletParams {
                    rect: drop_rect,
                    radius: ry.min(rx),
                    opacity: morph,
                    accent_rgb,
                    accent_strength: 0.48 + 0.28 * morph,
                    sheer_center: 1.0,
                },
            );
        }

        let covered = !muted_or_unsupported && fill_w >= 26.0;
        let icon_col = if covered {
            if tokens.is_liquid {
                (0.039, 0.059, 0.094, 0.98) // #0A0F18
            } else {
                (0.07, 0.09, 0.13, 0.95)
            }
        } else if tokens.is_liquid {
            (0.96, 0.98, 1.0, 0.96)
        } else {
            (0.90, 0.93, 0.98, 0.92)
        };
        let icx = track.left + 14.0;
        let icy = track.top + 14.0;
        match icon_kind {
            0 => {
                // Sun icon inside Brightness capsule
                self.surface.stroke_ellipse(icx, icy, 3.0, 3.0, 1.4, icon_col);
                for i in 0..8 {
                    let a = (i as f32 * 45.0).to_radians();
                    self.surface.draw_line(
                        icx + 4.8 * a.cos(),
                        icy + 4.8 * a.sin(),
                        icx + 6.5 * a.cos(),
                        icy + 6.5 * a.sin(),
                        1.35,
                        icon_col,
                    );
                }
            }
            1 => {
                // Speaker icon inside Output capsule
                self.surface.draw_speaker_icon(
                    icx - 7.5,
                    icy,
                    val,
                    muted_or_unsupported,
                    icon_col,
                );
            }
            _ => {
                // Mic icon inside Input capsule
                self.surface.fill_rounded_rect(
                    rect_f(icx - 2.6, icy - 6.2, 5.2, 8.6),
                    2.6,
                    icon_col,
                );
                self.surface.stroke_rounded_rect(
                    rect_f(icx - 4.8, icy - 2.8, 9.6, 8.0),
                    4.4,
                    1.3,
                    icon_col,
                );
                self.surface
                    .draw_line(icx, icy + 5.2, icx, icy + 8.0, 1.3, icon_col);
                self.surface
                    .draw_line(icx - 3.0, icy + 8.0, icx + 3.0, icy + 8.0, 1.3, icon_col);
                if muted_or_unsupported {
                    self.surface
                        .draw_line(icx - 5.5, icy - 5.5, icx + 5.5, icy + 6.5, 1.5, icon_col);
                }
            }
        }

        self.sliders.push(SliderTrack { rect: track, target });
    }

    fn draw_compact_capsule_slider(
        &mut self,
        cfg: &AppConfig,
        track: D2D_RECT_F,
        val: f32,
        muted: bool,
        target: DragTarget,
    ) {
        let is_liquid = cfg.is_liquid_glass();
        let w = track.right - track.left;
        let h = track.bottom - track.top;
        let v = if muted { 0.0 } else { val.clamp(0.0, 1.0) };
        let is_active_drag = self.dragging == Some(target) && self.drag_moved;
        let is_hov = self.is_hovered(track);

        let anim = self
            .slider_anims
            .entry(target)
            .or_insert_with(|| SliderAnimState {
                pos: Spring::liquid_thumb(v),
                active: Spring::liquid_morph(0.0),
            });
        anim.pos.target = v;
        anim.active.target = if is_active_drag { 1.0 } else { 0.0 };
        let vis_v = anim.pos.value.clamp(0.0, 1.0);
        let morph = anim.active.value.clamp(0.0, 1.0);
        let stretch_x = ((anim.pos.velocity * w).abs() / 1200.0).clamp(0.0, 0.30);

        let swell = morph * 1.2;
        let dyn_h = h + swell * 2.0;
        let dyn_track = rect_f(track.left, track.top - swell, w, dyn_h);
        let r = dyn_h * 0.5;

        self.surface.fill_rounded_rect(
            dyn_track,
            r,
            if is_liquid {
                if is_active_drag || is_hov {
                    (0.05, 0.08, 0.14, 0.52)
                } else {
                    (0.05, 0.08, 0.14, 0.44)
                }
            } else if is_active_drag || is_hov {
                (1.0, 1.0, 1.0, 0.13)
            } else {
                (1.0, 1.0, 1.0, 0.085)
            },
        );
        self.surface.stroke_rounded_rect(
            dyn_track,
            r,
            0.9,
            if is_liquid {
                (1.0, 1.0, 1.0, 0.18 + 0.16 * morph)
            } else {
                (1.0, 1.0, 1.0, 0.13 + 0.14 * morph)
            },
        );

        let fill_w = if vis_v > 0.001 {
            (w * vis_v).clamp(dyn_h, w)
        } else {
            0.0
        };
        if fill_w > 0.0 {
            self.surface.fill_rounded_rect(
                rect_f(dyn_track.left, dyn_track.top, fill_w, dyn_h),
                r,
                if muted {
                    (1.0, 1.0, 1.0, 0.24)
                } else if is_liquid {
                    if is_active_drag {
                        (0.99, 1.0, 1.0, 0.98)
                    } else {
                        (0.97, 0.99, 1.0, 0.94)
                    }
                } else if is_active_drag {
                    (1.0, 1.0, 1.0, 0.98)
                } else {
                    (0.95, 0.96, 0.99, 0.92)
                },
            );
        }
        if morph > 0.01 && !muted {
            let thumb_cx = (dyn_track.left + w * vis_v)
                .clamp(dyn_track.left + 9.0, dyn_track.right - 9.0);
            let thumb_cy = dyn_track.top + dyn_h * 0.5;
            let rx = (9.5 + morph * 4.0) * (1.0 + stretch_x);
            let ry = (8.5 + morph * 2.5) / (1.0 + stretch_x * 0.55);
            let drop_rect = rect_f(thumb_cx - rx, thumb_cy - ry, rx * 2.0, ry * 2.0);
            self.surface.draw_liquid_droplet(
                cfg,
                LiquidDropletParams {
                    rect: drop_rect,
                    radius: ry.min(rx),
                    opacity: morph,
                    accent_rgb: (0.90, 0.95, 1.0),
                    accent_strength: 0.45 + 0.25 * morph,
                    sheer_center: 1.0,
                },
            );
        }
        self.sliders.push(SliderTrack { rect: track, target });
    }

    fn draw_devices_tab(&mut self, cfg: &AppConfig) {
        let tokens = ThemeTokens::from_config(cfg);
        let footer_y = self.h - FOOTER_H;
        let max_bottom = footer_y - 8.0;
        let mut y = CONTENT_TOP_Y + 2.0;
        self.surface.draw_text_themed(
            cfg,
            "OUTPUT DEVICES (SPEAKERS / HEADPHONES)",
            &self.fmt_sec,
            rect_f(16.0, y, self.w - 32.0, 16.0),
            if tokens.is_liquid {
                tokens.text_secondary
            } else {
                (0.65, 0.70, 0.78, 0.9)
            },
        );
        y += 22.0;

        let outs = self.outputs.clone();
        for dev in outs.iter().take(4) {
            if y + 34.0 > max_bottom {
                break;
            }
            y = self.draw_device_row(cfg, y, dev);
        }

        y += 10.0;
        if y + 30.0 > max_bottom {
            return;
        }
        if !tokens.is_liquid {
            self.surface
                .draw_line(14.0, y - 4.0, self.w - 14.0, y - 4.0, 1.0, (1.0, 1.0, 1.0, 0.10));
        }
        self.surface.draw_text_themed(
            cfg,
            "INPUT DEVICES (MICROPHONES)",
            &self.fmt_sec,
            rect_f(16.0, y + 4.0, self.w - 32.0, 16.0),
            if tokens.is_liquid {
                tokens.text_secondary
            } else {
                (0.65, 0.70, 0.78, 0.9)
            },
        );
        y += 26.0;

        let ins = self.inputs.clone();
        for dev in ins.iter().take(4) {
            if y + 34.0 > max_bottom {
                break;
            }
            y = self.draw_device_row(cfg, y, dev);
        }
    }

    fn draw_device_row(&mut self, cfg: &AppConfig, y: f32, dev: &AudioDeviceInfo) -> f32 {
        let tokens = ThemeTokens::from_config(cfg);
        let r = rect_f(12.0, y, self.w - 24.0, 34.0);
        let hov = self.is_hovered(r);
        if tokens.is_liquid {
            if dev.is_default {
                self.surface.fill_rounded_rect(r, 12.0, (0.18, 0.54, 0.94, 0.34));
                self.surface.stroke_lg_rim(r, 12.0, 1.15, 0.55, 0.95);
            } else {
                self.surface.draw_themed_card(cfg, r, 12.0, hov);
            }
        } else {
            let bg = if dev.is_default {
                (1.0, 1.0, 1.0, 0.16)
            } else if hov {
                (1.0, 1.0, 1.0, 0.10)
            } else {
                (1.0, 1.0, 1.0, 0.04)
            };
            self.surface.fill_rounded_rect(r, 9.0, bg);
            if dev.is_default {
                self.surface
                    .stroke_rounded_rect(r, 9.0, 1.0, (1.0, 1.0, 1.0, 0.22));
            }
        }
        if dev.is_default {
            self.surface.fill_rounded_rect(
                rect_f(r.left + 10.0, r.top + 13.0, 8.0, 8.0),
                4.0,
                (0.42, 0.90, 0.62, 1.0),
            );
        } else {
            self.surface.stroke_rounded_rect(
                rect_f(r.left + 10.0, r.top + 13.0, 8.0, 8.0),
                4.0,
                1.2,
                (1.0, 1.0, 1.0, 0.35),
            );
        }
        self.surface.draw_text_themed(
            cfg,
            &dev.name,
            &self.fmt_name,
            rect_f(r.left + 26.0, r.top + 7.0, r.right - r.left - 36.0, 20.0),
            if dev.is_default {
                (1.0, 1.0, 1.0, 1.0)
            } else {
                tokens.text_secondary
            },
        );
        self.hits.push((r, HitAction::SelectDevice(dev.id.clone())));
        y + 39.0
    }
}

fn resolve_release_action(
    pressed: Option<HitAction>,
    hits: &[(D2D_RECT_F, HitAction)],
    x: f32,
    y: f32,
) -> Option<HitAction> {
    let pressed_act = pressed?;
    for (r, act) in hits.iter().rev() {
        if point_in_rect(x, y, *r) {
            return if *act == pressed_act {
                Some(act.clone())
            } else {
                None
            };
        }
    }
    None
}

fn should_toggle_slider_icon_mute(
    target: DragTarget,
    drag_moved: bool,
    start_pos: Option<(f32, f32)>,
    release_x: f32,
    release_y: f32,
    sliders: &[SliderTrack],
) -> bool {
    if drag_moved || !matches!(target, DragTarget::Output | DragTarget::Mic) {
        return false;
    }
    let Some((sx, sy)) = start_pos else {
        return false;
    };
    if (release_x - sx).hypot(release_y - sy) >= 3.0 {
        return false;
    }
    let Some(sl) = sliders.iter().find(|s| s.target == target) else {
        return false;
    };
    let icon_rect = rect_f(
        sl.rect.left,
        sl.rect.top,
        28.0_f32.min(sl.rect.right - sl.rect.left),
        sl.rect.bottom - sl.rect.top,
    );
    point_in_rect(sx, sy, icon_rect) && point_in_rect(release_x, release_y, icon_rect)
}

fn slider_x_to_frac(x: f32, track: D2D_RECT_F) -> f32 {
    let w = (track.right - track.left).max(1.0);
    ((x - track.left) / w).clamp(0.0, 1.0)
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

fn measure_text_width(
    dwrite: &IDWriteFactory,
    fmt: &IDWriteTextFormat,
    text: &str,
) -> Option<f32> {
    if text.is_empty() {
        return Some(0.0);
    }
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    let width = unsafe {
        let layout = dwrite.CreateTextLayout(&wide, fmt, 10_000.0, 30.0).ok();
        let res = layout.and_then(|l| {
            let mut metrics = DWRITE_TEXT_METRICS::default();
            l.GetMetrics(&mut metrics).ok()?;
            Some(metrics.widthIncludingTrailingWhitespace.max(metrics.width))
        });
        for w in &mut wide {
            std::ptr::write_volatile(w, 0);
        }
        res
    };
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
    width
}

fn fit_password_tail<F: Fn(&str) -> f32>(text: &str, max_width: f32, measure: F) -> (String, f32) {
    let full_w = measure(text);
    if full_w <= max_width {
        return (text.to_string(), full_w);
    }
    for (idx, _) in text.char_indices() {
        let slice = &text[idx..];
        let w = measure(slice);
        if w <= max_width {
            return (slice.to_string(), w);
        }
    }
    (String::new(), 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slider_hit_math_matches_thumb_travel_bounds() {
        let track = rect_f(22.0, 200.0, 332.0, SLIDER_CAPSULE_H);
        assert_eq!(slider_x_to_frac(track.left - 10.0, track), 0.0);
        assert_eq!(slider_x_to_frac(track.left, track), 0.0);
        assert_eq!(slider_x_to_frac(track.right, track), 1.0);
        assert_eq!(slider_x_to_frac(track.right + 10.0, track), 1.0);
        let mid_x = (track.left + track.right) * 0.5;
        assert!((slider_x_to_frac(mid_x, track) - 0.5).abs() < 1e-5);
    }

    #[test]
    fn control_center_layout_fits_within_popup_bounds_without_overlap() {
        let w = AUDIO_W as f32;
        let h = AUDIO_H as f32;
        let footer_y = h - FOOTER_H;
        let max_bottom = footer_y - 8.0;

        // 2x3 quick toggle grid horizontal + vertical fit
        let tile_w = (w - 24.0 - TILE_GAP * 2.0) / 3.0;
        assert!(tile_w > 95.0);
        assert!(12.0 + tile_w * 3.0 + TILE_GAP * 2.0 <= w - 12.0 + 0.01);

        let mut y = CONTENT_TOP_Y;
        assert!(y > HEADER_DIVIDER_Y);
        y += TILE_ROW_STRIDE * 2.0; // 2 rows
        y += 4.0; // gap before slider bento card

        // Cohesive Bento card containing 3 capsule slider sections (Display, Output, Input)
        let card_h = SLIDER_CARD_PAD_Y * 2.0 + SLIDER_ROW_STRIDE * 3.0 - 10.0;
        y += card_h + 10.0;
        y += 20.0; // APP VOLUME MIXER header

        // At least 2 app rows fit cleanly above footer without overlapping
        assert!(y + APP_ROW_H * 2.0 + (APP_ROW_STRIDE - APP_ROW_H) <= max_bottom);

        // Subpage rows fit strictly above footer (including inline Wi-Fi password card)
        assert!(CONTENT_TOP_Y + 30.0 + WIFI_ROW_H <= max_bottom);
        assert!(CONTENT_TOP_Y + 30.0 + WIFI_PASSWORD_CARD_H + 8.0 + WIFI_ROW_H <= max_bottom);
        assert!(CONTENT_TOP_Y + BT_ROW_H <= max_bottom);
        assert!(footer_y + 6.0 + 28.0 <= h);
    }

    #[test]
    fn release_does_not_fire_if_wifi_row_shifted_between_press_and_release() {
        let row0 = rect_f(12.0, CONTENT_TOP_Y, 352.0, WIFI_ROW_H);
        let row1 = rect_f(12.0, CONTENT_TOP_Y + WIFI_ROW_STRIDE, 352.0, WIFI_ROW_H);
        let guid = [1u8; 16];
        let corp = HitAction::ConnectWifi {
            interface_guid: guid,
            raw_ssid: b"CorpWiFi".to_vec(),
            ssid: "CorpWiFi".into(),
            profile_name: Some("CorpWiFi".into()),
            has_profile: true,
            security: WifiSecurity::Wpa2Psk,
        };
        let guest = HitAction::ConnectWifi {
            interface_guid: guid,
            raw_ssid: b"GuestWiFi".to_vec(),
            ssid: "GuestWiFi".into(),
            profile_name: None,
            has_profile: false,
            security: WifiSecurity::Open,
        };

        let click_x = 120.0;
        let click_y = row0.top + 18.0;

        // Before reorder: pressing and releasing on row0 fires CorpWiFi.
        let initial_hits = vec![(row0, corp.clone()), (row1, guest.clone())];
        assert_eq!(
            resolve_release_action(Some(corp.clone()), &initial_hits, click_x, click_y),
            Some(corp.clone())
        );

        // Background refresh reorders GuestWiFi into row0 before mouse_up: must NOT fire GuestWiFi!
        let reordered_hits = vec![(row0, guest), (row1, corp.clone())];
        assert_eq!(
            resolve_release_action(Some(corp), &reordered_hits, click_x, click_y),
            None
        );
    }

    #[test]
    fn slider_icon_mute_requires_release_within_3px_and_inside_icon_rect() {
        let out_track = rect_f(22.0, 260.0, 332.0, SLIDER_CAPSULE_H);
        let sliders = vec![SliderTrack {
            rect: out_track,
            target: DragTarget::Output,
        }];

        // Clean click inside icon rect within <3px toggles mute
        assert!(should_toggle_slider_icon_mute(
            DragTarget::Output,
            false,
            Some((36.0, 274.0)),
            37.5,
            274.5,
            &sliders
        ));

        // Dragged >3px during move does NOT toggle mute
        assert!(!should_toggle_slider_icon_mute(
            DragTarget::Output,
            true,
            Some((36.0, 274.0)),
            36.5,
            274.0,
            &sliders
        ));

        // Released >= 3px away (even inside icon rect) does NOT toggle mute
        assert!(!should_toggle_slider_icon_mute(
            DragTarget::Output,
            false,
            Some((36.0, 274.0)),
            39.5,
            274.0,
            &sliders
        ));

        // Released < 3px away from press, but outside the 28px icon rect does NOT toggle mute
        assert!(!should_toggle_slider_icon_mute(
            DragTarget::Output,
            false,
            Some((49.0, 274.0)),
            51.0,
            274.0,
            &sliders
        ));

        // Pressed 1px outside icon rect (in expanded hitbox) and released 1px inside does NOT toggle mute
        assert!(!should_toggle_slider_icon_mute(
            DragTarget::Output,
            false,
            Some((21.0, 274.0)),
            23.0,
            274.0,
            &sliders
        ));

        // Brightness slider has no mute toggle
        assert!(!should_toggle_slider_icon_mute(
            DragTarget::Brightness,
            false,
            Some((36.0, 274.0)),
            36.0,
            274.0,
            &sliders
        ));
    }

    #[test]
    fn wifi_password_prompt_typing_backspace_toggle_esc_and_enter() {
        use windows::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_RETURN};

        let mut prompt = Some(WifiPasswordPrompt::new(
            [7u8; 16],
            b"HomeNet".to_vec(),
            "HomeNet".into(),
            WifiSecurity::Wpa2Psk,
        ));

        // Typing characters and backspace
        for ch in "pass123".chars() {
            assert!(prompt.as_mut().unwrap().handle_char(ch));
        }
        assert_eq!(prompt.as_ref().unwrap().password, "pass123");
        assert!(!prompt.as_ref().unwrap().can_submit(), "7 chars < 8");

        // Control chars and non-ASCII chars are rejected
        assert!(!prompt.as_mut().unwrap().handle_char('\n'));
        assert!(!prompt.as_mut().unwrap().handle_char('\t'));
        assert!(!prompt.as_mut().unwrap().handle_char('é'));
        assert!(!prompt.as_mut().unwrap().handle_char('🔒'));
        assert!(!prompt.as_mut().unwrap().handle_char('中'));

        // Backspace removes one char and zeroes the removed byte in spare capacity
        let buf_ptr = prompt.as_ref().unwrap().password.as_ptr();
        let old_len = prompt.as_ref().unwrap().password.len();
        assert!(prompt.as_mut().unwrap().handle_char('\x08'));
        assert_eq!(prompt.as_ref().unwrap().password, "pass12");
        assert_eq!(unsafe { *buf_ptr.add(old_len - 1) }, 0);

        // Masked vs revealed display text
        assert_eq!(prompt.as_ref().unwrap().display_text(), "••••••");
        prompt.as_mut().unwrap().show_password = true;
        assert_eq!(prompt.as_ref().unwrap().display_text(), "pass12");
        prompt.as_mut().unwrap().show_password = false;

        // Add enough chars to reach >= 8
        assert!(prompt.as_mut().unwrap().handle_char('3'));
        assert!(prompt.as_mut().unwrap().handle_char('4'));
        assert!(prompt.as_ref().unwrap().can_submit());

        // Enter submits when len >= 8 and clears prompt
        let handle_key = |state: &mut Option<WifiPasswordPrompt>, vk: u16| -> Option<String> {
            if vk == VK_ESCAPE.0 {
                if let Some(mut p) = state.take() {
                    p.password.clear();
                }
                None
            } else if vk == VK_RETURN.0 {
                if state.as_ref().is_some_and(WifiPasswordPrompt::can_submit) {
                    state.take().map(|mut p| std::mem::take(&mut p.password))
                } else {
                    None
                }
            } else {
                None
            }
        };

        assert_eq!(handle_key(&mut prompt, VK_RETURN.0).as_deref(), Some("pass1234"));
        assert!(prompt.is_none());

        // Esc cancels and clears password
        let mut esc_prompt = Some(WifiPasswordPrompt::new(
            [7u8; 16],
            b"HomeNet".to_vec(),
            "HomeNet".into(),
            WifiSecurity::Wpa3Sae,
        ));
        esc_prompt.as_mut().unwrap().handle_char('a');
        assert_eq!(handle_key(&mut esc_prompt, VK_ESCAPE.0), None);
        assert!(esc_prompt.is_none());
    }

    #[test]
    fn wpa2_allows_64_hex_key_while_wpa3_caps_at_63_and_wipe_zeroes_bytes() {
        let mut wpa2 = WifiPasswordPrompt::new(
            [1u8; 16],
            b"LabNet".to_vec(),
            "LabNet".into(),
            WifiSecurity::Wpa2Psk,
        );
        let hex64 = "0123456789abcdefABCDEF01234567890123456789abcdefABCDEF0123456789";
        assert_eq!(hex64.len(), 64);
        for ch in hex64.chars() {
            assert!(wpa2.handle_char(ch));
        }
        assert_eq!(wpa2.password.len(), 64);
        assert!(wpa2.can_submit(), "valid 64-hex WPA2 key must be submittable");
        assert!(!wpa2.handle_char('f'), "65th char must be rejected");

        // 64 non-hex ASCII chars are rejected for WPA2-PSK
        let mut non_hex64 = "z".repeat(64);
        assert!(!can_submit_password(WifiSecurity::Wpa2Psk, &non_hex64));
        wipe_password(&mut non_hex64);
        assert!(non_hex64.is_empty());

        // WPA3-SAE caps at 63 chars even for hex
        let mut wpa3 = WifiPasswordPrompt::new(
            [2u8; 16],
            b"SaeNet".to_vec(),
            "SaeNet".into(),
            WifiSecurity::Wpa3Sae,
        );
        for (i, ch) in hex64.chars().enumerate() {
            let accepted = wpa3.handle_char(ch);
            assert_eq!(accepted, i < 63);
        }
        assert_eq!(wpa3.password.len(), 63);
        assert!(wpa3.can_submit());
        assert!(!can_submit_password(WifiSecurity::Wpa3Sae, hex64));

        // Verify wipe_password overwrites underlying buffer bytes with 0 before clear
        let mut secret = String::from("SuperSecretKey!");
        let ptr = secret.as_ptr();
        let cap = secret.capacity();
        assert!(cap >= 15);
        wipe_password(&mut secret);
        assert!(secret.is_empty());
        let wiped_slice = unsafe { std::slice::from_raw_parts(ptr, 15) };
        assert!(wiped_slice.iter().all(|&b| b == 0));
    }
}
