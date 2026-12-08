//! The node's trust boundary over both listeners: what only the socket serves, and that none of it
//! exists over TCP or to a page; the token every route but a
//! few requires, the call socket's token as a subprotocol, revocation; and CORS and preflights for
//! desktop origins, a foreign Host refused.

use std::sync::Arc;

use axum::body::{to_bytes, Body};
use axum::http::{header, HeaderMap, Request, StatusCode};
use axum::Router;
use base64::Engine;
use futures_util::StreamExt;
use serde_json::{json, Map, Value};
use tokio_tungstenite::tungstenite::{self, client::IntoClientRequest};
use tower::ServiceExt;

use super::support::{app_state, private_dir, EnvHold};
use crate::control::room::Room;
use crate::server::{router, AppState};
use crate::storage::PrivateDir;

const APP: &str = "tauri://localhost";
const LOCAL_PATHS: [(&str, &str); 5] = [
    ("GET", "/api/local/health"),
    ("POST", "/api/local/shutdown"),
    ("POST", "/api/device/local/pair"),
    ("DELETE", "/api/device/local"),
    ("GET", "/api/connectors/v3"),
];

struct Node {
    _env: EnvHold,
    _root: tempfile::TempDir,
    dir: PrivateDir,
    state: Arc<AppState>,
}

impl Node {
    fn new() -> Self {
        Self::build(EnvHold::shared())
    }

