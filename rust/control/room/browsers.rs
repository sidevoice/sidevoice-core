//! Browser calls: each call's focus and turn, and the room's recent sessions.
use std::collections::{HashMap, VecDeque};
use std::time::Instant;

use serde_json::{json, Value};
use tokio::sync::mpsc;

use super::journal::InputRef;
use super::turns::VoiceTurn;
use super::util::id;

/// How many recent session IDs the room remembers, including calls that already ended; calls still in the room are
/// always among them.
const RECENT_SESSIONS: usize = 64;
/// How many of a call's turns may wait for their words at once; one more is refused (`room.turns_full`) until one ends.
pub(super) const MAX_OPEN_TURNS: usize = 8;
/// Focus identities retained for a delayed turn start from this call.
const RECENT_FOCI: usize = 128;

/// The conversation a call is focused on; an empty thread means it is focused on none.
#[derive(Clone)]
pub(super) struct Target {
    pub(super) thread: String,
    pub(super) binding_id: String,
}
impl Target {
    pub(super) fn none() -> Self {
        Self {
            thread: String::new(),
            binding_id: id(),
        }
    }
    /// `title` is the conversation's, which the room keeps: the focus does not hold a copy that a rename would leave
    /// behind.
    pub(super) fn view(&self, title: Option<&str>) -> Value {
        json!({"thread_id": self.thread, "title": title, "binding_id": self.binding_id})
    }
}

pub(super) struct Browser {
    pub(super) device: String,
    pub(super) language: String,
    sender: mpsc::Sender<Value>,
    pub(super) target: Option<Target>,
    recent_targets: VecDeque<Target>,
    pub(super) revision: u64,
    pub(super) turn_revision: u64,
    pub(super) speaking: bool,
    /// The turn the person is speaking now, by revision, if any.
    pub(super) open_turn: Option<u64>,
    /// The turns started and not yet ended, oldest first, each with the focus it started on: its words go there
    /// when they come, even after a newer turn started or the focus moved. At most [`MAX_OPEN_TURNS`].
    pub(super) turns: VecDeque<VoiceTurn>,
    pub(super) sent: u64,
    /// Since when the call has had no socket: nothing new is handed to it until its page is back.
    pub(super) parked: Option<Instant>,
    pub(super) speech_on: bool,
    pub(super) speech_reason: Option<String>,
    /// The longest a turn of this call holds a reply published during it, in milliseconds: read once, when the call
    /// joins, from `VOICE_HOLD_MAX_SECONDS`.
    pub(super) hold_max_ms: u64,
}
impl Browser {
    pub(super) fn new(device: String, language: String, sender: mpsc::Sender<Value>) -> Self {
        Self {
            device,
            language,
            sender,
            target: None,
            recent_targets: VecDeque::new(),
            revision: 0,
            turn_revision: 0,
            speaking: false,
            open_turn: None,
            turns: VecDeque::new(),
            sent: 0,
            parked: None,
            speech_on: true,
            speech_reason: None,
            hold_max_ms: super::turn_flow::hold_max_ms(
                std::env::var("VOICE_HOLD_MAX_SECONDS").ok().as_deref(),
            ),
        }
    }
    /// Send an event to the browser if its channel has room; false if it was dropped.
    pub(super) fn offer(&self, event: Value) -> bool {
        self.sender.try_send(event).is_ok()
    }
    /// Send an event the browser may miss without harm.
    pub(super) fn notify(&self, event: Value) {
        self.offer(event);
    }
    /// Start a new revision: what the call is sent from now on belongs to it.
    pub(super) fn next_revision(&mut self) -> u64 {
        self.revision += 1;
        self.revision
    }
    /// Move the call to another focus under a new revision. The person is no longer speaking to the old focus; the
    /// words of a turn already started still go there when they come.
    pub(super) fn refocus(&mut self, target: Target) {
        self.next_revision();
        self.speaking = false;
        self.open_turn = None;
        if let Some(previous) = self.target.replace(target) {
            self.recent_targets.push_back(previous);
            if self.recent_targets.len() > RECENT_FOCI {
                self.recent_targets.pop_front();
            }
        }
    }
    /// Find exactly the focus the client captured, including a focus replaced since capture.
    pub(super) fn captured_target(&self, thread: &str, binding_id: &str) -> Option<&Target> {
        self.target
            .iter()
            .chain(self.recent_targets.iter().rev())
            .find(|target| target.thread == thread && target.binding_id == binding_id)
    }
    pub(super) fn is_on(&self, thread: &str) -> bool {
        self.target.as_ref().is_some_and(|t| t.thread == thread)
    }
    /// The focus, if the call is focused on a conversation.
    pub(super) fn bound_target(&self) -> Option<&Target> {
        self.target.as_ref().filter(|t| !t.thread.is_empty())
    }
}

