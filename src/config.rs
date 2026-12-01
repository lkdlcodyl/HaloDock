//! User settings, stored as JSON in the platform config directory and edited from the
//! settings window.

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
    /// Show the battery level on the dock's light ring.
    pub dock_light_sync: bool,
    pub light: LightConfig,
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
            dock_light_sync: true,
            light: LightConfig::default(),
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
            .join("DockBat")
            .join("config.json")
    }

    /// Loads the settings, creating the file with defaults the first time.
    pub fn load() -> Self {
        let path = Self::path();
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
