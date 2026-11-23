//! Where downloads go and how their sizes read.

use std::path::{Path, PathBuf};

/// A free path for `suggested` in `dir`: `report.pdf`, then `report (1).pdf`,
/// `report (2).pdf`… The name loses any folder part a server put in it.
pub fn unique_destination(dir: &Path, suggested: &str, exists: impl Fn(&Path) -> bool) -> PathBuf {
    let name = suggested
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .trim()
        .trim_start_matches('.');
    let name = if name.is_empty() { "download" } else { name };
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem, Some(extension)),
        _ => (name, None),
    };
    let candidate = |n: u32| {
        let stem = if n == 0 { stem.to_string() } else { format!("{stem} ({n})") };
        match extension {
            Some(extension) => dir.join(format!("{stem}.{extension}")),
            None => dir.join(stem),
        }
    };
    (0..10_000)
        .map(candidate)
        .find(|path| !exists(path))
        .unwrap_or_else(|| candidate(10_000))
}

/// A size as Italians read it: `850 KB`, `12,3 MB`, `1,2 GB`.
pub fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1000. && unit < UNITS.len() - 1 {
        value /= 1000.;
        unit += 1;
    }
    if unit <= 1 {
        format!("{} {}", value.round() as u64, UNITS[unit])
    } else {
        format!("{:.1} {}", value, UNITS[unit]).replace('.', ",")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_name_when_free() {
        let path = unique_destination(Path::new("/d"), "report.pdf", |_| false);
        assert_eq!(path, Path::new("/d/report.pdf"));
    }

    #[test]
    fn numbers_taken_names() {
        let taken = [Path::new("/d/report.pdf"), Path::new("/d/report (1).pdf")];
        let path = unique_destination(Path::new("/d"), "report.pdf", |path| taken.contains(&path));
        assert_eq!(path, Path::new("/d/report (2).pdf"));
    }

    #[test]
    fn drops_folders_and_hidden_dots() {
        assert_eq!(
            unique_destination(Path::new("/d"), "../../etc/passwd", |_| false),
            Path::new("/d/passwd")
        );
        assert_eq!(
            unique_destination(Path::new("/d"), ".bashrc", |_| false),
            Path::new("/d/bashrc")
        );
        assert_eq!(unique_destination(Path::new("/d"), "  ", |_| false), Path::new("/d/download"));
    }

    #[test]
    fn names_without_extension() {
        let taken = [Path::new("/d/LICENSE")];
        let path = unique_destination(Path::new("/d"), "LICENSE", |path| taken.contains(&path));
        assert_eq!(path, Path::new("/d/LICENSE (1)"));
    }

    #[test]
    fn sizes_read_in_italian() {
        assert_eq!(format_size(512), "512 B");
        assert_eq!(format_size(850_000), "850 KB");
        assert_eq!(format_size(12_345_678), "12,3 MB");
        assert_eq!(format_size(1_200_000_000), "1,2 GB");
    }
}
