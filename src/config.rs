use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub smart_auto_hide: bool,
    pub acrylic_backdrop: bool,
    pub dock_corner_radius: f32,
    pub dock_height: f32,
    pub dock_bottom_gap: f32,
    pub dock_opacity: f32,
    pub magnification_enabled: bool,
    pub magnification_max_scale: f32,
    pub dynamic_island_enabled: bool,
    pub dynamic_island_hide_in_fullscreen: bool,
    pub dynamic_island_opacity: f32,
    pub dynamic_island_scale: f32,
    pub island_notifications_enabled: bool,
    pub island_suppress_native_toasts: bool,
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
            magnification_enabled: true,
            magnification_max_scale: 1.48,
            dynamic_island_enabled: true,
            dynamic_island_hide_in_fullscreen: true,
            dynamic_island_opacity: 0.84,
            dynamic_island_scale: 1.0,
            island_notifications_enabled: true,
            island_suppress_native_toasts: true,
        }
    }
}

impl AppConfig {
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
    }

    pub fn config_path() -> PathBuf {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("ChalzDock").join("config.json")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(parsed) = serde_json::from_str::<Self>(&raw) {
                return parsed.clamped();
            }
        }
        // Seamless one-time migration from earlier SmokedDock config if present
        if let Some(base) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
            let legacy = base.join("SmokedDock").join("config.json");
            if let Ok(raw) = fs::read_to_string(&legacy) {
                if let Ok(parsed) = serde_json::from_str::<Self>(&raw) {
                    let config = parsed.clamped();
                    config.save();
                    return config;
                }
            }
        }
        let cfg = Self::default();
        cfg.save();
        cfg
    }

    pub fn save(&self) {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(&path, json);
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
