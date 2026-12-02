//! Tray icons drawn in code, so the project ships no image assets.

use tray_icon::Icon;

const MOUSE_SIZE: usize = 36;

/// Coverage (0..=255) of a mouse outline on a 36 x 36 grid.
fn mouse_mask() -> Vec<u8> {
    const S: usize = MOUSE_SIZE;
    const SS: usize = 4; // supersampling per axis
    let inside = |x: f32, y: f32, inset: f32| -> bool {
        // Rounded rectangle body, centred, 20 x 30 with radius 10.
        let (l, r, t, b, rad) = (
            8.0 + inset,
            28.0 - inset,
            3.0 + inset,
            33.0 - inset,
            10.0 - inset,
        );
        if x < l || x > r || y < t || y > b {
            return false;
        }
        let cx = x.clamp(l + rad, r - rad);
        let cy = y.clamp(t + rad, b - rad);
        (x - cx).powi(2) + (y - cy).powi(2) <= rad * rad
    };
    let mut mask = vec![0u8; S * S];
    for py in 0..S {
        for px in 0..S {
            let mut hits = 0;
            for sy in 0..SS {
                for sx in 0..SS {
                    let x = px as f32 + (sx as f32 + 0.5) / SS as f32;
                    let y = py as f32 + (sy as f32 + 0.5) / SS as f32;
                    let outline = inside(x, y, 0.0) && !inside(x, y, 2.6);
                    let wheel = (17.0..19.0).contains(&x) && (3.0..14.0).contains(&y);
                    let split =
                        (8.0..28.0).contains(&x) && (13.0..15.4).contains(&y) && inside(x, y, 0.0);
                    if outline || wheel || split {
                        hits += 1;
                    }
                }
            }
            mask[py * S + px] = (hits * 255 / (SS * SS)) as u8;
        }
    }
    mask
}

/// macOS menu bar: the mouse outline as a template image (black + alpha; macOS tints it for
/// light and dark menu bars). The percentage is shown as text next to it.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn mouse_template() -> Icon {
    let rgba = mouse_mask()
        .into_iter()
        .flat_map(|a| [0, 0, 0, a])
        .collect();
    Icon::from_rgba(rgba, MOUSE_SIZE as u32, MOUSE_SIZE as u32).expect("valid icon")
}

/// Windows tray without the number: a light mouse outline with a dark edge, readable on light
/// and dark taskbars.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn mouse_plain() -> Icon {
    const S: usize = MOUSE_SIZE;
    let mask = mouse_mask();
    let mut rgba = vec![0u8; S * S * 4];
    for y in 0..S {
        for x in 0..S {
            let a = mask[y * S + x];
            let px = &mut rgba[(y * S + x) * 4..][..4];
            if a > 0 {
                px.copy_from_slice(&[235, 235, 235, a]);
            } else {
                let edge = (y.saturating_sub(1)..=(y + 1).min(S - 1))
                    .flat_map(|ny| {
                        (x.saturating_sub(1)..=(x + 1).min(S - 1)).map(move |nx| (ny, nx))
                    })
                    .any(|(ny, nx)| mask[ny * S + nx] > 128);
                if edge {
                    px.copy_from_slice(&[20, 20, 20, 200]);
                }
            }
        }
    }
    Icon::from_rgba(rgba, S as u32, S as u32).expect("valid icon")
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
const FONT: [[u8; 5]; 11] = [
    [0b111, 0b101, 0b101, 0b101, 0b111], // 0
    [0b010, 0b110, 0b010, 0b010, 0b111], // 1
    [0b111, 0b001, 0b111, 0b100, 0b111], // 2
    [0b111, 0b001, 0b111, 0b001, 0b111], // 3
    [0b101, 0b101, 0b111, 0b001, 0b001], // 4
    [0b111, 0b100, 0b111, 0b001, 0b111], // 5
    [0b111, 0b100, 0b111, 0b101, 0b111], // 6
    [0b111, 0b001, 0b001, 0b001, 0b001], // 7
    [0b111, 0b101, 0b111, 0b101, 0b111], // 8
    [0b111, 0b101, 0b111, 0b001, 0b111], // 9
    [0b000, 0b000, 0b111, 0b000, 0b000], // -
];

/// Windows tray: the percentage itself, in the colour of its band, with a dark outline so it
/// reads on light and dark taskbars. `None` draws "--". A bar under the digits means charging.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn number(percent: Option<u8>, color: [u8; 3], charging: bool) -> Icon {
    const S: usize = 32;
    let glyphs: Vec<usize> = match percent {
        Some(p) => p.to_string().bytes().map(|b| (b - b'0') as usize).collect(),
        None => vec![10, 10],
    };
    let (scale, gap) = if glyphs.len() >= 3 { (3, 2) } else { (4, 3) };
    let width = glyphs.len() * 3 * scale + (glyphs.len() - 1) * gap;
    let height = 5 * scale;
    let x0 = (S - width) / 2;
    let y0 = (S - height) / 2 - if charging { 2 } else { 0 };

    let mut on = vec![false; S * S];
    for (i, g) in glyphs.iter().enumerate() {
        let gx = x0 + i * (3 * scale + gap);
        for (row, bits) in FONT[*g].iter().enumerate() {
            for col in 0..3 {
                if bits & (0b100 >> col) != 0 {
                    for dy in 0..scale {
                        for dx in 0..scale {
                            on[(y0 + row * scale + dy) * S + gx + col * scale + dx] = true;
                        }
                    }
                }
            }
        }
    }
    if charging {
        for y in (y0 + height + 2)..(y0 + height + 5) {
            for x in x0..x0 + width {
                on[y * S + x] = true;
            }
        }
    }

    let mut rgba = vec![0u8; S * S * 4];
    for y in 0..S {
        for x in 0..S {
            let px = &mut rgba[(y * S + x) * 4..][..4];
            if on[y * S + x] {
                px.copy_from_slice(&[color[0], color[1], color[2], 255]);
            } else {
                let near = (y.saturating_sub(1)..=(y + 1).min(S - 1))
                    .any(|ny| (x.saturating_sub(1)..=(x + 1).min(S - 1)).any(|nx| on[ny * S + nx]));
                if near {
                    px.copy_from_slice(&[20, 20, 20, 220]);
                }
            }
        }
    }
    Icon::from_rgba(rgba, S as u32, S as u32).expect("valid icon")
}
