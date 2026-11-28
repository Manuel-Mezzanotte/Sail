//! The keys as Windows writes them. Sail's labels are written the Mac's way
//! («⇧⌘K», «⌘T»); on Windows the same keys read «Ctrl+Maiusc+K», «Ctrl+T»,
//! with the modifiers in Windows' order: Ctrl, Alt, Maiusc.

/// `text` with every Mac shortcut in it written the Windows way; the rest
/// of the text stays as it is.
pub fn on_windows(text: &str) -> String {
    let characters: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len() + 8);
    let mut index = 0;
    while index < characters.len() {
        if !is_modifier(characters[index]) {
            out.push(characters[index]);
            index += 1;
            continue;
        }
        let (mut control, mut alt, mut shift) = (false, false, false);
        while index < characters.len() && is_modifier(characters[index]) {
            match characters[index] {
                '⌘' | '⌃' => control = true,
                '⌥' => alt = true,
                _ => shift = true,
            }
            index += 1;
        }
        let key = key_at(&characters, &mut index);
        let mut parts: Vec<&str> = Vec::new();
        if control {
            parts.push("Ctrl");
        }
        if alt {
            parts.push("Alt");
        }
        if shift {
            parts.push("Maiusc");
        }
        out.push_str(&parts.join("+"));
        if !key.is_empty() {
            out.push('+');
            out.push_str(&key);
        }
    }
    out
}

fn is_modifier(character: char) -> bool {
    matches!(character, '⌘' | '⌃' | '⌥' | '⇧')
}

/// The key after the modifiers: a word that starts with a capital
/// («Spazio», «Invio»), or one character, with the Mac's symbols for keys
/// named.
fn key_at(characters: &[char], index: &mut usize) -> String {
    let Some(&first) = characters.get(*index) else { return String::new() };
    *index += 1;
    if first.is_uppercase() && characters.get(*index).is_some_and(|next| next.is_lowercase()) {
        let mut word = first.to_string();
        while let Some(&next) = characters.get(*index).filter(|next| next.is_alphabetic()) {
            word.push(next);
            *index += 1;
        }
        return word;
    }
    match first {
        '⇥' => "Tab".into(),
        '⌫' => "Backspace".into(),
        '↩' | '⏎' => "Invio".into(),
        '⎋' => "Esc".into(),
        ' ' => {
            *index -= 1;
            String::new()
        }
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_read_the_windows_way() {
        assert_eq!(on_windows("⌘T"), "Ctrl+T");
        assert_eq!(on_windows("⇧⌘K"), "Ctrl+Maiusc+K");
        assert_eq!(on_windows("⌥⌘N"), "Ctrl+Alt+N");
        assert_eq!(on_windows("⌘⇧Spazio"), "Ctrl+Maiusc+Spazio");
        assert_eq!(on_windows("⌃⇧⇥"), "Ctrl+Maiusc+Tab");
        assert_eq!(on_windows("⌘,"), "Ctrl+,");
        assert_eq!(on_windows("Nuova scheda   ⌘T"), "Nuova scheda   Ctrl+T");
        assert_eq!(on_windows("Ricarica la pagina (⌘R) per vederle"), "Ricarica la pagina (Ctrl+R) per vederle");
        assert_eq!(on_windows("ritrovare con ⌘Y o scrivendo"), "ritrovare con Ctrl+Y o scrivendo");
        assert_eq!(on_windows("Indietro   ⌘["), "Indietro   Ctrl+[");
        assert_eq!(on_windows("niente tasti"), "niente tasti");
    }
}
