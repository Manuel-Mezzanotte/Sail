//! What Sail asks of Windows for its settings: how much memory is left,
//! whether the system is dark, the Recycle Bin, the about box, forgetting
//! the sites' data. Being the default browser and the small app for the
//! taskbar come with phase 7 of `docs/PIANO-WINDOWS.md`.

use std::ffi::c_void;

/// The window's buttons (riduci, ingrandisci, chiudi) are at its top right,
/// drawn by Sail itself over a strip above the page.
pub const WINDOW_CONTROLS_ON_LEFT: bool = false;

/// No video in the sidebar: WebView2 keeps the clicks on its page, so the
/// sidebar could not move or bring back the video. Leaving its tab, a video
/// goes to Windows' own picture-in-picture window.
pub const VIDEO_IN_SIDEBAR: bool = false;

pub use crate::instance::{hand_to_running, hear_later_starts};

/// The engine of the pages, as the interface names it.
pub const ENGINE: &str = "WebView2";

/// The system's own things, as the interface names them.
pub const SYSTEM_NAME: &str = "Windows";
pub const THIS_COMPUTER: &str = "questo PC";
pub const SHOW_IN_FILES: &str = "Mostra in Esplora file";
pub const PASSWORDS_KEPT: &str = "nella Gestione credenziali di Windows";
pub const PASSWORDS_PLACE: &str = "Nella Gestione credenziali di Windows.";
pub const ADD_SITE_APP: &str = "Aggiungi al menu Start come app";

/// What Sail is, for the window «Informazioni».
pub const ABOUT: &str = "Un browser personale e leggero per Windows, in Rust, sulle pagine di WebView2.";
use std::path::{Path, PathBuf};
use std::ptr::NonNull;

use sail_core::MemoryPressure;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::UI::Shell::{FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, SHFILEOPSTRUCTW, SHFileOperationW};
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONINFORMATION, MessageBoxW};
use windows::core::{HSTRING, PCWSTR, w};

/// How short of memory Windows is: warning past 85% in use, critical past
/// 95%.
pub fn memory_pressure() -> MemoryPressure {
    let mut status = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: the structure says its own size, as the call wants.
    if unsafe { GlobalMemoryStatusEx(&mut status) }.is_err() {
        return MemoryPressure::Normal;
    }
    match status.dwMemoryLoad {
        96.. => MemoryPressure::Critical,
        86.. => MemoryPressure::Warning,
        _ => MemoryPressure::Normal,
    }
}

/// Sail runs as an app (always, on Windows).
pub fn is_app() -> bool {
    true
}

/// The name Sail's links are registered under in Windows (by the install
/// script, `scripts/windows/install.ps1`).
pub const PROG_ID: &str = "SailHTML";

/// Whether Sail is Windows' default browser: the program the user chose
/// for https links is Sail's.
pub fn is_default_browser() -> bool {
    let mut chosen = [0u16; 128];
    let mut size = std::mem::size_of_val(&chosen) as u32;
    // SAFETY: a string value into a buffer, with its size in bytes.
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\Shell\\Associations\\UrlAssociations\\https\\UserChoice"),
            w!("ProgId"),
            RRF_RT_REG_SZ,
            None,
            Some(chosen.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if read.is_err() {
        return false;
    }
    let length = chosen.iter().position(|&unit| unit == 0).unwrap_or(chosen.len());
    String::from_utf16_lossy(&chosen[..length]) == PROG_ID
}

/// Opens Windows' settings for the default apps on Sail's own page, where
/// the user chooses: Windows lets no app choose by itself.
pub fn become_default_browser(done: impl FnOnce(bool) + 'static) {
    let _ = crate::quiet(crate::system32("..\\explorer.exe")).arg("ms-settings:defaultapps?registeredAppUser=Sail").spawn();
    done(false);
}

/// Forgets every site's data of a profile; says when it is done.
pub fn clear_website_data(profile: Option<&str>, done: impl FnOnce() + 'static) {
    crate::page::clear_data(profile, None, done);
}

/// Forgets one site's data, cookies included; says when it is done.
pub fn clear_site_data(profile: Option<&str>, site: &str, done: impl FnOnce() + 'static) {
    crate::page::clear_data(profile, Some(site), done);
}

/// The picture-in-picture windows are Chromium's own on Windows.
pub fn enlarge_pip_windows() {}

/// For trials on the Mac (`pip-dump`); Windows' picture-in-picture is
/// Chromium's own window.
pub fn describe_pip() {}

/// Sail's own picture-in-picture is the Mac's (`pip-do`).
pub fn pip_debug(_line: &str) {}

/// Trials drive the mouse on the Mac only.
pub fn debug_drag(_host: NonNull<c_void>, _from: (f64, f64), _to: (f64, f64)) {}

/// Windows' sharing comes later, if it is wanted.
pub fn share(_host: NonNull<c_void>, _rect: [f64; 4], _address: &str) {}

/// Handoff is the Mac's own.
pub fn set_handoff(_address: Option<&str>) {}

/// Whether the apps should be dark, as in Windows' settings
/// («Modalità app predefinita: Scuro»).
pub fn prefers_dark() -> bool {
    let mut light: u32 = 1;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: a DWORD value into a u32, with its size.
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut light).cast()),
            Some(&mut size),
        )
    };
    read.is_ok() && light == 0
}

