/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use crate::store::ProviderConnection;
use crate::upstream::{build_http_client_for_connection, AppState};
use async_stream::stream;
use axum::{
    body::Body,
    extract::{Path, Query, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

fn val_f64(v: Option<&Value>) -> Option<f64> {
    let val = v?;
    val.as_f64()
        .or_else(|| val.as_i64().map(|n| n as f64))
        .or_else(|| val.as_u64().map(|n| n as f64))
        .or_else(|| val.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
}

fn val_str(v: Option<&Value>) -> Option<String> {
    let val = v?;
    if let Some(s) = val.as_str() {
        let trimmed = s.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    if let Some(n) = val.as_u64() {
        return Some(n.to_string());
    }
    None
}

fn make_window(
    label: &str,
    pct: f64,
    remaining: Option<f64>,
    limit: Option<f64>,
    resets_at: Option<String>,
) -> Value {
    json!({
        "label": label,
        "percentRemaining": pct.clamp(0.0, 100.0),
        "remaining": remaining,
        "limit": limit,
        "resetsAt": resets_at
    })
}

fn build_normalized_quota(
    pct: f64,
    remaining: f64,
    limit: f64,
    unit: &str,
    resets_at: Option<String>,
    windows: Vec<Value>,
) -> Value {
    let clamped_pct = pct.clamp(0.0, 100.0);
    let final_windows = if windows.is_empty() {
        vec![make_window(
            "Primary",
            clamped_pct,
            Some(remaining),
            Some(limit),
            resets_at.clone(),
        )]
    } else {
        windows
    };
    json!({
        "percentRemaining": clamped_pct,
        "remaining": remaining,
        "limit": limit,
        "unit": unit,
        "resetsAt": resets_at,
        "windows": final_windows
    })
}

pub fn normalize_remote_quota(provider: &str, remote: &Value) -> Option<Value> {
    let prov = provider.trim().to_lowercase();

    match prov.as_str() {
        "antigravity" | "gemini-cli" | "gemini" => {
            let mut windows: Vec<Value> = Vec::new();
            let mut min_pct: Option<f64> = None;
            let mut earliest_reset: Option<String> = None;

            if let Some(buckets) = remote.get("buckets").and_then(|v| v.as_array()) {
                for b in buckets {
                    if let Some(frac) = val_f64(
                        b.get("remainingFraction")
                            .or_else(|| b.get("remaining_fraction")),
                    ) {
                        let pct = (frac * 100.0).clamp(0.0, 100.0);
                        let label = val_str(
                            b.get("modelId")
                                .or_else(|| b.get("model_id"))
                                .or_else(|| b.get("tokenType")),
                        )
                        .unwrap_or_else(|| "Model Bucket".to_string());
                        let reset = val_str(b.get("resetTime").or_else(|| b.get("reset_time")));
                        if min_pct.map(|m| pct < m).unwrap_or(true) {
                            min_pct = Some(pct);
                            earliest_reset = reset.clone();
                        }
                        windows.push(make_window(&label, pct, Some(pct), Some(100.0), reset));
                    }
                }
            } else if let Some(models) = remote.get("models").and_then(|v| v.as_object()) {
                for (model_id, info) in models {
                    let qi = info.get("quotaInfo").unwrap_or(info);
                    if let Some(frac) = val_f64(
                        qi.get("remainingFraction")
                            .or_else(|| qi.get("remaining_fraction")),
                    ) {
                        let pct = (frac * 100.0).clamp(0.0, 100.0);
                        let reset = val_str(qi.get("resetTime").or_else(|| qi.get("reset_time")));
                        if min_pct.map(|m| pct < m).unwrap_or(true) {
                            min_pct = Some(pct);
                            earliest_reset = reset.clone();
                        }
                        windows.push(make_window(model_id, pct, Some(pct), Some(100.0), reset));
                    }
                }
            }

            if let Some(pct) = min_pct {
                windows.truncate(8);
                return Some(build_normalized_quota(
                    pct,
                    pct,
                    100.0,
                    "%",
                    earliest_reset,
                    windows,
                ));
            }
        }
        "claude" | "anthropic" => {
            let mut windows: Vec<Value> = Vec::new();
            let mut primary_pct: Option<f64> = None;
            let mut primary_reset: Option<String> = None;

            for (key, label) in [
                ("five_hour", "5-Hour Window"),
                ("seven_day", "7-Day Window"),
                ("seven_day_opus", "7-Day Opus"),
                ("seven_day_sonnet", "7-Day Sonnet"),
            ] {
                if let Some(win) = remote.get(key) {
                    if let Some(util) = val_f64(win.get("utilization")) {
                        let pct = if util <= 1.0
                            && util > 0.0
                            && win
                                .get("utilization")
                                .and_then(|v| v.as_f64())
                                .map(|x| x < 1.0)
                                .unwrap_or(false)
                        {
                            (1.0 - util) * 100.0
                        } else {
                            (100.0 - util).clamp(0.0, 100.0)
                        };
                        let reset = val_str(win.get("resets_at").or_else(|| win.get("resetsAt")));
                        if primary_pct.is_none() {
                            primary_pct = Some(pct);
                            primary_reset = reset.clone();
                        }
                        windows.push(make_window(label, pct, Some(pct), Some(100.0), reset));
                    }
                }
            }
            if let Some(pct) = primary_pct {
                return Some(build_normalized_quota(
                    pct,
                    pct,
                    100.0,
                    "%",
                    primary_reset,
                    windows,
                ));
            }
        }
        "codex" | "openai" => {
            let mut windows: Vec<Value> = Vec::new();
            let mut primary_pct: Option<f64> = None;
            let mut primary_reset: Option<String> = None;
            let rl = remote.get("rate_limit").unwrap_or(remote);

            for (key, label) in [
                ("primary_window", "Primary Window"),
                ("secondary_window", "Weekly Window"),
            ] {
                if let Some(win) = rl.get(key) {
                    if let Some(used_pct) =
                        val_f64(win.get("used_percent").or_else(|| win.get("usedPercent")))
                    {
                        let pct = (100.0 - used_pct).clamp(0.0, 100.0);
                        let reset = val_str(
                            win.get("reset_at")
                                .or_else(|| win.get("resetAt"))
                                .or_else(|| win.get("reset_after_seconds")),
                        );
                        if primary_pct.is_none() {
                            primary_pct = Some(pct);
                            primary_reset = reset.clone();
                        }
                        windows.push(make_window(label, pct, Some(pct), Some(100.0), reset));
                    }
                }
            }
            if let Some(pct) = primary_pct {
                return Some(build_normalized_quota(
                    pct,
                    pct,
                    100.0,
                    "%",
                    primary_reset,
                    windows,
                ));
            }
        }
        "github" | "copilot" | "github-copilot" => {
            let reset = val_str(
                remote
                    .get("quota_reset_date")
                    .or_else(|| remote.get("quotaResetDate"))
                    .or_else(|| remote.get("limited_user_reset_date")),
            );
            let mut windows: Vec<Value> = Vec::new();
            let mut primary: Option<(f64, f64, f64)> = None;

            if let Some(snaps) = remote.get("quota_snapshots").and_then(|v| v.as_object()) {
                for (key, label) in [
                    ("premium_interactions", "Premium"),
                    ("chat", "Chat"),
                    ("completions", "Completions"),
                ] {
                    if let Some(snap) = snaps.get(key) {
                        let unlimited = snap
                            .get("unlimited")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false);
                        if unlimited {
                            windows.push(make_window(label, 100.0, None, None, reset.clone()));
                            if primary.is_none() {
                                primary = Some((100.0, 100.0, 100.0));
                            }
                            continue;
                        }
                        let rem = val_f64(snap.get("remaining"));
                        let lim = val_f64(snap.get("entitlement"));
                        let pct =
                            val_f64(snap.get("percent_remaining")).or_else(|| match (rem, lim) {
                                (Some(r), Some(l)) if l > 0.0 => Some((r / l) * 100.0),
                                _ => None,
                            });
                        if let Some(p) = pct {
                            let r = rem.unwrap_or(p);
                            let l = lim.unwrap_or(100.0);
                            if primary.is_none() {
                                primary = Some((p, r, l));
                            }
                            windows.push(make_window(label, p, Some(r), Some(l), reset.clone()));
                        }
                    }
                }
            }
            if let Some((pct, rem, lim)) = primary {
                return Some(build_normalized_quota(pct, rem, lim, "req", reset, windows));
            }
        }
        "kiro" => {
            let mut windows: Vec<Value> = Vec::new();
            let mut primary: Option<(f64, f64, f64, Option<String>)> = None;
            let reset = val_str(remote.get("nextDateReset"));
            if let Some(list) = remote.get("usageBreakdownList").and_then(|v| v.as_array()) {
                for item in list {
                    let lim = val_f64(
                        item.get("usageLimitWithPrecision")
                            .or_else(|| item.get("usageLimit")),
                    );
                    let used = val_f64(
                        item.get("currentUsageWithPrecision")
                            .or_else(|| item.get("currentUsage")),
                    )
                    .unwrap_or(0.0);
                    if let Some(l) = lim.filter(|&v| v > 0.0) {
                        let rem = (l - used).max(0.0);
                        let pct = ((rem / l) * 100.0).clamp(0.0, 100.0);
                        let label =
                            val_str(item.get("displayName").or_else(|| item.get("resourceType")))
                                .unwrap_or_else(|| "Kiro Credits".to_string());
                        let item_reset =
                            val_str(item.get("nextDateReset")).or_else(|| reset.clone());
                        if primary.is_none() {
                            primary = Some((pct, rem, l, item_reset.clone()));
                        }
                        windows.push(make_window(&label, pct, Some(rem), Some(l), item_reset));
                    }
                }
            }
            if let Some((pct, rem, lim, r)) = primary {
                return Some(build_normalized_quota(pct, rem, lim, "credits", r, windows));
            }
        }
        "cursor" => {
            let reset = val_str(remote.get("startOfMonth"));
            let mut windows: Vec<Value> = Vec::new();
            let mut primary: Option<(f64, f64, f64)> = None;
            if let Some(obj) = remote.as_object() {
                for (bucket_name, val) in obj {
                    let Some(used) = val_f64(val.get("numRequests")) else {
                        continue;
                    };
                    let Some(lim) = val_f64(val.get("maxRequestUsage")).filter(|&v| v > 0.0) else {
                        continue;
                    };
                    let rem = (lim - used).max(0.0);
                    let pct = ((rem / lim) * 100.0).clamp(0.0, 100.0);
                    if primary.is_none() {
                        primary = Some((pct, rem, lim));
                    }
                    windows.push(make_window(
                        bucket_name,
                        pct,
                        Some(rem),
                        Some(lim),
                        reset.clone(),
                    ));
                }
            }
            if let Some((pct, rem, lim)) = primary {
                return Some(build_normalized_quota(pct, rem, lim, "req", reset, windows));
            }
        }
        "deepseek" => {
            if let Some(info) = remote
                .get("balance_infos")
                .and_then(|v| v.as_array())
                .and_then(|a| a.first())
            {
                let total = val_f64(info.get("total_balance")).unwrap_or(0.0);
                let granted = val_f64(info.get("granted_balance")).unwrap_or(0.0);
                let topped = val_f64(info.get("topped_up_balance")).unwrap_or(0.0);
                let currency = val_str(info.get("currency")).unwrap_or_else(|| "USD".to_string());
                let limit = (granted + topped).max(total).max(1.0);
                let pct = if total <= 0.0 {
                    0.0
                } else {
                    ((total / limit) * 100.0).clamp(0.0, 100.0)
                };
                return Some(build_normalized_quota(
                    pct,
                    total,
                    limit,
                    &currency,
                    None,
                    vec![make_window(
                        "Account Balance",
                        pct,
                        Some(total),
                        Some(limit),
                        None,
                    )],
                ));
            }
        }
        "openrouter" => {
            let data = remote.get("data").unwrap_or(remote);
            let limit = val_f64(data.get("limit"));
            let remaining = val_f64(data.get("limit_remaining"));
            let usage = val_f64(data.get("usage")).unwrap_or(0.0);
            if let Some(lim) = limit.filter(|&v| v > 0.0) {
                let rem = remaining.unwrap_or((lim - usage).max(0.0));
                let pct = ((rem / lim) * 100.0).clamp(0.0, 100.0);
                let mut windows =
                    vec![make_window("Credit Limit", pct, Some(rem), Some(lim), None)];
                if let Some(daily) = val_f64(data.get("usage_daily")) {
                    windows.push(make_window(
                        "Daily Usage",
                        pct,
                        Some(daily),
                        Some(lim),
                        None,
                    ));
                }
                return Some(build_normalized_quota(pct, rem, lim, "USD", None, windows));
            }
        }
        "siliconflow" => {
            let data = remote.get("data").unwrap_or(remote);
            if let Some(bal) = val_f64(
                data.get("totalBalance")
                    .or_else(|| data.get("balance"))
                    .or_else(|| data.get("chargeBalance")),
            ) {
                let limit = bal.max(10.0);
                let pct = if bal <= 0.0 {
                    0.0
                } else {
                    ((bal / limit) * 100.0).clamp(0.0, 100.0)
                };
                return Some(build_normalized_quota(
                    pct,
                    bal,
                    limit,
                    "CNY",
                    None,
                    vec![make_window("Balance", pct, Some(bal), Some(limit), None)],
                ));
            }
        }
        "glm" => {
            let data = remote.get("data").unwrap_or(remote);
            if let Some(limits) = data.get("limits").and_then(|v| v.as_array()) {
                let mut windows = Vec::new();
                let mut primary: Option<(f64, f64, f64, Option<String>)> = None;
                for item in limits {
                    let used_pct = val_f64(item.get("percentage"));
                    let rem = val_f64(item.get("remaining"));
                    let total = val_f64(item.get("total").or_else(|| item.get("usage")));
                    let pct = used_pct.map(|u| (100.0 - u).clamp(0.0, 100.0)).or_else(|| {
                        match (rem, total) {
                            (Some(r), Some(t)) if t > 0.0 => Some((r / t) * 100.0),
                            _ => None,
                        }
                    });
                    if let Some(p) = pct {
                        let label =
                            val_str(item.get("type")).unwrap_or_else(|| "Quota".to_string());
                        let reset = val_str(item.get("nextResetTime"));
                        let r = rem.unwrap_or(p);
                        let l = total.unwrap_or(100.0);
                        if primary.is_none() {
                            primary = Some((p, r, l, reset.clone()));
                        }
                        windows.push(make_window(&label, p, Some(r), Some(l), reset));
                    }
                }
                if let Some((pct, rem, lim, reset)) = primary {
                    return Some(build_normalized_quota(pct, rem, lim, "%", reset, windows));
                }
            }
        }
        "moonshot" | "kimi" => {
            let data = remote.get("data").unwrap_or(remote);
            if let Some(bal) = val_f64(
                data.get("available_balance")
                    .or_else(|| data.get("cash_balance"))
                    .or_else(|| data.get("voucher_balance")),
            ) {
                let limit = bal.max(10.0);
                let pct = if bal <= 0.0 {
                    0.0
                } else {
                    ((bal / limit) * 100.0).clamp(0.0, 100.0)
                };
                return Some(build_normalized_quota(
                    pct,
                    bal,
                    limit,
                    "CNY",
                    None,
                    vec![make_window(
                        "Available Balance",
                        pct,
                        Some(bal),
                        Some(limit),
                        None,
                    )],
                ));
            }
        }
        "synthetic" => {
            let sub = remote.get("subscription").unwrap_or(remote);
            let lim = val_f64(sub.get("limit"));
            let used = val_f64(sub.get("requests")).unwrap_or(0.0);
            if let Some(l) = lim.filter(|&v| v > 0.0) {
                let rem = (l - used).max(0.0);
                let pct = ((rem / l) * 100.0).clamp(0.0, 100.0);
                let reset = val_str(sub.get("renewsAt"));
                return Some(build_normalized_quota(
                    pct,
                    rem,
                    l,
                    "req",
                    reset.clone(),
                    vec![make_window("Subscription", pct, Some(rem), Some(l), reset)],
                ));
            }
        }
        _ => {}
    }

    if let Some(pct) = val_f64(
        remote
            .get("percentRemaining")
            .or_else(|| remote.get("percent_remaining")),
    ) {
        let rem = val_f64(remote.get("remaining")).unwrap_or(pct);
        let lim = val_f64(remote.get("limit")).unwrap_or(100.0);
        let unit = val_str(remote.get("unit")).unwrap_or_else(|| "%".to_string());
        let reset = val_str(remote.get("resetsAt").or_else(|| remote.get("resets_at")));
        return Some(build_normalized_quota(
            pct,
            rem,
            lim,
            &unit,
            reset,
            Vec::new(),
        ));
    }

    let rem = val_f64(remote.get("remaining").or_else(|| remote.get("balance")));
    let lim = val_f64(remote.get("limit").or_else(|| remote.get("total")));
    if let (Some(r), Some(l)) = (rem, lim) {
        if l > 0.0 {
            let pct = ((r / l) * 100.0).clamp(0.0, 100.0);
            return Some(build_normalized_quota(pct, r, l, "units", None, Vec::new()));
        }
    }

    None
}

pub async fn fetch_live_quota(state: &AppState, conn: &ProviderConnection) -> Value {
    let prov = conn.provider.to_lowercase();
    let secret = conn.credential_secret().unwrap_or("");
    let history = state.store.get_usage_history(5000);
    let mut conn_requests: u64 = 0;
    let mut conn_prompt_tokens: u64 = 0;
    let mut conn_completion_tokens: u64 = 0;
    let mut conn_cached_tokens: u64 = 0;
    let mut conn_errors: u64 = 0;

    for entry in &history {
        if entry.connection_id.as_deref() == Some(conn.id.as_str()) {
            conn_requests += 1;
            conn_prompt_tokens += entry.prompt_tokens;
            conn_completion_tokens += entry.completion_tokens;
            conn_cached_tokens += entry.cached_tokens;
            if entry.status >= 400 {
                conn_errors += 1;
            }
        }
    }

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let cooldown_remaining = conn
        .rate_limited_until
        .filter(|&until| until > now)
        .map(|until| until - now)
        .unwrap_or(0);

    let mut live_remote: Option<Value> = None;
    let mut remote_error: Option<String> = None;

    if !secret.is_empty() {
        let is_oauth = conn.auth_type.eq_ignore_ascii_case("oauth");
        let probe_res: Option<Result<reqwest::Response, reqwest::Error>> = match prov.as_str() {
            "antigravity" => {
                let url = "https://cloudcode-pa.googleapis.com/v1internal:fetchAvailableModels";
                let client = build_http_client_for_connection(state, conn, url, 6);
                let project = conn
                    .specific_str("projectId")
                    .or_else(|| conn.specific_str("project"))
                    .unwrap_or("");
                let body = if project.is_empty() {
                    json!({})
                } else {
                    json!({ "project": project })
                };
                Some(
                    client
                        .post(url)
                        .header("Authorization", format!("Bearer {}", secret))
                        .header("Content-Type", "application/json")
                        .json(&body)
                        .send()
                        .await,
                )
            }
            "gemini-cli" => {
                let url = "https://cloudcode-pa.googleapis.com/v1internal:retrieveUserQuota";
                let client = build_http_client_for_connection(state, conn, url, 6);
                let project = conn.specific_str("projectId").unwrap_or("");
                let body = if project.is_empty() {
                    json!({})
                } else {
                    json!({ "project": project })
                };
                Some(
                    client
                        .post(url)
                        .header("Authorization", format!("Bearer {}", secret))
                        .header("Content-Type", "application/json")
                        .json(&body)
                        .send()
                        .await,
                )
            }
            "codex" => {
                let url = "https://chatgpt.com/backend-api/wham/usage";
                let client = build_http_client_for_connection(state, conn, url, 6);
                Some(
                    client
                        .get(url)
                        .header("Authorization", format!("Bearer {}", secret))
                        .header("Accept", "application/json")
                        .send()
                        .await,
                )
            }
            "github" | "copilot" | "github-copilot" => {
                let url = "https://api.github.com/copilot_internal/user";
                let client = build_http_client_for_connection(state, conn, url, 6);
                Some(
                    client
                        .get(url)
                        .header("Authorization", format!("token {}", secret))
                        .header("Accept", "application/json")
                        .header("User-Agent", "Dardcor-Code/1.0.1")
                        .send()
                        .await,
                )
            }
            "kiro" => {
                let url = "https://codewhisperer.us-east-1.amazonaws.com/getUsageLimits?isEmailRequired=true&origin=AI_EDITOR";
                let client = build_http_client_for_connection(state, conn, url, 6);
                Some(
                    client
                        .get(url)
                        .header("Authorization", format!("Bearer {}", secret))
                        .header("Accept", "application/json")
                        .send()
                        .await,
                )
            }
            "cursor" => {
                let url = "https://www.cursor.com/api/usage";
                let client = build_http_client_for_connection(state, conn, url, 6);
                Some(
                    client
                        .get(url)
                        .header("Authorization", format!("Bearer {}", secret))
                        .header("Accept", "application/json")
                        .send()
                        .await,
                )
            }
            "deepseek" => {
                let url = "https://api.deepseek.com/user/balance";
                let client = build_http_client_for_connection(state, conn, url, 6);
                Some(
                    client
                        .get(url)
                        .header("Authorization", format!("Bearer {}", secret))
                        .send()
                        .await,
                )
            }
            "openrouter" => {
                let url = "https://openrouter.ai/api/v1/auth/key";
                let client = build_http_client_for_connection(state, conn, url, 6);
                Some(
                    client
                        .get(url)
                        .header("Authorization", format!("Bearer {}", secret))
                        .send()
                        .await,
                )
            }
            "synthetic" => {
                let url = "https://api.synthetic.new/v2/quotas";
                let client = build_http_client_for_connection(state, conn, url, 6);
                Some(
                    client
                        .get(url)
                        .header("Authorization", format!("Bearer {}", secret))
                        .send()
                        .await,
                )
            }
            "siliconflow" => {
                let url = "https://api.siliconflow.cn/v1/user/info";
                let client = build_http_client_for_connection(state, conn, url, 6);
                Some(
                    client
                        .get(url)
                        .header("Authorization", format!("Bearer {}", secret))
                        .send()
                        .await,
                )
            }
            "glm" => {
                let url = "https://api.z.ai/api/monitor/usage/quota/limit";
                let client = build_http_client_for_connection(state, conn, url, 6);
                Some(
                    client
                        .get(url)
                        .header("Authorization", format!("Bearer {}", secret))
                        .send()
                        .await,
                )
            }
            "claude" if is_oauth => {
                let url = "https://api.anthropic.com/api/oauth/usage";
                let client = build_http_client_for_connection(state, conn, url, 6);
                Some(
                    client
                        .get(url)
                        .header("Authorization", format!("Bearer {}", secret))
                        .header("anthropic-beta", "oauth-2025-04-20")
                        .send()
                        .await,
                )
            }
            "moonshot" | "kimi" if !is_oauth => {
                let url = "https://api.moonshot.cn/v1/users/me/balance";
                let client = build_http_client_for_connection(state, conn, url, 6);
                Some(
                    client
                        .get(url)
                        .header("Authorization", format!("Bearer {}", secret))
                        .send()
                        .await,
                )
            }
            _ => None,
        };

        if let Some(res) = probe_res {
            match res {
                Ok(resp) => {
                    let status = resp.status();
                    if status.is_success() {
                        if let Ok(val) = resp.json::<Value>().await {
                            live_remote = Some(val);
                        }
                    } else {
                        remote_error = Some(format!("HTTP {}", status.as_u16()));
                    }
                }
                Err(e) => {
                    remote_error = Some(e.to_string());
                }
            }
        }
    }

    let normalized_quota = live_remote
        .as_ref()
        .and_then(|val| normalize_remote_quota(&prov, val));

    json!({
        "connectionId": conn.id,
        "provider": conn.provider,
        "name": conn.display_label(),
        "isActive": conn.is_active,
        "testStatus": conn.test_status,
        "lastError": conn.last_error,
        "rateLimitedUntil": conn.rate_limited_until,
        "cooldownRemainingSecs": cooldown_remaining,
        "usage": {
            "requests": conn_requests,
            "errors": conn_errors,
            "promptTokens": conn_prompt_tokens,
            "completionTokens": conn_completion_tokens,
            "cachedTokens": conn_cached_tokens,
            "totalTokens": conn_prompt_tokens + conn_completion_tokens
        },
        "quota": normalized_quota,
        "remoteQuota": live_remote,
        "remoteError": remote_error
    })
}

pub async fn get_quota(State(state): State<Arc<AppState>>) -> Json<Value> {
    let stats = state.store.get_usage_stats();
    let conns = state.store.list_connections();
    let active_conns = conns.iter().filter(|c| c.is_active).count();

    Json(json!({
        "status": "ok",
        "active": true,
        "providers_registered": state.registry.len(),
        "models_registered": state.registry.total_model_count(),
        "active_connections": active_conns,
        "total_connections": conns.len(),
        "tokens_used": stats["total_tokens"],
        "total_requests": stats["total_requests"],
        "est_cost": stats["est_cost"],
        "engine": "rust-native"
    }))
}

pub async fn get_connection_quota(
    State(state): State<Arc<AppState>>,
    Path(connection_id): Path<String>,
) -> impl IntoResponse {
    let Some(conn) = state.store.get_connection_by_id(&connection_id) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "Connection not found", "connectionId": connection_id })),
        );
    };
    let report = fetch_live_quota(&state, &conn).await;
    (StatusCode::OK, Json(report))
}

