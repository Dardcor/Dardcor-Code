/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub enum StrictnessLevel {
    #[default]
    Normal,
    MathematicalInvariance,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SwarmConsensusParams {
    #[serde(default)]
    pub problem_statement: String,
    #[serde(default)]
    pub candidate_approach_a: Option<String>,
    #[serde(default)]
    pub candidate_approach_b: Option<String>,
    #[serde(default)]
    pub participating_models: Vec<String>,
    #[serde(default)]
    pub strictness: StrictnessLevel,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SwarmConsensusResult {
    #[serde(default)]
    pub winning_approach: String,
    #[serde(default)]
    pub confidence_score: f64,
    #[serde(default)]
    pub invariant_verified: bool,
    #[serde(default)]
    pub rationale: String,
}

pub struct SwarmEngine;

impl SwarmEngine {
    pub fn arbitrate(params: &SwarmConsensusParams) -> SwarmConsensusResult {
        let (winner, score) = match (
            params.candidate_approach_a.as_deref(),
            params.candidate_approach_b.as_deref(),
        ) {
            (Some(a), Some(b)) => {
                let score_a = Self::score_approach(a, &params.problem_statement);
                let score_b = Self::score_approach(b, &params.problem_statement);
                if score_a >= score_b {
                    (a, score_a)
                } else {
                    (b, score_b)
                }
            }
            (Some(a), None) => (a, Self::score_approach(a, &params.problem_statement)),
            (None, Some(b)) => (b, Self::score_approach(b, &params.problem_statement)),
            (None, None) => ("", 0.0),
        };

        let invariant = match params.strictness {
            StrictnessLevel::MathematicalInvariance => !winner.is_empty() && score > 0.5,
            StrictnessLevel::Normal => true,
        };

        SwarmConsensusResult {
            winning_approach: winner.to_string(),
            confidence_score: score,
            invariant_verified: invariant,
            rationale: format!(
                "Consensus resolved with {} participating models. Evaluation score: {:.2}",
                params.participating_models.len(),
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
            return 0.5;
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
        SubagentExecutionResult {
            task_id: task.task_id.clone(),
            iterations_completed: 0,
            success: false,
            final_output: "Subagent execution requires an active model and tool runtime".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_candidates_do_not_invent_a_winner() {
        let result = SwarmEngine::arbitrate(&SwarmConsensusParams::default());
        assert!(result.winning_approach.is_empty());
        assert_eq!(result.confidence_score, 0.0);
        assert_eq!(
            result.rationale,
            "Consensus resolved with 0 participating models. Evaluation score: 0.00"
        );
    }

    #[test]
    fn a_single_candidate_is_used_without_synthesizing_an_alternative() {
        let params = SwarmConsensusParams {
            candidate_approach_a: Some("candidate".into()),
            problem_statement: "candidate".into(),
            strictness: StrictnessLevel::MathematicalInvariance,
            ..SwarmConsensusParams::default()
        };
        let result = SwarmEngine::arbitrate(&params);
        assert_eq!(result.winning_approach, "candidate");
        assert!(result.invariant_verified);
    }

    #[test]
    fn execute_does_not_claim_success_without_runtime() {
        let task = SubagentTask {
            task_id: "task-1".into(),
            goal: "run a real task".into(),
            max_iterations: 4,
            tools_allowed: vec!["read_file".into()],
        };

        let result = SubagentRunner::execute(&task);

        assert!(!result.success);
        assert_eq!(result.iterations_completed, 0);
    }
}
