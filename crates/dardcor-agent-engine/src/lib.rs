/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

pub mod agent_loop;
pub mod checkpoint;
pub mod chronicle_tracker;
pub mod circuit_breaker;
pub mod code_block_processor;
pub mod code_review;
pub mod commit_gen;
pub mod context_compactor;
pub mod context_packer;
pub mod conversation_store;
pub mod diagnostics;
pub mod doom_loop;
pub mod hooks;
pub mod ignore_rules;
pub mod inline_completion;
pub mod mcp_client;
pub mod network_retry;
pub mod prompt_file_parser;
pub mod rules;
pub mod safety_guard;
pub mod smart_edit;
pub mod snapshot_tracker;
pub mod swarm;
pub mod terminal_guard;
pub mod tool_grouping;
pub mod trajectory_tracker;
pub mod workspace_chunk_indexer;
pub mod workspace_search;

pub use agent_loop::{
    AgentExecutionPlan, AgentLoopEngine, AgentRunResult, AgentStep, AgentToolCall, AgentToolResult,
    ToolExecutor, DEFAULT_MAX_STEPS, DOOM_LOOP_THRESHOLD, DOOM_LOOP_WARNING, MAX_STEPS_PROMPT,
};
pub use checkpoint::{Checkpoint, CheckpointError, CheckpointManager};
pub use chronicle_tracker::{ChronicleTracker, TrackedRef, TrackedRefType};
pub use circuit_breaker::{CircuitBreaker, CircuitBreakerConfig, ToolCallRecord};
pub use code_block_processor::{CodeBlockProcessor, ExtractedCodeBlock};
pub use code_review::{
    CodeReviewEngine, DiffHunk, FileDiff, ReviewFinding, ReviewReport, ReviewSeverity,
};
pub use commit_gen::{CommitGenEngine, CommitProposal};
pub use context_compactor::{ContextCompactor, TruncationResult};
pub use context_packer::{
    CacheBreakpoint, ChatMessageItem, ContextBudget, ContextPacker, TaggedChatMessage,
};
pub use conversation_store::{ConversationMessage, ConversationStore, StoredConversation};
pub use diagnostics::{DiagnosticEngine, DiagnosticItem, DiagnosticLevel};
pub use doom_loop::{DoomLoopCheckResult, DoomLoopDetector};
pub use hooks::{ChatHookEngine, HookDecision, HookEvent, HookRule};
pub use ignore_rules::IgnoreRuleSet;
pub use inline_completion::{
    CompletionChoice, CompletionRequest, CompletionResponse, InlineCompletionEngine,
};
pub use mcp_client::{
    JsonRpcRequest, JsonRpcResponse, McpProtocolCodec, McpResourceDefinition, McpServerMetadata,
    McpToolDefinition,
};
pub use network_retry::{NetworkRetry, RetryOptions};
pub use prompt_file_parser::{PromptFile, PromptFileParser};
pub use rules::{RuleItem, RuleLoader};
pub use safety_guard::{SafetyConfig, SafetyError, SafetyGuard};
pub use smart_edit::{SmartEditError, SmartEditOptions, SmartEditResult, SmartEditor};
pub use snapshot_tracker::{FileSnapshot, SnapshotTracker};
pub use swarm::{
    StrictnessLevel, SubagentExecutionResult, SubagentRunner, SubagentTask, SwarmConsensusParams,
    SwarmConsensusResult, SwarmEngine,
};
pub use terminal_guard::{CommandSecurityAnalysis, RiskLevel, TerminalSecurityGuard};
pub use tool_grouping::{ToolDescriptor, VirtualToolGrouper};
pub use trajectory_tracker::{
    LlmRequestRecord, SpanRecord, TokenUsageSummary, TrajectorySummary, TrajectoryToolCallRecord,
    TrajectoryTracker,
};
pub use workspace_chunk_indexer::{ChunkingConfig, CodeChunk, WorkspaceChunkIndexer};
pub use workspace_search::{SearchChunk, SearchResult, WorkspaceIndex};

