//! Battery-level colour schemes: a list of (percent, colour) stops, blended smoothly in the
//! OKLab colour space (so e.g. green → red does not pass through a muddy brown) or used as
//! hard steps.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb(pub [u8; 3]);

impl Rgb {
    pub fn hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.0[0], self.0[1], self.0[2])
    }

    pub fn parse(s: &str) -> Option<Self> {
        let s = s.strip_prefix('#').unwrap_or(s);
        if s.len() != 6 {
            return None;
        }
        let n = u32::from_str_radix(s, 16).ok()?;
        Some(Rgb([(n >> 16) as u8, (n >> 8) as u8, n as u8]))
    }

    /// Scales the colour; `percent` is 0..=100.
    pub fn dimmed(self, percent: u8) -> Self {
        let f = |c: u8| ((c as u32 * percent.min(100) as u32 + 50) / 100) as u8;
        Rgb([f(self.0[0]), f(self.0[1]), f(self.0[2])])
    }

    /// The value to send to the dock's LEDs. Colours here are sRGB, the gamma-encoded values
    /// screens and colour pickers use, but the LEDs dim linearly; sent as-is, small channels
    /// glow far too strongly (a green with a little blue reads as cyan on the ring). So the
    /// colour is dimmed by `brightness` percent (in sRGB, so the slider feels even) and then
    /// converted to linear light.
    pub fn to_led(self, brightness: u8) -> Self {
        Rgb(self
            .dimmed(brightness)
            .0
            .map(|c| (srgb_to_linear(c) * 255.0).round() as u8))
    }
}

/// Hardware brightness value (0..=255) for a brightness slider at `percent`. LEDs dim
/// linearly, so the slider position is treated like an sRGB level to make it feel even.
pub fn led_level(percent: u8) -> u8 {
    let srgb = (percent.min(100) as u32 * 255 / 100) as u8;
    (srgb_to_linear(srgb) * 255.0).round() as u8
}

impl Serialize for Rgb {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.hex())
    }
}

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Rgb::parse(&s).ok_or_else(|| serde::de::Error::custom(format!("bad colour {s:?}")))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stop {
    pub percent: u8,
    pub color: Rgb,
}

const fn stop(percent: u8, hex: u32) -> Stop {
    Stop {
        percent,
        color: Rgb([(hex >> 16) as u8, (hex >> 8) as u8, hex as u8]),
    }
}

pub struct Preset {
    pub id: &'static str,
    pub stops: &'static [Stop],
}

/// Built-in schemes. Names are translated in the settings page.
pub const PRESETS: &[Preset] = &[
    // Green through lime, yellow, amber and orange to red.
    Preset {
        id: "classic",
        stops: &[
            stop(0, 0xFF1A1A),
            stop(15, 0xFF4D00),
            stop(35, 0xFF9900),
            stop(55, 0xFFD500),
            stop(75, 0x8CE600),
            stop(100, 0x00E05A),
        ],
    },
    // Cyan through blue and violet to magenta and a hot pink-red.
    Preset {
        id: "aurora",
        stops: &[
            stop(0, 0xFF0844),
            stop(20, 0xFF2BD6),
            stop(45, 0x8A3CFF),
            stop(70, 0x3D7BFF),
            stop(100, 0x00E1FF),
        ],
    },
    // Warm white-gold cooling to amber, orange and deep red, like a fire burning down.
    Preset {
        id: "ember",
        stops: &[
            stop(0, 0xB30000),
            stop(25, 0xFF2A00),
            stop(55, 0xFF7A00),
            stop(80, 0xFFB238),
            stop(100, 0xFFE2A8),
        ],
    },
];

pub fn preset(id: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.id == id)
}

