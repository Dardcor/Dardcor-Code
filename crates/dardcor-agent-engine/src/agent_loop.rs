/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use crate::circuit_breaker::CircuitBreaker;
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
    circuit_breaker: CircuitBreaker,
    max_steps: usize,
}

impl Default for AgentLoopEngine {
    fn default() -> Self {
        Self::new(30)
    }
}

impl AgentLoopEngine {
    pub fn new(max_steps: usize) -> Self {
        Self {
            circuit_breaker: CircuitBreaker::default(),
            max_steps,
        }
    }

    pub async fn run_turn<E: ToolExecutor>(
        &mut self,
        _user_prompt: &str,
        executor: Arc<E>,
        step_generator: impl Fn(usize, &[AgentStep]) -> Option<(Option<String>, Vec<AgentToolCall>, Option<String>)>,
    ) -> AgentRunResult {
        let mut steps = Vec::new();
        let mut final_text = String::new();
        let mut completed = false;
        let mut error = None;

        for step_idx in 0..self.max_steps {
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
                let call_hash = format!("{}:{}", call.name, call.arguments);
                if !self.circuit_breaker.record_call(&call.name, &call_hash) {
                    error = Some(format!("Circuit breaker tripped on loop call to '{}'", call.name));
                    completed = false;
                    steps.push(step);
                    return AgentRunResult {
                        completed,
                        iterations: step_idx + 1,
                        steps,
                        final_text,
                        error,
                    };
                }

                let (output, is_error) = match executor.execute(&call.name, call.arguments.clone()).await {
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

        AgentRunResult {
            completed,
            iterations: steps.len(),
            steps,
            final_text,
            error,
        }
    }
}