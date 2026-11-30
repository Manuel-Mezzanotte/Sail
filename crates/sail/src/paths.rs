//! Where Sail keeps its files: the folder `Sail` where the system's apps
//! keep their data (`~/Library/Application Support` on the Mac), or the
//! folder in `SAIL_DATA_DIR`, which tests and trial runs use so they never
//! touch the real session, history and downloads.

use std::path::PathBuf;

pub fn data_dir() -> PathBuf {
    let dir = match std::env::var_os("SAIL_DATA_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => platform::files::data_home().join("Sail"),
    };
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// A trial run, with its own data folder (`SAIL_DATA_DIR`): it never
/// touches the user's real data, passwords included.
pub fn is_trial() -> bool {
    std::env::var_os("SAIL_DATA_DIR").is_some()
}

/// A folder inside the data folder, created if missing.
pub fn data_subdir(name: &str) -> PathBuf {
    let dir = data_dir().join(name);
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Writes through a temporary file, so a crash never leaves half a file.
pub fn write_atomically(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    let temporary = path.with_extension("tmp");
    std::fs::write(&temporary, bytes)?;
    std::fs::rename(&temporary, path)
}
