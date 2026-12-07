//! A conversation has one title, owned by the room: the agent names it once, a person can rename it, and a
//! reconnection never undoes either.
use serde_json::{json, Value};
use std::collections::HashSet;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use tokio::sync::{mpsc, watch};

use super::support::pull_room;
use crate::control::room::util::id;
use crate::control::room::{ConnectorPeer, Room};
use crate::storage::PrivateDir;

/// A room over `private` with one connector attached, as after a restart.
fn loaded(private: &PrivateDir) -> Room {
    let room = Room::load(private.clone()).unwrap();
    let (sender, _receiver) = mpsc::channel(4);
    let (stop, _stopped) = watch::channel(false);
    room.attach(
        "connector",
        ConnectorPeer {
            generation: id(),
            sender,
            stop,
        },
    );
    room
}

fn private_in(dir: &tempfile::TempDir) -> PrivateDir {
    PrivateDir::open(dir.path().join("private")).unwrap()
}

fn join(room: &Room, thread: &str, title: Option<&str>) -> Value {
    let mut data = json!({"thread": thread, "harness": "codex"});
    if let Some(title) = title {
        data["title"] = json!(title);
    }
    room.register("connector", &data).unwrap()
}

/// The title the participants list shows for `thread`.
fn shown(room: &Room, thread: &str) -> Value {
    room.participants(None)
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["thread_id"] == thread)
        .map(|row| row["title"].clone())
        .expect("a row for the conversation")
}

fn refusal<T>(result: Result<T, crate::control::room::RoomError>) -> (u16, &'static str) {
    let error = result.err().expect("the room refused");
    (error.status, error.key)
}

#[test]
fn a_rename_is_the_title_the_participants_show() {
    let (_directory, room, _) = pull_room(&["connector"]);
    join(&room, "t", None);
    assert_eq!(shown(&room, "t"), "Conversation t");
    let renamed = room.rename("t", "  Release   plan ").unwrap();
    assert_eq!(
        renamed,
        json!({"status": "renamed", "title": "Release plan"})
    );
    assert_eq!(shown(&room, "t"), "Release plan");
    room.rename("t", "Second").unwrap();
    assert_eq!(shown(&room, "t"), "Second", "the last write wins");
}

#[test]
fn a_rename_survives_a_restart_and_the_registration_after_it_does_not_undo_it() {
    let dir = tempfile::tempdir().unwrap();
    let private = private_in(&dir);
    let room = loaded(&private);
    join(&room, "t", Some("Agent name"));
    room.rename("t", "My name").unwrap();
    drop(room);
    let state = std::fs::read_to_string(dir.path().join("private/room-state.json")).unwrap();
    assert!(state.contains("conversation_titles") && state.contains("My name"));

    let room = loaded(&private);
    join(&room, "t", Some("Agent again"));
    assert_eq!(shown(&room, "t"), "My name");
}

#[test]
fn the_first_registration_names_the_conversation_and_no_later_one_changes_it() {
    let (_directory, room, _) = pull_room(&["connector"]);
    let first = join(&room, "t", Some("  Agent   name "));
    assert_eq!(shown(&room, "t"), "Agent name");
    // The same binding again, and a connect anew: neither renames it.
    room.register(
        "connector",
        &json!({"thread": "t", "binding_id": first["binding_id"], "title": "Renewed"}),
    )
    .unwrap();
    join(&room, "t", Some("Connected anew"));
    assert_eq!(shown(&room, "t"), "Agent name");
    // A registration with no title leaves it alone too.
    join(&room, "t", None);
    assert_eq!(shown(&room, "t"), "Agent name");
}

#[test]
fn a_renew_with_another_title_does_not_override_a_rename() {
    let (_directory, room, _) = pull_room(&["connector"]);
    let first = join(&room, "t", Some("Agent name"));
    room.rename("t", "Mine").unwrap();
    room.register(
        "connector",
        &json!({"thread": "t", "binding_id": first["binding_id"], "title": "Agent's new idea"}),
    )
    .unwrap();
    join(&room, "t", Some("Another connect"));
    assert_eq!(shown(&room, "t"), "Mine");
}

#[test]
fn a_conversation_with_no_title_is_named_by_the_first_registration_that_has_one() {
    let (_directory, room, _) = pull_room(&["connector"]);
    join(&room, "t", None);
    assert_eq!(shown(&room, "t"), "Conversation t");
    join(&room, "t", Some("Late name"));
    assert_eq!(shown(&room, "t"), "Late name");
}

