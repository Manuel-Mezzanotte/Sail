//! The new tab's frosted glass. GPUI cannot blur what it has drawn, but
//! the new tab's picture stands still: Sail blurs it once, small, in the
//! background, and under each card draws the piece of it the card covers.
//! The pieces are a few dozen pixels, stretched: that is the frost.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use gpui::{App, Bounds, Pixels, RenderImage, Size, Window};
use image::{Frame, RgbaImage, imageops};

/// How wide the blurred picture is kept, and how much it is blurred.
const SMALL_WIDTH: u32 = 360;
const BLUR: f32 = 7.;

/// A piece of the picture cut for a card: for which picture, where.
#[derive(PartialEq)]
struct Cut {
    picture: String,
    rect: [i32; 4],
    page: [i32; 2],
}

#[derive(Default)]
struct Frost {
    /// The picture blurred, and which picture it is.
    blurred: Option<(String, Arc<RgbaImage>)>,
    /// A picture being blurred.
    pending: Option<String>,
    /// Each card's piece.
    cuts: HashMap<String, (Cut, Arc<RenderImage>)>,
    /// Pieces no longer drawn, to give back to the GPU.
    stale: Vec<Arc<RenderImage>>,
}

thread_local! {
    static FROST: RefCell<Frost> = RefCell::new(Frost::default());
}

/// The picture blurred, if it is ready; otherwise it is blurred in the
/// background and the windows are drawn again when it is.
pub fn blurred(picture: &str, bytes: impl FnOnce() -> Option<Vec<u8>> + Send + 'static, cx: &mut App) -> Option<Arc<RgbaImage>> {
    let ready = FROST.with_borrow(|frost| {
        frost.blurred.as_ref().filter(|(key, _)| key == picture).map(|(_, image)| image.clone())
    });
    if ready.is_some() {
        return ready;
    }
    let busy = FROST.with_borrow(|frost| frost.pending.as_deref() == Some(picture));
    if busy {
        return None;
    }
    FROST.with_borrow_mut(|frost| frost.pending = Some(picture.to_string()));
    let key = picture.to_string();
    let work = cx.background_executor().spawn(async move { bytes().and_then(|bytes| blur(&bytes)) });
    cx.spawn(async move |cx| {
        let image = work.await;
        cx.update(|cx| {
            FROST.with_borrow_mut(|frost| {
                frost.pending = None;
                if let Some(image) = image {
                    frost.blurred = Some((key, Arc::new(image)));
                    // The old pieces were cut from another picture.
                    let cuts: Vec<_> = frost.cuts.drain().map(|(_, (_, image))| image).collect();
                    frost.stale.extend(cuts);
                }
            });
            cx.refresh_windows();
        });
    })
    .detach();
    None
}

/// The picture, small and blurred.
fn blur(bytes: &[u8]) -> Option<RgbaImage> {
    let picture = image::load_from_memory(bytes).ok()?;
    let height = (u64::from(SMALL_WIDTH) * u64::from(picture.height()) / u64::from(picture.width().max(1))).max(1) as u32;
    let small = picture.resize_exact(SMALL_WIDTH, height, imageops::FilterType::Triangle).to_rgba8();
    Some(imageops::blur(&small, BLUR))
}

/// The piece of the blurred picture under `rect`, for a picture drawn to
/// cover `page` (both in the page's points).
pub fn cut(key: &str, picture: &str, blurred: &RgbaImage, rect: Bounds<Pixels>, page: Size<Pixels>) -> Option<Arc<RenderImage>> {
    let wanted = Cut {
        picture: picture.to_string(),
        rect: [
            f32::from(rect.origin.x).round() as i32,
            f32::from(rect.origin.y).round() as i32,
            f32::from(rect.size.width).round() as i32,
            f32::from(rect.size.height).round() as i32,
        ],
        page: [f32::from(page.width).round() as i32, f32::from(page.height).round() as i32],
    };
    let kept = FROST.with_borrow(|frost| {
        frost.cuts.get(key).filter(|(cut, _)| *cut == wanted).map(|(_, image)| image.clone())
    });
    if kept.is_some() {
        return kept;
    }
    let (width, height) = (blurred.width() as f32, blurred.height() as f32);
    let (page_width, page_height) = (f32::from(page.width), f32::from(page.height));
    if page_width < 1. || page_height < 1. {
        return None;
    }
    // As `object-fit: cover`: the picture scaled to cover the page, its
    // middle in the middle.
    let scale = (page_width / width).max(page_height / height);
    let left = (page_width - width * scale) / 2.;
    let top = (page_height - height * scale) / 2.;
    let to_image = |x: f32, y: f32| ((x - left) / scale, (y - top) / scale);
    let (x0, y0) = to_image(f32::from(rect.origin.x), f32::from(rect.origin.y));
    let (x1, y1) = to_image(f32::from(rect.origin.x + rect.size.width), f32::from(rect.origin.y + rect.size.height));
    let x0 = x0.floor().clamp(0., width - 1.) as u32;
    let y0 = y0.floor().clamp(0., height - 1.) as u32;
    let x1 = (x1.ceil().clamp(0., width) as u32).max(x0 + 1);
    let y1 = (y1.ceil().clamp(0., height) as u32).max(y0 + 1);
    let mut piece = imageops::crop_imm(blurred, x0, y0, x1 - x0, y1 - y0).to_image();
    // GPUI keeps its pictures as BGRA.
    for pixel in piece.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    let image = Arc::new(RenderImage::new([Frame::new(piece)]));
    FROST.with_borrow_mut(|frost| {
        if let Some((_, old)) = frost.cuts.insert(key.to_string(), (wanted, image.clone())) {
            frost.stale.push(old);
        }
    });
    Some(image)
}

/// Gives the pieces no longer drawn back to the GPU.
pub fn drop_stale(window: &mut Window) {
    let stale = FROST.with_borrow_mut(|frost| std::mem::take(&mut frost.stale));
    for image in stale {
        let _ = window.drop_image(image);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuts_the_piece_under_a_card() {
        let mut picture = RgbaImage::new(100, 50);
        // Left half red, right half blue.
        for (x, _, pixel) in picture.enumerate_pixels_mut() {
            pixel.0 = if x < 50 { [255, 0, 0, 255] } else { [0, 0, 255, 255] };
        }
        let page = gpui::size(gpui::px(200.), gpui::px(100.));
        let rect = Bounds { origin: gpui::point(gpui::px(150.), gpui::px(20.)), size: gpui::size(gpui::px(40.), gpui::px(20.)) };
        let image = cut("card", "test", &picture, rect, page).expect("a piece");
        assert_eq!(image.size(0).width.0, 20);
        // Blue, turned to BGRA: the first byte is blue.
        assert_eq!(&image.as_bytes(0).expect("bytes")[..4], &[255, 0, 0, 255]);
        // The same place again gives the same piece.
        let again = cut("card", "test", &picture, rect, page).expect("a piece");
        assert!(Arc::ptr_eq(&image, &again));
    }
}
