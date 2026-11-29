//! User input entering the journal: typed text, completed voice turns, and turns spoken offline.
use std::time::Duration;

use serde_json::{json, Value};
use tracing::{info, info_span, warn};

use super::error::RoomError;
use super::journal::{InputRef, Row};
use super::latency::{latency_now_micros, LatencyEvent};
use super::turns::{valid_turn_id, VoiceTurn};
use super::util::{id, millis, seconds};
use super::util::{valid_thread, SpeakingStyle};
use super::{Inner, Room};
use crate::log_safe::ClientId;

/// The longest message the room takes, in bytes of its words: typed, spoken, or spoken offline.
pub(super) const MAX_INPUT_BYTES: usize = 12_000;
/// How many messages may wait at once to reach their agents, and how many bytes of words between them.
const MAX_WAITING_INPUT: usize = 256;
const MAX_WAITING_BYTES: usize = 1024 * 1024;
/// The most age a page may claim for offline words: anything older is taken as this much.
const MAX_AGE_MS: u64 = 24 * 60 * 60 * 1000;
/// Offline words older than this are late. A fixed 60 s of its own, not the call's resume window.
const LATE_AFTER: Duration = Duration::from_secs(60);

fn rfc3339(ms: u64) -> String {
    chrono::DateTime::from_timestamp_millis(i64::try_from(ms).unwrap_or(i64::MAX))
        .unwrap_or_default()
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

struct InputDraft<'a> {
    row_id: String,
    text: &'a str,
    session_id: &'a str,
    revision: u64,
    epoch: u64,
    thread_id: &'a str,
    binding_id: &'a str,
    title: Option<String>,
    language: &'a str,
    message_id: &'a str,
    /// The client's id for the turn the words were spoken in; none for typed text.
    turn_id: Option<&'a str>,
    offline: Option<&'a str>,
    time: Option<u64>,
    /// When the person said it (ms since the epoch), set only on a late transcript.
    said_at: Option<u64>,
    /// How the person wants the agent to speak; none when the client said nothing valid.
    speaking_style: Option<SpeakingStyle>,
}

impl Room {
    pub fn send_text(
        &self,
        text: &str,
        sid: &str,
        thread: &str,
        bid: &str,
        message_id: &str,
        speaking_style: Option<SpeakingStyle>,
    ) -> Result<Value, RoomError> {
        let span = info_span!("input", kind = "text", session = %ClientId(sid), message_id = %ClientId(message_id));
        let _in_span = span.enter();
        let result = self.send_text_locked(text, sid, thread, bid, message_id, speaking_style);
        log_queued(&result, text);
        result
    }
    fn send_text_locked(
        &self,
        text: &str,
        sid: &str,
        thread: &str,
        bid: &str,
        message_id: &str,
        speaking_style: Option<SpeakingStyle>,
    ) -> Result<Value, RoomError> {
        let row_id = format!("{sid}:user-text:{message_id}");
        let mut inner = self.inner.lock().expect("room lock");
        if let Some(row) = inner.journal.find(&row_id) {
            return repeated(row, text, row.thread == thread);
        }
        // The same message said again on another session (the call restarted, the core too): it is the same message.
        if let Some(row) = inner.journal.find_client(&format!("text:{message_id}")) {
            return repeated(row, text, row.thread == thread);
        }
        let Some(c) = inner.browsers.get(sid) else {
            return Err(RoomError::new(409, "room.focus_changed"));
        };
        if c.target
            .as_ref()
            .is_none_or(|t| t.thread != thread || t.binding_id != bid)
        {
            return Err(RoomError::new(409, "room.focus_changed"));
        }
        words(text)?;
        let revision = c.revision;
        let epoch = inner.conversations.epoch(thread);
        let language = c.language.clone();
        let title = c.target.as_ref().and_then(|t| t.title.clone());
        inner.queue_input(InputDraft {
            row_id,
            text,
            session_id: sid,
            revision,
            epoch,
            thread_id: thread,
            binding_id: bid,
            title,
            language: &language,
            message_id,
            turn_id: None,
            offline: None,
            time: None,
            said_at: None,
            speaking_style,
        })
    }
    /// Commit a completed transcript to the same memory journal/outbox as typed input.
    /// The captured focus may differ from today's selection after a mid-turn switch.
    pub fn queue_voice_input(&self, turn: &VoiceTurn, text: &str) -> Result<Value, RoomError> {
        let span = info_span!("input", kind = "voice", session = %ClientId(&turn.session_id), turn = %ClientId(&turn.turn_id));
        let _in_span = span.enter();
        let result = self.inner.lock().expect("room lock").queue_turn(turn, text);
        log_queued(&result, text);
        result
    }
    /// Convenience entry for a caller that captures the selected target at this boundary.
    /// The wire path uses `offline_input_captured` with the target captured when speech began.
    #[cfg(test)]
    pub fn offline_input(
        &self,
        sid: &str,
        turn_id: &str,
        text: &str,
        time: Option<u64>,
    ) -> Result<Value, RoomError> {
        let target = {
            let inner = self.inner.lock().expect("room lock");
            inner
                .browsers
                .get(sid)
                .and_then(|browser| browser.bound_target())
                .cloned()
        };
        let Some(target) = target else {
            return Err(RoomError::new(409, "room.focus_changed"));
        };
        self.offline_input_captured(
            sid,
            turn_id,
            text,
            time,
            None,
            &target.thread,
            &target.binding_id,
            None,
        )
    }

