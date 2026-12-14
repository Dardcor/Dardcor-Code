/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use crate::context_compactor::ContextCompactor;
use crate::snapshot_tracker::SnapshotTracker;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentToolResult {
    pub call_id: String,
    pub tool_name: String,
    pub output: String,
    pub is_error: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentStep {
    pub step_index: usize,
    pub thought: Option<String>,
    pub tool_calls: Vec<AgentToolCall>,
    pub tool_results: Vec<AgentToolResult>,
    pub response: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentExecutionPlan {
    pub max_iterations: usize,
    pub system_prompt: String,
    pub user_prompt: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentRunResult {
    pub completed: bool,
    pub iterations: usize,
    pub steps: Vec<AgentStep>,
    pub final_text: String,
    pub error: Option<String>,
}

#[async_trait::async_trait]
pub trait ToolExecutor: Send + Sync {
    async fn execute(&self, name: &str, args: Value) -> Result<String, String>;
}

pub struct AgentLoopEngine {
    max_steps: usize,
    current_step: usize,
    snapshot_tracker: SnapshotTracker,
    doom_loop_threshold: usize,
    recent_tool_calls: Vec<(String, String)>,
}

pub const DEFAULT_MAX_STEPS: usize = 50;
pub const DOOM_LOOP_THRESHOLD: usize = 3;
pub const MAX_STEPS_PROMPT: &str = "You have reached the maximum step limit for this interaction. Do not invoke further tools. Summarize your progress, what was completed, and what remains to be done.";
pub const DOOM_LOOP_WARNING: &str = "Repetitive tool invocation detected. You have called this tool with identical arguments multiple times without progressing. Please inspect previous outputs, alter your approach, or summarize your findings.";

#[cfg(test)]
mod validation_tests {
    use super::*;

    struct NeverExecute;

    #[async_trait::async_trait]
    impl ToolExecutor for NeverExecute {
        async fn execute(&self, _: &str, _: Value) -> Result<String, String> {
            panic!("executor must not run when max steps is zero")
        }
    }

    #[tokio::test]
    async fn zero_max_steps_returns_incomplete_error() {
        let mut engine = AgentLoopEngine::new(0);
        let result = engine
            .run_turn("task", Arc::new(NeverExecute), |_, _| None)
            .await;

        assert!(!result.completed);
        assert_eq!(result.iterations, 0);
        assert!(result.error.is_some());
    }

    #[test]
    fn default_max_steps_matches_dardcor_loop_controller() {
        let mut engine = AgentLoopEngine::default();
        assert_eq!(engine.max_steps, DEFAULT_MAX_STEPS);
        assert_eq!(engine.current_step(), 0);
        assert!(!engine.is_max_steps_reached());
        assert_eq!(engine.increment_step(), 1);
        assert_eq!(engine.doom_loop_threshold(), DOOM_LOOP_THRESHOLD);
        assert_eq!(engine.increment_step(), 2);
        assert_eq!(engine.current_step(), 2);
        assert_eq!(
            AgentLoopEngine::truncate_output("a\nb\nc", Some(20), Some(2)),
            "a\nb\n\n[... Truncated: showing first 2 of 3 lines. Full output omitted to preserve context window. ...]"
        );
        engine.reset();
        assert_eq!(engine.current_step(), 0);
        assert!(!engine.is_max_steps_reached());
    }

    #[test]
    fn direct_tool_call_recording_matches_threshold() {
        let mut engine = AgentLoopEngine::with_doom_loop_threshold(50, 2);
        let args = serde_json::json!({"path": "src/lib.rs"});
        assert!(!engine.record_tool_call("read_file", &args));
        assert!(engine.record_tool_call("read_file", &args));
        engine.reset();
        assert!(!engine.record_tool_call("read_file", &args));
    }

    #[test]
    fn tool_calls_only_trip_when_the_last_window_is_identical() {
        let mut engine = AgentLoopEngine::with_doom_loop_threshold(50, 2);
        let args = serde_json::json!({"path": "x"});
        assert!(!engine.record_tool_call("read_file", &args));
        assert!(!engine.record_tool_call("write_file", &args));
        assert!(!engine.record_tool_call("read_file", &args));
        assert!(engine.record_tool_call("read_file", &args));
    }

    #[test]
    fn zero_doom_loop_threshold_matches_empty_recent_window() {
        let mut engine = AgentLoopEngine::with_doom_loop_threshold(5, 0);
        assert!(engine.record_tool_call("read_file", &Value::Null));
    }

    #[test]
    fn tool_call_arguments_use_reference_json_serialization() {
        let mut engine = AgentLoopEngine::with_doom_loop_threshold(50, 1);
        assert!(engine.record_tool_call("tool", &Value::Null));
        assert!(engine.check_doom_loop("tool", "{}"));

        engine.reset();
        let string_args = Value::String("args".into());
        assert!(engine.record_tool_call("other", &string_args));
        assert!(engine.check_doom_loop("other", "args"));

        engine.reset();
        assert!(engine.record_tool_call("other", &Value::String("x".into())));
        assert!(engine.record_tool_call("other", &Value::String("y".into())));
        assert!(engine.check_doom_loop("other", "y"));
        engine.reset();
        assert!(engine.record_tool_call("other", &Value::String("args".into())));
        assert!(!engine.check_doom_loop("other", "\"args\""));
    }

    #[test]
    fn repetition_history_is_capped_at_reference_twenty_calls() {
        let mut engine = AgentLoopEngine::with_doom_loop_threshold(50, 21);
        for index in 0..21 {
            let tool = if index == 0 { "different" } else { "repeat" };
            assert!(!engine.record_tool_call(tool, &serde_json::json!({})));
        }
        assert!(!engine.check_doom_loop("repeat", "{}"));
        assert!(!engine.record_tool_call("repeat", &serde_json::json!({})));
    }

    #[test]
    fn reset_clears_snapshots_and_preserves_configuration() {
        let mut engine = AgentLoopEngine::new(7);
        engine.snapshot_tracker_mut().track("file.rs", "before");
        engine.increment_step();

        engine.reset();

        assert_eq!(engine.current_step(), 0);
        assert_eq!(engine.max_steps, 7);
        assert!(engine.snapshot_tracker().get_tracked_paths().is_empty());
        assert!(!engine.check_doom_loop("read_file", "{}"));
    }

    #[tokio::test]
    async fn run_turn_clears_snapshot_state_from_prior_controller_use() {
        struct Noop;
        #[async_trait::async_trait]
        impl ToolExecutor for Noop {
            async fn execute(&self, _: &str, _: Value) -> Result<String, String> {
                Ok("ok".into())
            }
        }

        let mut engine = AgentLoopEngine::new(3);
        engine.snapshot_tracker_mut().track("old.rs", "old");
        let result = engine.run_turn("task", Arc::new(Noop), |_, _| None).await;
        assert!(result.completed);
        assert!(engine.snapshot_tracker().get_tracked_paths().is_empty());
    }

    #[tokio::test]
    async fn max_step_exhaustion_reports_the_reference_prompt_after_work() {
        struct Noop;
        #[async_trait::async_trait]
        impl ToolExecutor for Noop {
            async fn execute(&self, _: &str, _: Value) -> Result<String, String> {
                Ok("ok".into())
            }
        }

        let mut engine = AgentLoopEngine::new(1);
        let result = engine
            .run_turn("task", Arc::new(Noop), |step, _| {
                Some((
                    None,
                    vec![AgentToolCall {
                        id: step.to_string(),
                        name: "read_file".into(),
                        arguments: serde_json::json!({"path": "x"}),
                    }],
                    None,
                ))
            })
            .await;
        assert!(!result.completed);
        assert_eq!(result.iterations, 1);
        assert_eq!(result.error.as_deref(), Some(MAX_STEPS_PROMPT));
    }

    #[tokio::test]
    async fn repeated_tool_calls_trip_at_reference_threshold() {
        struct Noop;
        #[async_trait::async_trait]
        impl ToolExecutor for Noop {
            async fn execute(&self, _: &str, _: Value) -> Result<String, String> {
                Ok("ok".into())
            }
        }

        let mut engine = AgentLoopEngine::default();
        let result = engine
            .run_turn("task", Arc::new(Noop), |step, _| {
                Some((
                    None,
                    vec![AgentToolCall {
                        id: step.to_string(),
                        name: "read_file".into(),
                        arguments: serde_json::json!({"path": "src/lib.rs"}),
                    }],
                    None,
                ))
            })
            .await;

        assert!(!result.completed);
        assert_eq!(result.iterations, DOOM_LOOP_THRESHOLD);
        assert!(result.error.unwrap().contains(DOOM_LOOP_WARNING));
    }

    #[tokio::test]
    async fn configured_doom_loop_threshold_is_respected() {
        struct Noop;
        #[async_trait::async_trait]
        impl ToolExecutor for Noop {
            async fn execute(&self, _: &str, _: Value) -> Result<String, String> {
                Ok("ok".into())
            }
        }

        let mut engine = AgentLoopEngine::with_doom_loop_threshold(8, 2);
        let result = engine
            .run_turn("task", Arc::new(Noop), |step, _| {
                Some((
                    None,
                    vec![AgentToolCall {
                        id: step.to_string(),
                        name: "read_file".into(),
                        arguments: serde_json::json!({"path": "src/lib.rs"}),
                    }],
                    None,
                ))
            })
            .await;

        assert_eq!(result.iterations, 2);
        assert!(!result.completed);
    }

    #[tokio::test]
    async fn each_turn_resets_step_count_before_starting() {
        struct Noop;
        #[async_trait::async_trait]
        impl ToolExecutor for Noop {
            async fn execute(&self, _: &str, _: Value) -> Result<String, String> {
                Ok("ok".into())
            }
        }

        let mut engine = AgentLoopEngine::new(1);
        let result = engine
            .run_turn("task", Arc::new(Noop), |step, _| {
                Some((
                    None,
                    vec![AgentToolCall {
                        id: step.to_string(),
                        name: "read_file".into(),
                        arguments: serde_json::json!({"path": "x"}),
                    }],
                    None,
                ))
            })
            .await;
        assert_eq!(result.iterations, 1);
        assert!(!result.completed);
        assert_eq!(result.error.as_deref(), Some(MAX_STEPS_PROMPT));
    }
}

impl Default for AgentLoopEngine {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_STEPS)
    }
}

impl AgentLoopEngine {
    pub fn new(max_steps: usize) -> Self {
        Self::with_doom_loop_threshold(max_steps, DOOM_LOOP_THRESHOLD)
    }

    pub fn with_doom_loop_threshold(max_steps: usize, doom_loop_threshold: usize) -> Self {
        Self {
            max_steps,
            current_step: 0,
            snapshot_tracker: SnapshotTracker::new(),
            doom_loop_threshold,
            recent_tool_calls: Vec::new(),
        }
    }

    pub fn current_step(&self) -> usize {
        self.current_step
    }

    pub fn increment_step(&mut self) -> usize {
        self.current_step = self.current_step.saturating_add(1);
        self.current_step
    }

    pub fn is_max_steps_reached(&self) -> bool {
        self.current_step >= self.max_steps
    }

    pub fn reset(&mut self) {
        self.current_step = 0;
        self.recent_tool_calls.clear();
        self.snapshot_tracker.clear();
    }

    pub fn record_tool_call(&mut self, tool_name: &str, arguments: &Value) -> bool {
        let arguments_json = match arguments {
            Value::String(value) => value.clone(),
            Value::Null | Value::Bool(false) | Value::Number(_) => "{}".to_owned(),
            _ => serde_json::to_string(arguments).unwrap_or_else(|_| arguments.to_string()),
        };
        self.recent_tool_calls
            .push((tool_name.to_owned(), arguments_json.clone()));
        if self.recent_tool_calls.len() > 20 {
            self.recent_tool_calls.remove(0);
        }
        self.check_doom_loop(tool_name, &arguments_json)
    }

    pub fn check_doom_loop(&self, tool_name: &str, arguments_json: &str) -> bool {
        if self.recent_tool_calls.len() > 20 {
            return false;
        }
        if self.recent_tool_calls.len() < self.doom_loop_threshold {
            return false;
        }
        self.recent_tool_calls
            .iter()
            .rev()
            .take(self.doom_loop_threshold)
            .all(|(name, args)| name == tool_name && args == arguments_json)
    }

    pub fn truncate_output(
        content: &str,
        max_chars: Option<usize>,
        max_lines: Option<usize>,
    ) -> String {
        ContextCompactor::truncate_tool_output(content, max_chars, max_lines).text
    }

    pub fn snapshot_tracker(&self) -> &SnapshotTracker {
        &self.snapshot_tracker
    }

    pub fn snapshot_tracker_mut(&mut self) -> &mut SnapshotTracker {
        &mut self.snapshot_tracker
    }

    pub fn doom_loop_threshold(&self) -> usize {
        self.doom_loop_threshold
    }

    pub async fn run_turn<E: ToolExecutor>(
        &mut self,
        _user_prompt: &str,
        executor: Arc<E>,
        step_generator: impl Fn(
            usize,
            &[AgentStep],
        ) -> Option<(Option<String>, Vec<AgentToolCall>, Option<String>)>,
    ) -> AgentRunResult {
        self.reset();
        if self.max_steps == 0 {
            return AgentRunResult {
                completed: false,
                iterations: 0,
                steps: Vec::new(),
                final_text: String::new(),
                error: Some("Agent loop is configured with zero maximum steps".into()),
            };
        }
        let mut steps = Vec::new();
        let mut final_text = String::new();
        let mut completed = false;
        let mut error = None;

        for step_idx in 0..self.max_steps {
            self.current_step = step_idx.saturating_add(1);
            let Some((thought, tool_calls, resp_text)) = step_generator(step_idx, &steps) else {
                completed = true;
                break;
            };

            let mut step = AgentStep {
                step_index: step_idx,
                thought,
                tool_calls: tool_calls.clone(),
                tool_results: Vec::new(),
                response: resp_text.clone(),
            };

            if let Some(txt) = resp_text {
                final_text = txt;
            }

            if tool_calls.is_empty() {
                completed = true;
                steps.push(step);
                break;
            }

            for call in &tool_calls {
                if self.record_tool_call(&call.name, &call.arguments) {
                    error = Some(format!(
                        "{} Doom loop detected: The tool '{}' was invoked with identical arguments {} times consecutively without making progress. Execution halted to protect workspace and conserve token budget.",
                        DOOM_LOOP_WARNING, call.name, self.doom_loop_threshold
                    ));
                    completed = false;
                    steps.push(step);
                    return AgentRunResult {
                        completed,
                        iterations: step_idx.saturating_add(1),
                        steps,
                        final_text,
                        error,
                    };
                }

                let (output, is_error) =
                    match executor.execute(&call.name, call.arguments.clone()).await {
                        Ok(out) => (out, false),
                        Err(err) => (err, true),
                    };

                step.tool_results.push(AgentToolResult {
                    call_id: call.id.clone(),
                    tool_name: call.name.clone(),
                    output,
                    is_error,
                });
            }

            steps.push(step);
        }

        if !completed && error.is_none() && self.is_max_steps_reached() {
            error = Some(MAX_STEPS_PROMPT.to_owned());
        }
        AgentRunResult {
            completed,
            iterations: steps.len(),
            steps,
            final_text,
            error,
        }
    }
}
