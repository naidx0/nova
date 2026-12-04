//! A relay on 127.0.0.1 whose certificate a root made for this run signed (`ca_der`): the one root a debug build with
//! seq-peer's `local-relay-ca` feature trusts in place of the public ones. HTTPS only, no QUIC port.
use iroh_relay::server::{CertConfig, RelayConfig, Server, ServerConfig, TlsConfig};
use std::net::Ipv4Addr;
use std::sync::Arc;

pub struct LocalRelay {
    /// `https://127.0.0.1:<port>`
    pub url: String,
    /// The root that signed the relay's certificate (DER).
    pub ca_der: Vec<u8>,
    /// The relay runs until this is dropped.
    _server: Server,
}

pub async fn start() -> Result<LocalRelay, String> {
    let (ca_der, server_config) = pki().map_err(|e| e.to_string())?;
    let mut relay = RelayConfig::new((Ipv4Addr::LOCALHOST, 0));
    relay.tls = Some(TlsConfig::new(
        (Ipv4Addr::LOCALHOST, 0),
        CertConfig::Manual { server_config },
    ));
    let mut config = ServerConfig::default();
    config.relay = Some(relay);
    let server = Server::spawn(config).await.map_err(|e| e.to_string())?;
    let at = server
        .https_addr()
        .ok_or("the relay has no https address")?;
    Ok(LocalRelay {
        url: format!("https://{at}"),
        ca_der,
        _server: server,
    })
}

/// A root made now and the relay's TLS config with a certificate it signed for the loopback addresses. A chain, not a
/// self-signed leaf: rustls takes only a CA as a root.
fn pki() -> Result<(Vec<u8>, rustls::ServerConfig), Box<dyn std::error::Error>> {
    use rcgen::{
        BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer,
        KeyPair, KeyUsagePurpose,
    };
    use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
    let ca_key = KeyPair::generate()?;
    let mut ca = CertificateParams::new(Vec::<String>::new())?;
    ca.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    ca.distinguished_name
        .push(DnType::CommonName, "Sequence local relay root");
    ca.key_usages = vec![
        KeyUsagePurpose::KeyCertSign,
        KeyUsagePurpose::DigitalSignature,
    ];
    let ca_cert = ca.self_signed(&ca_key)?;
    let key = KeyPair::generate()?;
    let mut leaf = CertificateParams::new(vec!["127.0.0.1".to_string(), "::1".to_string()])?;
    leaf.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    let cert = leaf.signed_by(&key, &Issuer::from_params(&ca, &ca_key))?;
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_protocol_versions(&[&rustls::version::TLS13])?
    .with_no_client_auth()
    .with_single_cert(
        vec![cert.der().clone(), ca_cert.der().clone()],
        PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der())),
    )?;
    Ok((ca_cert.der().to_vec(), config))
}