#[test]
fn a_declared_title_is_cleaned_like_a_renamed_one_and_a_bad_one_names_nothing() {
    let (_directory, room, _) = pull_room(&["connector"]);
    join(&room, "long", Some("x".repeat(200).as_str()));
    assert_eq!(shown(&room, "long"), "x".repeat(80), "clipped, not refused");
    join(&room, "bell", Some("bad\u{7}title"));
    join(&room, "blank", Some("   "));
    assert_eq!(shown(&room, "bell"), "Conversation bell");
    assert_eq!(shown(&room, "blank"), "Conversation blank");
}

#[test]
fn a_title_that_is_empty_too_long_or_has_a_control_character_is_refused() {
    let (_directory, room, _) = pull_room(&["connector"]);
    join(&room, "t", Some("Agent name"));
    let bad = [
        String::new(),
        "   ".into(),
        "\t\n".into(),
        "x".repeat(81),
        "ñ".repeat(81),
        "bell\u{7}".into(),
        "nul\u{0}".into(),
        "esc\u{1b}[31m".into(),
        "del\u{7f}".into(),
    ];
    for title in bad {
        assert_eq!(
            refusal(room.rename("t", &title)),
            (400, "room.title_invalid"),
            "{title:?}"
        );
        assert_eq!(shown(&room, "t"), "Agent name", "{title:?} changed nothing");
    }
    // The limit counts characters, not bytes; whitespace inside is collapsed, not refused.
    room.rename("t", &"x".repeat(80)).unwrap();
    room.rename("t", &"ñ".repeat(80)).unwrap();
    assert_eq!(shown(&room, "t"), "ñ".repeat(80));
    room.rename("t", "a \t b\n  c").unwrap();
    assert_eq!(shown(&room, "t"), "a b c");
}

#[test]
fn an_unknown_invalid_or_closed_conversation_cannot_be_renamed() {
    let (_directory, room, _) = pull_room(&["connector"]);
    assert_eq!(
        refusal(room.rename("nobody", "Name")),
        (404, "room.thread_unknown")
    );
    assert_eq!(
        refusal(room.rename("not a thread!", "Name")),
        (400, "room.thread_invalid")
    );
    join(&room, "t", None);
    room.close_channel("t").unwrap();
    assert_eq!(
        refusal(room.rename("t", "Name")),
        (404, "room.thread_unknown"),
        "a closed conversation is gone"
    );
}

#[test]
fn a_conversation_only_a_device_record_remembers_can_be_renamed() {
    let dir = tempfile::tempdir().unwrap();
    let private = private_in(&dir);
    let recent: HashSet<String> = ["phone".to_owned()].into();
    let room = loaded(&private);
    join(&room, "t", None);
    room.participant_inventory_for(None, Some("phone"), &recent)
        .unwrap();
    drop(room);

    // After a restart its connector has not come back, so nothing is bound to it yet.
    let room = loaded(&private);
    room.rename("t", "Kept").unwrap();
    drop(room);
    let room = loaded(&private);
    join(&room, "t", Some("Agent name"));
    assert_eq!(shown(&room, "t"), "Kept");
}

#[test]
fn closing_a_conversation_forgets_its_title_in_memory_and_on_disk() {
    let dir = tempfile::tempdir().unwrap();
    let private = private_in(&dir);
    let room = loaded(&private);
    join(&room, "t", Some("Agent name"));
    room.rename("t", "Mine").unwrap();
    room.close_channel("t").unwrap();
    let state = std::fs::read_to_string(dir.path().join("private/room-state.json")).unwrap();
    assert!(!state.contains("Mine"), "{state}");
    // Joined again, it is a new conversation with the title its agent declares.
    join(&room, "t", Some("Fresh"));
    assert_eq!(shown(&room, "t"), "Fresh");
    room.close_channel("t").unwrap();
    drop(room);
    let room = loaded(&private);
    join(&room, "t", None);
    assert_eq!(shown(&room, "t"), "Conversation t");
}

#[test]
fn the_last_device_removing_a_conversation_forgets_its_title() {
    let (_directory, room, _) = pull_room(&["connector"]);
    let recent: HashSet<String> = ["phone".to_owned()].into();
    join(&room, "t", Some("Agent name"));
    room.participant_inventory_for(None, Some("phone"), &recent)
        .unwrap();
    room.rename("t", "Mine").unwrap();
    let (result, _) = room.remove_for_device("t", "phone", &recent).unwrap();
    assert_eq!(result["closed"], json!(true));
    join(&room, "t", None);
    assert_eq!(shown(&room, "t"), "Conversation t");
}

