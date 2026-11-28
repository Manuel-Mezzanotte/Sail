//! Pictures Sail makes for itself: the sites' icons, the favorites' own
//! icons, the new tab's background, the apps' icons for the settings. On
//! the Mac `sips` reads every picture macOS knows (HEIC and `.icns`
//! included). The crate for Windows has the same functions.

use std::path::Path;
use std::process::{Command, Stdio};

/// `source` as a PNG of at most `largest` pixels a side, in `out`; says
/// whether it worked.
pub fn to_png(source: &Path, out: &Path, largest: u32) -> bool {
    Command::new("/usr/bin/sips")
        .args(["-s", "format", "png", "-Z", &largest.to_string()])
        .arg(source)
        .arg("--out")
        .arg(out)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
        && out.exists()
}

/// `source` as a JPEG in `out`, made smaller if it is larger than
/// `largest` pixels a side (never larger); says whether it worked.
pub fn to_jpeg(source: &Path, out: &Path, largest: u32) -> bool {
    let Ok(size) = Command::new("/usr/bin/sips").args(["-g", "pixelWidth", "-g", "pixelHeight"]).arg(source).output() else {
        return false;
    };
    let Some(side) = String::from_utf8_lossy(&size.stdout)
        .lines()
        .filter_map(|line| line.split(':').nth(1)?.trim().parse::<u32>().ok())
        .max()
    else {
        return false;
    };
    let mut command = Command::new("/usr/bin/sips");
    command.args(["-s", "format", "jpeg", "-s", "formatOptions", "88"]);
    // `-Z` would enlarge a smaller picture.
    if side > largest {
        command.args(["-Z", &largest.to_string()]);
    }
    command.arg(source).arg("--out").arg(out).output().is_ok_and(|done| done.status.success()) && out.exists()
}

/// An app's icon (the `.icns` its Info.plist names) as a 128-pixel PNG;
/// says whether it worked.
pub fn app_icon(app: &Path, out: &Path) -> bool {
    let named = Command::new("/usr/libexec/PlistBuddy")
        .args(["-c", "Print :CFBundleIconFile"])
        .arg(app.join("Contents/Info.plist"))
        .output()
        .ok()
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
        .filter(|name| !name.is_empty());
    let Some(named) = named else { return false };
    let file = if named.ends_with(".icns") { named } else { format!("{named}.icns") };
    Command::new("/usr/bin/sips")
        .args(["-s", "format", "png", "--resampleWidth", "128"])
        .arg(app.join("Contents/Resources").join(file))
        .arg("--out")
        .arg(out)
        .output()
        .is_ok_and(|output| output.status.success())
        && out.exists()
}

/// A site's icon as the icon of a small app (`.icns`, 256 pixels).
pub(crate) fn to_app_icon(source: &Path, out: &Path) -> bool {
    Command::new("/usr/bin/sips")
        .args(["-z", "256", "256", "-s", "format", "icns"])
        .arg(source)
        .arg("--out")
        .arg(out)
        .output()
        .is_ok_and(|output| output.status.success())
}
