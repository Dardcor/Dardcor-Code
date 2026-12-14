/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

#![allow(clippy::not_unsafe_ptr_arg_deref)]

use dardcor_agent_engine::{
    ChunkingConfig, CodeBlockProcessor, CodeReviewEngine, CommitGenEngine, ContextCompactor,
    DiagnosticEngine, DoomLoopDetector, IgnoreRuleSet, InlineCompletionEngine, JsonRpcRequest,
    McpProtocolCodec, PromptFileParser, RuleItem, RuleLoader, SmartEditOptions, SmartEditor,
    StrictnessLevel, SubagentRunner, SubagentTask, SwarmConsensusParams, SwarmEngine,
    TerminalSecurityGuard, TrajectoryTracker, WorkspaceChunkIndexer,
};
use dardcor_buffer::PieceTree;
use dardcor_router::{CursorChecksumGenerator, DardcorIdentitySanitizer};
use dardcor_tools::{DirectoryTreeScanner, GitInspector, PatchParser, TreeScannerOptions};
use std::ffi::{CStr, CString};
use std::os::raw::c_char;

#[no_mangle]
pub extern "C" fn dardcor_core_version() -> *const c_char {
    concat!("1.0.1", "\0").as_ptr() as *const c_char
}

#[no_mangle]
pub extern "C" fn dardcor_smart_edit(
    original: *const c_char,
    target: *const c_char,
    replacement: *const c_char,
) -> *mut c_char {
    if original.is_null() || target.is_null() || replacement.is_null() {
        return std::ptr::null_mut();
    }

    let orig_str = match unsafe { CStr::from_ptr(original) }.to_str() {
        Ok(s) => s,
        Err(_) => return std::ptr::null_mut(),
    };

    let target_str = match unsafe { CStr::from_ptr(target) }.to_str() {
        Ok(s) => s,
        Err(_) => return std::ptr::null_mut(),
    };

    let rep_str = match unsafe { CStr::from_ptr(replacement) }.to_str() {
        Ok(s) => s,
        Err(_) => return std::ptr::null_mut(),
    };

    let opts = SmartEditOptions::default();
    match SmartEditor::replace(orig_str, target_str, rep_str, &opts) {
        Ok(res) => match CString::new(res.new_content) {
            Ok(c_str) => c_str.into_raw(),
            Err(_) => std::ptr::null_mut(),
        },
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "C" fn dardcor_buffer_create(initial_text: *const c_char) -> *mut PieceTree {
    let text = if initial_text.is_null() {
        ""
    } else {
        unsafe { CStr::from_ptr(initial_text) }
            .to_str()
            .unwrap_or_default()
    };

    let tree = Box::new(PieceTree::new(text));
    Box::into_raw(tree)
}

#[no_mangle]
pub extern "C" fn dardcor_buffer_insert(
    handle: *mut PieceTree,
    offset: usize,
    text: *const c_char,
) {
    if handle.is_null() || text.is_null() {
        return;
    }

    if let Ok(s) = unsafe { CStr::from_ptr(text) }.to_str() {
        let tree = unsafe { &mut *handle };
        tree.insert(offset, s);
    }
}

#[no_mangle]
pub extern "C" fn dardcor_buffer_delete(handle: *mut PieceTree, offset: usize, length: usize) {
    if handle.is_null() {
        return;
    }

    let tree = unsafe { &mut *handle };
    tree.delete(offset, length);
}

#[no_mangle]
pub extern "C" fn dardcor_buffer_get_content(handle: *mut PieceTree) -> *mut c_char {
    if handle.is_null() {
        return std::ptr::null_mut();
    }

    let tree = unsafe { &*handle };
    let content = tree.to_string_content();
    match CString::new(content) {
        Ok(c_str) => c_str.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "C" fn dardcor_buffer_free(handle: *mut PieceTree) {
    if !handle.is_null() {
        unsafe {
            let _ = Box::from_raw(handle);
        }
    }
}

#[no_mangle]
pub extern "C" fn dardcor_swarm_arbitrate(
    problem: *const c_char,
    approach_a: *const c_char,
    approach_b: *const c_char,
) -> *mut c_char {
    if problem.is_null() {
        return std::ptr::null_mut();
    }

    let p_str = match unsafe { CStr::from_ptr(problem) }.to_str() {
        Ok(s) => s.to_string(),
        Err(_) => return std::ptr::null_mut(),
    };

    let a_str = if approach_a.is_null() {
        None
    } else {
        unsafe { CStr::from_ptr(approach_a) }
            .to_str()
            .ok()
            .map(|s| s.to_string())
    };

    let b_str = if approach_b.is_null() {
        None
    } else {
        unsafe { CStr::from_ptr(approach_b) }
            .to_str()
            .ok()
            .map(|s| s.to_string())
    };

    let params = SwarmConsensusParams {
        problem_statement: p_str,
        candidate_approach_a: a_str,
        candidate_approach_b: b_str,
        participating_models: vec!["gpt-4o".to_string(), "claude-3-7-sonnet".to_string()],
        strictness: StrictnessLevel::MathematicalInvariance,
    };

    let result = SwarmEngine::arbitrate(&params);
    match serde_json::to_string(&result) {
        Ok(json_str) => match CString::new(json_str) {
            Ok(c_str) => c_str.into_raw(),
            Err(_) => std::ptr::null_mut(),
        },
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "C" fn dardcor_subagent_run(
    task_id: *const c_char,
    goal: *const c_char,
    max_iterations: usize,
) -> *mut c_char {
    if task_id.is_null() || goal.is_null() {
        return std::ptr::null_mut();
    }

    let t_id = match unsafe { CStr::from_ptr(task_id) }.to_str() {
        Ok(s) => s.to_string(),
        Err(_) => return std::ptr::null_mut(),
    };

    let g_str = match unsafe { CStr::from_ptr(goal) }.to_str() {
        Ok(s) => s.to_string(),
        Err(_) => return std::ptr::null_mut(),
    };

    let task = SubagentTask {
        task_id: t_id,
        goal: g_str,
        max_iterations,
        tools_allowed: vec![],
    };

    let result = SubagentRunner::execute(&task);
    match serde_json::to_string(&result) {
        Ok(json_str) => match CString::new(json_str) {
            Ok(c_str) => c_str.into_raw(),
            Err(_) => std::ptr::null_mut(),
        },
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "C" fn dardcor_grep(
    dir_path: *const c_char,
    pattern: *const c_char,
    max_results: usize,
) -> *mut c_char {
    if dir_path.is_null() || pattern.is_null() {
        return std::ptr::null_mut();
    }

    let d_str = match unsafe { CStr::from_ptr(dir_path) }.to_str() {
        Ok(s) => s,
        Err(_) => return std::ptr::null_mut(),
    };

    let p_str = match unsafe { CStr::from_ptr(pattern) }.to_str() {
        Ok(s) => s,
        Err(_) => return std::ptr::null_mut(),
    };

    match dardcor_tools::FsTools::grep_search(d_str, p_str, max_results) {
        Ok(matches) => match serde_json::to_string(&matches) {
            Ok(json_str) => match CString::new(json_str) {
                Ok(c_str) => c_str.into_raw(),
                Err(_) => std::ptr::null_mut(),
            },
            Err(_) => std::ptr::null_mut(),
        },
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "C" fn dardcor_code_review(raw_diff: *const c_char) -> *mut c_char {
    if raw_diff.is_null() {
        return std::ptr::null_mut();
    }

    let diff_str = match unsafe { CStr::from_ptr(raw_diff) }.to_str() {
        Ok(s) => s,
        Err(_) => return std::ptr::null_mut(),
    };

    let report = CodeReviewEngine::analyze_diff(diff_str);
    match serde_json::to_string(&report) {
        Ok(json_str) => match CString::new(json_str) {
            Ok(c_str) => c_str.into_raw(),
            Err(_) => std::ptr::null_mut(),
        },
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "C" fn dardcor_diagnostics_parse(compiler_output: *const c_char) -> *mut c_char {
    if compiler_output.is_null() {
        return std::ptr::null_mut();
    }

    let out_str = match unsafe { CStr::from_ptr(compiler_output) }.to_str() {
        Ok(s) => s,
        Err(_) => return std::ptr::null_mut(),
    };

    let diags = DiagnosticEngine::parse_compiler_output(out_str);
    match serde_json::to_string(&diags) {
        Ok(json_str) => match CString::new(json_str) {
            Ok(c_str) => c_str.into_raw(),
            Err(_) => std::ptr::null_mut(),
        },
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "C" fn dardcor_commit_deduce(
    changed_files_csv: *const c_char,
    diff_snippet: *const c_char,
) -> *mut c_char {
    let files_str = if changed_files_csv.is_null() {
        ""
    } else {
        unsafe { CStr::from_ptr(changed_files_csv) }
            .to_str()
            .unwrap_or("")
    };

    let diff_str = if diff_snippet.is_null() {
        ""
    } else {
        unsafe { CStr::from_ptr(diff_snippet) }
            .to_str()
            .unwrap_or("")
    };

    let files: Vec<String> = files_str
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    let proposal = CommitGenEngine::deduce_from_changed_files(&files, diff_str);
    match serde_json::to_string(&proposal) {
        Ok(json_str) => match CString::new(json_str) {
            Ok(c_str) => c_str.into_raw(),
            Err(_) => std::ptr::null_mut(),
        },
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "C" fn dardcor_inline_sanitize(
    raw: *const c_char,
    prefix: *const c_char,
    suffix: *const c_char,
) -> *mut c_char {
    if raw.is_null() {
        return std::ptr::null_mut();
    }

    let raw_str = match unsafe { CStr::from_ptr(raw) }.to_str() {
        Ok(s) => s,
        Err(_) => return std::ptr::null_mut(),
    };

    let p_str = if prefix.is_null() {
        ""
    } else {
        unsafe { CStr::from_ptr(prefix) }.to_str().unwrap_or("")
    };

    let s_str = if suffix.is_null() {
        ""
    } else {
        unsafe { CStr::from_ptr(suffix) }.to_str().unwrap_or("")
    };

    let clean = InlineCompletionEngine::sanitize_completion(raw_str, p_str, s_str);
    match CString::new(clean) {
        Ok(c_str) => c_str.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "C" fn dardcor_rules_discover(workspace_dir: *const c_char) -> *mut c_char {
    if workspace_dir.is_null() {
        return std::ptr::null_mut();
    }

    let dir_str = match unsafe { CStr::from_ptr(workspace_dir) }.to_str() {
        Ok(s) => s,
        Err(_) => return std::ptr::null_mut(),
    };

    let rules = RuleLoader::discover(dir_str);
    match serde_json::to_string(&rules) {
        Ok(json_str) => match CString::new(json_str) {
            Ok(c_str) => c_str.into_raw(),
            Err(_) => std::ptr::null_mut(),
        },
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "C" fn dardcor_rules_format(rules_json: *const c_char) -> *mut c_char {
    if rules_json.is_null() {
        return std::ptr::null_mut();
    }

    let json_str = match unsafe { CStr::from_ptr(rules_json) }.to_str() {
        Ok(s) => s,
        Err(_) => return std::ptr::null_mut(),
    };

    let rules: Vec<RuleItem> = match serde_json::from_str(json_str) {
        Ok(r) => r,
        Err(_) => return std::ptr::null_mut(),
    };

    let formatted = RuleLoader::format_for_prompt(&rules);
    match CString::new(formatted) {
        Ok(c_str) => c_str.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "C" fn dardcor_mcp_encode_request(
    id: u64,
    method: *const c_char,
    params_json: *const c_char,
) -> *mut c_char {
    if method.is_null() {
        return std::ptr::null_mut();
    }

    let method_str = match unsafe { CStr::from_ptr(method) }.to_str() {
        Ok(s) => s,
        Err(_) => return std::ptr::null_mut(),
    };

    let params = if params_json.is_null() {
        None
    } else {
        unsafe { CStr::from_ptr(params_json) }
            .to_str()
            .ok()
            .and_then(|s| serde_json::from_str(s).ok())
    };

    let req = JsonRpcRequest {
        jsonrpc: "2.0".to_string(),
        id,
        method: method_str.to_string(),
        params,
    };

    match McpProtocolCodec::encode_request(&req) {
        Ok(encoded) => match CString::new(encoded) {
            Ok(c_str) => c_str.into_raw(),
            Err(_) => std::ptr::null_mut(),
        },
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "C" fn dardcor_git_scan_merge_conflicts(content: *const c_char) -> *mut c_char {
    if content.is_null() {
        return std::ptr::null_mut();
    }

    let text = match unsafe { CStr::from_ptr(content) }.to_str() {
        Ok(s) => s,
        Err(_) => return std::ptr::null_mut(),
    };

    let conflicts = GitInspector::scan_merge_conflicts(text);
    match serde_json::to_string(&conflicts) {
        Ok(json_str) => match CString::new(json_str) {
            Ok(c_str) => c_str.into_raw(),
            Err(_) => std::ptr::null_mut(),
        },
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "C" fn dardcor_git_contains_merge_conflict(content: *const c_char) -> bool {
    if content.is_null() {
        return false;
    }

    match unsafe { CStr::from_ptr(content) }.to_str() {
        Ok(s) => GitInspector::contains_merge_conflict(s),
        Err(_) => false,
    }
}

#[no_mangle]
pub extern "C" fn dardcor_directory_tree_format(
    dir_path: *const c_char,
    max_depth: usize,
) -> *mut c_char {
    if dir_path.is_null() {
        return std::ptr::null_mut();
    }

    let path_str = match unsafe { CStr::from_ptr(dir_path) }.to_str() {
        Ok(s) => s,
        Err(_) => return std::ptr::null_mut(),
    };

    let options = TreeScannerOptions {
        max_depth,
        ..Default::default()
    };

    match DirectoryTreeScanner::scan(path_str, &options) {
        Ok(tree) => {
            let formatted = DirectoryTreeScanner::format_tree(&tree);
            match CString::new(formatted) {
                Ok(c_str) => c_str.into_raw(),
                Err(_) => std::ptr::null_mut(),
            }
        }
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "C" fn dardcor_security_analyze_command(command: *const c_char) -> *mut c_char {
    if command.is_null() {
        return std::ptr::null_mut();
    }

    let cmd_str = match unsafe { CStr::from_ptr(command) }.to_str() {
        Ok(s) => s,
        Err(_) => return std::ptr::null_mut(),
    };

    let analysis = TerminalSecurityGuard::analyze_command(cmd_str, None);
    match serde_json::to_string(&analysis) {
        Ok(json_str) => match CString::new(json_str) {
            Ok(c_str) => c_str.into_raw(),
            Err(_) => std::ptr::null_mut(),
        },
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "C" fn dardcor_code_blocks_extract(markdown: *const c_char) -> *mut c_char {
    if markdown.is_null() {
        return std::ptr::null_mut();
    }

    let md_str = match unsafe { CStr::from_ptr(markdown) }.to_str() {
        Ok(s) => s,
        Err(_) => return std::ptr::null_mut(),
    };

    let blocks = CodeBlockProcessor::extract_blocks(md_str);
    match serde_json::to_string(&blocks) {
        Ok(json_str) => match CString::new(json_str) {
            Ok(c_str) => c_str.into_raw(),
            Err(_) => std::ptr::null_mut(),
        },
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "C" fn dardcor_patch_apply(
    original: *const c_char,
    patch_str: *const c_char,
) -> *mut c_char {
    if original.is_null() || patch_str.is_null() {
        return std::ptr::null_mut();
    }

    let orig_text = match unsafe { CStr::from_ptr(original) }.to_str() {
        Ok(s) => s,
        Err(_) => return std::ptr::null_mut(),
    };

    let p_text = match unsafe { CStr::from_ptr(patch_str) }.to_str() {
        Ok(s) => s,
        Err(_) => return std::ptr::null_mut(),
    };

    let parsed = match PatchParser::parse_patch(p_text) {
        Ok(p) => p,
        Err(_) => return std::ptr::null_mut(),
    };

    let mut current = orig_text.to_string();
    for file in &parsed {
        if !file.chunks.is_empty() {
            match PatchParser::apply_to_content(&current, &file.chunks) {
                Ok(new_text) => current = new_text,
                Err(_) => return std::ptr::null_mut(),
            }
        }
    }

    match CString::new(current) {
        Ok(c_str) => c_str.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "C" fn dardcor_ignore_rules_is_ignored(
    rules_dir: *const c_char,
    path: *const c_char,
    _is_dir: i32,
) -> i32 {
    if rules_dir.is_null() || path.is_null() {
        return 0;
    }

    let dir_str = match unsafe { CStr::from_ptr(rules_dir) }.to_str() {
        Ok(s) => s,
        Err(_) => return 0,
    };

    let p_str = match unsafe { CStr::from_ptr(path) }.to_str() {
        Ok(s) => s,
        Err(_) => return 0,
    };

    let mut rules = IgnoreRuleSet::new();
    rules.load_from_dir(dir_str);
    if rules.is_ignored(p_str) {
        1
    } else {
        0
    }
}

#[no_mangle]
pub extern "C" fn dardcor_doom_loop_check(
    tool_name: *const c_char,
    input_json: *const c_char,
    consecutive_limit: i32,
) -> *mut c_char {
    if tool_name.is_null() || input_json.is_null() {
        return std::ptr::null_mut();
    }

    let t_name = match unsafe { CStr::from_ptr(tool_name) }.to_str() {
        Ok(s) => s,
        Err(_) => return std::ptr::null_mut(),
    };

    let i_str = match unsafe { CStr::from_ptr(input_json) }.to_str() {
        Ok(s) => s,
        Err(_) => return std::ptr::null_mut(),
    };

    let val: serde_json::Value = serde_json::from_str(i_str).unwrap_or(serde_json::Value::Null);
    let limit = if consecutive_limit > 0 {
        consecutive_limit as usize
    } else {
        3
    };
    let mut detector = DoomLoopDetector::new(limit, 20);
    let res = detector.record_and_check(t_name, &val);

    match serde_json::to_string(&res) {
        Ok(json_str) => match CString::new(json_str) {
            Ok(c_str) => c_str.into_raw(),
            Err(_) => std::ptr::null_mut(),
        },
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "C" fn dardcor_context_compact(
    content: *const c_char,
    max_chars: usize,
    max_lines: usize,
) -> *mut c_char {
    if content.is_null() {
        return std::ptr::null_mut();
    }

    let text = match unsafe { CStr::from_ptr(content) }.to_str() {
        Ok(s) => s,
        Err(_) => return std::ptr::null_mut(),
    };

    let res = ContextCompactor::truncate_tool_output(
        text,
        if max_chars > 0 { Some(max_chars) } else { None },
        if max_lines > 0 { Some(max_lines) } else { None },
    );

    match serde_json::to_string(&res) {
        Ok(json_str) => match CString::new(json_str) {
            Ok(c_str) => c_str.into_raw(),
            Err(_) => std::ptr::null_mut(),
        },
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "C" fn dardcor_identity_sanitize(text: *const c_char) -> *mut c_char {
    if text.is_null() {
        return std::ptr::null_mut();
    }

    let raw = match unsafe { CStr::from_ptr(text) }.to_str() {
        Ok(s) => s,
        Err(_) => return std::ptr::null_mut(),
    };

    let sanitized = DardcorIdentitySanitizer::sanitize_identity(raw);
    match CString::new(sanitized) {
        Ok(c_str) => c_str.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "C" fn dardcor_cursor_checksum(machine_id: *const c_char) -> *mut c_char {
    if machine_id.is_null() {
        return std::ptr::null_mut();
    }

    let m_id = match unsafe { CStr::from_ptr(machine_id) }.to_str() {
        Ok(s) => s,
        Err(_) => return std::ptr::null_mut(),
    };

    let chk = CursorChecksumGenerator::generate_cursor_checksum(m_id);
    match CString::new(chk) {
        Ok(c_str) => c_str.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "C" fn dardcor_prompt_parse(content: *const c_char) -> *mut c_char {
    if content.is_null() {
        return std::ptr::null_mut();
    }
    let s = match unsafe { CStr::from_ptr(content) }.to_str() {
        Ok(v) => v,
        Err(_) => return std::ptr::null_mut(),
    };
    let parsed = PromptFileParser::parse(s);
    match serde_json::to_string(&parsed) {
        Ok(json) => match CString::new(json) {
            Ok(c_str) => c_str.into_raw(),
            Err(_) => std::ptr::null_mut(),
        },
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "C" fn dardcor_trajectory_create(session_id: *const c_char) -> *mut TrajectoryTracker {
    let sess = if session_id.is_null() {
        "default_session"
    } else {
        unsafe { CStr::from_ptr(session_id) }
            .to_str()
            .unwrap_or("default_session")
    };
    let tracker = Box::new(TrajectoryTracker::new(sess));
    Box::into_raw(tracker)
}

#[no_mangle]
pub extern "C" fn dardcor_trajectory_record_span(
    handle: *mut TrajectoryTracker,
    name: *const c_char,
    duration_ms: u64,
    status: *const c_char,
) {
    if handle.is_null() || name.is_null() {
        return;
    }
    let n = match unsafe { CStr::from_ptr(name) }.to_str() {
        Ok(v) => v,
        Err(_) => return,
    };
    let st = if status.is_null() {
        "ok"
    } else {
        unsafe { CStr::from_ptr(status) }.to_str().unwrap_or("ok")
    };
    let tracker = unsafe { &mut *handle };
    let span_id = tracker.start_span(n, None);
    if let Some(span) = tracker.spans.iter_mut().find(|s| s.span_id == span_id) {
        span.duration_ms = Some(duration_ms);
        span.status = st.to_string();
    }
}

#[no_mangle]
pub extern "C" fn dardcor_trajectory_record_tool_call(
    handle: *mut TrajectoryTracker,
    tool_name: *const c_char,
    args_json: *const c_char,
    result_str: *const c_char,
    is_error: bool,
    duration_ms: u64,
) {
    if handle.is_null() || tool_name.is_null() {
        return;
    }
    let t_name = match unsafe { CStr::from_ptr(tool_name) }.to_str() {
        Ok(v) => v,
        Err(_) => return,
    };
    let args: serde_json::Value = if args_json.is_null() {
        serde_json::json!({})
    } else if let Ok(s) = unsafe { CStr::from_ptr(args_json) }.to_str() {
        serde_json::from_str(s).unwrap_or_else(|_| serde_json::json!({}))
    } else {
        serde_json::json!({})
    };
    let res = if result_str.is_null() {
        None
    } else {
        unsafe { CStr::from_ptr(result_str) }
            .to_str()
            .ok()
            .map(|s| s.to_string())
    };
    let tracker = unsafe { &mut *handle };
    tracker.record_tool_call(t_name, args, res, is_error, duration_ms);
}

#[no_mangle]
pub extern "C" fn dardcor_trajectory_record_llm_request(
    handle: *mut TrajectoryTracker,
    model: *const c_char,
    prompt_tokens: u64,
    completion_tokens: u64,
    latency_ms: u64,
) {
    if handle.is_null() || model.is_null() {
        return;
    }
    let m = match unsafe { CStr::from_ptr(model) }.to_str() {
        Ok(v) => v,
        Err(_) => return,
    };
    let tracker = unsafe { &mut *handle };
    tracker.record_llm_request(m, prompt_tokens, completion_tokens, latency_ms, None);
}

#[no_mangle]
pub extern "C" fn dardcor_trajectory_export_json(handle: *mut TrajectoryTracker) -> *mut c_char {
    if handle.is_null() {
        return std::ptr::null_mut();
    }
    let tracker = unsafe { &*handle };
    match tracker.export_json() {
        Ok(json) => match CString::new(json) {
            Ok(c_str) => c_str.into_raw(),
            Err(_) => std::ptr::null_mut(),
        },
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "C" fn dardcor_trajectory_free(handle: *mut TrajectoryTracker) {
    if !handle.is_null() {
        unsafe {
            let _ = Box::from_raw(handle);
        }
    }
}

#[no_mangle]
pub extern "C" fn dardcor_chunk_file(
    file_path: *const c_char,
    content: *const c_char,
    window_size: usize,
    overlap: usize,
) -> *mut c_char {
    if file_path.is_null() || content.is_null() {
        return std::ptr::null_mut();
    }
    let fp = match unsafe { CStr::from_ptr(file_path) }.to_str() {
        Ok(v) => v,
        Err(_) => return std::ptr::null_mut(),
    };
    let text = match unsafe { CStr::from_ptr(content) }.to_str() {
        Ok(v) => v,
        Err(_) => return std::ptr::null_mut(),
    };
    let cfg = ChunkingConfig {
        window_size_lines: if window_size > 0 { window_size } else { 50 },
        overlap_lines: overlap,
        max_chars_per_chunk: 4000,
    };
    let chunks = WorkspaceChunkIndexer::chunk_source(fp, text, &cfg);
    match serde_json::to_string(&chunks) {
        Ok(json) => match CString::new(json) {
            Ok(c_str) => c_str.into_raw(),
            Err(_) => std::ptr::null_mut(),
        },
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "C" fn dardcor_free_string(ptr: *mut c_char) {
    if !ptr.is_null() {
        unsafe {
            let _ = CString::from_raw(ptr);
        }
    }
}
