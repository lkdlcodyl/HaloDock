//! Renders the app icon from `assets/icon.svg` into the files the build uses:
//!
//! - `assets/AppIcon.icns` (macOS bundle icon, needs `iconutil`, so run this on a Mac)
//! - `assets/icon.ico` (Windows executable icon, cropped to the tile so it fills small sizes)
//! - `assets/window-icon.rgba` (64 x 64 raw RGBA for the settings window on Windows)
//!
//! Run with `cargo run --example icons` after editing the SVG, and commit the results.

use std::fs;
use std::path::Path;
use std::process::Command;

use resvg::{tiny_skia, usvg};

fn render(svg: &str, size: u32) -> tiny_skia::Pixmap {
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default()).expect("valid SVG");
    let mut pixmap = tiny_skia::Pixmap::new(size, size).expect("pixmap");
    let scale = size as f32 / tree.size().width();
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    pixmap
}

/// RGBA with straight (not premultiplied) alpha.
fn rgba(p: &tiny_skia::Pixmap) -> Vec<u8> {
    p.pixels()
        .iter()
        .flat_map(|c| {
            let c = c.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect()
}

fn main() {
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
    let svg = fs::read_to_string(assets.join("icon.svg")).expect("assets/icon.svg");

    // macOS: an .iconset folder turned into .icns by iconutil.
    let iconset = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/AppIcon.iconset");
    let _ = fs::remove_dir_all(&iconset);
    fs::create_dir_all(&iconset).unwrap();
    for base in [16u32, 32, 128, 256, 512] {
        for (scale, suffix) in [(1, ""), (2, "@2x")] {
            let p = render(&svg, base * scale);
            p.save_png(iconset.join(format!("icon_{base}x{base}{suffix}.png")))
                .unwrap();
        }
    }
    let status = Command::new("iconutil")
        .args(["-c", "icns", "-o"])
        .arg(assets.join("AppIcon.icns"))
        .arg(&iconset)
        .status();
    match status {
        Ok(s) if s.success() => println!("wrote assets/AppIcon.icns"),
        _ => eprintln!("iconutil failed or is missing; AppIcon.icns not updated"),
    }

    // Windows: crop to the tile, which then fills the icon like other Windows apps.
    let tile = svg.replacen(
        r#"viewBox="0 0 1024 1024""#,
        r#"viewBox="92 92 840 840""#,
        1,
    );
    let mut dir = ico::IconDir::new(ico::ResourceType::Icon);
    for size in [16u32, 20, 24, 32, 40, 48, 64, 128, 256] {
        let p = render(&tile, size);
        let image = ico::IconImage::from_rgba_data(size, size, rgba(&p));
        dir.add_entry(ico::IconDirEntry::encode(&image).unwrap());
    }
    dir.write(fs::File::create(assets.join("icon.ico")).unwrap())
        .unwrap();
    println!("wrote assets/icon.ico");

    fs::write(assets.join("window-icon.rgba"), rgba(&render(&tile, 64))).unwrap();
    println!("wrote assets/window-icon.rgba");

    // A preview for the README.
    render(&svg, 256)
        .save_png(assets.join("icon-256.png"))
        .unwrap();
    println!("wrote assets/icon-256.png");
}
