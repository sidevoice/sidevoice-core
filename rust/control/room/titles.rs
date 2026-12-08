//! The title of each conversation: one field, owned by the room and kept across restarts. The agent names a
//! conversation when it first registers and a person can rename it from any app; both write this one field. A
//! registration only names a conversation that has no name yet, so a reconnect never undoes a rename, and the
//! last explicit rename wins.
use std::cell::Cell;
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};

use serde_json::{json, Value};
use unicode_normalization::char::is_combining_mark;

use super::util::{default_title, valid_thread};

/// The most characters a title has: a card has little room for more.
pub(super) const MAX_CHARS: usize = 80;

const ZWNJ: char = '\u{200C}';
const ZWJ: char = '\u{200D}';

/// Characters that draw nothing, or reorder or carry text nobody sees: the soft hyphen, the Hangul fillers (conjoining
/// and compatibility; syllables written in full never contain them), the Mongolian vowel separator, zero-width space,
/// the bidirectional embeddings and overrides, word joiner and the invisible operators after it, the isolates and
/// deprecated format controls, the byte order mark, the interlinear annotation marks and the tag block (which can
/// hide text from the person and show it to the agent). Refused like a control character. The joiners (ZWJ and ZWNJ,
/// which Persian, Indic scripts and emoji sequences need), the directional marks and the variation selectors stay
/// allowed.
fn hidden(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{115F}'
            | '\u{1160}'
            | '\u{180E}'
            | '\u{200B}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{206F}'
            | '\u{3164}'
            | '\u{FEFF}'
            | '\u{FFA0}'
            | '\u{FFF9}'..='\u{FFFB}'
            | '\u{E0000}'..='\u{E007F}'
    )
}

/// Whitespace runs become one space and the ends are trimmed.
fn collapse(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A title as it is stored: whitespace collapsed and trimmed, 1 to [`MAX_CHARS`] characters, no control or hidden
/// format characters, and something that is not only a joiner. `None` for anything else.
pub(super) fn clean(raw: &str) -> Option<String> {
    let title = collapse(raw);
    let fits = !title.is_empty() && title.chars().count() <= MAX_CHARS;
    let plain = !title.chars().any(|c| c.is_control() || hidden(c));
    let visible = title.chars().any(|c| c != ZWNJ && c != ZWJ);
    (fits && plain && visible).then_some(title)
}

/// Whether `c` belongs to the character before it: a combining mark, a joiner or an emoji skin tone.
fn continues(c: char) -> bool {
    is_combining_mark(c) || matches!(c, ZWNJ | ZWJ | '\u{1F3FB}'..='\u{1F3FF}')
}

/// At most [`MAX_CHARS`] characters of `title`, cut where no combining sequence is split: the last character kept is
/// whole, with its marks, and does not wait for a character that follows a joiner.
fn clip(title: &str) -> String {
    let chars: Vec<char> = title.chars().collect();
    if chars.len() <= MAX_CHARS {
        return title.to_owned();
    }
    let mut end = MAX_CHARS;
    while end > 0 && (continues(chars[end]) || chars[end - 1] == ZWJ) {
        end -= 1;
    }
    chars[..end]
        .iter()
        .collect::<String>()
        .trim_end()
        .to_owned()
}

/// The title a registration declares, as it would be stored, or none: tidied like an agent's title (`display`),
/// clipped to [`MAX_CHARS`] and refused if it has a control or hidden format character. A long one is clipped, not
/// refused: a registration has no one to tell. `harness` and `model` are the ones the registration names.
pub(super) fn declared(data: &Value, harness: &str, model: &str) -> Option<String> {
    let line = collapse(data.get("title")?.as_str()?);
    clean(&clip(&display(&line, harness, model)))
}

const FAMILIES: [(&str, &[&str]); 3] = [
    ("claude", &["claude", "claude code"]),
    ("codex", &["codex", "codex cli", "openai codex"]),
    ("cursor", &["cursor", "cursor agent"]),
];

/// An agent's title as people should see it, the cleanup the web page used to do on every title: on one line,
/// without the quotes it may come wrapped in, and without a part that only names what the conversation's own marks
/// say already: its harness (its icon) and its model (the stage's badge). `line` has its whitespace collapsed.
/// Applied once, to the title an agent declares; never to one a person typed.
fn display(line: &str, harness: &str, model: &str) -> String {
    let text = unquoted(line).trim();
    let harness = harness.to_lowercase();
    let mut named: HashSet<String> = FAMILIES
        .iter()
        .find(|(family, _)| harness.starts_with(family))
        .into_iter()
        .flat_map(|(_, names)| names.iter().map(|name| (*name).to_owned()))
        .collect();
    named.extend(
        [harness, model.to_lowercase()]
            .into_iter()
            .filter(|name| !name.is_empty()),
    );
    if named.is_empty() {
        return text.to_owned();
    }
    // A part in brackets, or one between separators (": ", " — ", " – ", " - ", " | ", " · "), that names the
    // harness or the model.
    let unbracketed = without_named_brackets(text, &named);
    let parts = split_parts(&unbracketed);
    let mut kept = String::new();
    let mut first = true;
    for (index, part) in parts.iter().enumerate().step_by(2) {
        if !named.contains(&part.trim().to_lowercase()) {
            if !first {
                kept.push_str(&parts[index - 1]);
            }
            kept.push_str(part);
            first = false;
        }
    }
    match kept.trim() {
        "" => text.to_owned(),
        kept => kept.to_owned(),
    }
}

/// `line` without one pair of quotes that wrap it whole, with none inside.
fn unquoted(line: &str) -> &str {
    const OPENING: &str = "\"'`\u{201C}\u{2018}\u{00AB}";
    const CLOSING: &str = "\"'`\u{201D}\u{2019}\u{00BB}";
    const INSIDE: &str = "\"'`\u{201C}\u{201D}\u{2018}\u{2019}\u{00AB}\u{00BB}";
    let mut chars = line.chars();
    let (Some(first), Some(last)) = (chars.next(), chars.next_back()) else {
        return line;
    };
    let inner = &line[first.len_utf8()..line.len() - last.len_utf8()];
    if OPENING.contains(first)
        && CLOSING.contains(last)
        && !inner.contains(|c: char| INSIDE.contains(c))
    {
        inner
    } else {
        line
    }
}

/// `text` without the bracketed groups, `(…)` or `[…]` with no bracket inside, that say a name in `named`, and the
/// whitespace before each.
fn without_named_brackets(text: &str, named: &HashSet<String>) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut at = 0;
    while at < chars.len() {
        let opening = at + chars[at..].iter().take_while(|c| c.is_whitespace()).count();
        let group = matches!(chars.get(opening), Some('(' | '['))
            .then(|| {
                let inner = &chars[opening + 1..];
                let length = inner
                    .iter()
                    .take_while(|c| !matches!(c, '(' | ')' | '[' | ']'))
                    .count();
                matches!(inner.get(length), Some(')' | ']')).then_some((length, opening + 1))
            })
            .flatten();
        match group {
            Some((length, from)) => {
                let inside: String = chars[from..from + length].iter().collect();
                if !named.contains(&inside.trim().to_lowercase()) {
                    out.extend(&chars[at..from + length + 1]);
                }
                at = from + length + 1;
            }
            None => {
                out.push(chars[at]);
                at += 1;
            }
        }
    }
    out
}