fn parse_since_ms(params: &HashMap<String, String>) -> Option<u64> {
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;

    params
        .get("since_ms")
        .or_else(|| params.get("sinceMs"))
        .and_then(|v| v.parse::<u64>().ok())
        .or_else(
            || match params.get("period").map(|s| s.to_lowercase()).as_deref() {
                Some("24h") | Some("1d") => Some(now_ms.saturating_sub(86_400_000)),
                Some("7d") => Some(now_ms.saturating_sub(7 * 86_400_000)),
                Some("30d") => Some(now_ms.saturating_sub(30 * 86_400_000)),
                Some("90d") => Some(now_ms.saturating_sub(90 * 86_400_000)),
                Some("180d") => Some(now_ms.saturating_sub(180 * 86_400_000)),
                Some("360d") | Some("1y") => Some(now_ms.saturating_sub(360 * 86_400_000)),
                _ => None,
            },
        )
}

pub async fn get_usage_stats(
    State(state): State<Arc<AppState>>,
    Query(params): Query<HashMap<String, String>>,
) -> Json<Value> {
    let since_ms = parse_since_ms(&params);
    Json(state.store.get_usage_stats_for_period(since_ms))
}

pub async fn get_usage_overview(
    State(state): State<Arc<AppState>>,
    Query(params): Query<HashMap<String, String>>,
) -> Json<Value> {
    let since_ms = parse_since_ms(&params);
    let stats = state.store.get_usage_stats_for_period(since_ms);
    let providers = state
        .store
        .get_provider_usage_breakdown_for_period(since_ms);
    let active_requests = state.active_requests_snapshot();
    let total_in_flight = state.total_in_flight_count();
    let rtk_stats = state.rtk_stats.snapshot();
    Json(json!({
        "stats": stats,
        "providers": providers,
        "activeRequests": active_requests,
        "totalInFlight": total_in_flight,
        "rtkStats": rtk_stats
    }))
}