/// Moves a file to the Recycle Bin; says whether it worked.
pub fn move_to_trash(path: &Path) -> bool {
    // The list of files ends with two zeros.
    let mut from: Vec<u16> = path.as_os_str().encode_wide_vec();
    from.extend([0, 0]);
    let mut operation = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(from.as_ptr()),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT).0 as u16,
        ..Default::default()
    };
    // SAFETY: `from` lives through the call and ends as it must.
    unsafe { SHFileOperationW(&mut operation) == 0 && !operation.fAnyOperationsAborted.as_bool() }
}

trait EncodeWide {
    fn encode_wide_vec(&self) -> Vec<u16>;
}

impl EncodeWide for std::ffi::OsStr {
    fn encode_wide_vec(&self) -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        self.encode_wide().collect()
    }
}

/// The about box: Sail's name and version.
pub fn show_about_panel() {
    let text = format!("Sail {}\nBrowser personale, in Rust.", env!("CARGO_PKG_VERSION"));
    crate::later::later(move || {
        // SAFETY: the strings live through the call.
        unsafe { MessageBoxW(None, &HSTRING::from(text), w!("Informazioni su Sail"), MB_ICONINFORMATION) };
    });
}

/// «Aggiungi al menu Start come app»: a shortcut named `name` in the Start
/// menu's «Sail» folder, with the site's icon if there is one, that opens
/// `url` in Sail (the Sail already open takes it). Gives the shortcut, for
/// Esplora file to show it and the user to pin it to the taskbar.
pub fn add_site_app(name: &str, site: &str, url: &str, icon: Option<&Path>) -> Option<PathBuf> {
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile};
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::Interface;
    let start = std::env::var_os("APPDATA").map(PathBuf::from)?.join("Microsoft\\Windows\\Start Menu\\Programs\\Sail");
    std::fs::create_dir_all(&start).ok()?;
    let file: String = name.chars().map(|c| if r#"\/:*?"<>|"#.contains(c) { '_' } else { c }).collect();
    let shortcut = start.join(format!("{}.lnk", file.trim()));
    // The site's icon as Windows wants it, beside Sail's data.
    let icons = crate::files::data_home().join("Sail").join("site-apps");
    let _ = std::fs::create_dir_all(&icons);
    let site_file: String = site.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-').collect();
    let icon = icon.and_then(|png| {
        let picture = image::open(png).ok()?;
        let picture = if picture.width().max(picture.height()) > 256 { picture.resize(256, 256, image::imageops::FilterType::Lanczos3) } else { picture };
        let out = icons.join(format!("{site_file}.ico"));
        picture.save_with_format(&out, image::ImageFormat::Ico).ok()?;
        Some(out)
    });
    let program = std::env::current_exe().ok()?;
    // SAFETY: Windows' own shortcut object; the strings live through the
    // calls; COM is up on GPUI's thread.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        link.SetPath(&HSTRING::from(program.as_os_str())).ok()?;
        link.SetArguments(&HSTRING::from(url)).ok()?;
        link.SetDescription(&HSTRING::from(format!("{name}, in Sail"))).ok()?;
        match &icon {
            Some(icon) => link.SetIconLocation(&HSTRING::from(icon.as_os_str()), 0).ok()?,
            None => link.SetIconLocation(&HSTRING::from(program.as_os_str()), 0).ok()?,
        }
        link.cast::<IPersistFile>().ok()?.Save(&HSTRING::from(shortcut.as_os_str()), true).ok()?;
    }
    Some(shortcut)
}

/// A moment given in seconds since 1970, in Windows' time zone.
pub fn local_time(seconds: i64) -> sail_core::clock::LocalTime {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    // Windows counts hundreds of nanoseconds since 1601.
    let hundreds = (seconds + 11_644_473_600).max(0) as u64 * 10_000_000;
    let file = FILETIME { dwLowDateTime: hundreds as u32, dwHighDateTime: (hundreds >> 32) as u32 };
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    // SAFETY: plain structures in and out.
    let read = unsafe { FileTimeToSystemTime(&file, &mut utc).is_ok() && SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).is_ok() };
    if !read {
        return sail_core::clock::LocalTime::EPOCH;
    }
    sail_core::clock::LocalTime {
        year: i32::from(local.wYear),
        month: u32::from(local.wMonth),
        day: u32::from(local.wDay),
        weekday: u32::from(local.wDayOfWeek),
        hour: u32::from(local.wHour),
        minute: u32::from(local.wMinute),
        second: u32::from(local.wSecond),
    }
}
