//! Native messaging, as Chrome does it: an extension talks to an app of the
//! computer through a small program the app installs (its "host"),
//! described by a JSON manifest that Chrome finds (in its folders on the
//! Mac, through the registry on Windows: each system's crate knows where).
//! Sail reads the same manifests, so an app that works with Chrome works
//! with Sail.
//!
//! The host is started with the extension's origin as its argument; each
//! message is JSON, after its length in four bytes (the computer's own
//! order, little-endian on the Mac and on Windows).

use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use serde::Deserialize;

/// The most a host may send in one message, as in Chrome: 1 MB.
pub const MOST_FROM_HOST: usize = 1024 * 1024;

/// A host, as its manifest describes it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Host {
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// The program to start.
    pub path: PathBuf,
    /// Only `stdio` exists.
    #[serde(rename = "type", default)]
    pub kind: String,
    /// The extensions allowed to talk to it: `chrome-extension://<id>/`.
    #[serde(default)]
    pub allowed_origins: Vec<String>,
}

/// Chrome's rule for a host's name: lowercase letters, digits, dots and
/// underscores, never starting or ending with a dot, never two dots.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '_')
        && !name.starts_with('.')
        && !name.ends_with('.')
        && !name.contains("..")
}

/// The origin an extension has for the hosts.
pub fn origin(extension_id: &str) -> String {
    format!("chrome-extension://{extension_id}/")
}

/// The host named, from the first folder that has its manifest, if it lets
/// this extension talk to it; otherwise why not, in words.
pub fn find_host(name: &str, extension_id: &str, folders: &[PathBuf]) -> Result<Host, String> {
    if !valid_name(name) {
        return Err(format!("«{name}» non è un nome di app valido."));
    }
    let manifests: Vec<PathBuf> = folders.iter().map(|folder| folder.join(format!("{name}.json"))).collect();
    host_from(name, extension_id, &manifests)
}

/// The host from the first of these manifests that exists (on Windows the
/// registry names each manifest's file), if it lets this extension talk to
/// it; otherwise why not, in words.
pub fn host_from(name: &str, extension_id: &str, manifests: &[PathBuf]) -> Result<Host, String> {
    let Some((manifest, text)) =
        manifests.iter().find_map(|manifest| Some((manifest, std::fs::read_to_string(manifest).ok()?)))
    else {
        return Err(format!("L'app «{name}» non è installata, o non si è registrata per Chrome."));
    };
    let mut host: Host = serde_json::from_str(&text).map_err(|_| format!("Il manifest dell'app «{name}» non si legge."))?;
    if host.kind != "stdio" {
        return Err(format!("L'app «{name}» non parla con le estensioni nel modo di Chrome."));
    }
    if !host.allowed_origins.iter().any(|allowed| allowed == &origin(extension_id)) {
        return Err(format!("L'app «{name}» non accetta questa estensione."));
    }
    if host.path.as_os_str().is_empty() {
        return Err(format!("L'app «{name}» non dice dove sta il suo programma."));
    }
    // On Windows Chrome lets the program's path be relative to its manifest.
    if host.path.is_relative()
        && let Some(folder) = manifest.parent()
    {
        host.path = folder.join(&host.path);
    }
    if !host.path.is_absolute() {
        return Err(format!("L'app «{name}» non dice dove sta il suo programma."));
    }
    Ok(host)
}

/// What tells one version of a host's program from another: its size and
/// when it last changed. A program macOS refused is tried again only once
/// it changes (an update of the app, or of macOS).
pub fn stamp(program: &Path) -> Option<String> {
    let metadata = std::fs::metadata(program).ok()?;
    let changed = metadata.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    Some(format!("{}-{changed}", metadata.len()))
}

/// Whether the list of refused programs (one `stamp<TAB>path` a line) has
/// this one, in this version.
pub fn is_refused(list: &str, program: &Path, stamp: &str) -> bool {
    list.lines().any(|line| line.split_once('\t') == Some((stamp, &*program.to_string_lossy())))
}

/// The list with this program added, its older versions taken out.
pub fn with_refused(list: &str, program: &Path, stamp: &str) -> String {
    let path = program.to_string_lossy();
    let mut lines: Vec<String> =
        list.lines().filter(|line| line.split_once('\t').is_some_and(|(_, other)| other != path)).map(str::to_string).collect();
    lines.push(format!("{stamp}\t{path}"));
    lines.join("\n") + "\n"
}

/// The app a host's program belongs to, as the system names it: the first
/// `.app` in its path (the Mac), or the program's own name, without `.exe`.
pub fn app_name(program: &Path) -> String {
    program
        .components()
        .filter_map(|part| part.as_os_str().to_str())
        .find_map(|part| part.strip_suffix(".app"))
        .or_else(|| program.file_stem().and_then(|name| name.to_str()))
        .unwrap_or_default()
        .to_string()
}

