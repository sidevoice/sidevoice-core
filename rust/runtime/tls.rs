//! The network listener's TLS: 1.3 only, with a certificate made from the node's identity key.
//!
//! A device pins that key when it pairs (its fingerprint travels in the pairing code), so the certificate says nothing
//! else worth reading: no host name, no address, and dates that never end. A client that connects to an address of this
//! machine must check that the certificate's key is the pinned one and that the handshake is signed by it, and must
//! ignore the rest.

use std::io;
use std::sync::Arc;

use rcgen::{CertificateParams, DistinguishedName, DnType, KeyPair};
use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::server::NoServerSessionStorage;
use rustls::ServerConfig;

use crate::control::devices::NodeIdentity;

fn invalid(error: impl std::error::Error + Send + Sync + 'static) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error)
}

pub(super) fn server_config(identity: &NodeIdentity) -> io::Result<Arc<ServerConfig>> {
    let key = identity.private_key_der()?;
    let key = PrivatePkcs8KeyDer::from(key.as_bytes().to_vec());
    let pair = KeyPair::try_from(&key).map_err(invalid)?;
    let mut params = CertificateParams::default();
    params.distinguished_name = DistinguishedName::new();
    params
        .distinguished_name
        .push(DnType::CommonName, "Sidevoice");
    let certificate = params.self_signed(&pair).map_err(invalid)?;
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let mut config = ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(invalid)?
        .with_no_client_auth()
        .with_single_cert(vec![certificate.der().clone()], PrivateKeyDer::Pkcs8(key))
        .map_err(invalid)?;
    // A resumed connection carries no certificate, so its client would check none: every connection is a full handshake.
    config.send_tls13_tickets = 0;
    config.session_storage = Arc::new(NoServerSessionStorage {});
    config.max_early_data_size = 0;
    Ok(Arc::new(config))
}
