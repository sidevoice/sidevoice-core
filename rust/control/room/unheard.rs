//! What the person did not hear of an agent's replies, told to the agent as one short block.
//!
//! A reply counts as heard only when an app confirmed it played to its end (`reply-hearing` `heard`, on any device of
//! the conversation: `globally_heard`). Anything else (cut, never played, written while nobody listened, left queued
//! when the call ended, an app killed mid-reply) is not heard. From the first reply of a conversation not heard in full,
//! every later one counts as not heard too: the agent is told how many replies that is, how the first one began, and,
//! when it was cut, up to where it was heard. Never the texts: the agent has them.
//!
//! The block goes with the person's next spoken message, or, when the person comes back to the conversation and says
//! nothing for [`NOTE_GRACE_SECONDS`], as one `user_returned` note. Once told, those replies are not told again
//! (`told_through`). Nothing is told per reply, and a late receipt never sends anything on its own.
use std::collections::{HashMap, HashSet};

use serde_json::{json, Value};

use super::journal::{Journal, Row};
use super::util::seconds;
use super::Inner;

/// How long a person who came back may stay silent before the agent is sent a note.
pub(super) const NOTE_GRACE_SECONDS: u64 = 5;
/// The bytes the room keeps for one block in a message or note: it names no texts, only a few words of two.
pub(super) const BLOCK_BYTES: usize = 2048;
/// The most characters of a reply's opening the block quotes.
const OPENING_CHARS: usize = 60;
/// The most characters of the heard part of a cut reply the block quotes (its end).
const HEARD_TAIL_CHARS: usize = 120;

/// A call that ended with the last person gone from its conversation, to be told to the agent after a grace.
pub(super) struct Ended {
    pub(super) due: u64,
    pub(super) session: String,
    /// A reply of the agent was refused while the person spoke, and never answered.
    pub(super) obligation: bool,
}

/// A note waiting to tell an agent what its returning person did not hear.
pub(super) struct Note {
    pub(super) due: u64,
    /// The journal position when the person came back: replies published after it are being heard now.
    pub(super) until: u64,
    /// A reply of the agent was refused while the person spoke and never answered: the note goes even with no block.
    pub(super) obligation: bool,
}

#[derive(Default)]
pub(super) struct Unheard {
    /// Per conversation, the journal position of the last reply the agent has been told about (or that was heard
    /// before a block was due): later blocks start after it.
    told_through: HashMap<String, u64>,
    notes: HashMap<String, Note>,
    ended: HashMap<String, Ended>,
    empty_obligations: HashSet<(String, u64)>,
}

impl Unheard {
    /// The block for `thread`'s replies after the last one told, up to journal position `until`: none when every one of
    /// them was heard in full. Also returns the position of the last reply it covers.
    pub(super) fn block(
        &self,
        thread: &str,
        journal: &Journal,
        until: u64,
    ) -> Option<(Value, u64)> {
        let floor = self.told_through.get(thread).copied().unwrap_or(0);
        let replies: Vec<&Row> = journal
            .replies(thread)
            .filter(|row| row.seq > floor && row.seq <= until)
            .collect();
        let first = replies.iter().position(|row| !row.globally_heard)?;
        let missed = &replies[first..];
        let opening = missed[0];
        let mut block = json!({"count":missed.len(),"from":opening_words(&opening.text),
            "history_id":opening.id});
        if let Some(heard) = opening
            .heard_chars
            .filter(|heard| *heard > 0)
            .and_then(|heard| usize::try_from(heard).ok())
        {
            let heard: String = opening.text.chars().take(heard).collect();
            block["heard_up_to"] = json!(heard_tail(&heard));
        }
        Some((block, missed.last().map_or(floor, |row| row.seq)))
    }

    /// The agent was told about `thread`'s replies up to journal position `seq`.
    pub(super) fn told(&mut self, thread: &str, seq: u64) {
        let told = self.told_through.entry(thread.to_owned()).or_default();
        *told = (*told).max(seq);
    }

    /// A person came back to `thread`: if they missed something published until now, the agent is told unless they
    /// speak first.
    pub(super) fn offer_note(&mut self, thread: &str, until: u64) {
        // Every return restarts the grace: an overdue note is not sent the moment the person is back.
        let due = seconds() + NOTE_GRACE_SECONDS;
        // The person is back: the call that ended is no longer the last word, but what it owed the agent is.
        let owed = self
            .ended
            .remove(thread)
            .is_some_and(|ended| ended.obligation);
        let note = self.notes.entry(thread.to_owned()).or_insert(Note {
            due,
            until,
            obligation: false,
        });
        note.obligation |= owed;
        note.due = due;
        // Back again before the note was due: what was published meanwhile was missed too.
        note.until = note.until.max(until);
    }

