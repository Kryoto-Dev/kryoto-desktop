//! TLS without a domain (NODES-SPEC.md, "Node certificate", TLS).
//!
//! A node or a sharer on a home line makes its own self-signed certificate. Nobody trusts
//! it for its issuer: Desktop and other nodes accept it only when the SHA-256
//! of its SubjectPublicKeyInfo equals `tls_spki_sha256` in a node certificate
//! the directory key signed. This module makes the certificate, reads a
//! certificate's SPKI, and builds the server's and the pinned client's rustls
//! configurations.

use std::sync::Arc;

use ring::digest::{digest, SHA256};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};

/// This machine's own certificate and its private key (PKCS#8, wiped on drop).
pub struct OwnCert {
    pub cert_der: Vec<u8>,
    pub key_pkcs8: zeroize::Zeroizing<Vec<u8>>,
}

/// A new self-signed certificate (ECDSA P-256), valid for two years. Its
/// names are fixed (`kryoto-node.invalid`, CN "Kryoto Node") for nodes and
/// sharers alike: nobody checks them, only the pinned SPKI counts.
pub fn make_self_signed() -> Result<OwnCert, String> {
    let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).map_err(|e| e.to_string())?;
    let mut params = rcgen::CertificateParams::new(vec!["kryoto-node.invalid".to_string()]).map_err(|e| e.to_string())?;
    params.distinguished_name.push(rcgen::DnType::CommonName, "Kryoto Node");
    let now = std::time::SystemTime::now();
    params.not_before = (now - std::time::Duration::from_secs(86_400)).into();
    params.not_after = (now + std::time::Duration::from_secs(2 * 365 * 86_400)).into();
    let cert = params.self_signed(&key).map_err(|e| e.to_string())?;
    Ok(OwnCert { cert_der: cert.der().to_vec(), key_pkcs8: zeroize::Zeroizing::new(key.serialize_der()) })
}

/// Reads one DER element at the start of `b`: (tag, header length, content length).
fn der_element(b: &[u8]) -> Option<(u8, usize, usize)> {
    let tag = *b.first()?;
    let first = *b.get(1)? as usize;
    let (hlen, len) = if first < 0x80 {
        (2, first)
    } else {
        let n = first & 0x7f;
        if n == 0 || n > 4 {
            return None;
        }
        let mut len = 0usize;
        for i in 0..n {
            len = (len << 8) | *b.get(2 + i)? as usize;
        }
        (2 + n, len)
    };
    (hlen.checked_add(len)? <= b.len()).then_some((tag, hlen, len))
}

/// The SubjectPublicKeyInfo of an X.509 certificate, as its DER bytes.
pub fn spki_of(cert: &[u8]) -> Option<&[u8]> {
    // Certificate ::= SEQUENCE { tbsCertificate, ... }
    let (t, h, _) = der_element(cert)?;
    if t != 0x30 {
        return None;
    }
    let tbs_all = &cert[h..];
    let (t, h, l) = der_element(tbs_all)?;
    if t != 0x30 {
        return None;
    }
    let mut rest = &tbs_all[h..h + l];
    // [0] version (optional), serial, signature, issuer, validity, subject, SPKI.
    if rest.first() == Some(&0xa0) {
        let (_, h, l) = der_element(rest)?;
        rest = &rest[h + l..];
    }
    for _ in 0..5 {
        let (_, h, l) = der_element(rest)?;
        rest = &rest[h + l..];
    }
    let (t, h, l) = der_element(rest)?;
    (t == 0x30).then(|| &rest[..h + l])
}

/// What a node certificate pins: SHA-256 of the SPKI, lowercase hex.
pub fn spki_sha256_hex(cert: &[u8]) -> Option<String> {
    spki_of(cert).map(|s| hex::encode(digest(&SHA256, s)))
}

