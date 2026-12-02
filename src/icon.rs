//! Tray icons, drawn in code so they are sharp at any size and need no image files.
//!
//! The motif is the app icon's ring: a gauge open at the bottom whose lit part is the battery
//! level, with the number inside drawn in digits built from round-capped strokes, the same
//! stroke language as the ring. On macOS it is a template image (one colour plus alpha, tinted
//! by the system); on Windows the lit part takes the battery scheme's colour.

/// Where the gauge starts (bottom left) and how far round it goes, in degrees clockwise from
/// the +x axis on screen.
const GAUGE_START: f32 = 120.0;
const GAUGE_SWEEP: f32 = 300.0;

/// An RGBA image with straight alpha.
pub struct Image {
    pub size: u32,
    pub rgba: Vec<u8>,
}

impl Image {
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    pub fn icon(self) -> tray_icon::Icon {
        tray_icon::Icon::from_rgba(self.rgba, self.size, self.size).expect("valid icon")
    }

    /// For macOS: the image is drawn at its size divided by `scale` in points, so a 40 px image
    /// at 2x is a pixel-exact 20 pt on Retina screens instead of being resampled.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn icon_at(self, scale: f64) -> tray_icon::Icon {
        tray_icon::Icon::from_rgba_with_scale(self.rgba, self.size, self.size, scale)
            .expect("valid icon")
    }
}

type P = (f32, f32);

/// A shape whose coverage at a point is "inside or not"; anti-aliasing comes from sampling.
enum Shape {
    /// Ring arc: centre, radius, stroke width, start and sweep angles (round caps).
    Arc(P, f32, f32, f32, f32),
    /// Polyline with round joins and caps, stroke width.
    Stroke(Vec<P>, f32),
    Polygon(Vec<P>),
}

impl Shape {
    fn contains(&self, p: P) -> bool {
        match self {
            Shape::Arc(c, r, w, start, sweep) => {
                let (dx, dy) = (p.0 - c.0, p.1 - c.1);
                let half = w / 2.0;
                if ((dx * dx + dy * dy).sqrt() - r).abs() <= half {
                    let a = dy.atan2(dx).to_degrees().rem_euclid(360.0);
                    if (a - start).rem_euclid(360.0) <= *sweep {
                        return true;
                    }
                }
                // Round caps at both ends.
                [*start, start + sweep].iter().any(|a| {
                    let a = a.to_radians();
                    dist((c.0 + r * a.cos(), c.1 + r * a.sin()), p) <= half
                })
            }
            Shape::Stroke(pts, w) => pts.windows(2).any(|s| seg_dist(p, s[0], s[1]) <= w / 2.0),
            Shape::Polygon(pts) => {
                let mut inside = false;
                let mut j = pts.len() - 1;
                for i in 0..pts.len() {
                    let (a, b) = (pts[i], pts[j]);
                    if (a.1 > p.1) != (b.1 > p.1)
                        && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0
                    {
                        inside = !inside;
                    }
                    j = i;
                }
                inside
            }
        }
    }
}

fn dist(a: P, b: P) -> f32 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
}

fn seg_dist(p: P, a: P, b: P) -> f32 {
    let (vx, vy) = (b.0 - a.0, b.1 - a.1);
    let len2 = vx * vx + vy * vy;
    let t = if len2 == 0.0 {
        0.0
    } else {
        (((p.0 - a.0) * vx + (p.1 - a.1) * vy) / len2).clamp(0.0, 1.0)
    };
    dist(p, (a.0 + t * vx, a.1 + t * vy))
}

/// Layers painted in order; each is a shape with a colour and opacity.
struct Layer {
    shape: Shape,
    rgb: Paint,
    alpha: f32,
}

/// The app icon's gradient, from the start of the gauge (bottom left) to its end (bottom
/// right): magenta, blue-violet, cyan.
const BRAND: [[u8; 3]; 3] = [[0xD9, 0x46, 0xEF], [0x5B, 0x6C, 0xFF], [0x22, 0xD3, 0xEE]];

/// Below this level the number turns red.
pub const LOW: u8 = 20;

#[derive(Clone, Copy)]
enum Paint {
    Solid([u8; 3]),
    /// The brand gradient laid along the gauge of an icon of this size.
    Brand(f32),
}

impl From<[u8; 3]> for Paint {
    fn from(c: [u8; 3]) -> Self {
        Paint::Solid(c)
    }
}

