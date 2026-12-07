//! The title of each conversation: one field, owned by the room and kept across restarts. The agent names a
//! conversation when it first registers and a person can rename it from any app; both write this one field. A
//! registration only names a conversation that has no name yet, so a reconnect never undoes a rename, and the
//! last explicit rename wins.
use std::collections::hash_map::Entry;
use std::collections::HashMap;

use serde_json::{json, Value};

use super::util::{default_title, valid_thread};

/// The most characters a title has: a card has little room for more.
pub(super) const MAX_CHARS: usize = 80;

/// A title as it is stored: whitespace collapsed and trimmed, 1 to [`MAX_CHARS`] characters, no control
/// characters. `None` for anything else.
pub(super) fn clean(raw: &str) -> Option<String> {
    let title = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let fits = !title.is_empty() && title.chars().count() <= MAX_CHARS;
    (fits && !title.chars().any(char::is_control)).then_some(title)
}

/// The title a registration declares, as it would be stored, or none. A long one is clipped, not refused: a
/// registration has no one to tell.
pub(super) fn declared(data: &Value) -> Option<String> {
    let raw: String = data
        .get("title")?
        .as_str()?
        .chars()
        .take(MAX_CHARS)
        .collect();
    clean(&raw)
}

#[derive(Default)]
pub(super) struct Titles {
    by_thread: HashMap<String, String>,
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
        Self { by_thread }
    }
    pub(super) fn state(&self) -> Value {
        json!(self.by_thread)
    }
    pub(super) fn get(&self, thread: &str) -> Option<&str> {
        self.by_thread.get(thread).map(String::as_str)
    }
    /// What a person is shown for `thread`: its title, else the default for their language.
    pub(super) fn name_of(&self, thread: &str, language: &str) -> String {
        self.get(thread)
            .map_or_else(|| default_title(thread, language), str::to_owned)
    }
    /// Names `thread` if it has no name yet, and says whether it did; a name it has is kept.
    pub(super) fn seed(&mut self, thread: &str, title: String) -> bool {
        match self.by_thread.entry(thread.to_owned()) {
            Entry::Vacant(slot) => {
                slot.insert(title);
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
