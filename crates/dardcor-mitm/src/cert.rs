/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use base64::{engine::general_purpose::STANDARD, Engine as _};
use ring::rand::{SecureRandom, SystemRandom};
use ring::signature::{Ed25519KeyPair, KeyPair};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use serde::{Deserialize, Serialize};
use std::net::IpAddr;
use std::path::Path;
use std::sync::Arc;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaCertificate {
    pub common_name: String,
    pub cert_pem: String,
    pub key_pem: String,
    pub expires_at: u64,
}

impl CaCertificate {
    pub fn cert_der(&self) -> Result<Vec<u8>, String> {
        decode_pem(&self.cert_pem)
    }

    pub fn key_der(&self) -> Result<Vec<u8>, String> {
        decode_pem(&self.key_pem)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LeafCertificate {
    pub host: String,
    pub cert_pem: String,
    pub key_pem: String,
    pub cert_der: Vec<u8>,
    pub key_der: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrustStoreCommand {
    pub program: String,
    pub args: Vec<String>,
}

fn decode_pem(pem: &str) -> Result<Vec<u8>, String> {
    let b64: String = pem
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("-----"))
        .collect();
    if b64.is_empty() {
        return Err("Empty PEM payload".to_string());
    }
    STANDARD
        .decode(b64.as_bytes())
        .map_err(|e| format!("Invalid PEM base64: {e}"))
}

fn der_len(len: usize) -> Vec<u8> {
    if len < 0x80 {
        vec![len as u8]
    } else if len <= 0xFF {
        vec![0x81, len as u8]
    } else {
        vec![0x82, (len >> 8) as u8, (len & 0xFF) as u8]
    }
}

fn der_tlv(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(1 + 3 + content.len());
    out.push(tag);
    out.extend_from_slice(&der_len(content.len()));
    out.extend_from_slice(content);
    out
}

fn der_sequence(parts: &[Vec<u8>]) -> Vec<u8> {
    let mut body = Vec::new();
    for p in parts {
        body.extend_from_slice(p);
    }
    der_tlv(0x30, &body)
}

fn der_set(parts: &[Vec<u8>]) -> Vec<u8> {
    let mut body = Vec::new();
    for p in parts {
        body.extend_from_slice(p);
    }
    der_tlv(0x31, &body)
}

fn der_bit_string(bytes: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(bytes.len() + 1);
    body.push(0x00);
    body.extend_from_slice(bytes);
    der_tlv(0x03, &body)
}

fn der_integer_positive(bytes: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(bytes.len() + 1);
    if bytes.is_empty() || (bytes[0] & 0x80) != 0 {
        body.push(0x00);
    }
    body.extend_from_slice(bytes);
    der_tlv(0x02, &body)
}

fn der_ed25519_alg_id() -> Vec<u8> {
    let oid = der_tlv(0x06, &[0x2B, 0x65, 0x70]);
    der_sequence(&[oid])
}

fn der_name_cn(cn: &str) -> Vec<u8> {
    let cn_oid = der_tlv(0x06, &[0x55, 0x04, 0x03]);
    let cn_val = der_tlv(0x0C, cn.as_bytes());
    let atv = der_sequence(&[cn_oid, cn_val]);
    let rdn = der_set(&[atv]);
    der_sequence(&[rdn])
}

fn der_validity() -> Vec<u8> {
    let not_before = der_tlv(0x17, b"260101000000Z");
    let not_after = der_tlv(0x17, b"360101000000Z");
    der_sequence(&[not_before, not_after])
}

fn der_basic_constraints_ca() -> Vec<u8> {
    let bc_oid = der_tlv(0x06, &[0x55, 0x1D, 0x13]);
    let critical = der_tlv(0x01, &[0xFF]);
    let bc_inner = der_sequence(&[der_tlv(0x01, &[0xFF])]);
    let bc_val = der_tlv(0x04, &bc_inner);
    let ext = der_sequence(&[bc_oid, critical, bc_val]);
    let exts = der_sequence(&[ext]);
    der_tlv(0xA3, &exts)
}

fn der_leaf_extensions(host: &str) -> Vec<u8> {
    let bc_oid = der_tlv(0x06, &[0x55, 0x1D, 0x13]);
    let bc_critical = der_tlv(0x01, &[0xFF]);
    let bc_inner = der_sequence(&[]);
    let bc_val = der_tlv(0x04, &bc_inner);
    let bc_ext = der_sequence(&[bc_oid, bc_critical, bc_val]);

    let san_oid = der_tlv(0x06, &[0x55, 0x1D, 0x11]);
    let san_entry = if let Ok(ip) = host.parse::<IpAddr>() {
        match ip {
            IpAddr::V4(v4) => der_tlv(0x87, &v4.octets()),
            IpAddr::V6(v6) => der_tlv(0x87, &v6.octets()),
        }
    } else {
        der_tlv(0x82, host.as_bytes())
    };
    let san_inner = der_sequence(&[san_entry]);
    let san_val = der_tlv(0x04, &san_inner);
    let san_ext = der_sequence(&[san_oid, san_val]);

    let eku_oid = der_tlv(0x06, &[0x55, 0x1D, 0x25]);
    let server_auth_oid = der_tlv(0x06, &[0x2B, 0x06, 0x01, 0x05, 0x05, 0x07, 0x03, 0x01]);
    let eku_inner = der_sequence(&[server_auth_oid]);
    let eku_val = der_tlv(0x04, &eku_inner);
    let eku_ext = der_sequence(&[eku_oid, eku_val]);

    let exts = der_sequence(&[bc_ext, san_ext, eku_ext]);
    der_tlv(0xA3, &exts)
}

fn encode_pem(label: &str, der: &[u8]) -> String {
    let b64 = STANDARD.encode(der);
    let mut out = format!("-----BEGIN {}-----\n", label);
    for chunk in b64.as_bytes().chunks(64) {
        if let Ok(line) = std::str::from_utf8(chunk) {
            out.push_str(line);
            out.push('\n');
        }
    }
    out.push_str(&format!("-----END {}-----\n", label));
    out
}

pub struct CaManager;

impl CaManager {
    pub fn generate_self_signed(common_name: &str) -> CaCertificate {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let expires_at = now + (10 * 365 * 24 * 3600);

        let rng = SystemRandom::new();
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).expect("Ed25519 key generation failed");
        let key_pair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).expect("Invalid Ed25519 PKCS#8");

        let mut serial_bytes = [0u8; 16];
        let _ = rng.fill(&mut serial_bytes);
        serial_bytes[0] &= 0x7F;
        if serial_bytes[0] == 0 {
            serial_bytes[0] = 0x01;
        }

        let version_v3 = der_tlv(0xA0, &der_integer_positive(&[0x02]));
        let serial = der_integer_positive(&serial_bytes);
        let alg_id = der_ed25519_alg_id();
        let name = der_name_cn(common_name);
        let validity = der_validity();
        let spki = der_sequence(&[
            der_ed25519_alg_id(),
            der_bit_string(key_pair.public_key().as_ref()),
        ]);
        let extensions = der_basic_constraints_ca();

        let tbs = der_sequence(&[
            version_v3,
            serial,
            alg_id.clone(),
            name.clone(),
            validity,
            name,
            spki,
            extensions,
        ]);

        let sig = key_pair.sign(&tbs);
        let cert_der = der_sequence(&[tbs, alg_id, der_bit_string(sig.as_ref())]);

        CaCertificate {
            common_name: common_name.to_string(),
            cert_pem: encode_pem("CERTIFICATE", &cert_der),
            key_pem: encode_pem("PRIVATE KEY", pkcs8.as_ref()),
            expires_at,
        }
    }