/// Colour for `percent`. `stops` must be sorted by percent and non-empty.
pub fn color_at(stops: &[Stop], percent: u8, smooth: bool) -> Rgb {
    let first = stops[0];
    if percent <= first.percent {
        return first.color;
    }
    if !smooth {
        // Each stop's colour applies from its own level up to the next stop.
        return stops
            .iter()
            .rev()
            .find(|s| s.percent <= percent)
            .unwrap_or(&first)
            .color;
    }
    for pair in stops.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if percent <= b.percent {
            let span = (b.percent - a.percent).max(1) as f32;
            return mix(a.color, b.color, (percent - a.percent) as f32 / span);
        }
    }
    stops[stops.len() - 1].color
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let (la, lb) = (to_oklab(a), to_oklab(b));
    let l = [0, 1, 2].map(|i| la[i] + (lb[i] - la[i]) * t);
    from_oklab(l)
}

fn srgb_to_linear(c: u8) -> f32 {
    let c = c as f32 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(c: f32) -> u8 {
    let c = c.clamp(0.0, 1.0);
    let s = if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0).round() as u8
}

fn to_oklab(c: Rgb) -> [f32; 3] {
    let [r, g, b] = c.0.map(srgb_to_linear);
    let l = (0.412_221_47 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

fn from_oklab([l, a, b]: [f32; 3]) -> Rgb {
    let l_ = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m_ = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s_ = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    Rgb([
        linear_to_srgb(4.076_741_7 * l_ - 3.307_711_6 * m_ + 0.230_969_94 * s_),
        linear_to_srgb(-1.268_438 * l_ + 2.609_757_4 * m_ - 0.341_319_38 * s_),
        linear_to_srgb(-0.004_196_086_3 * l_ - 0.703_418_6 * m_ + 1.707_614_7 * s_),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trip() {
        assert_eq!(Rgb::parse("#ff8000"), Some(Rgb([255, 128, 0])));
        assert_eq!(Rgb([1, 2, 255]).hex(), "#0102ff");
        assert_eq!(Rgb::parse("nope"), None);
    }

    #[test]
    fn oklab_round_trip_is_exact_enough() {
        for c in [
            Rgb([255, 0, 0]),
            Rgb([0, 224, 90]),
            Rgb([18, 52, 86]),
            Rgb([255, 255, 255]),
        ] {
            let back = from_oklab(to_oklab(c));
            for i in 0..3 {
                assert!(
                    (back.0[i] as i32 - c.0[i] as i32).abs() <= 1,
                    "{c:?} -> {back:?}"
                );
            }
        }
    }

    #[test]
    fn gradient_hits_stops_and_clamps() {
        let s = PRESETS[0].stops;
        assert_eq!(color_at(s, 100, true), s[s.len() - 1].color);
        assert_eq!(color_at(s, 0, true), s[0].color);
        assert_eq!(color_at(s, 55, true), Rgb([0xFF, 0xD5, 0x00]));
    }

    #[test]
    fn stepped_mode_uses_lower_stop() {
        let s = PRESETS[0].stops;
        assert_eq!(color_at(s, 54, false), s[2].color);
        assert_eq!(color_at(s, 55, false), s[3].color);
    }

    #[test]
    fn dimming() {
        assert_eq!(Rgb([200, 100, 0]).dimmed(50), Rgb([100, 50, 0]));
    }

    #[test]
    fn led_values_are_linear() {
        // Pure channels are unchanged; the blue in the classic green drops to a trace.
        assert_eq!(Rgb([255, 0, 255]).to_led(100), Rgb([255, 0, 255]));
        assert_eq!(Rgb([0x00, 0xE0, 0x5A]).to_led(100), Rgb([0, 190, 26]));
    }

    /// The settings page re-implements `color_at` in JavaScript; these values were checked
    /// against it, so a change here must be mirrored in settings.html.
    #[test]
    fn matches_settings_page_samples() {
        let got: Vec<String> = [(0usize, 65u8), (1, 58), (2, 90)]
            .iter()
            .map(|&(i, p)| color_at(PRESETS[i].stops, p, true).hex())
            .collect();
        assert_eq!(got, ["#ccdf00", "#6c62ff", "#ffca77"]);
    }
}
