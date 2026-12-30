//! The room's behaviour across calls and conversations: what a returning or parked call is sent, focus and
//! working state, and input limits.

use serde_json::{json, Value};
use tokio::sync::mpsc;

use super::support::pull_room;
use crate::control::room::journal::parse_input_ttl;
use crate::control::room::Room;

/// A room with one linked connector, one binding on `thread`, and the binding's ID.
fn parity_room(thread: &str) -> (tempfile::TempDir, Room, String) {
    let (directory, room, _) = pull_room(&["connector"]);
    let bid = room
        .register("connector", &json!({"thread":thread,"harness":"codex"}))
        .unwrap()["binding_id"]
        .as_str()
        .unwrap()
        .to_owned();
    (directory, room, bid)
}

fn browser(room: &Room, thread: &str) -> (String, mpsc::Receiver<Value>) {
    let (events, received) = mpsc::channel(256);
    let sid = room.join("device".into(), "en".into(), events).unwrap();
    if !thread.is_empty() {
        room.select(&sid, thread).unwrap();
    }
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

fn reply(room: &Room, sid: &str, thread: &str, uid: &str, text: &str) -> Value {
    let epoch = room.inner.lock().unwrap().conversations.epoch(thread);
    room.publish(
        &json!({"session_id":sid,"thread_id":thread,"revision":revision(room, sid),
            "epoch":epoch,
            "utterance_id":uid,"text":text}),
    )
}

fn row(room: &Room, row_id: &str) -> (String, Option<String>) {
    let inner = room.inner.lock().unwrap();
    let row = inner.journal.find(row_id).unwrap();
    (row.status.clone(), row.reason.clone())
}

fn drain(received: &mut mpsc::Receiver<Value>) -> Vec<Value> {
    let mut events = Vec::new();
    while let Ok(event) = received.try_recv() {
        events.push(event);
    }
    events
}

#[test]
fn a_returning_browser_is_not_played_what_it_missed() {
    let (_directory, room, _) = parity_room("t");
    let (first, _first_events) = browser(&room, "t");
    reply(&room, &first, "t", "missed", "Missed reply");
    room.leave(&first);
    let (back, mut events) = browser(&room, "");
    assert!(room.restore_focus(&back, "t"));
    assert!(drain(&mut events)
        .iter()
        .all(|event| event["type"] != "voice-reply"));
}

#[test]
fn selecting_needs_no_binding_and_shows_working_which_detach_clears() {
    let (_directory, room, bid) = parity_room("t");
    let (sid, mut events) = browser(&room, "");
    assert_eq!(
        room.select(&sid, "no-binding-yet").unwrap()["status"],
        "activated"
    );
    room.working("connector", &json!({"binding_id":bid,"working":true}));
    drain(&mut events);
    room.select(&sid, "t").unwrap();
    assert!(drain(&mut events)
        .iter()
        .any(|e| e["type"] == "voice-conversation"
            && e["data"]["thread_id"] == "t"
            && e["data"]["working"] == true));
    let (other, mut other_events) = browser(&room, "");
    assert!(room.restore_focus(&other, "t"));
    assert!(drain(&mut other_events)
        .iter()
        .any(|e| e["type"] == "voice-conversation" && e["data"]["working"] == true));
    assert!(!room.restore_focus(&other, "unknown-thread"));
    assert!(room.has_connector());
    let generation = room
        .inner
        .lock()
        .unwrap()
        .peers
        .get("connector")
        .unwrap()
        .generation
        .clone();
    room.detach("connector", &generation);
    assert!(!room.has_connector());
    assert_eq!(room.inner.lock().unwrap().bindings.working("t"), None);
}

/// What a call was told of its agent's work since it was last asked.
fn works(events: &mut mpsc::Receiver<Value>) -> Vec<Value> {
    drain(events)
        .into_iter()
        .filter(|event| event["type"] == "voice-conversation")
        .map(|event| event["data"].clone())
        .collect()
}

#[test]
fn an_agent_that_leaves_voice_while_it_works_ends_the_work_for_its_calls() {
    let (_directory, room, bid) = parity_room("t");
    let (_sid, mut events) = browser(&room, "t");
    let (_other, mut elsewhere) = browser(&room, "u");
    room.working("connector", &json!({"binding_id":bid,"working":true}));
    drain(&mut events);
    drain(&mut elsewhere);
    room.unregister_with_thread("connector", &bid, "t", true)
        .unwrap();
    let ended = [json!({"thread_id":"t","working":false})];
    assert_eq!(works(&mut events), ended);
    assert!(works(&mut elsewhere).is_empty());
    // Closed again, or closed when it was not working: there is nothing to end.
    room.unregister("connector", &bid);
    assert!(works(&mut events).is_empty());
}

#[test]
fn a_conversation_closed_from_the_room_while_its_agent_works_ends_the_work_for_its_calls() {
    let (_directory, room, bid) = parity_room("t");
    let (_sid, mut events) = browser(&room, "t");
    room.working("connector", &json!({"binding_id":bid,"working":true}));
    drain(&mut events);
    room.close_channel("t").unwrap();
    let ended = [json!({"thread_id":"t","working":false})];
    assert_eq!(works(&mut events), ended);
}

#[test]
fn a_call_back_on_a_conversation_whose_agent_left_meanwhile_is_told_it_does_not_work() {
    let (_directory, room, bid) = parity_room("t");
    let (sid, mut events) = browser(&room, "t");
    room.working("connector", &json!({"binding_id":bid,"working":true}));
    room.select(&sid, "u").unwrap();
    room.unregister_with_thread("connector", &bid, "t", true)
        .unwrap();
    drain(&mut events);
    room.select(&sid, "t").unwrap();
    let idle = [json!({"thread_id":"t","working":false})];
    assert_eq!(works(&mut events), idle);
    // One that is reached and whose harness has said nothing yet is not known to be idle.
    room.register("connector", &json!({"thread":"v","harness":"codex"}))
        .unwrap();
    room.select(&sid, "v").unwrap();
    assert!(works(&mut events).is_empty());
}

#[test]
fn a_machine_that_drops_while_its_agent_works_ends_the_work_unless_another_binding_is_live() {
    let (_directory, room, generations) = pull_room(&["one", "two"]);
    let bind = |cid: &str| {
        room.register(cid, &json!({"thread":"t","harness":"codex"}))
            .unwrap()["binding_id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let bid = bind("one");
    bind("two");
    let (_sid, mut events) = browser(&room, "t");
    room.working("one", &json!({"binding_id":bid,"working":true}));
    drain(&mut events);
    room.detach("two", &generations[1]);
    assert!(works(&mut events).is_empty(), "one still reports it");
    room.detach("one", &generations[0]);
    let ended = [json!({"thread_id":"t","working":false})];
    assert_eq!(works(&mut events), ended);
}

#[test]
fn a_disconnected_conversation_is_never_working_until_it_is_back_and_reports_again() {
    let (_directory, room, bid) = parity_room("t");
    let working = |room: &Room| room.participants(None)[0]["working"].clone();
    room.working("connector", &json!({"binding_id":bid,"working":true}));
    assert_eq!(working(&room), true);
    // The connector's link is replaced: its bindings are offline and carry no working state.
    let (requests, _receiver) = mpsc::channel(1);
    let (stop, _stopped) = tokio::sync::watch::channel(false);
    room.attach(
        "connector",
        crate::control::room::ConnectorPeer {
            generation: "again".into(),
            sender: requests,
            stop,
        },
    );
    assert_eq!(room.participants(None)[0]["available"], false);
    assert_eq!(working(&room), Value::Null);
    // A late report from the disconnected binding changes nothing.
    room.working("connector", &json!({"binding_id":bid,"working":true}));
    assert_eq!(working(&room), Value::Null);
    // Back: still not working until a fresh report.
    room.register("connector", &json!({"thread":"t","harness":"codex"}))
        .unwrap();
    assert_eq!(room.participants(None)[0]["available"], true);
    assert_eq!(working(&room), Value::Null);
    room.working("connector", &json!({"binding_id":bid,"working":true}));
    assert_eq!(working(&room), true);
}

#[test]
fn a_reply_goes_out_as_text_at_once_and_a_parked_call_is_sent_nothing_until_it_is_back() {
    let (_directory, room, _) = parity_room("t");
    let (sid, mut events) = browser(&room, "t");
    let revision = revision(&room, &sid);
    reply(&room, &sid, "t", "sent", "Sent while the person spoke");
    let sent = drain(&mut events);
    let sent = sent
        .iter()
        .find(|event| event["type"] == "voice-reply")
        .expect("the reply is sent");
    assert_eq!(
        sent["data"],
        json!({"session_id":sid,"utterance_id":"sent","revision":revision,"reply_revision":revision,"epoch":0,
            "thread_id":"t","text":"Sent while the person spoke","language":null,
            "history_id":format!("{sid}:voice:sent")})
    );
    assert_eq!(row(&room, &format!("{sid}:voice:sent")).0, "queued");
    room.park(&sid, true);
    reply(&room, &sid, "t", "later", "Published while parked");
    assert!(drain(&mut events).is_empty());
    // Back: what was published while it was away, and a reply whose frame never reached it, are unheard.
    room.resume(&sid, &[]);
    assert!(drain(&mut events).is_empty());
    assert_eq!(
        row(&room, &format!("{sid}:voice:later")),
        ("text_only".into(), Some("disconnected".into()))
    );
    assert_eq!(row(&room, &format!("{sid}:voice:sent")).0, "interrupted");
    room.park(&sid, true);
    room.resume(&sid, &["sent".to_owned()]);
    assert_eq!(
        row(&room, &format!("{sid}:voice:sent")),
        ("interrupted".into(), Some("unheard".into()))
    );
}

#[test]
fn speech_is_limited_in_characters_and_input_ttl_is_configurable() {
    let (_directory, room, _) = parity_room("t");
    let (sid, _events) = browser(&room, "t");
    assert_ne!(
        reply(&room, &sid, "t", "long", &"é".repeat(6000))["status"],
        "rejected"
    );
    assert_eq!(
        reply(&room, &sid, "t", "longer", &"é".repeat(6001))["status"],
        "rejected"
    );
    // No limit unless a deployment sets one: what the person said waits for its agent.
    assert_eq!(parse_input_ttl(None), None);
    assert_eq!(parse_input_ttl(Some("")), None);
    assert_eq!(parse_input_ttl(Some("0")), None);
    assert_eq!(parse_input_ttl(Some("45")), Some(45));
    assert_eq!(parse_input_ttl(Some("soon")), None);
}

#[test]
fn holding_reachability_keeps_the_connectors_reason_and_remedy() {
    let (_directory, room, _) = parity_room("t");
    room.register(
        "connector",
        &json!({"thread":"held","harness":"codex",
            "inbound":{"ok":false,"reason":"Harness holds input","remedy":{"command":"allow"}}}),
    )
    .unwrap();
    room.register(
        "connector",
        &json!({"thread":"plain","harness":"codex","inbound":{"ok":false}}),
    )
    .unwrap();
    let participants = room.participants(None);
    let reach = |thread: &str| {
        participants
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["thread_id"] == thread)
            .unwrap()["reach"]
            .clone()
    };
    assert_eq!(
        reach("held"),
        json!({"state":"holding","detail":"Harness holds input","remedy":{"command":"allow"}})
    );
    assert_eq!(reach("plain")["state"], "holding");
    assert!(reach("plain")["detail"]
        .as_str()
        .is_some_and(|detail| !detail.is_empty()));
    assert_eq!(reach("plain")["remedy"], Value::Null);
}

/// The app is told how to show a conversation's agent as its connector declares it, whatever the harness: the core
/// keeps no list of agents. Only a logo the app can draw safely is kept; anything else is dropped, never refused.
#[test]
fn a_conversation_carries_its_agent_as_the_connector_declares_it() {
    let (_directory, room, _) = parity_room("t");
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M0 0h24v24z"/></svg>"#;
    let png = "data:image/png;base64,iVBORw0KGgo=";
    let cases = [
        (
            "svg",
            json!({"name":"An Agent","logo":svg,"future":{"nested":true}}),
            json!({"name":"An Agent","logo":svg}),
        ),
        (
            "png",
            json!({"name":"An Agent","logo":png}),
            json!({"name":"An Agent","logo":png}),
        ),
        (
            "long",
            json!({"name":"N".repeat(100),"logo":format!("<svg>{}</svg>", " ".repeat(16 * 1024))}),
            json!({"name":"N".repeat(60)}),
        ),
        (
            "foreign",
            json!({"name":7,"logo":"data:text/html;base64,PHNjcmlwdD4="}),
            Value::Null,
        ),
        ("none", Value::Null, Value::Null),
    ];
    for (thread, agent, _) in &cases {
        room.register(
            "connector",
            &json!({"thread":thread,"harness":"an-agent-from-the-future","agent":agent}),
        )
        .unwrap();
    }
    let participants = room.participants(None);
    for (thread, _, kept) in cases {
        let row = participants
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["thread_id"] == thread)
            .unwrap();
        assert_eq!(row["harness"], "an-agent-from-the-future");
        assert_eq!(row["agent"], kept, "{thread}");
    }
}
