use crate::config::AppConfig;
use crate::gfx::dcomp::{
    apply_dwm_acrylic, point_in_rect, rect_f, CompositionSurface, FontWeight, GfxContext, TextAlign,
};
use crate::sys::audio::{AppAudioSession, AudioController, AudioDeviceInfo, AudioState};
use crate::sys::brightness::{
    open_bluetooth_settings, open_wifi_settings, BrightnessController,
};
use std::collections::HashMap;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;

pub const AUDIO_W: u32 = 368;
pub const AUDIO_H: u32 = 548;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioPopupOutcome {
    None,
    OpenSoundSettings,
    OpenQuickSettings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AudioTab {
    Controls,
    Devices,
}

#[derive(Debug, Clone)]
enum HitAction {
    SwitchTab(AudioTab),
    OpenWifiSettings,
    OpenBluetoothSettings,
    OpenQuickSettings,
    ToggleOutputMute,
    ToggleMicMute,
    ToggleAppMute(usize),
    SelectDevice(String),
    OpenSoundSettings,
}

#[derive(Debug, Clone, Copy)]
enum DragTarget {
    Brightness,
    Output,
    Mic,
    App(usize),
}

struct SliderTrack {
    rect: D2D_RECT_F,
    target: DragTarget,
}

pub struct AudioPopupView {
    pub visible: bool,
    pub surface: CompositionSurface,
    pub w: f32,
    pub h: f32,
    tab: AudioTab,
    outputs: Vec<AudioDeviceInfo>,
    inputs: Vec<AudioDeviceInfo>,
    sessions: Vec<AppAudioSession>,
    gpu_icons: HashMap<String, ID2D1Bitmap1>,
    hits: Vec<(D2D_RECT_F, HitAction)>,
    sliders: Vec<SliderTrack>,
    dragging: Option<DragTarget>,
    mouse_pos: Option<(f32, f32)>,
    fmt_hdr: IDWriteTextFormat,
    fmt_sec: IDWriteTextFormat,
    fmt_name: IDWriteTextFormat,
    fmt_sub: IDWriteTextFormat,
    fmt_pct: IDWriteTextFormat,
    fmt_tab: IDWriteTextFormat,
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
            w: AUDIO_W as f32,
            h: AUDIO_H as f32,
            tab: AudioTab::Controls,
            outputs: Vec::new(),
            inputs: Vec::new(),
            sessions: Vec::new(),
            gpu_icons: HashMap::new(),
            hits: Vec::new(),
            sliders: Vec::new(),
            dragging: None,
            mouse_pos: None,
            fmt_hdr: gfx.create_text_format(13.5, FontWeight::SemiBold, TextAlign::Left, false)?,
            fmt_sec: gfx.create_text_format(10.5, FontWeight::SemiBold, TextAlign::Left, false)?,
            fmt_name: gfx.create_text_format(12.0, FontWeight::SemiBold, TextAlign::Left, false)?,
            fmt_sub: gfx.create_text_format(10.5, FontWeight::Normal, TextAlign::Left, false)?,
            fmt_pct: gfx.create_text_format(11.5, FontWeight::SemiBold, TextAlign::Right, false)?,
            fmt_tab: gfx.create_text_format(11.0, FontWeight::SemiBold, TextAlign::Center, false)?,
        })
    }

    pub fn refresh(&mut self, audio: &mut AudioController) {
        self.outputs = audio.list_devices(false);
        self.inputs = audio.list_devices(true);
        self.sessions = audio.list_app_sessions();
        self.dragging = None;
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
            for sl in &self.sliders {
                if std::mem::discriminant(&sl.target) == std::mem::discriminant(&target) {
                    if let (DragTarget::App(a), DragTarget::App(b)) = (sl.target, target) {
                        if a != b {
                            continue;
                        }
                    }
                    let frac = slider_x_to_frac(x, sl.rect);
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
    }

    pub fn on_mouse_down(
        &mut self,
        x: f32,
        y: f32,
        audio: &mut AudioController,
        brightness: &BrightnessController,
    ) -> bool {
        for sl in &self.sliders {
            if matches!(sl.target, DragTarget::Brightness) && !brightness.supported() {
                continue;
            }
            let expanded = rect_f(
                sl.rect.left - 4.0,
                sl.rect.top - 9.0,
                (sl.rect.right - sl.rect.left) + 8.0,
                (sl.rect.bottom - sl.rect.top) + 18.0,
            );
            if point_in_rect(x, y, expanded) {
                let frac = slider_x_to_frac(x, sl.rect);
                self.dragging = Some(sl.target);
                self.apply_slider(sl.target, frac, audio, brightness);
                return true;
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
    ) -> AudioPopupOutcome {
        if self.dragging.take().is_some() {
            return AudioPopupOutcome::None;
        }
        let mut outcome = AudioPopupOutcome::None;
        let hits = self.hits.clone();
        for (r, act) in hits.into_iter().rev() {
            if point_in_rect(x, y, r) {
                match act {
                    HitAction::SwitchTab(t) => self.tab = t,
                    HitAction::OpenWifiSettings => open_wifi_settings(),
                    HitAction::OpenBluetoothSettings => open_bluetooth_settings(),
                    HitAction::OpenQuickSettings => outcome = AudioPopupOutcome::OpenQuickSettings,
                    HitAction::ToggleOutputMute => audio.toggle_mute(),
                    HitAction::ToggleMicMute => audio.toggle_mic_mute(),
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
                break;
            }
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

    pub fn render(
        &mut self,
        gfx: &GfxContext,
        cfg: &AppConfig,
        state: AudioState,
        brightness_pct: Option<u8>,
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

        // Pure transparent Smoked Black Glass matching the Dock & Dynamic Island
        let alpha = if cfg.acrylic_backdrop { 0.20 } else { cfg.dock_opacity.clamp(0.42, 0.90) };
        self.surface
            .draw_smoked_glass(rect_f(0.0, 0.0, self.w, self.h), 16.0, alpha, false);

        // Header + segmented tab switcher (Controls | Devices)
        self.surface.draw_text(
            "Control Center",
            &self.fmt_hdr,
            rect_f(16.0, 14.0, 160.0, 24.0),
            (0.97, 0.98, 1.0, 1.0),
        );

        let seg_bg = rect_f(self.w - 150.0, 14.0, 134.0, 24.0);
        self.surface
            .fill_rounded_rect(seg_bg, 12.0, (1.0, 1.0, 1.0, 0.06));
        self.surface
            .stroke_rounded_rect(seg_bg, 12.0, 0.8, (1.0, 1.0, 1.0, 0.08));
        let tab_controls = rect_f(seg_bg.left + 2.0, seg_bg.top + 2.0, 64.0, 20.0);
        let tab_dev = rect_f(seg_bg.left + 68.0, seg_bg.top + 2.0, 64.0, 20.0);
        for (r, label, kind) in [
            (tab_controls, "Controls", AudioTab::Controls),
            (tab_dev, "Devices", AudioTab::Devices),
        ] {
            let active = self.tab == kind;
            let hov = self
                .mouse_pos
                .map(|(mx, my)| point_in_rect(mx, my, r))
                .unwrap_or(false);
            if active {
                self.surface
                    .fill_rounded_rect(r, 10.0, (1.0, 1.0, 1.0, 0.18));
            } else if hov {
                self.surface
                    .fill_rounded_rect(r, 10.0, (1.0, 1.0, 1.0, 0.07));
            }
            self.surface.draw_text(
                label,
                &self.fmt_tab,
                r,
                if active {
                    (1.0, 1.0, 1.0, 1.0)
                } else {
                    (0.70, 0.74, 0.82, 0.9)
                },
            );
            self.hits.push((r, HitAction::SwitchTab(kind)));
        }

        self.surface
            .draw_line(14.0, 48.0, self.w - 14.0, 48.0, 1.0, (1.0, 1.0, 1.0, 0.12));

        match self.tab {
            AudioTab::Controls => self.draw_controls_tab(state, brightness_pct),
            AudioTab::Devices => self.draw_devices_tab(),
        }

        // Bottom footer link to Windows Sound Settings
        let fy = self.h - 36.0;
        self.surface
            .draw_line(14.0, fy - 4.0, self.w - 14.0, fy - 4.0, 1.0, (1.0, 1.0, 1.0, 0.10));
        let set_r = rect_f(14.0, fy, self.w - 28.0, 26.0);
        let hov = self
            .mouse_pos
            .map(|(mx, my)| point_in_rect(mx, my, set_r))
            .unwrap_or(false);
        if hov {
            self.surface
                .fill_rounded_rect(set_r, 8.0, (1.0, 1.0, 1.0, 0.10));
        }
        self.surface.draw_text(
            "More Windows Sound Settings  ↗",
            &self.fmt_tab,
            set_r,
            (0.78, 0.82, 0.90, 0.95),
        );
        self.hits.push((set_r, HitAction::OpenSoundSettings));

        self.surface.end_draw();
    }

    fn draw_controls_tab(&mut self, state: AudioState, brightness_pct: Option<u8>) {
        let mut y = 56.0;

        // 0. Quick Action tiles (Wi-Fi, Bluetooth, Quick Settings)
        let tile_gap = 8.0;
        let tile_w = (self.w - 24.0 - tile_gap * 2.0) / 3.0;
        let tile_h = 38.0;
        let quick_tiles = [
            ("Wi-Fi", 0u8, HitAction::OpenWifiSettings),
            ("Bluetooth", 1u8, HitAction::OpenBluetoothSettings),
            ("Quick", 2u8, HitAction::OpenQuickSettings),
        ];
        for (i, (label, icon_kind, act)) in quick_tiles.into_iter().enumerate() {
            let tx = 12.0 + i as f32 * (tile_w + tile_gap);
            let tr = rect_f(tx, y, tile_w, tile_h);
            let hov = self
                .mouse_pos
                .map(|(mx, my)| point_in_rect(mx, my, tr))
                .unwrap_or(false);
            self.surface.fill_rounded_rect(
                tr,
                10.0,
                if hov {
                    (1.0, 1.0, 1.0, 0.13)
                } else {
                    (1.0, 1.0, 1.0, 0.055)
                },
            );
            self.surface.stroke_rounded_rect(
                tr,
                10.0,
                0.8,
                if hov {
                    (1.0, 1.0, 1.0, 0.22)
                } else {
                    (1.0, 1.0, 1.0, 0.09)
                },
            );
            let col = if hov {
                (0.98, 0.99, 1.0, 1.0)
            } else {
                (0.88, 0.91, 0.96, 0.95)
            };
            let icx = tr.left + 18.0;
            let icy = tr.top + tile_h * 0.5;
            match icon_kind {
                0 => {
                    // Wi-Fi: concentric arcs + center dot
                    self.surface
                        .draw_arc(icx, icy + 4.5, 8.2, -135.0, 90.0, 1.4, col);
                    self.surface
                        .draw_arc(icx, icy + 4.5, 5.2, -135.0, 90.0, 1.4, col);
                    self.surface.fill_ellipse(icx, icy + 4.5, 1.3, 1.3, col);
                }
                1 => {
                    // Bluetooth rune
                    self.surface
                        .draw_line(icx, icy - 6.0, icx, icy + 6.0, 1.35, col);
                    self.surface
                        .draw_line(icx, icy - 6.0, icx + 3.6, icy - 2.6, 1.35, col);
                    self.surface
                        .draw_line(icx + 3.6, icy - 2.6, icx - 3.2, icy + 3.2, 1.35, col);
                    self.surface
                        .draw_line(icx, icy + 6.0, icx + 3.6, icy + 2.6, 1.35, col);
                    self.surface
                        .draw_line(icx + 3.6, icy + 2.6, icx - 3.2, icy - 3.2, 1.35, col);
                }
                _ => {
                    // Quick: 2 crisp slider/control lines
                    self.surface
                        .draw_line(icx - 6.0, icy - 3.0, icx + 6.0, icy - 3.0, 1.4, col);
                    self.surface
                        .fill_ellipse(icx - 2.0, icy - 3.0, 2.0, 2.0, col);
                    self.surface
                        .draw_line(icx - 6.0, icy + 3.0, icx + 6.0, icy + 3.0, 1.4, col);
                    self.surface
                        .fill_ellipse(icx + 2.4, icy + 3.0, 2.0, 2.0, col);
                }
            }
            self.surface.draw_text(
                label,
                &self.fmt_name,
                rect_f(tr.left + 32.0, tr.top + 9.0, tile_w - 38.0, 20.0),
                col,
            );
            self.hits.push((tr, act));
        }
        y += tile_h + 8.0;

        // 0b. Display Brightness slider card
        self.surface.draw_text(
            "DISPLAY",
            &self.fmt_sec,
            rect_f(16.0, y, 80.0, 16.0),
            (0.65, 0.70, 0.78, 0.9),
        );
        self.surface.draw_text(
            "Brightness",
            &self.fmt_sub,
            rect_f(82.0, y, self.w - 98.0, 16.0),
            (0.76, 0.80, 0.88, 0.92),
        );
        y += 18.0;
        self.draw_brightness_row(y, brightness_pct);
        y += 42.0;

        self.surface
            .draw_line(14.0, y - 4.0, self.w - 14.0, y - 4.0, 1.0, (1.0, 1.0, 1.0, 0.10));
        y += 2.0;

        // 1. MASTER OUTPUT
        let def_out = self
            .outputs
            .iter()
            .find(|d| d.is_default)
            .map(|d| d.name.as_str())
            .unwrap_or("Default Output");
        self.surface.draw_text(
            "OUTPUT",
            &self.fmt_sec,
            rect_f(16.0, y, 80.0, 16.0),
            (0.65, 0.70, 0.78, 0.9),
        );
        self.surface.draw_text(
            def_out,
            &self.fmt_sub,
            rect_f(82.0, y, self.w - 98.0, 16.0),
            (0.76, 0.80, 0.88, 0.92),
        );
        y += 20.0;
        self.draw_slider_row(
            y,
            state.volume,
            state.muted,
            false,
            DragTarget::Output,
            HitAction::ToggleOutputMute,
        );
        y += 40.0;

        // 2. INPUT / MICROPHONE
        let def_in = self
            .inputs
            .iter()
            .find(|d| d.is_default)
            .map(|d| d.name.as_str())
            .unwrap_or("No Microphone");
        self.surface.draw_text(
            "INPUT",
            &self.fmt_sec,
            rect_f(16.0, y, 80.0, 16.0),
            (0.65, 0.70, 0.78, 0.9),
        );
        self.surface.draw_text(
            def_in,
            &self.fmt_sub,
            rect_f(82.0, y, self.w - 98.0, 16.0),
            (0.76, 0.80, 0.88, 0.92),
        );
        y += 20.0;
        self.draw_slider_row(
            y,
            if state.has_mic { state.mic_volume } else { 0.0 },
            state.mic_muted || !state.has_mic,
            true,
            DragTarget::Mic,
            HitAction::ToggleMicMute,
        );
        y += 42.0;

        self.surface
            .draw_line(14.0, y - 4.0, self.w - 14.0, y - 4.0, 1.0, (1.0, 1.0, 1.0, 0.10));

        // 3. PER-APP VOLUME MIXER (Spotify, Brave, Discord, System Sounds, ...)
        self.surface.draw_text(
            "APP VOLUME MIXER",
            &self.fmt_sec,
            rect_f(16.0, y + 4.0, 160.0, 16.0),
            (0.65, 0.70, 0.78, 0.9),
        );
        y += 26.0;

        if self.sessions.is_empty() {
            self.surface.draw_text(
                "No active audio apps right now",
                &self.fmt_sub,
                rect_f(16.0, y + 8.0, self.w - 32.0, 20.0),
                (0.60, 0.65, 0.74, 0.9),
            );
            return;
        }

        let max_rows = ((self.h - 44.0 - y) / 48.0).floor().max(1.0) as usize;
        for idx in 0..self.sessions.len().min(max_rows) {
            let (id, name, vol, muted) = {
                let s = &self.sessions[idx];
                (s.id.clone(), s.name.clone(), s.volume, s.muted)
            };

            let row_bg = rect_f(12.0, y, self.w - 24.0, 42.0);
            self.surface
                .fill_rounded_rect(row_bg, 10.0, (1.0, 1.0, 1.0, 0.06));

            // App icon (click to mute/unmute)
            let icon_r = rect_f(row_bg.left + 8.0, row_bg.top + 8.0, 26.0, 26.0);
            if let Some(bmp) = self.gpu_icons.get(&id) {
                self.surface
                    .draw_bitmap(bmp, icon_r, if muted { 0.42 } else { 1.0 });
            } else {
                self.surface
                    .fill_rounded_rect(icon_r, 7.0, (1.0, 1.0, 1.0, 0.12));
                self.surface.draw_text(
                    &name.chars().next().unwrap_or('A').to_string(),
                    &self.fmt_tab,
                    icon_r,
                    (0.95, 0.96, 1.0, 1.0),
                );
            }
            self.hits.push((icon_r, HitAction::ToggleAppMute(idx)));

            // App name + percentage
            self.surface.draw_text(
                &name,
                &self.fmt_name,
                rect_f(row_bg.left + 42.0, row_bg.top + 3.0, 190.0, 18.0),
                if muted {
                    (0.62, 0.65, 0.72, 0.85)
                } else {
                    (0.96, 0.97, 1.0, 1.0)
                },
            );
            let pct_txt = if muted {
                "Muted".to_string()
            } else {
                format!("{}%", (vol * 100.0).round() as i32)
            };
            self.surface.draw_text(
                &pct_txt,
                &self.fmt_pct,
                rect_f(row_bg.right - 56.0, row_bg.top + 3.0, 46.0, 18.0),
                if muted {
                    (0.95, 0.45, 0.45, 1.0)
                } else {
                    (0.86, 0.90, 0.96, 0.95)
                },
            );

            // Per-app tactile capsule slider (matches Control Center Settings)
            let track = rect_f(row_bg.left + 42.0, row_bg.top + 23.0, row_bg.right - row_bg.left - 54.0, 13.0);
            self.draw_slider_bar(track, if muted { 0.0 } else { vol }, DragTarget::App(idx));

            y += 48.0;
        }
    }

    fn draw_brightness_row(&mut self, y: f32, brightness_pct: Option<u8>) {
        let row = rect_f(12.0, y, self.w - 24.0, 36.0);
        self.surface
            .fill_rounded_rect(row, 11.0, (1.0, 1.0, 1.0, 0.055));
        self.surface
            .stroke_rounded_rect(row, 11.0, 0.8, (1.0, 1.0, 1.0, 0.08));

        let supported = brightness_pct.is_some();
        let col = if supported {
            (0.94, 0.96, 1.0, 0.96)
        } else {
            (0.62, 0.66, 0.74, 0.55)
        };
        let cx = row.left + 18.0;
        let cy = row.top + 18.0;
        self.surface.stroke_ellipse(cx, cy, 3.1, 3.1, 1.4, col);
        for i in 0..8 {
            let a = (i as f32 * 45.0).to_radians();
            self.surface.draw_line(
                cx + 4.9 * a.cos(),
                cy + 4.9 * a.sin(),
                cx + 6.7 * a.cos(),
                cy + 6.7 * a.sin(),
                1.35,
                col,
            );
        }

        let track = rect_f(
            row.left + 40.0,
            row.top + 11.0,
            row.right - row.left - 92.0,
            14.0,
        );
        let level = brightness_pct.map(|p| f32::from(p) / 100.0).unwrap_or(0.0);
        self.draw_slider_bar(track, level, DragTarget::Brightness);

        let pct_text = brightness_pct
            .map(|p| format!("{p}%"))
            .unwrap_or_else(|| "N/A".to_string());
        self.surface.draw_text(
            &pct_text,
            &self.fmt_pct,
            rect_f(row.right - 46.0, row.top + 8.0, 38.0, 20.0),
            col,
        );
    }

    fn draw_slider_row(
        &mut self,
        y: f32,
        level: f32,
        muted: bool,
        is_mic: bool,
        target: DragTarget,
        mute_act: HitAction,
    ) {
        let row = rect_f(12.0, y, self.w - 24.0, 36.0);
        self.surface
            .fill_rounded_rect(row, 11.0, (1.0, 1.0, 1.0, 0.055));
        self.surface
            .stroke_rounded_rect(row, 11.0, 0.8, (1.0, 1.0, 1.0, 0.08));

        let btn = rect_f(row.left + 4.0, row.top + 4.0, 28.0, 28.0);
        let col = if muted {
            (0.95, 0.42, 0.42, 1.0)
        } else {
            (0.94, 0.96, 1.0, 0.96)
        };
        if is_mic {
            // Crisp vector microphone glyph
            let cx = btn.left + 14.0;
            let cy = btn.top + 11.0;
            self.surface
                .fill_rounded_rect(rect_f(cx - 3.0, cy - 5.5, 6.0, 10.0), 3.0, col);
            self.surface
                .stroke_rounded_rect(rect_f(cx - 5.5, cy - 2.0, 11.0, 9.5), 5.0, 1.4, col);
            self.surface.draw_line(cx, cy + 7.5, cx, cy + 11.0, 1.4, col);
            self.surface.draw_line(cx - 3.5, cy + 11.0, cx + 3.5, cy + 11.0, 1.4, col);
            if muted {
                self.surface
                    .draw_line(cx - 6.0, cy - 5.0, cx + 6.0, cy + 9.0, 1.6, col);
            }
        } else {
            // Crisp shared vector speaker glyph
            self.surface
                .draw_speaker_icon(btn.left + 6.0, btn.top + 14.0, level, muted, col);
        }
        self.hits.push((btn, mute_act));

        let track = rect_f(row.left + 40.0, row.top + 11.0, row.right - row.left - 92.0, 14.0);
        self.draw_slider_bar(track, if muted { 0.0 } else { level }, target);

        let pct = if muted {
            "Mute".to_string()
        } else {
            format!("{}%", (level * 100.0).round() as i32)
        };
        self.surface.draw_text(
            &pct,
            &self.fmt_pct,
            rect_f(row.right - 46.0, row.top + 8.0, 38.0, 20.0),
            col,
        );
    }

    fn draw_slider_bar(&mut self, track: D2D_RECT_F, val: f32, target: DragTarget) {
        let w = track.right - track.left;
        let h = track.bottom - track.top;
        let r = h * 0.5;
        let v = val.clamp(0.0, 1.0);
        self.surface
            .fill_rounded_rect(track, r, (1.0, 1.0, 1.0, 0.09));
        self.surface
            .stroke_rounded_rect(track, r, 0.8, (1.0, 1.0, 1.0, 0.10));
        let fill_w = (h + (w - h) * v).clamp(h, w);
        self.surface.fill_rounded_rect(
            rect_f(track.left, track.top, fill_w, h),
            r,
            if v <= 0.005 {
                (1.0, 1.0, 1.0, 0.22)
            } else {
                (0.95, 0.96, 0.99, 0.92)
            },
        );
        // Leading-edge tactile knob
        let kx = track.left + fill_w - r;
        let ky = track.top + r;
        let kr = (r - 2.0).max(3.5);
        self.surface.fill_ellipse(kx, ky, kr, kr, (1.0, 1.0, 1.0, 1.0));
        self.surface
            .stroke_ellipse(kx, ky, kr, kr, 0.8, (0.0, 0.0, 0.0, 0.18));
        self.sliders.push(SliderTrack { rect: track, target });
    }

    fn draw_devices_tab(&mut self) {
        let mut y = 58.0;
        self.surface.draw_text(
            "OUTPUT DEVICES (SPEAKERS / HEADPHONES)",
            &self.fmt_sec,
            rect_f(16.0, y, self.w - 32.0, 16.0),
            (0.65, 0.70, 0.78, 0.9),
        );
        y += 22.0;

        let outs = self.outputs.clone();
        for dev in outs.iter().take(4) {
            y = self.draw_device_row(y, dev);
        }

        y += 10.0;
        self.surface
            .draw_line(14.0, y - 4.0, self.w - 14.0, y - 4.0, 1.0, (1.0, 1.0, 1.0, 0.10));
        self.surface.draw_text(
            "INPUT DEVICES (MICROPHONES)",
            &self.fmt_sec,
            rect_f(16.0, y + 4.0, self.w - 32.0, 16.0),
            (0.65, 0.70, 0.78, 0.9),
        );
        y += 26.0;

        let ins = self.inputs.clone();
        for dev in ins.iter().take(4) {
            if y + 36.0 > self.h - 40.0 {
                break;
            }
            y = self.draw_device_row(y, dev);
        }
    }

    fn draw_device_row(&mut self, y: f32, dev: &AudioDeviceInfo) -> f32 {
        let r = rect_f(12.0, y, self.w - 24.0, 34.0);
        let hov = self
            .mouse_pos
            .map(|(mx, my)| point_in_rect(mx, my, r))
            .unwrap_or(false);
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
        self.surface.draw_text(
            &dev.name,
            &self.fmt_name,
            rect_f(r.left + 26.0, r.top + 7.0, r.right - r.left - 36.0, 20.0),
            if dev.is_default {
                (1.0, 1.0, 1.0, 1.0)
            } else {
                (0.84, 0.87, 0.92, 0.95)
            },
        );
        self.hits.push((r, HitAction::SelectDevice(dev.id.clone())));
        y + 39.0
    }
}

fn slider_x_to_frac(x: f32, track: D2D_RECT_F) -> f32 {
    let h = track.bottom - track.top;
    let r = h * 0.5;
    let travel_left = track.left + r;
    let travel_w = ((track.right - r) - travel_left).max(1.0);
    ((x - travel_left) / travel_w).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slider_hit_math_matches_thumb_travel_bounds() {
        let track = rect_f(52.0, 100.0, 252.0, 14.0);
        let r = 7.0;
        assert_eq!(slider_x_to_frac(track.left, track), 0.0);
        assert_eq!(slider_x_to_frac(track.left + r, track), 0.0);
        assert_eq!(slider_x_to_frac(track.right - r, track), 1.0);
        assert_eq!(slider_x_to_frac(track.right, track), 1.0);
        let mid_x = (track.left + r + track.right - r) * 0.5;
        assert!((slider_x_to_frac(mid_x, track) - 0.5).abs() < 1e-5);
    }
}