    /// A node under exclusive control of the given environment variables, restored when it drops.
    fn with_env(vars: &[(&'static str, &str)]) -> Self {
        Self::build(EnvHold::exclusive(vars))
    }

    fn build(env: EnvHold) -> Self {
        let (root, dir) = private_dir();
        let room = Arc::new(Room::load(dir.clone()).unwrap());
        let state = app_state(&dir, room, "fixture-host");
        Self {
            _env: env,
            _root: root,
            dir,
            state,
        }
    }

    fn tcp(&self) -> Router {
        router(self.state.clone(), false)
    }

    fn socket(&self) -> Router {
        router(self.state.clone(), true)
    }

    /// A device paired with a one-time code, as a phone or a browser would be.
    async fn paired(&self) -> (String, String) {
        let code = self.state.issue_code();
        let secret = code["payload"]["secret"].as_str().unwrap();
        let (status, _, body) = send(
            &self.tcp(),
            "POST",
            "/api/device/pair",
            &[],
            Some(json!({"secret": secret, "name": "Mi portátil"})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        (
            body["device_id"].as_str().unwrap().to_owned(),
            body["token"].as_str().unwrap().to_owned(),
        )
    }

    /// The desktop app, paired through the socket with no code.
    async fn paired_app(&self, name: &str) -> Value {
        let (status, _, body) = send(
            &self.socket(),
            "POST",
            "/api/device/local/pair",
            &[],
            Some(json!({"name": name})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body
    }

    fn devices_on_disk(&self) -> Map<String, Value> {
        self.dir
            .read_json("devices.json")
            .unwrap()
            .and_then(|saved| saved["devices"].as_object().cloned())
            .unwrap_or_default()
    }
}

fn bearer(token: &str) -> String {
    format!("Bearer {token}")
}

async fn send(
    app: &Router,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Option<Value>,
) -> (StatusCode, HeaderMap, Value) {
    let mut request = Request::builder().method(method).uri(path);
    if !headers
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("host"))
    {
        request = request.header("host", "127.0.0.1:10829");
    }
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let body = match body {
        Some(value) => {
            request = request.header("content-type", "application/json");
            Body::from(serde_json::to_vec(&value).unwrap())
        }
        None => Body::empty(),
    };
    let response = app
        .clone()
        .oneshot(request.body(body).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    let value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()))
    };
    (status, headers, value)
}

fn allowed_origin(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
        .and_then(|value| value.to_str().ok())
}

// --- What only the socket serves -------------------------------------------------------------

#[tokio::test]
async fn what_only_the_socket_serves_does_not_exist_over_tcp() {
    let node = Node::new();
    let (_, token) = node.paired().await;
    let authorization = bearer(&token);
    for (method, path) in LOCAL_PATHS {
        let body = (method == "POST").then(|| json!({"name": "x"}));
        let (status, _, answer) = send(&node.tcp(), method, path, &[], body.clone()).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method} {path}");
        assert!(answer["detail"].is_string(), "what an unknown route gets");
        let (status, _, _) = send(
            &node.tcp(),
            method,
            path,
            &[("authorization", &authorization)],
            body,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "not even with a token");
    }
    for path in [
        "/api//local/health",
        "/api/./local/health",
        "/api/device//local",
    ] {
        let (status, _, _) = send(&node.tcp(), "GET", path, &[], None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
    }
    let kinds: Vec<_> = node
        .devices_on_disk()
        .values()
        .map(|row| row["kind"].clone())
        .collect();
    assert_eq!(kinds, [json!("code")], "nothing over TCP paired the app");
}

#[tokio::test]
async fn a_page_reaching_the_socket_gets_none_of_it() {
    let node = Node::new();
    for (method, path) in LOCAL_PATHS {
        let body = (method == "POST").then(|| json!({"name": "x"}));
        let (status, _, _) = send(&node.socket(), method, path, &[("origin", APP)], body).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method} {path}");
    }
    assert!(node.devices_on_disk().is_empty(), "nothing was paired");
}

/// Through the socket a request to leave is taken whatever else its body holds, unless it names another launch.
#[tokio::test]
async fn through_the_socket_a_request_to_leave_is_taken_unless_it_names_another_launch() {
    let taken = |state: Arc<AppState>, within: u64| async move {
        tokio::time::timeout(
            std::time::Duration::from_millis(within),
            state.shutdown_requested(),
        )
        .await
        .is_ok()
    };
    for body in [
        None,
        Some(json!({"launch_id": "fixture", "reason": "update"})),
        Some(json!(["not", "an", "object"])),
    ] {
        let node = Node::new();
        let (status, _, answer) = send(
            &node.socket(),
            "POST",
            "/api/local/shutdown",
            &[],
            body.clone(),
        )
        .await;
        assert_eq!(status, StatusCode::ACCEPTED, "{body:?}");
        assert_eq!(
            (&answer["launch_id"], &answer["pid"]),
            (&json!("fixture"), &json!(std::process::id()))
        );
        assert!(taken(node.state.clone(), 1000).await, "{body:?}");
    }
    let node = Node::new();
    let (status, _, answer) = send(
        &node.socket(),
        "POST",
        "/api/local/shutdown",
        &[],
        Some(json!({"launch_id": "another"})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        answer["detail"],
        "This request is for another launch of the core."
    );
    assert!(!taken(node.state.clone(), 50).await, "it stays up");
}

/// Through the socket the connector's link is there, JSON-RPC v3 only: the old Socket.IO link is gone.
#[tokio::test]
async fn through_the_socket_the_link_is_v3_only() {
    let node = Node::new();
    let (status, _, _) = send(&node.socket(), "GET", "/api/connectors/v3", &[], None).await;
    assert_ne!(
        status,
        StatusCode::NOT_FOUND,
        "a plain GET reaches the v3 upgrade"
    );
    let (status, _, _) = send(
        &node.socket(),
        "GET",
        "/api/connectors/link/?EIO=4&transport=polling",
        &[],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_health_probe_says_which_launch_and_what_it_is() {
    let node = Node::new();
    let (status, _, health) = send(&node.socket(), "GET", "/api/local/health", &[], None).await;
    assert_eq!(status, StatusCode::OK);
    let mut keys: Vec<_> = health.as_object().unwrap().keys().cloned().collect();
    keys.sort();
    assert_eq!(
        keys,
        [
            "api",
            "calls",
            "fingerprint",
            "host",
            "launch_id",
            "pid",
            "public_key",
            "version"
        ]
    );
    assert_eq!(health["launch_id"], "fixture");
    assert_eq!(health["pid"], std::process::id());
    assert_eq!((&health["api"], &health["calls"]), (&json!(1), &json!(0)));
    assert_eq!(
        health["fingerprint"],
        node.state.identity.fingerprint.as_str()
    );
    assert_eq!(
        health["public_key"],
        node.state.identity.public_key.as_str()
    );
    assert_eq!(health["host"], "fixture-host");
}

#[tokio::test]
async fn the_app_pairs_with_no_code_and_unpairs_itself() {
    let node = Node::new();
    let paired = node.paired_app("Sidevoice (app)").await;
    let mut keys: Vec<_> = paired.as_object().unwrap().keys().cloned().collect();
    keys.sort();
    assert_eq!(keys, ["device_id", "node", "token"]);
    assert_eq!(paired["node"], node.state.node());
    let token = paired["token"].as_str().unwrap();
    let authorization = bearer(token);
    let (status, _, listing) = send(
        &node.socket(),
        "GET",
        "/api/device/devices",
        &[("authorization", &authorization)],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let rows: Vec<_> = listing["devices"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["id"].clone(),
                row["name"].clone(),
                row["kind"].clone(),
                row["current"].clone(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [(
            paired["device_id"].clone(),
            json!("Sidevoice (app)"),
            json!("local"),
            json!(true)
        )]
    );
    let (status, _, _) = send(
        &node.tcp(),
        "GET",
        "/api/device/devices",
        &[("authorization", &authorization)],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the token works over TCP too");
    let (status, _, answer) = send(&node.socket(), "DELETE", "/api/device/local", &[], None).await;
    assert_eq!(
        (status, answer),
        (StatusCode::OK, json!({"ok": true, "revoked": true}))
    );
    let (status, _, _) = send(
        &node.socket(),
        "GET",
        "/api/device/devices",
        &[("authorization", &authorization)],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _, answer) = send(&node.socket(), "DELETE", "/api/device/local", &[], None).await;
    assert_eq!(
        (status, answer),
        (StatusCode::OK, json!({"ok": true, "revoked": false}))
    );
}

#[tokio::test]
async fn every_other_route_on_the_socket_still_wants_a_token() {
    let node = Node::new();
    for path in [
        "/api/presentation/admission",
        "/api/device/devices",
        "/api/connectors",
        "/api/presentation/history",
    ] {
        for headers in [&[][..], &[("authorization", "Bearer guessed")]] {
            let (status, _, _) = send(&node.socket(), "GET", path, headers, None).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{path}");
        }
    }
    let token = node.paired_app("app").await["token"]
        .as_str()
        .unwrap()
        .to_owned();
    let (status, _, _) = send(
        &node.socket(),
        "GET",
        "/api/presentation/admission",
        &[("authorization", &bearer(&token))],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, open) = send(&node.socket(), "GET", "/api/rendezvous", &[], None).await;
    assert_eq!(
        (status, &open["api"]),
        (StatusCode::OK, &json!(1)),
        "and the open ones stay open"
    );
}

// --- Device tokens over TCP ------------------------------------------------------------------

#[tokio::test]
async fn every_route_but_the_open_ones_needs_a_device_token() {
    let node = Node::new();
    let (_, token) = node.paired().await;
    let basic = format!("Basic {token}");
    let protected: [(&str, &str, Option<Value>); 8] = [
        ("GET", "/api/presentation/admission", None),
        ("GET", "/api/connectors", None),
        ("GET", "/api/device/devices", None),
        ("DELETE", "/api/device/devices/nobody", None),
        (
            "PATCH",
            "/api/device/devices/nobody",
            Some(json!({"name": "Phone"})),
        ),
        ("GET", "/api/host/status", None),
        ("GET", "/api/presentation/history", None),
        (
            "POST",
            "/api/presentation/replay",
            Some(json!({"session_id": "s", "history_id": "h"})),
        ),
    ];
    for (method, path, body) in &protected {
        for credential in [
            None,
            Some("Bearer not-a-token"),
            Some(basic.as_str()),
            Some("Bearer"),
        ] {
            let mut headers = vec![("origin", APP)];
            if let Some(value) = credential {
                headers.push(("authorization", value));
            }
            let (status, answer_headers, answer) =
                send(&node.tcp(), method, path, &headers, body.clone()).await;
            assert_eq!(
                status,
                StatusCode::UNAUTHORIZED,
                "{method} {path} {credential:?}"
            );
            assert!(answer["detail"].is_string());
            assert_eq!(answer_headers[header::WWW_AUTHENTICATE], "Bearer");
            assert_eq!(
                allowed_origin(&answer_headers),
                Some(APP),
                "the page can read why"
            );
        }
    }
    let authorization = bearer(&token);
    let with_token = [("authorization", authorization.as_str())];
    for path in [
        "/api/presentation/admission",
        "/api/connectors",
        "/api/presentation/history",
    ] {
        let (status, _, _) = send(&node.tcp(), "GET", path, &with_token, None).await;
        assert_eq!(status, StatusCode::OK, "{path}");
    }
    let lowercase = format!("bearer {token}");
    let (status, _, _) = send(
        &node.tcp(),
        "GET",
        "/api/device/devices",
        &[("authorization", &lowercase)],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the scheme is case-insensitive");
    // Open: what this is, the redemption, the identity proof, preflights.
    let (status, _, what) = send(&node.tcp(), "GET", "/api/rendezvous", &[], None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        what,
        json!({"kind": "node", "fingerprint": node.state.identity.fingerprint, "api": 1})
    );
    let nonce = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode([3u8; 16]);
    let (status, _, proof) = send(
        &node.tcp(),
        "GET",
        &format!("/api/device/identity?nonce={nonce}"),
        &[],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let mut keys: Vec<_> = proof.as_object().unwrap().keys().cloned().collect();
    keys.sort();
    assert_eq!(
        keys,
        ["fingerprint", "host_signature", "public_key", "signed_host"],
        "no machine name before a code is redeemed, only the Host it was asked by; no bare-nonce proof over TCP"
    );
    let (status, _, _) = send(
        &node.tcp(),
        "GET",
        "/api/device/identity?nonce=short",
        &[],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _, _) = send(
        &node.tcp(),
        "POST",
        "/api/device/pair",
        &[],
        Some(json!({"secret": "nope"})),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "refused for the secret, not the token"
    );
    let (status, headers, _) = send(
        &node.tcp(),
        "OPTIONS",
        "/api/presentation/text",
        &[
            ("origin", APP),
            ("access-control-request-method", "POST"),
            (
                "access-control-request-headers",
                "authorization, content-type",
            ),
        ],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(headers[header::ACCESS_CONTROL_ALLOW_HEADERS]
        .to_str()
        .unwrap()
        .contains("authorization"));
    let (status, _, _) = send(
        &node.tcp(),
        "GET",
        "/api/presentation/admission",
        &[
            ("host", "attacker.example"),
            ("authorization", &authorization),
            ("origin", APP),
        ],
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "a device token carries any Host, with a configured Origin"
    );
}

#[tokio::test]
async fn a_code_is_redeemed_once() {
    let node = Node::new();
    let code = node.state.issue_code();
    let secret = code["payload"]["secret"].as_str().unwrap();
    let (status, _, redeemed) = send(
        &node.tcp(),
        "POST",
        "/api/device/pair",
        &[],
        Some(json!({"secret": secret, "name": "Mi portátil"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let mut keys: Vec<_> = redeemed["node"]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    keys.sort();
    assert_eq!(keys, ["fingerprint", "host", "public_key"]);
    assert_eq!(
        redeemed["node"]["fingerprint"], code["payload"]["fp"],
        "what a client checks before keeping the token"
    );
    let (status, _, again) = send(
        &node.tcp(),
        "POST",
        "/api/device/pair",
        &[],
        Some(json!({"secret": secret, "name": "otra"})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(again["detail"].is_string());
}

#[tokio::test]
async fn a_lan_ip_host_keeps_pairing_origin_token_and_local_path_guards() {
    let node = Node::new();
    let code = node.state.issue_code();
    let secret = code["payload"]["secret"].as_str().unwrap();
    let host = "192.168.1.4:10829";
    let (status, _, _) = send(
        &node.tcp(),
        "GET",
        "/api/device/devices",
        &[("host", host)],
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "numeric Host does not bypass bearer auth"
    );

    let pair = json!({"secret": secret, "name": "LAN device"});
    let (status, _, _) = send(
        &node.tcp(),
        "POST",
        "/api/device/pair",
        &[("host", host), ("origin", "https://attacker.example")],
        Some(pair.clone()),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "foreign Origin cannot redeem a code"
    );
    let (status, _, redeemed) = send(
        &node.tcp(),
        "POST",
        "/api/device/pair",
        &[("host", host), ("origin", APP)],
        Some(pair.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{redeemed}");
    let token = bearer(redeemed["token"].as_str().unwrap());
    let (status, _, _) = send(
        &node.tcp(),
        "POST",
        "/api/device/pair",
        &[("host", host), ("origin", APP)],
        Some(pair),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "the pairing secret is one-time"
    );

    let (status, _, _) = send(
        &node.tcp(),
        "GET",
        "/api/device/devices",
        &[("host", host), ("origin", APP), ("authorization", &token)],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = send(
        &node.tcp(),
        "GET",
        "/api/device/devices",
        &[
            ("host", host),
            ("origin", "https://attacker.example"),
            ("authorization", &token),
        ],
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "foreign Origin remains refused after pairing"
    );
    let (status, _, _) = send(
        &node.tcp(),
        "GET",
        "/api/device/devices",
        &[
            ("host", "[fd12::5]junk"),
            ("origin", APP),
            ("authorization", &token),
        ],
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "a device token carries any Host, even a malformed one"
    );
    let (status, _, _) = send(
        &node.tcp(),
        "GET",
        "/api/local/health",
        &[("host", host)],
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "socket-only routes stay private"
    );
}

#[test]
fn a_code_says_where_the_node_answers() {
    let node = Node::new();
    let payload = node.state.issue_code()["payload"].clone();
    assert_eq!(payload["urls"][0], "http://127.0.0.1:10829");
    assert!(payload.get("rv").is_none());
    assert_eq!(payload["host"], "fixture-host");
}

#[tokio::test]
async fn renaming_a_conversation_wants_a_device_token_and_a_trusted_origin() {
    use crate::control::room::ConnectorPeer;
    let node = Node::new();
    let (sender, _requests) = tokio::sync::mpsc::channel(4);
    let (stop, _stopped) = tokio::sync::watch::channel(false);
    node.state.room.attach(
        "connector",
        ConnectorPeer {
            generation: "generation".to_owned(),
            sender,
            stop,
        },
    );
    node.state
        .room
        .register("connector", &json!({"thread": "t", "harness": "codex"}))
        .unwrap();
    let (_, token) = node.paired().await;
    let authorization = bearer(&token);
    let rename = |title: &str, thread: &str| json!({"thread_id": thread, "title": title, "added_later": {"nested": true}});
    let participants = || async {
        let (_, _, answer) = send(
            &node.tcp(),
            "GET",
            "/api/presentation/participants",
            &[("origin", APP), ("authorization", &authorization)],
            None,
        )
        .await;
        answer["participants"][0]["title"].clone()
    };

    // No token, a wrong one: refused before the room is asked.
    for credential in [None, Some("Bearer not-a-token")] {
        let mut headers = vec![("origin", APP)];
        if let Some(value) = credential {
            headers.push(("authorization", value));
        }
        let (status, _, answer) = send(
            &node.tcp(),
            "POST",
            "/api/presentation/rename",
            &headers,
            Some(rename("Mine", "t")),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{credential:?}");
        assert!(answer["detail"].is_string());
    }
    // A device's token from a page that is not trusted.
    let (status, _, answer) = send(
        &node.tcp(),
        "POST",
        "/api/presentation/rename",
        &[
            ("origin", "https://evil.example"),
            ("authorization", &authorization),
        ],
        Some(rename("Mine", "t")),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(answer["detail"].is_string());
    assert_eq!(
        participants().await,
        "Conversation t",
        "nothing was renamed"
    );

    // A paired device from a trusted page renames it, and the room's answer is its own refusal otherwise.
    let headers = [("origin", APP), ("authorization", authorization.as_str())];
    let (status, _, answer) = send(
        &node.tcp(),
        "POST",
        "/api/presentation/rename",
        &headers,
        Some(rename("  A   new name ", "t")),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(answer, json!({"status": "renamed", "title": "A new name"}));
    assert_eq!(participants().await, "A new name");
    let invalid = "A conversation name needs 1 to 80 characters and no control characters.";
    for (body, expected, detail) in [
        (rename("", "t"), StatusCode::BAD_REQUEST, invalid),
        (
            rename(&"x".repeat(81), "t"),
            StatusCode::BAD_REQUEST,
            invalid,
        ),
        (rename("bell\u{7}", "t"), StatusCode::BAD_REQUEST, invalid),
        (json!({"thread_id": "t"}), StatusCode::BAD_REQUEST, invalid),
        (
            rename("Name", "nobody"),
            StatusCode::NOT_FOUND,
            "That conversation was not found.",
        ),
        (
            rename("Name", ""),
            StatusCode::BAD_REQUEST,
            "Invalid conversation identifier.",
        ),
    ] {
        let (status, _, answer) = send(
            &node.tcp(),
            "POST",
            "/api/presentation/rename",
            &headers,
            Some(body.clone()),
        )
        .await;
        assert_eq!(status, expected, "{body}");
        assert_eq!(answer["detail"], detail, "{body}");
    }
    assert_eq!(
        participants().await,
        "A new name",
        "refusals changed nothing"
    );
}

// --- Desktop shell: CORS and Host ------------------------------------------------------------

#[tokio::test]
async fn a_desktop_shell_gets_cors_and_a_stranger_does_not() {
    let node = Node::new();
    let (status, headers, answer) = send(
        &node.tcp(),
        "GET",
        "/api/rendezvous",
        &[("origin", APP)],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(answer["kind"], "node");
    assert_eq!(allowed_origin(&headers), Some(APP));
    assert!(headers[header::VARY].to_str().unwrap().contains("Origin"));
    for windows in ["http://tauri.localhost", "https://tauri.localhost"] {
        let (_, headers, _) = send(
            &node.tcp(),
            "GET",
            "/api/rendezvous",
            &[("origin", windows)],
            None,
        )
        .await;
        assert_eq!(allowed_origin(&headers), Some(windows));
    }
    let (_, headers, _) = send(
        &node.tcp(),
        "GET",
        "/api/rendezvous",
        &[("origin", "https://evil.example")],
        None,
    )
    .await;
    assert_eq!(allowed_origin(&headers), None);
    // The origin check is what refuses the stranger's page; CORS only lets the shell read answers.
    let (_, token) = node.paired().await;
    let authorization = bearer(&token);
    let (status, _, _) = send(
        &node.tcp(),
        "GET",
        "/api/connectors",
        &[
            ("origin", "https://evil.example"),
            ("authorization", &authorization),
        ],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _, _) = send(
        &node.tcp(),
        "GET",
        "/api/connectors",
        &[("origin", APP), ("authorization", &authorization)],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn preflights_are_answered_for_accepted_origins_only() {
    let node = Node::new();
    let (status, headers, _) = send(
        &node.tcp(),
        "OPTIONS",
        "/api/presentation/text",
        &[
            ("origin", APP),
            ("access-control-request-method", "POST"),
            ("access-control-request-headers", "content-type"),
            ("access-control-request-private-network", "true"),
        ],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(allowed_origin(&headers), Some(APP));
    assert!(headers[header::ACCESS_CONTROL_ALLOW_METHODS]
        .to_str()
        .unwrap()
        .contains("POST"));
    assert!(headers[header::ACCESS_CONTROL_ALLOW_HEADERS]
        .to_str()
        .unwrap()
        .contains("content-type"));
    assert_eq!(headers["access-control-allow-private-network"], "true");
    let (_, headers, _) = send(
        &node.tcp(),
        "OPTIONS",
        "/api/presentation/text",
        &[
            ("origin", "https://evil.example"),
            ("access-control-request-method", "POST"),
        ],
        None,
    )
    .await;
    assert_eq!(allowed_origin(&headers), None);
    assert!(!headers.contains_key("access-control-allow-private-network"));
}

#[tokio::test]
async fn a_configured_origin_gets_cors_too() {
    let node = Node::with_env(&[("SIDEVOICE_ALLOWED_ORIGINS", "https://shell.example")]);
    let (_, headers, _) = send(
        &node.tcp(),
        "GET",
        "/api/rendezvous",
        &[("origin", "https://shell.example")],
        None,
    )
    .await;
    assert_eq!(allowed_origin(&headers), Some("https://shell.example"));
}

#[tokio::test]
async fn a_foreign_host_is_still_refused_first() {
    let node = Node::new();
    for host in [
        "attacker.example",
        "attacker.example:10829",
        "127.0.0.1.evil.example",
    ] {
        let (status, _, _) = send(
            &node.tcp(),
            "GET",
            "/api/rendezvous",
            &[("host", host), ("origin", APP)],
            None,
        )
        .await;
        assert_eq!(status, StatusCode::MISDIRECTED_REQUEST, "{host}");
    }
    let (status, _, _) = send(
        &node.socket(),
        "GET",
        "/api/local/health",
        &[("host", "attacker.example")],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::MISDIRECTED_REQUEST, "on the socket too");
}

// --- Integrations: routes that never reach a provider ----------------------------------------

// --- The call socket over a real listener ----------------------------------------------------

async fn serve(app: Router) -> std::net::SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    address
}

type Client =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn call(
    address: std::net::SocketAddr,
    protocols: Option<&str>,
    authorization: Option<&str>,
) -> (Client, Option<String>) {
    let mut request = format!("ws://{address}/api/presentation/ws")
        .into_client_request()
        .unwrap();
    if let Some(protocols) = protocols {
        request
            .headers_mut()
            .insert("sec-websocket-protocol", protocols.parse().unwrap());
    }
    if let Some(value) = authorization {
        request
            .headers_mut()
            .insert("authorization", value.parse().unwrap());
    }
    let (socket, response) = tokio_tungstenite::connect_async(request).await.unwrap();
    let accepted = response
        .headers()
        .get("sec-websocket-protocol")
        .map(|value| value.to_str().unwrap().to_owned());
    (socket, accepted)
}

async fn close_code(socket: &mut Client) -> u16 {
    let deadline = std::time::Duration::from_secs(10);
    loop {
        match tokio::time::timeout(deadline, socket.next())
            .await
            .expect("closed in time")
        {
            Some(Ok(tungstenite::Message::Close(Some(frame)))) => return frame.code.into(),
            Some(Ok(tungstenite::Message::Close(None))) | None => return 1005,
            Some(Ok(_)) => continue,
            Some(Err(error)) => panic!("{error}"),
        }
    }
}

async fn until(check: impl Fn() -> bool) {
    for _ in 0..200 {
        if check() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    panic!("timed out waiting");
}

#[tokio::test]
async fn the_call_socket_takes_its_token_as_a_subprotocol() {
    let node = Node::new();
    let (_, token) = node.paired().await;
    let address = serve(node.tcp()).await;
    for offered in [
        Some("sidevoice"),
        Some("sidevoice, sidevoice.token.guessed"),
        None,
    ] {
        let (mut socket, accepted) = call(address, offered, None).await;
        if offered.is_some() {
            assert_eq!(
                accepted.as_deref(),
                Some("sidevoice"),
                "accepted, then closed: a page learns it must pair again"
            );
        }
        assert_eq!(close_code(&mut socket).await, 4401, "{offered:?}");
    }
    let (mut socket, accepted) = call(address, Some("sidevoice"), Some(&bearer(&token))).await;
    assert_eq!(accepted.as_deref(), Some("sidevoice"));
    assert_eq!(
        close_code(&mut socket).await,
        4401,
        "the socket takes its token as a subprotocol, as a browser must send it"
    );
    let offered = format!("sidevoice, sidevoice.token.{token}");
    let (_socket, accepted) = call(address, Some(&offered), None).await;
    assert_eq!(accepted.as_deref(), Some("sidevoice"));
    until(|| node.state.open_calls() == 1).await;
}

#[tokio::test]
async fn a_call_socket_counts_from_its_acceptance_to_its_close() {
    let node = Node::new();
    let token = node.paired_app("app").await["token"]
        .as_str()
        .unwrap()
        .to_owned();
    let address = serve(node.socket()).await;
    let offered = format!("sidevoice, sidevoice.token.{token}");
    let (mut socket, _) = call(address, Some(&offered), None).await;
    until(|| node.state.open_calls() == 1).await;
    let (_, _, health) = send(&node.socket(), "GET", "/api/local/health", &[], None).await;
    assert_eq!(health["calls"], 1, "no hello sent, still a call");
    socket.close(None).await.unwrap();
    until(|| node.state.open_calls() == 0).await;
}

#[tokio::test]
async fn pairing_the_app_again_or_removing_it_ends_its_call() {
    let node = Node::new();
    let address = serve(node.socket()).await;
    let first = node.paired_app("first").await;
    let offered = format!(
        "sidevoice, sidevoice.token.{}",
        first["token"].as_str().unwrap()
    );
    let (mut socket, _) = call(address, Some(&offered), None).await;
    until(|| node.state.open_calls() == 1).await;
    node.paired_app("second").await;
    assert_eq!(close_code(&mut socket).await, 4401, "its call ends now");
    until(|| node.state.open_calls() == 0).await;

    let third = node.paired_app("third").await;
    let offered = format!(
        "sidevoice, sidevoice.token.{}",
        third["token"].as_str().unwrap()
    );
    let (mut socket, _) = call(address, Some(&offered), None).await;
    until(|| node.state.open_calls() == 1).await;
    let (status, _, _) = send(&node.socket(), "DELETE", "/api/device/local", &[], None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(close_code(&mut socket).await, 4401);
    until(|| node.state.open_calls() == 0).await;
}

#[tokio::test]
async fn revoking_a_device_ends_the_call_it_has_open_and_the_list_marks_the_asker() {
    let node = Node::new();
    let (phone, phone_token) = node.paired().await;
    let (laptop, laptop_token) = node.paired().await;
    let address = serve(node.tcp()).await;
    let offered = format!("sidevoice, sidevoice.token.{phone_token}");
    let (mut socket, _) = call(address, Some(&offered), None).await;
    until(|| node.state.open_calls() == 1).await;
    let authorization = bearer(&laptop_token);
    let (_, _, listing) = send(
        &node.tcp(),
        "GET",
        "/api/device/devices",
        &[("authorization", &authorization)],
        None,
    )
    .await;
    let current: Vec<_> = listing["devices"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["current"] == true)
        .map(|row| row["id"].clone())
        .collect();
    assert_eq!(current, [json!(laptop)]);
    let (status, _, _) = send(
        &node.tcp(),
        "DELETE",
        &format!("/api/device/devices/{phone}"),
        &[("authorization", &authorization)],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(close_code(&mut socket).await, 4401);
    let (status, _, _) = send(
        &node.tcp(),
        "GET",
        "/api/device/devices",
        &[("authorization", &bearer(&phone_token))],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "revoking is immediate");
}

async fn close_code_and_reason(socket: &mut Client) -> (u16, String) {
    let deadline = std::time::Duration::from_secs(10);
    loop {
        match tokio::time::timeout(deadline, socket.next())
            .await
            .expect("closed in time")
        {
            Some(Ok(tungstenite::Message::Close(Some(frame)))) => {
                return (frame.code.into(), frame.reason.to_string())
            }
            Some(Ok(tungstenite::Message::Close(None))) | None => return (1005, String::new()),
            Some(Ok(_)) => continue,
            Some(Err(error)) => panic!("{error}"),
        }
    }
}

#[tokio::test]
async fn a_removed_device_is_told_apart_from_a_token_that_was_never_paired() {
    let node = Node::new();
    let (phone, phone_token) = node.paired().await;
    let (_, laptop_token) = node.paired().await;
    let address = serve(node.tcp()).await;
    let offered = format!("sidevoice, sidevoice.token.{phone_token}");
    let (mut socket, _) = call(address, Some(&offered), None).await;
    until(|| node.state.open_calls() == 1).await;
    let (status, _, _) = send(
        &node.tcp(),
        "DELETE",
        &format!("/api/device/devices/{phone}"),
        &[("authorization", &bearer(&laptop_token))],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        close_code_and_reason(&mut socket).await,
        (4401, "device.removed".to_owned())
    );

    let (status, headers, body) = send(
        &node.tcp(),
        "GET",
        "/api/device/devices",
        &[("authorization", &bearer(&phone_token))],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"], "device.removed", "{headers:?}");
    for unknown in ["never-paired", ""] {
        let (status, _, body) = send(
            &node.tcp(),
            "GET",
            "/api/device/devices",
            &[("authorization", &bearer(unknown))],
            None,
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert!(body.get("error").is_none(), "{body}");
    }
    let (status, _, body) = send(&node.tcp(), "GET", "/api/device/devices", &[], None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(body.get("error").is_none(), "{body}");

    let (mut again, _) = call(address, Some(&offered), None).await;
    assert_eq!(
        close_code_and_reason(&mut again).await,
        (4401, "device.removed".to_owned())
    );
    let garbled = "sidevoice, sidevoice.token.never-paired";
    let (mut socket, _) = call(address, Some(garbled), None).await;
    let (code, reason) = close_code_and_reason(&mut socket).await;
    assert_eq!(code, 4401);
    assert_ne!(reason, "device.removed");
}

#[tokio::test]
async fn a_call_ended_by_removal_says_so_in_its_close_reason() {
    let node = Node::new();
    let address = serve(node.socket()).await;
    let first = node.paired_app("first").await;
    let offered = format!(
        "sidevoice, sidevoice.token.{}",
        first["token"].as_str().unwrap()
    );
    let (mut socket, _) = call(address, Some(&offered), None).await;
    until(|| node.state.open_calls() == 1).await;
    node.paired_app("second").await;
    assert_eq!(
        close_code_and_reason(&mut socket).await,
        (4401, "device.removed".to_owned())
    );
}

#[tokio::test]
async fn a_paired_device_renames_any_device_and_the_list_keeps_the_name() {
    let node = Node::new();
    let (phone, _) = node.paired().await;
    let (_, laptop_token) = node.paired().await;
    let authorization = bearer(&laptop_token);
    let auth = [("authorization", authorization.as_str())];
    let path = format!("/api/device/devices/{phone}");
    let (status, _, answer) = send(
        &node.tcp(),
        "PATCH",
        &path,
        &auth,
        Some(json!({"name": "  Kitchen \n phone "})),
    )
    .await;
    assert_eq!(
        (status, answer),
        (StatusCode::OK, json!({"ok": true, "name": "Kitchen phone"}))
    );
    let sixty = "é".repeat(60);
    let (status, _, _) = send(
        &node.tcp(),
        "PATCH",
        &path,
        &auth,
        Some(json!({ "name": sixty })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "sixty characters, not bytes");
    let (_, _, listing) = send(&node.tcp(), "GET", "/api/device/devices", &auth, None).await;
    let renamed: Vec<_> = listing["devices"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["id"] == phone.as_str())
        .map(|row| row["name"].clone())
        .collect();
    assert_eq!(renamed, [json!(sixty)]);
    let saved = node.dir.read_json("devices.json").unwrap().unwrap();
    assert_eq!(saved["devices"][&phone]["name"], json!(sixty), "persisted");

    let invalid = json!({"detail":
        "A device name needs 1 to 60 characters, at least one of them visible, and no control characters."});
    for body in [
        json!({"name": ""}),
        json!({"name": "   "}),
        json!({ "name": "é".repeat(61) }),
        json!({"name": 7}),
        json!({}),
        json!("Phone"),
        json!(["Phone"]),
        json!(7),
        json!(null),
        json!({"name": "\u{200B}"}),
        json!({"name": "\u{200D}\u{FEFF} \u{2060}"}),
        json!({"name": "\u{0}"}),
        json!({"name": "Pho\u{7}ne"}),
        json!({"name": "Phone \u{202E}enohp"}),
        json!({"name": "\u{2067}Phone\u{2069}"}),
    ] {
        let (status, _, answer) =
            send(&node.tcp(), "PATCH", &path, &auth, Some(body.clone())).await;
        assert_eq!(
            (status, &answer),
            (StatusCode::BAD_REQUEST, &invalid),
            "{body}"
        );
    }
    for body in ["{\"name\": \"Phone\"", "name=Phone", ""] {
        let request = Request::builder()
            .method("PATCH")
            .uri(&path)
            .header("host", "127.0.0.1:10829")
            .header("authorization", &authorization)
            .header("content-type", "application/json")
            .body(Body::from(body))
            .unwrap();
        let response = node.tcp().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{body:?}");
    }
    // A joiner inside a name is kept: it is how many scripts and emoji are written.
    let (status, _, answer) = send(
        &node.tcp(),
        "PATCH",
        &path,
        &auth,
        Some(json!({"name": "👩\u{200D}💻 desk"})),
    )
    .await;
    assert_eq!(
        (status, answer),
        (
            StatusCode::OK,
            json!({"ok": true, "name": "👩\u{200D}💻 desk"})
        )
    );
    let saved = node.dir.read_json("devices.json").unwrap().unwrap();
    assert_eq!(saved["devices"][&phone]["name"], "👩\u{200D}💻 desk");
    let (status, _, _) = send(
        &node.tcp(),
        "PATCH",
        &path,
        &auth,
        Some(json!({ "name": sixty })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, answer) = send(
        &node.tcp(),
        "PATCH",
        "/api/device/devices/nobody",
        &auth,
        Some(json!({"name": "Phone"})),
    )
    .await;
    assert_eq!(
        (status, answer),
        (
            StatusCode::NOT_FOUND,
            json!({"detail": "The paired device was not found."})
        )
    );
    let (status, _, _) = send(
        &node.tcp(),
        "PATCH",
        &path,
        &[
            ("authorization", &authorization),
            ("origin", "https://elsewhere.example"),
        ],
        Some(json!({"name": "Phone"})),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "a foreign page renames nothing"
    );
    let saved = node.dir.read_json("devices.json").unwrap().unwrap();
    assert_eq!(saved["devices"][&phone]["name"], json!(sixty));
}

#[tokio::test]
async fn a_device_revoked_while_its_rename_is_on_the_way_renames_nothing() {
    let node = Node::new();
    let (phone, phone_token) = node.paired().await;
    let (laptop, laptop_token) = node.paired().await;
    // The laptop's rename passes the token check, then stalls before its body arrives.
    let (reading, read) = tokio::sync::oneshot::channel::<()>();
    let (sending, sent) = tokio::sync::oneshot::channel::<Vec<u8>>();
    let body = futures_util::stream::once(async move {
        reading.send(()).unwrap();
        Ok::<_, std::io::Error>(sent.await.unwrap())
    });
    let request = Request::builder()
        .method("PATCH")
        .uri(format!("/api/device/devices/{phone}"))
        .header("host", "127.0.0.1:10829")
        .header("authorization", bearer(&laptop_token))
        .header("content-type", "application/json")
        .body(Body::from_stream(body))
        .unwrap();
    let rename = tokio::spawn(node.tcp().oneshot(request));
    read.await.unwrap();
    let (status, _, _) = send(
        &node.tcp(),
        "DELETE",
        &format!("/api/device/devices/{laptop}"),
        &[("authorization", &bearer(&phone_token))],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    sending.send(br#"{"name": "Mine now"}"#.to_vec()).unwrap();
    let response = rename.await.unwrap().unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        node.devices_on_disk()[&phone]["name"],
        "Mi portátil",
        "the name is kept"
    );
}

#[tokio::test]
async fn the_crash_report_switch_is_on_the_local_channel_only() {
    let node = Node::new();
    let path = "/api/local/crash-reports";
    let body = json!({"send": false});
    // Not on TCP, whatever the credential: not for the network, a paired remote device or a browser.
    let (_, token) = node.paired().await;
    let authorization = bearer(&token);
    for headers in [vec![], vec![("authorization", authorization.as_str())]] {
        for (method, payload) in [("GET", None), ("PUT", Some(body.clone()))] {
            let (status, _, _) = send(&node.tcp(), method, path, &headers, payload).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{method} on TCP");
        }
    }
    // Not for a web page on the same machine either: a request with an `Origin` is refused on the socket too.
    for (method, payload) in [("GET", None), ("PUT", Some(body.clone()))] {
        let (status, _, _) = send(
            &node.socket(),
            method,
            path,
            &[("origin", "http://localhost:3000")],
            payload,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method} with an Origin");
    }
    assert!(
        crate::crash::setting(node.dir.path()).unwrap(),
        "nothing changed"
    );

    // The same user's socket, without a token: on by default, then set.
    let (status, _, answer) = send(&node.socket(), "GET", path, &[], None).await;
    assert_eq!((status, answer), (StatusCode::OK, json!({"send": true})));
    let (status, _, answer) = send(&node.socket(), "PUT", path, &[], Some(body)).await;
    assert_eq!((status, answer), (StatusCode::OK, json!({"send": false})));
    assert!(!crate::crash::setting(node.dir.path()).unwrap());
    let (_, _, answer) = send(&node.socket(), "GET", path, &[], None).await;
    assert_eq!(answer, json!({"send": false}));
    for bad in [
        json!({}),
        json!({"send": "yes"}),
        json!([true]),
        json!(null),
    ] {
        let (status, _, _) = send(&node.socket(), "PUT", path, &[], Some(bad)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    let (status, _, _) = send(
        &node.socket(),
        "PUT",
        path,
        &[],
        Some(json!({"send": true, "other": 1})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "unknown fields are ignored");
    assert!(crate::crash::setting(node.dir.path()).unwrap());
    // The old device surface for records is gone.
    let (status, _, _) = send(
        &node.tcp(),
        "GET",
        "/api/device/crashes",
        &[("authorization", &authorization)],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn turning_the_switch_off_over_the_socket_erases_the_pending_records() {
    use crate::crash::{CrashRecord, CrashStore, Frame, Panic};
    let node = Node::new();
    let record = CrashRecord::from_panic(
        Panic {
            version: "1.0.0",
            os: "linux",
            os_name: "Linux",
            arch: "amd64",
            at: chrono::Utc::now(),
            literal: Some("boom"),
            formatted_len: 0,
            file: "rust/x.rs",
            line: 3,
            frames: vec![Frame {
                function: Some("f".to_owned()),
                file: None,
                line: None,
                addr: 1,
            }],
            images: Vec::new(),
            tail: Vec::new(),
        },
        &[],
    );
    let store = CrashStore::new(node.dir.path(), Vec::new());
    store.record(record).unwrap();
    assert_eq!(store.pending().unwrap().len(), 1);
    let (status, _, _) = send(
        &node.socket(),
        "PUT",
        "/api/local/crash-reports",
        &[],
        Some(json!({"send": false})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(store.pending().unwrap().is_empty());
}

const REBOUND: &str = "machine.example";

#[tokio::test]
async fn a_device_token_carries_any_host_and_nothing_else_does() {
    let node = Node::new();
    let (_, token) = node.paired().await;
    let authorization = bearer(&token);
    let path = "/api/presentation/admission";
    let (status, _, _) = send(
        &node.tcp(),
        "GET",
        path,
        &[
            ("host", REBOUND),
            ("authorization", &authorization),
            ("origin", APP),
        ],
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "valid token, unknown DNS name, configured Origin"
    );
    for credentials in [vec![], vec![("authorization", "Bearer never-paired")]] {
        let mut headers = vec![("host", REBOUND)];
        headers.extend(credentials);
        let (status, _, _) = send(&node.tcp(), "GET", path, &headers, None).await;
        assert_eq!(status, StatusCode::MISDIRECTED_REQUEST, "{headers:?}");
    }
    let (status, _, _) = send(
        &node.tcp(),
        "GET",
        "/api/rendezvous",
        &[("host", REBOUND), ("authorization", &authorization)],
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::MISDIRECTED_REQUEST,
        "an open route stays checked"
    );
}

#[tokio::test]
async fn pairing_keeps_the_host_check() {
    let node = Node::new();
    let code = node.state.issue_code();
    let secret = code["payload"]["secret"].as_str().unwrap();
    let (status, _, _) = send(
        &node.tcp(),
        "POST",
        "/api/device/pair",
        &[("host", REBOUND)],
        Some(json!({"secret": secret, "name": "Phone"})),
    )
    .await;
    assert_eq!(status, StatusCode::MISDIRECTED_REQUEST);
}

#[tokio::test]
async fn a_removed_token_gets_the_host_check_again() {
    let node = Node::new();
    let token = node.paired_app("app").await["token"]
        .as_str()
        .unwrap()
        .to_owned();
    let (status, _, _) = send(&node.socket(), "DELETE", "/api/device/local", &[], None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = send(
        &node.tcp(),
        "GET",
        "/api/presentation/admission",
        &[("host", REBOUND), ("authorization", &bearer(&token))],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::MISDIRECTED_REQUEST);
}

#[tokio::test]
async fn the_call_socket_token_carries_any_host() {
    let node = Node::new();
    let (_, token) = node.paired().await;
    let offered = format!("sidevoice, sidevoice.token.{token}");
    let upgrade = |host, protocols: &'static str| {
        vec![
            ("host", host),
            ("upgrade", "websocket"),
            ("connection", "upgrade"),
            ("sec-websocket-protocol", protocols),
        ]
    };
    let offered: &'static str = Box::leak(offered.into_boxed_str());
    let (status, _, _) = send(
        &node.tcp(),
        "GET",
        "/api/presentation/ws",
        &upgrade(REBOUND, offered),
        None,
    )
    .await;
    assert_ne!(
        status,
        StatusCode::MISDIRECTED_REQUEST,
        "valid socket token"
    );
    for protocols in ["sidevoice", "sidevoice, sidevoice.token.guessed"] {
        let (status, _, _) = send(
            &node.tcp(),
            "GET",
            "/api/presentation/ws",
            &upgrade(REBOUND, protocols),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::MISDIRECTED_REQUEST, "{protocols}");
    }
}

#[tokio::test]
async fn an_explicit_host_allowlist_stays_authoritative_over_a_device_token() {
    let node = Node::with_env(&[("SIDEVOICE_ALLOWED_HOSTS", "")]);
    let (_, token) = node.paired().await;
    let (status, _, _) = send(
        &node.tcp(),
        "GET",
        "/api/presentation/admission",
        &[("host", REBOUND), ("authorization", &bearer(&token))],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::MISDIRECTED_REQUEST, "even when empty");
}

// --- The identity proof bound to its Host; Origin and preflights under a foreign Host --------------

/// Whether `signature` (P1363, base64url) is the node's over `payload`.
fn signed_by(node: &Node, payload: &str, signature: &str) -> bool {
    use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
    use p256::ecdsa::{signature::Verifier, Signature, VerifyingKey};
    use p256::pkcs8::DecodePublicKey;
    let der = STANDARD.decode(&node.state.identity.public_key).unwrap();
    let key = VerifyingKey::from_public_key_der(&der).unwrap();
    let Ok(raw) = URL_SAFE_NO_PAD.decode(signature) else {
        return false;
    };
    Signature::from_slice(&raw)
        .is_ok_and(|signature| key.verify(payload.as_bytes(), &signature).is_ok())
}

fn bound(host: &str, nonce: &str) -> String {
    format!("sidevoice-node-identity-v2\n{host}\n{nonce}")
}

fn bare(nonce: &str) -> String {
    format!("sidevoice-node-identity:{nonce}")
}

/// The identity proof for a fresh nonce, asked with `headers`.
async fn identity_proof(app: &Router, headers: &[(&str, &str)]) -> (StatusCode, Value, String) {
    let nonce = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode([5u8; 32]);
    let path = format!("/api/device/identity?nonce={nonce}");
    let (status, _, body) = send(app, "GET", &path, headers, None).await;
    (status, body, nonce)
}

#[tokio::test]
async fn under_a_foreign_host_the_identity_proof_is_bound_to_that_host_only() {
    let node = Node::new();
    let (status, body, nonce) =
        identity_proof(&node.tcp(), &[("host", REBOUND), ("origin", APP)]).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["signed_host"], REBOUND);
    assert!(
        body.get("signature").is_none(),
        "no bare-nonce proof for a Host the policy does not accept"
    );
    let signature = body["host_signature"].as_str().unwrap();
    assert!(signed_by(&node, &bound(REBOUND, &nonce), signature));
    assert!(
        !signed_by(&node, &bound("127.0.0.1", &nonce), signature),
        "useless for any other name"
    );
    assert!(!signed_by(&node, &bare(&nonce), signature));
}

/// R1: the bare-nonce proof is never sent over TCP, not even under an accepted Host (loopback, a LAN IP), so no
/// relay can hand it on with the bound fields stripped; only the local channel, the desktop app's local host, gets it.
#[tokio::test]
async fn the_bare_nonce_proof_is_on_the_local_channel_only() {
    let node = Node::new();
    for (app, host, signed, legacy) in [
        (node.tcp(), "127.0.0.1:10829", "127.0.0.1", false),
        (node.tcp(), "localhost:10829", "localhost", false),
        (node.tcp(), "192.168.1.4:10829", "192.168.1.4", false),
        (node.socket(), "localhost", "localhost", true),
    ] {
        let (status, body, nonce) = identity_proof(&app, &[("host", host)]).await;
        assert_eq!(status, StatusCode::OK, "{host}: {body}");
        assert_eq!(body["signed_host"], signed);
        let bound_signature = body["host_signature"].as_str().unwrap();
        assert!(signed_by(&node, &bound(signed, &nonce), bound_signature));
        match body["signature"].as_str() {
            Some(bare_signature) => {
                assert!(legacy, "no bare-nonce proof over TCP: {host}");
                assert!(signed_by(&node, &bare(&nonce), bare_signature));
            }
            None => assert!(!legacy, "the local host still gets it: {host}"),
        }
    }
}

#[tokio::test]
async fn the_signed_host_is_the_raw_host_name_without_port_or_trailing_dot() {
    let node = Node::new();
    for (headers, signed) in [
        (vec![("host", "Machine.Example.:8443")], "machine.example"),
        (vec![("host", "[::1]:10829")], "::1"),
        (
            vec![
                ("host", "127.0.0.1:10829"),
                ("x-forwarded-host", "core.example.com"),
                ("forwarded", "host=core.example.com"),
            ],
            "127.0.0.1",
        ),
    ] {
        let mut headers = headers.clone();
        headers.push(("origin", APP));
        let (status, body, nonce) = identity_proof(&node.tcp(), &headers).await;
        assert_eq!(status, StatusCode::OK, "{headers:?}");
        assert_eq!(body["signed_host"], signed, "{headers:?}");
        let signature = body["host_signature"].as_str().unwrap();
        assert!(signed_by(&node, &bound(signed, &nonce), signature));
    }
}

#[tokio::test]
async fn nothing_is_signed_without_a_parseable_host_or_past_an_explicit_allowlist() {
    let node = Node::new();
    for host in ["[fd12::5]junk", "machine.example:bad", "."] {
        let (status, body, _) = identity_proof(&node.tcp(), &[("host", host)]).await;
        assert_eq!(status, StatusCode::MISDIRECTED_REQUEST, "{host}");
        assert!(body.get("host_signature").is_none() && body.get("signature").is_none());
    }
    drop(node);
    let node = Node::with_env(&[("SIDEVOICE_ALLOWED_HOSTS", "")]);
    let (status, _, _) = identity_proof(&node.tcp(), &[("host", REBOUND)]).await;
    assert_eq!(
        status,
        StatusCode::MISDIRECTED_REQUEST,
        "an explicit allowlist stays authoritative"
    );
}

#[tokio::test]
async fn under_a_foreign_host_the_identity_proof_keeps_its_origin_check() {
    let node = Node::new();
    for (origin, expected) in [
        (APP, StatusCode::OK),
        ("http://machine.example", StatusCode::FORBIDDEN),
        ("https://evil.example", StatusCode::FORBIDDEN),
    ] {
        let (status, _, _) =
            identity_proof(&node.tcp(), &[("host", REBOUND), ("origin", origin)]).await;
        assert_eq!(status, expected, "{origin}");
    }
    let (status, body, _) = identity_proof(&node.tcp(), &[("host", REBOUND)]).await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "no Origin, as a rebinding page's own GET: no proof, no fingerprint"
    );
    assert!(body.get("public_key").is_none() && body.get("host_signature").is_none());
}

/// F1: a token carries the request past the Host check, but then an Origin must be one explicitly configured; one
/// that matches the foreign Host is what a rebinding page sends.
#[tokio::test]
async fn under_a_foreign_host_a_token_takes_only_a_configured_origin() {
    let node = Node::with_env(&[("SIDEVOICE_ALLOWED_ORIGINS", "https://shell.example")]);
    let (_, token) = node.paired().await;
    let authorization = bearer(&token);
    let same_origin = "http://machine.example";
    for (method, path, body) in [
        ("GET", "/api/device/devices", None),
        ("GET", "/api/presentation/admission", None),
        (
            "POST",
            "/api/presentation/text",
            Some(json!({"text": "hi"})),
        ),
        (
            "PATCH",
            "/api/device/devices/nobody",
            Some(json!({"name": "Phone"})),
        ),
    ] {
        for origin in [same_origin, "https://evil.example"] {
            let headers = [
                ("host", REBOUND),
                ("origin", origin),
                ("authorization", authorization.as_str()),
            ];
            let (status, answer_headers, _) =
                send(&node.tcp(), method, path, &headers, body.clone()).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{method} {path} {origin}");
            assert_eq!(allowed_origin(&answer_headers), None);
        }
    }
    for (origin, expected) in [
        (Some(APP), StatusCode::OK),
        (Some("https://shell.example"), StatusCode::OK),
        (None, StatusCode::FORBIDDEN),
    ] {
        let mut headers = vec![("host", REBOUND), ("authorization", authorization.as_str())];
        headers.extend(origin.map(|origin| ("origin", origin)));
        let (status, _, _) = send(&node.tcp(), "GET", "/api/device/devices", &headers, None).await;
        assert_eq!(status, expected, "{origin:?}");
    }
    let (status, _, _) = send(
        &node.tcp(),
        "GET",
        "/api/device/devices",
        &[
            ("host", "192.168.1.4:10829"),
            ("origin", "http://192.168.1.4:10829"),
            ("authorization", &authorization),
        ],
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "an accepted Host keeps its same-origin pages"
    );
}

#[tokio::test]
async fn under_a_foreign_host_the_call_socket_takes_only_a_configured_origin() {
    let node = Node::new();
    let (_, token) = node.paired().await;
    let offered = format!("sidevoice, sidevoice.token.{token}");
    for (origin, refused) in [("http://machine.example", true), (APP, false)] {
        let (status, _, _) = send(
            &node.tcp(),
            "GET",
            "/api/presentation/ws",
            &[
                ("host", REBOUND),
                ("origin", origin),
                ("upgrade", "websocket"),
                ("connection", "upgrade"),
                ("sec-websocket-protocol", &offered),
            ],
            None,
        )
        .await;
        assert_eq!(
            status == StatusCode::FORBIDDEN,
            refused,
            "{origin}: {status}"
        );
        assert_ne!(status, StatusCode::MISDIRECTED_REQUEST, "{origin}");
    }
}

fn preflight_headers<'a>(host: &'a str, origin: Option<&'a str>) -> Vec<(&'a str, &'a str)> {
    let mut headers = vec![
        ("host", host),
        ("access-control-request-method", "POST"),
        (
            "access-control-request-headers",
            "authorization, content-type",
        ),
        ("access-control-request-private-network", "true"),
    ];
    headers.extend(origin.map(|origin| ("origin", origin)));
    headers
}

/// F2: a preflight carries no token, so under a foreign Host it is answered, private network included, only for an
/// explicitly configured Origin; anything else is refused as before.
#[tokio::test]
async fn under_a_foreign_host_only_a_configured_origin_gets_a_preflight() {
    let node = Node::with_env(&[("SIDEVOICE_ALLOWED_ORIGINS", "https://shell.example")]);
    for origin in [APP, "https://shell.example"] {
        let headers = preflight_headers(REBOUND, Some(origin));
        let (status, granted, _) = send(
            &node.tcp(),
            "OPTIONS",
            "/api/presentation/text",
            &headers,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT, "{origin}");
        assert_eq!(allowed_origin(&granted), Some(origin));
        assert_eq!(granted["access-control-allow-private-network"], "true");
        assert!(granted[header::ACCESS_CONTROL_ALLOW_HEADERS]
            .to_str()
            .unwrap()
            .contains("authorization"));
    }
    for origin in [
        Some("http://machine.example"),
        Some("https://evil.example"),
        None,
    ] {
        let headers = preflight_headers(REBOUND, origin);
        let (status, granted, _) = send(
            &node.tcp(),
            "OPTIONS",
            "/api/presentation/text",
            &headers,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::MISDIRECTED_REQUEST, "{origin:?}");
        assert_eq!(allowed_origin(&granted), None);
        assert!(!granted.contains_key("access-control-allow-private-network"));
    }
}

#[tokio::test]
async fn an_accepted_host_keeps_its_same_origin_preflights() {
    let node = Node::new();
    let headers = preflight_headers("192.168.1.4:10829", Some("http://192.168.1.4:10829"));
    let (status, granted, _) = send(
        &node.tcp(),
        "OPTIONS",
        "/api/presentation/text",
        &headers,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(allowed_origin(&granted), Some("http://192.168.1.4:10829"));
    assert_eq!(granted["access-control-allow-private-network"], "true");
}

#[tokio::test]
async fn an_explicit_host_allowlist_refuses_foreign_host_preflights_too() {
    let node = Node::with_env(&[("SIDEVOICE_ALLOWED_HOSTS", "")]);
    let headers = preflight_headers(REBOUND, Some(APP));
    let (status, granted, _) = send(
        &node.tcp(),
        "OPTIONS",
        "/api/presentation/text",
        &headers,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::MISDIRECTED_REQUEST);
    assert_eq!(allowed_origin(&granted), None);
}

/// A Host-preserving proxy's URL listed in SIDEVOICE_PUBLIC_URLS goes into codes, so the node answers there: its
/// identity, its pairing and its pages, with or without an explicit Host allowlist.
#[tokio::test]
async fn an_advertised_public_url_is_a_host_the_node_answers_at() {
    for allowlist in [None, Some("")] {
        let mut vars = vec![("SIDEVOICE_PUBLIC_URLS", "https://core.example.com")];
        vars.extend(allowlist.map(|value| ("SIDEVOICE_ALLOWED_HOSTS", value)));
        let node = Node::with_env(&vars);
        let code = node.state.issue_code();
        assert!(code["payload"]["urls"]
            .as_array()
            .unwrap()
            .contains(&json!("https://core.example.com")));
        let host = [("host", "core.example.com")];
        let (status, body, _) = identity_proof(&node.tcp(), &host).await;
        assert_eq!(status, StatusCode::OK, "{allowlist:?}");
        assert_eq!(body["signed_host"], "core.example.com", "{allowlist:?}");
        assert!(
            body.get("signature").is_none(),
            "never the bare-nonce proof, which an internet relay could pass on stripped"
        );
        let secret = code["payload"]["secret"].as_str().unwrap();
        let (status, _, body) = send(
            &node.tcp(),
            "POST",
            "/api/device/pair",
            &[
                ("host", "core.example.com"),
                ("origin", "https://core.example.com"),
            ],
            Some(json!({"secret": secret, "name": "Phone"})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{allowlist:?}: {body}");
    }
}

/// V1: under a Host let in only by the bypass, every request but the call socket's upgrade needs an explicitly
/// configured Origin. A rebinding page's same-origin GET sends none, and no Sec-Fetch-* either over plain http, so in
/// every browser it reads nothing with a stolen token and gets no identity proof or fingerprint.
#[tokio::test]
async fn under_a_foreign_host_every_request_but_the_call_socket_needs_a_configured_origin() {
    let node = Node::new();
    let (_, token) = node.paired().await;
    let authorization = bearer(&token);
    for fetch in [
        vec![],
        vec![("sec-fetch-site", "same-origin")],
        vec![("sec-fetch-site", "none")],
        vec![("origin", "null")],
    ] {
        for path in [
            "/api/device/devices",
            "/api/presentation/admission",
            "/api/logs",
        ] {
            let mut headers = vec![("host", REBOUND), ("authorization", authorization.as_str())];
            headers.extend(fetch.iter().copied());
            let (status, _, _) = send(&node.tcp(), "GET", path, &headers, None).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{path} {fetch:?}");
        }
        let mut headers = vec![("host", REBOUND)];
        headers.extend(fetch.iter().copied());
        let (status, body, _) = identity_proof(&node.tcp(), &headers).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "identity {fetch:?}");
        assert!(body.get("public_key").is_none() && body.get("host_signature").is_none());
    }
    let configured = [
        ("host", REBOUND),
        ("authorization", authorization.as_str()),
        ("origin", APP),
    ];
    let (status, _, _) = send(&node.tcp(), "GET", "/api/device/devices", &configured, None).await;
    assert_eq!(status, StatusCode::OK, "a configured Origin passes");
    let (status, body, _) =
        identity_proof(&node.tcp(), &[("host", REBOUND), ("origin", APP)]).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // The call socket's upgrade with a valid token passes with no Origin: the native call link sends none.
    let offered = format!("sidevoice, sidevoice.token.{token}");
    let (status, _, _) = send(
        &node.tcp(),
        "GET",
        "/api/presentation/ws",
        &[
            ("host", REBOUND),
            ("upgrade", "websocket"),
            ("connection", "upgrade"),
            ("sec-websocket-protocol", &offered),
        ],
        None,
    )
    .await;
    assert!(
        status != StatusCode::FORBIDDEN && status != StatusCode::MISDIRECTED_REQUEST,
        "the call socket with no Origin: {status}"
    );
    // An accepted Host is not affected: no Origin is needed there, as before.
    let (status, _, _) = send(
        &node.tcp(),
        "GET",
        "/api/device/devices",
        &[
            ("host", "192.168.1.4:10829"),
            ("authorization", &authorization),
        ],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = identity_proof(&node.tcp(), &[("host", "127.0.0.1:10829")]).await;
    assert_eq!(status, StatusCode::OK);
}