    pub fn save_to_dir<P: AsRef<Path>>(cert: &CaCertificate, dir: P) -> std::io::Result<()> {
        let root = dir.as_ref();
        std::fs::create_dir_all(root)?;
        std::fs::write(root.join("ca.crt"), &cert.cert_pem)?;
        std::fs::write(root.join("ca.key"), &cert.key_pem)?;
        Ok(())
    }

    pub fn generate_leaf_cert(ca: &CaCertificate, host: &str) -> Result<LeafCertificate, String> {
        let clean_host = host.split(':').next().unwrap_or(host).trim();
        if clean_host.is_empty() {
            return Err("Host cannot be empty".to_string());
        }

        let ca_key_der = ca.key_der()?;
        let ca_key_pair = Ed25519KeyPair::from_pkcs8(&ca_key_der)
            .map_err(|e| format!("Invalid CA PKCS#8 key: {e}"))?;

        let rng = SystemRandom::new();
        let leaf_pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng)
            .map_err(|e| format!("Leaf key generation failed: {e}"))?;
        let leaf_key_pair = Ed25519KeyPair::from_pkcs8(leaf_pkcs8.as_ref())
            .map_err(|e| format!("Invalid leaf PKCS#8 key: {e}"))?;

        let mut serial_bytes = [0u8; 16];
        let _ = rng.fill(&mut serial_bytes);
        serial_bytes[0] &= 0x7F;
        if serial_bytes[0] == 0 {
            serial_bytes[0] = 0x01;
        }

