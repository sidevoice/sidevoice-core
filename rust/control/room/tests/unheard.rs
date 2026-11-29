//! What the person did not hear: which replies count, what the agent is told with the next
//! message, and the note sent when the person comes back and says nothing.
use serde_json::{json, Value};
use tokio::sync::mpsc;

use super::support::BeginAtFocus;
use super::support::{pull_room, report, say};
use crate::control::room::unheard::opening_words;
use crate::control::room::{ConnectorPeer, Continuation, Room};

/// A room with one push binding on `thread`: the room, its binding and the connector's generation.
fn room_on(thread: &str) -> (tempfile::TempDir, Room, String, String) {
    let (directory, room, generations) = pull_room(&["connector"]);
    let bid = room
        .register(
            "connector",
            &json!({"thread":thread,"harness":"claude","capabilities":{"deliver":"supported"}}),
        )
        .unwrap()["binding_id"]
        .as_str()
        .unwrap()
        .to_owned();
    (directory, room, bid, generations[0].clone())
}

fn call(room: &Room, thread: &str) -> (String, mpsc::Receiver<Value>) {
    let (events, received) = mpsc::channel(256);
    let sid = room.join("device".into(), "en".into(), events).unwrap();
    room.select(&sid, thread).unwrap();
    (sid, received)
}

fn revision(room: &Room, sid: &str) -> u64 {
    room.inner
        .lock()
        .unwrap()
        .browsers
        .get(sid)
        .unwrap()
        .revision
}

fn reply(room: &Room, sid: &str, thread: &str, uid: &str, text: &str, revision: u64) -> Value {
    let epoch = revision
        .saturating_sub(1)
        .min(room.inner.lock().unwrap().conversations.epoch(thread));
    room.publish(
        &json!({"session_id":sid,"thread_id":thread,"revision":revision,
            "epoch":epoch,
            "utterance_id":uid,"text":text}),
    )
}

fn status(room: &Room, sid: &str, uid: &str) -> (String, Option<String>) {
    let inner = room.inner.lock().unwrap();
    let row = inner.journal.find(&format!("{sid}:voice:{uid}")).unwrap();
    (row.status.clone(), row.reason.clone())
}

fn confirm_not_heard(room: &Room, sid: &str, uid: &str) {
    room.reply_hearing(sid, &format!("{sid}:voice:{uid}"), uid, "not_heard", None)
        .unwrap();
}

/// What the message the person said as `text` tells its agent they did not hear.
fn told(room: &Room, text: &str) -> Option<Value> {
    let inner = room.inner.lock().unwrap();
    let row = inner.journal.find_input(text).expect("the message");
    row.payload.as_ref().unwrap().get("unheard").cloned()
}

/// The first `chars` characters of `text`: what the block quotes of a cut reply.
fn prefix(text: &str, chars: usize) -> String {
    text.chars().take(chars).collect()
}

fn only<T>(items: Vec<T>) -> T {
    assert_eq!(items.len(), 1);
    items.into_iter().next().unwrap()
}

/// The data of every `input.deliver` due now on `channel`.
fn deliveries(room: &Room, channel: &str) -> Vec<Value> {
    room.pending_delivery()
        .into_iter()
        .map(|(_, _, _, data)| data)
        .filter(|data| data["channel"] == channel)
        .collect()
}

#[test]
fn what_counts_as_unheard() {
    let (_directory, room, _, _) = room_on("t");
    let (sid, _) = call(&room, "t");
    reply(&room, &sid, "t", "r", "Reply", revision(&room, &sid));
    let id = format!("{sid}:voice:r");
    assert_eq!(
        room.history(Some("t"))["messages"][0]["hearing"],
        Value::Null
    );
    room.reply_hearing(&sid, &id, "r", "not_heard", None)
        .unwrap();
    assert_eq!(
        room.history(Some("t"))["messages"][0]["hearing"],
        "not_heard"
    );
}

#[test]
fn a_reply_spoken_over_is_cut_and_the_next_message_tells_the_agent() {
    let (_directory, room, _, _) = room_on("t");
    let (sid, _received) = call(&room, "t");
    reply(
        &room,
        &sid,
        "t",
        "r1",
        "The build is green.",
        revision(&room, &sid),
    );
    report(&room, &sid, "r1", "playing");
    room.playback(&sid, "r1", "interrupted", None, Some(9), &Value::Null)
        .unwrap();
    say(&room, &sid, "And the tests?");
    assert_eq!(status(&room, &sid, "r1"), ("interrupted".into(), None));
    let message = only(deliveries(&room, "voice"));
    assert_eq!(message["text"], "And the tests?");
    assert_eq!(message["unheard"]["count"], 1);
    assert_eq!(
        message["unheard"]["from"],
        opening_words("The build is green.")
    );
    assert_eq!(message["unheard"]["heard_up_to"], "The build");
    assert!(message["unheard"].get("replies").is_none(), "no texts");
    // Told once: the next message carries nothing.
    say(&room, &sid, "Thanks.");
    assert_eq!(told(&room, "Thanks."), None);
}

#[test]
fn replies_the_call_drops_for_a_newer_turn_are_never_played() {
    let (_directory, room, _, _) = room_on("t");
    let (sid, _received) = call(&room, "t");
    let asked = revision(&room, &sid);
    reply(&room, &sid, "t", "r1", "First.", asked);
    reply(&room, &sid, "t", "r2", "Second.", asked);
    for uid in ["r1", "r2"] {
        report(&room, &sid, uid, "unplayed");
        assert_eq!(status(&room, &sid, uid), ("interrupted".into(), None));
    }
    say(&room, &sid, "Wait, something else.");
    let message = only(deliveries(&room, "voice"));
    assert_eq!(message["unheard"]["count"], 2);
    assert_eq!(message["unheard"]["from"], opening_words("First."));
    assert!(message["unheard"].get("heard_up_to").is_none());
}

