//! Browser sessions: joining and leaving the room, admission, parking and the call's language.
use serde_json::{json, Value};
use tokio::sync::mpsc;

use super::browsers::Browser;
use super::error::RoomError;
use super::turn_flow::Closed;
use super::util::id;
use super::Room;

const MAX_BROWSERS: usize = 8;

/// How many calls the room admits at once.
fn max_browsers() -> usize {
    std::env::var("VOICE_MAX_BROWSERS")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(MAX_BROWSERS)
        .max(1)
}

impl Room {
    /// Device output eligibility. Microphone mute is independent of this state.
    pub fn set_speech(
        &self,
        sid: &str,
        on: bool,
        reason: Option<&str>,
    ) -> Result<Value, RoomError> {
        if !on && !matches!(reason, Some("voice_off" | "agents_muted")) {
            return Err(RoomError::new(400, "room.speech_eligibility_invalid"));
        }
        let mut inner = self.inner.lock().expect("room lock");
        let Some(browser) = inner.browsers.get_mut(sid) else {
            return Err(RoomError::new(409, "room.browser_absent"));
        };
        let changed = browser.speech_on != on;
        browser.speech_on = on;
        browser.speech_reason = if on { None } else { reason.map(str::to_owned) };
        if changed && !on {
            inner.withdraw(sid, reason.unwrap_or("voice_off"), |_, _| true);
        } else if changed && on {
            inner.offer_note(sid);
        }
        Ok(json!({"on":on,"reason":if on {None} else {reason}}))
    }
    pub fn join(
        &self,
        device: String,
        language: String,
        sender: mpsc::Sender<Value>,
    ) -> Result<String, RoomError> {
        let mut inner = self.inner.lock().expect("room lock");
        if inner.browsers.len() >= max_browsers() {
            return Err(RoomError::new(429, "room.full"));
        }
        let sid = id();
        inner
            .browsers
            .join(&sid, Browser::new(device, language, sender));
        inner.latency.open(&sid);
        Ok(sid)
    }
    pub fn leave(&self, sid: &str) {
        let mut inner = self.inner.lock().expect("room lock");
        let turns: Vec<_> = inner
            .browsers
            .get(sid)
            .map(|browser| browser.turns.iter().cloned().collect())
            .unwrap_or_default();
        let mut owed: Vec<String> = Vec::new();
        for turn in &turns {
            if let Some(thread) = turn.thread_id.as_deref() {
                inner
                    .conversations
                    .finish(thread, sid, &turn.turn_id, turn.epoch);
                // The call ended mid-turn: "said nothing" would be false, the words may still arrive late. A reply
                // withdrawn meanwhile is still owed: another call on the conversation plays a resend, or else the
                // call_ended note tells the agent.
                let still_open: Vec<u64> = inner
                    .browsers
                    .iter()
                    .filter(|(other, _)| other.as_str() != sid)
                    .flat_map(|(_, browser)| browser.turns.iter())
                    .filter(|other| other.thread_id.as_deref() == Some(thread))
                    .map(|other| other.epoch)
                    .collect();
                if inner.unheard.finish_empty(thread, turn.epoch, &still_open) {
                    // Only a call that can hear it now plays the resend: a parked one cannot.
                    if inner.browsers.listener_on_besides(thread, sid).is_some() {
                        inner.queue_unheard_note(thread, sid, "turn_empty", None, None, false);
                    } else {
                        owed.push(thread.to_owned());
                    }
                }
            }
        }
        inner.note_call_ended(sid, &owed);
        inner.browsers.leave(sid);
        inner.interrupt_client(sid, "call_ended");
        if let Some(telemetry) = super::telemetry::shared() {
            telemetry.call_ended(sid, "disconnected");
        }
        inner.utterances.forget_replays_of(sid);
        inner.latency.close(sid);
        drop(inner);
        for turn in &turns {
            super::turns::log_closed(&turn.turn_id, Closed::of(turn, "call_ended"));
        }
    }
    /// A call whose socket went keeps its seat, and nothing new is sent to it until its page is back.
    pub fn park(&self, sid: &str, parked: bool) {
        let mut inner = self.inner.lock().expect("room lock");
        let Some(browser) = inner.browsers.get_mut(sid) else {
            return;
        };
        match (browser.parked, parked) {
            (None, true) => browser.parked = Some(std::time::Instant::now()),
            (Some(_), false) => browser.parked = None,
            _ => {}
        }
        if parked {
            inner.drop_unheard(sid, &[]);
        }
    }
    /// The page is back. Suppress old audio under one lock with the call's return;
    /// only a later app acknowledgement establishes semantic hearing.
    pub fn resume(&self, sid: &str, unreceived: &[String]) {
        let mut inner = self.inner.lock().expect("room lock");
        inner.drop_unheard(sid, unreceived);
        inner.offer_note(sid);
        if let Some(browser) = inner.browsers.get_mut(sid) {
            browser.parked = None;
        }
    }
    pub fn owns_session(&self, sid: &str, device: &str) -> bool {
        self.inner
            .lock()
            .expect("room lock")
            .browsers
            .get(sid)
            .is_some_and(|browser| browser.device == device)
    }
    pub fn set_language(&self, sid: &str, language: &str) {
        if let Some(browser) = self.inner.lock().expect("room lock").browsers.get_mut(sid) {
            browser.language = language.to_owned();
        }
    }
    pub fn admission(&self, language: &str) -> Value {
        let inner = self.inner.lock().expect("room lock");
        let max = max_browsers();
        let clients = inner.browsers.len();
        json!({"admitted":clients<max,"reason":if clients>=max {Some("room_is_full")} else {None},
        "message":if clients>=max {Some(crate::messages::render(&crate::messages::LocalizedMessage::new("room.full"),language))} else {None},"clients":clients,"max":max})
    }
}
