//! A note's Markdown as blocks, for writing it formatted in place: each
//! title, paragraph, item of a list, quote or piece of code is a block,
//! drawn as it reads and written as Markdown only while it is edited.

use std::ops::Range;

/// What a block is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `#` to `######`.
    Heading(u8),
    Paragraph,
    /// `- `, `* ` or `+ `.
    Bullet,
    /// `1. `, with its number.
    Numbered(u32),
    /// `- [ ] ` or `- [x] `, done or not.
    Task(bool),
    /// `> `.
    Quote,
    /// Between two lines of three backticks.
    Code,
    /// `---`.
    Rule,
}

impl Kind {
    pub fn is_item(self) -> bool {
        matches!(self, Kind::Bullet | Kind::Numbered(_) | Kind::Task(_))
    }
}

/// The marker a line of a list starts with, and the length of it.
fn item_marker(line: &str) -> Option<(Kind, usize)> {
    let trimmed = line.trim_start();
    let indent = line.len() - trimmed.len();
    if indent > 3 {
        return None;
    }
    for bullet in ["- ", "* ", "+ "] {
        if let Some(rest) = trimmed.strip_prefix(bullet) {
            for (box_, done) in [("[ ] ", false), ("[x] ", true), ("[X] ", true)] {
                if rest.starts_with(box_) {
                    return Some((Kind::Task(done), indent + bullet.len() + box_.len()));
                }
            }
            // An empty box at the end of the line is a task too.
            if matches!(rest, "[ ]" | "[x]" | "[X]") {
                return Some((Kind::Task(rest != "[ ]"), indent + bullet.len() + rest.len()));
            }
            return Some((Kind::Bullet, indent + bullet.len()));
        }
        if trimmed == bullet.trim_end() {
            return Some((Kind::Bullet, line.len()));
        }
    }
    let digits = trimmed.chars().take_while(char::is_ascii_digit).count();
    if (1..=9).contains(&digits) {
        let rest = &trimmed[digits..];
        if rest.starts_with(". ") || rest == "." {
            let number = trimmed[..digits].parse().unwrap_or(1);
            return Some((Kind::Numbered(number), (indent + digits + 2).min(line.len())));
        }
    }
    None
}

fn heading_level(line: &str) -> Option<u8> {
    let hashes = line.chars().take_while(|c| *c == '#').count();
    let rest = &line[hashes..];
    ((1..=6).contains(&hashes) && (rest.is_empty() || rest.starts_with(' '))).then_some(hashes as u8)
}

fn is_rule(line: &str) -> bool {
    let line = line.trim();
    line.len() >= 3 && ["-", "*", "_"].iter().any(|mark| line.chars().all(|c| c.to_string() == *mark))
}

fn is_fence(line: &str) -> bool {
    line.trim_start().starts_with("```")
}

/// What a block is, from its Markdown.
pub fn kind_of(block: &str) -> Kind {
    let first = block.lines().next().unwrap_or_default();
    if is_fence(first) {
        Kind::Code
    } else if let Some(level) = heading_level(first) {
        Kind::Heading(level)
    } else if is_rule(first) && block.lines().count() == 1 {
        Kind::Rule
    } else if let Some((kind, _)) = item_marker(first) {
        kind
    } else if first.trim_start().starts_with('>') {
        Kind::Quote
    } else {
        Kind::Paragraph
    }
}

/// The note's Markdown, in blocks.
pub fn split(text: &str) -> Vec<String> {
    let mut blocks: Vec<String> = Vec::new();
    let mut current: Vec<&str> = Vec::new();
    let mut current_kind: Option<Kind> = None;
    let mut in_code = false;
    let flush = |current: &mut Vec<&str>, kind: &mut Option<Kind>, blocks: &mut Vec<String>| {
        if !current.is_empty() {
            blocks.push(current.join("\n"));
            current.clear();
        }
        *kind = None;
    };
    for line in text.lines() {
        if in_code {
            current.push(line);
            if is_fence(line) {
                in_code = false;
                flush(&mut current, &mut current_kind, &mut blocks);
            }
            continue;
        }
        if line.trim().is_empty() {
            flush(&mut current, &mut current_kind, &mut blocks);
            continue;
        }
        if is_fence(line) {
            flush(&mut current, &mut current_kind, &mut blocks);
            current.push(line);
            current_kind = Some(Kind::Code);
            in_code = true;
            continue;
        }
        if heading_level(line).is_some() || is_rule(line) {
            flush(&mut current, &mut current_kind, &mut blocks);
            blocks.push(line.to_string());
            continue;
        }
        if let Some((kind, _)) = item_marker(line) {
            flush(&mut current, &mut current_kind, &mut blocks);
            current.push(line);
            current_kind = Some(kind);
            continue;
        }
        let quote = line.trim_start().starts_with('>');
        match current_kind {
            // The lines under an item, indented, are still the item.
            Some(kind) if kind.is_item() && line.starts_with("  ") => current.push(line),
            Some(Kind::Quote) if quote => current.push(line),
            Some(Kind::Paragraph) if !quote => current.push(line),
            _ => {
                flush(&mut current, &mut current_kind, &mut blocks);
                current.push(line);
                current_kind = Some(if quote { Kind::Quote } else { Kind::Paragraph });
            }
        }
    }
    if in_code {
        // A fence never closed: the rest is code.
        current_kind = Some(Kind::Code);
    }
    let _ = current_kind;
    if !current.is_empty() {
        blocks.push(current.join("\n"));
    }
    blocks
}

