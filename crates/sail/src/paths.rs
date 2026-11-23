//! Where Sail keeps its files: `~/Library/Application Support/Sail`.

use std::path::PathBuf;

pub fn data_dir() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let dir = home.join("Library/Application Support/Sail");
    let _ = std::fs::create_dir_all(&dir);
    dir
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
