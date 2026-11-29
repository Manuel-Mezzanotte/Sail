//! The windows over the page: GPUI's own windows (the command bar, the
//! panels), owned by Sail's window so they stay over it and leave the
//! taskbar alone, and the tabs' preview, a window of Windows that Sail
//! paints itself. The link's address at the bottom of the page is
//! WebView2's own bar: Sail's bubble is the Mac's.

use std::cell::Cell;
use std::ffi::c_void;
use std::ptr::NonNull;

use image::imageops::FilterType;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CLIP_DEFAULT_PRECIS,
    ClientToScreen, CreateCompatibleDC, CreateDIBSection, CreateFontW, DEFAULT_CHARSET, DIB_RGB_COLORS, DT_END_ELLIPSIS,
    DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteDC, DeleteObject, DrawTextW, FW_NORMAL, OUT_DEFAULT_PRECIS, SelectObject,
    SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_HWNDPARENT, RegisterClassW, SW_HIDE, SW_SHOWNOACTIVATE,
    SetForegroundWindow, SetWindowLongPtrW, ShowWindow, ULW_ALPHA, UpdateLayeredWindow, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::w;

/// No glass of the system under the overlays yet: their cards paint
/// themselves almost opaque.
pub const NATIVE_GLASS: bool = false;

/// Makes `child` (a GPUI window) belong to `parent`, Sail's window: it
/// stays over it and goes with it when it is minimized.
pub fn attach_overlay(parent: NonNull<c_void>, child: NonNull<c_void>, focus: bool) {
    let (parent, child) = (crate::hwnd(parent), crate::hwnd(child));
    // SAFETY: both are live windows of Sail's. GPUI has already given the
    // overlay the keyboard when it asked for it.
    unsafe {
        SetWindowLongPtrW(child, GWLP_HWNDPARENT, parent.0 as isize);
        // Windows 11 draws a thin edge around a window and rounds its
        // corners: an overlay is clear, its cards have their own.
        let none = DWMWA_COLOR_NONE;
        let _ = DwmSetWindowAttribute(child, DWMWA_BORDER_COLOR, (&raw const none).cast(), std::mem::size_of_val(&none) as u32);
        let square = DWMWCP_DONOTROUND;
        let _ = DwmSetWindowAttribute(child, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const square).cast(), std::mem::size_of_val(&square) as u32);
    }
    let _ = focus;
}

/// The frosted glass under an overlay's cards: Windows' own blur comes with
/// GPUI's window background, so nothing to add here yet.
pub fn frost(_host: NonNull<c_void>, _regions: &[([f64; 4], f64)], _dark: bool) {}

/// Gives an overlay the keyboard.
pub fn make_key(host: NonNull<c_void>) {
    let window = crate::hwnd(host);
    // SAFETY: a live window of Sail's.
    unsafe {
        let _ = SetForegroundWindow(window);
        let _ = SetFocus(Some(window));
    }
}

/// The address of the link under the pointer, at the bottom of the page.
pub struct StatusBubble;

impl StatusBubble {
    pub fn new(_host: NonNull<c_void>) -> Option<Self> {
        None
    }

    pub fn show(&self, _text: &str, _page: [f64; 4]) {}

    pub fn hide(&self) {}
}

/// A tab's picture beside the sidebar, under the pointer: a layered window
/// owned by Sail's, which the pointer goes through.
pub struct TabPreview {
    host: HWND,
    window: HWND,
    shown: Cell<bool>,
}

/// The preview's width and the picture's height, in points, as on the Mac.
const PREVIEW_WIDTH: f64 = 280.;
const PICTURE_HEIGHT: f64 = 168.;
/// The card's colour (Sail's dark blue) and its title's.
const CARD: [f64; 3] = [0x16 as f64, 0x22 as f64, 0x3B as f64];
const TITLE: (u8, u8, u8) = (230, 235, 245);