pub async fn get_usage_history(
    State(state): State<Arc<AppState>>,
    Query(params): Query<HashMap<String, String>>,
) -> Json<Value> {
    let limit = params
        .get("limit")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(200)
        .clamp(1, 5000);
    let history = state.store.get_usage_history(limit);
    Json(json!({
        "history": history,
        "count": history.len()
    }))
}

pub async fn get_usage_chart(
    State(state): State<Arc<AppState>>,
    Query(params): Query<HashMap<String, String>>,
) -> Json<Value> {
    let days = params
        .get("days")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(14);
    Json(state.store.get_usage_chart(days))
}

pub async fn get_request_details(
    State(state): State<Arc<AppState>>,
    Query(params): Query<HashMap<String, String>>,
) -> Json<Value> {
    let provider = params.get("provider").map(String::as_str);
    let search = params
        .get("search")
        .or_else(|| params.get("q"))
        .map(String::as_str);
    let limit = params
        .get("limit")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(50);
    let details = state.store.list_request_details(provider, search, limit);
    Json(json!({
        "details": details,
        "count": details.len()
    }))
}

pub async fn get_request_detail_by_id(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    match state.store.get_request_detail(&id) {
        Some(detail) => (StatusCode::OK, Json(json!({ "detail": detail }))),
        None => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "Request detail not found" })),
        ),
    }
}

