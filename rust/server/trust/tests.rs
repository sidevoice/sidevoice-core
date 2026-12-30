use axum::http::HeaderValue;

use super::*;
use crate::server::tests::support::EnvHold;

fn headers(pairs: &[(header::HeaderName, &'static str)]) -> HeaderMap {
    let mut headers = HeaderMap::new();
    for (name, value) in pairs {
        headers.insert(name.clone(), HeaderValue::from_static(value));
    }
    headers
}

#[test]
fn local_paths_survive_encoding_and_dot_segments() {
    for path in [
        "/api/local/health",
        "/api/device/local",
        "/api/connectors/v3",
        "/api/presentation/../local/health",
        "/api/%2e%2e/api/connectors/link/",
        "/api/%252e%252e/api/device/local/pair",
        "//api/./local",
    ] {
        assert!(local_only(path), "{path}");
    }
    for path in [
        "/api/device/localhost",
        "/api/presentation",
        "/api/connectors",
        "/api/local/../presentation",
    ] {
        assert!(!local_only(path), "{path}");
    }
}

#[test]
fn safe_urls_are_https_or_loopback_http() {
    let _env = EnvHold::shared();
    for url in [
        "https://room.example",
        "http://localhost:10829",
        "http://127.0.0.1/",
        "http://[::1]:10829",
        "http://LOCALHOST./",
    ] {
        assert!(safe_url(url), "{url}");
    }
    for url in [
        "ftp://localhost",
        "not a url",
        "file:///tmp",
        "http://192.168.1.7:10829",
        "http://core.svc.cluster.local",
    ] {
        assert!(!safe_url(url), "{url}");
    }
}

#[test]
fn host_name_drops_port_and_brackets() {
    assert_eq!(host_name("[::1]:10829"), Some("::1".into()));
    assert_eq!(host_name("Example.COM:80"), Some("example.com".into()));
    assert_eq!(host_name("localhost"), Some("localhost".into()));
}

#[test]
fn loopback_hosts_are_allowed_and_missing_host_is_not() {
    let _env = EnvHold::shared();
    assert!(host_allowed(&headers(&[(header::HOST, "localhost:10829")])));
    assert!(host_allowed(&headers(&[(header::HOST, "[::1]:10829")])));
    assert!(!host_allowed(&HeaderMap::new()));
}

#[test]
fn numeric_network_hosts_are_allowed_without_trusting_dns_names() {
    let _env = EnvHold::shared();
    for host in [
        "192.168.1.4:10829",
        "10.0.0.42:10829",
        "[fd12::5]:10829",
        "203.0.113.7:443",
    ] {
        assert!(host_allowed(&headers(&[(header::HOST, host)])), "{host}");
    }
    for host in [
        "machine.local:10829",
        "attacker.example:10829",
        "999.1.1.1:10829",
    ] {
        assert!(!host_allowed(&headers(&[(header::HOST, host)])), "{host}");
    }
}

#[test]
fn malformed_host_headers_are_not_allowed() {
    let _env = EnvHold::shared();
    for host in [
        "[fd12::5]junk",
        "[fd12::5]:bad",
        "[fd12::5]:99999",
        "fd12::5",
        "192.168.1.4:bad",
        "192.168.1.4:99999",
        "192.168.1.4:0",
        "192.168.1.4:+80",
        "192.168.1.4/path",
        "192.168.1.4@attacker.example",
        "[fd12::5%eth0]",
        "[fd12::5]:+80",
    ] {
        assert!(!host_allowed(&headers(&[(header::HOST, host)])), "{host}");
    }
}

#[test]
fn explicit_host_allowlist_disables_automatic_numeric_hosts() {
    assert!(host_allowed_by_policy(
        "trusted.example",
        Some("trusted.example"),
        "",
        "",
        ""
    ));
    assert!(!host_allowed_by_policy(
        "192.168.1.4",
        Some("trusted.example"),
        "",
        "",
        ""
    ));
    assert!(!host_allowed_by_policy("192.168.1.4", Some(""), "", "", ""));
    assert!(host_allowed_by_policy("192.168.1.4", None, "", "", ""));
    assert!(
        host_allowed_by_policy("shell.example", Some(""), "https://shell.example", "", ""),
        "configured Origin hosts remain a separate existing grant"
    );
}

#[test]
fn origins_are_allowed_when_absent_desktop_or_same_as_host() {
    let _env = EnvHold::shared();
    assert!(origin_allowed(&HeaderMap::new()));
    assert!(origin_allowed(&headers(&[(
        header::ORIGIN,
        "tauri://localhost/"
    )])));
    assert!(origin_allowed(&headers(&[
        (header::ORIGIN, "http://192.168.1.4:10829"),
        (header::HOST, "192.168.1.4:10829"),
    ])));
    assert!(!origin_allowed(&headers(&[
        (header::ORIGIN, "http://192.168.1.4:9000"),
        (header::HOST, "192.168.1.4:10829"),
    ])));
    assert!(!origin_allowed(&headers(&[(
        header::ORIGIN,
        "https://elsewhere.example"
    )])));
}

/// Every spelling of a local-only path is read as that path.
#[test]
fn the_local_only_rule_reads_the_path_however_it_is_spelled() {
    for path in [
        "/api/local",
        "/api/local/health",
        "/api/device/local",
        "/api/device/local/pair",
        "/api//device/local",
        "/api/./device/local/",
        "/api/connectors/link",
        "/api/connectors/link/",
        "/api/connectors/v3",
        "/api/connectors//v3",
        "/api/connectors/./v3/",
        "/api/device/%6cocal/pair",
        "/api/device/%252e/local/pair",
        "/api/device/x/../local",
    ] {
        assert!(local_only(path), "{path}");
    }
    for path in [
        "/api/device/pair",
        "/api/localhost",
        "/api/device/localx",
        "/api/connectors",
        "/api/presentation/ws",
    ] {
        assert!(!local_only(path), "{path}");
    }
}

#[test]
fn an_advertised_public_url_grants_its_host() {
    let advertised = "https://core.example.com, https://other.example/";
    for allowlist in [None, Some(""), Some("trusted.example")] {
        assert!(
            host_allowed_by_policy("core.example.com", allowlist, "", "", advertised),
            "{allowlist:?}"
        );
        assert!(host_allowed_by_policy(
            "other.example",
            allowlist,
            "",
            "",
            advertised
        ));
        assert!(!host_allowed_by_policy(
            "attacker.example",
            allowlist,
            "",
            "",
            advertised
        ));
    }
}

/// The proof is bound to the raw Host's name as a URL's hostname reads it: lowercase, no port, no brackets, no
/// trailing dot. Nothing parseable, nothing signed.
#[test]
fn the_signed_host_is_the_raw_host_name() {
    for (raw, signed) in [
        ("Core.Example.COM.:443", "core.example.com"),
        ("core.example.com", "core.example.com"),
        ("[::1]:10829", "::1"),
        ("[FD12::5]", "fd12::5"),
        ("192.168.1.4:10829", "192.168.1.4"),
    ] {
        assert_eq!(
            signed_host(&headers(&[(header::HOST, raw)])).as_deref(),
            Some(signed),
            "{raw}"
        );
    }
    for raw in [".", "...:80", "a b", "core.example.com:bad", "fd12::5", ""] {
        assert_eq!(signed_host(&headers(&[(header::HOST, raw)])), None, "{raw}");
    }
    assert_eq!(signed_host(&HeaderMap::new()), None);
    let forwarded = headers(&[
        (header::HOST, "127.0.0.1:10829"),
        (
            header::HeaderName::from_static("x-forwarded-host"),
            "core.example.com",
        ),
        (header::FORWARDED, "host=core.example.com"),
    ]);
    assert_eq!(
        signed_host(&forwarded).as_deref(),
        Some("127.0.0.1"),
        "forwarded headers are never what is signed"
    );
}

/// Under a Host the policy does not accept, an Origin that matches it is what a rebinding page sends: only an
/// explicitly configured Origin, or none, gets in.
#[test]
fn a_foreign_host_takes_only_configured_origins() {
    let _env = EnvHold::shared();
    assert!(!origin_allowed(&headers(&[
        (header::ORIGIN, "http://machine.example:10829"),
        (header::HOST, "machine.example:10829"),
    ])));
    assert!(origin_allowed(&headers(&[
        (header::ORIGIN, "tauri://localhost"),
        (header::HOST, "machine.example:10829"),
    ])));
    assert!(origin_allowed(&headers(&[(
        header::HOST,
        "machine.example:10829"
    )])));
    assert!(explicit_origin(&headers(&[(
        header::ORIGIN,
        "http://tauri.localhost/"
    )])));
    assert!(!explicit_origin(&HeaderMap::new()));
    assert!(
        !explicit_origin(&headers(&[
            (header::ORIGIN, "http://192.168.1.4:10829"),
            (header::HOST, "192.168.1.4:10829"),
        ])),
        "same origin is not explicit"
    );
}
