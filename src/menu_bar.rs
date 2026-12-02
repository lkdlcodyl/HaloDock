//! The macOS menu bar item: the gauge ring with the battery number centred inside it.
//!
//! The image is drawn by a handler that AppKit runs whenever the item is displayed, so the
//! number is real text rendered at the screen's resolution and in the menu bar's current text
//! colour: it follows light and dark mode and the tint macOS picks for the wallpaper behind a
//! translucent menu bar, which a fixed bitmap could not.

use block2::RcBlock;
use objc2::AllocAnyThread;
use objc2::runtime::{AnyObject, Bool};
use objc2_app_kit::{
    NSAttributedStringNSStringDrawing, NSCellImagePosition, NSColor, NSFont, NSFontAttributeName,
    NSFontWeightSemibold, NSForegroundColorAttributeName, NSImage,
};
use objc2_foundation::{
    MainThreadMarker, NSAttributedString, NSData, NSDictionary, NSPoint, NSRect, NSSize, NSString,
};
use tray_icon::TrayIcon;

use crate::icon::Image;

/// Size of the item's image in points; the ring bitmap is drawn at twice that in pixels.
const SIZE: f64 = 20.0;

fn png(img: &Image) -> Vec<u8> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, img.size, img.size);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()
        .and_then(|mut w| w.write_image_data(&img.rgba))
        .expect("encode PNG");
    out
}

fn text(
    number: &str,
    low: bool,
) -> (
    objc2::rc::Retained<NSAttributedString>,
    objc2::rc::Retained<NSFont>,
) {
    // Three digits need a smaller size to fit inside the ring.
    let size = if number.len() >= 3 { 7.0 } else { 8.5 };
    let font =
        NSFont::monospacedDigitSystemFontOfSize_weight(size, unsafe { NSFontWeightSemibold });
    // Resolved when drawn, against the menu bar's appearance at that moment.
    let color = if low {
        NSColor::systemRedColor()
    } else {
        NSColor::labelColor()
    };
    let keys = unsafe { [NSFontAttributeName, NSForegroundColorAttributeName] };
    let objects: [&AnyObject; 2] = [font.as_ref(), color.as_ref()];
    let attributes = NSDictionary::from_slices(&keys, &objects);
    let s = unsafe {
        NSAttributedString::new_with_attributes(&NSString::from_str(number), &attributes)
    };
    (s, font)
}

/// Shows `ring` (a 40 px gauge bitmap) with `number` centred inside it; red when `low`.
pub fn show(tray: &TrayIcon, ring: &Image, number: Option<String>, low: bool) {
    let (Some(mtm), Some(item)) = (MainThreadMarker::new(), tray.ns_status_item()) else {
        return;
    };
    let Some(button) = item.button(mtm) else {
        return;
    };
    let Some(ring) = NSImage::initWithData(NSImage::alloc(), &NSData::from_vec(png(ring))) else {
        return;
    };

    let draw = RcBlock::new(move |rect: NSRect| -> Bool {
        ring.drawInRect(rect);
        if let Some(number) = &number {
            let (s, font) = text(number, low);
            let width = s.size().width;
            // Centre the digits (cap height) rather than the whole line box, which includes
            // room for descenders and would sit the digits high.
            let baseline = rect.origin.y + rect.size.height / 2.0 - font.capHeight() / 2.0;
            let x = rect.origin.x + (rect.size.width - width) / 2.0;
            s.drawAtPoint(NSPoint::new(x, baseline + font.descender()));
        }
        Bool::YES
    });
    let image =
        NSImage::imageWithSize_flipped_drawingHandler(NSSize::new(SIZE, SIZE), false, &draw);
    image.setTemplate(false);
    button.setImage(Some(&image));
    button.setImagePosition(NSCellImagePosition::ImageOnly);
    button.setTitle(&NSString::new());
}
