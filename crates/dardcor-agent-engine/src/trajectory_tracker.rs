/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

fn current_timestamp_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SpanRecord {
    pub span_id: String,
    pub parent_span_id: Option<String>,
    pub name: String,
    pub start_time_ms: u64,
    pub end_time_ms: Option<u64>,
    pub duration_ms: Option<u64>,
    pub status: String,
    pub attributes: serde_json::Map<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ToolCallRecord {
    pub call_id: String,
    pub tool_name: String,
    pub arguments: serde_json::Value,
    pub result: Option<String>,
    pub is_error: bool,
    pub duration_ms: u64,
    pub timestamp_ms: u64,
}

pub type TrajectoryToolCallRecord = ToolCallRecord;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LlmRequestRecord {
    pub request_id: String,
    pub model: String,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub total_tokens: u64,
    pub latency_ms: u64,
    pub timestamp_ms: u64,
    pub finish_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct TokenUsageSummary {
    pub total_prompt_tokens: u64,
    pub total_completion_tokens: u64,
    pub total_tokens: u64,
    pub estimated_cost_usd: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TrajectorySummary {
    pub session_id: String,
    pub total_spans: usize,
    pub total_tool_calls: usize,
    pub total_llm_requests: usize,
    pub token_usage: TokenUsageSummary,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TrajectoryTracker {
    pub session_id: String,
    pub started_at_ms: u64,
    pub ended_at_ms: Option<u64>,
    pub spans: Vec<SpanRecord>,
    pub tool_calls: Vec<ToolCallRecord>,
    pub llm_requests: Vec<LlmRequestRecord>,
    pub token_usage: TokenUsageSummary,
    pub metadata: serde_json::Map<String, serde_json::Value>,
}

impl TrajectoryTracker {
    pub fn new(session_id: &str) -> Self {
        Self {
            session_id: session_id.to_string(),
            started_at_ms: current_timestamp_ms(),
            ended_at_ms: None,
            spans: Vec::new(),
            tool_calls: Vec::new(),
            llm_requests: Vec::new(),
            token_usage: TokenUsageSummary::default(),
            metadata: serde_json::Map::new(),
        }
    }

    pub fn start_span(&mut self, name: &str, parent_id: Option<&str>) -> String {
        let span_id = format!("span_{}", self.spans.len() + 1);
        let record = SpanRecord {
            span_id: span_id.clone(),
            parent_span_id: parent_id.map(|s| s.to_string()),
            name: name.to_string(),
            start_time_ms: current_timestamp_ms(),
            end_time_ms: None,
            duration_ms: None,
            status: "active".to_string(),
            attributes: serde_json::Map::new(),
        };
        self.spans.push(record);
        span_id
    }

    pub fn end_span(&mut self, span_id: &str, status: &str) {
        let now = current_timestamp_ms();
        if let Some(span) = self.spans.iter_mut().find(|s| s.span_id == span_id) {
            span.end_time_ms = Some(now);
            span.duration_ms = Some(now.saturating_sub(span.start_time_ms));
            span.status = status.to_string();
        }
    }

    pub fn record_span_attr(&mut self, span_id: &str, key: &str, val: serde_json::Value) {
        if let Some(span) = self.spans.iter_mut().find(|s| s.span_id == span_id) {
            span.attributes.insert(key.to_string(), val);
        }
    }

    pub fn record_tool_call(
        &mut self,
        tool_name: &str,
        arguments: serde_json::Value,
        result: Option<String>,
        is_error: bool,
        duration_ms: u64,
    ) -> String {
        let call_id = format!("call_{}", self.tool_calls.len() + 1);
        let record = ToolCallRecord {
            call_id: call_id.clone(),
            tool_name: tool_name.to_string(),
            arguments,
            result,
            is_error,
            duration_ms,
            timestamp_ms: current_timestamp_ms(),
        };
        self.tool_calls.push(record);
        call_id
    }

    pub fn record_llm_request(
        &mut self,
        model: &str,
        prompt_tokens: u64,
        completion_tokens: u64,
        latency_ms: u64,
        finish_reason: Option<&str>,
    ) -> String {
        let request_id = format!("req_{}", self.llm_requests.len() + 1);
        let total = prompt_tokens.saturating_add(completion_tokens);
        let record = LlmRequestRecord {
            request_id: request_id.clone(),
            model: model.to_string(),
            prompt_tokens,
            completion_tokens,
            total_tokens: total,
            latency_ms,
            timestamp_ms: current_timestamp_ms(),
            finish_reason: finish_reason.map(|s| s.to_string()),
        };

        self.token_usage.total_prompt_tokens = self
            .token_usage
            .total_prompt_tokens
            .saturating_add(prompt_tokens);
        self.token_usage.total_completion_tokens = self
            .token_usage
            .total_completion_tokens
            .saturating_add(completion_tokens);
        self.token_usage.total_tokens = self.token_usage.total_tokens.saturating_add(total);

        let prompt_cost = (prompt_tokens as f64) * 0.000003;
        let completion_cost = (completion_tokens as f64) * 0.000015;
        self.token_usage.estimated_cost_usd += prompt_cost + completion_cost;

        self.llm_requests.push(record);
        request_id
    }

    pub fn set_metadata(&mut self, key: &str, val: serde_json::Value) {
        self.metadata.insert(key.to_string(), val);
    }

    pub fn finish(&mut self) {
        if self.ended_at_ms.is_some() {
            return;
        }
        let now = current_timestamp_ms();
        self.ended_at_ms = Some(now);
        for span in &mut self.spans {
            if span.end_time_ms.is_none() {
                span.end_time_ms = Some(now);
                span.duration_ms = Some(now.saturating_sub(span.start_time_ms));
                span.status = "completed".to_string();
            }
        }
    }

    pub fn summary(&self) -> TrajectorySummary {
        let end_time = self.ended_at_ms.unwrap_or_else(current_timestamp_ms);
        let duration = end_time.saturating_sub(self.started_at_ms);

        TrajectorySummary {
            session_id: self.session_id.clone(),
            total_spans: self.spans.len(),
            total_tool_calls: self.tool_calls.len(),
            total_llm_requests: self.llm_requests.len(),
            token_usage: self.token_usage.clone(),
            duration_ms: duration,
        }
    }

    pub fn export_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }

    pub fn export_json_pretty(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    pub fn from_json(json_str: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(json_str)
    }
}

#[cfg(test)]
mod safety_tests {
    use super::*;

    #[test]
    fn token_usage_totals_saturate_instead_of_overflowing() {
        let mut tracker = TrajectoryTracker::new("s");
        tracker.token_usage.total_prompt_tokens = u64::MAX;

        tracker.record_llm_request("model", 1, 2, 0, None);

        assert_eq!(tracker.token_usage.total_prompt_tokens, u64::MAX);
        assert_eq!(tracker.token_usage.total_tokens, 3);
    }

    #[test]
    fn finish_is_idempotent() {
        let mut tracker = TrajectoryTracker::new("s");
        tracker.finish();
        let end = tracker.ended_at_ms;
        tracker.finish();
        assert_eq!(tracker.ended_at_ms, end);
    }
}
