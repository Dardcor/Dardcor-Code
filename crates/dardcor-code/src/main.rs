/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use dardcor_agent_engine::{
    CheckpointManager, ChunkingConfig, CodeBlockProcessor, CodeReviewEngine, CommitGenEngine,
    DiagnosticEngine, PromptFileParser, RuleLoader, SmartEditOptions, SmartEditor, StrictnessLevel,
    SwarmConsensusParams, SwarmEngine, TerminalSecurityGuard, WorkspaceChunkIndexer,
    WorkspaceIndex,
};
use dardcor_code::DardcorCodeUnified;
use dardcor_tools::{
    CommandRunner, DirectoryTreeScanner, FsTools, GitInspector, PatchParser, TodoListManager,
    TreeScannerOptions,
};
use std::env;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().collect();

    if args.iter().any(|a| a == "--version" || a == "-v") {
        println!(
            "Dardcor Code v{} (Native Rust Unified Engine)",
            DardcorCodeUnified::version()
        );
        return Ok(());
    }

    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("Dardcor Code v{}", DardcorCodeUnified::version());
        println!("Usage: dardcor-code [FILE|DIRECTORY] or dardcor-code [OPTIONS] [COMMAND]");
        println!();
        println!("Commands:");
        println!("  smart-edit <f> <s> <r>    Perform 9-layer fuzzy replacement on a file");
        println!("  grep <dir> <pattern>      Search text recursively across files");
        println!("  checkpoint create <msg>   Create a git plumbing workspace snapshot");
        println!("  checkpoint restore <id>   Restore workspace to a saved checkpoint");
        println!("  swarm <p> [a] [b]         Arbitrate multi-model swarm consensus");
        println!("  review [diff_file]        Perform automated AI code review on git diff or patch");
        println!("  diagnose <error_file>     Parse compiler diagnostics and generate repair prompt");
        println!("  commit                    Generate Conventional Commit message from staged git diff");
        println!("  rules [dir]               Discover and format workspace rules");
        println!("  search <query> [limit]    Run BM25 search across workspace files");
        println!("  tree [dir] [depth]        Display project directory tree structure");
        println!("  git-inspect               Inspect git branch, status and merge conflicts");
        println!("  todo <add|list|md> [args] Manage task plan items with state validation");
        println!("  patch <file>              Parse and apply unified diff patch to target file");
        println!("  guard <command>           Analyze shell command for destructive security risk");
        println!("  blocks <file>             Extract fenced markdown code blocks from a file");
        println!("  chunks <file>             Extract sliding-window code chunks with line offsets");
        println!("  prompt-parse <file>       Parse YAML front matter in prompt/agent/instruction file");
        println!();
        println!("Options:");
        println!("  -v, --version             Print version information");
        println!("  -h, --help                Print help information");
        return Ok(());
    }

    if let Some(removed) = args.get(1) {
        if [
            "router", "mitm", "tunnel", "--router", "--server", "--mitm", "--web",
        ]
        .contains(&removed.as_str())
        {
            return Err(format!(
                "Subcommand '{}' telah dihapus: Dardcor Code sekarang memakai agent ACP lokal, bukan router internal.",
                removed
            )
            .into());
        }
    }

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;

    if args.len() >= 5 && args[1] == "smart-edit" {
        let file_path = &args[2];
        let target = &args[3];
        let replacement = &args[4];
        let read_res = FsTools::read_file(std::path::Path::new(file_path), None, None, None)?;
        let opts = SmartEditOptions::default();
        let edit_res = SmartEditor::replace(&read_res.content, target, replacement, &opts)?;
        FsTools::write_file(std::path::Path::new(file_path), &edit_res.new_content, true, false)?;
        println!(
            "[Dardcor Code] Smart edit succeeded: layer {} ({} replacements)",
            edit_res.layer_matched, edit_res.replacements_count
        );
        return Ok(());
    }

    if args.len() >= 4 && args[1] == "grep" {
        let root = &args[2];
        let pattern = &args[3];
        let matches = FsTools::grep_search(root, pattern, 200)?;
        for m in &matches {
            println!("{}:{}: {}", m.file_path, m.line_number, m.line_content);
        }
        return Ok(());
    }

    if args.len() >= 4 && args[1] == "checkpoint" {
        let cwd = env::current_dir()?;
        let mgr = CheckpointManager::new(&cwd);
        if args[2] == "create" {
            let cp = mgr.create_checkpoint(&args[3])?;
            println!("{}", serde_json::to_string_pretty(&cp)?);
        } else if args[2] == "restore" {
            mgr.restore_checkpoint(&args[3])?;
            println!("[Dardcor Code] Restored checkpoint {}", args[3]);
        }
        return Ok(());
    }

    if args.len() >= 3 && args[1] == "swarm" {
        let problem = &args[2];
        let a = args.get(3).cloned();
        let b = args.get(4).cloned();
        let params = SwarmConsensusParams {
            problem_statement: problem.clone(),
            candidate_approach_a: a,
            candidate_approach_b: b,
            participating_models: vec!["deepseek-r1".to_string(), "claude-sonnet-4".to_string()],
            strictness: StrictnessLevel::MathematicalInvariance,
        };
        let res = SwarmEngine::arbitrate(&params);
        println!("{}", serde_json::to_string_pretty(&res)?);
        return Ok(());
    }

    if args.len() >= 2 && args[1] == "review" {
        let raw_diff = if let Some(path) = args.get(2) {
            std::fs::read_to_string(path)?
        } else {
            let cwd = env::current_dir()?;
            let out = rt.block_on(CommandRunner::execute("git diff HEAD", &cwd, 5000))?;
            out.stdout
        };
        let report = CodeReviewEngine::analyze_diff(&raw_diff);
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }

    if args.len() >= 3 && args[1] == "diagnose" {
        let file_path = &args[2];
        let raw_output = std::fs::read_to_string(file_path)?;
        let items = DiagnosticEngine::parse_compiler_output(&raw_output);
        let prompt = DiagnosticEngine::build_repair_prompt(&items, None);
        println!("{}", prompt);
        return Ok(());
    }

    if args.len() >= 2 && args[1] == "commit" {
        let cwd = env::current_dir()?;
        let status = rt.block_on(CommandRunner::execute("git status --porcelain", &cwd, 5000))?;
        let files: Vec<String> = status
            .stdout
            .lines()
            .filter_map(|l| l.get(3..).map(|s| s.trim().to_string()))
            .collect();
        let diff = rt.block_on(CommandRunner::execute("git diff --cached", &cwd, 5000))?;
        let proposal = CommitGenEngine::deduce_from_changed_files(&files, &diff.stdout);
        println!("{}", proposal.to_formatted_message());
        return Ok(());
    }

    if args.len() >= 2 && args[1] == "rules" {
        let dir = args.get(2).map(|s| s.as_str()).unwrap_or(".");
        let rules = RuleLoader::discover(dir);
        let formatted = RuleLoader::format_for_prompt(&rules);
        println!("{}", formatted);
        return Ok(());
    }

    if args.len() >= 3 && args[1] == "search" {
        let query = &args[2];
        let limit = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(10);
        let mut index = WorkspaceIndex::new();
        let entries = FsTools::list_directory(".", true, 3).unwrap_or_default();
        for entry in entries {
            if !entry.is_dir && (entry.path.ends_with(".rs") || entry.path.ends_with(".ts") || entry.path.ends_with(".json") || entry.path.ends_with(".md")) {
                if let Ok(content) = std::fs::read_to_string(&entry.path) {
                    index.index_file(&entry.path, &content);
                }
            }
        }
        let results = index.search(query, limit);
        println!("{}", serde_json::to_string_pretty(&results)?);
        return Ok(());
    }

    if args.len() >= 2 && args[1] == "tree" {
        let dir = args.get(2).map(|s| s.as_str()).unwrap_or(".");
        let depth = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(3);
        let opts = TreeScannerOptions {
            max_depth: depth,
            ..Default::default()
        };
        let root = DirectoryTreeScanner::scan(dir, &opts)?;
        let formatted = DirectoryTreeScanner::format_tree(&root);
        print!("{}", formatted);
        return Ok(());
    }

    if args.len() >= 2 && args[1] == "git-inspect" {
        let cwd = env::current_dir()?;
        let branch = GitInspector::get_current_branch(&cwd).unwrap_or_else(|_| "unknown".to_string());
        let status = GitInspector::get_status(&cwd).unwrap_or_default();
        let diff = GitInspector::get_diff(&cwd, false).unwrap_or_default();
        let conflicts = GitInspector::scan_merge_conflicts(&diff);
        let info = serde_json::json!({
            "branch": branch,
            "status_count": status.len(),
            "status_files": status,
            "merge_conflicts": conflicts,
        });
        println!("{}", serde_json::to_string_pretty(&info)?);
        return Ok(());
    }

    if args.len() >= 3 && args[1] == "todo" {
        let mut mgr = TodoListManager::new();
        let sub = &args[2];
        if sub == "add" && args.len() >= 4 {
            let item = mgr.add_item(&args[3], args.get(4).map(|s| s.as_str()))?;
            println!("{}", serde_json::to_string_pretty(&item)?);
        } else if sub == "md" {
            println!("{}", mgr.to_markdown());
        } else {
            println!("{}", serde_json::to_string_pretty(mgr.list())?);
        }
        return Ok(());
    }

    if args.len() >= 3 && args[1] == "patch" {
        let patch_file = &args[2];
        let patch_text = std::fs::read_to_string(patch_file)?;
        let files = PatchParser::parse_patch(&patch_text)?;
        for f in files {
            let orig = std::fs::read_to_string(&f.file_path).unwrap_or_default();
            let new_content = PatchParser::apply_to_content(&orig, &f.chunks)?;
            std::fs::write(&f.file_path, new_content)?;
            println!("[Dardcor Code] Applied patch to {}", f.file_path);
        }
        return Ok(());
    }

    if args.len() >= 3 && args[1] == "guard" {
        let cmd = &args[2];
        let analysis = TerminalSecurityGuard::analyze_command(cmd, None);
        println!("{}", serde_json::to_string_pretty(&analysis)?);
        return Ok(());
    }

    if args.len() >= 3 && args[1] == "blocks" {
        let file_path = &args[2];
        let content = std::fs::read_to_string(file_path)?;
        let blocks = CodeBlockProcessor::extract_blocks(&content);
        println!("{}", serde_json::to_string_pretty(&blocks)?);
        return Ok(());
    }

    if args.len() >= 3 && args[1] == "chunks" {
        let file_path = &args[2];
        let content = std::fs::read_to_string(file_path)?;
        let chunks = WorkspaceChunkIndexer::chunk_source(file_path, &content, &ChunkingConfig::default());
        println!("{}", serde_json::to_string_pretty(&chunks)?);
        return Ok(());
    }

    if args.len() >= 3 && args[1] == "prompt-parse" {
        let file_path = &args[2];
        let content = std::fs::read_to_string(file_path)?;
        let parsed = PromptFileParser::parse(&content);
        println!("{}", serde_json::to_string_pretty(&parsed)?);
        return Ok(());
    }

    let workspace = args
        .get(1)
        .filter(|a| !a.starts_with('-'))
        .map(PathBuf::from)
        .unwrap_or_else(|| env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));

    dardcor_editor::run(Some(workspace))
}
