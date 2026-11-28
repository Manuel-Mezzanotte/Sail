//! Small pictures of the new tab's backdrops, for choosing one in the
//! settings: each made once in the background, a few kilobytes, never the
//! whole picture decoded on the way to the screen.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use gpui::{App, RenderImage};
use image::{Frame, imageops};

/// How wide a small picture is, in pixels.
const WIDTH: u32 = 320;

#[derive(Default)]
struct Thumbs {
    made: HashMap<String, Arc<RenderImage>>,
    pending: HashSet<String>,
}

thread_local! {
    static THUMBS: RefCell<Thumbs> = RefCell::new(Thumbs::default());
}

/// The small picture for `key`, if made; otherwise it is made in the
/// background from `bytes` and the windows are drawn again when it is.
pub fn get(key: &str, bytes: impl FnOnce() -> Option<Vec<u8>> + Send + 'static, cx: &mut App) -> Option<Arc<RenderImage>> {
    if let Some(made) = THUMBS.with_borrow(|thumbs| thumbs.made.get(key).cloned()) {
        return Some(made);
    }
    if !THUMBS.with_borrow_mut(|thumbs| thumbs.pending.insert(key.to_string())) {
        return None;
    }
    let key = key.to_string();
    let work = cx.background_executor().spawn(async move { bytes().and_then(|bytes| small(&bytes)) });
    cx.spawn(async move |cx| {
        let image = work.await;
        cx.update(|cx| {
            THUMBS.with_borrow_mut(|thumbs| {
                thumbs.pending.remove(&key);
                if let Some(image) = image {
                    thumbs.made.insert(key, Arc::new(image));
                }
            });
            cx.refresh_windows();
        });
    })
    .detach();
    None
}

/// The picture made small, as GPUI keeps them (BGRA).
fn small(bytes: &[u8]) -> Option<RenderImage> {
    let picture = image::load_from_memory(bytes).ok()?;
    let height = (u64::from(WIDTH) * u64::from(picture.height()) / u64::from(picture.width().max(1))).max(1) as u32;
    let mut small = picture.resize_exact(WIDTH, height, imageops::FilterType::Triangle).to_rgba8();
    for pixel in small.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Some(RenderImage::new([Frame::new(small)]))
}
