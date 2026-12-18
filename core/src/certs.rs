// A CA per state directory and leaf certificates per host, for the HTTPS the
// proxy decrypts.  Built with rcgen, so that no OpenSSL command is needed.
// SPDX-License-Identifier: MIT

use std::collections::HashMap;
use std::fs;
use std::io::{self, Write};
use std::net::IpAddr;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::{Arc, Mutex};

use rcgen::{BasicConstraints, CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer,
            KeyIdMethod, KeyPair, KeyUsagePurpose, SanType, SerialNumber, PKCS_ECDSA_P256_SHA256};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::ServerConfig;

use crate::policy::is_ip;
use crate::util::{mkdir_p, now_ms, random_bytes, random_hex};

const DAY_MS: u64 = 86_400_000;

fn invalid(e: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, e.to_string())
}

/// O=gbx, and CN if given: each in its own RDN, as UTF8String.
fn name(cn: Option<&str>) -> DistinguishedName {
    let mut dn = DistinguishedName::new();
    dn.push(DnType::OrganizationName, "gbx");
    if let Some(cn) = cn {
        dn.push(DnType::CommonName, cn);
    }
    dn
}

/// Valid from an hour ago (clocks differ) for DAYS days.
fn params(subject: DistinguishedName, days: u64) -> io::Result<CertificateParams> {
    let mut p = CertificateParams::default();
    let now = now_ms();
    let time = |ms: u64| time::OffsetDateTime::from_unix_timestamp((ms / 1000) as i64).map_err(invalid);
    p.not_before = time(now - 3_600_000)?;
    p.not_after = time(now + days * DAY_MS)?;
    let mut serial = random_bytes(16);
    serial[0] = (serial[0] & 0x7f) | 0x40;
    p.serial_number = Some(SerialNumber::from_slice(&serial));
    p.distinguished_name = subject;
    p.use_authority_key_identifier_extension = true;
    Ok(p)
}

/// The SHA-1 of the public key's point (RFC 5280's first method), as gbx in
/// JavaScript made them, so that certificates of either name keys alike.
fn key_id(key: &KeyPair) -> KeyIdMethod {
    let digest = ring::digest::digest(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY, key.public_key_raw());
    KeyIdMethod::PreSpecified(digest.as_ref().to_vec())
}

fn ca_params() -> io::Result<CertificateParams> {
    let mut p = params(name(Some("gbx sandbox proxy CA")), 3650)?;
    p.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    p.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    Ok(p)
}

/// One DER element: (tag, contents, rest).
fn tlv(data: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let tag = *data.first()?;
    let first = *data.get(1)? as usize;
    let (len, start) = if first < 0x80 {
        (first, 2)
    } else {
        let n = first & 0x7f;
        if n == 0 || n > 4 {
            return None;
        }
        let len = data.get(2..2 + n)?.iter().fold(0usize, |a, b| a << 8 | *b as usize);
        (len, 2 + n)
    };
    let end = start.checked_add(len)?;
    Some((tag, data.get(start..end)?, &data[end..]))
}

/// The subject key identifier of the certificate DER, which leaves name as
/// their authority key identifier: whatever made the CA, it is what the CA
/// says.
fn subject_key_id(der: &[u8]) -> Option<Vec<u8>> {
    const SKI: &[u8] = &[0x55, 0x1d, 0x0e];
    let (_, cert, _) = tlv(der)?;
    let (_, mut tbs, _) = tlv(cert)?;
    while !tbs.is_empty() {
        let (tag, body, rest) = tlv(tbs)?;
        tbs = rest;
        if tag != 0xa3 {
            continue;
        }
        let (_, mut exts, _) = tlv(body)?;
        while !exts.is_empty() {
            let (_, ext, rest) = tlv(exts)?;
            exts = rest;
            let (_, oid, mut more) = tlv(ext)?;
            if oid != SKI {
                continue;
            }
            loop {
                let (tag, value, rest) = tlv(more)?;
                if tag == 0x04 {
                    return Some(tlv(value)?.1.to_vec());
                }
                more = rest;
            }
        }
    }
    None
}

/// The certificate's base64 between PEM armour, as DER.
fn pem_der(pem: &str) -> Option<Vec<u8>> {
    let body = pem.split("-----BEGIN CERTIFICATE-----").nth(1)?.split("-----END CERTIFICATE-----").next()?;
    let der = crate::util::base64_decode_lenient(body);
    (!der.is_empty()).then_some(der)
}

pub struct Ca {
    issuer: Issuer<'static, KeyPair>,
    cert_pem: String,
    cert_der: CertificateDer<'static>,
}

impl Ca {
    /// The CA certificate, PEM, which sandboxes trust.
    pub fn cert_pem(&self) -> &str {
        &self.cert_pem
    }

    pub fn cert_der(&self) -> &CertificateDer<'static> {
        &self.cert_der
    }
}

