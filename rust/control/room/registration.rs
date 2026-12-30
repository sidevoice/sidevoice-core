//! Registration: a connector binding one of its agent threads to the room, and ending it.
use serde_json::{json, Value};
use tracing::{field, info, info_span, warn};

use super::declaration::Declaration;
use super::error::RoomError;
use super::titles;
use super::util::{field as text, id, valid_thread};
use super::Room;
use crate::log_safe::ClientId;

impl Room {
    pub fn binding_views(&self) -> Value {
        let inner = self.inner.lock().expect("room lock");
        json!(inner
            .bindings
            .active()
            .map(|binding| binding.view(inner.titles.get(&binding.thread)))
            .collect::<Vec<_>>())
    }
    /// A connector binds one of its agent threads to the room. The event is written after the room lock is released.
    pub fn register(&self, cid: &str, data: &Value) -> Result<Value, RoomError> {
        let span = info_span!(
            "binding",
            connector = %ClientId(cid),
            harness = %ClientId(text(data, "harness")),
            binding = field::Empty
        );
        let _in_span = span.enter();
        let result = self.register_locked(cid, data);
        match &result {
            Ok(answer) => {
                span.record(
                    "binding",
                    field::display(ClientId(answer["binding_id"].as_str().unwrap_or_default())),
                );
                info!("binding registered; the agent can now be heard through voice");
            }
            Err(error) => warn!(
                error.type = error.code(),
                "a binding was refused, so the agent stays out of voice"
            ),
        }
        result
    }
    fn register_locked(&self, cid: &str, data: &Value) -> Result<Value, RoomError> {
        let thread = text(data, "thread");
        if !valid_thread(thread) {
            return Err(RoomError::new(400, "room.thread_invalid"));
        }
        let mut inner = self.inner.lock().expect("room lock");
        if !inner.peers.contains(cid) {
            return Err(RoomError::new(409, "room.connector_disconnected"));
        }
        if !inner.conversations.ensure(thread) {
            return Err(RoomError::new(429, "room.input_backlog_full"));
        }
        let requested = text(data, "binding_id");
        if let Some(existing) = inner
            .bindings
            .get(requested)
            .filter(|_| !requested.is_empty())
        {
            if existing.connector != cid {
                return Err(RoomError::new(409, "room.binding_foreign"));
            }
            if existing.thread != thread {
                return Err(RoomError::new(409, "room.binding_thread_mismatch"));
            }
        }
        if !requested.is_empty() && inner.closed_threads.contains(thread) {
            return Err(RoomError::new(409, "room.binding_closed"));
        }
        if requested.is_empty() {
            // The agent connects voice anew: the conversation is back for every device that had removed it. It is
            // written before the reconnect is acknowledged; a write that fails is an error and stays dirty.
            inner.shown.restore(thread);
            if inner.shown.dirty() && self.save(&inner).is_err() {
                return Err(RoomError::new(500, "room.state_save_failed"));
            }
        }
        if requested.is_empty() && inner.closed_threads.remove(thread) && self.save(&inner).is_err()
        {
            inner.closed_threads.insert(thread.to_owned());
            return Err(RoomError::new(500, "room.state_save_failed"));
        }
        let bid = match inner.bindings.get(requested) {
            Some(existing) if existing.connector != cid => {
                return Err(RoomError::new(409, "room.binding_foreign"));
            }
            Some(_) if !requested.is_empty() => requested.to_owned(),
            _ => inner
                .bindings
                .newest_active_of(cid, thread)
                .map_or_else(id, |b| b.id.clone()),
        };
        let binding = inner.bindings.get_or_create(&bid, cid, thread);
        binding.renew(Declaration::parse(data));
        let actual_thread = binding.thread.clone();
        // The title it declares names the conversation only if it has no name yet: a reconnect never undoes a
        // rename. It is tidied once, here, with the harness and model the binding now has. A write that fails is
        // not the connector's to hear about: the title stays dirty and the next save, or the next device asking
        // for the participants, writes it.
        let model = binding
            .engine
            .as_ref()
            .and_then(|engine| engine["model"].as_str())
            .unwrap_or_default();
        if let Some(title) = titles::declared(data, &binding.harness, model) {
            if inner.titles.seed(&actual_thread, title) {
                let _ = self.save(&inner);
            }
        }
        Ok(
            json!({"client_ref": data.get("client_ref"), "binding_id": bid, "thread": actual_thread,
                "epoch":inner.conversations.epoch(&actual_thread),
                "initial_reply_context":{"session_id":format!("binding:{bid}"),"revision":0,
                    "epoch":inner.conversations.epoch(&actual_thread),"thread_id":actual_thread}}),
        )
    }
    pub fn unregister(&self, cid: &str, bid: &str) {
        let _ = self.unregister_with_thread(cid, bid, "", false);
    }
    /// `leave` names a deliberate agent-side exit. A reset or lost transport may unregister a binding without
    /// retiring the conversation; an offline leave can name its thread after Core has restarted.
    pub fn unregister_with_thread(
        &self,
        cid: &str,
        bid: &str,
        declared_thread: &str,
        leave: bool,
    ) -> Result<(), RoomError> {
        let span = info_span!("binding", connector = %ClientId(cid), binding = %ClientId(bid));
        let _in_span = span.enter();
        let result = self.unregister_locked(cid, bid, declared_thread, leave);
        match &result {
            Ok(()) => info!(
                result = if leave { "left" } else { "closed" },
                "binding closed; the agent is out of voice until it registers again"
            ),
            Err(error) => warn!(
                error.type = error.code(),
                "closing a binding was refused, so it stays as it was"
            ),
        }
        result
    }
    fn unregister_locked(
        &self,
        cid: &str,
        bid: &str,
        declared_thread: &str,
        leave: bool,
    ) -> Result<(), RoomError> {
        let mut inner = self.inner.lock().expect("room lock");
        let binding = inner.bindings.get(bid);
        if binding.is_some_and(|binding| binding.connector != cid) {
            return Err(RoomError::new(409, "room.binding_foreign"));
        }
        let owned = binding.is_some();
        let thread = binding
            .map(|binding| binding.thread.clone())
            .or_else(|| valid_thread(declared_thread).then(|| declared_thread.to_owned()));
        if leave && thread.is_none() {
            return Err(RoomError::new(400, "room.thread_invalid"));
        }
        let mut save_failed = false;
        if leave {
            if let Some(thread) = thread.as_deref() {
                let other = inner
                    .bindings
                    .active()
                    .any(|b| b.thread == thread && (!owned || b.id != bid));
                if !other && inner.closed_threads.insert(thread.to_owned()) {
                    // This is a one-way connector notification. Keep the room closed in memory even if its
                    // private write fails; the Connector's durable leave is replayed on its next Core link.
                    save_failed = self.save(&inner).is_err();
                }
            }
        }
        if let Some(binding) = inner.bindings.get_mut(bid).filter(|b| b.connector == cid) {
            binding.end();
            let thread = binding.thread.clone();
            inner.binding_not_live(&thread);
        }
        if save_failed {
            Err(RoomError::new(500, "room.state_save_failed"))
        } else {
            Ok(())
        }
    }
}
