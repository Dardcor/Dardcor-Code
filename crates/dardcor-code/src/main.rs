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
use dardcor_desktop::{DardcorApp, WindowConfig};
use dardcor_mitm::{CaManager, MitmProxy, ProxyConfig};
use dardcor_router::{create_router, create_router_with_state, AppState};
use dardcor_tools::{
    CommandRunner, DirectoryTreeScanner, FsTools, GitInspector, PatchParser, TodoListManager,
    TreeScannerOptions,
};
use std::env;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

fn parse_port(args: &[String]) -> u16 {
    for i in 0..args.len() {
        if args[i] == "--port" {
            if let Some(p) = args.get(i + 1).and_then(|s| s.parse::<u16>().ok()) {
                return p;
            }
        }
    }
    env::var("PORT")
        .or_else(|_| env::var("DARDCOR_PORT"))
        .or_else(|_| env::var("DARDCOR_ROUTER_PORT"))
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(25128)
}

async fn bind_router_listener(
    preferred_port: u16,
) -> std::io::Result<(tokio::net::TcpListener, u16)> {
    let preferred = SocketAddr::from(([127, 0, 0, 1], preferred_port));
    match tokio::net::TcpListener::bind(preferred).await {
        Ok(listener) => {
            let actual = listener
                .local_addr()
                .map(|a| a.port())
                .unwrap_or(preferred_port);
            Ok((listener, actual))
        }
        Err(_) => {
            let fallback = SocketAddr::from(([127, 0, 0, 1], 0));
            let listener = tokio::net::TcpListener::bind(fallback).await?;
            let actual = listener
                .local_addr()
                .map(|a| a.port())
                .unwrap_or(preferred_port);
            Ok((listener, actual))
        }
    }
}

fn default_extensions_dir() -> PathBuf {
    if let Some(dir) = env::var_os("DARDCOR_EXTENSIONS_DIR") {
        return PathBuf::from(dir);
    }
    env::var_os("USERPROFILE")
        .or_else(|| env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".dardcor-code")
        .join("extensions")
}

