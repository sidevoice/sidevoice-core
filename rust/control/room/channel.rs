//! Closing a conversation's channel from the room: its binding ends, its unsent input is
//! withdrawn and every call focused on it is moved off it.
use std::collections::HashSet;

use serde_json::{json, Value};

use super::browsers::Target;
use super::error::RoomError;
use super::peers::ConnectorPeer;
use super::util::valid_thread;
use super::{Inner, Room};

impl Room {
    pub fn close_channel(
        &self,
        thread: &str,
    ) -> Result<(Value, Vec<(ConnectorPeer, Value)>), RoomError> {
        if !valid_thread(thread) {
            return Err(RoomError::new(400, "room.thread_invalid"));
        }
        let mut guard = self.inner.lock().expect("room lock");
        self.close_locked(&mut guard, thread)
    }

    /// One device stops showing `thread`. The room closes the conversation, through the normal close, once no device
    /// seen in the last 30 days still shows it; until then it stays open for the others.
    pub fn remove_for_device(
        &self,
        thread: &str,
        device: &str,
        recent: &HashSet<String>,
    ) -> Result<(Value, Vec<(ConnectorPeer, Value)>), RoomError> {
        if !valid_thread(thread) {
            return Err(RoomError::new(400, "room.thread_invalid"));
        }
        let mut guard = self.inner.lock().expect("room lock");
        let inner = &mut *guard;
        inner.shown.hide(thread, device, recent);
        if inner.shown.any_showing(thread, recent) {
            return match self.save(inner) {
                Ok(()) => Ok((json!({"status":"removed","closed":false}), Vec::new())),
                Err(_) => Err(RoomError::new(500, "room.state_save_failed")),
            };
        }
        let (mut result, notify) = self.close_locked(inner, thread)?;
        result["closed"] = json!(true);
        Ok((result, notify))
    }

    /// Closes, through the normal close, every conversation that no device that counts shows any more: the last
    /// viewer aged out or was unpaired, with no removal to say so. Run at startup and on a timer.
    pub fn expire_departed(&self, recent: &HashSet<String>) -> Vec<(ConnectorPeer, Value)> {
        let mut guard = self.inner.lock().expect("room lock");
        let inner = &mut *guard;
        let mut notify = Vec::new();
        for thread in inner.shown.departed(recent) {
            // One that cannot be saved is tried again at the next run.
            if let Ok((_, peers)) = self.close_locked(inner, &thread) {
                notify.extend(peers);
            }
        }
        notify
    }

    fn close_locked(
        &self,
        inner: &mut Inner,
        thread: &str,
    ) -> Result<(Value, Vec<(ConnectorPeer, Value)>), RoomError> {
        let bindings: Vec<_> = inner
            .bindings
            .active()
            .filter(|b| b.thread == thread)
            .map(|b| (b.id.clone(), b.connector.clone()))
            .collect();
        // A person's remembered card can be closed while its machine has no loaded binding after a restart.
        // Persist that intent before acknowledging the close; old binding replay must not undo it.
        let record = inner.shown.forget(thread);
        // The conversation's title goes with it. A conversation the agent already left is closed as far as
        // `closed_threads` goes, but its title is still written: that write is what forgets it.
        let title = inner.titles.forget(thread);
        let newly_closed = inner.closed_threads.insert(thread.to_owned());
        if (newly_closed || title.is_some()) && self.save(inner).is_err() {
            if newly_closed {
                inner.closed_threads.remove(thread);
            }
            // Not closed: the conversation must stay findable by the next sweep.
            if let Some(record) = record {
                inner.shown.put(thread, record);
            }
            inner.titles.put(thread, title);
            return Err(RoomError::new(500, "room.state_save_failed"));
        }
        let notify = bindings
            .iter()
            .filter_map(|(bid, cid)| {
                inner.peers.get(cid).cloned().map(|peer| {
                    (
                        peer,
                        json!({"binding_id":bid,"thread":thread,"reason":"closed_from_room"}),
                    )
                })
            })
            .collect();
        for (bid, _) in &bindings {
            if let Some(b) = inner.bindings.get_mut(bid) {
                b.end();
            }
            inner.inflight.finish(bid);
        }
        inner.binding_not_live(thread);
        inner.journal.close_receipts(thread);
        for input in inner.journal.cancel_unsent(thread, "channel_closed") {
            inner.browsers.input_receipt(&input, "not_sent");
            inner.salvage_input_notice(&input.id);
        }
        let _ = inner.persist_pending();
        for sid in inner.browsers.ids_on_thread(thread) {
            if let Some(browser) = inner.browsers.get_mut(&sid) {
                browser.refocus(Target::none());
            }
            inner.withdraw(&sid, "focus_changed", |_, _| true);
        }
        let binding_id = bindings.first().map(|(bid, _)| bid.clone());
        Ok((json!({"status":"closed","binding_id":binding_id}), notify))
    }
}
