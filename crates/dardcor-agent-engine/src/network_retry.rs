/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use serde::{Deserialize, Serialize};
use std::future::Future;
use std::time::Duration;
use tokio::time::sleep;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RetryOptions {
    #[serde(default = "default_max_retries")]
    pub max_retries: usize,
    #[serde(default = "default_base_delay_ms")]
    pub base_delay_ms: u64,
    #[serde(default = "default_max_delay_ms")]
    pub max_delay_ms: u64,
}

fn default_max_retries() -> usize {
    3
}

fn default_base_delay_ms() -> u64 {
    1000
}

fn default_max_delay_ms() -> u64 {
    30000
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
    pub async fn with_retry<T, F, Fut, E>(
        operation: F,
        options: Option<&RetryOptions>,
        on_retry: impl FnMut(usize, u64, &E),
        should_retry: Option<&dyn Fn(&E) -> bool>,
        error_status: impl Fn(&E) -> Option<u16>,
        error_message: impl Fn(&E) -> String,
    ) -> Result<T, E>
    where
        F: Fn() -> Fut,
        Fut: Future<Output = Result<T, E>>,
    {
        let defaults = RetryOptions::default();
        let options = options.unwrap_or(&defaults);
        Self::execute_with_retry(
            operation,
            options,
            on_retry,
            should_retry,
            error_status,
            error_message,
        )
        .await
    }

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

    pub fn calculate_delay(
        attempt: usize,
        base_delay_ms: u64,
        max_delay_ms: u64,
        jitter_factor: f64,
    ) -> u64 {
        let retry_index = attempt.saturating_sub(1).min(63) as u32;
        let exponential = base_delay_ms.saturating_mul(2u64.saturating_pow(retry_index));
        let jitter = if jitter_factor.is_finite() {
            jitter_factor.clamp(0.0, 1.0)
        } else {
            1.0
        };
        (exponential as f64 * jitter)
            .min(max_delay_ms as f64)
            .round() as u64
    }

    pub async fn execute_with_retry<T, F, Fut, E>(
        operation: F,
        options: &RetryOptions,
        mut on_retry: impl FnMut(usize, u64, &E),
        should_retry: Option<&dyn Fn(&E) -> bool>,
        error_status: impl Fn(&E) -> Option<u16>,
        error_message: impl Fn(&E) -> String,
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
                    let retryable = should_retry.map_or_else(
                        || Self::is_transient_error(error_status(&err), &error_message(&err)),
                        |predicate| predicate(&err),
                    );
                    if attempt > options.max_retries {
                        return Err(err);
                    }
                    if !retryable {
                        return Err(err);
                    }
                    let delay = Self::calculate_delay(
                        attempt,
                        options.base_delay_ms,
                        options.max_delay_ms,
                        (jitter_factor() * 1000.0).round() / 1000.0,
                    );
                    on_retry(attempt, delay, &err);
                    sleep(Duration::from_millis(delay)).await;
                }
            }
        }
    }
}

fn jitter_factor() -> f64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static STATE: AtomicU64 = AtomicU64::new(0x9E3779B97F4A7C15);

    let mut current = STATE.load(Ordering::Relaxed);
    loop {
        let mut next = current;
        next ^= next << 13;
        next ^= next >> 7;
        next ^= next << 17;
        match STATE.compare_exchange_weak(current, next, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => {
                let unit = (next >> 11) as f64 / ((1u64 << 53) as f64);
                let factor = 0.8 + unit * 0.4;
                return (factor * 1000.0).round() / 1000.0;
            }
            Err(actual) => current = actual,
        }
    }
}

#[cfg(test)]
mod delay_tests {
    use super::*;

    #[test]
    fn non_finite_jitter_uses_full_backoff_without_overflowing() {
        assert_eq!(
            NetworkRetry::calculate_delay(usize::MAX, 1000, 30000, f64::NAN),
            30000
        );
        assert_eq!(NetworkRetry::calculate_delay(2, 1000, 30000, 5.0), 2000);
    }

    #[test]
    fn retry_options_deserialize_with_reference_defaults() {
        let options: RetryOptions = serde_json::from_str("{}").unwrap();
        assert_eq!(options.max_retries, 3);
        assert_eq!(options.base_delay_ms, 1000);
        assert_eq!(options.max_delay_ms, 30000);
    }

    #[tokio::test]
    async fn retry_uses_predicate_delay_cap_and_callback() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let calls = AtomicUsize::new(0);
        let callbacks = AtomicUsize::new(0);
        let options = RetryOptions {
            max_retries: 2,
            base_delay_ms: 0,
            max_delay_ms: 0,
        };
        let transient = |error: &String| error == "retry";
        let result = NetworkRetry::execute_with_retry(
            || {
                let attempt = calls.fetch_add(1, Ordering::SeqCst);
                async move {
                    if attempt == 0 {
                        Err("retry".to_owned())
                    } else {
                        Ok(42)
                    }
                }
            },
            &options,
            |attempt, delay, _| {
                assert_eq!(attempt, 1);
                assert_eq!(delay, 0);
                callbacks.fetch_add(1, Ordering::SeqCst);
            },
            Some(&transient),
            |_| None,
            |error| error.clone(),
        )
        .await;

        assert_eq!(result, Ok(42));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert_eq!(callbacks.load(Ordering::SeqCst), 1);
    }
}
