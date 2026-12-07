//! Minimum device trust surface on TCP and the same user's Unix socket.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use axum::middleware;

use axum::Router;
use serde_json::{json, Value};

use crate::control::devices::{DeviceRegistry, NodeIdentity};
use crate::control::room::Room;
use crate::storage::PrivateDir;

mod call;
mod connector_routes;
mod connectors;
mod crash_reports;
mod device_address;
mod drain;
mod guard;
mod limits;
mod logs;
mod node;
mod pairing;
mod presentation;
mod refusal;
mod request;
#[cfg(test)]
mod tests;
mod trust;

pub(crate) use trust::safe_url;

pub struct AppState {
    pub dir: PrivateDir,
    pub room: Arc<Room>,
    pub identity: NodeIdentity,
    registry: Mutex<DeviceRegistry>,
    limits: limits::Limits,
    logs: logs::Logs,
    calls: call::CallRegistry,
    /// Every live call a page may come back to, and the client messages already taken.
    resumable: call::ResumableCalls,
    seen: call::SeenMessages,
    launch_id: String,
    host: String,
    bind_host: String,
    port: u16,
    /// Set by `POST /api/local/shutdown`; the runtime stops as it does on `SIGTERM`.
    shutdown: tokio::sync::Notify,
}

#[derive(Clone)]
struct AuthenticatedDevice(String);

/// Marks a request that came over the same user's local channel (Unix socket or named pipe), never over TCP.
#[derive(Clone, Copy)]
struct LocalChannel;

impl AppState {
    #[expect(
        clippy::too_many_arguments,
        reason = "shared application owners are explicit at construction"
    )]
    pub fn new(
        dir: PrivateDir,
        identity: NodeIdentity,
        registry: DeviceRegistry,
        launch_id: String,
        host: String,
        bind_host: String,
        port: u16,
        room: Arc<Room>,
        log_files: Vec<PathBuf>,
    ) -> Self {
        Self {
            dir,
            room,
            identity,
            registry: Mutex::new(registry),
            limits: limits::Limits::default(),
            logs: logs::Logs::new(log_files),
            calls: call::CallRegistry::default(),
            resumable: call::ResumableCalls::default(),
            seen: call::SeenMessages::default(),
            launch_id,
            host,
            bind_host,
            port,
            shutdown: tokio::sync::Notify::new(),
        }
    }

    pub fn issue_code(&self) -> Value {
        let private_urls = device_address::code_urls(&self.bind_host, self.port);
        // Keep configured public routes ahead of the discovered LAN routes: older clients read at most eight URLs.
        let mut urls = vec![private_urls[0].clone()];
        for value in std::env::var("SIDEVOICE_PUBLIC_URLS")
            .unwrap_or_default()
            .split(',')
        {
            let value = value.trim().trim_end_matches('/');
            if !value.is_empty() && safe_url(value) && !urls.iter().any(|url| url == value) {
                urls.push(value.to_owned());
            }
        }
        for url in private_urls.into_iter().skip(1) {
            if !urls.contains(&url) {
                urls.push(url);
            }
        }
        let code = self.registry.lock().expect("registry lock").issue_code(
            &self.identity,
            Some(&self.host),
            &urls,
        );
        // Never the code: it pairs whoever reads it.
        tracing::info!(
            routes = urls.len(),
            expires_in_s = code["expires_in"].as_i64().unwrap_or_default(),
            "pairing code issued; it works once and expires"
        );
        code
    }

    /// Resolves once a local client has asked this process to leave (`POST /api/local/shutdown`), also when it
    /// asked before anyone waited.
    pub async fn shutdown_requested(&self) {
        self.shutdown.notified().await;
    }

    pub fn open_calls(&self) -> usize {
        self.calls.open()
    }

    pub fn authenticate_token(&self, token: &str) -> Option<String> {
        self.registry
            .lock()
            .expect("registry lock")
            .authenticate(token)
    }

    /// Whether `token` was a device's that has since been removed.
    pub fn token_removed(&self, token: &str) -> bool {
        self.registry
            .lock()
            .expect("registry lock")
            .was_removed(token)
    }

    /// The paired devices seen in the last 30 days: the ones whose conversations stay open (an unpaired device is gone).
    pub fn recent_devices(&self) -> std::collections::HashSet<String> {
        self.registry
            .lock()
            .expect("registry lock")
            .seen_within(30 * 24 * 3600)
    }

    /// Closes the conversations nobody who counts shows any more, and tells their agents.
    pub async fn close_departed_conversations(&self) {
        for (peer, params) in self.room.expire_departed(&self.recent_devices()) {
            let _ = peer.send("binding.close", params).await;
        }
    }

    pub fn close_calls(&self, id: &str) {
        self.calls.close(id);
    }

    fn node(&self) -> Value {
        json!({"fingerprint": self.identity.fingerprint, "public_key": self.identity.public_key, "host": self.host})
    }
}

pub fn router(state: Arc<AppState>, local: bool) -> Router {
    let mut router = Router::new()
        .merge(node::routes())
        .merge(pairing::routes())
        .merge(call::routes())
        .merge(presentation::routes())
        .merge(logs::routes())
        .merge(connector_routes::routes());
    if local {
        router = router
            .merge(node::local_routes())
            .merge(pairing::local_routes())
            .merge(crash_reports::local_routes())
            .merge(connectors::local_routes());
    }
    let telemetry = crate::control::telemetry::shared();
    if telemetry.is_some() {
        router = router.route_layer(middleware::from_fn(crate::control::telemetry::http_route));
    }
    let router = router
        .fallback(refusal::not_found)
        .with_state(state.clone());
    let router = router
        .layer(middleware::from_fn_with_state((state, local), guard::guard))
        .layer(middleware::from_fn_with_state(
            drain::DRAIN_DEADLINE,
            drain::drain,
        ));
    match telemetry {
        Some(telemetry) => router.layer(middleware::from_fn_with_state(
            telemetry,
            crate::control::telemetry::http_span,
        )),
        None => router,
    }
}
