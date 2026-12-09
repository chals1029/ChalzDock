use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SpotlightHotkey {
    #[default]
    AltSpace,
    CtrlSpace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreset {
    #[default]
    SmokedObsidian,
    LiquidGlass,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DockPosition {
    #[default]
    Bottom,
    Left,
    Right,
    Top,
}

impl DockPosition {
    pub const ALL: [Self; 4] = [Self::Bottom, Self::Left, Self::Right, Self::Top];

    pub fn is_vertical(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }

    pub fn is_top(self) -> bool {
        matches!(self, Self::Top)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Bottom => "Bottom",
            Self::Left => "Left",
            Self::Right => "Right",
            Self::Top => "Top",
        }
    }
}

pub const MAX_DOCK_STACKS: usize = 4;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedWeatherLocation {
    pub city: String,
    pub region: String,
    pub country: String,
    pub lat: f64,
    pub lon: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DockStackConfig {
    pub id: String,
    pub name: String,
    pub path: String,
}

fn default_true() -> bool {
    true
}

fn default_dock_stacks() -> Vec<DockStackConfig> {
    if let Some(profile) = std::env::var_os("USERPROFILE") {
        let downloads = PathBuf::from(profile).join("Downloads");
        if downloads.is_dir() {
            return vec![DockStackConfig {
                id: "stack:downloads".to_string(),
                name: "Downloads".to_string(),
                path: downloads.to_string_lossy().to_string(),
            }];
        }
    }
    Vec::new()
}

fn default_glass_tint() -> f32 {
    1.0
}

fn default_glass_refraction() -> f32 {
    1.0
}

fn default_glass_dispersion() -> f32 {
    0.45
}

fn default_glass_frost() -> f32 {
    0.35
}

fn default_glass_live_refraction() -> bool {
    false
}

fn default_liquid_lens_enabled() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub smart_auto_hide: bool,
    pub acrylic_backdrop: bool,
    pub dock_corner_radius: f32,
    pub dock_height: f32,
    pub dock_bottom_gap: f32,
    pub dock_opacity: f32,
    #[serde(default)]
    pub dock_position: DockPosition,
    pub magnification_enabled: bool,
    #[serde(default = "default_liquid_lens_enabled")]
    pub liquid_lens_enabled: bool,
    pub auto_check_updates: bool,
    pub magnification_max_scale: f32,
    pub dynamic_island_enabled: bool,
    pub dynamic_island_hide_in_fullscreen: bool,
    pub dynamic_island_opacity: f32,
    pub dynamic_island_scale: f32,
    pub island_notifications_enabled: bool,
    pub island_suppress_native_toasts: bool,
    pub intercept_win_key: bool,
    pub intercept_win_r: bool,
    pub spotlight_hotkey: SpotlightHotkey,
    #[serde(default)]
    pub theme: ThemePreset,
    #[serde(default = "default_glass_tint")]
    pub glass_tint: f32,
    #[serde(default = "default_glass_refraction")]
    pub glass_refraction: f32,
    #[serde(default = "default_glass_dispersion")]
    pub glass_dispersion: f32,
    #[serde(default = "default_glass_frost")]
    pub glass_frost: f32,
    #[serde(default = "default_glass_live_refraction")]
    pub glass_live_refraction: bool,
    #[serde(default = "default_true")]
    pub launch_animation_enabled: bool,
    #[serde(default = "default_true")]
    pub window_preview_enabled: bool,
    #[serde(default)]
    pub weather_location: Option<SavedWeatherLocation>,
    #[serde(default = "default_dock_stacks")]
    pub dock_stacks: Vec<DockStackConfig>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            smart_auto_hide: true,
            acrylic_backdrop: false,
            dock_corner_radius: 14.0,
            dock_height: 48.0,
            dock_bottom_gap: 8.0,
            dock_opacity: 0.76,
            dock_position: DockPosition::Bottom,
            magnification_enabled: true,
            liquid_lens_enabled: true,
            auto_check_updates: true,
            magnification_max_scale: 1.48,
            dynamic_island_enabled: true,
            dynamic_island_hide_in_fullscreen: true,
            dynamic_island_opacity: 0.84,
            dynamic_island_scale: 1.0,
            island_notifications_enabled: true,
            island_suppress_native_toasts: true,
            intercept_win_key: true,
            intercept_win_r: true,
            spotlight_hotkey: SpotlightHotkey::AltSpace,
            theme: ThemePreset::SmokedObsidian,
            glass_tint: 1.0,
            glass_refraction: 1.0,
            glass_dispersion: 0.45,
            glass_frost: 0.35,
            glass_live_refraction: false,
            launch_animation_enabled: true,
            window_preview_enabled: true,
            weather_location: None,
            dock_stacks: default_dock_stacks(),
        }
    }
}

