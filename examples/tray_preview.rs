//! Draws a sheet of tray icons (`target/tray-preview.png`) to check them by eye:
//! macOS template icons on light and dark menu bars, Windows icons at 16 to 32 px on dark and
//! light taskbars. Run with `cargo run --example tray_preview`.

#[path = "../src/icon.rs"]
#[allow(dead_code)]
mod icon;

use resvg::tiny_skia::{Color, Pixmap, PixmapPaint, Transform};

fn pixmap(img: &icon::Image, tint: Option<[u8; 3]>) -> Pixmap {
    let mut p = Pixmap::new(img.size, img.size).unwrap();
    for (i, px) in p.pixels_mut().iter_mut().enumerate() {
        let c = &img.rgba[i * 4..i * 4 + 4];
        let rgb = tint.unwrap_or([c[0], c[1], c[2]]);
        *px = Color::from_rgba8(rgb[0], rgb[1], rgb[2], c[3])
            .premultiply()
            .to_color_u8();
    }
    p
}

fn main() {
    let scale = 4; // enlarge so single pixels are visible
    let mut sheet = Pixmap::new(1100, 760).unwrap();
    sheet.fill(Color::from_rgba8(128, 128, 128, 255));
    let mut put = |img: &icon::Image, tint: Option<[u8; 3]>, bg: [u8; 3], x: i32, y: i32| {
        let p = pixmap(img, tint);
        let side = img.size as i32 * scale + 16;
        let mut bgp = Pixmap::new(side as u32, side as u32).unwrap();
        bgp.fill(Color::from_rgba8(bg[0], bg[1], bg[2], 255));
        sheet.draw_pixmap(
            x,
            y,
            bgp.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
        let paint = PixmapPaint {
            quality: resvg::tiny_skia::FilterQuality::Nearest,
            ..Default::default()
        };
        sheet.draw_pixmap(
            0,
            0,
            p.as_ref(),
            &paint,
            Transform::from_scale(scale as f32, scale as f32)
                .post_translate(x as f32 + 8.0, y as f32 + 8.0),
            None,
        );
    };

    // macOS, 36 px template, tinted black (light bar) and white (dark bar).
    let mac = [
        (Some(78), false),
        (Some(25), true),
        (Some(100), false),
        (None, false),
    ];
    for (i, (lvl, ch)) in mac.iter().enumerate() {
        let img = icon::menu_bar(*lvl, *ch);
        put(&img, None, [236, 236, 240], 10 + i as i32 * 160, 10);
        put(&img, None, [40, 40, 46], 10 + i as i32 * 160, 175);
    }
    // Windows at 16, 20, 24, 32 px.
    let mut x = 10;
    for size in [16u32, 20, 24, 32] {
        put(
            &icon::tray(size, Some(78), false, true, true),
            None,
            [28, 28, 28],
            x,
            345,
        );
        put(
            &icon::tray(size, Some(100), true, true, true),
            None,
            [28, 28, 28],
            x,
            345 + size as i32 * scale + 24,
        );
        put(
            &icon::tray(size, Some(15), false, true, false),
            None,
            [238, 240, 243],
            x,
            345 + 2 * (size as i32 * scale + 24),
        );
        x += size as i32 * scale + 30;
    }
    sheet
        .save_png(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/target/tray-preview.png"
        ))
        .unwrap();
    println!("wrote target/tray-preview.png");
}
