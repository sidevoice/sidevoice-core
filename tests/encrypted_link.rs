//! The core's network port as a device meets it: TLS with the key the pairing code names, a pairing over it, and what a
//! code that was already used is told.

mod support;

use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::sync::{Arc, Mutex};

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, SignatureScheme};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use support::{private_tempdir, Launch, Rpc};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Notes the key the handshake was signed with, which is what a device compares with the fingerprint it paired with.
#[derive(Debug, Default)]
struct Shown(Mutex<String>);

impl ServerCertVerifier for Shown {
    fn verify_server_cert(
        &self,
        certificate: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let parsed = rustls::server::ParsedCertificate::try_from(certificate)?;
        let key = Sha256::digest(parsed.subject_public_key_info().as_ref());
        *self.0.lock().unwrap() = URL_SAFE_NO_PAD.encode(key);
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General("TLS 1.2".into()))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        let algorithms = rustls::crypto::aws_lc_rs::default_provider();
        rustls::crypto::verify_tls13_signature(
            message,
            certificate,
            signature,
            &algorithms.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SignatureScheme::ECDSA_NISTP256_SHA256]
    }
}

/// One request over TLS: the fingerprint of the key that signed the handshake, the status and the body.
async fn ask(
    at: impl Into<IpAddr>,
    port: u16,
    method: &str,
    path: &str,
    body: &Value,
) -> (String, u16, Value) {
    let at = at.into();
    let shown = Arc::new(Shown::default());
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let config = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .unwrap()
        .dangerous()
        .with_custom_certificate_verifier(shown.clone())
        .with_no_client_auth();
    let tcp = tokio::net::TcpStream::connect((at, port)).await.unwrap();
    let name = ServerName::from(at);
    let mut tls = tokio_rustls::TlsConnector::from(Arc::new(config))
        .connect(name, tcp)
        .await
        .unwrap();
    let body = body.to_string();
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: {at}:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    tls.write_all(request.as_bytes()).await.unwrap();
    let mut answer = Vec::new();
    let _ = tls.read_to_end(&mut answer).await;
    let answer = String::from_utf8(answer).unwrap();
    let (head, body) = answer.split_once("\r\n\r\n").unwrap();
    let status = head[9..12].parse().unwrap();
    let fingerprint = shown.0.lock().unwrap().clone();
    (fingerprint, status, serde_json::from_str(body).unwrap())
}

#[tokio::test]
async fn a_device_pairs_over_tls_with_the_machine_its_code_names() {
    let root = private_tempdir();
    let core = Launch::new(root.path().join("core")).start();
    let mut link = Rpc::hello(&core).await;
    let code = link.call("device.pairing_code", json!({})).await;
    let payload = &code["payload"];
    let (shown, status, said) = ask(
        Ipv4Addr::LOCALHOST,
        core.port,
        "GET",
        "/api/rendezvous",
        &Value::Null,
    )
    .await;
    assert_eq!(status, 200, "{said}");
    assert_eq!(payload["fp"], json!(shown));
    assert_eq!(said["fingerprint"], json!(shown));

    let redeem = json!({"secret": payload["secret"], "name": "phone"});
    let (_, status, paired) = ask(
        Ipv4Addr::LOCALHOST,
        core.port,
        "POST",
        "/api/device/pair",
        &redeem,
    )
    .await;
    assert_eq!(status, 200, "{paired}");
    // Whoever comes second is told that somebody was first.
    let (_, status, second) = ask(
        Ipv4Addr::LOCALHOST,
        core.port,
        "POST",
        "/api/device/pair",
        &redeem,
    )
    .await;
    assert_eq!(
        (status, &second["error"]),
        (403, &json!("device.secret_used"))
    );
    let never = json!({"secret": "never-issued", "name": "phone"});
    let (_, status, unknown) = ask(
        Ipv4Addr::LOCALHOST,
        core.port,
        "POST",
        "/api/device/pair",
        &never,
    )
    .await;
    assert_eq!((status, unknown.get("error")), (403, None));
}

/// This computer's own address on its network. Nothing is sent: connecting a UDP socket only picks the way out.
fn own_address() -> IpAddr {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).unwrap();
    socket.connect(("192.0.2.1", 9)).expect("a network");
    socket.local_addr().unwrap().ip()
}

#[tokio::test]
async fn it_starts_on_a_specific_address() {
    let root = private_tempdir();
    let at = own_address();
    let core = Launch::new(root.path().join("core"))
        .arg("--host")
        .arg(at.to_string())
        .start();
    let (_, status, said) = ask(at, core.port, "GET", "/api/rendezvous", &Value::Null).await;
    assert_eq!(status, 200, "{said}");
}