/// STATE/.proxy/ca.pem holds the CA's key and certificate; created
/// atomically, so that proxies started at once agree on one.
pub fn load_ca(state: &Path) -> io::Result<Ca> {
    let dir = state.join(".proxy");
    let file = dir.join("ca.pem");
    mkdir_p(&dir, 0o700)?;
    if !file.exists() {
        let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).map_err(invalid)?;
        let mut p = ca_params()?;
        p.key_identifier_method = key_id(&key);
        let cert = p.self_signed(&key).map_err(invalid)?;
        let pem = key.serialize_pem() + &cert.pem();
        let tmp = dir.join(format!("ca.pem.{}.{}", std::process::id(), random_hex(4)));
        let mut f = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
        f.write_all(pem.as_bytes())?;
        drop(f);
        let linked = fs::hard_link(&tmp, &file);
        let _ = fs::remove_file(&tmp);
        if let Err(e) = linked {
            if e.kind() != io::ErrorKind::AlreadyExists {
                return Err(e);
            }
        }
    }
    let pem = fs::read_to_string(&file)?;
    let cert_pem = pem.find("-----BEGIN CERTIFICATE-----").map(|i| pem[i..].to_string())
        .ok_or_else(|| invalid(format!("{}: no certificate", file.display())))?;
    let key = KeyPair::from_pem(&pem).map_err(|e| invalid(format!("{}: {e}", file.display())))?;
    let der = pem_der(&cert_pem).ok_or_else(|| invalid(format!("{}: bad certificate", file.display())))?;
    let mut params = ca_params()?;
    if let Some(id) = subject_key_id(&der) {
        params.key_identifier_method = KeyIdMethod::PreSpecified(id);
    }
    Ok(Ca { issuer: Issuer::new(params, key), cert_pem, cert_der: CertificateDer::from(der) })
}

/// rustls with ring.  Deprecated since rustls 0.23.48 for lacking
/// post-quantum key exchange, which only the aws-lc-rs provider has; ring is
/// far simpler to build and package.
#[allow(deprecated)]
pub fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// A host's certificate chain, and the TLS settings that present it.
pub struct Leaf {
    pub chain: Vec<CertificateDer<'static>>,
    pub config: Arc<ServerConfig>,
}

/// Leaf certificates, one key for all of them, made when first asked for and
/// kept for a week (they are valid for 30 days).
pub struct Leaves {
    ca: Arc<Ca>,
    key: KeyPair,
    cache: Mutex<HashMap<String, (Arc<Leaf>, u64)>>,
}

impl Leaves {
    pub fn new(ca: Arc<Ca>) -> io::Result<Leaves> {
        let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).map_err(invalid)?;
        Ok(Leaves { ca, key, cache: Mutex::new(HashMap::new()) })
    }

    pub fn get(&self, host: &str) -> Result<Arc<Leaf>, String> {
        let now = now_ms();
        if let Some((leaf, expires)) = self.cache.lock().unwrap().get(host) {
            if *expires > now {
                return Ok(leaf.clone());
            }
        }
        let leaf = Arc::new(self.make(host)?);
        self.cache.lock().unwrap().insert(host.to_string(), (leaf.clone(), now + 7 * DAY_MS));
        Ok(leaf)
    }

    fn make(&self, host: &str) -> Result<Leaf, String> {
        let mut p = params(name((host.chars().count() <= 64).then_some(host)), 30).map_err(|e| e.to_string())?;
        p.is_ca = IsCa::ExplicitNoCa;
        p.key_identifier_method = key_id(&self.key);
        p.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        p.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        p.subject_alt_names = vec![if is_ip(host) != 0 {
            let ip: IpAddr = host.split('%').next().unwrap_or("").parse().map_err(|_| format!("bad address {host}"))?;
            SanType::IpAddress(ip)
        } else {
            SanType::DnsName(host.to_string().try_into().map_err(|e| format!("bad host name {host}: {e}"))?)
        }];
        let cert = p.signed_by(&self.key, &self.ca.issuer).map_err(|e| e.to_string())?;
        let chain = vec![cert.der().clone(), self.ca.cert_der.clone()];
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(self.key.serialize_der()));
        let mut config = ServerConfig::builder_with_provider(provider())
            .with_safe_default_protocol_versions().map_err(|e| e.to_string())?
            .with_no_client_auth()
            .with_single_cert(chain.clone(), key).map_err(|e| e.to_string())?;
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        Ok(Leaf { chain, config: Arc::new(config) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_subject_key_id() {
        let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap();
        let p = ca_params().unwrap();
        let expected = p.key_identifier(&key);
        let cert = p.self_signed(&key).unwrap();
        assert_eq!(subject_key_id(cert.der()), Some(expected));
        assert_eq!(pem_der(&cert.pem()).as_deref(), Some(&cert.der()[..]));
    }
}