    /// The last call on `thread` ended: the agent is told after the grace, unless somebody is back by then or speaks.
    pub(super) fn end_call(&mut self, thread: &str, session: &str, obligation: bool) {
        let ended = self.ended.entry(thread.to_owned()).or_insert(Ended {
            due: 0,
            session: session.to_owned(),
            obligation: false,
        });
        ended.due = seconds() + NOTE_GRACE_SECONDS;
        ended.session = session.to_owned();
        ended.obligation |= obligation;
    }

    /// The ended calls due at `now`, by conversation.
    pub(super) fn due_ended(&self, now: u64) -> Vec<(String, String, bool)> {
        self.ended
            .iter()
            .filter(|(_, ended)| ended.due <= now)
            .map(|(thread, ended)| (thread.clone(), ended.session.clone(), ended.obligation))
            .collect()
    }

    pub(super) fn ended_mut(&mut self, thread: &str) -> Option<&mut Ended> {
        self.ended.get_mut(thread)
    }

    pub(super) fn drop_ended(&mut self, thread: &str) {
        self.ended.remove(thread);
    }

    /// The notes due at `now`, by conversation.
    pub(super) fn due_notes(&self, now: u64) -> Vec<(String, u64, bool)> {
        self.notes
            .iter()
            .filter(|(_, note)| note.due <= now)
            .map(|(thread, note)| (thread.clone(), note.until, note.obligation))
            .collect()
    }

    pub(super) fn note_mut(&mut self, thread: &str) -> Option<&mut Note> {
        self.notes.get_mut(thread)
    }

    pub(super) fn drop_note(&mut self, thread: &str) {
        self.notes.remove(thread);
    }

    pub(super) fn reserve_empty(&mut self, thread: &str, epoch: u64) {
        self.empty_obligations.insert((thread.to_owned(), epoch));
    }

    /// The turn of `epoch` came to nothing; `still_open` are the epochs of the turns still open on `thread`. Whether
    /// the agent is to be told now: only the last turn to end tells it, so while others are open the obligation
    /// passes to them.
    pub(super) fn finish_empty(&mut self, thread: &str, epoch: u64, still_open: &[u64]) -> bool {
        let removed = self.empty_obligations.remove(&(thread.to_owned(), epoch));
        if removed && !still_open.is_empty() {
            for open in still_open {
                self.reserve_empty(thread, *open);
            }
            return false;
        }
        removed
            && !self
                .empty_obligations
                .iter()
                .any(|(pending, _)| pending == thread)
    }

    /// The person spoke on `thread`: what they say carries the block, so no note waits any more.
    pub(super) fn resolve_words(&mut self, thread: &str) {
        self.empty_obligations
            .retain(|(pending, _)| pending != thread);
        self.notes.remove(thread);
        self.ended.remove(thread);
    }

    pub(super) fn transfer_empty(&mut self, thread: &str, from: u64, to: u64) {
        if self.empty_obligations.remove(&(thread.to_owned(), from)) {
            self.reserve_empty(thread, to);
        }
    }
}

/// How a reply began, for the agent to recognise it: its first words, cut at a word, never the whole reply.
pub(super) fn opening_words(full: &str) -> String {
    let chars = full.trim().chars().collect::<Vec<_>>();
    if chars.len() <= 1 {
        return "…".to_owned();
    }
    let limit = OPENING_CHARS.min(chars.len() - 1);
    let end = chars[..limit]
        .iter()
        .rposition(|ch| ch.is_whitespace())
        .filter(|index| *index > 0)
        .unwrap_or(limit);
    format!("{}…", chars[..end].iter().collect::<String>())
}

/// The end of what was heard of a cut reply, cut at a word when it is long.
pub(super) fn heard_tail(heard: &str) -> String {
    let chars = heard.chars().collect::<Vec<_>>();
    if chars.len() <= HEARD_TAIL_CHARS {
        return heard.to_owned();
    }
    let skip = chars.len() - HEARD_TAIL_CHARS;
    let start = chars
        .iter()
        .enumerate()
        .skip(skip)
        .take(40)
        .find(|(_, ch)| ch.is_whitespace())
        .map_or(skip, |(index, _)| index + 1);
    format!("…{}", chars[start..].iter().collect::<String>())
}

impl Inner {
    /// A turn ended with no words. Only a turn that held a reply past the hold time and withdrew it (`expire_holds`)
    /// makes it worth a note: the agent is told what was not heard. A turn that only held a reply, cut or published
    /// while it was open, tells the agent nothing: the reply plays on, and what of it is still not heard is in the next
    /// block.
    pub(super) fn settle_empty_turn(&mut self, thread: &str, session: &str, epoch: u64) {
        let still_open = self.open_turn_epochs(thread);
        if self.unheard.finish_empty(thread, epoch, &still_open) {
            self.queue_unheard_note(thread, session, "turn_empty", None, None, false);
        }
    }