impl Paint {
    fn at(self, p: P) -> [f32; 3] {
        let rgb = match self {
            Paint::Solid(c) => c.map(f32::from),
            Paint::Brand(size) => {
                let a = (p.1 - size / 2.0).atan2(p.0 - size / 2.0).to_degrees();
                // Position along the gauge, 0..=1. Points in the gap (the round caps) take the
                // colour of the nearer end.
                let rel = (a - GAUGE_START).rem_euclid(360.0);
                let t = if rel <= GAUGE_SWEEP {
                    rel / GAUGE_SWEEP
                } else if rel > GAUGE_SWEEP + (360.0 - GAUGE_SWEEP) / 2.0 {
                    0.0
                } else {
                    1.0
                } * 2.0;
                let (i, f) = if t >= 1.0 { (1, t - 1.0) } else { (0, t) };
                let (a, b) = (BRAND[i], BRAND[i + 1]);
                [0, 1, 2].map(|k| a[k] as f32 + (b[k] as f32 - a[k] as f32) * f)
            }
        };
        rgb.map(|v| v / 255.0)
    }
}

fn paint(size: u32, layers: &[Layer]) -> Image {
    const SS: usize = 4;
    let n = size as usize;
    let mut rgba = vec![0u8; n * n * 4];
    for y in 0..n {
        for x in 0..n {
            // Composite in premultiplied form, then store straight alpha.
            let (mut r, mut g, mut b, mut a) = (0.0f32, 0.0, 0.0, 0.0);
            for layer in layers {
                let mut hits = 0;
                for sy in 0..SS {
                    for sx in 0..SS {
                        let p = (
                            x as f32 + (sx as f32 + 0.5) / SS as f32,
                            y as f32 + (sy as f32 + 0.5) / SS as f32,
                        );
                        hits += layer.shape.contains(p) as usize;
                    }
                }
                let la = layer.alpha * hits as f32 / (SS * SS) as f32;
                if la == 0.0 {
                    continue;
                }
                let c = layer.rgb.at((x as f32 + 0.5, y as f32 + 0.5));
                r = c[0] * la + r * (1.0 - la);
                g = c[1] * la + g * (1.0 - la);
                b = c[2] * la + b * (1.0 - la);
                a = la + a * (1.0 - la);
            }
            let px = &mut rgba[(y * n + x) * 4..][..4];
            if a > 0.0 {
                px.copy_from_slice(&[
                    (r / a * 255.0).round() as u8,
                    (g / a * 255.0).round() as u8,
                    (b / a * 255.0).round() as u8,
                    (a * 255.0).round() as u8,
                ]);
            }
        }
    }
    Image { size, rgba }
}

fn arc_points(c: P, r: f32, from: f32, to: f32) -> Vec<P> {
    let steps = ((to - from).abs() / 6.0).ceil().max(2.0) as usize;
    (0..=steps)
        .map(|i| {
            let a = (from + (to - from) * i as f32 / steps as f32).to_radians();
            (c.0 + r * a.cos(), c.1 + r * a.sin())
        })
        .collect()
}

/// Centre lines of the digits in a 6 x 10 box (y down), as one or more polylines.
fn glyph(d: u8) -> Vec<Vec<P>> {
    let flip = |v: Vec<Vec<P>>| {
        v.into_iter()
            .map(|l| l.into_iter().map(|(x, y)| (6.0 - x, 10.0 - y)).collect())
            .collect()
    };
    match d {
        0 => {
            let mut p = arc_points((3.0, 3.0), 3.0, 180.0, 360.0);
            p.extend(arc_points((3.0, 7.0), 3.0, 0.0, 180.0));
            p.push((0.0, 3.0));
            vec![p]
        }
        1 => vec![vec![(1.1, 2.3), (3.7, 0.0), (3.7, 10.0)]],
        2 => {
            let mut p = arc_points((3.0, 3.0), 3.0, 195.0, 395.0);
            p.extend([(0.0, 10.0), (6.0, 10.0)]);
            vec![p]
        }
        3 => vec![
            arc_points((3.0, 2.6), 2.6, 195.0, 450.0),
            arc_points((3.0, 7.3), 2.7, 270.0, 525.0),
        ],
        4 => vec![vec![(4.6, 10.0), (4.6, 0.0), (0.0, 6.8), (6.0, 6.8)]],
        5 => {
            let mut p = vec![(5.6, 0.0), (0.9, 0.0), (0.5, 4.6)];
            p.extend(arc_points((3.0, 6.9), 3.1, 226.0, 520.0));
            vec![p]
        }
        6 => vec![
            arc_points((3.0, 7.0), 3.0, 0.0, 360.0),
            arc_points((7.2, 7.2), 7.2, 180.0, 244.0),
        ],
        7 => vec![vec![(0.0, 0.0), (6.0, 0.0), (2.2, 10.0)]],
        8 => vec![
            arc_points((3.0, 2.6), 2.6, 0.0, 360.0),
            arc_points((3.0, 7.3), 2.7, 0.0, 360.0),
        ],
        9 => flip(glyph(6)),
        _ => vec![vec![(0.8, 5.0), (5.2, 5.0)]], // dash: no reading
    }
}

