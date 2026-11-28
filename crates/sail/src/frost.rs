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

/// Pixels of a piece for each point of its element: a piece drawn at its
/// own size, not stretched by the GPU, whose stretching blends the edges
/// with the empty pixels next to it in its atlas (a dark rim).
pub const PIECE_SCALE: f32 = 2.;
/// A piece is never wider or taller than this.
const LARGEST_PIECE: f32 = 2400.;

/// The piece of the blurred picture under `rect`, for a picture drawn to
/// cover `page` (both in the page's points), `scale` pixels to the point.
/// Each pixel is read from the blurred picture where it falls, smoothly:
/// the piece is exactly the picture under the element.
pub fn cut(key: &str, picture: &str, blurred: &RgbaImage, rect: Bounds<Pixels>, page: Size<Pixels>, scale: f32) -> Option<Arc<RenderImage>> {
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
    let (rect_width, rect_height) = (f32::from(rect.size.width), f32::from(rect.size.height));
    if page_width < 1. || page_height < 1. || rect_width < 1. || rect_height < 1. {
        return None;
    }
    // As `object-fit: cover`: the picture scaled to cover the page, its
    // middle in the middle.
    let cover = (page_width / width).max(page_height / height);
    let left = (page_width - width * cover) / 2.;
    let top = (page_height - height * cover) / 2.;
    let out_width = (rect_width * scale).round().clamp(1., LARGEST_PIECE) as u32;
    let out_height = (rect_height * scale).round().clamp(1., LARGEST_PIECE) as u32;
    let mut piece = RgbaImage::new(out_width, out_height);
    for (x, y, pixel) in piece.enumerate_pixels_mut() {
        // The point of the page under this pixel's middle, then the place
        // in the picture, between its pixels' middles.
        let point_x = f32::from(rect.origin.x) + (x as f32 + 0.5) * rect_width / out_width as f32;
        let point_y = f32::from(rect.origin.y) + (y as f32 + 0.5) * rect_height / out_height as f32;
        let [r, g, b, a] = sample(blurred, (point_x - left) / cover - 0.5, (point_y - top) / cover - 0.5);
        // GPUI keeps its pictures as BGRA.
        pixel.0 = [b, g, r, a];
    }
    let image = Arc::new(RenderImage::new([Frame::new(piece)]));
    FROST.with_borrow_mut(|frost| {
        if let Some((_, old)) = frost.cuts.insert(key.to_string(), (wanted, image.clone())) {
            frost.stale.push(old);
        }
    });
    Some(image)
}

/// A pixel of the picture at a place between pixels, mixed from the four
/// around it; outside the picture, its nearest edge.
fn sample(image: &RgbaImage, x: f32, y: f32) -> [u8; 4] {
    let (width, height) = (image.width(), image.height());
    let x = x.clamp(0., (width - 1) as f32);
    let y = y.clamp(0., (height - 1) as f32);
    let (x0, y0) = (x.floor() as u32, y.floor() as u32);
    let (x1, y1) = ((x0 + 1).min(width - 1), (y0 + 1).min(height - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let (a, b, c, d) = (image.get_pixel(x0, y0).0, image.get_pixel(x1, y0).0, image.get_pixel(x0, y1).0, image.get_pixel(x1, y1).0);
    let mut out = [0u8; 4];
    for channel in 0..4 {
        let top = f32::from(a[channel]) * (1. - fx) + f32::from(b[channel]) * fx;
        let bottom = f32::from(c[channel]) * (1. - fx) + f32::from(d[channel]) * fx;
        out[channel] = (top * (1. - fy) + bottom * fy).round().clamp(0., 255.) as u8;
    }
    out
}

/// The pieces cut for a window whose new tab is no longer in view: they
/// are made again when it is.
pub fn release(prefix: &str) {
    FROST.with_borrow_mut(|frost| {
        let gone: Vec<String> = frost.cuts.keys().filter(|key| key.starts_with(prefix)).cloned().collect();
        for key in gone {
            if let Some((_, image)) = frost.cuts.remove(&key) {
                frost.stale.push(image);
            }
        }
    });
}

/// Gives the pieces no longer drawn back to the GPU, in every window.
pub fn drop_stale(window: &mut Window, cx: &mut App) {
    let stale = FROST.with_borrow_mut(|frost| std::mem::take(&mut frost.stale));
    for image in stale {
        cx.drop_image(image, Some(&mut *window));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuts_the_piece_under_a_card_at_its_size() {
        let mut picture = RgbaImage::new(100, 50);
        // Left half red, right half blue.
        for (x, _, pixel) in picture.enumerate_pixels_mut() {
            pixel.0 = if x < 50 { [255, 0, 0, 255] } else { [0, 0, 255, 255] };
        }
        let page = gpui::size(gpui::px(200.), gpui::px(100.));
        let rect = Bounds { origin: gpui::point(gpui::px(150.), gpui::px(20.)), size: gpui::size(gpui::px(40.), gpui::px(20.)) };
        let image = cut("card", "test", &picture, rect, page, 2.).expect("a piece");
        // Two pixels to the point, not stretched.
        assert_eq!((image.size(0).width.0, image.size(0).height.0), (80, 40));
        // Blue, as BGRA: the first byte is blue; and wholly opaque at the
        // edge, with no dark rim.
        assert_eq!(&image.as_bytes(0).expect("bytes")[..4], &[255, 0, 0, 255]);
        // The same place again gives the same piece.
        let again = cut("card", "test", &picture, rect, page, 2.).expect("a piece");
        assert!(Arc::ptr_eq(&image, &again));
        // Let go, it is made again.
        release("car");
        let new = cut("card", "test", &picture, rect, page, 2.).expect("a piece");
        assert!(!Arc::ptr_eq(&image, &new));
    }

    #[test]
    fn samples_between_pixels() {
        let mut picture = RgbaImage::new(2, 1);
        picture.put_pixel(0, 0, image::Rgba([0, 0, 0, 255]));
        picture.put_pixel(1, 0, image::Rgba([200, 100, 50, 255]));
        assert_eq!(sample(&picture, 0.5, 0.), [100, 50, 25, 255]);
        assert_eq!(sample(&picture, -3., 0.), [0, 0, 0, 255]);
        assert_eq!(sample(&picture, 9., 0.), [200, 100, 50, 255]);
    }
}