    /// The call `sid` is ending. When it was the last one on a conversation (live or parked) and something is untold,
    /// or a reply of the agent was refused and never answered, the agent is sent one `call_ended` note after a grace
    /// (see [`Inner::materialize_ended`]). Never `user_returned` (nobody is back) and never `turn_empty`.
    /// `refused` are the conversations where the call ended mid-turn with a refused reply owed.
    pub(super) fn note_call_ended(&mut self, sid: &str, refused: &[String]) {
        let mut threads: Vec<String> = refused.to_vec();
        if let Some(browser) = self.browsers.get(sid) {
            threads.extend(browser.bound_target().map(|target| target.thread.clone()));
            threads.extend(
                browser
                    .turns
                    .iter()
                    .filter_map(|turn| turn.thread_id.clone()),
            );
        }
        threads.sort();
        threads.dedup();
        for thread in threads {
            if self.has_other_call(&thread, sid) {
                continue;
            }
            let obligation = refused.contains(&thread);
            if obligation || self.unheard_now(&thread) {
                self.unheard.end_call(&thread, sid, obligation);
            }
        }
    }

    fn has_other_call(&self, thread: &str, sid: &str) -> bool {
        self.browsers
            .on_thread(thread)
            .any(|(other, _)| other != sid)
    }

    fn unheard_now(&self, thread: &str) -> bool {
        self.unheard
            .block(thread, &self.journal, self.journal.last_seq())
            .is_some()
    }

    /// Ended calls whose grace is over: told once to the agent, unless somebody is on the conversation again by now (the
    /// person's return tells it) or what was untold has been confirmed heard meanwhile.
    pub(super) fn materialize_ended(&mut self) {
        for (thread, session, obligation) in self.unheard.due_ended(seconds()) {
            // Somebody is back (their return tells it), or the conversation was closed: nothing lands on it.
            if self.browsers.on_thread(&thread).next().is_some()
                || self.closed_threads.contains(&thread)
            {
                self.unheard.drop_ended(&thread);
                continue;
            }
            if self.room_for_bytes(BLOCK_BYTES).is_err() {
                if let Some(ended) = self.unheard.ended_mut(&thread) {
                    ended.due = seconds() + 1;
                }
                continue;
            }
            self.unheard.drop_ended(&thread);
            if obligation || self.unheard_now(&thread) {
                self.queue_unheard_note(&thread, &session, "call_ended", None, None, false);
            }
        }
    }

    /// Up to where the replies of `thread` are settled: none of them is still queued or playing on any call. Late
    /// words never count a reply still sounding somewhere as unheard.
    pub(super) fn settled_through(&self, thread: &str) -> u64 {
        let last = self.journal.last_seq();
        self.utterances
            .iter()
            .filter(|(_, record)| !record.is_replay() && !record.finished())
            .filter_map(|(_, record)| self.journal.find(&record.row_id))
            .filter(|row| row.thread == thread)
            .map(|row| row.seq.saturating_sub(1))
            .min()
            .map_or(last, |before| before.min(last))
    }

    /// The block for `thread` now, taken: the agent is told it with what it goes in.
    pub(super) fn take_unheard(&mut self, thread: &str, until: Option<u64>) -> Option<Value> {
        let until = until.unwrap_or_else(|| self.journal.last_seq());
        match self.unheard.block(thread, &self.journal, until) {
            Some((block, last)) => {
                self.unheard.told(thread, last);
                Some(block)
            }
            None => {
                // Everything so far was heard: a later block starts after it.
                let last = self
                    .journal
                    .replies(thread)
                    .map(|row| row.seq)
                    .filter(|seq| *seq <= until)
                    .last();
                if let Some(last) = last {
                    self.unheard.told(thread, last);
                }
                None
            }
        }
    }

    /// Call `sid` is back on its conversation: its agent is told what was missed there, unless the person speaks first.
    pub(super) fn offer_note(&mut self, sid: &str) {
        if let Some(thread) = self
            .browsers
            .get(sid)
            .and_then(|browser| browser.bound_target())
            .map(|target| target.thread.clone())
        {
            let until = self.journal.last_seq();
            self.unheard.offer_note(&thread, until);
        }
    }
}

#[cfg(test)]
impl Inner {
    /// Whether the agent would be told a block for `thread` now.
    pub(super) fn has_unheard(&self, thread: &str) -> bool {
        self.unheard
            .block(thread, &self.journal, self.journal.last_seq())
            .is_some()
    }
}
