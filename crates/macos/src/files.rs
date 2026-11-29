//! What Sail asks of the Mac about files and folders: where apps keep their
//! data, opening and showing files, downloading and unpacking, marking what
//! came from the internet. The crate for Windows has the same functions.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

/// Where the apps keep their data: `~/Library/Application Support`.
pub fn data_home() -> PathBuf {
    home().join("Library/Application Support")
}

/// Chrome's first profile, with its history and bookmarks.
pub fn chrome_profile() -> PathBuf {
    data_home().join("Google/Chrome/Default")
}

/// Edge's first profile, the same kind as Chrome's.
pub fn edge_profile() -> PathBuf {
    data_home().join("Microsoft Edge/Default")
}

/// The tabs Arc keeps in its sidebar.
pub fn arc_sidebar() -> PathBuf {
    data_home().join("Arc/StorableSidebar.json")
}

/// An app installed for everyone, by its name (`Google Chrome`, `Arc`,
/// `Sail`), if it is there.
pub fn installed_app(name: &str) -> Option<PathBuf> {
    let app = PathBuf::from("/Applications").join(format!("{name}.app"));
    app.exists().then_some(app)
}

/// Opens a file or a folder with its app (the Finder for a folder).
pub fn open(path: &Path) {
    let _ = Command::new("/usr/bin/open").arg(path).status();
}

/// Shows a file in the Finder, selected.
pub fn reveal(path: &Path) {
    let _ = Command::new("/usr/bin/open").arg("-R").arg(path).status();
}

/// Opens text files in the Mac's text editor.
pub fn edit_text(paths: &[&Path]) {
    let _ = Command::new("/usr/bin/open").arg("-e").args(paths).status();
}

/// Marks a file as downloaded from the internet, as Safari does, so macOS
/// checks it before it first opens.
pub fn mark_downloaded(path: &Path) {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or_default();
    let _ = Command::new("/usr/bin/xattr")
        .args(["-w", "com.apple.quarantine", &format!("0081;{seconds:08x};Sail;")])
        .arg(path)
        .status();
}

/// Downloads `url` into `to`, giving up after `seconds`, or when the file
/// would be larger than `most` bytes; says whether it worked.
pub fn download(url: &str, to: &Path, seconds: u32, most: Option<u64>) -> bool {
    let mut command = Command::new("/usr/bin/curl");
    command.args(["-fsSL", "--max-time", &seconds.to_string()]);
    if let Some(most) = most {
        command.args(["--max-filesize", &most.to_string()]);
    }
    command
        .arg("-o")
        .arg(to)
        .arg(url)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// Unpacks a ZIP archive into a folder; says whether it worked.
pub fn unzip(archive: &Path, folder: &Path) -> bool {
    Command::new("/usr/bin/ditto")
        .args(["-x", "-k"])
        .arg(archive)
        .arg(folder)
        .status()
        .is_ok_and(|status| status.success())
}
