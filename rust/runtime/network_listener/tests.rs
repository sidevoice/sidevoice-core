//! The listener against real sockets, its clients rustls ones that check the machine as a device does.

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, HandshakeKind, SignatureScheme};
use sha2::{Digest, Sha256};
use tokio_rustls::TlsConnector;

use super::*;
use crate::control::devices::NodeIdentity;
use crate::runtime::tls::server_config;
use crate::storage::PrivateDir;

/// A device that keeps the fingerprint of the key it was shown, and checks the handshake's signature.
#[derive(Debug, Default)]
struct Device(std::sync::Mutex<Option<String>>);

impl ServerCertVerifier for Device {
    fn verify_server_cert(
        &self,
        certificate: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let certificate = rustls::server::ParsedCertificate::try_from(certificate)?;
        let key = certificate.subject_public_key_info();
        *self.0.lock().unwrap() = Some(URL_SAFE_NO_PAD.encode(Sha256::digest(key.as_ref())));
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
        let provider = rustls::crypto::aws_lc_rs::default_provider();
        rustls::crypto::verify_tls13_signature(
            message,
            certificate,
            signature,
            &provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SignatureScheme::ECDSA_NISTP256_SHA256]
    }
}

struct Machine {
    _root: tempfile::TempDir,
    identity: NodeIdentity,
    listener: NetworkListener,
    address: SocketAddr,
}

async fn machine() -> Machine {
    let root = tempfile::tempdir().unwrap();
    let dir = PrivateDir::open(root.path().join("core")).unwrap();
    let identity = NodeIdentity::load_or_create(&dir).unwrap();
    let tcp = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = tcp.local_addr().unwrap();
    let listener = NetworkListener::new(tcp, server_config(&identity).unwrap());
    Machine {
        _root: root,
        identity,
        listener,
        address,
    }
}

fn client(device: Arc<Device>) -> Arc<ClientConfig> {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    Arc::new(
        ClientConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])
            .unwrap()
            .dangerous()
            .with_custom_certificate_verifier(device)
            .with_no_client_auth(),
    )
}

fn soon<F: std::future::Future>(work: F) -> tokio::time::Timeout<F> {
    tokio::time::timeout(Duration::from_secs(5), work)
}

#[tokio::test]
async fn tls_is_served_with_the_paired_key_and_never_resumed() {
    let mut machine = machine().await;
    let device = Arc::new(Device::default());
    let config = client(device.clone());
    let served = tokio::spawn(async move {
        for _ in 0..2 {
            let (mut stream, _) = machine.listener.accept().await;
            let mut asked = [0u8; 4];
            stream.read_exact(&mut asked).await.unwrap();
            stream.write_all(&asked).await.unwrap();
            stream.shutdown().await.unwrap();
        }
        machine.identity.fingerprint
    });
    for _ in 0..2 {
        let tcp = TcpStream::connect(machine.address).await.unwrap();
        let name = ServerName::from(machine.address.ip());
        let mut tls = soon(TlsConnector::from(config.clone()).connect(name, tcp))
            .await
            .unwrap()
            .unwrap();
        tls.write_all(b"ping").await.unwrap();
        let mut answer = Vec::new();
        // To the end, so that a ticket sent after the handshake would have been taken.
        tls.read_to_end(&mut answer).await.unwrap();
        assert_eq!(answer, b"ping");
        assert_eq!(tls.get_ref().1.handshake_kind(), Some(HandshakeKind::Full));
    }
    let shown = device.0.lock().unwrap().clone().unwrap();
    assert_eq!(shown, served.await.unwrap());
}

/// What `opened` does with a client that says `hello` from `peer`: whether it is served, and what the client read.
async fn hello_from(peer: &str, hello: &[u8]) -> (bool, String) {
    let machine = machine().await;
    let mut client = TcpStream::connect(machine.address).await.unwrap();
    let (stream, _) = machine.listener.tcp.accept().await.unwrap();
    client.write_all(hello).await.unwrap();
    let tls = machine.listener.tls.clone();
    let wire = soon(opened(stream, peer.parse().unwrap(), tls))
        .await
        .unwrap();
    let served = matches!(wire, Ok(Some(_)));
    drop(wire);
    let mut answer = String::new();
    let _ = client.read_to_string(&mut answer).await;
    (served, answer)
}

#[tokio::test]
async fn plain_http_is_served_to_this_computer_and_refused_to_any_other() {
    let ask = b"GET /api/rendezvous HTTP/1.1\r\nHost: 192.168.1.7\r\n\r\n";
    for peer in ["127.0.0.1:5000", "[::1]:5000", "[::ffff:127.0.0.1]:5000"] {
        assert!(hello_from(peer, ask).await.0, "{peer}");
    }
    for peer in [
        "192.168.1.9:5000",
        "[fc00::9]:5000",
        "[::ffff:192.168.1.9]:5000",
        "203.0.113.5:5000",
    ] {
        let (served, answer) = hello_from(peer, ask).await;
        assert!(!served, "{peer}");
        assert!(answer.starts_with("HTTP/1.1 403 "), "{answer}");
        assert!(answer.contains("request.encryption_required"), "{answer}");
        assert!(!answer.contains("fingerprint"), "{answer}");
    }
}

#[tokio::test]
async fn a_client_that_says_nothing_holds_up_no_other() {
    let mut machine = machine().await;
    let _silent = TcpStream::connect(machine.address).await.unwrap();
    // The first byte of a handshake that never goes on.
    let mut stuck = TcpStream::connect(machine.address).await.unwrap();
    stuck.write_all(&[TLS_HANDSHAKE]).await.unwrap();
    let mut plain = TcpStream::connect(machine.address).await.unwrap();
    plain.write_all(b"GET / HTTP/1.1\r\n\r\n").await.unwrap();
    let (_, peer) = soon(machine.listener.accept()).await.unwrap();
    assert_eq!(peer, plain.local_addr().unwrap());
}

#[tokio::test(start_paused = true)]
async fn a_client_that_says_nothing_is_let_go() {
    let mut machine = machine().await;
    let mut silent = TcpStream::connect(machine.address).await.unwrap();
    let serving = tokio::spawn(async move {
        machine.listener.accept().await;
    });
    let mut answer = Vec::new();
    let read = tokio::time::timeout(OPENING * 2, silent.read_to_end(&mut answer)).await;
    assert_eq!(read.expect("closed by the deadline").unwrap(), 0);
    serving.abort();
}

#[tokio::test]
async fn live_connections_hold_slots_until_closed() {
    let mut machine = machine().await;
    let address = machine.address;
    let connect = || async move {
        let mut client = TcpStream::connect(address).await.unwrap();
        client.write_all(b"GET").await.unwrap();
        client
    };
    let mut held = Vec::new();
    let mut clients = Vec::new();
    for _ in 0..MAX_CONNECTIONS {
        clients.push(connect().await);
        held.push(machine.listener.accept().await.0);
    }
    let _excess = connect().await;
    assert!(
        tokio::time::timeout(Duration::from_millis(100), machine.listener.accept())
            .await
            .is_err()
    );
    drop(held.pop());
    let _new = connect().await;
    assert!(soon(machine.listener.accept()).await.is_ok());
}
