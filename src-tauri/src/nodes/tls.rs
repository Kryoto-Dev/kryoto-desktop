//! TLS to a node: a node on a home line has no domain, so it shows a
//! certificate it made itself. It is taken only when the SHA-256 of its public
//! key (the DER SubjectPublicKeyInfo) is the `tls_spki_sha256` its signed node
//! certificate names. No CA, name or date check: the pin is the whole trust,
//! and the handshake's own signature proves the node holds that key.
//! A node with a public certificate is pinned the same way.

use std::sync::Arc;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{verify_tls12_signature, verify_tls13_signature, CryptoProvider};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, Error, SignatureScheme};

#[derive(Debug)]
pub struct Pinned {
    spki_sha256: [u8; 32],
    provider: Arc<CryptoProvider>,
}

/// The SHA-256 of a certificate's SubjectPublicKeyInfo (with its outer SEQUENCE).
pub fn spki_sha256(cert: &CertificateDer<'_>) -> Option<[u8; 32]> {
    let parsed = webpki::EndEntityCert::try_from(cert).ok()?;
    let spki = parsed.subject_public_key_info();
    Some(kryoto_depot::id::sha256(spki.as_ref()))
}

impl ServerCertVerifier for Pinned {
    fn verify_server_cert(&self, end_entity: &CertificateDer<'_>, _intermediates: &[CertificateDer<'_>], _name: &ServerName<'_>, _ocsp: &[u8], _now: UnixTime) -> Result<ServerCertVerified, Error> {
        match spki_sha256(end_entity) {
            Some(got) if ring::constant_time::verify_slices_are_equal(&got, &self.spki_sha256).is_ok() => Ok(ServerCertVerified::assertion()),
            Some(_) => Err(Error::General("the node's key is not the one its certificate names".into())),
            None => Err(Error::General("the node's certificate does not read".into())),
        }
    }

    fn verify_tls12_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, Error> {
        verify_tls12_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn verify_tls13_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

/// A TLS config that takes only the certificate whose key hashes to `spki_sha256`.
pub fn pinned_config(spki_sha256: [u8; 32]) -> rustls::ClientConfig {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let verifier = Arc::new(Pinned { spki_sha256, provider: provider.clone() });
    let mut config = rustls::ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])
        .expect("TLS versions")
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth();
    config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    config
}

/// An HTTP client for one node: pinned, no redirects (a node never sends
/// one), no proxy (a proxy would see the pass; the pin makes it useless anyway).
pub fn client_for(spki_sha256: [u8; 32]) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .use_preconfigured_tls(pinned_config(spki_sha256))
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(std::time::Duration::from_secs(8))
        .user_agent(concat!("KryotoDesktop/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine as _;

    /// A self-signed P-256 certificate made with openssl for this test, and the
    /// SHA-256 of its public key as
    /// `openssl x509 -pubkey -noout | openssl pkey -pubin -outform der | sha256sum` gives it.
    const CERT: &str = "MIIBizCCATGgAwIBAgIUHm2za/fdeRqgxCS0yis9NrXogSIwCgYIKoZIzj0EAwIwGzEZMBcGA1UEAwwQa3J5b3RvLW5vZGUtdGVzdDAeFw0yNjEyMjYxOTQyMjBaFw0zNjEyMjMxOTQyMjBaMBsxGTAXBgNVBAMMEGtyeW90by1ub2RlLXRlc3QwWTATBgcqhkjOPQIBBggqhkjOPQMBBwNCAARUpddR6Un/jDhgutL349lBYV2IpOMC95wdWubQT2cOkixrTT1xz718Zq2ezckeFfPP0YxVnsgOMfxpsn9mC2tDo1MwUTAdBgNVHQ4EFgQUqpXVu/S6TYpICIttBiuBqJn+1tkwHwYDVR0jBBgwFoAUqpXVu/S6TYpICIttBiuBqJn+1tkwDwYDVR0TAQH/BAUwAwEB/zAKBggqhkjOPQQDAgNIADBFAiEA6VhkDwiI05o/Q2Kb93VHdrrJD13+7FQLktuzw0c7ixMCICq7gSO/KbbbwVekTCVDjE/PbOmnuZJcLEMAbRgPcehe";
    const PIN: &str = "e875fd9798981f676cb33b167e0fea33e950eef1d162fbcef1b5bc1d819bda28";

    fn pinned(pin: [u8; 32]) -> Pinned {
        Pinned { spki_sha256: pin, provider: Arc::new(rustls::crypto::ring::default_provider()) }
    }

    #[test]
    fn the_pin_is_the_public_keys_hash() {
        let der = CertificateDer::from(base64::engine::general_purpose::STANDARD.decode(CERT).unwrap());
        assert_eq!(spki_sha256(&der).map(hex::encode).as_deref(), Some(PIN));
        let name = ServerName::try_from("203.0.113.5").unwrap();
        let pin = kryoto_depot::nodes::key_from_hex(PIN).unwrap();
        assert!(pinned(pin).verify_server_cert(&der, &[], &name, &[], UnixTime::now()).is_ok());
        // Another pin, or something that is not a certificate: refused.
        assert!(pinned([0; 32]).verify_server_cert(&der, &[], &name, &[], UnixTime::now()).is_err());
        assert!(pinned(pin).verify_server_cert(&CertificateDer::from(vec![1u8, 2, 3]), &[], &name, &[], UnixTime::now()).is_err());
    }
}