    /// Offline words carry the conversation captured when speech began, even if focus changed
    /// before the room accepted them. The epoch is assigned once at acceptance.
    #[allow(clippy::too_many_arguments)] // The wire frame's fields, one each.
    pub fn offline_input_captured(
        &self,
        sid: &str,
        turn_id: &str,
        text: &str,
        time: Option<u64>,
        age_ms: Option<u64>,
        thread: &str,
        binding: &str,
        speaking_style: Option<SpeakingStyle>,
    ) -> Result<Value, RoomError> {
        let span = info_span!("input", kind = "offline", session = %ClientId(sid), turn = %ClientId(turn_id));
        let _in_span = span.enter();
        let result = self.offline_input_locked(
            sid,
            turn_id,
            text,
            time,
            age_ms,
            thread,
            binding,
            speaking_style,
        );
        log_queued(&result, text);
        result
    }
    #[allow(clippy::too_many_arguments)] // The wire frame's fields, one each.
    fn offline_input_locked(
        &self,
        sid: &str,
        turn_id: &str,
        text: &str,
        time: Option<u64>,
        age_ms: Option<u64>,
        thread: &str,
        binding: &str,
        speaking_style: Option<SpeakingStyle>,
    ) -> Result<Value, RoomError> {
        if !valid_turn_id(turn_id) {
            return Err(RoomError::new(400, "room.request_invalid"));
        }
        if !valid_thread(thread) || binding.is_empty() {
            return Err(RoomError::new(400, "room.thread_invalid"));
        }
        words(text)?;
        let open = {
            let inner = self.inner.lock().expect("room lock");
            inner
                .browsers
                .get(sid)
                .and_then(|browser| browser.turns.iter().find(|turn| turn.turn_id == turn_id))
                .cloned()
        };
        if let Some(open) = open {
            if open.thread_id.as_deref() != Some(thread)
                || open.binding_id.as_deref() != Some(binding)
            {
                return Err(RoomError::new(409, "room.message_conflict"));
            }
            return self.finish_turn(
                sid,
                turn_id,
                Some(text),
                &Value::Null,
                super::Continuation::Standalone,
                speaking_style,
            );
        }
        let row_id = turn_row(sid, turn_id);
        let mut inner = self.inner.lock().expect("room lock");
        if let Some(row) = inner.journal.find(&row_id) {
            return repeated(row, text, row.thread == thread);
        }
        if let Some(row) = inner.journal.find_client(&format!("turn:{turn_id}")) {
            return repeated(row, text, row.thread == thread);
        }
        if inner.conversations.prior(sid, turn_id).is_some() {
            return Err(RoomError::new(409, "room.input_ended"));
        }
        if inner
            .browsers
            .get(sid)
            .is_some_and(|browser| browser.turns.iter().any(|turn| turn.turn_id == turn_id))
        {
            return Err(RoomError::new(409, "room.input_ended"));
        }
        if !inner.conversations.can_begin(thread) {
            return Err(RoomError::new(429, "room.input_backlog_full"));
        }
        // A conversation that was closed takes no more words, however late: never rerouted, never left pending.
        let closed = inner.closed_threads.contains(thread);
        let Some(browser) = inner.browsers.get_mut(sid) else {
            return Err(RoomError::new(409, "room.browser_absent"));
        };
        if closed {
            let revision = browser.next_revision();
            return Ok(inner.not_sent(sid, row_id, revision, turn_id, Some(thread)));
        }
        let language = browser.language.clone();
        let title = inner
            .bindings
            .newest_active(thread)
            .and_then(|binding| binding.title.clone());
        inner.room_for_bytes(text.len() + super::unheard::BLOCK_BYTES)?;
        let browser = inner
            .browsers
            .get_mut(sid)
            .expect("the call, under the same lock");
        let revision = browser.next_revision();
        browser.turn_revision = revision;
        // The age is the device's own measure, so it does not depend on its clock: the time it was said is
        // computed here from it. Words older than `LATE_AFTER` are late: they open no epoch and withdraw
        // nothing, as what they answer to has moved on.
        let now = millis();
        let age_ms = age_ms.map(|age| age.min(MAX_AGE_MS));
        let said_at = age_ms.map(|age| now.saturating_sub(age));
        let late = age_ms.is_some_and(|age| u128::from(age) > LATE_AFTER.as_millis());
        let epoch = if late {
            inner.conversations.epoch(thread)
        } else {
            inner.open_speech_epoch(thread, sid, turn_id)
        };
        inner.conversations.finish(thread, sid, turn_id, epoch);
        let message_id = id();
        inner.queue_input(InputDraft {
            row_id,
            text,
            session_id: sid,
            revision,
            epoch,
            thread_id: thread,
            binding_id: binding,
            title,
            language: &language,
            message_id: &message_id,
            turn_id: Some(turn_id),
            offline: Some("offline"),
            // A late message is dated by its arrival (as `arrival_time` says); when it was said is `said_at`.
            time: if late { None } else { said_at.or(time) },
            said_at: said_at.filter(|_| late),
            speaking_style,
        })
    }
}