/// The blocks back to Markdown: items of a list one under the other, the
/// rest with an empty line between.
pub fn join(blocks: &[String]) -> String {
    let mut text = String::new();
    let mut previous: Option<Kind> = None;
    for block in blocks {
        let kind = kind_of(block);
        if let Some(previous) = previous {
            text.push_str(if previous.is_item() && kind.is_item() { "\n" } else { "\n\n" });
        }
        text.push_str(block);
        previous = Some(kind);
    }
    if !text.is_empty() {
        text.push('\n');
    }
    text
}

/// The words of a block without its marker: the title without `#`, the
/// item without `- [ ]`, the quote without `>`, the code without fences.
pub fn body(block: &str) -> String {
    let first = block.lines().next().unwrap_or_default();
    match kind_of(block) {
        Kind::Heading(level) => first[level as usize..].trim().to_string(),
        Kind::Bullet | Kind::Numbered(_) | Kind::Task(_) => {
            let (_, marker) = item_marker(first).unwrap_or((Kind::Bullet, 0));
            let mut lines = vec![first[marker.min(first.len())..].to_string()];
            lines.extend(block.lines().skip(1).map(|line| line.trim_start().to_string()));
            lines.join("\n")
        }
        Kind::Quote => block
            .lines()
            .map(|line| line.trim_start().trim_start_matches('>').trim_start())
            .collect::<Vec<_>>()
            .join("\n"),
        Kind::Code => {
            let lines: Vec<&str> = block.lines().collect();
            let end = if lines.len() > 1 && is_fence(lines[lines.len() - 1]) { lines.len() - 1 } else { lines.len() };
            lines[1.min(lines.len())..end].join("\n")
        }
        Kind::Rule => String::new(),
        Kind::Paragraph => block.to_string(),
    }
}

/// The language written after the opening fence, if any.
pub fn code_language(block: &str) -> Option<String> {
    let first = block.lines().next()?.trim_start();
    let language = first.strip_prefix("```")?.trim();
    (!language.is_empty()).then(|| language.to_string())
}

/// A task ticked or unticked.
pub fn toggle_task(block: &str) -> String {
    let Kind::Task(done) = kind_of(block) else { return block.to_string() };
    let (from, to) = if done { ("[x]", "[ ]") } else { ("[ ]", "[x]") };
    let mut lines = block.lines();
    let first = lines.next().unwrap_or_default();
    let first = if done && !first.contains("[x]") { first.replacen("[X]", to, 1) } else { first.replacen(from, to, 1) };
    std::iter::once(first).chain(lines.map(str::to_string)).collect::<Vec<_>>().join("\n")
}

/// What the next block starts with after Enter at the end of this one:
/// the same kind of item, the next number, an empty box. `None` for a
/// plain paragraph.
pub fn continuation(block: &str) -> Option<String> {
    let first = block.lines().next().unwrap_or_default();
    let indent: String = first.chars().take_while(|c| *c == ' ').collect();
    match kind_of(block) {
        Kind::Bullet => Some(format!("{indent}{} ", first.trim_start().chars().next().unwrap_or('-'))),
        Kind::Task(_) => Some(format!("{indent}- [ ] ")),
        Kind::Numbered(number) => Some(format!("{indent}{}. ", number + 1)),
        _ => None,
    }
}

/// Whether an item has nothing written after its marker: Enter on it
/// ends the list.
pub fn is_empty_item(block: &str) -> bool {
    kind_of(block).is_item() && body(block).trim().is_empty()
}

/// How a piece of text is drawn.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub range: Range<usize>,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub strike: bool,
    pub link: Option<String>,
}