/// A message as the host reads it: its length, then the JSON.
pub fn frame(json: &[u8]) -> Vec<u8> {
    let mut framed = Vec::with_capacity(json.len() + 4);
    framed.extend_from_slice(&(json.len() as u32).to_le_bytes());
    framed.extend_from_slice(json);
    framed
}

/// Writes one message to the host.
pub fn write_message(to: &mut impl Write, json: &[u8]) -> io::Result<()> {
    to.write_all(&frame(json))?;
    to.flush()
}

/// Reads one message from the host; none when it closed its side.
pub fn read_message(from: &mut impl Read) -> io::Result<Option<Vec<u8>>> {
    let mut length = [0u8; 4];
    match from.read_exact(&mut length) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => return Err(error),
    }
    let length = u32::from_le_bytes(length) as usize;
    if length > MOST_FROM_HOST {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "message too long"));
    }
    let mut json = vec![0u8; length];
    from.read_exact(&mut json)?;
    Ok(Some(json))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_go_with_their_length() {
        let framed = frame(br#"{"a":1}"#);
        assert_eq!(&framed[..4], &[7, 0, 0, 0]);
        let mut reader = std::io::Cursor::new([framed.clone(), frame(b"2")].concat());
        assert_eq!(read_message(&mut reader).unwrap().as_deref(), Some(&br#"{"a":1}"#[..]));
        assert_eq!(read_message(&mut reader).unwrap().as_deref(), Some(&b"2"[..]));
        assert_eq!(read_message(&mut reader).unwrap(), None);
        let mut huge = std::io::Cursor::new(((MOST_FROM_HOST + 1) as u32).to_le_bytes().to_vec());
        assert!(read_message(&mut huge).is_err());
    }

    #[test]
    fn refused_programs_are_remembered_by_version() {
        let program = Path::new("/Applications/Example.app/Contents/MacOS/host");
        let list = with_refused("", program, "10-1");
        assert!(is_refused(&list, program, "10-1"));
        assert!(!is_refused(&list, program, "12-2"));
        let list = with_refused(&list, program, "12-2");
        assert_eq!(list, "12-2\t/Applications/Example.app/Contents/MacOS/host\n");
        assert_eq!(app_name(program), "Example");
        assert_eq!(app_name(Path::new("/usr/local/bin/host")), "host");
    }

    #[test]
    fn names_follow_chromes_rule() {
        assert!(valid_name("com.rms.switcher_passwords"));
        assert!(!valid_name("../etc/passwd"));
        assert!(!valid_name("Com.Upper"));
        assert!(!valid_name(".start"));
        assert!(!valid_name("a..b"));
        assert!(!valid_name(""));
    }

    #[test]
    fn finds_the_host_that_lets_the_extension_in() {
        let dir = std::env::temp_dir().join(format!("sail-native-{}", std::process::id()));
        let (first, second) = (dir.join("one"), dir.join("two"));
        std::fs::create_dir_all(&first).unwrap();
        std::fs::create_dir_all(&second).unwrap();
        let program = dir.join("Example.app").join("host");
        let manifest = |path: &str, origin: &str| {
            serde_json::json!({"name": "com.example.app", "path": path, "type": "stdio", "allowed_origins": [origin]}).to_string()
        };
        let allowed = "chrome-extension://abcdefghijklmnopabcdefghijklmnop/";
        std::fs::write(second.join("com.example.app.json"), manifest(&program.to_string_lossy(), allowed)).unwrap();
        let folders = vec![first.clone(), second.clone()];
        let host = find_host("com.example.app", "abcdefghijklmnopabcdefghijklmnop", &folders).unwrap();
        assert_eq!(host.path, program);
        assert!(find_host("com.example.app", "pppppppppppppppppppppppppppppppp", &folders).unwrap_err().contains("non accetta"));
        assert!(find_host("com.example.missing", "abcdefghijklmnopabcdefghijklmnop", &folders).unwrap_err().contains("non è installata"));

        // A path relative to the manifest, as Chrome allows on Windows.
        std::fs::write(first.join("com.example.app.json"), manifest("host.exe", allowed)).unwrap();
        let host = host_from("com.example.app", "abcdefghijklmnopabcdefghijklmnop", &[first.join("com.example.app.json")]).unwrap();
        assert_eq!(host.path, first.join("host.exe"));
        std::fs::write(first.join("com.example.app.json"), manifest("", allowed)).unwrap();
        assert!(find_host("com.example.app", "abcdefghijklmnopabcdefghijklmnop", &folders).unwrap_err().contains("non dice dove"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
