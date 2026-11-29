//! Pictures Sail makes for itself: the sites' icons, the favorites' own
//! icons, the new tab's background, the apps' icons for the settings. On
//! Windows the `image` crate reads them (PNG, JPEG, ICO, BMP, GIF, WebP).
//! The crate for the Mac has the same functions.

use std::path::Path;

use image::imageops::FilterType;

/// `source` as a PNG of at most `largest` pixels a side, in `out`; says
/// whether it worked.
pub fn to_png(source: &Path, out: &Path, largest: u32) -> bool {
    let Ok(picture) = image::open(source) else { return false };
    let picture = if picture.width().max(picture.height()) > largest {
        picture.resize(largest, largest, FilterType::Lanczos3)
    } else {
        picture
    };
    picture.save_with_format(out, image::ImageFormat::Png).is_ok()
}

/// `source` as a JPEG in `out`, made smaller if it is larger than
/// `largest` pixels a side (never larger); says whether it worked.
pub fn to_jpeg(source: &Path, out: &Path, largest: u32) -> bool {
    let Ok(picture) = image::open(source) else { return false };
    let picture = if picture.width().max(picture.height()) > largest {
        picture.resize(largest, largest, FilterType::Lanczos3)
    } else {
        picture
    };
    let Ok(file) = std::fs::File::create(out) else { return false };
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(std::io::BufWriter::new(file), 88);
    encoder.encode_image(&picture.to_rgb8()).is_ok()
}

/// An app's icon as a 128-pixel PNG. Not yet on Windows (the icon is
/// inside the program): the settings show their own picture.
pub fn app_icon(_app: &Path, _out: &Path) -> bool {
    false
}

/// A page's picture made small for the tabs' previews: WebView2's `jpeg`
/// as a PNG `width` pixels wide.
pub(crate) fn preview_png(jpeg: &[u8], width: u32) -> Option<Vec<u8>> {
    let picture = image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg).ok()?;
    let small = picture.resize(width, u32::MAX, FilterType::Triangle);
    let mut png = Vec::new();
    small.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).ok()?;
    Some(png)
}