fn run_extensions_command(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let mut dir_override: Option<String> = None;
    let mut positional: Vec<String> = Vec::new();
    let mut index = 0;
    while index < args.len() {
        if args[index] == "--dir" {
            dir_override = args.get(index + 1).cloned();
            index += 2;
        } else {
            positional.push(args[index].clone());
            index += 1;
        }
    }
    let root = dir_override
        .map(PathBuf::from)
        .unwrap_or_else(default_extensions_dir);
    let fail =
        |message: String| -> Box<dyn std::error::Error> { std::io::Error::other(message).into() };

    match positional.first().map(String::as_str).unwrap_or("list") {
        "list" => {
            let installed = dardcor_extensions::scan_extensions(&root);
            if installed.is_empty() {
                println!(
                    "[Dardcor Code] No extensions installed in {}",
                    root.display()
                );
            }
            for extension in installed {
                let runtime = if extension.manifest.runs_code() {
                    "runtime"
                } else {
                    "declarative"
                };
                println!(
                    "{}\t{}\t{}\t{}",
                    extension.id,
                    extension.version,
                    runtime,
                    extension.path.display()
                );
            }
            Ok(())
        }
        "install" => {
            let vsix = positional.get(1).ok_or_else(|| {
                fail("Usage: dardcor-code extensions install <file.vsix> [--dir DIR]".into())
            })?;
            let installed =
                dardcor_extensions::install_from_vsix(std::path::Path::new(vsix), &root)
                    .map_err(fail)?;
            println!(
                "[Dardcor Code] Installed {} {} into {}",
                installed.id,
                installed.version,
                installed.path.display()
            );
            Ok(())
        }
        "uninstall" | "remove" => {
            let id = positional.get(1).ok_or_else(|| {
                fail("Usage: dardcor-code extensions uninstall <publisher.name> [--dir DIR]".into())
            })?;
            let removed = dardcor_extensions::uninstall_extension(&root, id).map_err(fail)?;
            println!("[Dardcor Code] Removed {removed} director(ies) for {id}");
            Ok(())
        }
        other => Err(fail(format!(
            "Unknown extensions subcommand '{other}'. Use list, install or uninstall."
        ))),
    }
}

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
        println!("  router                    Run the native 148-provider AI router on port 25128");
        println!("  mitm                      Run the transparent AI MITM proxy + X.509 CA");
        println!("  smart-edit <f> <s> <r>    Perform 9-layer fuzzy replacement on a file");
        println!("  grep <dir> <pattern>      Search text recursively across files");
        println!("  checkpoint create <msg>   Create a git plumbing workspace snapshot");
        println!("  checkpoint restore <id>   Restore workspace to a saved checkpoint");
        println!("  swarm <p> [a] [b]         Arbitrate multi-model swarm consensus");
        println!(
            "  review [diff_file]        Perform automated AI code review on git diff or patch"
        );
        println!(
            "  diagnose <error_file>     Parse compiler diagnostics and generate repair prompt"
        );
        println!(
            "  commit                    Generate Conventional Commit message from staged git diff"
        );
        println!("  tunnel <cloudflare|tail>  Start native background secure tunnel");
        println!("  rules [dir]               Discover and format workspace rules");
        println!("  search <query> [limit]    Run BM25 search across workspace files");
        println!("  tree [dir] [depth]        Display project directory tree structure");
        println!("  git-inspect               Inspect git branch, status and merge conflicts");
        println!("  todo <add|list|md> [args] Manage task plan items with state validation");
        println!("  patch <file>              Parse and apply unified diff patch to target file");
        println!("  guard <command>           Analyze shell command for destructive security risk");
        println!("  blocks <file>             Extract fenced markdown code blocks from a file");
        println!(
            "  chunks <file>             Extract sliding-window code chunks with line offsets"
        );
        println!(
            "  prompt-parse <file>       Parse YAML front matter in prompt/agent/instruction file"
        );
        println!("  extensions list           List installed VSIX extensions");
        println!("  extensions install <vsix> Install an extension package into the local extensions directory");
        println!("  extensions uninstall <id> Remove an installed extension by publisher.name");
        println!();
        println!("Options:");
        println!("  --router, --server        Start embedded AI router only");
        println!("  --web [directory]         Serve the browser workbench");
        println!("  --mitm                    Start MITM proxy only");
        println!("  --port <PORT>             Specify port (default: 25128)");
        println!("  -v, --version             Print version information");
        println!("  -h, --help                Print help information");
        return Ok(());
    }

    let port = parse_port(&args);
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;

    if args
        .iter()
        .any(|a| a == "router" || a == "--router" || a == "--server")
    {
        let app = create_router();
        let addr = SocketAddr::from(([127, 0, 0, 1], port));
        rt.block_on(async {
            let listener = tokio::net::TcpListener::bind(addr).await?;
            println!(
                "[Dardcor Code] Native Rust AI Router (148 providers) listening on http://{}",
                addr
            );
            axum::serve(listener, app).await?;
            Ok::<(), Box<dyn std::error::Error>>(())
        })?;
        return Ok(());
    }

    if args.iter().any(|a| a == "mitm" || a == "--mitm") {
        let cert = CaManager::generate_self_signed("Dardcor Code Local CA");
        let ca_dir = dardcor_router::store::default_data_dir().join("mitm");
        let _ = CaManager::save_to_dir(&cert, &ca_dir);
        let cfg = ProxyConfig {
            router_target_port: port,
            ..Default::default()
        };
        let proxy = Arc::new(MitmProxy::new(cfg));
        rt.block_on(async {
            let bound = proxy.serve_background().await?;
            println!(
                "[Dardcor Code] MITM Proxy listening on http://{} -> 127.0.0.1:{}",
                bound, port
            );
            println!("[Dardcor Code] Local CA written to {}", ca_dir.display());
            tokio::signal::ctrl_c().await?;
            proxy.stop();
            Ok::<(), Box<dyn std::error::Error>>(())
        })?;
        return Ok(());
    }

    if args.len() >= 5 && args[1] == "smart-edit" {
        let file_path = &args[2];
        let target = &args[3];
        let replacement = &args[4];
        let read_res = FsTools::read_file(std::path::Path::new(file_path), None, None, None)?;
        let opts = SmartEditOptions::default();
        let edit_res = SmartEditor::replace(&read_res.content, target, replacement, &opts)?;
        FsTools::write_file(
            std::path::Path::new(file_path),
            &edit_res.new_content,
            true,
            false,
        )?;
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

    if args.len() >= 2 && args[1] == "tunnel" {
        let t_type = args.get(2).map(|s| s.as_str()).unwrap_or("cloudflare");
        let mgr = dardcor_router::tunnel::TunnelManager::new(port);
        let status = rt.block_on(async {
            if t_type == "tailscale" {
                mgr.start_tailscale_serve().await
            } else {
                mgr.start_cloudflare_tunnel(None).await
            }
        });
        match status {
            Ok(st) => println!("{}", serde_json::to_string_pretty(&st)?),
            Err(e) => eprintln!("Tunnel failed: {}", e),
        }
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
            if !entry.is_dir
                && (entry.path.ends_with(".rs")
                    || entry.path.ends_with(".ts")
                    || entry.path.ends_with(".json")
                    || entry.path.ends_with(".md"))
            {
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
        let branch =
            GitInspector::get_current_branch(&cwd).unwrap_or_else(|_| "unknown".to_string());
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
        let chunks =
            WorkspaceChunkIndexer::chunk_source(file_path, &content, &ChunkingConfig::default());
        println!("{}", serde_json::to_string_pretty(&chunks)?);
        return Ok(());
    }

    if args.len() >= 2 && args[1] == "extensions" {
        return run_extensions_command(&args[2..]);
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

    if args.get(1).is_some_and(|arg| arg == "--web") {
        let root = args
            .get(2)
            .filter(|arg| !arg.starts_with('-'))
            .map(PathBuf::from)
            .unwrap_or(env::current_dir()?);
        return rt.block_on(
            DardcorApp::new(WindowConfig::default(), port)
                .with_workspace(root)
                .run_blocking(),
        );
    }

    let router_state = AppState::open_default();
    let (listener, actual_port) = rt.block_on(bind_router_listener(port))?;
    let bg_state = router_state.clone();
    let sync_state = router_state.clone();
    rt.spawn(async move {
        tokio::spawn(dardcor_router::upstream::sync_live_models_once(sync_state));
        let app = create_router_with_state(bg_state);
        let _ = axum::serve(listener, app).await;
    });

    dardcor_editor::run_with_router(Some(workspace), router_state, actual_port)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn bind_router_listener_falls_back_when_port_occupied() {
        let occupied = tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
            .await
            .unwrap();
        let busy_port = occupied.local_addr().unwrap().port();
        let (_listener, bound_port) = bind_router_listener(busy_port).await.unwrap();
        assert_ne!(bound_port, busy_port);
        assert!(bound_port > 0);
    }
}
