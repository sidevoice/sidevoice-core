//! The middleware every request passes: host and local-path checks, CORS, and
//! bearer authentication of the paired device outside the open routes.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;

use axum::extract::{ConnectInfo, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use super::refusal::{device_removed, failure};
use super::trust::{
    explicit_origin, host_allowed, host_allowlist_set, local_only, origin_allowed, signed_host,
};
use super::{AppState, AuthenticatedDevice, LocalChannel};

pub(super) async fn guard(
    State((state, local)): State<(Arc<AppState>, bool)>,
    mut request: Request,
    next: Next,
) -> Response {
    let headers = request.headers().clone();
    let path = request.uri().path().to_owned();
    let method = request.method().clone();
    let peer = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map_or(IpAddr::V4(Ipv4Addr::LOCALHOST), |address| address.0.ip());
    let pairing = !local && method == Method::POST && path == "/api/device/pair";
    let socket_upgrade = call_socket_upgrade(&method, &path, &headers);
    let protected = !open_route(&method, &path, local) && !socket_upgrade;
    let device = if protected {
        bearer_token(&headers).and_then(|token| state.authenticate_token(token))
    } else {
        None
    };
    // A removed device's token proves nothing to guess, so it spends no attempts: its refusal must stay readable.
    let removed = protected
        && device.is_none()
        && bearer_token(&headers).is_some_and(|token| state.token_removed(token));
    let socket_device = if socket_upgrade {
        socket_token(&headers).and_then(|token| state.authenticate_token(token))
    } else {
        None
    };
    let preflight_request =
        method == Method::OPTIONS && headers.contains_key(header::ACCESS_CONTROL_REQUEST_METHOD);
    // What may skip the Host check, the DNS-rebinding defence, unless an administrator set SIDEVOICE_ALLOWED_HOSTS
    // (even empty): an explicit allowlist stays authoritative over all three.
    // - A valid device token: rebinding cannot forge one. It is resolved first, so an invalid or removed one still
    //   meets the Host check and the usual refusals.
    // - The identity proof, because it signs the Host it was asked by: a page can get proofs for its own name only.
    // - A preflight (never credentialed) from an explicitly configured Origin, never one that merely matches the Host.
    let vouched = !host_allowlist_set()
        && (device.is_some()
            || socket_device.is_some()
            || (identity_route(&method, &path) && signed_host(&headers).is_some())
            || (preflight_request && explicit_origin(&headers)));
    let host_accepted = host_allowed(&headers);
    let host_ok = host_accepted || vouched;
    let auth_failed = !local
        && !removed
        && (!host_ok
            || !origin_allowed(&headers)
            || (protected && device.is_none())
            || (socket_upgrade && socket_device.is_none()));
    if pairing {
        if let Some(mut response) = state.limits.check_pair(peer, &headers) {
            cors(&mut response, &headers);
            expose_retry_after(&mut response);
            return response;
        }
    }
    if auth_failed {
        if let Some(mut response) = state.limits.check_auth(peer, &headers) {
            cors(&mut response, &headers);
            expose_retry_after(&mut response);
            return response;
        }
        state.limits.failed_auth(peer);
    }
    if !host_ok {
        return failure(
            "request.host_invalid",
            StatusCode::MISDIRECTED_REQUEST,
            &headers,
        );
    }
    // Past the Host check only through the bypass (a device token, the bound identity proof, a preflight), every
    // request but the call socket's upgrade must carry an explicitly configured Origin. A DNS-rebinding page never
    // sends one: its same-origin GET carries none (and browsers send no Sec-Fetch-* to a plain-http name), its other
    // requests its own name, a redirected request `null`: so in every browser such a page reads nothing here, the
    // identity proof included. A page cannot pose as the upgrade, and a browser's WebSocket always sends an Origin,
    // which must be configured. Native clients reach a foreign Host with a configured Origin (webviews) or over the
    // call socket.
    if !host_accepted
        && (!origin_allowed(&headers) || (!socket_upgrade && !explicit_origin(&headers)))
    {
        return failure("request.origin_invalid", StatusCode::FORBIDDEN, &headers);
    }
    if local_only(&path) && (!local || headers.contains_key(header::ORIGIN)) {
        return failure("request.not_found", StatusCode::NOT_FOUND, &headers);
    }
    if preflight_request {
        return preflight(&headers);
    }
    if protected {
        let Some(device) = device else {
            let mut response = if removed {
                device_removed(&headers)
            } else {
                failure("device.unpaired", StatusCode::UNAUTHORIZED, &headers)
            };
            cors(&mut response, &headers);
            return response;
        };
        request.extensions_mut().insert(AuthenticatedDevice(device));
    }
    if local {
        request.extensions_mut().insert(LocalChannel);
    }
    let mut response = next.run(request).await;
    if pairing && response.status().is_client_error() {
        state.limits.failed_pair(peer);
    }
    cors(&mut response, &headers);
    response
}

fn expose_retry_after(response: &mut Response) {
    response.headers_mut().insert(
        header::ACCESS_CONTROL_EXPOSE_HEADERS,
        HeaderValue::from_static("Retry-After"),
    );
}

fn socket_token(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::SEC_WEBSOCKET_PROTOCOL)?
        .to_str()
        .ok()?
        .split(',')
        .map(str::trim)
        .find_map(|value| value.strip_prefix("sidevoice.token."))
}

/// Routes that answer without a paired device's bearer token.
pub(super) fn open_route(method: &Method, path: &str, local: bool) -> bool {
    (method == Method::GET && matches!(path, "/api/rendezvous" | "/api/device/identity"))
        || (method == Method::POST && path == "/api/device/pair")
        || (local && local_only(path))
}

fn identity_route(method: &Method, path: &str) -> bool {
    method == Method::GET && path == "/api/device/identity"
}

/// The call socket authenticates through its subprotocol, not a header.
fn call_socket_upgrade(method: &Method, path: &str, headers: &HeaderMap) -> bool {
    method == Method::GET
        && path == "/api/presentation/ws"
        && headers
            .get(header::UPGRADE)
            .is_some_and(|value| value.as_bytes().eq_ignore_ascii_case(b"websocket"))
}

fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| {
            let (scheme, token) = value.split_once(' ')?;
            scheme
                .eq_ignore_ascii_case("bearer")
                .then_some(token.trim())
                .filter(|v| !v.is_empty())
        })
}

fn preflight(headers: &HeaderMap) -> Response {
    let mut response = StatusCode::NO_CONTENT.into_response();
    cors(&mut response, headers);
    if !response
        .headers()
        .contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN)
    {
        return response;
    }
    let granted = response.headers_mut();
    if headers
        .get("access-control-request-private-network")
        .is_some_and(|value| value == "true")
    {
        granted.insert(
            "access-control-allow-private-network",
            HeaderValue::from_static("true"),
        );
    }
    granted.insert(
        header::ACCESS_CONTROL_ALLOW_METHODS,
        HeaderValue::from_static("GET, POST, PUT, PATCH, DELETE"),
    );
    granted.insert(
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        HeaderValue::from_static("content-type, accept, authorization"),
    );
    granted.insert(
        header::ACCESS_CONTROL_MAX_AGE,
        HeaderValue::from_static("600"),
    );
    response
}

fn cors(response: &mut Response, headers: &HeaderMap) {
    if !origin_allowed(headers) {
        return;
    }
    if let Some(origin) = headers.get(header::ORIGIN) {
        response
            .headers_mut()
            .insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, origin.clone());
        response
            .headers_mut()
            .insert(header::VARY, HeaderValue::from_static("Origin"));
    }
}