#[test]
fn a_reply_to_a_turn_the_person_already_followed_is_not_spoken() {
    let (_directory, room, _, _) = room_on("t");
    let (sid, _received) = call(&room, "t");
    let asked = revision(&room, &sid);
    say(&room, &sid, "Something new.");
    let answer = reply(
        &room,
        &sid,
        "t",
        "late",
        "An answer to the old question.",
        asked,
    );
    assert_eq!(answer["status"], "text_only");
    assert_eq!(
        status(&room, &sid, "late"),
        ("text_only".into(), Some("newer_turn".into()))
    );
    confirm_not_heard(&room, &sid, "late");
    // A late receipt sends nothing on its own: the next message carries it.
    assert!(room
        .inner
        .lock()
        .unwrap()
        .journal
        .input_mut("t")
        .all(|row| row.role != "note"));
    say(&room, &sid, "And?");
    assert_eq!(
        told(&room, "And?").unwrap()["from"],
        opening_words("An answer to the old question.")
    );
}

#[test]
fn what_was_published_while_away_becomes_a_bounded_note_on_return() {
    let (_directory, room, bid, generation) = room_on("t");
    let (sid, _received) = call(&room, "elsewhere");
    let long = "x".repeat(350);
    for n in 0..5 {
        reply(
            &room,
            &sid,
            "t",
            &format!("p{n}"),
            &format!("{n}{long}"),
            revision(&room, &sid),
        );
    }
    room.select(&sid, "t").unwrap();
    for n in 0..5 {
        confirm_not_heard(&room, &sid, &format!("p{n}"));
    }
    // Not before the person has had a moment to speak first.
    assert!(deliveries(&room, "note").is_empty());
    room.inner
        .lock()
        .unwrap()
        .unheard
        .note_mut("t")
        .unwrap()
        .due = 0;
    let (work_bid, note_id, _, note) = only(room.pending_delivery());
    assert_eq!(work_bid, bid);
    assert_eq!(note["channel"], "note");
    assert_eq!(note["text"], "");
    assert_eq!(note["session_id"], sid.as_str());
    assert_eq!(note["revision"], revision(&room, &sid));
    assert_eq!(note["message_id"], note_id.as_str());
    assert_eq!(note["unheard"]["count"], 5);
    assert_eq!(note["unheard"]["from"], opening_words(&format!("0{long}")));
    assert!(
        note["unheard"]["from"].as_str().unwrap().chars().count() <= 61,
        "bounded"
    );
    room.settle_delivery(
        &bid,
        &note_id,
        &generation,
        Ok(json!({"status":"accepted"})),
    );
    assert!(room.inner.lock().unwrap().unheard.note_mut("t").is_none());
    say(&room, &sid, "Where are we?");
    assert_eq!(told(&room, "Where are we?"), None);
}

#[test]
fn a_note_not_taken_is_sent_again_with_the_same_list() {
    let (_directory, room, bid, generation) = room_on("t");
    let (sid, _received) = call(&room, "elsewhere");
    reply(&room, &sid, "t", "p", "Done.", revision(&room, &sid));
    room.select(&sid, "t").unwrap();
    confirm_not_heard(&room, &sid, "p");
    room.inner
        .lock()
        .unwrap()
        .unheard
        .note_mut("t")
        .unwrap()
        .due = 0;
    let (_, note_id, _, first) = only(room.pending_delivery());
    room.settle_delivery(&bid, &note_id, &generation, Ok(json!({"status":"failed"})));
    room.inner
        .lock()
        .unwrap()
        .journal
        .find_mut(&note_id)
        .unwrap()
        .next_attempt = 0;
    let (_, again_id, _, again) = only(room.pending_delivery());
    assert_eq!(again_id, note_id);
    assert_eq!(again["unheard"], first["unheard"]);
}

#[test]
fn a_message_before_the_note_is_due_takes_the_list_and_the_note_is_dropped() {
    let (_directory, room, _, _) = room_on("t");
    let (sid, _received) = call(&room, "elsewhere");
    reply(&room, &sid, "t", "p", "Done.", revision(&room, &sid));
    room.select(&sid, "t").unwrap();
    confirm_not_heard(&room, &sid, "p");
    say(&room, &sid, "Hi.");
    let message = only(deliveries(&room, "voice"));
    assert_eq!(message["unheard"]["count"], 1);
    // The spoken message consumes the return obligation at insertion.
    assert!(room.inner.lock().unwrap().unheard.note_mut("t").is_none());
    assert!(deliveries(&room, "note").is_empty());
    assert!(room.inner.lock().unwrap().unheard.note_mut("t").is_none());
}

#[test]
fn a_reply_played_to_the_end_is_not_reported() {
    let (_directory, room, _, _) = room_on("t");
    let (sid, _received) = call(&room, "t");
    let asked = revision(&room, &sid);
    reply(&room, &sid, "t", "r1", "All good.", asked);
    report(&room, &sid, "r1", "playing");
    report(&room, &sid, "r1", "heard");
    assert!(!room.inner.lock().unwrap().has_unheard("t"));
}

#[test]
fn how_far_a_cut_reply_was_heard_reaches_the_agent_when_known() {
    let (_directory, room, _, _) = room_on("t");
    let (sid, _received) = call(&room, "t");
    let asked = revision(&room, &sid);
    reply(
        &room,
        &sid,
        "t",
        "r1",
        "The build is green and deployed.",
        asked,
    );
    report(&room, &sid, "r1", "playing");
    room.playback(&sid, "r1", "interrupted", None, Some(12), &Value::Null)
        .unwrap();
    say(&room, &sid, "Stop.");
    let unheard = told(&room, "Stop.").unwrap();
    assert_eq!(
        unheard["from"],
        opening_words("The build is green and deployed.")
    );
    assert_eq!(unheard["heard_up_to"], "The build is");
}

#[test]
fn a_replay_the_person_asked_for_still_plays_after_their_turn() {
    let (_directory, room, _, _) = room_on("t");
    let (sid, _received) = call(&room, "t");
    let asked = revision(&room, &sid);
    reply(&room, &sid, "t", "r1", "Here it is.", asked);
    report(&room, &sid, "r1", "playing");
    report(&room, &sid, "r1", "heard");
    let history_id = format!("{sid}:voice:r1");
    room.replay_one(&sid, &history_id, "again").unwrap();
    say(&room, &sid, "Wait.");
    // The room drops nothing when a turn becomes a message: the replay is still the call's to play.
    assert_eq!(
        room.inner
            .lock()
            .unwrap()
            .utterances
            .get("again")
            .unwrap()
            .clients[&sid]
            .1,
        "queued"
    );
    report(&room, &sid, "again", "playing");
    report(&room, &sid, "again", "heard");
    assert_eq!(told(&room, "Wait."), None);
}