impl AppConfig {
    pub fn is_liquid_glass(&self) -> bool {
        self.theme == ThemePreset::LiquidGlass
    }

    pub fn select_theme(&mut self, preset: ThemePreset) {
        self.theme = preset;
        self.glass_tint = 1.0;
        self.acrylic_backdrop = false;
        self.glass_live_refraction = false;
    }

    pub fn reset_theme_glass(&mut self) {
        self.glass_tint = 1.0;
        self.glass_refraction = 1.0;
        self.glass_dispersion = 0.45;
        self.glass_frost = 0.35;
        self.glass_live_refraction = false;
        self.dock_opacity = 0.76;
        self.dynamic_island_opacity = 0.84;
        self.acrylic_backdrop = false;
    }

    pub fn clamped(&self) -> Self {
        let mut config = self.clone();
        config.clamp_in_place();
        config
    }

    pub fn clamp_in_place(&mut self) {
        let defaults = Self::default();
        self.dock_height = clamp_finite(self.dock_height, defaults.dock_height, 38.0, 64.0);
        self.dock_corner_radius = clamp_finite(
            self.dock_corner_radius,
            defaults.dock_corner_radius,
            6.0,
            22.0,
        );
        self.dock_bottom_gap =
            clamp_finite(self.dock_bottom_gap, defaults.dock_bottom_gap, 0.0, 24.0);
        self.dock_opacity = clamp_finite(self.dock_opacity, defaults.dock_opacity, 0.35, 0.95);
        self.magnification_max_scale = clamp_finite(
            self.magnification_max_scale,
            defaults.magnification_max_scale,
            1.10,
            1.80,
        );
        self.dynamic_island_opacity = clamp_finite(
            self.dynamic_island_opacity,
            defaults.dynamic_island_opacity,
            0.45,
            0.95,
        );
        self.dynamic_island_scale = clamp_finite(
            self.dynamic_island_scale,
            defaults.dynamic_island_scale,
            0.80,
            1.25,
        );
        self.glass_tint = clamp_finite(self.glass_tint, defaults.glass_tint, 0.50, 1.35);
        self.glass_refraction =
            clamp_finite(self.glass_refraction, defaults.glass_refraction, 0.0, 2.0);
        self.glass_dispersion =
            clamp_finite(self.glass_dispersion, defaults.glass_dispersion, 0.0, 1.5);
        self.glass_frost = clamp_finite(self.glass_frost, defaults.glass_frost, 0.0, 1.0);
        if let Some(loc) = &self.weather_location {
            if !loc.lat.is_finite() || !loc.lon.is_finite() {
                self.weather_location = None;
            }
        }
        self.dock_stacks.retain(|s| !s.path.trim().is_empty());
        self.dock_stacks.truncate(MAX_DOCK_STACKS);
    }

    pub fn config_path() -> PathBuf {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("ChalzDock").join("config.json")
    }

    pub fn load_with_first_run() -> (Self, bool) {
        let primary = Self::config_path();
        let legacy = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .map(|b| b.join("SmokedDock").join("config.json"));
        Self::load_from_paths(&primary, legacy.as_deref())
    }

