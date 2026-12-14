/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use reqwest::header::{HeaderMap, HeaderValue, AUTHORIZATION, CONTENT_TYPE, USER_AGENT};
use ring::digest::{digest, SHA256};
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

pub struct CursorChecksumGenerator;

impl CursorChecksumGenerator {
    pub fn generate_hashed64_hex(input: &str, salt: &str) -> String {
        let combined = format!("{}{}", input, salt);
        let d = digest(&SHA256, combined.as_bytes());
        hex_encode(d.as_ref())
    }

    pub fn generate_cursor_checksum(machine_id: &str) -> String {
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let timestamp = now_ms / 1_000_000;

        let mut byte_array = [
            ((timestamp >> 40) & 0xFF) as u8,
            ((timestamp >> 32) & 0xFF) as u8,
            ((timestamp >> 24) & 0xFF) as u8,
            ((timestamp >> 16) & 0xFF) as u8,
            ((timestamp >> 8) & 0xFF) as u8,
            (timestamp & 0xFF) as u8,
        ];

        let mut t: u8 = 165;
        for (i, b) in byte_array.iter_mut().enumerate() {
            let scrambled = (*b ^ t).wrapping_add((i % 256) as u8);
            *b = scrambled;
            t = scrambled;
        }

        let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        let mut encoded = String::new();

        let mut i = 0;
        while i < byte_array.len() {
            let a = byte_array[i] as usize;
            let b = if i + 1 < byte_array.len() {
                byte_array[i + 1] as usize
            } else {
                0
            };
            let c = if i + 2 < byte_array.len() {
                byte_array[i + 2] as usize
            } else {
                0
            };

            encoded.push(alphabet[a >> 2] as char);
            encoded.push(alphabet[((a & 3) << 4) | (b >> 4)] as char);

            if i + 1 < byte_array.len() {
                encoded.push(alphabet[((b & 15) << 2) | (c >> 6)] as char);
            }
            if i + 2 < byte_array.len() {
                encoded.push(alphabet[c & 63] as char);
            }

            i += 3;
        }

        format!("{}{}", encoded, machine_id)
    }

    pub fn build_cursor_headers(
        access_token: &str,
        machine_id: Option<&str>,
        ghost_mode: bool,
    ) -> HeaderMap {
        let clean_token = if access_token.contains("::") {
            access_token.split("::").nth(1).unwrap_or(access_token)
        } else {
            access_token
        };

        let effective_machine_id = match machine_id {
            Some(id) if !id.is_empty() => id.to_string(),
            _ => Self::generate_hashed64_hex(clean_token, "machineId"),
        };

        let checksum = Self::generate_cursor_checksum(&effective_machine_id);
        let client_key = Self::generate_hashed64_hex(clean_token, "");
        let req_id = Uuid::new_v4().to_string();
        let session_id = Uuid::new_v5(&Uuid::NAMESPACE_DNS, clean_token.as_bytes()).to_string();

        let mut headers = HeaderMap::new();
        headers.insert(
            AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {}", clean_token))
                .unwrap_or(HeaderValue::from_static("")),
        );
        headers.insert(
            CONTENT_TYPE,
            HeaderValue::from_static("application/connect+proto"),
        );
        headers.insert(USER_AGENT, HeaderValue::from_static("connect-es/1.6.1"));
        headers.insert("connect-accept-encoding", HeaderValue::from_static("gzip"));
        headers.insert("connect-protocol-version", HeaderValue::from_static("1"));
        headers.insert(
            "x-amzn-trace-id",
            HeaderValue::from_str(&format!("Root={}", req_id))
                .unwrap_or(HeaderValue::from_static("")),
        );
        headers.insert(
            "x-client-key",
            HeaderValue::from_str(&client_key).unwrap_or(HeaderValue::from_static("")),
        );
        headers.insert(
            "x-cursor-checksum",
            HeaderValue::from_str(&checksum).unwrap_or(HeaderValue::from_static("")),
        );
        headers.insert(
            "x-cursor-client-version",
            HeaderValue::from_static("3.12.17"),
        );
        headers.insert(
            "x-cursor-client-commit",
            HeaderValue::from_static("0fb762053c34788bb7760d5673f8a6d4c8589d50"),
        );
        headers.insert("x-cursor-client-type", HeaderValue::from_static("ide"));
        headers.insert("x-cursor-client-os", HeaderValue::from_static("windows"));
        headers.insert("x-cursor-client-arch", HeaderValue::from_static("x64"));
        headers.insert(
            "x-cursor-client-device-type",
            HeaderValue::from_static("desktop"),
        );
        headers.insert(
            "x-ghost-mode",
            HeaderValue::from_static(if ghost_mode { "true" } else { "false" }),
        );
        headers.insert(
            "x-request-id",
            HeaderValue::from_str(&req_id).unwrap_or(HeaderValue::from_static("")),
        );
        headers.insert(
            "x-session-id",
            HeaderValue::from_str(&session_id).unwrap_or(HeaderValue::from_static("")),
        );

        headers
    }
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{:02x}", b));
    }
    s
}