pub async fn get_request_logs(
    State(state): State<Arc<AppState>>,
    Query(params): Query<HashMap<String, String>>,
) -> Json<Value> {
    let limit = params
        .get("limit")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(200)
        .clamp(1, 400);
    let logs = state.store.get_console_logs(limit);
    Json(json!({
        "logs": logs,
        "count": logs.len()
    }))
}

pub async fn reset_claude_usage(
    State(state): State<Arc<AppState>>,
    Path(connection_id): Path<String>,
) -> impl IntoResponse {
    if state.store.get_connection_by_id(&connection_id).is_none() {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "Connection not found" })),
        );
    }
    state.store.clear_account_error(&connection_id);
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "connectionId": connection_id,
            "kind": "claude-reset",
            "reset": true
        })),
    )
}

pub async fn reset_codex_credits(
    State(state): State<Arc<AppState>>,
    Path(connection_id): Path<String>,
) -> impl IntoResponse {
    if state.store.get_connection_by_id(&connection_id).is_none() {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "Connection not found" })),
        );
    }
    state.store.clear_account_error(&connection_id);
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "connectionId": connection_id,
            "kind": "codex-reset-credits",
            "reset": true
        })),
    )
}

pub async fn get_usage_providers(
    State(state): State<Arc<AppState>>,
    Query(params): Query<HashMap<String, String>>,
) -> Json<Value> {
    let since_ms = parse_since_ms(&params);
    Json(
        state
            .store
            .get_provider_usage_breakdown_for_period(since_ms),
    )
}

