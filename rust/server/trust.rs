//! Which URLs, paths, origins and hosts the node trusts, from its environment.

use std::net::IpAddr;

use axum::http::{header, HeaderMap};
use percent_encoding::percent_decode_str;
use url::Url;

/// Paths reserved for the same user's Unix listener.
const LOCAL_PREFIXES: [&str; 4] = [
    "/api/local",
    "/api/device/local",
    "/api/connectors/link",
    "/api/connectors/v3",
];

const DESKTOP_ORIGINS: [&str; 3] = [
    "tauri://localhost",
    "http://tauri.localhost",
    "https://tauri.localhost",
];

pub(crate) fn safe_url(value: &str) -> bool {
    let Ok(parsed) = Url::parse(value) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    if parsed.scheme() == "https" {
        return true;
    }
    if parsed.scheme() != "http" {
        return false;
    }
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    if matches!(host.as_str(), "localhost" | "127.0.0.1" | "[::1]" | "::1") {
        return true;
    }
    trusted_cluster_host(&host)
}

fn trusted_cluster_host(host: &str) -> bool {
    std::env::var("SIDEVOICE_TRUSTED_CLUSTER_HOSTS")
        .unwrap_or_default()
        .split(',')
        .map(|entry| entry.trim().to_ascii_lowercase())
        .filter(|entry| !entry.is_empty())
        .any(|entry| {
            if entry.starts_with('.') {
                host.ends_with(&entry)
            } else {
                host == entry
            }
        })
}

pub(crate) fn local_only(path: &str) -> bool {
    let normalized = normalize_path(path);
    LOCAL_PREFIXES
        .iter()
        .any(|prefix| normalized == *prefix || normalized.starts_with(&format!("{prefix}/")))
}

/// Decodes twice and resolves dot segments, so encoded traversal cannot hide a prefix.
fn normalize_path(path: &str) -> String {
    let mut decoded = path.to_owned();
    for _ in 0..2 {
        decoded = percent_decode_str(&decoded).decode_utf8_lossy().to_string();
    }
    let mut segments = Vec::new();
    for segment in decoded.split('/') {
        match segment {
            "" | "." => (),
            ".." => {
                segments.pop();
            }
            other => segments.push(other),
        }
    }
    format!("/{}", segments.join("/"))
}

/// Whether a browser request may come from its `Origin`: none at all, an explicitly configured one, or one that is the
/// same origin as the `Host` — the last only while the Host itself passes the Host policy. Under a Host that got in
/// only through a device token, a matching Origin is what a DNS-rebinding page sends, so it proves nothing.
pub(super) fn origin_allowed(headers: &HeaderMap) -> bool {
    let Some(origin) = headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
    else {
        return true;
    };
    let origin = origin.trim_end_matches('/');
    configured_origin(origin) || (host_allowed(headers) && same_origin_as_host(origin, headers))
}

/// Whether the request carries an `Origin` the build or an administrator named: the desktop shell's,
/// `VOICE_PUBLIC_ORIGIN` or `SIDEVOICE_ALLOWED_ORIGINS`. Never true without an Origin.
pub(super) fn explicit_origin(headers: &HeaderMap) -> bool {
    headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|origin| configured_origin(origin.trim_end_matches('/')))
}

fn configured_origin(origin: &str) -> bool {
    let public_origin = std::env::var("VOICE_PUBLIC_ORIGIN").unwrap_or_default();
    let configured = std::env::var("SIDEVOICE_ALLOWED_ORIGINS").unwrap_or_default();
    let named = DESKTOP_ORIGINS
        .into_iter()
        .chain(public_origin.split(',').map(str::trim))
        .chain(configured.split(',').map(str::trim))
        .any(|item| !item.is_empty() && item.trim_end_matches('/') == origin);
    named
}

fn same_origin_as_host(origin: &str, headers: &HeaderMap) -> bool {
    let Some(host) = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
    else {
        return false;
    };
    let own = Url::parse(&format!("http://{host}")).ok();
    Url::parse(origin)
        .ok()
        .zip(own)
        .is_some_and(|(origin, own)| {
            origin.host_str() == own.host_str() && origin.port() == own.port()
        })
}

pub(super) fn host_allowed(headers: &HeaderMap) -> bool {
    let Some(value) = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
    else {
        return false;
    };
    let Some(host) = host_name(value) else {
        return false;
    };
    if matches!(host.as_str(), "localhost" | "127.0.0.1" | "::1") {
        return true;
    }
    host_allowed_by_env(&host)
}

