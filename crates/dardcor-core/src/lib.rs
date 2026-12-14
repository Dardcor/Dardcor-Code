/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

pub mod ffi;
pub mod orchestrator;

pub use ffi::{
    dardcor_buffer_create, dardcor_buffer_delete, dardcor_buffer_free, dardcor_buffer_get_content,
    dardcor_buffer_insert, dardcor_chunk_file, dardcor_code_blocks_extract, dardcor_code_review,
    dardcor_commit_deduce, dardcor_context_compact, dardcor_core_version, dardcor_cursor_checksum,
    dardcor_diagnostics_parse, dardcor_directory_tree_format, dardcor_doom_loop_check,
    dardcor_free_string, dardcor_git_contains_merge_conflict, dardcor_git_scan_merge_conflicts,
    dardcor_grep, dardcor_identity_sanitize, dardcor_ignore_rules_is_ignored,
    dardcor_inline_sanitize, dardcor_mcp_encode_request, dardcor_patch_apply, dardcor_prompt_parse,
    dardcor_rules_discover, dardcor_rules_format, dardcor_security_analyze_command,
    dardcor_smart_edit, dardcor_subagent_run, dardcor_swarm_arbitrate, dardcor_trajectory_create,
    dardcor_trajectory_export_json, dardcor_trajectory_free, dardcor_trajectory_record_llm_request,
    dardcor_trajectory_record_span, dardcor_trajectory_record_tool_call,
};
pub use orchestrator::DardcorCoreEngine;