pub async fn stream_usage_sse(State(state): State<Arc<AppState>>) -> Response {
    let sse_stream = stream! {
        for tick in 0u64..120 {
            let stats = state.store.get_usage_stats();
            let recent = state.store.get_usage_history(10);
            let logs = state.store.get_console_logs(10);
            let active_requests = state.active_requests_snapshot();
            let payload = json!({
                "tick": tick,
                "stats": stats,
                "recent": recent,
                "logs": logs,
                "activeRequests": active_requests
            });
            yield Ok::<_, std::io::Error>(format!("event: usage\ndata: {}\n\n", payload));
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    };

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/event-stream")
        .header(header::CACHE_CONTROL, "no-cache")
        .header(header::CONNECTION, "keep-alive")
        .body(Body::from_stream(sse_stream))
        .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_quota_normalization_antigravity_claude_copilot_and_deepseek() {
        let ag = json!({
            "models": {
                "gemini-2.5-pro": { "quotaInfo": { "remainingFraction": 0.72, "resetTime": "2026-12-05T12:00:00Z" } },
                "claude-sonnet-4-6": { "quotaInfo": { "remainingFraction": 0.45, "resetTime": "2026-12-05T11:30:00Z" } }
            }
        });
        let q_ag = normalize_remote_quota("antigravity", &ag).unwrap();
        assert!((q_ag["percentRemaining"].as_f64().unwrap() - 45.0).abs() < 0.01);
        assert_eq!(q_ag["windows"].as_array().unwrap().len(), 2);
        assert_eq!(q_ag["resetsAt"].as_str(), Some("2026-12-05T11:30:00Z"));

        let claude = json!({
            "five_hour": { "utilization": 30.0, "resets_at": "2026-12-05T13:00:00Z" },
            "seven_day": { "utilization": 15.0, "resets_at": "2026-12-10T00:00:00Z" }
        });
        let q_cl = normalize_remote_quota("claude", &claude).unwrap();
        assert!((q_cl["percentRemaining"].as_f64().unwrap() - 70.0).abs() < 0.01);
        assert_eq!(q_cl["windows"].as_array().unwrap().len(), 2);

        let gh = json!({
            "quota_reset_date": "2027-01-01",
            "quota_snapshots": {
                "premium_interactions": { "entitlement": 300, "remaining": 210, "percent_remaining": 70.0 }
            }
        });
        let q_gh = normalize_remote_quota("github", &gh).unwrap();
        assert!((q_gh["percentRemaining"].as_f64().unwrap() - 70.0).abs() < 0.01);
        assert_eq!(q_gh["remaining"].as_f64().unwrap(), 210.0);
        assert_eq!(q_gh["limit"].as_f64().unwrap(), 300.0);

        let ds = json!({
            "balance_infos": [{ "currency": "USD", "total_balance": "12.50", "granted_balance": "5.00", "topped_up_balance": "20.00" }]
        });
        let q_ds = normalize_remote_quota("deepseek", &ds).unwrap();
        assert!((q_ds["percentRemaining"].as_f64().unwrap() - 50.0).abs() < 0.01);
        assert_eq!(q_ds["unit"].as_str(), Some("USD"));
    }

    #[tokio::test]
    async fn test_reset_claude_usage_and_codex_credits() {
        let state = Arc::new(AppState::in_memory());
        let conn = ProviderConnection {
            id: "conn-reset-1".to_string(),
            provider: "claude".to_string(),
            auth_type: "oauth".to_string(),
            name: Some("Claude".to_string()),
            email: None,
            api_key: None,
            access_token: Some("tok".to_string()),
            refresh_token: None,
            expires_at: None,
            priority: 1,
            is_active: true,
            provider_specific_data: None,
            test_status: None,
            last_error: None,
            rate_limited_until: None,
            created_at: None,
            updated_at: None,
            extra: HashMap::new(),
        };
        state.store.upsert_connection(conn);
        state
            .store
            .mark_account_unavailable("conn-reset-1", 120, "429 limit");
        assert!(state.store.get_available_connections("claude").is_empty());

        let resp = reset_claude_usage(State(Arc::clone(&state)), Path("conn-reset-1".to_string()))
            .await
            .into_response();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(state.store.get_available_connections("claude").len(), 1);

        state
            .store
            .mark_account_unavailable("conn-reset-1", 120, "credits exhausted");
        let resp2 =
            reset_codex_credits(State(Arc::clone(&state)), Path("conn-reset-1".to_string()))
                .await
                .into_response();
        assert_eq!(resp2.status(), StatusCode::OK);
        assert_eq!(state.store.get_available_connections("claude").len(), 1);
    }
}
