/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use base64::{engine::general_purpose::STANDARD as B64_STD, Engine as _};
use reqwest::header::{
    HeaderMap, HeaderValue, AUTHORIZATION, CONTENT_TYPE, ORIGIN, REFERER, USER_AGENT,
};
use serde::{Deserialize, Serialize};

pub const DEEPSEEK_WEB_BASE: &str = "https://chat.deepseek.com";
pub const DEEPSEEK_COMPLETION_URL: &str = "https://chat.deepseek.com/api/v0/chat/completion";
pub const DEEPSEEK_POW_CHALLENGE_URL: &str =
    "https://chat.deepseek.com/api/v0/chat/create_pow_challenge";

const SHA3_256_RATE_BYTES: usize = 136;
const SHA3_DOMAIN_SUFFIX: u8 = 0x06;
const MAX_POW_DIFFICULTY: u64 = 10_000_000;

const KECCAK_ROTATIONS: [u32; 25] = [
    0, 1, 62, 28, 27, 36, 44, 6, 55, 20, 3, 10, 43, 25, 39, 41, 45, 15, 21, 8, 18, 2, 61, 56, 14,
];

const KECCAK_ROUND_CONSTANTS: [u64; 24] = [
    0x0000_0000_0000_0001,
    0x0000_0000_0000_8082,
    0x8000_0000_0000_808a,
    0x8000_0000_8000_8000,
    0x0000_0000_0000_808b,
    0x0000_0000_8000_0001,
    0x8000_0000_8000_8081,
    0x8000_0000_0000_8009,
    0x0000_0000_0000_008a,
    0x0000_0000_0000_0088,
    0x0000_0000_8000_8009,
    0x0000_0000_8000_000a,
    0x0000_0000_8000_808b,
    0x8000_0000_0000_008b,
    0x8000_0000_0000_8089,
    0x8000_0000_0000_8003,
    0x8000_0000_0000_8002,
    0x8000_0000_0000_0080,
    0x0000_0000_0000_800a,
    0x8000_0000_8000_000a,
    0x8000_0000_8000_8081,
    0x8000_0000_0000_8080,
    0x0000_0000_8000_0001,
    0x8000_0000_8000_8008,
];

fn keccak_p1600_rounds(state: &mut [u64; 25], round_count: usize) {
    let first_round = KECCAK_ROUND_CONSTANTS.len().saturating_sub(round_count);
    for &rc in &KECCAK_ROUND_CONSTANTS[first_round..] {
        let mut c = [0u64; 5];
        for x in 0..5 {
            c[x] = state[x] ^ state[x + 5] ^ state[x + 10] ^ state[x + 15] ^ state[x + 20];
        }
        let mut d = [0u64; 5];
        for x in 0..5 {
            d[x] = c[(x + 4) % 5] ^ c[(x + 1) % 5].rotate_left(1);
        }
        for y in 0..5 {
            for x in 0..5 {
                state[x + 5 * y] ^= d[x];
            }
        }
        let mut b = [0u64; 25];
        for y in 0..5 {
            for x in 0..5 {
                let lane = x + 5 * y;
                let dx = y;
                let dy = (2 * x + 3 * y) % 5;
                b[dx + 5 * dy] = state[lane].rotate_left(KECCAK_ROTATIONS[lane]);
            }
        }
        for y in 0..5 {
            let row = 5 * y;
            for x in 0..5 {
                state[x + row] = b[x + row] ^ ((!b[((x + 1) % 5) + row]) & b[((x + 2) % 5) + row]);
            }
        }
        state[0] ^= rc;
    }
}