/// A lightning bolt in a 1 x 1 box.
fn bolt(origin: P, scale: f32) -> Shape {
    let pts = [
        (0.62, 0.0),
        (0.12, 0.56),
        (0.46, 0.56),
        (0.34, 1.0),
        (0.88, 0.40),
        (0.54, 0.40),
        (0.76, 0.0),
    ];
    Shape::Polygon(
        pts.iter()
            .map(|(x, y)| (origin.0 + x * scale, origin.1 + y * scale))
            .collect(),
    )
}

fn gauge(size: f32, ring_w: f32, level: Option<u8>) -> (Shape, Option<Shape>) {
    let c = (size / 2.0, size / 2.0);
    let r = size / 2.0 - ring_w / 2.0 - size * 0.04;
    let track = Shape::Arc(c, r, ring_w, GAUGE_START, GAUGE_SWEEP);
    let lit = level.filter(|p| *p > 0).map(|p| {
        Shape::Arc(
            c,
            r,
            ring_w,
            GAUGE_START,
            GAUGE_SWEEP * p.min(100) as f32 / 100.0,
        )
    });
    (track, lit)
}

/// Colours of an icon: digits, digits when low, and the gauge's track.
struct Style {
    fg: [u8; 3],
    red: [u8; 3],
    track: Paint,
    track_alpha: f32,
}

/// One icon: the gauge lit with the brand gradient, the number inside when `number` is set
/// (in `fg`, red when low), and a bolt in the gap at the bottom while charging.
fn gauge_icon(size: u32, level: Option<u8>, style: Style, charging: bool, number: bool) -> Image {
    let Style {
        fg,
        red,
        track,
        track_alpha,
    } = style;
    let s = size as f32;
    let (track_shape, lit) = gauge(s, (s * 0.105).max(1.6), level);
    let mut layers = vec![Layer {
        shape: track_shape,
        rgb: track,
        alpha: track_alpha,
    }];
    if let Some(lit) = lit {
        layers.push(Layer {
            shape: lit,
            rgb: Paint::Brand(s),
            alpha: 1.0,
        });
    }
    if number {
        let text = level.map_or_else(|| "-".to_string(), |p| p.to_string());
        let digits: Vec<u8> = text.bytes().map(|b| b.wrapping_sub(b'0')).collect();
        let ink = if level.is_some_and(|p| p < LOW) {
            red
        } else {
            fg
        };
        // Glyph box 6 x 10; three digits are set smaller to stay inside the ring.
        let h = s * if digits.len() >= 3 { 0.26 } else { 0.38 };
        let k = h / 10.0;
        let gap = if digits.len() >= 3 { 1.2 } else { 1.6 } * k;
        let width = digits.len() as f32 * 6.0 * k + (digits.len() - 1) as f32 * gap;
        let (x0, y0) = ((s - width) / 2.0, (s - h) / 2.0);
        let w = (s * 0.085).max(1.25);
        for (i, d) in digits.iter().enumerate() {
            let gx = x0 + i as f32 * (6.0 * k + gap);
            for line in glyph(*d) {
                let pts = line
                    .into_iter()
                    .map(|(x, y)| (gx + x * k, y0 + y * k))
                    .collect();
                layers.push(Layer {
                    shape: Shape::Stroke(pts, w),
                    rgb: ink.into(),
                    alpha: 1.0,
                });
            }
        }
    }
    if charging {
        // Sits in the gap at the bottom of the ring.
        let b = s * 0.24;
        layers.push(Layer {
            shape: bolt(((s - b) / 2.0, s - b * 0.98), b),
            rgb: Paint::Solid([0x7C, 0x88, 0xFF]),
            alpha: 1.0,
        });
    }
    paint(size, &layers)
}

/// macOS menu bar image (40 px, shown at 2x as 20 pt): just the gauge and the charging bolt.
/// The number is laid over it as menu bar text (see `system::set_menu_bar_number`), which
/// macOS draws sharply in the menu bar's own text colour; the track is a neutral grey that
/// reads on light and dark menu bars.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn menu_bar(level: Option<u8>, charging: bool) -> Image {
    let style = Style {
        fg: [0; 3],
        red: [0; 3],
        track: Paint::Solid([128, 128, 134]),
        track_alpha: 0.45,
    };
    gauge_icon(40, level, style, charging, false)
}

/// Windows notification area icon at `size` px with the number inside. `dark` is the taskbar
/// theme, which sets the colour of the digits and the track.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn tray(size: u32, level: Option<u8>, charging: bool, number: bool, dark: bool) -> Image {
    let (fg, red, track_alpha) = if dark {
        ([255, 255, 255], [255, 84, 74], 0.24)
    } else {
        ([24, 24, 28], [215, 0, 21], 0.18)
    };
    gauge_icon(
        size,
        level,
        Style {
            fg,
            red,
            track: Paint::Solid(fg),
            track_alpha,
        },
        charging,
        number,
    )
}
