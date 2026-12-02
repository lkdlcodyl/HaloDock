//! User settings, stored as JSON in the platform config directory and edited from the
//! settings window.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::color::{self, Rgb, Stop};

pub const MIN_INTERVAL: u32 = 1;
pub const MAX_INTERVAL: u32 = 1440;
pub const MIN_BRIGHTNESS: u8 = 5;
pub const MAX_STOPS: usize = 8;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Minutes between two readings.
    pub interval_minutes: u32,
    /// Show the gauge with the battery level in the menu bar / notification area. When off
    /// nothing is shown there; opening the app again brings up the settings. (Up to 0.2 a
    /// `tray_percent` setting only hid the number; it is ignored, so nobody loses the icon.)
    pub tray_visible: bool,
    /// Halo Dock manages the dock's light ring. When false the ring is left as it is.
    pub dock_light_sync: bool,
    /// What the light ring shows.
    pub dock_mode: DockMode,
    /// Battery colour scheme, used by the dock in battery mode and by the mouse when it
    /// follows the battery.
    pub light: LightConfig,
    /// The dock's effect in effect mode (`EffectKind::Reactive` is not offered: no buttons).
    pub dock_effect: ZoneLight,
    pub mouse_light: MouseLightConfig,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DockMode {
    /// The battery level as a colour of `light`.
    #[default]
    Battery,
    /// A lighting effect of the user's choice.
    Effect,
}

/// Lighting of the mouse itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MouseLightConfig {
    /// Halo Dock manages the mouse lighting. When false the mouse is left exactly as it is.
    pub enabled: bool,
    /// Set each zone (scroll wheel, logo, ...) separately instead of all at once.
    pub per_zone: bool,
    /// Used for every zone when `per_zone` is off, and for zones without their own entry.
    pub all: ZoneLight,
    /// Per-zone settings, keyed by zone name (see `device::zones`).
    pub zones: BTreeMap<String, ZoneLight>,
    /// Show the battery level in the dock's colour scheme instead of the chosen effect.
    pub follow_battery: bool,
    /// Switch the lights off below `low_battery_below` percent (unless charging).
    pub low_battery_off: bool,
    pub low_battery_below: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectKind {
    Off,
    Static,
    Breathing,
    BreathingDual,
    BreathingRandom,
    Spectrum,
    Reactive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ZoneLight {
    pub effect: EffectKind,
    pub color: Rgb,
    /// Second colour of the two-colour breathing effect.
    pub color2: Rgb,
    /// How long the reactive effect stays lit: 1 (short) ..= 4 (long).
    pub speed: u8,
    /// Percent.
    pub brightness: u8,
}

impl Default for MouseLightConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            per_zone: false,
            all: ZoneLight::default(),
            zones: BTreeMap::new(),
            follow_battery: false,
            low_battery_off: false,
            low_battery_below: 20,
        }
    }
}

impl Default for ZoneLight {
    fn default() -> Self {
        Self {
            effect: EffectKind::Static,
            color: Rgb([0x00, 0xE1, 0xFF]),
            color2: Rgb([0xFF, 0x2B, 0xD6]),
            speed: 2,
            brightness: 100,
        }
    }
}

impl ZoneLight {
    fn sanitize(&mut self) {
        self.speed = self.speed.clamp(1, 4);
        self.brightness = self.brightness.min(100);
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LightConfig {
    /// A built-in scheme id (see `color::PRESETS`) or "custom".
    pub scheme: String,
    /// Stops used when `scheme` is "custom".
    pub custom: Vec<Stop>,
    /// Blend between stops (true) or switch colour at each stop (false).
    pub smooth: bool,
    /// Light ring brightness, percent.
    pub brightness: u8,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            interval_minutes: 5,
            tray_visible: true,
            dock_light_sync: true,
            dock_mode: DockMode::Battery,
            light: LightConfig::default(),
            dock_effect: ZoneLight {
                effect: EffectKind::Spectrum,
                ..ZoneLight::default()
            },
            mouse_light: MouseLightConfig::default(),
        }
    }
}

impl Default for LightConfig {
    fn default() -> Self {
        Self {
            scheme: color::PRESETS[0].id.into(),
            custom: color::PRESETS[0].stops.to_vec(),
            smooth: true,
            brightness: 100,
        }
    }
}