impl TabPreview {
    pub fn new(host: NonNull<c_void>) -> Option<Self> {
        let host = crate::hwnd(host);
        // SAFETY: a window class and a window of Sail's own, on the main
        // thread, owned by Sail's window.
        unsafe {
            let instance = HINSTANCE(GetModuleHandleW(None).ok()?.0);
            let class = WNDCLASSW { lpfnWndProc: Some(as_drawn), hInstance: instance, lpszClassName: w!("SailTabPreview"), ..Default::default() };
            RegisterClassW(&class);
            let window = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
                w!("SailTabPreview"),
                w!(""),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance),
                None,
            )
            .ok()?;
            Some(Self { host, window, shown: Cell::new(false) })
        }
    }

    /// Shows the preview with its top left at `x, y` from the window's top
    /// left; without a picture only the title shows.
    pub fn show(&self, title: &str, png: Option<&[u8]>, x: f64, y: f64) {
        // SAFETY: Sail's live window.
        let scale = f64::from(unsafe { GetDpiForWindow(self.host) }.max(96)) / 96.;
        let pixels = |points: f64| (points * scale).round() as i32;
        let picture = png.and_then(|png| image::load_from_memory(png).ok()).map(|picture| picture.to_rgba8());
        let picture_height = if picture.is_some() { PICTURE_HEIGHT } else { 0. };
        let (width, height) = (pixels(PREVIEW_WIDTH), pixels(picture_height + 34.));
        let mut canvas = card(width, height, 12. * scale);
        if let Some(picture) = picture {
            let frame = (pixels(8.), pixels(12.), width - pixels(16.), pixels(picture_height - 8.));
            draw_picture(&mut canvas, width, &picture, frame);
        }
        let title_rect = RECT { left: pixels(12.), top: height - pixels(25.), right: width - pixels(12.), bottom: height - pixels(9.) };
        let mut origin = POINT { x: pixels(x), y: pixels(y) };
        // SAFETY: a bitmap of Sail's, as large as the canvas, drawn and
        // handed to Windows, then freed; the window is Sail's.
        unsafe {
            let _ = ClientToScreen(self.host, &mut origin);
            let dc = CreateCompatibleDC(None);
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
                let _ = DeleteDC(dc);
                return;
            };
            let pixels_out = std::slice::from_raw_parts_mut(bits.cast::<u8>(), canvas.len());
            pixels_out.copy_from_slice(&canvas);
            let old_bitmap = SelectObject(dc, bitmap.into());
            let font = CreateFontW(
                -pixels(12.),
                0,
                0,
                0,
                FW_NORMAL.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                ANTIALIASED_QUALITY,
                0,
                w!("Segoe UI"),
            );
            let old_font = SelectObject(dc, font.into());
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, COLORREF(u32::from(TITLE.0) | (u32::from(TITLE.1) << 8) | (u32::from(TITLE.2) << 16)));
            let mut text: Vec<u16> = title.encode_utf16().collect();
            let mut rect = title_rect;
            DrawTextW(dc, &mut text, &mut rect, DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX | DT_VCENTER);
            // GDI leaves the letters transparent: the card is opaque there.
            for row in title_rect.top.max(0)..title_rect.bottom.min(height) {
                for column in title_rect.left.max(0)..title_rect.right.min(width) {
                    pixels_out[((row * width + column) * 4 + 3) as usize] = 255;
                }
            }
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            let _ = UpdateLayeredWindow(
                self.window,
                None,
                Some(&origin),
                Some(&SIZE { cx: width, cy: height }),
                Some(dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            SelectObject(dc, old_font);
            SelectObject(dc, old_bitmap);
            let _ = DeleteObject(font.into());
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(dc);
            if !self.shown.replace(true) {
                let _ = ShowWindow(self.window, SW_SHOWNOACTIVATE);
            }
        }
    }

    pub fn hide(&self) {
        if self.shown.replace(false) {
            // SAFETY: Sail's own window.
            let _ = unsafe { ShowWindow(self.window, SW_HIDE) };
        }
    }
}

impl Drop for TabPreview {
    fn drop(&mut self) {
        // SAFETY: Sail's own window, not used after.
        let _ = unsafe { DestroyWindow(self.window) };
    }
}

/// The preview's window does what Windows does by default: Sail draws it
/// with `UpdateLayeredWindow`.
unsafe extern "system" fn as_drawn(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: every message as Windows handles it.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

/// The preview's card, `width` by `height` pixels with rounded corners of
/// `radius`: blue-black, a faint light edge, as Windows wants it (blue,
/// green, red, alpha, the colours multiplied by the alpha).
fn card(width: i32, height: i32, radius: f64) -> Vec<u8> {
    let mut canvas = vec![0u8; (width * height * 4) as usize];
    let (half_width, half_height) = (f64::from(width) / 2., f64::from(height) / 2.);
    for row in 0..height {
        for column in 0..width {
            // How far the pixel's centre is from the card's edge (negative
            // inside), for a rounded rectangle.
            let qx = (f64::from(column) + 0.5 - half_width).abs() - (half_width - radius);
            let qy = (f64::from(row) + 0.5 - half_height).abs() - (half_height - radius);
            let outside = qx.max(0.).hypot(qy.max(0.));
            let distance = outside + qx.max(qy).min(0.) - radius;
            let cover = (0.5 - distance).clamp(0., 1.);
            if cover == 0. {
                continue;
            }
            let edge = (distance + 1.5).clamp(0., 1.) * 0.08;
            let at = ((row * width + column) * 4) as usize;
            for (channel, base) in [CARD[2], CARD[1], CARD[0]].into_iter().enumerate() {
                canvas[at + channel] = ((base * (1. - edge) + 255. * edge) * cover).round() as u8;
            }
            canvas[at + 3] = (255. * cover).round() as u8;
        }
    }
    canvas
}

/// The page's picture in `frame` (left, top, width, height), as large as
/// it fits and centred.
fn draw_picture(canvas: &mut [u8], width: i32, picture: &image::RgbaImage, frame: (i32, i32, i32, i32)) {
    let (left, top, frame_width, frame_height) = frame;
    if frame_width <= 0 || frame_height <= 0 || picture.width() == 0 || picture.height() == 0 {
        return;
    }
    let fit = (f64::from(frame_width) / f64::from(picture.width())).min(f64::from(frame_height) / f64::from(picture.height()));
    let (shown_width, shown_height) = (((f64::from(picture.width()) * fit).round() as u32).max(1), ((f64::from(picture.height()) * fit).round() as u32).max(1));
    let small = image::imageops::resize(picture, shown_width, shown_height, FilterType::Triangle);
    let (offset_x, offset_y) = (left + (frame_width - shown_width as i32) / 2, top + (frame_height - shown_height as i32) / 2);
    for (column, row, pixel) in small.enumerate_pixels() {
        let (x, y) = (offset_x + column as i32, offset_y + row as i32);
        let at = ((y * width + x) * 4) as usize;
        let [red, green, blue, alpha] = pixel.0;
        let alpha = f64::from(alpha) / 255.;
        for (channel, value) in [blue, green, red].into_iter().enumerate() {
            canvas[at + channel] = (f64::from(value) * alpha + f64::from(canvas[at + channel]) * (1. - alpha)).round() as u8;
        }
        canvas[at + 3] = 255;
    }
}