    fn load_from_paths(
        primary: &std::path::Path,
        legacy: Option<&std::path::Path>,
    ) -> (Self, bool) {
        if let Ok(raw) = fs::read_to_string(primary) {
            if let Ok(parsed) = serde_json::from_str::<Self>(&raw) {
                return (parsed.clamped(), false);
            }
        }
        // Seamless one-time migration from earlier SmokedDock config if present
        if let Some(legacy_path) = legacy {
            if let Ok(raw) = fs::read_to_string(legacy_path) {
                if let Ok(parsed) = serde_json::from_str::<Self>(&raw) {
                    let config = parsed.clamped();
                    config.save_to(primary);
                    return (config, false);
                }
            }
        }
        let cfg = Self::default();
        cfg.save_to(primary);
        (cfg, true)
    }

    pub fn save(&self) {
        self.save_to(&Self::config_path());
    }

    fn save_to(&self, path: &std::path::Path) {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, json);
        }
    }
}

fn clamp_finite(value: f32, default: f32, min: f32, max: f32) -> f32 {
    if !value.is_finite() {
        return default;
    }
    value.clamp(min, max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_json_defaults_keyboard_shortcuts() {
        let config: AppConfig = serde_json::from_str(r#"{"dock_height":52}"#).unwrap();

        assert!(config.intercept_win_key);
        assert!(config.intercept_win_r);
        assert_eq!(config.spotlight_hotkey, SpotlightHotkey::AltSpace);
        assert_eq!(config.dock_height, 52.0);
    }

    #[test]
    fn keyboard_shortcut_preferences_round_trip() {
        let config = AppConfig {
            intercept_win_key: false,
            intercept_win_r: false,
            spotlight_hotkey: SpotlightHotkey::CtrlSpace,
            ..AppConfig::default()
        };

        let json = serde_json::to_value(config).unwrap();
        assert_eq!(json["spotlight_hotkey"], "ctrl_space");
        let restored: AppConfig = serde_json::from_value(json).unwrap();

        assert!(!restored.intercept_win_key);
        assert!(!restored.intercept_win_r);
        assert_eq!(restored.spotlight_hotkey, SpotlightHotkey::CtrlSpace);
    }

    #[test]
    fn legacy_json_defaults_liquid_lens_and_update_checks_on() {
        let config: AppConfig =
            serde_json::from_str(r#"{"magnification_enabled":false,"icon_wiggle_enabled":false}"#)
                .unwrap();

        assert!(config.liquid_lens_enabled);
        assert!(config.auto_check_updates);
        assert!(!config.magnification_enabled);

        let disabled: AppConfig =
            serde_json::from_str(r#"{"liquid_lens_enabled":false}"#).unwrap();
        assert!(!disabled.liquid_lens_enabled);
    }

    #[test]
    fn dynamic_island_scale_defaults_to_one() {
        assert_eq!(AppConfig::default().dynamic_island_scale, 1.0);
    }

    #[test]
    fn legacy_json_defaults_dynamic_island_scale_to_one() {
        let config: AppConfig = serde_json::from_str(r#"{"dock_height":52}"#).unwrap();

        assert_eq!(config.dynamic_island_scale, 1.0);
        assert_eq!(config.dock_height, 52.0);
    }

    #[test]
    fn island_notifications_and_native_toast_suppression_default_on() {
        let config = AppConfig::default();

        assert!(config.island_notifications_enabled);
        assert!(config.island_suppress_native_toasts);
    }

    #[test]
    fn legacy_json_defaults_notification_settings_on() {
        let config: AppConfig =
            serde_json::from_str(r#"{"dynamic_island_enabled":false}"#).unwrap();

        assert!(config.island_notifications_enabled);
        assert!(config.island_suppress_native_toasts);
        assert!(!config.dynamic_island_enabled);
    }

    #[test]
    fn clamped_config_limits_layout_values_and_defaults_non_finite_values() {
        let defaults = AppConfig::default();
        for (input, expected) in [
            (-100.0, [38.0, 6.0, 0.0, 0.35, 1.10, 0.45, 0.80]),
            (100.0, [64.0, 22.0, 24.0, 0.95, 1.80, 0.95, 1.25]),
            (f32::NAN, layout_values(&defaults)),
            (f32::INFINITY, layout_values(&defaults)),
            (f32::NEG_INFINITY, layout_values(&defaults)),
        ] {
            let original = AppConfig {
                dock_height: input,
                dock_corner_radius: input,
                dock_bottom_gap: input,
                dock_opacity: input,
                magnification_max_scale: input,
                dynamic_island_opacity: input,
                dynamic_island_scale: input,
                ..defaults.clone()
            };

            assert_eq!(
                layout_values(&original.clamped()),
                expected,
                "input {input}"
            );
        }
    }

    #[test]
    fn load_from_paths_flags_first_run_once_and_persists_config() {
        let dir = std::env::temp_dir().join(format!(
            "chalzdock_cfg_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let primary = dir.join("config.json");

        let (_cfg1, first_run_1) = AppConfig::load_from_paths(&primary, None);
        assert!(first_run_1);
        assert!(primary.is_file());

        let (_cfg2, first_run_2) = AppConfig::load_from_paths(&primary, None);
        assert!(!first_run_2);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_json_defaults_theme_and_glass_tint() {
        let config: AppConfig = serde_json::from_str(r#"{"dock_height":52}"#).unwrap();

        assert_eq!(config.theme, ThemePreset::SmokedObsidian);
        assert_eq!(config.glass_tint, 1.0);
        assert_eq!(config.glass_refraction, 1.0);
        assert_eq!(config.glass_dispersion, 0.45);
        assert_eq!(config.glass_frost, 0.35);
        assert!(!config.glass_live_refraction);
        assert!(!config.is_liquid_glass());
    }

    #[test]
    fn theme_preset_serde_round_trip() {
        for (preset, expected_str) in [
            (ThemePreset::SmokedObsidian, "smoked_obsidian"),
            (ThemePreset::LiquidGlass, "liquid_glass"),
        ] {
            let config = AppConfig {
                theme: preset,
                glass_tint: 1.15,
                glass_refraction: 1.45,
                glass_dispersion: 0.80,
                glass_frost: 0.62,
                glass_live_refraction: true,
                ..AppConfig::default()
            };
            let json = serde_json::to_value(config).unwrap();
            assert_eq!(json["theme"], expected_str);
            let restored: AppConfig = serde_json::from_value(json).unwrap();
            assert_eq!(restored.theme, preset);
            assert!((restored.glass_tint - 1.15).abs() < 1e-6);
            assert!((restored.glass_refraction - 1.45).abs() < 1e-6);
            assert!((restored.glass_dispersion - 0.80).abs() < 1e-6);
            assert!((restored.glass_frost - 0.62).abs() < 1e-6);
            assert!(restored.glass_live_refraction);
            assert_eq!(restored.is_liquid_glass(), preset == ThemePreset::LiquidGlass);
        }
    }

    #[test]
    fn glass_tint_clamping_limits_and_non_finite_defaults() {
        let low = AppConfig {
            glass_tint: 0.10,
            glass_refraction: -1.0,
            glass_dispersion: -0.5,
            glass_frost: -0.2,
            ..AppConfig::default()
        }
        .clamped();
        assert_eq!(low.glass_tint, 0.50);
        assert_eq!(low.glass_refraction, 0.0);
        assert_eq!(low.glass_dispersion, 0.0);
        assert_eq!(low.glass_frost, 0.0);

        let high = AppConfig {
            glass_tint: 2.50,
            glass_refraction: 9.0,
            glass_dispersion: 5.0,
            glass_frost: 3.0,
            ..AppConfig::default()
        }
        .clamped();
        assert_eq!(high.glass_tint, 1.35);
        assert_eq!(high.glass_refraction, 2.0);
        assert_eq!(high.glass_dispersion, 1.5);
        assert_eq!(high.glass_frost, 1.0);

        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let fixed = AppConfig {
                glass_tint: bad,
                glass_refraction: bad,
                glass_dispersion: bad,
                glass_frost: bad,
                ..AppConfig::default()
            }
            .clamped();
            assert_eq!(fixed.glass_tint, 1.0);
            assert_eq!(fixed.glass_refraction, 1.0);
            assert_eq!(fixed.glass_dispersion, 0.45);
            assert_eq!(fixed.glass_frost, 0.35);
        }
    }

    #[test]
    fn select_theme_and_reset_theme_glass_update_expected_fields() {
        let mut cfg = AppConfig {
            dock_opacity: 0.50,
            dynamic_island_opacity: 0.55,
            glass_tint: 1.30,
            glass_refraction: 1.75,
            glass_dispersion: 1.10,
            glass_frost: 0.85,
            glass_live_refraction: false,
            ..AppConfig::default()
        };

        cfg.select_theme(ThemePreset::LiquidGlass);
        assert_eq!(cfg.theme, ThemePreset::LiquidGlass);
        assert!(cfg.is_liquid_glass());
        assert_eq!(cfg.glass_tint, 1.0);
        assert!(!cfg.acrylic_backdrop);

        cfg.glass_tint = 0.72;
        cfg.glass_refraction = 0.30;
        cfg.glass_dispersion = 1.25;
        cfg.glass_frost = 0.90;
        cfg.glass_live_refraction = true;
        cfg.dock_opacity = 0.45;
        cfg.dynamic_island_opacity = 0.60;
        cfg.acrylic_backdrop = true;
        cfg.reset_theme_glass();
        assert_eq!(cfg.theme, ThemePreset::LiquidGlass);
        assert_eq!(cfg.glass_tint, 1.0);
        assert_eq!(cfg.glass_refraction, 1.0);
        assert_eq!(cfg.glass_dispersion, 0.45);
        assert_eq!(cfg.glass_frost, 0.35);
        assert!(!cfg.glass_live_refraction);
        assert_eq!(cfg.dock_opacity, 0.76);
        assert_eq!(cfg.dynamic_island_opacity, 0.84);
        assert!(!cfg.acrylic_backdrop);

        cfg.select_theme(ThemePreset::SmokedObsidian);
        assert_eq!(cfg.theme, ThemePreset::SmokedObsidian);
        assert!(!cfg.is_liquid_glass());
        assert_eq!(cfg.glass_tint, 1.0);
        assert!(!cfg.acrylic_backdrop);
        assert!(!cfg.glass_live_refraction);

        cfg.acrylic_backdrop = true;
        cfg.glass_tint = 1.25;
        cfg.glass_refraction = 1.80;
        cfg.glass_dispersion = 0.95;
        cfg.glass_frost = 0.15;
        cfg.glass_live_refraction = true;
        cfg.reset_theme_glass();
        assert_eq!(cfg.glass_tint, 1.0);
        assert_eq!(cfg.glass_refraction, 1.0);
        assert_eq!(cfg.glass_dispersion, 0.45);
        assert_eq!(cfg.glass_frost, 0.35);
        assert!(!cfg.glass_live_refraction);
        assert!(!cfg.acrylic_backdrop);
    }

    #[test]
    fn legacy_json_defaults_dock_position_to_bottom() {
        let config: AppConfig = serde_json::from_str(r#"{"dock_height":52}"#).unwrap();

        assert_eq!(config.dock_position, DockPosition::Bottom);
        assert!(!config.dock_position.is_vertical());
        assert!(!config.dock_position.is_top());
    }

    #[test]
    fn dock_position_serde_round_trip_and_helpers() {
        for (pos, expected_str, is_vert, is_top) in [
            (DockPosition::Bottom, "bottom", false, false),
            (DockPosition::Left, "left", true, false),
            (DockPosition::Right, "right", true, false),
            (DockPosition::Top, "top", false, true),
        ] {
            let config = AppConfig {
                dock_position: pos,
                ..AppConfig::default()
            };
            let json = serde_json::to_value(config).unwrap();
            assert_eq!(json["dock_position"], expected_str);
            let restored: AppConfig = serde_json::from_value(json).unwrap();
            assert_eq!(restored.dock_position, pos);
            assert_eq!(restored.dock_position.is_vertical(), is_vert);
            assert_eq!(restored.dock_position.is_top(), is_top);
        }
    }

    #[test]
    fn launch_anim_preview_weather_and_stacks_defaults_and_legacy_json() {
        let defaults = AppConfig::default();
        assert!(defaults.launch_animation_enabled);
        assert!(defaults.window_preview_enabled);
        assert!(defaults.weather_location.is_none());
        assert!(defaults.dock_stacks.len() <= MAX_DOCK_STACKS);

        let legacy: AppConfig = serde_json::from_str(r#"{"dock_height":52}"#).unwrap();
        assert!(legacy.launch_animation_enabled);
        assert!(legacy.window_preview_enabled);
        assert!(legacy.weather_location.is_none());
        assert_eq!(legacy.dock_stacks, default_dock_stacks());
    }

    #[test]
    fn weather_location_and_dock_stacks_round_trip_and_clamp() {
        let loc = SavedWeatherLocation {
            city: "Tokyo".to_string(),
            region: "Tokyo".to_string(),
            country: "Japan".to_string(),
            lat: 35.6762,
            lon: 139.6503,
        };
        let stacks = vec![
            DockStackConfig {
                id: "stack:downloads".to_string(),
                name: "Downloads".to_string(),
                path: r"C:\Users\demo\Downloads".to_string(),
            },
            DockStackConfig {
                id: "stack:docs".to_string(),
                name: "Documents".to_string(),
                path: r"C:\Users\demo\Documents".to_string(),
            },
        ];
        let cfg = AppConfig {
            launch_animation_enabled: false,
            window_preview_enabled: false,
            weather_location: Some(loc.clone()),
            dock_stacks: stacks.clone(),
            ..AppConfig::default()
        };

        let json = serde_json::to_string(&cfg).unwrap();
        let restored: AppConfig = serde_json::from_str(&json).unwrap();
        assert!(!restored.launch_animation_enabled);
        assert!(!restored.window_preview_enabled);
        assert_eq!(restored.weather_location, Some(loc));
        assert_eq!(restored.dock_stacks, stacks);

        // Clamp drops empty paths and caps dock_stacks at MAX_DOCK_STACKS (4)
        let overcrowded = AppConfig {
            dock_stacks: vec![
                DockStackConfig { id: "s0".into(), name: "Empty".into(), path: "   ".into() },
                DockStackConfig { id: "s1".into(), name: "One".into(), path: r"C:\1".into() },
                DockStackConfig { id: "s2".into(), name: "Two".into(), path: r"C:\2".into() },
                DockStackConfig { id: "s3".into(), name: "Three".into(), path: r"C:\3".into() },
                DockStackConfig { id: "s4".into(), name: "Four".into(), path: r"C:\4".into() },
                DockStackConfig { id: "s5".into(), name: "Five".into(), path: r"C:\5".into() },
            ],
            ..AppConfig::default()
        }
        .clamped();
        assert_eq!(overcrowded.dock_stacks.len(), MAX_DOCK_STACKS);
        assert_eq!(overcrowded.dock_stacks[0].id, "s1");
        assert_eq!(overcrowded.dock_stacks[3].id, "s4");
    }

    fn layout_values(config: &AppConfig) -> [f32; 7] {
        [
            config.dock_height,
            config.dock_corner_radius,
            config.dock_bottom_gap,
            config.dock_opacity,
            config.magnification_max_scale,
            config.dynamic_island_opacity,
            config.dynamic_island_scale,
        ]
    }
}