/// Call `sid` reports reply `uid` cut while it played, `heard` characters in.
fn cut(room: &Room, sid: &str, uid: &str, heard: Option<u64>) {
    room.playback(sid, uid, "interrupted", None, heard, &Value::Null)
        .unwrap();
}

/// Two calls on `t` with reply `r1` playing on both: the room, its calls, and the receivers that keep them open.
fn two_calls_playing(
    text: &str,
) -> (
    tempfile::TempDir,
    Room,
    [String; 2],
    [mpsc::Receiver<Value>; 2],
) {
    let (directory, room, _, _) = room_on("t");
    let (a, a_events) = call(&room, "t");
    let (b, b_events) = call(&room, "t");
    reply(&room, &a, "t", "r1", text, revision(&room, &a));
    for sid in [&a, &b] {
        report(&room, sid, "r1", "playing");
    }
    (directory, room, [a, b], [a_events, b_events])
}

#[test]
fn a_reply_cut_on_one_call_and_failed_on_another_is_told_as_cut_in_either_order() {
    for cut_first in [true, false] {
        let (_directory, room, [a, b], _events) =
            two_calls_playing("The build is green and deployed.");
        if cut_first {
            cut(&room, &a, "r1", Some(20));
            report(&room, &b, "r1", "failed");
        } else {
            report(&room, &b, "r1", "failed");
            cut(&room, &a, "r1", Some(20));
        }
        assert_eq!(
            status(&room, &a, "r1"),
            ("interrupted".into(), None),
            "cut first: {cut_first}"
        );
        say(&room, &a, "Go on.");
        assert_eq!(
            told(&room, "Go on.").unwrap()["heard_up_to"],
            prefix("The build is green and deployed.", 20),
            "cut first: {cut_first}"
        );
    }
}

#[test]
fn of_two_calls_that_cut_a_reply_the_furthest_heard_is_told_in_either_order() {
    for (first, second) in [(Some(5), Some(12)), (Some(12), Some(5)), (Some(12), None)] {
        let (_directory, room, [a, b], _events) =
            two_calls_playing("The build is green and deployed.");
        cut(&room, &a, "r1", first);
        cut(&room, &b, "r1", second);
        say(&room, &a, "Go on.");
        assert_eq!(
            told(&room, "Go on.").unwrap()["heard_up_to"],
            prefix("The build is green and deployed.", 12),
            "{first:?} then {second:?}"
        );
    }
}

#[test]
fn a_reply_played_through_on_one_call_is_heard_whatever_another_call_did() {
    for heard_first in [true, false] {
        let (_directory, room, [a, b], _events) = two_calls_playing("The build is green.");
        if heard_first {
            report(&room, &a, "r1", "heard");
            report(&room, &b, "r1", "failed");
        } else {
            report(&room, &b, "r1", "failed");
            report(&room, &a, "r1", "heard");
        }
        assert_eq!(
            status(&room, &a, "r1"),
            ("playback_finished".into(), None),
            "heard first: {heard_first}"
        );
        assert!(!room.inner.lock().unwrap().has_unheard("t"));
    }
}

#[test]
fn a_reply_that_cannot_be_handed_to_a_full_call_stays_unconfirmed() {
    let (_directory, room, _, _) = room_on("t");
    let (events, _received) = mpsc::channel(1);
    let sid = room
        .join("device".into(), "en".into(), events.clone())
        .unwrap();
    room.select(&sid, "t").unwrap();
    // Whatever the call has not taken yet fills its channel.
    let _ = events.try_send(json!({"type":"filler"}));
    let answer = reply(
        &room,
        &sid,
        "t",
        "r1",
        "The build is green.",
        revision(&room, &sid),
    );
    assert_eq!(answer["status"], "queued");
    assert_eq!(
        status(&room, &sid, "r1"),
        ("interrupted".into(), Some("unheard".into()))
    );
    say(&room, &sid, "Anything?");
    // Never confirmed heard, so not heard.
    assert_eq!(told(&room, "Anything?").unwrap()["count"], 1);
    let history = room.history(Some("t"));
    assert_eq!(history["messages"][0]["hearing"], Value::Null);
    assert_eq!(history["messages"][0]["hearing_unconfirmed"], true);
}

#[test]
fn how_far_a_reply_was_heard_cannot_pass_its_end_in_characters() {
    let (_directory, room, _, _) = room_on("t");
    let (sid, _received) = call(&room, "t");
    // Five characters, seven bytes.
    reply(&room, &sid, "t", "r1", "¿Qué?", revision(&room, &sid));
    report(&room, &sid, "r1", "playing");
    let refused = room
        .playback(&sid, "r1", "interrupted", None, Some(6), &Value::Null)
        .unwrap_err();
    assert_eq!(refused.key, "room.receipt_invalid");
    assert_eq!(status(&room, &sid, "r1").0, "playing", "nothing changed");
    cut(&room, &sid, "r1", Some(4));
    say(&room, &sid, "Again?");
    assert_eq!(told(&room, "Again?").unwrap()["heard_up_to"], "¿Qué");
}

#[test]
fn a_note_cut_off_by_its_connector_leaving_is_sent_again_with_the_same_list() {
    // The connector drops before it answers and comes back, or a new connection replaces it at once.
    for dropped_first in [true, false] {
        let (_directory, room, _, generation) = room_on("t");
        let (sid, _received) = call(&room, "elsewhere");
        reply(&room, &sid, "t", "p", "Done.", revision(&room, &sid));
        room.select(&sid, "t").unwrap();
        confirm_not_heard(&room, &sid, "p");
        room.inner
            .lock()
            .unwrap()
            .unheard
            .note_mut("t")
            .unwrap()
            .due = 0;
        let (_, note_id, _, first) = only(room.pending_delivery());
        if dropped_first {
            room.detach("connector", &generation);
        }
        let (requests, _receiver) = mpsc::channel(4);
        let (stop, _stopped) = tokio::sync::watch::channel(false);
        room.attach(
            "connector",
            ConnectorPeer {
                generation: "next".into(),
                sender: requests,
                stop,
            },
        );
        room.register(
            "connector",
            &json!({"thread":"t","harness":"claude","capabilities":{"deliver":"supported"}}),
        )
        .unwrap();
        let (_, again_id, _, again) = only(room.pending_delivery());
        assert_eq!(again_id, note_id, "dropped first: {dropped_first}");
        assert_eq!(again["unheard"], first["unheard"]);
    }
}

