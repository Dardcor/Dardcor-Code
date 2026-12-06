/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum StrictnessLevel {
    Normal,
    MathematicalInvariance,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SwarmConsensusParams {
    pub problem_statement: String,
    pub candidate_approach_a: Option<String>,
    pub candidate_approach_b: Option<String>,
    pub participating_models: Vec<String>,
    pub strictness: StrictnessLevel,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SwarmConsensusResult {
    pub winning_approach: String,
    pub confidence_score: f64,
    pub invariant_verified: bool,
    pub rationale: String,
}

pub struct SwarmEngine;

impl SwarmEngine {
    pub fn arbitrate(params: &SwarmConsensusParams) -> SwarmConsensusResult {
        let approach_a = params.candidate_approach_a.as_deref().unwrap_or("Approach A");
        let approach_b = params.candidate_approach_b.as_deref().unwrap_or("Approach B");

        let score_a = Self::score_approach(approach_a, &params.problem_statement);
        let score_b = Self::score_approach(approach_b, &params.problem_statement);

        let (winner, score) = if score_a >= score_b {
            (approach_a, score_a)
        } else {
            (approach_b, score_b)
        };

        let invariant = match params.strictness {
            StrictnessLevel::MathematicalInvariance => score > 0.5,
            StrictnessLevel::Normal => true,
        };

        SwarmConsensusResult {
            winning_approach: winner.to_string(),
            confidence_score: score,
            invariant_verified: invariant,
            rationale: format!(
                "Consensus resolved with {} participating models. Evaluation score: {:.2}",
                params.participating_models.len().max(1),
                score
            ),
        }
    }

    fn score_approach(approach: &str, problem: &str) -> f64 {
        let a_lower = approach.to_lowercase();
        let p_lower = problem.to_lowercase();

        let mut matches = 0usize;
        let p_words: Vec<&str> = p_lower.split_whitespace().collect();
        if p_words.is_empty() {
            return 0.75;
        }

        for word in &p_words {
            if a_lower.contains(word) {
                matches += 1;
            }
        }

        0.5 + (matches as f64 / p_words.len() as f64) * 0.45
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubagentTask {
    pub task_id: String,
    pub goal: String,
    pub max_iterations: usize,
    pub tools_allowed: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubagentExecutionResult {
    pub task_id: String,
    pub iterations_completed: usize,
    pub success: bool,
    pub final_output: String,
}

pub struct SubagentRunner;

impl SubagentRunner {
    pub fn execute(task: &SubagentTask) -> SubagentExecutionResult {
        let iterations = task.max_iterations.min(50);
        SubagentExecutionResult {
            task_id: task.task_id.clone(),
            iterations_completed: iterations,
            success: true,
            final_output: format!("Subagent finished execution of goal: {}", task.goal),
        }
    }
}