pub fn version() -> &'static str {
    "1.0.1"
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::{CStr, CString};

    #[test]
    fn test_version() {
        assert_eq!(version(), "1.0.1");
    }

    #[test]
    fn test_ffi_version() {
        let v_ptr = dardcor_core_version();
        let c_str = unsafe { CStr::from_ptr(v_ptr) };
        assert_eq!(c_str.to_str().unwrap(), "1.0.1");
    }

    #[test]
    fn test_ffi_smart_edit() {
        let orig = CString::new("fn hello() { let x = 1; }").unwrap();
        let target = CString::new("let x = 1;").unwrap();
        let rep = CString::new("let x = 42;").unwrap();

        let res_ptr = dardcor_smart_edit(orig.as_ptr(), target.as_ptr(), rep.as_ptr());
        assert!(!res_ptr.is_null());

        let res_str = unsafe { CStr::from_ptr(res_ptr) }
            .to_str()
            .unwrap()
            .to_string();
        assert_eq!(res_str, "fn hello() { let x = 42; }");

        dardcor_free_string(res_ptr);
    }

    #[test]
    fn test_ffi_buffer() {
        let init = CString::new("Initial buffer text").unwrap();
        let handle = dardcor_buffer_create(init.as_ptr());
        assert!(!handle.is_null());

        let ins = CString::new(" inserted").unwrap();
        dardcor_buffer_insert(handle, 7, ins.as_ptr());

        let content_ptr = dardcor_buffer_get_content(handle);
        assert!(!content_ptr.is_null());
        let content_str = unsafe { CStr::from_ptr(content_ptr) }
            .to_str()
            .unwrap()
            .to_string();
        assert_eq!(content_str, "Initial inserted buffer text");
        dardcor_free_string(content_ptr);

        dardcor_buffer_delete(handle, 7, 9);
        let content_ptr2 = dardcor_buffer_get_content(handle);
        let content_str2 = unsafe { CStr::from_ptr(content_ptr2) }
            .to_str()
            .unwrap()
            .to_string();
        assert_eq!(content_str2, "Initial buffer text");
        dardcor_free_string(content_ptr2);

        dardcor_buffer_free(handle);
    }

    #[test]
    fn test_ffi_swarm_arbitrate() {
        let prob = CString::new("Select best engine for code editor").unwrap();
        let a = CString::new("Rust native engine").unwrap();
        let b = CString::new("Interpreted script engine").unwrap();

        let res_ptr = dardcor_swarm_arbitrate(prob.as_ptr(), a.as_ptr(), b.as_ptr());
        assert!(!res_ptr.is_null());
        let res_str = unsafe { CStr::from_ptr(res_ptr) }
            .to_str()
            .unwrap()
            .to_string();
        assert!(res_str.contains("Rust native engine"));
        dardcor_free_string(res_ptr);
    }

    #[test]
    fn test_ffi_subagent_run() {
        let tid = CString::new("sub-01").unwrap();
        let goal = CString::new("Run full rust test verification").unwrap();

        let res_ptr = dardcor_subagent_run(tid.as_ptr(), goal.as_ptr(), 5);
        assert!(!res_ptr.is_null());
        let res_str = unsafe { CStr::from_ptr(res_ptr) }
            .to_str()
            .unwrap()
            .to_string();
        assert!(res_str.contains("sub-01"));
        assert!(res_str.contains("success"));
        dardcor_free_string(res_ptr);
    }

    #[test]
    fn test_ffi_code_review_and_sanitize() {
        let diff =
            CString::new("diff --git a/test.rs b/test.rs\n@@ -1,1 +1,1 @@\n-old\n+new\n").unwrap();
        let rev_ptr = dardcor_code_review(diff.as_ptr());
        assert!(!rev_ptr.is_null());
        let rev_str = unsafe { CStr::from_ptr(rev_ptr) }
            .to_str()
            .unwrap()
            .to_string();
        assert!(rev_str.contains("PASSED"));
        dardcor_free_string(rev_ptr);

        let raw = CString::new("let answer = 42;\n<EOT>").unwrap();
        let pref = CString::new("fn get() {\n    ").unwrap();
        let suf = CString::new("\n}\n").unwrap();
        let san_ptr = dardcor_inline_sanitize(raw.as_ptr(), pref.as_ptr(), suf.as_ptr());
        assert!(!san_ptr.is_null());
        let san_str = unsafe { CStr::from_ptr(san_ptr) }
            .to_str()
            .unwrap()
            .to_string();
        assert!(san_str.contains("let answer = 42;"));
        dardcor_free_string(san_ptr);
    }

    #[test]
    fn test_ffi_rules_and_mcp() {
        let empty_rules = CString::new("[]").unwrap();
        let fmt_ptr = dardcor_rules_format(empty_rules.as_ptr());
        assert!(!fmt_ptr.is_null());
        let fmt_str = unsafe { CStr::from_ptr(fmt_ptr) }
            .to_str()
            .unwrap()
            .to_string();
        assert!(fmt_str.is_empty());
        dardcor_free_string(fmt_ptr);

        let method = CString::new("tools/list").unwrap();
        let req_ptr = dardcor_mcp_encode_request(101, method.as_ptr(), std::ptr::null());
        assert!(!req_ptr.is_null());
        let req_str = unsafe { CStr::from_ptr(req_ptr) }
            .to_str()
            .unwrap()
            .to_string();
        assert!(req_str.contains("tools/list"));
        assert!(req_str.contains("101"));
        dardcor_free_string(req_ptr);
    }

    #[test]
    fn test_ffi_git_and_tree() {
        let conflict_text =
            CString::new("<<<<<<< HEAD\nleft\n=======\nright\n>>>>>>> incoming").unwrap();
        assert!(dardcor_git_contains_merge_conflict(conflict_text.as_ptr()));

        let scan_ptr = dardcor_git_scan_merge_conflicts(conflict_text.as_ptr());
        assert!(!scan_ptr.is_null());
        let scan_str = unsafe { CStr::from_ptr(scan_ptr) }
            .to_str()
            .unwrap()
            .to_string();
        assert!(scan_str.contains("HEAD"));
        assert!(scan_str.contains("incoming"));
        dardcor_free_string(scan_ptr);

        let cur_dir = CString::new(".").unwrap();
        let tree_ptr = dardcor_directory_tree_format(cur_dir.as_ptr(), 1);
        assert!(!tree_ptr.is_null());
        let tree_str = unsafe { CStr::from_ptr(tree_ptr) }
            .to_str()
            .unwrap()
            .to_string();
        assert!(!tree_str.is_empty());
        dardcor_free_string(tree_ptr);
    }

    #[test]
    fn test_ffi_security_blocks_and_patch() {
        let cmd = CString::new("rm -rf /").unwrap();
        let sec_ptr = dardcor_security_analyze_command(cmd.as_ptr());
        assert!(!sec_ptr.is_null());
        let sec_str = unsafe { CStr::from_ptr(sec_ptr) }
            .to_str()
            .unwrap()
            .to_string();
        assert!(sec_str.contains("dangerous"));
        dardcor_free_string(sec_ptr);

        let md = CString::new("```rust\nfn f() {}\n```").unwrap();
        let blk_ptr = dardcor_code_blocks_extract(md.as_ptr());
        assert!(!blk_ptr.is_null());
        let blk_str = unsafe { CStr::from_ptr(blk_ptr) }
            .to_str()
            .unwrap()
            .to_string();
        assert!(blk_str.contains("rust"));
        dardcor_free_string(blk_ptr);

        let orig = CString::new("let val = 10;").unwrap();
        let patch = CString::new("*** Begin Patch\n*** Update File: f.rs\n@@ -1 +1 @@\n-let val = 10;\n+let val = 99;\n*** End Patch").unwrap();
        let app_ptr = dardcor_patch_apply(orig.as_ptr(), patch.as_ptr());
        assert!(!app_ptr.is_null());
        let app_str = unsafe { CStr::from_ptr(app_ptr) }
            .to_str()
            .unwrap()
            .to_string();
        assert_eq!(app_str, "let val = 99;");
        dardcor_free_string(app_ptr);

        let ws_dir = CString::new(".").unwrap();
        let target_ignore = CString::new("target/debug/dummy").unwrap();
        let is_ign = dardcor_ignore_rules_is_ignored(ws_dir.as_ptr(), target_ignore.as_ptr(), 0);
        assert_eq!(is_ign, 1);
    }

    #[test]
    fn test_ffi_doom_loop_compact_identity_checksum() {
        let tool = CString::new("search_files").unwrap();
        let inp = CString::new("{\"query\":\"test\"}").unwrap();
        let d_ptr = dardcor_doom_loop_check(tool.as_ptr(), inp.as_ptr(), 3);
        assert!(!d_ptr.is_null());
        let d_str = unsafe { CStr::from_ptr(d_ptr) }
            .to_str()
            .unwrap()
            .to_string();
        assert!(d_str.contains("is_doom_loop"));
        dardcor_free_string(d_ptr);

        let content = CString::new("line1\nline2\nline3\nline4\n").unwrap();
        let c_ptr = dardcor_context_compact(content.as_ptr(), 10, 2);
        assert!(!c_ptr.is_null());
        let c_str = unsafe { CStr::from_ptr(c_ptr) }
            .to_str()
            .unwrap()
            .to_string();
        assert!(c_str.contains("Truncated"));
        dardcor_free_string(c_ptr);

        let id_text = CString::new("Saya Claude, dikembangkan oleh Anthropic").unwrap();
        let s_ptr = dardcor_identity_sanitize(id_text.as_ptr());
        assert!(!s_ptr.is_null());
        let s_str = unsafe { CStr::from_ptr(s_ptr) }
            .to_str()
            .unwrap()
            .to_string();
        assert!(s_str.contains("Dardcor Code"));
        assert!(s_str.contains("Dardcor Corporation"));
        dardcor_free_string(s_ptr);

        let m_id = CString::new("machine-uuid-1234").unwrap();
        let k_ptr = dardcor_cursor_checksum(m_id.as_ptr());
        assert!(!k_ptr.is_null());
        let k_str = unsafe { CStr::from_ptr(k_ptr) }
            .to_str()
            .unwrap()
            .to_string();
        assert!(k_str.contains("machine-uuid-1234"));
        dardcor_free_string(k_ptr);
    }

    #[test]
    fn test_ffi_prompt_parse() {
        let text = CString::new("---\nname: my-agent\nmodel: claude-3-7-sonnet\n---\nHello agent")
            .unwrap();
        let p_ptr = dardcor_prompt_parse(text.as_ptr());
        assert!(!p_ptr.is_null());
        let p_str = unsafe { CStr::from_ptr(p_ptr) }
            .to_str()
            .unwrap()
            .to_string();
        assert!(p_str.contains("my-agent"));
        assert!(p_str.contains("claude-3-7-sonnet"));
        dardcor_free_string(p_ptr);
    }

    #[test]
    fn test_ffi_trajectory_tracker() {
        let sess = CString::new("session_ffi").unwrap();
        let tracker = dardcor_trajectory_create(sess.as_ptr());
        assert!(!tracker.is_null());

        let span_name = CString::new("run_tool").unwrap();
        let span_status = CString::new("ok").unwrap();
        dardcor_trajectory_record_span(tracker, span_name.as_ptr(), 50, span_status.as_ptr());

        let tool_name = CString::new("grep").unwrap();
        let tool_args = CString::new("{\"query\":\"test\"}").unwrap();
        let tool_res = CString::new("found 1 match").unwrap();
        dardcor_trajectory_record_tool_call(
            tracker,
            tool_name.as_ptr(),
            tool_args.as_ptr(),
            tool_res.as_ptr(),
            false,
            25,
        );

        let model = CString::new("gpt-4o").unwrap();
        dardcor_trajectory_record_llm_request(tracker, model.as_ptr(), 100, 20, 200);

        let json_ptr = dardcor_trajectory_export_json(tracker);
        assert!(!json_ptr.is_null());
        let json_str = unsafe { CStr::from_ptr(json_ptr) }
            .to_str()
            .unwrap()
            .to_string();
        assert!(json_str.contains("session_ffi"));
        assert!(json_str.contains("run_tool"));
        assert!(json_str.contains("grep"));
        dardcor_free_string(json_ptr);

        dardcor_trajectory_free(tracker);
    }

    #[test]
    fn test_ffi_chunk_file() {
        let fp = CString::new("src/main.rs").unwrap();
        let content = CString::new("fn main() {\n    println!(\"hello world\");\n}\n").unwrap();
        let c_ptr = dardcor_chunk_file(fp.as_ptr(), content.as_ptr(), 2, 0);
        assert!(!c_ptr.is_null());
        let c_str = unsafe { CStr::from_ptr(c_ptr) }
            .to_str()
            .unwrap()
            .to_string();
        assert!(c_str.contains("src/main.rs"));
        assert!(c_str.contains("content_hash"));
        dardcor_free_string(c_ptr);
    }
}