/// A numeric LAN address belongs in a pairing code only when the same Host would be accepted by the TCP guard.
/// In particular, an explicit administrator allowlist remains restrictive.
pub(super) fn advertised_ip_allowed(ip: IpAddr) -> bool {
    host_allowed_by_env(&ip.to_string())
}

/// Whether an administrator set `SIDEVOICE_ALLOWED_HOSTS` (even empty, even unreadable): then it alone decides which
/// Hosts get in, and nothing else (a device token, a bound identity proof, a preflight) is let past it.
pub(super) fn host_allowlist_set() -> bool {
    std::env::var_os("SIDEVOICE_ALLOWED_HOSTS").is_some()
}

fn host_allowed_by_env(host: &str) -> bool {
    let allowed_hosts = match std::env::var("SIDEVOICE_ALLOWED_HOSTS") {
        Ok(value) => Some(value),
        Err(std::env::VarError::NotPresent) => None,
        // A configured value that cannot be read must not turn into the permissive default.
        Err(std::env::VarError::NotUnicode(_)) => Some(String::new()),
    };
    let configured = std::env::var("SIDEVOICE_ALLOWED_ORIGINS").unwrap_or_default();
    let public_origin = std::env::var("VOICE_PUBLIC_ORIGIN").unwrap_or_default();
    let public_urls = std::env::var("SIDEVOICE_PUBLIC_URLS").unwrap_or_default();
    host_allowed_by_policy(
        host,
        allowed_hosts.as_deref(),
        &configured,
        &public_origin,
        &public_urls,
    )
}

/// `configured`, `public_origin` and `public_urls` are comma-separated URLs an administrator named, and each grants
/// its own host name whatever `allowed_hosts` says: an address pairing codes advertise is one the node answers at.
fn host_allowed_by_policy(
    host: &str,
    allowed_hosts: Option<&str>,
    configured: &str,
    public_origin: &str,
    public_urls: &str,
) -> bool {
    if allowed_hosts
        .unwrap_or_default()
        .split(',')
        .any(|item| !item.trim().is_empty() && item.trim().eq_ignore_ascii_case(host))
    {
        return true;
    }
    // An absent allowlist lets a directly addressed IP reach a node bound to the network.
    // Once an administrator sets the allowlist (even to an empty value), it stays restrictive.
    if allowed_hosts.is_none() && host.parse::<IpAddr>().is_ok() {
        return true;
    }
    configured
        .split(',')
        .chain(public_origin.split(','))
        .chain(public_urls.split(','))
        .any(|origin| {
            Url::parse(origin.trim())
                .ok()
                .and_then(|url| url.host_str().map(str::to_owned))
                .is_some_and(|name| name.eq_ignore_ascii_case(host))
        })
}

/// The host name an identity proof is bound to: the raw `Host` header's, as [`host_name`] reads it, without a trailing
/// dot, so that it compares with a URL's hostname. Never `X-Forwarded-Host` or `Forwarded`: a page can set those.
/// `None` without a parseable Host, and then nothing is signed.
pub(super) fn signed_host(headers: &HeaderMap) -> Option<String> {
    let host = host_name(headers.get(header::HOST)?.to_str().ok()?)?;
    let host = host.trim_end_matches('.');
    (!host.is_empty()).then(|| host.to_owned())
}

/// The lowercase host of a complete, valid `Host` header, without port or IPv6 brackets.
fn host_name(value: &str) -> Option<String> {
    let (host, port) = if let Some(bracketed) = value.strip_prefix('[') {
        let (host, suffix) = bracketed.split_once(']')?;
        host.parse::<std::net::Ipv6Addr>().ok()?;
        (host, suffix)
    } else {
        match value.split_once(':') {
            Some((host, _)) => (host, &value[host.len()..]),
            None => (value, ""),
        }
    };
    if host.is_empty()
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b':'))
        || (!value.starts_with('[') && host.contains(':'))
    {
        return None;
    }
    if !port.is_empty() {
        let digits = port.strip_prefix(':')?;
        if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let number = digits.parse::<u16>().ok()?;
        if number == 0 {
            return None;
        }
    }
    Some(host.to_ascii_lowercase())
}

#[cfg(test)]
mod tests;