/// The event for words that reached the room: the length only, never the words, and after the room lock is released.
/// Words captured without a conversation to go to are `accepted: false`; they are not queued.
fn log_queued(result: &Result<Value, RoomError>, text: &str) {
    match result {
        Ok(answer) if answer["accepted"] == Value::Bool(true) => info!(
            epoch = answer["epoch"].as_u64().unwrap_or_default(),
            len = text.len(),
            "input queued for the agent"
        ),
        Ok(_) => info!(
            len = text.len(),
            "input was not queued because it has no conversation to go to"
        ),
        Err(error) => warn!(
            error.type = error.code(),
            len = text.len(),
            "input was refused, so the agent does not get it"
        ),
    }
}

/// The journal row of call `sid`'s turn `turn_id`, live or offline.
fn turn_row(sid: &str, turn_id: &str) -> String {
    format!("{sid}:user-turn:{turn_id}")
}

/// Refuses words that cannot be a message: none, or more than [`MAX_INPUT_BYTES`].
fn words(text: &str) -> Result<(), RoomError> {
    if text.trim().is_empty() {
        return Err(RoomError::new(422, "room.text_empty"));
    }
    if text.len() > MAX_INPUT_BYTES {
        return Err(RoomError::new(413, "room.text_too_long"));
    }
    Ok(())
}