#[derive(Default)]
pub(super) struct Browsers {
    calls: HashMap<String, Browser>,
    /// Recent session ids, each with the device it belonged to.
    recent: VecDeque<(String, String)>,
}
impl Browsers {
    /// A call joins. The oldest calls that already ended make room in the recent sessions: a call still in the room
    /// is never forgotten there.
    pub(super) fn join(&mut self, sid: &str, browser: Browser) {
        self.recent
            .push_back((sid.to_owned(), browser.device.clone()));
        self.calls.insert(sid.to_owned(), browser);
        while self.recent.len() > RECENT_SESSIONS {
            let Some(ended) = self
                .recent
                .iter()
                .position(|(recent, _)| !self.calls.contains_key(recent))
            else {
                break;
            };
            self.recent.remove(ended);
        }
    }
    pub(super) fn leave(&mut self, sid: &str) {
        self.calls.remove(sid);
    }
    pub(super) fn get(&self, sid: &str) -> Option<&Browser> {
        self.calls.get(sid)
    }
    pub(super) fn get_mut(&mut self, sid: &str) -> Option<&mut Browser> {
        self.calls.get_mut(sid)
    }
    pub(super) fn contains(&self, sid: &str) -> bool {
        self.calls.contains_key(sid)
    }
    pub(super) fn len(&self) -> usize {
        self.calls.len()
    }
    pub(super) fn iter(&self) -> impl Iterator<Item = (&String, &Browser)> {
        self.calls.iter()
    }
    /// Whether `sid` is one of the recent sessions, ended or not.
    pub(super) fn is_recent(&self, sid: &str) -> bool {
        self.recent.iter().any(|(recent, _)| recent == sid)
    }
    /// Those of `sessions` that were earlier calls of `sid`'s own device and no longer hold it: ended, or parked
    /// while `sid` took over. What the device reports now stands for what they were sent: the person never left
    /// the app's call, only the session the room kept for it changed.
    pub(super) fn earlier_calls_of<'a>(
        &self,
        sid: &str,
        sessions: impl IntoIterator<Item = &'a String>,
    ) -> Vec<String> {
        let Some(device) = self.calls.get(sid).map(|call| &call.device) else {
            return Vec::new();
        };
        sessions
            .into_iter()
            .filter(|other| other.as_str() != sid)
            .filter(|other| {
                self.recent
                    .iter()
                    .any(|(recent, owner)| recent == *other && owner == device)
            })
            .filter(|other| {
                self.calls
                    .get(*other)
                    .is_none_or(|call| call.parked.is_some())
            })
            .cloned()
            .collect()
    }
    /// The calls focused on `thread`.
    pub(super) fn on_thread<'a>(
        &'a self,
        thread: &'a str,
    ) -> impl Iterator<Item = (&'a String, &'a Browser)> {
        self.calls.iter().filter(move |(_, b)| b.is_on(thread))
    }
    pub(super) fn ids_on_thread(&self, thread: &str) -> Vec<String> {
        self.on_thread(thread).map(|(sid, _)| sid.clone()).collect()
    }
    /// A call on `thread` that can hear it now: connected, with speech on.
    pub(super) fn listener_on(&self, thread: &str) -> Option<String> {
        self.listener_on_besides(thread, "")
    }
    /// As [`Browsers::listener_on`], not counting call `except`.
    pub(super) fn listener_on_besides(&self, thread: &str, except: &str) -> Option<String> {
        self.on_thread(thread)
            .find(|(sid, browser)| {
                sid.as_str() != except && browser.parked.is_none() && browser.speech_on
            })
            .map(|(sid, _)| sid.clone())
    }
    /// Tell the call that sent an input row what became of it.
    pub(super) fn input_receipt(&self, input: &InputRef, status: &str) {
        if input.note {
            return;
        }
        if let Some(browser) = self.calls.get(&input.session) {
            if let Some(telemetry) = crate::control::telemetry::shared() {
                telemetry.receipt(&input.session, status, input.thread.as_deref());
            }
            let mut data = json!({"revision":input.revision,"epoch":input.epoch,"history_id":input.id,"thread_id":input.thread,
                "session_id":input.session,"status":status});
            if let Some(turn_id) = &input.turn_id {
                data["turn_id"] = json!(turn_id);
            }
            browser.notify(json!({"type":"voice-input-receipt","data":data}));
        }
    }
}
