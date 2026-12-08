//! Renaming a conversation: a person changes the title every device shows for it.
use serde_json::{json, Value};

use super::error::RoomError;
use super::titles;
use super::util::valid_thread;
use super::{Inner, Room};

impl Room {
    /// Gives `thread` the title `title` (trimmed, its whitespace collapsed), for every device. A title that is empty,
    /// has more than 80 characters or has a control character is refused, and so is a conversation the room does
    /// not know. The new title is written before it is acknowledged; the last rename wins.
    pub fn rename(&self, thread: &str, title: &str) -> Result<Value, RoomError> {
        if !valid_thread(thread) {
            return Err(RoomError::new(400, "room.thread_invalid"));
        }
        let Some(title) = titles::clean(title) else {
            return Err(RoomError::new(400, "room.title_invalid"));
        };
        let mut guard = self.inner.lock().expect("room lock");
        let inner = &mut *guard;
        if !inner.knows(thread) {
            return Err(RoomError::new(404, "room.thread_unknown"));
        }
        let previous = inner.titles.set(thread, title.clone());
        if self.save(inner).is_err() {
            // Not renamed: no later save may write a name the person was told did not take.
            inner.titles.put(thread, previous);
            return Err(RoomError::new(500, "room.state_save_failed"));
        }
        Ok(json!({"status":"renamed","title":title}))
    }
}

impl Inner {
    /// Whether the room knows `thread`: an agent is bound to it, or a device was shown it, and it was not closed.
    fn knows(&self, thread: &str) -> bool {
        !self.closed_threads.contains(thread)
            && (self.bindings.active().any(|b| b.thread == thread) || self.shown.knows(thread))
    }
}
