//! Extensions from the Chrome Web Store, before WebKit loads them: which
//! extension a store link names, where it is downloaded from, and the ZIP
//! inside the `.crx` file it comes as.

/// The extension's id in a Chrome Web Store link, or the id itself: 32
/// letters from `a` to `p`.
pub fn chrome_store_id(text: &str) -> Option<String> {
    let is_id = |part: &str| part.len() == 32 && part.bytes().all(|byte| (b'a'..=b'p').contains(&byte));
    text.trim()
        .split(['/', '?', '#', '&', '='])
        .find(|part| is_id(part))
        .map(str::to_string)
}

/// Where Chrome downloads an extension from: the store answers with the
/// latest `.crx`.
pub fn chrome_store_download(id: &str) -> String {
    format!(
        "https://clients2.google.com/service/update2/crx?response=redirect&prodversion=138.0&acceptformat=crx2,crx3&x=id%3D{id}%26uc"
    )
}

/// The host of an extension's own pages (`webkit-extension://<host>/`),
/// from its folder's name: the same at every launch, so a tab left on one
/// of its pages opens again. Letters and digits stay, the rest becomes `-`.
pub fn page_host(folder: &str) -> Option<String> {
    let mut host = String::new();
    for character in folder.chars().flat_map(char::to_lowercase) {
        if character.is_ascii_alphanumeric() {
            host.push(character);
        } else if !host.is_empty() && !host.ends_with('-') {
            host.push('-');
        }
    }
    let host = host.trim_end_matches('-');
    (!host.is_empty()).then(|| host.to_string())
}

/// Where the ZIP starts in a `.crx` file, after its header: version 3 has
/// one header block, version 2 a key and a signature.
pub fn crx_zip_offset(bytes: &[u8]) -> Option<usize> {
    let word = |at: usize| -> Option<usize> {
        let slice: [u8; 4] = bytes.get(at..at + 4)?.try_into().ok()?;
        Some(u32::from_le_bytes(slice) as usize)
    };
    if bytes.get(..4)? != b"Cr24" {
        // Already a plain ZIP.
        return bytes.starts_with(b"PK\x03\x04").then_some(0);
    }
    let offset = match word(4)? {
        3 => 12 + word(8)?,
        2 => 16 + word(8)? + word(12)?,
        _ => return None,
    };
    bytes.get(offset..offset + 4).filter(|magic| *magic == b"PK\x03\x04").map(|_| offset)
}

/// Extensions known not to work in Sail, by their Chrome Web Store id, with
/// why in a few words: the store shows them as such, and Sail does not load
/// one already installed.
pub const INCOMPATIBLE: &[(&str, &str)] = &[(
    "pejdijmoenmkgeppbflobdenhhabjlaj",
    "macOS lascia parlare con l'app Password solo Chrome e pochi altri browser.",
)];

/// Why an extension cannot work in Sail, if it is known not to.
pub fn incompatible(id: &str) -> Option<&'static str> {
    INCOMPATIBLE.iter().find(|(known, _)| *known == id).map(|(_, why)| *why)
}

/// Whether an extension's page of settings opens in a tab: `options_page`,
/// or `options_ui` with `open_in_tab`; otherwise in a dialog, as Chrome.
pub fn options_in_tab(manifest: &serde_json::Value) -> bool {
    match manifest.get("options_ui") {
        Some(ui) => ui.get("open_in_tab").and_then(serde_json::Value::as_bool).unwrap_or(false),
        None => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icloud_passwords_is_known_not_to_work() {
        assert!(incompatible("pejdijmoenmkgeppbflobdenhhabjlaj").is_some());
        assert_eq!(incompatible("cjpalhdlnbpafiamejdnhcphjbkeiagm"), None);
    }

    #[test]
    fn settings_open_in_a_tab_only_when_asked() {
        use serde_json::json;
        assert!(!options_in_tab(&json!({ "options_ui": { "page": "settings.html", "open_in_tab": false } })));
        assert!(!options_in_tab(&json!({ "options_ui": { "page": "settings.html" } })));
        assert!(options_in_tab(&json!({ "options_ui": { "page": "o.html", "open_in_tab": true } })));
        assert!(options_in_tab(&json!({ "options_page": "o.html" })));
    }

    const ID: &str = "cjpalhdlnbpafiamejdnhcphjbkeiagm";

    #[test]
    fn the_id_comes_from_a_store_link_or_alone() {
        let link = format!("https://chromewebstore.google.com/detail/ublock-origin/{ID}?hl=it");
        assert_eq!(chrome_store_id(&link).as_deref(), Some(ID));
        assert_eq!(chrome_store_id(&format!("  {ID} ")).as_deref(), Some(ID));
        assert_eq!(chrome_store_id("https://example.com/extension"), None);
        assert_eq!(chrome_store_id("zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz"), None);
        assert!(chrome_store_download(ID).contains(&format!("id%3D{ID}%26uc")));
    }

    #[test]
    fn each_extension_keeps_its_pages_address() {
        assert_eq!(page_host(ID).as_deref(), Some(ID));
        assert_eq!(page_host("Prova pulsante").as_deref(), Some("prova-pulsante"));
        assert_eq!(page_host("  Dark_Reader!! 2 ").as_deref(), Some("dark-reader-2"));
        assert_eq!(page_host("***"), None);
    }

    #[test]
    fn the_zip_is_found_after_the_crx_header() {
        let mut crx3 = b"Cr24".to_vec();
        crx3.extend(3u32.to_le_bytes());
        crx3.extend(5u32.to_le_bytes());
        crx3.extend([0; 5]);
        crx3.extend(b"PK\x03\x04rest");
        assert_eq!(crx_zip_offset(&crx3), Some(17));

        let mut crx2 = b"Cr24".to_vec();
        crx2.extend(2u32.to_le_bytes());
        crx2.extend(2u32.to_le_bytes());
        crx2.extend(3u32.to_le_bytes());
        crx2.extend([0; 5]);
        crx2.extend(b"PK\x03\x04");
        assert_eq!(crx_zip_offset(&crx2), Some(21));

        assert_eq!(crx_zip_offset(b"PK\x03\x04zip"), Some(0));
        assert_eq!(crx_zip_offset(b"<html>not found"), None);
        assert_eq!(crx_zip_offset(b"Cr24"), None);
    }
}