/// The words of reply `uid`'s replay `replay`, as call `received` gets them.
fn replayed(received: &mut mpsc::Receiver<Value>, replay: &str) -> Value {
    std::iter::from_fn(|| received.try_recv().ok())
        .find(|event| event["type"] == "voice-reply" && event["data"]["utterance_id"] == replay)
        .unwrap_or_else(|| panic!("no replay {replay}"))
}

#[test]
fn a_reply_never_sent_to_a_call_can_still_be_replayed_on_request() {
    // Superseded: the person said something newer before it was written.
    let (_directory, room, _, _) = room_on("t");
    let (sid, mut received) = call(&room, "t");
    let asked = revision(&room, &sid);
    say(&room, &sid, "First.");
    say(&room, &sid, "Second.");
    let late = reply(&room, &sid, "t", "late", "An old answer.", asked);
    assert_eq!(late["status"], "text_only");
    assert!(late.get("reason").is_none());
    let history_id = format!("{sid}:voice:late");
    room.replay_one(&sid, &history_id, "again").unwrap();
    assert_eq!(
        replayed(&mut received, "again")["data"]["text"],
        "An old answer."
    );

    // Refused for a full queue: the room already held every utterance it keeps.
    let (_directory, room, _, _) = room_on("t");
    let (sid, mut received) = call(&room, "t");
    {
        let mut inner = room.inner.lock().unwrap();
        for n in 0..crate::control::room::utterances::MAX_UTTERANCES {
            inner.utterances.insert(
                &format!("filler-{n}"),
                crate::control::room::utterances::UtteranceRecord {
                    row_id: format!("filler-row-{n}"),
                    ..Default::default()
                },
            );
        }
    }
    let full = reply(
        &room,
        &sid,
        "t",
        "full",
        "No room to speak.",
        revision(&room, &sid),
    );
    assert_eq!(full["status"], "text_only");
    assert!(full.get("reason").is_none());
    assert_eq!(
        room.history(Some("t"))["messages"][0]["audio_reason"],
        "queue_full"
    );
    room.replay_one(&sid, &format!("{sid}:voice:full"), "again")
        .unwrap();
    assert_eq!(
        replayed(&mut received, "again")["data"]["text"],
        "No room to speak."
    );
}

#[test]
fn a_replay_heard_to_its_end_takes_the_reply_off_what_the_agent_is_told() {
    let (_directory, room, _, _) = room_on("t");
    let (sid, _received) = call(&room, "t");
    reply(
        &room,
        &sid,
        "t",
        "r1",
        "The build is green.",
        revision(&room, &sid),
    );
    report(&room, &sid, "r1", "unplayed");
    room.replay_one(&sid, &format!("{sid}:voice:r1"), "again")
        .unwrap();
    // Only started: still unheard.
    report(&room, &sid, "again", "playing");
    assert!(room.inner.lock().unwrap().has_unheard("t"));
    report(&room, &sid, "again", "heard");
    assert!(!room.inner.lock().unwrap().has_unheard("t"));
    say(&room, &sid, "Thanks.");
    assert_eq!(told(&room, "Thanks."), None);
    // Its history row keeps how it first played.
    assert_eq!(status(&room, &sid, "r1").0, "interrupted");
}

#[test]
fn a_replay_heard_before_a_pending_note_is_due_drops_the_note() {
    let (_directory, room, _, _) = room_on("t");
    let (sid, _received) = call(&room, "elsewhere");
    reply(&room, &sid, "t", "p", "Done.", revision(&room, &sid));
    room.select(&sid, "t").unwrap();
    room.replay_one(&sid, &format!("{sid}:voice:p"), "again")
        .unwrap();
    report(&room, &sid, "again", "playing");
    report(&room, &sid, "again", "heard");
    room.inner
        .lock()
        .unwrap()
        .unheard
        .note_mut("t")
        .unwrap()
        .due = 0;
    assert!(deliveries(&room, "note").is_empty());
}

/// The `voice-reply-withdrawn` frames call `received` got so far, as their data.
fn withdrawn(received: &mut mpsc::Receiver<Value>) -> Vec<Value> {
    std::iter::from_fn(|| received.try_recv().ok())
        .filter(|event| event["type"] == "voice-reply-withdrawn")
        .map(|event| event["data"].clone())
        .collect()
}

#[test]
fn a_turn_with_words_withdraws_the_replies_sent_before_it_that_have_not_started() {
    let (_directory, room, _, _) = room_on("t");
    let (sid, mut received) = call(&room, "t");
    let asked = revision(&room, &sid);
    reply(&room, &sid, "t", "waiting", "Not started yet.", asked);
    reply(&room, &sid, "t", "sounding", "Already playing.", asked);
    report(&room, &sid, "sounding", "playing");
    room.replay_one(&sid, &format!("{sid}:voice:sounding"), "asked-again")
        .unwrap();
    withdrawn(&mut received);

    room.begin_at_focus(&sid, "next").unwrap();
    // While the turn is open the call holds what it has: nothing is withdrawn yet.
    assert!(withdrawn(&mut received).is_empty());
    room.finish_turn(
        &sid,
        "next",
        Some("Go on."),
        &Value::Null,
        Continuation::Standalone,
        None,
    )
    .unwrap();
    // Only the one not started: the one playing is the call's to cut, and a replay the person asked for stays.
    assert_eq!(
        withdrawn(&mut received),
        [json!({"session_id":sid,"utterance_ids":["waiting"],"reason":"newer_turn"})]
    );

    // The call's report says what became of it; until then the row is as it was.
    assert_eq!(status(&room, &sid, "waiting").0, "queued");
    room.playback(
        &sid,
        "waiting",
        "unplayed",
        Some("newer_turn"),
        None,
        &Value::Null,
    )
    .unwrap();
    assert_eq!(
        status(&room, &sid, "waiting"),
        ("interrupted".into(), Some("newer_turn".into()))
    );
    assert_eq!(
        told(&room, "Go on.").unwrap()["from"],
        opening_words("Not started yet.")
    );
}