#[test]
fn a_conversation_the_agent_left_and_the_room_then_closes_loses_its_title_on_disk() {
    let dir = tempfile::tempdir().unwrap();
    let private = private_in(&dir);
    let room = loaded(&private);
    let recent: HashSet<String> = ["phone".to_owned()].into();
    let bid = join(&room, "t", Some("Agent name"))["binding_id"]
        .as_str()
        .unwrap()
        .to_owned();
    room.participant_inventory_for(None, Some("phone"), &recent)
        .unwrap();
    room.rename("t", "Mine").unwrap();
    // The agent leaves: the conversation is closed already, and its title is still written.
    room.unregister_with_thread("connector", &bid, "t", true)
        .unwrap();
    let state = std::fs::read_to_string(dir.path().join("private/room-state.json")).unwrap();
    assert!(state.contains("Mine"));
    // The last viewer ages out: the sweep closes it for every device, and that write forgets the title.
    room.expire_departed(&HashSet::new());
    let state = std::fs::read_to_string(dir.path().join("private/room-state.json")).unwrap();
    assert!(!state.contains("Mine"), "{state}");
}

#[cfg(unix)]
#[test]
fn a_rename_that_could_not_be_written_is_refused_and_is_never_written_later() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("private");
    let room = loaded(&PrivateDir::open(&path).unwrap());
    join(&room, "t", Some("Agent name"));
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o500)).unwrap();
    assert_eq!(
        refusal(room.rename("t", "Refused name")),
        (500, "room.state_save_failed")
    );
    assert_eq!(shown(&room, "t"), "Agent name");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
    // Any save from here on writes the room's state: it must not carry the refused name.
    join(&room, "other", Some("Other"));
    let state = std::fs::read_to_string(path.join("room-state.json")).unwrap();
    assert!(state.contains("Agent name") && !state.contains("Refused name"));
}

#[cfg(unix)]
#[test]
fn a_close_that_could_not_be_written_keeps_the_title() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("private");
    let room = loaded(&PrivateDir::open(&path).unwrap());
    join(&room, "t", Some("Agent name"));
    room.rename("t", "Mine").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o500)).unwrap();
    assert_eq!(
        refusal(room.close_channel("t")),
        (500, "room.state_save_failed")
    );
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(shown(&room, "t"), "Mine", "not closed, so still named");
}

#[test]
fn every_reader_uses_the_stored_title_and_a_rename_reaches_a_call_already_on_it() {
    let (_directory, room, _) = pull_room(&["connector"]);
    room.register(
        "connector",
        &json!({"thread": "t", "title": "Agent name", "capabilities": {"deliver": "supported"}}),
    )
    .unwrap();
    join(&room, "u", None);
    let (events, _received) = mpsc::channel(64);
    let sid = room.join("device".into(), "en".into(), events).unwrap();
    let selected = room.select(&sid, "t").unwrap();
    assert_eq!(selected["binding"]["title"], "Agent name");
    let focus = selected["binding"]["binding_id"]
        .as_str()
        .unwrap()
        .to_owned();

    room.rename("t", "Mine").unwrap();
    // The focus is not a copy taken at select.
    assert_eq!(room.snapshot(Some(&sid))["binding"]["title"], "Mine");
    // The text the agent is delivered carries the stored title.
    room.send_text("Hello", &sid, "t", &focus, "m1", None)
        .unwrap();
    let payload_title = |row_id: &str| {
        room.inner
            .lock()
            .unwrap()
            .journal
            .find(row_id)
            .unwrap()
            .payload
            .clone()
            .unwrap()["title"]
            .clone()
    };
    assert_eq!(payload_title(&format!("{sid}:user-text:m1")), "Mine");
    // And the name on the reply row.
    let reply = |thread: &str, uid: &str| {
        let revision = room.snapshot(Some(&sid))["room"]["revision"]
            .as_u64()
            .unwrap();
        let epoch = room.inner.lock().unwrap().conversations.epoch(thread);
        room.publish(
            &json!({"session_id": sid, "thread_id": thread, "revision": revision,
            "epoch": epoch, "utterance_id": uid, "text": "A reply"}),
        );
        let rows = room.history(Some(thread));
        rows["messages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == format!("{sid}:voice:{uid}"))
            .map(|row| row["name"].clone())
            .expect("the reply row")
    };
    assert_eq!(reply("t", "r1"), "Mine");
    // A conversation with no title is named by the default, in the call's language.
    room.select(&sid, "u").unwrap();
    assert_eq!(reply("u", "r2"), "Conversation u");
}