/// `text` cut at its separators, which are kept: part, separator, part, ... A separator is a colon with whitespace
/// after it, or a dash, bar or middle dot with whitespace on both sides.
fn split_parts(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let spaces = |from: usize| {
        chars[from..]
            .iter()
            .take_while(|c| c.is_whitespace())
            .count()
    };
    let separator = |at: usize| -> Option<usize> {
        let before = spaces(at);
        if chars.get(at + before) == Some(&':') {
            let after = spaces(at + before + 1);
            return (after > 0).then_some(before + 1 + after);
        }
        let sign = matches!(
            chars.get(at + before),
            Some('\u{2014}' | '\u{2013}' | '|' | '\u{00B7}' | '-')
        );
        let after = if sign { spaces(at + before + 1) } else { 0 };
        (before > 0 && after > 0).then_some(before + 1 + after)
    };
    let mut parts = vec![String::new()];
    let mut at = 0;
    while at < chars.len() {
        match separator(at) {
            Some(length) => {
                parts.push(chars[at..at + length].iter().collect());
                parts.push(String::new());
                at += length;
            }
            None => {
                parts.last_mut().expect("a part").push(chars[at]);
                at += 1;
            }
        }
    }
    parts
}

#[derive(Default)]
pub(super) struct Titles {
    by_thread: HashMap<String, String>,
    /// A seeded title not yet written; every later save writes it, and a device's poll asks for one.
    dirty: Cell<bool>,
}

impl Titles {
    pub(super) fn from_state(state: &Value) -> Self {
        let by_thread = state
            .get("conversation_titles")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .filter(|(thread, _)| valid_thread(thread))
            .filter_map(|(thread, title)| Some((thread.clone(), clean(title.as_str()?)?)))
            .collect();
        Self {
            by_thread,
            dirty: Cell::new(false),
        }
    }
    pub(super) fn state(&self) -> Value {
        json!(self.by_thread)
    }
    pub(super) fn dirty(&self) -> bool {
        self.dirty.get()
    }
    pub(super) fn saved(&self) {
        self.dirty.set(false);
    }
    pub(super) fn get(&self, thread: &str) -> Option<&str> {
        self.by_thread.get(thread).map(String::as_str)
    }
    /// What a person is shown for `thread`: its title, else the default for their language.
    pub(super) fn name_of(&self, thread: &str, language: &str) -> String {
        self.get(thread)
            .map_or_else(|| default_title(thread, language), str::to_owned)
    }
    /// Names `thread` if it has no name yet, and says whether it did; a name it has is kept. Nobody was told the new
    /// name, so a write that fails leaves it dirty for the next save.
    pub(super) fn seed(&mut self, thread: &str, title: String) -> bool {
        match self.by_thread.entry(thread.to_owned()) {
            Entry::Vacant(slot) => {
                slot.insert(title);
                self.dirty.set(true);
                true
            }
            Entry::Occupied(_) => false,
        }
    }
    /// Renames `thread`; the name it had is handed back so a rename that fails to be written can put it back
    /// (`put`).
    pub(super) fn set(&mut self, thread: &str, title: String) -> Option<String> {
        self.by_thread.insert(thread.to_owned(), title)
    }
    /// The conversation closed: its title goes with it, handed back as in `set`.
    pub(super) fn forget(&mut self, thread: &str) -> Option<String> {
        self.by_thread.remove(thread)
    }
    pub(super) fn put(&mut self, thread: &str, title: Option<String>) {
        match title {
            Some(title) => self.by_thread.insert(thread.to_owned(), title),
            None => self.by_thread.remove(thread),
        };
    }
}
