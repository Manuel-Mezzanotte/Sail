//! What Sail asks of Windows about files and folders: where apps keep their
//! data, opening and showing files, downloading and unpacking, marking what
//! came from the internet. The crate for the Mac has the same functions.

use std::path::{Path, PathBuf};
use std::process::Stdio;

use crate::{quiet, system32};

fn folder(variable: &str) -> PathBuf {
    std::env::var_os(variable).map(PathBuf::from).unwrap_or_default()
}

/// Where the apps keep their data: `%APPDATA%` (`AppData\Roaming`).
pub fn data_home() -> PathBuf {
    folder("APPDATA")
}

/// Where the apps keep what stays on this computer (`AppData\Local`).
pub(crate) fn local_home() -> PathBuf {
    folder("LOCALAPPDATA")
}

/// Chrome's first profile, with its history and bookmarks.
pub fn chrome_profile() -> PathBuf {
    local_home().join("Google\\Chrome\\User Data\\Default")
}

/// Edge's first profile, the same kind as Chrome's.
pub fn edge_profile() -> PathBuf {
    local_home().join("Microsoft\\Edge\\User Data\\Default")
}

/// The tabs Arc keeps in its sidebar: Arc for Windows is an app of the
/// Store, whose folder ends with an id of its own.
pub fn arc_sidebar() -> PathBuf {
    let packages = local_home().join("Packages");
    std::fs::read_dir(&packages)
        .ok()
        .and_then(|entries| {
            entries
                .flatten()
                .find(|entry| entry.file_name().to_string_lossy().starts_with("TheBrowserCompany.Arc"))
        })
        .map(|arc| arc.path().join("LocalCache\\Local\\Arc\\StorableSidebar.json"))
        .unwrap_or_else(|| packages.join("Arc\\StorableSidebar.json"))
}

/// An installed app, by its name (`Google Chrome`, `Arc`, `Sail`): its
/// program, if it is there.
pub fn installed_app(name: &str) -> Option<PathBuf> {
    let found = |paths: Vec<PathBuf>| paths.into_iter().find(|path| path.exists());
    match name {
        "Sail" => std::env::current_exe().ok(),
        "Google Chrome" => found(vec![
            folder("ProgramFiles").join("Google\\Chrome\\Application\\chrome.exe"),
            folder("ProgramFiles(x86)").join("Google\\Chrome\\Application\\chrome.exe"),
            local_home().join("Google\\Chrome\\Application\\chrome.exe"),
        ]),
        "Microsoft Edge" => found(vec![
            folder("ProgramFiles(x86)").join("Microsoft\\Edge\\Application\\msedge.exe"),
            folder("ProgramFiles").join("Microsoft\\Edge\\Application\\msedge.exe"),
        ]),
        "Arc" => arc_sidebar().exists().then(|| local_home().join("Microsoft\\WindowsApps\\Arc.exe")),
        _ => None,
    }
}

/// Opens a file or a folder with its app (Esplora file for a folder).
pub fn open(path: &Path) {
    let _ = quiet(system32("..\\explorer.exe")).arg(path).spawn();
}

/// Shows a file in Esplora file, selected.
pub fn reveal(path: &Path) {
    use std::os::windows::process::CommandExt;
    let _ = quiet(system32("..\\explorer.exe")).raw_arg(format!("/select,\"{}\"", path.display())).spawn();
}

/// Opens text files in Notepad, one window each.
pub fn edit_text(paths: &[&Path]) {
    for path in paths {
        let _ = quiet(system32("notepad.exe")).arg(path).spawn();
    }
}

/// Marks a file as downloaded from the internet, as Edge does (its "Mark
/// of the Web"), so Windows checks it before it first opens.
pub fn mark_downloaded(path: &Path) {
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    let _ = std::fs::write(PathBuf::from(stream), "[ZoneTransfer]\r\nZoneId=3\r\n");
}

/// Downloads `url` into `to` with Windows' own curl, giving up after
/// `seconds`, or when the file would be larger than `most` bytes; says
/// whether it worked.
pub fn download(url: &str, to: &Path, seconds: u32, most: Option<u64>) -> bool {
    let mut command = quiet(system32("curl.exe"));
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

/// Unpacks a ZIP archive into a folder with Windows' own tar; says whether
/// it worked.
pub fn unzip(archive: &Path, folder: &Path) -> bool {
    quiet(system32("tar.exe"))
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(folder)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}