        let version_v3 = der_tlv(0xA0, &der_integer_positive(&[0x02]));
        let serial = der_integer_positive(&serial_bytes);
        let alg_id = der_ed25519_alg_id();
        let issuer = der_name_cn(&ca.common_name);
        let validity = der_validity();
        let subject = der_name_cn(clean_host);
        let spki = der_sequence(&[
            der_ed25519_alg_id(),
            der_bit_string(leaf_key_pair.public_key().as_ref()),
        ]);
        let extensions = der_leaf_extensions(clean_host);

        let tbs = der_sequence(&[
            version_v3,
            serial,
            alg_id.clone(),
            issuer,
            validity,
            subject,
            spki,
            extensions,
        ]);

        let sig = ca_key_pair.sign(&tbs);
        let cert_der = der_sequence(&[tbs, alg_id, der_bit_string(sig.as_ref())]);
        let key_der = leaf_pkcs8.as_ref().to_vec();

        Ok(LeafCertificate {
            host: clean_host.to_string(),
            cert_pem: encode_pem("CERTIFICATE", &cert_der),
            key_pem: encode_pem("PRIVATE KEY", &key_der),
            cert_der,
            key_der,
        })
    }

    pub fn build_server_config(
        ca: &CaCertificate,
        host: &str,
    ) -> Result<Arc<rustls::ServerConfig>, String> {
        let leaf = Self::generate_leaf_cert(ca, host)?;
        let ca_der = ca.cert_der()?;
        let certs = vec![
            CertificateDer::from(leaf.cert_der),
            CertificateDer::from(ca_der),
        ];
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(leaf.key_der));
        let cfg = rustls::ServerConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("TLS protocol version error: {e}"))?
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .map_err(|e| format!("TLS server config error: {e}"))?;
        Ok(Arc::new(cfg))
    }

    pub fn trust_store_install_command(cert_path: &Path, os: &str) -> TrustStoreCommand {
        let path_str = cert_path.to_string_lossy().to_string();
        match os.to_ascii_lowercase().as_str() {
            "windows" => TrustStoreCommand {
                program: "certutil".to_string(),
                args: vec![
                    "-addstore".to_string(),
                    "-user".to_string(),
                    "Root".to_string(),
                    path_str,
                ],
            },
            "macos" => TrustStoreCommand {
                program: "security".to_string(),
                args: vec![
                    "add-trusted-cert".to_string(),
                    "-d".to_string(),
                    "-r".to_string(),
                    "trustRoot".to_string(),
                    "-k".to_string(),
                    "/Library/Keychains/System.keychain".to_string(),
                    path_str,
                ],
            },
            _ => TrustStoreCommand {
                program: "update-ca-certificates".to_string(),
                args: vec![],
            },
        }
    }

    pub fn trust_store_install_command_current_os(cert_path: &Path) -> TrustStoreCommand {
        Self::trust_store_install_command(cert_path, std::env::consts::OS)
    }
}