/// The answer to input whose row already exists: accepted again if it is the same words for
/// the same conversation, a conflict otherwise.
fn repeated(row: &Row, text: &str, same_thread: bool) -> Result<Value, RoomError> {
    if row.text == text && same_thread {
        Ok(
            json!({"accepted":true,"id":row.id,"revision":row.revision,"epoch":row.epoch,"thread_id":row.thread}),
        )
    } else {
        Err(RoomError::new(409, "room.message_conflict"))
    }
}

impl Inner {
    /// Mark transcript arrival and keep the call's measured durations before queueing its words.
    pub(super) fn record_transcript_latency(&mut self, turn: &VoiceTurn, timings: &Value) {
        let Some(thread) = turn.thread_id.as_deref() else {
            return;
        };
        self.mark_latency(
            &turn.session_id,
            thread,
            turn.revision,
            None,
            LatencyEvent::Transcript,
            latency_now_micros(),
        );
        if let Some(timings) = timings.as_object() {
            for (name, milliseconds) in timings {
                if let Some(milliseconds) = milliseconds.as_f64() {
                    self.record_latency_duration(
                        &turn.session_id,
                        thread,
                        turn.revision,
                        None,
                        name,
                        milliseconds,
                    );
                }
            }
        }
    }

    /// Commits turn `turn`'s words to the journal and its outbox; the turn must be one the call ended.
    pub(super) fn queue_turn(&mut self, turn: &VoiceTurn, text: &str) -> Result<Value, RoomError> {
        words(text)?;
        if turn.cancelled {
            return Err(RoomError::new(409, "room.input_ended"));
        }
        if !self.browsers.is_recent(&turn.session_id) {
            return Err(RoomError::new(409, "room.focus_changed"));
        }
        let row_id = turn_row(&turn.session_id, &turn.turn_id);
        if let Some(row) = self.journal.find(&row_id) {
            return repeated(
                row,
                text,
                turn.thread_id.as_deref() == Some(row.thread.as_str()),
            );
        }
        let (Some(thread), Some(bid)) = (turn.thread_id.as_deref(), turn.binding_id.as_deref())
        else {
            return Ok(self.not_sent(
                &turn.session_id,
                row_id,
                turn.revision,
                &turn.turn_id,
                turn.thread_id.as_deref(),
            ));
        };
        let message_id = id();
        self.queue_input(InputDraft {
            row_id,
            text,
            session_id: &turn.session_id,
            revision: turn.revision,
            epoch: turn.epoch,
            thread_id: thread,
            binding_id: bid,
            title: turn.title.clone(),
            language: &turn.language,
            message_id: &message_id,
            turn_id: Some(&turn.turn_id),
            offline: None,
            time: None,
            said_at: None,
            speaking_style: turn.speaking_style,
        })
    }
    fn queue_input(&mut self, draft: InputDraft<'_>) -> Result<Value, RoomError> {
        self.room_for(draft.text)?;
        self.room_for_bytes(draft.text.len() + super::unheard::BLOCK_BYTES)?;
        let InputDraft {
            row_id,
            text,
            session_id,
            revision,
            epoch,
            thread_id,
            binding_id,
            title,
            language,
            message_id,
            turn_id,
            offline,
            time,
            said_at,
            speaking_style,
        } = draft;
        let mut payload = json!({"thread_id":thread_id,"text":text,"message_id":message_id,"session_id":session_id,
            "history_id":row_id,"revision":revision,"epoch":epoch,"channel":"voice","binding_id":binding_id,"title":title});
        if let Some(said_at) = said_at {
            payload["late"] = json!(true);
            payload["said_at"] = json!(rfc3339(said_at));
        }
        if let Some(style) = speaking_style {
            payload["speaking_style"] = json!(style.as_str());
        }
        // The person's next message, spoken or typed, carries the not-heard block, and no return note is sent after it.
        self.unheard.resolve_words(thread_id);
        // Late words are not an answer to what is still playing: only replies already settled count as unheard.
        let until = said_at.is_some().then(|| self.settled_through(thread_id));
        if let Some(unheard) = self.take_unheard(thread_id, until) {
            let kind = "reply_not_heard";
            payload["notice"] =
                json!({"kind":kind,"instruction":super::notices::instruction(kind)});
            payload["unheard"] = unheard;
        }
        let row = Row {
            id: row_id,
            thread: thread_id.into(),
            role: "user",
            text: text.into(),
            name: Some(crate::messages::render(
                &crate::messages::LocalizedMessage::new("room.you"),
                language,
            )),
            session: session_id.into(),
            revision,
            epoch,
            turn_id: turn_id.map(str::to_owned),
            client_key: Some(match turn_id {
                Some(turn) => format!("turn:{turn}"),
                None => format!("text:{message_id}"),
            }),
            time: time.unwrap_or_else(millis),
            status: "pending".into(),
            offline: offline.map(|value| json!(value)),
            payload: Some(payload),
            queued_at: seconds(),
            ..Row::default()
        };
        let input = row.input_ref();
        self.append_row(row);
        self.mark_latency(
            session_id,
            thread_id,
            revision,
            None,
            LatencyEvent::Queued,
            latency_now_micros(),
        );
        self.browsers.input_receipt(&input, "pending");
        // Kept for a restart, notices and all, before the page is told it was taken (`Room::ensure_durable`, which the call
        // asks before it acknowledges). A record that cannot be written does not stop the message: it is delivered all the
        // same, and the page, never told, says it again until the record is kept.
        let _ = self.persist_pending();
        Ok(
            json!({"accepted":true,"id":input.id,"revision":revision,"epoch":epoch,"thread_id":thread_id}),
        )
    }
    /// Refuses `text` when the messages already waiting to reach their agents are as many, or as long, as the room
    /// keeps: a message is only taken when it can wait for its agent.
    pub(super) fn room_for(&self, text: &str) -> Result<(), RoomError> {
        self.room_for_bytes(text.len() + 1024)
    }
    pub(super) fn room_for_bytes(&self, bytes_needed: usize) -> Result<(), RoomError> {
        self.room_for_bytes_with_turn_credit(bytes_needed, 0)
    }
    pub(super) fn room_for_bytes_with_turn_credit(
        &self,
        bytes_needed: usize,
        turn_credit: usize,
    ) -> Result<(), RoomError> {
        let (journal_count, journal_bytes) = self.journal.waiting_input();
        let reserved_turns = self.conversations.open_count().saturating_sub(turn_credit);
        let count = journal_count + self.pending_notices.len() + reserved_turns;
        let bytes = journal_bytes
            + self
                .pending_notices
                .iter()
                .map(|notice| notice.reserved_bytes())
                .sum::<usize>()
            + reserved_turns * 2048;
        if !self.journal.can_append()
            || count >= MAX_WAITING_INPUT
            || bytes + bytes_needed > MAX_WAITING_BYTES
        {
            return Err(RoomError::new(429, "room.input_backlog_full"));
        }
        Ok(())
    }
    /// Turn `turn_id`'s words, captured without a conversation to send them to: they are never queued.
    fn not_sent(
        &self,
        sid: &str,
        row_id: String,
        revision: u64,
        turn_id: &str,
        thread: Option<&str>,
    ) -> Value {
        let input = InputRef {
            session: sid.into(),
            id: row_id,
            thread: thread.map(str::to_owned),
            revision,
            epoch: 0,
            note: false,
            turn_id: Some(turn_id.to_owned()),
        };
        self.browsers.input_receipt(&input, "not_sent");
        json!({"accepted":false,"id":input.id,"revision":revision,"status":"not_sent"})
    }
}