#[test]
fn moving_the_focus_withdraws_every_reply_the_call_has_not_finished() {
    let (_directory, room, _, _) = room_on("t");
    let (sid, mut received) = call(&room, "t");
    let asked = revision(&room, &sid);
    reply(&room, &sid, "t", "waiting", "Not started yet.", asked);
    reply(&room, &sid, "t", "sounding", "Already playing.", asked);
    report(&room, &sid, "sounding", "playing");
    withdrawn(&mut received);

    room.select(&sid, "elsewhere").unwrap();
    let frames = withdrawn(&mut received);
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0]["reason"], "focus_changed");
    let mut ids: Vec<_> = frames[0]["utterance_ids"].as_array().unwrap().clone();
    ids.sort_by_key(|id| id.to_string());
    assert_eq!(ids, [json!("sounding"), json!("waiting")]);
    // How far the playing one was heard comes from the call.
    room.playback(
        &sid,
        "sounding",
        "interrupted",
        Some("focus_changed"),
        Some(7),
        &Value::Null,
    )
    .unwrap();
    let inner = room.inner.lock().unwrap();
    let row = inner
        .journal
        .find(&format!("{sid}:voice:sounding"))
        .unwrap();
    assert_eq!(
        (row.status.as_str(), row.reason.as_deref(), row.heard_chars),
        ("interrupted", Some("focus_changed"), Some(7))
    );
}

#[test]
fn a_reply_the_call_cannot_be_told_to_drop_ends_unheard_in_the_room() {
    // Never sent: the call was away when it was published.
    let (_directory, room, _, _) = room_on("t");
    let (sid, mut received) = call(&room, "t");
    room.park(&sid, true);
    reply(
        &room,
        &sid,
        "t",
        "unsent",
        "Published while away.",
        revision(&room, &sid),
    );
    room.park(&sid, false);
    room.select(&sid, "elsewhere").unwrap();
    assert!(withdrawn(&mut received).is_empty());
    assert_eq!(
        status(&room, &sid, "unsent"),
        ("text_only".into(), Some("disconnected".into()))
    );

    // Sent, but the call's channel is full when the withdrawal is due.
    let (_directory, room, _, _) = room_on("t");
    let (events, mut received) = mpsc::channel(8);
    let sid = room
        .join("device".into(), "en".into(), events.clone())
        .unwrap();
    room.select(&sid, "t").unwrap();
    while received.try_recv().is_ok() {}
    reply(
        &room,
        &sid,
        "t",
        "sent",
        "Sent, then stale.",
        revision(&room, &sid),
    );
    room.begin_at_focus(&sid, "next").unwrap();
    while events.try_send(json!({"type":"filler"})).is_ok() {}
    room.finish_turn(
        &sid,
        "next",
        Some("Next."),
        &Value::Null,
        Continuation::Standalone,
        None,
    )
    .unwrap();
    assert_eq!(
        status(&room, &sid, "sent"),
        ("interrupted".into(), Some("newer_turn".into()))
    );
}

fn call_of(room: &Room, device: &str, thread: &str) -> String {
    let (events, _received) = mpsc::channel(256);
    let sid = room.join(device.into(), "en".into(), events).unwrap();
    room.select(&sid, thread).unwrap();
    sid
}

#[test]
fn a_reply_the_app_held_across_a_lost_session_is_confirmed_by_the_same_devices_new_one() {
    let (_directory, room, _, _) = room_on("t");
    let (first, _) = call(&room, "t");
    reply(&room, &first, "t", "r", "Reply", revision(&room, &first));
    // The room lost the call's session; the app, still in the call, plays what it held on a new one.
    room.leave(&first);
    let second = call_of(&room, "device", "t");
    room.playback(&second, "r", "heard", None, None, &json!({}))
        .unwrap();
    assert_eq!(room.history(Some("t"))["messages"][0]["hearing"], "heard");
    assert!(!room.inner.lock().unwrap().has_unheard("t"));
    // The lost session is not "the call ended": nothing is told, not even once the grace is over.
    ended_due(&room);
    assert!(deliveries(&room, "note").is_empty());
    room.leave(&second);
    ended_due(&room);
    assert!(deliveries(&room, "note").is_empty(), "heard in the end");
}

#[test]
fn a_miss_confirmed_by_the_new_session_of_the_same_device_is_told_on_return() {
    let (_directory, room, _, _) = room_on("t");
    let (first, _) = call(&room, "t");
    reply(&room, &first, "t", "r", "Reply", revision(&room, &first));
    room.park(&first, true);
    let second = call_of(&room, "device", "t");
    confirm_not_heard_of(&room, &second, &first, "r");
    assert_eq!(
        room.history(Some("t"))["messages"][0]["hearing"],
        "not_heard"
    );
    assert!(room.inner.lock().unwrap().has_unheard("t"));
}

#[test]
fn another_device_does_not_stand_in_for_a_lost_session() {
    let (_directory, room, _, _) = room_on("t");
    let (first, _) = call(&room, "t");
    reply(&room, &first, "t", "r", "Reply", revision(&room, &first));
    room.leave(&first);
    let other = call_of(&room, "other-device", "t");
    assert!(room
        .playback(&other, "r", "heard", None, None, &json!({}))
        .is_err());
    confirm_not_heard_of(&room, &other, &first, "r");
    assert_eq!(
        room.history(Some("t"))["messages"][0]["hearing"],
        Value::Null
    );
}

fn confirm_not_heard_of(room: &Room, sid: &str, publisher: &str, uid: &str) {
    room.reply_hearing(
        sid,
        &format!("{publisher}:voice:{uid}"),
        uid,
        "not_heard",
        None,
    )
    .unwrap();
}

#[test]
fn from_the_first_reply_not_heard_in_full_every_later_one_counts_and_it_is_told_once() {
    let (_directory, room, _, _) = room_on("t");
    let (sid, _received) = call(&room, "t");
    let asked = revision(&room, &sid);
    // Heard before anything was missed: not counted.
    reply(&room, &sid, "t", "r0", "All good so far.", asked);
    report(&room, &sid, "r0", "playing");
    report(&room, &sid, "r0", "heard");
    // Cut ten characters in, then one heard in full and one never confirmed: all three count.
    reply(
        &room,
        &sid,
        "t",
        "r1",
        "The deploy failed on step two.",
        asked,
    );
    report(&room, &sid, "r1", "playing");
    cut(&room, &sid, "r1", Some(10));
    reply(&room, &sid, "t", "r2", "I retried it.", asked);
    report(&room, &sid, "r2", "playing");
    report(&room, &sid, "r2", "heard");
    reply(&room, &sid, "t", "r3", "It passed.", asked);
    say(&room, &sid, "What happened?");
    let block = told(&room, "What happened?").unwrap();
    assert_eq!(
        block,
        json!({"count":3,"from":opening_words("The deploy failed on step two."),
            "heard_up_to":"The deploy","history_id":format!("{sid}:voice:r1")})
    );
    let note = room
        .inner
        .lock()
        .unwrap()
        .journal
        .find_input("What happened?")
        .unwrap()
        .payload
        .clone()
        .unwrap();
    assert_eq!(note["notice"]["kind"], "reply_not_heard");
    // Told once: the next words carry nothing about those replies.
    say(&room, &sid, "Thanks.");
    assert_eq!(told(&room, "Thanks."), None);
}

