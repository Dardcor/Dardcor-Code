/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

pub mod command_runner;
pub mod fs_tools;
pub mod git_inspector;
pub mod notebook_tools;
pub mod patch_parser;
pub mod todo_manager;
pub mod tree_scanner;
pub mod web_fetch;

pub use command_runner::{CommandOutput, CommandRunner};
pub use fs_tools::{DirEntryInfo, FsTools, GrepMatch, ReadFileResult};
pub use git_inspector::{
    apply_hunks, parse_unified_diff, DependencyXRay, DiffHunk, FileDiff, GitBranch, GitInspector,
    GitLogEntry, GitStatusFile, MergeConflict, MergeConflictRegion, ReverseDependent,
};
pub use notebook_tools::{NotebookCellSummary, NotebookSummary, NotebookTools};
pub use patch_parser::{ActionType as PatchActionType, ParsedPatchFile, PatchChunk, PatchParser};
pub use todo_manager::{TodoItem, TodoListManager, TodoStatus};
pub use tree_scanner::{DirectoryTreeScanner, TreeNode, TreeScannerOptions};
pub use web_fetch::{WebFetchError, WebFetchResponse, WebFetchTool};

pub fn version() -> &'static str {
    "1.0.1"
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn test_version() {
        assert_eq!(version(), "1.0.1");
    }

    #[test]
    fn test_write_and_read_file() {
        let dir = tempdir().unwrap();
        let file_path = dir.path().join("test.txt");

        FsTools::write_file(&file_path, "Line 1\nLine 2\nLine 3\n", false, false).unwrap();
        let res = FsTools::read_file(&file_path, Some(1), Some(2), None).unwrap();
        assert_eq!(res.content, "Line 1\nLine 2");
        assert_eq!(res.total_lines, 3);
    }

    #[test]
    fn test_edit_file() {
        let dir = tempdir().unwrap();
        let file_path = dir.path().join("code.rs");

        FsTools::write_file(&file_path, "fn main() {\n    let a = 1;\n}\n", false, false).unwrap();
        FsTools::edit_file(&file_path, "let a = 1;", "let a = 99;").unwrap();

        let res = FsTools::read_file(&file_path, None, None, None).unwrap();
        assert!(res.content.contains("let a = 99;"));
    }

    #[test]
    fn test_list_and_search() {
        let dir = tempdir().unwrap();
        let sub = dir.path().join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        let f1 = dir.path().join("alpha.txt");
        let f2 = sub.join("beta.rs");

        FsTools::write_file(&f1, "target search phrase\n", false, false).unwrap();
        FsTools::write_file(&f2, "other phrase\n", false, false).unwrap();

        let entries = FsTools::list_directory(dir.path(), true, 2).unwrap();
        assert!(entries.len() >= 2);

        let greps = FsTools::grep_search(dir.path(), "search phrase", 10).unwrap();
        assert_eq!(greps.len(), 1);
        assert_eq!(greps[0].line_number, 1);

        let files = FsTools::file_search(dir.path(), "beta", 5).unwrap();
        assert_eq!(files.len(), 1);
    }

    #[tokio::test]
    async fn test_run_command() {
        let dir = tempdir().unwrap();
        let cmd = if cfg!(target_os = "windows") {
            "echo RustToolsActive"
        } else {
            "echo 'RustToolsActive'"
        };

        let out = CommandRunner::execute(cmd, dir.path(), 5000).await.unwrap();
        assert_eq!(out.exit_code, Some(0));
        assert!(out.stdout.contains("RustToolsActive"));
    }

    #[test]
    fn test_ssrf_blocks_private_and_loopback_urls() {
        assert!(WebFetchTool::validate_url("http://127.0.0.1:25128/api/settings").is_err());
        assert!(WebFetchTool::validate_url("http://localhost/secret").is_err());
        assert!(WebFetchTool::validate_url("http://169.254.169.254/latest/meta-data/").is_err());
        assert!(WebFetchTool::validate_url("http://10.0.0.5/internal").is_err());
        assert!(WebFetchTool::validate_url("http://192.168.1.1/router").is_err());
        assert!(WebFetchTool::validate_url("http://172.16.0.1/").is_err());
        assert!(WebFetchTool::validate_url("http://[::1]:8080/").is_err());
        assert!(WebFetchTool::validate_url("file:///etc/passwd").is_err());
        assert!(WebFetchTool::validate_url("ftp://example.com/a").is_err());
        assert!(WebFetchTool::validate_url("https://example.com/docs").is_ok());
    }

    #[test]
    fn test_html_to_text_strips_scripts_and_tags() {
        let html = "<html><head><style>body{color:red}</style><script>alert(1)</script></head><body><h1>Hello &amp; Welcome</h1><p>Rust &lt;3</p></body></html>";
        let text = WebFetchTool::html_to_text(html);
        assert!(text.contains("Hello & Welcome"));
        assert!(text.contains("Rust <3"));
        assert!(!text.contains("alert(1)"));
        assert!(!text.contains("color:red"));
    }

    #[test]
    fn test_git_merge_conflict_scanner() {
        let conflict_content = "fn compute() {\n<<<<<<< HEAD\n    let x = 10;\n=======\n    let x = 20;\n>>>>>>> feature-branch\n    return x;\n}";
        assert!(GitInspector::contains_merge_conflict(conflict_content));

        let conflicts = GitInspector::scan_merge_conflicts(conflict_content);
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].current.name, "HEAD");
        assert_eq!(conflicts[0].current.content, "    let x = 10;");
        assert_eq!(conflicts[0].incoming.name, "feature-branch");
        assert_eq!(conflicts[0].incoming.content, "    let x = 20;");
    }

    #[test]
    fn test_directory_tree_scanner_and_format() {
        let dir = tempdir().unwrap();
        let sub = dir.path().join("src");
        std::fs::create_dir_all(&sub).unwrap();
        let f1 = dir.path().join("Cargo.toml");
        let f2 = sub.join("main.rs");
        std::fs::write(&f1, "[package]\nname = \"test\"").unwrap();
        std::fs::write(&f2, "fn main() {}").unwrap();

        let options = TreeScannerOptions::default();
        let tree = DirectoryTreeScanner::scan(dir.path(), &options).unwrap();
        assert!(tree.is_dir);
        assert!(!tree.children.is_empty());

        let formatted = DirectoryTreeScanner::format_tree(&tree);
        assert!(formatted.contains("Cargo.toml"));
        assert!(formatted.contains("src/"));
    }

    #[test]
    fn test_todo_list_manager_single_in_progress() {
        let mut mgr = TodoListManager::new();
        let t1 = mgr.add_item("Implement git inspector", None).unwrap();
        let t2 = mgr.add_item("Implement tree scanner", None).unwrap();

        mgr.set_status(&t1.id, TodoStatus::InProgress).unwrap();
        let res = mgr.set_status(&t2.id, TodoStatus::InProgress);
        assert!(res.is_err());

        mgr.set_status(&t1.id, TodoStatus::Completed).unwrap();
        mgr.set_status(&t2.id, TodoStatus::InProgress).unwrap();

        let md = mgr.to_markdown();
        assert!(md.contains("[x] **Implement git inspector**"));
        assert!(md.contains("[/] **Implement tree scanner**"));
    }

    #[test]
    fn test_patch_parser_and_apply() {
        let patch = "*** Begin Patch\n*** Update File: src/main.rs\n@@ -1,3 +1,3 @@\n-let a = 1;\n+let a = 42;\n*** End Patch";
        let parsed = PatchParser::parse_patch(patch).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].file_path, "src/main.rs");
        assert_eq!(parsed[0].chunks.len(), 1);

        let orig = "fn main() {\nlet a = 1;\n}\n";
        let updated = PatchParser::apply_to_content(orig, &parsed[0].chunks).unwrap();
        assert!(updated.contains("let a = 42;"));
    }
}