pub fn version() -> &'static str {
    "1.0.1"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_version() {
        assert_eq!(version(), "1.0.1");
    }

    #[test]
    fn test_exact_match_layer1() {
        let original = "let a = 10;\nlet b = 20;\nlet c = 30;\n";
        let target = "let b = 20;";
        let replacement = "let b = 99;";
        let opts = SmartEditOptions::default();
        let res = SmartEditor::replace(original, target, replacement, &opts).unwrap();
        assert_eq!(res.layer_matched, 1);
        assert_eq!(res.new_content, "let a = 10;\nlet b = 99;\nlet c = 30;\n");
    }

    #[test]
    fn test_line_trimmed_match_layer2() {
        let original = "fn calculate() {\n    let sum = 42;\n}\n";
        let target = "fn calculate() {  \n    let sum = 42;  \n}  ";
        let replacement = "fn calculate() {\n    let sum = 100;\n}";
        let opts = SmartEditOptions::default();
        let res = SmartEditor::replace(original, target, replacement, &opts).unwrap();
        assert_eq!(res.layer_matched, 2);
        assert!(res.new_content.contains("let sum = 100;"));
    }

    #[test]
    fn test_whitespace_normalized_layer3() {
        let original = "const data = [ 1,   2,   3 ];\n";
        let target = "const data = [ 1, 2, 3 ];";
        let replacement = "const data = [ 4, 5, 6 ];";
        let opts = SmartEditOptions::default();
        let res = SmartEditor::replace(original, target, replacement, &opts).unwrap();
        assert_eq!(res.layer_matched, 3);
        assert_eq!(res.new_content, "const data = [ 4, 5, 6 ];\n");
    }

    #[test]
    fn test_swarm_arbitrate() {
        let params = SwarmConsensusParams {
            problem_statement: "refactor memory management to rust".to_string(),
            candidate_approach_a: Some("rewrite engine core in rust".to_string()),
            candidate_approach_b: Some("use legacy script wrapper".to_string()),
            participating_models: vec!["gpt-4o".to_string(), "claude-3-7-sonnet".to_string()],
            strictness: StrictnessLevel::MathematicalInvariance,
        };
        let res = SwarmEngine::arbitrate(&params);
        assert_eq!(res.winning_approach, "rewrite engine core in rust");
        assert!(res.invariant_verified);
    }

    #[test]
    fn test_subagent_execute() {
        let task = SubagentTask {
            task_id: "task-001".to_string(),
            goal: "verify rust compilation".to_string(),
            max_iterations: 10,
            tools_allowed: vec!["cargo_build".to_string()],
        };
        let res = SubagentRunner::execute(&task);
        assert!(!res.success);
        assert_eq!(res.task_id, "task-001");
    }

    #[test]
    fn test_inline_completion_prompt_and_sanitization() {
        let req = CompletionRequest {
            file_path: "src/main.rs".to_string(),
            language_id: "rust".to_string(),
            prefix: "fn add(a: i32, b: i32) -> i32 {\n    ".to_string(),
            suffix: "\n}\n".to_string(),
            max_tokens: 32,
            temperature: 0.2,
            stop_sequences: vec!["\n}\n".to_string()],
        };
        let prompt = InlineCompletionEngine::construct_prompt(&req);
        assert!(prompt.contains("<PRE>"));
        assert!(prompt.contains("src/main.rs"));

        let raw = "a + b\n<EOT>";
        let clean = InlineCompletionEngine::sanitize_completion(raw, &req.prefix, &req.suffix);
        assert_eq!(clean, "a + b\n");
    }

    #[test]
    fn test_code_review_security_detection() {
        let diff = r#"diff --git a/src/auth.rs b/src/auth.rs
index 111..222 100644
--- a/src/auth.rs
+++ b/src/auth.rs
@@ -10,3 +10,4 @@
 fn authenticate() {
+    let api_key = "sk-1234567890abcdef1234567890abcdef";
+    let bad = eval("malicious()");
 }
"#;
        let report = CodeReviewEngine::analyze_diff(diff);
        assert!(!report.passed);
        assert_eq!(report.findings.len(), 2);
        assert_eq!(report.findings[0].rule_id, "SEC001");
        assert_eq!(report.findings[1].rule_id, "SEC002");
    }

    #[test]
    fn test_diagnostic_parsing_and_repair_prompt() {
        let output = r#"error[E0308]: mismatched types
  --> src/main.rs:14:5
   |
14 |     42
   |     ^^ expected `()`, found integer
"#;
        let items = DiagnosticEngine::parse_compiler_output(output);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].file_path, "src/main.rs");
        assert_eq!(items[0].line, 14);
        assert_eq!(items[0].code.as_deref(), Some("E0308"));

        let prompt = DiagnosticEngine::build_repair_prompt(&items, Some("fn main() { 42 }"));
        assert!(prompt.contains("E0308"));
        assert!(prompt.contains("src/main.rs:14:5"));
    }

    #[test]
    fn test_commit_gen_deduction() {
        let files = vec![
            "crates/dardcor-agent-engine/src/diagnostics.rs".to_string(),
            "crates/dardcor-agent-engine/src/lib.rs".to_string(),
        ];
        let diff = "+pub fn parse_compiler_output";
        let proposal = CommitGenEngine::deduce_from_changed_files(&files, diff);
        assert_eq!(proposal.commit_type, "feat");
        assert_eq!(proposal.scope.as_deref(), Some("agent-engine"));
        let msg = proposal.to_formatted_message();
        assert!(msg.starts_with("feat(agent-engine):"));
    }

    #[test]
    fn test_context_packer_budgeting() {
        let history = vec![
            ChatMessageItem {
                role: "user".to_string(),
                content: "hello".to_string(),
            },
            ChatMessageItem {
                role: "assistant".to_string(),
                content: "hi there".to_string(),
            },
            ChatMessageItem {
                role: "user".to_string(),
                content: "write rust code".to_string(),
            },
        ];
        let files = vec![("main.rs", "fn main() {}")];
        let budget = ContextBudget::default();
        let packed =
            ContextPacker::pack_conversation("You are Dardcor Code", &history, &files, &budget);
        assert_eq!(packed.len(), 4);
        assert_eq!(packed[0].role, "system");
        assert!(packed[0].content.contains("main.rs"));
        assert_eq!(packed[3].content, "write rust code");
    }

    #[test]
    fn test_rules_loader_and_formatting() {
        let mut loader = RuleLoader::new();
        loader.add_rule(RuleItem {
            name: "rust-guidelines".to_string(),
            source_path: std::path::PathBuf::from(".dardcor/rules/rust.md"),
            content: "Always use Result and anyhow".to_string(),
            always_apply: true,
            globs: vec!["*.rs".to_string()],
        });
        let prompt = loader.format_rules_prompt(Some("crates/core/src/lib.rs"));
        assert!(prompt.contains("<project_rules>"));
        assert!(prompt.contains("Always use Result and anyhow"));
    }

    #[test]
    fn test_workspace_search_bm25_ranking() {
        let mut index = WorkspaceIndex::new();
        index.index_file(
            "src/network.rs",
            "pub fn connect_socket() -> Result<()> {\n    println!(\"connect\");\n    Ok(())\n}\n",
        );
        index.index_file(
            "src/database.rs",
            "pub fn open_sqlite_store() -> Result<()> {\n    println!(\"database\");\n    Ok(())\n}\n",
        );
        let results = index.search("socket", 5);
        assert!(!results.is_empty());
        assert_eq!(results[0].chunk.file_path, "src/network.rs");
    }

    #[tokio::test]
    async fn test_agent_loop_turn_execution() {
        struct MockExecutor;
        #[async_trait::async_trait]
        impl ToolExecutor for MockExecutor {
            async fn execute(
                &self,
                name: &str,
                _args: serde_json::Value,
            ) -> Result<String, String> {
                if name == "echo" {
                    Ok("echoed_success".to_string())
                } else {
                    Err("unknown tool".to_string())
                }
            }
        }

        let mut engine = AgentLoopEngine::new(5);
        let exec = std::sync::Arc::new(MockExecutor);

        let res = engine
            .run_turn("test task", exec, |step, _prev| {
                if step == 0 {
                    Some((
                        Some("I should call echo tool".to_string()),
                        vec![AgentToolCall {
                            id: "call-1".to_string(),
                            name: "echo".to_string(),
                            arguments: serde_json::json!({ "msg": "hi" }),
                        }],
                        None,
                    ))
                } else if step == 1 {
                    Some((
                        Some("Task completed".to_string()),
                        Vec::new(),
                        Some("All done!".to_string()),
                    ))
                } else {
                    None
                }
            })
            .await;

        assert!(res.completed);
        assert_eq!(res.iterations, 2);
        assert_eq!(res.final_text, "All done!");
    }

    #[test]
    fn test_mcp_protocol_codec() {
        let init_req = McpProtocolCodec::build_initialize_request(1, "Dardcor-Code", "1.0.1");
        assert_eq!(init_req.method, "initialize");
        assert_eq!(init_req.id, 1);

        let tools_resp = JsonRpcResponse {
            jsonrpc: "2.0".to_string(),
            id: 2,
            result: Some(serde_json::json!({
                "tools": [{
                    "name": "calculate",
                    "description": "Calculates math expression",
                    "inputSchema": { "type": "object" }
                }]
            })),
            error: None,
        };
        let tools = McpProtocolCodec::parse_tools_response(&tools_resp).unwrap();
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].name, "calculate");
    }

    #[test]
    fn test_terminal_guard_risk_detection() {
        let safe = TerminalSecurityGuard::analyze_command("cargo test", None);
        assert_eq!(safe.risk_level, RiskLevel::Safe);
        assert!(!safe.requires_approval);

        let dangerous = TerminalSecurityGuard::analyze_command("rm -rf /", None);
        assert_eq!(dangerous.risk_level, RiskLevel::Dangerous);
        assert!(dangerous.requires_approval);

        let caution = TerminalSecurityGuard::analyze_command("git clean -f", None);
        assert_eq!(caution.risk_level, RiskLevel::Caution);
    }

    #[test]
    fn test_code_block_processor_extraction() {
        let md =
            "# Title\nSome text\n```rust // filepath: src/main.rs\nfn main() {}\n```\nAfter text";
        let blocks = CodeBlockProcessor::extract_blocks(md);
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].language, "rust");
        assert_eq!(blocks[0].file_path, Some("src/main.rs".to_string()));
        assert_eq!(blocks[0].code, "fn main() {}");
    }

    #[test]
    fn test_chronicle_tracker_extraction() {
        let args = serde_json::json!({ "filePath": "crates/core.rs" });
        let fp = ChronicleTracker::extract_file_path_from_tool("write_file", &args);
        assert_eq!(fp, Some("crates/core.rs".to_string()));

        let cmd = "gh pr create --title 'Feature'";
        let out = "Created PR: https://github.com/dardcor/repo/pull/42";
        let refs = ChronicleTracker::extract_refs_from_command(cmd, out);
        assert_eq!(refs.len(), 1);
        assert_eq!(refs[0].ref_type, TrackedRefType::Pr);
        assert_eq!(refs[0].ref_value, "42");
    }

    #[test]
    fn test_conversation_store_lifecycle() {
        let mut store = ConversationStore::new(2);
        let conv1 = StoredConversation {
            session_id: "s1".to_string(),
            response_id: "r1".to_string(),
            messages: vec![ConversationMessage {
                role: "user".to_string(),
                content: "Hi".to_string(),
                timestamp_ms: 100,
            }],
            created_at_ms: 100,
        };
        let conv2 = StoredConversation {
            session_id: "s2".to_string(),
            response_id: "r2".to_string(),
            messages: vec![],
            created_at_ms: 200,
        };
        store.add("r1", conv1);
        store.add("r2", conv2);
        assert_eq!(store.count(), 2);
        assert!(store.get("r1").is_some());

        let cleaned = store.cleanup_session("s1");
        assert_eq!(cleaned, 1);
        assert_eq!(store.count(), 1);
    }

    #[test]
    fn test_ignore_rules_filtering() {
        let mut rules = IgnoreRuleSet::new();
        rules.add_pattern("*.log");
        rules.add_pattern("secret_dir/");

        assert!(rules.is_ignored("app.log"));
        assert!(rules.is_ignored("target/debug/build"));
        assert!(rules.is_ignored("secret_dir/config.json"));
        assert!(!rules.is_ignored("src/lib.rs"));
    }

    #[test]
    fn test_doom_loop_detector() {
        let mut detector = DoomLoopDetector::new(3, 10);
        let arg = serde_json::json!({"query": "index.ts"});

        let r1 = detector.record_and_check("find_files", &arg);
        assert!(!r1.is_doom_loop);

        let r2 = detector.record_and_check("find_files", &arg);
        assert!(!r2.is_doom_loop);

        let r3 = detector.record_and_check("find_files", &arg);
        assert!(r3.is_doom_loop);
        assert!(r3.message.unwrap().contains("find_files"));

        detector.reset();
        assert_eq!(detector.history().len(), 0);
    }

    #[test]
    fn test_context_compactor_and_tokens() {
        let text = "Line 1\nLine 2\nLine 3\nLine 4\nLine 5\n";
        let res = ContextCompactor::truncate_tool_output(text, Some(100), Some(3));
        assert!(res.truncated);
        assert!(res.text.contains("Truncated: showing first 3 of"));

        let short_res = ContextCompactor::truncate_tool_output("short", Some(100), Some(10));
        assert!(!short_res.truncated);
        assert_eq!(short_res.text, "short");

        assert!(ContextCompactor::should_compact(85, 100, Some(0.8)));
        assert!(!ContextCompactor::should_compact(70, 100, Some(0.8)));
    }

    #[test]
    fn test_network_retry_and_snapshot_tracker() {
        assert!(NetworkRetry::is_transient_error(
            Some(429),
            "Too Many Requests"
        ));
        assert!(NetworkRetry::is_transient_error(Some(502), "Bad Gateway"));
        assert!(NetworkRetry::is_transient_error(
            None,
            "connection reset by peer econnreset"
        ));
        assert!(!NetworkRetry::is_transient_error(Some(400), "Bad Request"));

        let d = NetworkRetry::calculate_delay(1, 1000, 30000, 1.0);
        assert_eq!(d, 1000);

        let mut tracker = SnapshotTracker::new();
        tracker.track("file.txt", "initial content");
        assert!(tracker.has("file.txt"));
        assert!(!tracker.has_modified("file.txt"));

        tracker.update("file.txt", "modified content");
        assert!(tracker.has_modified("file.txt"));
        assert_eq!(
            tracker.get("file.txt").unwrap().current_content,
            "modified content"
        );
        assert_eq!(tracker.all_modified().len(), 1);
    }

    #[test]
    fn test_prompt_file_parser() {
        let content = "---\nname: test-agent\ndescription: Test agent description\nmodel: gpt-4o\napplyTo: 'src/**/*.rs'\ntools:\n  - search\n  - read_file\nhandoffs:\n  - plan\nargument-hint: Specify file\n---\n# Agent Instruction\nExecute carefully.";
        let parsed = PromptFileParser::parse(content);
        assert_eq!(parsed.name.as_deref(), Some("test-agent"));
        assert_eq!(
            parsed.description.as_deref(),
            Some("Test agent description")
        );
        assert_eq!(parsed.model.as_deref(), Some("gpt-4o"));
        assert_eq!(parsed.apply_to, vec!["src/**/*.rs".to_string()]);
        assert_eq!(
            parsed.tools,
            vec!["search".to_string(), "read_file".to_string()]
        );
        assert_eq!(parsed.handoffs, vec!["plan".to_string()]);
        assert_eq!(parsed.argument_hint.as_deref(), Some("Specify file"));
        assert_eq!(parsed.body, "# Agent Instruction\nExecute carefully.");
    }

    #[test]
    fn test_trajectory_tracker() {
        let mut tracker = TrajectoryTracker::new("sess_test_123");
        let span1 = tracker.start_span("agent_turn", None);
        tracker.record_span_attr(&span1, "phase", serde_json::json!("planning"));
        let tool_call = tracker.record_tool_call(
            "read_file",
            serde_json::json!({"path": "src/main.rs"}),
            Some("file contents".to_string()),
            false,
            42,
        );
        let llm_req = tracker.record_llm_request("gpt-4o", 150, 50, 320, Some("stop"));
        tracker.end_span(&span1, "ok");
        tracker.finish();

        assert_eq!(tracker.session_id, "sess_test_123");
        assert_eq!(tracker.spans.len(), 1);
        assert_eq!(tracker.tool_calls.len(), 1);
        assert_eq!(tracker.llm_requests.len(), 1);
        assert_eq!(tracker.token_usage.total_prompt_tokens, 150);
        assert_eq!(tracker.token_usage.total_completion_tokens, 50);
        assert_eq!(tracker.token_usage.total_tokens, 200);
        assert!(tracker.token_usage.estimated_cost_usd > 0.0);

        let json_str = tracker.export_json().unwrap();
        let loaded = TrajectoryTracker::from_json(&json_str).unwrap();
        assert_eq!(loaded.session_id, "sess_test_123");
        assert_eq!(loaded.tool_calls[0].call_id, tool_call);
        assert_eq!(loaded.llm_requests[0].request_id, llm_req);
    }

    #[test]
    fn test_workspace_chunk_indexer() {
        let mut indexer = WorkspaceChunkIndexer::new(ChunkingConfig {
            window_size_lines: 3,
            overlap_lines: 1,
            max_chars_per_chunk: 2000,
        });
        let content = "line 1\nline 2\nline 3\nline 4\nline 5\n";
        let chunks = indexer.index_file("test.rs", content);
        assert!(!chunks.is_empty());
        assert_eq!(chunks[0].start_line, 1);
        assert_eq!(chunks[0].end_line, 3);
        assert_eq!(chunks[0].language.as_deref(), Some("rust"));

        let file_chunks = indexer.get_file_chunks("test.rs");
        assert_eq!(file_chunks.len(), chunks.len());

        let target_chunk = indexer.get_chunk_at_line("test.rs", 4);
        assert!(target_chunk.is_some());

        let searched = indexer.search_chunks("line", 2);
        assert!(!searched.is_empty());
    }
}