fn binding_of(room: &Room, sid: &str) -> String {
    room.snapshot(Some(sid))["binding"]["binding_id"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn offline(room: &Room, sid: &str, turn: &str, text: &str, age_ms: Option<u64>) -> Value {
    let binding = binding_of(room, sid);
    room.offline_input_captured(sid, turn, text, None, age_ms, "t", &binding, None)
        .unwrap()
}

/// The grace of an ended call is over.
fn ended_due(room: &Room) {
    if let Some(ended) = room.inner.lock().unwrap().unheard.ended_mut("t") {
        ended.due = 0;
    }
}

fn receipts(received: &mut mpsc::Receiver<Value>) -> Vec<Value> {
    std::iter::from_fn(|| received.try_recv().ok())
        .filter(|event| event["type"] == "voice-input-receipt")
        .map(|event| event["data"].clone())
        .collect()
}

/// A reply published during the open turn and held past the hold time: it is withdrawn and leaves an obligation.
fn hold_withdrawn(room: &Room, sid: &str, uid: &str) {
    let answer = reply(room, sid, "t", uid, "Held.", revision(room, sid));
    assert_eq!(answer["status"], "queued");
    {
        let mut inner = room.inner.lock().unwrap();
        for turn in inner.browsers.get_mut(sid).unwrap().turns.iter_mut() {
            turn.started_ms -= 31_000;
        }
        inner
            .journal
            .find_mut(&format!("{sid}:voice:{uid}"))
            .unwrap()
            .time -= 31_000;
    }
    room.inner.lock().unwrap().expire_holds();
}

fn due_now(room: &Room) {
    room.inner
        .lock()
        .unwrap()
        .unheard
        .note_mut("t")
        .unwrap()
        .due = 0;
}

#[test]
fn every_return_restarts_the_grace_of_an_overdue_note() {
    let (_directory, room, _, _) = room_on("t");
    let (sid, _received) = call(&room, "elsewhere");
    reply(&room, &sid, "t", "p", "Done.", revision(&room, &sid));
    room.select(&sid, "t").unwrap();
    confirm_not_heard(&room, &sid, "p");
    due_now(&room);
    room.park(&sid, true);
    room.resume(&sid, &[]);
    assert!(
        deliveries(&room, "note").is_empty(),
        "a fresh grace after the resume"
    );
    due_now(&room);
    assert_eq!(only(deliveries(&room, "note"))["unheard"]["count"], 1);
}

#[test]
fn the_last_call_ending_with_something_untold_sends_one_call_ended_note() {
    let (_directory, room, _, _) = room_on("t");
    let (sid, _received) = call(&room, "t");
    reply(&room, &sid, "t", "p", "Done.", revision(&room, &sid));
    room.park(&sid, true);
    room.leave(&sid);
    assert!(
        deliveries(&room, "note").is_empty(),
        "after a grace, not at once"
    );
    ended_due(&room);
    let note = only(deliveries(&room, "note"));
    assert_eq!(note["notice"]["kind"], "call_ended");
    assert!(note["notice"]["instruction"]
        .as_str()
        .unwrap()
        .contains("nobody is listening"));
    assert_eq!(note["unheard"]["count"], 1);
    assert!(deliveries(&room, "note").is_empty(), "told once");
}

#[test]
fn a_call_ending_mid_turn_sends_call_ended_and_no_turn_empty() {
    let (_directory, room, _, _) = room_on("t");
    let (sid, _received) = call(&room, "t");
    reply(&room, &sid, "t", "p", "Done.", revision(&room, &sid));
    room.begin_at_focus(&sid, "turn").unwrap();
    room.leave(&sid);
    ended_due(&room);
    let note = only(deliveries(&room, "note"));
    assert_eq!(note["notice"]["kind"], "call_ended");
}

#[test]
fn a_call_ending_with_nothing_untold_or_another_call_there_sends_nothing() {
    let (_directory, room, _, _) = room_on("t");
    let (first, _a) = call(&room, "t");
    room.leave(&first);
    assert!(deliveries(&room, "note").is_empty());
    let (phone, _b) = call(&room, "t");
    let (laptop, _c) = call(&room, "t");
    reply(&room, &phone, "t", "p", "Done.", revision(&room, &phone));
    room.park(&phone, true);
    room.leave(&phone);
    ended_due(&room);
    assert!(
        deliveries(&room, "note").is_empty(),
        "the laptop is still there"
    );
    room.leave(&laptop);
    ended_due(&room);
    assert_eq!(
        only(deliveries(&room, "note"))["notice"]["kind"],
        "call_ended"
    );
}

#[test]
fn a_late_transcript_is_tagged_and_opens_no_epoch() {
    let (_directory, room, _, _) = room_on("t");
    let (sid, _received) = call(&room, "t");
    let epoch = room.inner.lock().unwrap().conversations.epoch("t");
    let taken = offline(&room, &sid, "late-turn", "Said long ago", Some(300_000));
    assert_eq!(taken["epoch"], epoch);
    assert_eq!(room.inner.lock().unwrap().conversations.epoch("t"), epoch);
    let message = only(deliveries(&room, "voice"));
    assert_eq!(message["late"], true);
    let said = message["said_at"].as_str().unwrap();
    let said = chrono::DateTime::parse_from_rfc3339(said).unwrap();
    let age = chrono::Utc::now().signed_duration_since(said).num_seconds();
    assert!((299..=302).contains(&age), "computed from the age: {age}");
    // The same turn sent again: one row.
    offline(&room, &sid, "late-turn", "Said long ago", Some(310_000));
    assert!(deliveries(&room, "voice").is_empty());
}

#[test]
fn late_is_a_fixed_sixty_seconds_whatever_the_resume_window_is() {
    // The call's resume window (`VOICE_RESUME_SECONDS`) is not read by the room: with it at 15 minutes,
    // words 10 minutes old are still late, and words 59 s old are not.
    let (_directory, room, _, _) = room_on("t");
    let (sid, _received) = call(&room, "t");
    let epoch = room.inner.lock().unwrap().conversations.epoch("t");
    offline(&room, &sid, "ten-minutes", "Said long ago", Some(600_000));
    assert_eq!(room.inner.lock().unwrap().conversations.epoch("t"), epoch);
    assert_eq!(only(deliveries(&room, "voice"))["late"], true);
    offline(&room, &sid, "almost", "Just before", Some(59_000));
    assert_eq!(
        room.inner.lock().unwrap().conversations.epoch("t"),
        epoch + 1
    );
}

#[test]
fn offline_words_inside_the_window_are_not_late_and_open_an_epoch() {
    let (_directory, room, _, _) = room_on("t");
    let (sid, _received) = call(&room, "t");
    let epoch = room.inner.lock().unwrap().conversations.epoch("t");
    offline(&room, &sid, "recent", "Just now", Some(30_000));
    assert_eq!(
        room.inner.lock().unwrap().conversations.epoch("t"),
        epoch + 1
    );
    let message = only(deliveries(&room, "voice"));
    assert!(message.get("late").is_none() && message.get("said_at").is_none());
}

#[test]
fn a_late_transcript_takes_the_block_and_drops_a_held_note() {
    let (_directory, room, _, _) = room_on("t");
    let (sid, _received) = call(&room, "elsewhere");
    reply(&room, &sid, "t", "p", "Done.", revision(&room, &sid));
    room.select(&sid, "t").unwrap();
    confirm_not_heard(&room, &sid, "p");
    offline(&room, &sid, "late-turn", "Late words", Some(120_000));
    let message = only(deliveries(&room, "voice"));
    assert_eq!(message["unheard"]["count"], 1);
    assert!(room.inner.lock().unwrap().unheard.note_mut("t").is_none());
}

#[test]
fn a_late_transcript_withdraws_nothing_from_the_live_exchange() {
    let (_directory, room, _, _) = room_on("t");
    let (sid, mut received) = call(&room, "t");
    reply(
        &room,
        &sid,
        "t",
        "live",
        "Live answer",
        revision(&room, &sid),
    );
    while received.try_recv().is_ok() {}
    offline(&room, &sid, "late-turn", "Late words", Some(120_000));
    assert!(withdrawn(&mut received).is_empty());
}

#[test]
fn words_for_a_closed_conversation_are_not_sent() {
    let (_directory, room, _, _) = room_on("t");
    let (sid, mut received) = call(&room, "t");
    let binding = binding_of(&room, &sid);
    room.inner.lock().unwrap().closed_threads.insert("t".into());
    let answer = room
        .offline_input_captured(
            &sid,
            "late-turn",
            "Too late",
            None,
            Some(120_000),
            "t",
            &binding,
            None,
        )
        .unwrap();
    assert_eq!(answer["accepted"], false);
    assert_eq!(answer["status"], "not_sent");
    let frame = receipts(&mut received)
        .into_iter()
        .find(|data| data["status"] == "not_sent")
        .expect("the receipt the bubble matches on");
    assert_eq!(frame["thread_id"], "t");
    assert_eq!(frame["turn_id"], "late-turn");
    assert_eq!(room.inner.lock().unwrap().journal.waiting_input().0, 0);
}

#[test]
fn a_withdrawn_reply_when_the_last_call_ends_mid_turn_is_told_by_call_ended() {
    let (_directory, room, _, _) = room_on("t");
    let (sid, _received) = call(&room, "t");
    room.begin_at_focus(&sid, "turn").unwrap();
    hold_withdrawn(&room, &sid, "r");
    room.leave(&sid);
    ended_due(&room);
    let note = only(deliveries(&room, "note"));
    assert_eq!(note["notice"]["kind"], "call_ended");
    assert!(deliveries(&room, "note").is_empty(), "told once");
}

#[test]
fn a_withdrawn_reply_when_a_call_ends_mid_turn_is_resent_through_the_other_call() {
    let (_directory, room, _, _) = room_on("t");
    let (phone, _a) = call(&room, "t");
    let (laptop, _b) = call(&room, "t");
    room.begin_at_focus(&phone, "turn").unwrap();
    hold_withdrawn(&room, &phone, "r");
    room.leave(&phone);
    let note = only(deliveries(&room, "note"));
    assert_eq!(note["notice"]["kind"], "turn_empty");
    room.leave(&laptop);
    ended_due(&room);
    assert!(deliveries(&room, "note").is_empty(), "owed once, told once");
}

#[test]
fn a_call_ended_is_dropped_when_somebody_is_back_or_speaks_first() {
    let (_directory, room, _, _) = room_on("t");
    let (sid, _a) = call(&room, "t");
    reply(&room, &sid, "t", "p", "Done.", revision(&room, &sid));
    room.leave(&sid);
    let (back, _b) = call(&room, "t");
    ended_due(&room);
    assert!(deliveries(&room, "note").is_empty(), "the person is back");
    room.leave(&back);
    ended_due(&room);
    let _ = deliveries(&room, "note");
    let (again, _c) = call(&room, "t");
    reply(&room, &again, "t", "q", "More.", revision(&room, &again));
    room.leave(&again);
    let (speaker, _d) = call(&room, "t");
    say(&room, &speaker, "Hello");
    ended_due(&room);
    assert!(deliveries(&room, "note").is_empty(), "their words carry it");
}

#[test]
fn a_turn_spanning_the_grace_that_ends_empty_sends_one_user_returned_with_no_new_grace() {
    let (_directory, room, _, _) = room_on("t");
    let (sid, _received) = call(&room, "elsewhere");
    reply(&room, &sid, "t", "p", "Done.", revision(&room, &sid));
    room.select(&sid, "t").unwrap();
    confirm_not_heard(&room, &sid, "p");
    let turn = room.begin_at_focus(&sid, "turn").unwrap();
    due_now(&room);
    assert!(
        deliveries(&room, "note").is_empty(),
        "held while the turn is open"
    );
    room.finish_turn(
        &sid,
        &turn.turn_id,
        None,
        &json!({}),
        Continuation::Standalone,
        None,
    )
    .unwrap();
    let note = only(deliveries(&room, "note"));
    assert_eq!(note["notice"]["kind"], "user_returned");
}

#[test]
fn focus_away_within_the_grace_sends_nothing_and_back_restarts_it() {
    let (_directory, room, _, _) = room_on("t");
    let (sid, _received) = call(&room, "elsewhere");
    reply(&room, &sid, "t", "p", "Done.", revision(&room, &sid));
    room.select(&sid, "t").unwrap();
    confirm_not_heard(&room, &sid, "p");
    room.select(&sid, "elsewhere").unwrap();
    due_now(&room);
    assert!(deliveries(&room, "note").is_empty(), "nobody listens to it");
    room.select(&sid, "t").unwrap();
    let due = room
        .inner
        .lock()
        .unwrap()
        .unheard
        .note_mut("t")
        .unwrap()
        .due;
    assert!(due > crate::control::room::util::seconds(), "a fresh grace");
    due_now(&room);
    assert_eq!(
        only(deliveries(&room, "note"))["notice"]["kind"],
        "user_returned"
    );
}

#[test]
fn late_words_on_a_new_session_after_call_ended_carry_no_block() {
    let (_directory, room, _, _) = room_on("t");
    let (sid, _a) = call(&room, "t");
    reply(&room, &sid, "t", "p", "Done.", revision(&room, &sid));
    room.leave(&sid);
    ended_due(&room);
    assert_eq!(
        only(deliveries(&room, "note"))["notice"]["kind"],
        "call_ended"
    );
    let (next, _b) = call(&room, "t");
    offline(&room, &next, "turn", "Said while it was cut", Some(300_000));
    let inner = room.inner.lock().unwrap();
    let payload = inner
        .journal
        .find_input("Said while it was cut")
        .and_then(|row| row.payload.clone())
        .unwrap();
    assert_eq!(payload["late"], true);
    assert!(payload.get("unheard").is_none(), "told once already");
}

#[test]
fn late_words_do_not_count_a_reply_still_playing_on_another_device_as_unheard() {
    let (_directory, room, _, _) = room_on("t");
    let (phone, _a) = call(&room, "t");
    let (laptop, _b) = call(&room, "t");
    reply(
        &room,
        &laptop,
        "t",
        "sounding",
        "Still playing.",
        revision(&room, &laptop),
    );
    report(&room, &laptop, "sounding", "playing");
    offline(&room, &phone, "late-turn", "Said long ago", Some(300_000));
    let message = only(deliveries(&room, "voice"));
    assert!(message.get("unheard").is_none(), "it is still being heard");
    // Settled and never heard: the next words tell it.
    report(&room, &laptop, "sounding", "playback_finished");
    say(&room, &phone, "Next");
    assert_eq!(told(&room, "Next").unwrap()["count"], 1);
}

#[test]
fn late_words_from_a_second_device_open_no_epoch_and_withdraw_nothing() {
    let (_directory, room, _, _) = room_on("t");
    let (phone, _a) = call(&room, "t");
    let (laptop, mut received) = call(&room, "t");
    reply(
        &room,
        &laptop,
        "t",
        "live",
        "Live",
        revision(&room, &laptop),
    );
    while received.try_recv().is_ok() {}
    let epoch = room.inner.lock().unwrap().conversations.epoch("t");
    offline(&room, &phone, "late-turn", "From the phone", Some(120_000));
    assert_eq!(room.inner.lock().unwrap().conversations.epoch("t"), epoch);
    assert!(withdrawn(&mut received).is_empty());
}

#[test]
fn an_absurd_age_is_clamped() {
    let (_directory, room, _, _) = room_on("t");
    let (sid, _a) = call(&room, "t");
    offline(&room, &sid, "turn", "Ancient", Some(u64::MAX));
    let message = only(deliveries(&room, "voice"));
    let said = chrono::DateTime::parse_from_rfc3339(message["said_at"].as_str().unwrap()).unwrap();
    let age = chrono::Utc::now().signed_duration_since(said).num_hours();
    assert!((23..=24).contains(&age), "{age}");
}

#[test]
fn a_late_message_read_by_pull_carries_late_and_said_at() {
    let (_directory, room, bid, _) = room_on("t");
    let (sid, _a) = call(&room, "t");
    offline(&room, &sid, "turn", "Said long ago", Some(300_000));
    let page = super::support::pull(
        &room,
        "connector",
        json!({"binding_id":bid,"operation":"get"}),
    )
    .unwrap();
    let message = &page["messages"][0];
    assert_eq!(message["late"], true);
    assert!(message["said_at"].is_string());
}

#[test]
fn a_silent_return_within_the_grace_still_sends_the_owed_note() {
    let (_directory, room, _, _) = room_on("t");
    let (sid, _a) = call(&room, "t");
    room.begin_at_focus(&sid, "turn").unwrap();
    hold_withdrawn(&room, &sid, "r");
    room.leave(&sid);
    // The person is back inside the grace and says nothing.
    let (_back, _b) = call(&room, "t");
    due_now(&room);
    let note = only(deliveries(&room, "note"));
    assert_eq!(note["notice"]["kind"], "user_returned");
    assert!(deliveries(&room, "note").is_empty(), "owed once, told once");
}

#[test]
fn a_withdrawn_reply_with_only_a_parked_call_left_is_not_resent() {
    let (_directory, room, _, _) = room_on("t");
    let (phone, _a) = call(&room, "t");
    let (laptop, _b) = call(&room, "t");
    room.begin_at_focus(&phone, "turn").unwrap();
    hold_withdrawn(&room, &phone, "r");
    room.park(&laptop, true);
    room.leave(&phone);
    assert!(
        deliveries(&room, "note").is_empty(),
        "nobody is listening to a resend"
    );
}

#[test]
fn a_call_ended_pending_on_a_closed_conversation_is_dropped() {
    let (_directory, room, _, _) = room_on("t");
    let (sid, _a) = call(&room, "t");
    reply(&room, &sid, "t", "p", "Done.", revision(&room, &sid));
    room.leave(&sid);
    room.inner
        .lock()
        .unwrap()
        .closed_threads
        .insert("t".to_owned());
    ended_due(&room);
    assert!(deliveries(&room, "note").is_empty());
    assert!(room.inner.lock().unwrap().unheard.ended_mut("t").is_none());
}