/// The text of a line as it reads, and the pieces drawn differently:
/// `**bold**`, `*italic*`, `` `code` ``, `~~strike~~`, `[link](url)`.
pub fn inline(text: &str) -> (String, Vec<Span>) {
    let mut plain = String::new();
    let mut spans = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        // `code`
        if let Some(after) = rest.strip_prefix('`')
            && let Some(end) = after.find('`')
        {
            push_span(&mut plain, &mut spans, &after[..end], |span| span.code = true);
            rest = &after[end + 1..];
            continue;
        }
        // **bold**, ~~strike~~
        let mut matched = false;
        for (mark, set) in [("**", 0), ("__", 0), ("~~", 1)] {
            if let Some(after) = rest.strip_prefix(mark)
                && let Some(end) = after.find(mark)
                && end > 0
            {
                push_span(&mut plain, &mut spans, &after[..end], |span| {
                    if set == 0 { span.bold = true } else { span.strike = true }
                });
                rest = &after[end + mark.len()..];
                matched = true;
                break;
            }
        }
        if matched {
            continue;
        }
        // *italic*, _italic_ at the start of a word
        let at_word_start = plain.chars().last().is_none_or(|c| !c.is_alphanumeric());
        if at_word_start {
            for mark in ['*', '_'] {
                if let Some(after) = rest.strip_prefix(mark)
                    && !after.starts_with(' ')
                    && let Some(end) = after.find(mark)
                    && end > 0
                    && !after[..end].ends_with(' ')
                    && after[end + 1..].chars().next().is_none_or(|c| !c.is_alphanumeric())
                {
                    push_span(&mut plain, &mut spans, &after[..end], |span| span.italic = true);
                    rest = &after[end + 1..];
                    matched = true;
                    break;
                }
            }
        }
        if matched {
            continue;
        }
        // [words](address)
        if let Some(after) = rest.strip_prefix('[')
            && let Some(close) = after.find("](")
            && let Some(end) = after[close + 2..].find(')')
        {
            let url = after[close + 2..close + 2 + end].to_string();
            push_span(&mut plain, &mut spans, &after[..close], |span| span.link = Some(url));
            rest = &after[close + 2 + end + 1..];
            continue;
        }
        let next = rest.chars().next().map(char::len_utf8).unwrap_or(1);
        plain.push_str(&rest[..next]);
        rest = &rest[next..];
    }
    (plain, spans)
}

fn push_span(plain: &mut String, spans: &mut Vec<Span>, text: &str, style: impl FnOnce(&mut Span)) {
    let start = plain.len();
    plain.push_str(text);
    let mut span = Span { range: start..plain.len(), ..Default::default() };
    style(&mut span);
    spans.push(span);
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTE: &str = "# Terax v0.10.0\n\nShip tomorrow at 3 PM,\nafter the launch.\n\n## Before tagging\n- [x] Bump the version\n- [ ] Write the changelog\n\n```sh\ngit tag v0.10.0\n\ngit push\n```\n\n> a quote\n> on two lines\n\n1. one\n2. two\n   still two\n---\n";

    #[test]
    fn splits_into_blocks() {
        let blocks = split(NOTE);
        let kinds: Vec<Kind> = blocks.iter().map(|block| kind_of(block)).collect();
        assert_eq!(
            kinds,
            vec![
                Kind::Heading(1),
                Kind::Paragraph,
                Kind::Heading(2),
                Kind::Task(true),
                Kind::Task(false),
                Kind::Code,
                Kind::Quote,
                Kind::Numbered(1),
                Kind::Numbered(2),
                Kind::Rule,
            ]
        );
        assert_eq!(blocks[1], "Ship tomorrow at 3 PM,\nafter the launch.");
        assert_eq!(body(&blocks[5]), "git tag v0.10.0\n\ngit push");
        assert_eq!(code_language(&blocks[5]).as_deref(), Some("sh"));
        assert_eq!(body(&blocks[6]), "a quote\non two lines");
        assert_eq!(body(&blocks[8]), "two\nstill two");
        assert_eq!(body(&blocks[0]), "Terax v0.10.0");
    }

    #[test]
    fn joins_back_the_same() {
        let blocks = split(NOTE);
        assert_eq!(split(&join(&blocks)), blocks);
        assert_eq!(join(&["- a".into(), "- b".into(), "text".into()]), "- a\n- b\n\ntext\n");
    }

    #[test]
    fn ticks_and_continues_items() {
        assert_eq!(toggle_task("- [ ] write"), "- [x] write");
        assert_eq!(toggle_task("- [x] write"), "- [ ] write");
        assert_eq!(toggle_task("- [X] write"), "- [ ] write");
        assert_eq!(continuation("- [x] done").as_deref(), Some("- [ ] "));
        assert_eq!(continuation("* item").as_deref(), Some("* "));
        assert_eq!(continuation("3. three").as_deref(), Some("4. "));
        assert_eq!(continuation("text"), None);
        assert!(is_empty_item("- [ ] "));
        assert!(is_empty_item("- "));
        assert!(!is_empty_item("- a"));
        assert_eq!(kind_of("#"), Kind::Heading(1));
        assert_eq!(kind_of("#hashtag"), Kind::Paragraph);
    }

    #[test]
    fn reads_inline_marks() {
        let (plain, spans) = inline("a **bold** and *it* with `code`, ~~no~~ [Sail](https://sail.app) snake_case_word");
        assert_eq!(plain, "a bold and it with code, no Sail snake_case_word");
        assert!(spans[0].bold && &plain[spans[0].range.clone()] == "bold");
        assert!(spans[1].italic && &plain[spans[1].range.clone()] == "it");
        assert!(spans[2].code && &plain[spans[2].range.clone()] == "code");
        assert!(spans[3].strike);
        assert_eq!(spans[4].link.as_deref(), Some("https://sail.app"));
        assert_eq!(spans.len(), 5);
        assert_eq!(inline("2 * 3 * 4").0, "2 * 3 * 4");
        assert_eq!(inline("perché è così").0, "perché è così");
    }
}
