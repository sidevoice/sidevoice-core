//! A browser's focus: which conversation it is talking to, and switching it.
use serde_json::{json, Value};

use super::browsers::Target;
use super::error::RoomError;
use super::util::{id, valid_thread};
use super::{Inner, Room};

impl Room {
    pub fn select(&self, sid: &str, thread: &str) -> Result<Value, RoomError> {
        if !valid_thread(thread) {
            return Err(RoomError::new(400, "room.thread_invalid"));
        }
        let mut inner = self.inner.lock().expect("room lock");
        if !inner.browsers.contains(sid) {
            return Err(RoomError::new(409, "room.browser_absent"));
        }
        if !inner.conversations.ensure(thread) {
            return Err(RoomError::new(429, "room.input_backlog_full"));
        }
        // Selecting needs no active binding: the conversation may come back.
        let title = inner.titles.get(thread).map(str::to_owned);
        let Some(client) = inner.browsers.get_mut(sid) else {
            return Err(RoomError::new(409, "room.browser_absent"));
        };
        if client.is_on(thread) {
            return Ok(
                json!({"status":"already_active","binding":client.target.as_ref().map(|t|t.view(title.as_deref())),
                    "epoch":inner.conversations.epoch(thread)}),
            );
        }
        client.sent = 0;
        let target = Target {
            thread: thread.into(),
            binding_id: id(),
        };
        let view = target.view(title.as_deref());
        client.refocus(target);
        inner.withdraw(sid, "focus_changed", |_, _| true);
        inner.report_working(sid);
        inner.offer_note(sid);
        Ok(json!({"status":"activated","binding":view,"epoch":inner.conversations.epoch(thread)}))
    }
    /// Focus a call that just joined on the conversation its hello names, honoured only while
    /// that conversation is still in the room.
    pub fn restore_focus(&self, sid: &str, thread: &str) -> bool {
        if !valid_thread(thread) {
            return false;
        }
        let mut inner = self.inner.lock().expect("room lock");
        if inner.bindings.newest_active(thread).is_none() {
            return false;
        }
        let Some(browser) = inner.browsers.get_mut(sid) else {
            return false;
        };
        browser.target = Some(Target {
            thread: thread.into(),
            binding_id: id(),
        });
        inner.report_working(sid);
        inner.offer_note(sid);
        true
    }
    pub fn deselect(&self, sid: &str, bid: &str) -> Result<Value, RoomError> {
        let mut inner = self.inner.lock().expect("room lock");
        let Some(c) = inner.browsers.get_mut(sid) else {
            return Err(RoomError::new(409, "room.browser_absent"));
        };
        if c.target.as_ref().is_none_or(|t| t.binding_id != bid) {
            return Err(RoomError::new(409, "room.focus_changed"));
        }
        let target = Target::none();
        let view = target.view(None);
        c.refocus(target);
        inner.withdraw(sid, "focus_changed", |_, _| true);
        Ok(json!({"status":"activated","binding":view,"epoch":0}))
    }
}

impl Inner {
    /// A binding of `thread` is no longer live. If nobody is left to report the end of the work it said it was at, its calls
    /// are told now: an agent that leaves voice does so mid-turn, and a machine that drops says nothing.
    pub(super) fn binding_not_live(&mut self, thread: &str) {
        if self.bindings.end_unreachable_work(thread) {
            for (_, browser) in self.browsers.on_thread(thread) {
                browser.notify(
                    json!({"type":"voice-conversation","data":{"thread_id":thread,"working":false}}),
                );
            }
        }
    }
    /// A call landing on a conversation mid-turn is told what its harness last said; and that it does not work when nobody
    /// reaches it: the call may have left it at work, and was not on it when that ended.
    fn report_working(&self, sid: &str) {
        let Some(browser) = self.browsers.get(sid) else {
            return;
        };
        let Some(thread) = browser.bound_target().map(|target| target.thread.as_str()) else {
            return;
        };
        let working = if self.bindings.reachable(thread) {
            self.bindings.working(thread)
        } else {
            Some(false)
        };
        if let Some(working) = working {
            browser.notify(
                json!({"type":"voice-conversation","data":{"thread_id":thread,"working":working}}),
            );
        }
    }
}
