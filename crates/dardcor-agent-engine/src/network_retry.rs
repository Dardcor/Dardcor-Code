/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RetryOptions {
    pub max_retries: usize,
    pub base_delay_ms: u64,
    pub max_delay_ms: u64,
}

impl Default for RetryOptions {
    fn default() -> Self {
        Self {
            max_retries: 3,
            base_delay_ms: 1000,
            max_delay_ms: 30000,
        }
    }
}

pub struct NetworkRetry;

impl NetworkRetry {
    pub fn is_transient_error(status: Option<u16>, message: &str) -> bool {
        if let Some(s) = status {
            if s == 429 || (500..=599).contains(&s) {
                return true;
            }
        }

        let lower = message.to_lowercase();
        lower.contains("etimedout")
            || lower.contains("econnreset")
            || lower.contains("econnrefused")
            || lower.contains("socket hang up")
            || lower.contains("fetch failed")
            || lower.contains("network error")
            || lower.contains("rate limit")
    }

    pub fn calculate_delay(attempt: usize, base_delay_ms: u64, max_delay_ms: u64, jitter_factor: f64) -> u64 {
        let exp = 2u64.saturating_pow((attempt.saturating_sub(1)) as u32);
        let raw = base_delay_ms.saturating_mul(exp) as f64 * jitter_factor;
        let clamped = raw.min(max_delay_ms as f64);
        clamped.max(0.0) as u64
    }

    pub async fn execute_with_retry<T, F, Fut, E>(
        operation: F,
        options: &RetryOptions,
        is_transient_fn: impl Fn(&E) -> bool,
    ) -> Result<T, E>
    where
        F: Fn() -> Fut,
        Fut: std::future::Future<Output = Result<T, E>>,
    {
        let mut attempt = 0;
        loop {
            match operation().await {
                Ok(val) => return Ok(val),
                Err(err) => {
                    attempt += 1;
                    if attempt > options.max_retries || !is_transient_fn(&err) {
                        return Err(err);
                    }
                    let delay = Self::calculate_delay(attempt, options.base_delay_ms, options.max_delay_ms, 1.0);
                    tokio::time::sleep(std::time::Duration::from_millis(delay)).await;
                }
            }
        }
    }
}
