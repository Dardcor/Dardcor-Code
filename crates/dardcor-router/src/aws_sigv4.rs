/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use ring::digest::{digest, SHA256};
use ring::hmac::{sign, Key, HMAC_SHA256};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AwsCredentials {
    pub access_key_id: String,
    pub secret_access_key: String,
    pub session_token: Option<String>,
}

pub struct AwsSigv4Signer;

impl AwsSigv4Signer {
    fn hmac_sha256(key: &[u8], data: &[u8]) -> Vec<u8> {
        let s_key = Key::new(HMAC_SHA256, key);
        let tag = sign(&s_key, data);
        tag.as_ref().to_vec()
    }

    pub fn sha256_hex(data: &[u8]) -> String {
        let d = digest(&SHA256, data);
        hex::encode(d.as_ref())
    }

    pub fn derive_signing_key(secret: &str, date: &str, region: &str, service: &str) -> Vec<u8> {
        let k_secret = format!("AWS4{}", secret);
        let k_date = Self::hmac_sha256(k_secret.as_bytes(), date.as_bytes());
        let k_region = Self::hmac_sha256(&k_date, region.as_bytes());
        let k_service = Self::hmac_sha256(&k_region, service.as_bytes());
        Self::hmac_sha256(&k_service, b"aws4_request")
    }

    pub fn build_authorization_header(
        access_key: &str,
        date_stamp: &str,
        region: &str,
        service: &str,
        signed_headers: &str,
        signature: &str,
    ) -> String {
        format!(
            "AWS4-HMAC-SHA256 Credential={}/{}/{}/{}/aws4_request, SignedHeaders={}, Signature={}",
            access_key, date_stamp, region, service, signed_headers, signature
        )
    }

    pub fn calculate_signature(signing_key: &[u8], string_to_sign: &str) -> String {
        let sig_bytes = Self::hmac_sha256(signing_key, string_to_sign.as_bytes());
        hex::encode(sig_bytes)
    }
}

mod hex {
    pub fn encode<T: AsRef<[u8]>>(data: T) -> String {
        data.as_ref()
            .iter()
            .map(|b| format!("{:02x}", b))
            .collect()
    }
}