pub fn deepseek_hash_v1(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut state = [0u64; 25];
    let mut offset = 0usize;

    while offset + SHA3_256_RATE_BYTES <= bytes.len() {
        for i in 0..SHA3_256_RATE_BYTES {
            state[i / 8] ^= (bytes[offset + i] as u64) << ((i % 8) * 8);
        }
        keccak_p1600_rounds(&mut state, 23);
        offset += SHA3_256_RATE_BYTES;
    }

    let mut block = [0u8; SHA3_256_RATE_BYTES];
    let rem = bytes.len() - offset;
    block[..rem].copy_from_slice(&bytes[offset..]);
    block[rem] ^= SHA3_DOMAIN_SUFFIX;
    block[SHA3_256_RATE_BYTES - 1] ^= 0x80;

    for (i, &b) in block.iter().enumerate() {
        state[i / 8] ^= (b as u64) << ((i % 8) * 8);
    }
    keccak_p1600_rounds(&mut state, 23);

    let mut out = String::with_capacity(64);
    for i in 0..32 {
        let byte = ((state[i / 8] >> ((i % 8) * 8)) & 0xFF) as u8;
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeepSeekPowChallenge {
    pub algorithm: String,
    pub challenge: String,
    pub salt: String,
    pub difficulty: u64,
    pub expire_at: u64,
    pub signature: String,
    pub target_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeepSeekPowResponse {
    pub algorithm: String,
    pub challenge: String,
    pub salt: String,
    pub answer: u64,
    pub signature: String,
    pub target_path: String,
}

pub fn solve_deepseek_pow_nonce(
    algorithm: &str,
    challenge: &str,
    salt: &str,
    difficulty: u64,
    expire_at: u64,
) -> Result<u64, String> {
    if algorithm != "DeepSeekHashV1" {
        return Err(format!("Unsupported DeepSeek PoW algorithm: {algorithm}"));
    }
    if challenge.len() != 64 || !challenge.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("DeepSeek PoW challenge must be a 64-char hex digest".to_string());
    }
    if salt.is_empty() || salt.len() > 1024 {
        return Err("DeepSeek PoW salt must be 1..=1024 characters".to_string());
    }
    if difficulty == 0 || difficulty > MAX_POW_DIFFICULTY {
        return Err(format!(
            "DeepSeek PoW difficulty must be between 1 and {MAX_POW_DIFFICULTY}"
        ));
    }

    let target = challenge.to_ascii_lowercase();
    let prefix = format!("{salt}_{expire_at}_");
    for nonce in 0..difficulty {
        let candidate = format!("{prefix}{nonce}");
        if deepseek_hash_v1(&candidate) == target {
            return Ok(nonce);
        }
    }
    Err("DeepSeek PoW solver exhausted difficulty budget".to_string())
}

pub fn solve_deepseek_pow(challenge: &DeepSeekPowChallenge) -> Result<String, String> {
    let answer = solve_deepseek_pow_nonce(
        &challenge.algorithm,
        &challenge.challenge,
        &challenge.salt,
        challenge.difficulty,
        challenge.expire_at,
    )?;
    let payload = DeepSeekPowResponse {
        algorithm: challenge.algorithm.clone(),
        challenge: challenge.challenge.clone(),
        salt: challenge.salt.clone(),
        answer,
        signature: challenge.signature.clone(),
        target_path: challenge.target_path.clone(),
    };
    let json = serde_json::to_vec(&payload).map_err(|e| format!("PoW JSON error: {e}"))?;
    Ok(B64_STD.encode(&json))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeepSeekCompletionPayload {
    pub chat_session_id: String,
    pub parent_message_id: Option<String>,
    pub prompt: String,
    pub ref_file_ids: Vec<String>,
    pub thinking_enabled: bool,
    pub search_enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeepSeekWebResponseChunk {
    pub content: String,
    pub reasoning_content: Option<String>,
    pub finish_reason: Option<String>,
}

pub struct DeepSeekWebClient;

impl DeepSeekWebClient {
    pub fn build_pow_challenge_request(target_path: &str) -> serde_json::Value {
        serde_json::json!({ "target_path": target_path })
    }

    pub fn build_headers_with_pow(user_token: &str, pow_response: Option<&str>) -> HeaderMap {
        let mut headers = Self::build_headers(user_token);
        if let Some(pow) = pow_response {
            if let Ok(val) = HeaderValue::from_str(pow) {
                headers.insert("X-Ds-Pow-Response", val);
            }
        }
        headers
    }

    pub fn build_headers(user_token: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(
            USER_AGENT,
            HeaderValue::from_static("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/149.0.0.0 Safari/537.36"),
        );
        headers.insert(ORIGIN, HeaderValue::from_static(DEEPSEEK_WEB_BASE));
        headers.insert(
            REFERER,
            HeaderValue::from_static("https://chat.deepseek.com/"),
        );
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        headers.insert("X-Client-Platform", HeaderValue::from_static("web"));
        headers.insert("X-Client-Version", HeaderValue::from_static("2.0.0"));

        if let Ok(val) = HeaderValue::from_str(&format!("Bearer {}", user_token)) {
            headers.insert(AUTHORIZATION, val);
        }

        headers
    }

    pub fn build_payload(
        session_id: &str,
        parent_id: Option<&str>,
        prompt: &str,
        thinking: bool,
        search: bool,
    ) -> DeepSeekCompletionPayload {
        DeepSeekCompletionPayload {
            chat_session_id: session_id.to_string(),
            parent_message_id: parent_id.map(|s| s.to_string()),
            prompt: prompt.to_string(),
            ref_file_ids: Vec::new(),
            thinking_enabled: thinking,
            search_enabled: search,
        }
    }

    pub fn parse_sse_line(line: &str) -> Option<DeepSeekWebResponseChunk> {
        let trimmed = line.trim();
        if !trimmed.starts_with("data:") {
            return None;
        }

        let json_str = trimmed.strip_prefix("data:")?.trim();
        if json_str == "[DONE]" {
            return Some(DeepSeekWebResponseChunk {
                content: String::new(),
                reasoning_content: None,
                finish_reason: Some("stop".to_string()),
            });
        }

        let val: serde_json::Value = serde_json::from_str(json_str).ok()?;
        let choice = val.get("choices")?.get(0)?;
        let delta = choice.get("delta")?;

        let content = delta
            .get("content")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();

        let reasoning_content = delta
            .get("reasoning_content")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());

        let finish_reason = choice
            .get("finish_reason")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());

        Some(DeepSeekWebResponseChunk {
            content,
            reasoning_content,
            finish_reason,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::engine::general_purpose::STANDARD;

    #[test]
    fn test_deepseek_pow_challenge_request_body() {
        let req = DeepSeekWebClient::build_pow_challenge_request("/api/v0/chat/completion");
        assert_eq!(req["target_path"], "/api/v0/chat/completion");
    }

    #[test]
    fn test_deepseek_pow_solve_and_header() {
        let salt = "test_salt";
        let expire_at = 1700000000u64;
        let expected_nonce = 7u64;
        let target = deepseek_hash_v1(&format!("{salt}_{expire_at}_{expected_nonce}"));
        assert_eq!(target.len(), 64);

        let challenge = DeepSeekPowChallenge {
            algorithm: "DeepSeekHashV1".to_string(),
            challenge: target,
            salt: salt.to_string(),
            difficulty: 100,
            expire_at,
            signature: "sig_abc".to_string(),
            target_path: "/api/v0/chat/completion".to_string(),
        };

        let encoded = solve_deepseek_pow(&challenge).unwrap();
        let raw = STANDARD.decode(encoded.as_bytes()).unwrap();
        let parsed: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        assert_eq!(parsed["algorithm"], "DeepSeekHashV1");
        assert_eq!(parsed["answer"], expected_nonce);
        assert_eq!(parsed["signature"], "sig_abc");
        assert_eq!(parsed["target_path"], "/api/v0/chat/completion");
    }
}