/// The crypto provider every config here uses. Install it as the process
/// default once at start (`(*provider()).clone().install_default()`).
///
/// ring, as kryoto-depot and Desktop use (rustls 0.23.48 marks it deprecated
/// for lacking post-quantum key exchange; aws-lc-rs would add a C toolchain).
#[allow(deprecated)]
pub fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// The server's TLS config for `own`, offering HTTP/2 and HTTP/1.1.
pub fn server_config(own: &OwnCert) -> Result<rustls::ServerConfig, String> {
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(own.key_pkcs8.to_vec()));
    let mut cfg = rustls::ServerConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_no_client_auth()
        .with_single_cert(vec![CertificateDer::from(own.cert_der.clone())], key)
        .map_err(|e| e.to_string())?;
    cfg.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    Ok(cfg)
}

/// Accepts exactly the certificates whose SPKI hashes to one of the pins.
#[derive(Debug)]
pub struct PinnedVerifier {
    pins: Vec<String>,
    provider: Arc<rustls::crypto::CryptoProvider>,
}

impl PinnedVerifier {
    pub fn new(pins: Vec<String>) -> Self {
        PinnedVerifier { pins, provider: provider() }
    }
}

impl ServerCertVerifier for PinnedVerifier {
    fn verify_server_cert(&self, end: &CertificateDer<'_>, _: &[CertificateDer<'_>], _: &ServerName<'_>, _: &[u8], _: UnixTime) -> Result<ServerCertVerified, rustls::Error> {
        match spki_sha256_hex(end.as_ref()) {
            Some(h) if self.pins.iter().any(|p| p == &h) => Ok(ServerCertVerified::assertion()),
            _ => Err(rustls::Error::General("certificate not pinned by the directory".into())),
        }
    }
    fn verify_tls12_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }
    fn verify_tls13_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

/// An HTTP client that talks only to a node whose certificate matches `pin`
/// (the hex `tls_spki_sha256` of its node certificate), sending `user_agent`.
pub fn pinned_client(pin: &str, user_agent: &str) -> Result<reqwest::Client, String> {
    let cfg = rustls::ClientConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(PinnedVerifier::new(vec![pin.to_string()])))
        .with_no_client_auth();
    reqwest::Client::builder()
        .use_preconfigured_tls(cfg)
        .user_agent(user_agent)
        .connect_timeout(std::time::Duration::from_secs(10))
        .timeout(std::time::Duration::from_secs(120))
        .build()
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_spki_read_from_the_certificate_is_the_key_it_was_made_with() {
        let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
        let params = rcgen::CertificateParams::new(vec!["x.invalid".to_string()]).unwrap();
        let cert = params.self_signed(&key).unwrap();
        assert_eq!(spki_of(cert.der()).unwrap(), key.public_key_der().as_slice());
        assert_eq!(spki_sha256_hex(cert.der()).unwrap().len(), 64);
    }

    #[test]
    fn junk_is_not_a_certificate() {
        assert!(spki_of(&[]).is_none());
        assert!(spki_of(&[0x30, 0x82, 0xff, 0xff]).is_none());
        assert!(spki_of(&[0x30, 0x03, 0x30, 0x01, 0x00]).is_none());
        let made = make_self_signed().unwrap();
        for cut in [1, 10, made.cert_der.len() / 2] {
            assert!(spki_of(&made.cert_der[..cut]).is_none(), "{cut}");
        }
    }

    #[test]
    fn the_pinned_verifier_accepts_only_its_pin() {
        let a = make_self_signed().unwrap();
        let b = make_self_signed().unwrap();
        let v = PinnedVerifier::new(vec![spki_sha256_hex(&a.cert_der).unwrap()]);
        let name = ServerName::try_from("kryoto-node.invalid").unwrap();
        assert!(v.verify_server_cert(&CertificateDer::from(a.cert_der.clone()), &[], &name, &[], UnixTime::now()).is_ok());
        assert!(v.verify_server_cert(&CertificateDer::from(b.cert_der.clone()), &[], &name, &[], UnixTime::now()).is_err());
        assert!(server_config(&a).is_ok());
    }
}