impl LightConfig {
    pub fn stops(&self) -> &[Stop] {
        match color::preset(&self.scheme) {
            Some(p) => p.stops,
            None => &self.custom,
        }
    }

    /// The colour for `percent`, before brightness.
    pub fn color(&self, percent: u8) -> Rgb {
        color::color_at(self.stops(), percent, self.smooth)
    }

    /// The LED values to send to the dock for `percent`.
    pub fn dock_color(&self, percent: u8) -> Rgb {
        self.color(percent).to_led(self.brightness)
    }
}

impl Config {
    pub fn path() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("HaloDock")
            .join("config.json")
    }

    /// Where versions up to 0.2 (called DockBat) kept the settings.
    fn legacy_path() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("DockBat")
            .join("config.json")
    }

    /// Loads the settings, creating the file with defaults the first time (or taking over the
    /// settings of the app's previous name).
    pub fn load() -> Self {
        let path = Self::path();
        if !path.exists() && Self::legacy_path().exists() {
            if let Some(dir) = path.parent() {
                let _ = fs::create_dir_all(dir);
            }
            let _ = fs::copy(Self::legacy_path(), &path);
        }
        match fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str::<Config>(&text)
                .unwrap_or_default()
                .sanitized(),
            Err(_) => {
                let cfg = Config::default();
                let _ = cfg.save();
                cfg
            }
        }
    }

    pub fn save(&self) -> std::io::Result<()> {
        let path = Self::path();
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(
            path,
            serde_json::to_string_pretty(self).expect("config serializes"),
        )
    }

    pub fn modified() -> Option<SystemTime> {
        fs::metadata(Self::path()).and_then(|m| m.modified()).ok()
    }

    /// Brings any value (from the file or the settings page) into range.
    pub fn sanitized(mut self) -> Self {
        self.interval_minutes = self.interval_minutes.clamp(MIN_INTERVAL, MAX_INTERVAL);
        let l = &mut self.light;
        l.brightness = l.brightness.clamp(MIN_BRIGHTNESS, 100);
        if l.scheme != "custom" && color::preset(&l.scheme).is_none() {
            l.scheme = color::PRESETS[0].id.into();
        }
        for s in &mut l.custom {
            s.percent = s.percent.min(100);
        }
        l.custom.sort_by_key(|s| s.percent);
        l.custom.dedup_by_key(|s| s.percent);
        l.custom.truncate(MAX_STOPS);
        if l.custom.is_empty() {
            l.custom = color::PRESETS[0].stops.to_vec();
        }
        self.dock_effect.sanitize();
        if self.dock_effect.effect == EffectKind::Reactive {
            self.dock_effect.effect = EffectKind::Static;
        }
        let m = &mut self.mouse_light;
        m.low_battery_below = m.low_battery_below.clamp(1, 99);
        m.all.sanitize();
        m.zones.values_mut().for_each(ZoneLight::sanitize);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_or_old_file_uses_defaults_and_clamps() {
        // An old-format file (fixed thresholds) still loads.
        let cfg: Config = serde_json::from_str(
            r#"{"interval_minutes": 0, "light": {"red_below": 20, "brightness": 0}}"#,
        )
        .unwrap();
        let cfg = cfg.sanitized();
        assert_eq!(cfg.interval_minutes, 1);
        assert_eq!(cfg.light.brightness, MIN_BRIGHTNESS);
        assert_eq!(cfg.light.scheme, "classic");
    }

    #[test]
    fn custom_stops_are_sorted_and_deduplicated() {
        let cfg: Config = serde_json::from_str(
            r##"{"light": {"scheme": "custom", "custom": [
                {"percent": 80, "color": "#00ff00"},
                {"percent": 120, "color": "#0000ff"},
                {"percent": 10, "color": "#ff0000"},
                {"percent": 80, "color": "#ffffff"}]}}"##,
        )
        .unwrap();
        let p: Vec<u8> = cfg
            .sanitized()
            .light
            .custom
            .iter()
            .map(|s| s.percent)
            .collect();
        assert_eq!(p, vec![10, 80, 100]);
    }
}
