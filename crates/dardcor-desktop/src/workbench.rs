/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use axum::{
    extract::{Path as AxumPath, State},
    http::StatusCode,
    response::{Html, IntoResponse},
    routing::{get, post},
    Json, Router,
};
use dardcor_agent_engine::{
    SmartEditOptions, SmartEditor, StrictnessLevel, SwarmConsensusParams, SwarmEngine,
};
use dardcor_buffer::FastDiff;
use dardcor_pty::{PtyManager, SpawnConfig};
use dardcor_router::{create_router_with_state, AppState};
use dardcor_storage::StorageDatabase;
use dardcor_tools::{FsTools, GitInspector};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use tower_http::cors::{Any, CorsLayer};

const IDE_HTML: &str = r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Dardcor Code - Native Rust IDE v1.0.1</title>
<style>
:root{--bg:#0b0e14;--sidebar:#111622;--panel:#151b28;--border:#232b3e;--text:#e6edf7;--muted:#8896b3;--accent:#6366f1;--ok:#10b981}
*{box-sizing:border-box;margin:0;padding:0}
body{background:var(--bg);color:var(--text);font-family:Inter,system-ui,sans-serif;height:100vh;display:flex;flex-direction:column;overflow:hidden}
header{height:40px;background:#0e121b;border-bottom:1px solid var(--border);display:flex;align-items:center;justify-content:space-between;padding:0 14px;font-size:13px}
header a{color:#818cf8;text-decoration:none;font-weight:600}
.main{flex:1;display:grid;grid-template-columns:250px 1fr 340px;min-height:0}
.sidebar{background:var(--sidebar);border-right:1px solid var(--border);display:flex;flex-direction:column;min-height:0}
.center{display:flex;flex-direction:column;min-height:0}
.chat{background:var(--sidebar);border-left:1px solid var(--border);display:flex;flex-direction:column;min-height:0}
.pane-head{padding:8px 12px;font-size:11px;font-weight:700;text-transform:uppercase;letter-spacing:0.06em;color:var(--muted);border-bottom:1px solid var(--border);display:flex;justify-content:space-between;align-items:center}
.file-list{flex:1;overflow:auto;padding:6px}
.file-item{padding:5px 8px;border-radius:5px;cursor:pointer;font-size:12px;font-family:ui-monospace,Consolas,monospace;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.file-item:hover{background:#1c2436}
.editor-bar{height:36px;background:var(--panel);border-bottom:1px solid var(--border);display:flex;align-items:center;justify-content:space-between;padding:0 12px;font-size:12px}
#editor{flex:1;width:100%;background:#0b0e14;color:#e6edf7;border:none;outline:none;padding:12px;font-family:ui-monospace,Consolas,monospace;font-size:13px;line-height:1.5;resize:none}
.terminal{height:210px;border-top:1px solid var(--border);background:#090c12;display:flex;flex-direction:column}
#term-out{flex:1;overflow:auto;padding:8px 12px;font-family:ui-monospace,Consolas,monospace;font-size:12px;color:#cbd5e1;white-space:pre-wrap}
.term-in{display:flex;border-top:1px solid var(--border)}
.term-in input{flex:1;background:#0d1119;color:var(--text);border:none;padding:7px 10px;font-family:ui-monospace,Consolas,monospace;font-size:12px;outline:none}
button{background:var(--accent);color:#fff;border:none;border-radius:5px;padding:5px 10px;font-size:12px;font-weight:600;cursor:pointer}
button:hover{opacity:0.9}
.chat-log{flex:1;overflow:auto;padding:10px;display:flex;flex-direction:column;gap:8px;font-size:13px}
.msg{padding:8px 10px;border-radius:8px;white-space:pre-wrap;line-height:1.45}
.msg.user{background:#1e293b;align-self:flex-end;max-width:90%}
.msg.assistant{background:#141a29;border:1px solid var(--border);align-self:flex-start;max-width:95%}
.chat-form{padding:10px;border-top:1px solid var(--border);display:flex;flex-direction:column;gap:6px}
.chat-form input,.chat-form textarea{background:#0b0e14;color:var(--text);border:1px solid var(--border);border-radius:6px;padding:7px 9px;font-size:12px;outline:none}
</style>
</head>
<body>
<header>
  <div><strong>Dardcor Code</strong> · Native Rust IDE v1.0.1 <span id="ws-path" style="color:#8896b3;margin-left:10px"></span></div>
  <div><a href="/" target="_blank">Router Dashboard (148 Providers)</a></div>
</header>
<div class="main">
  <div class="sidebar">
    <div class="pane-head"><span>Explorer</span><button onclick="loadFiles()">Refresh</button></div>
    <div style="padding:6px;border-bottom:1px solid var(--border)"><input id="grep-q" placeholder="Grep workspace..." onkeydown="if(event.key==='Enter')runGrep()" style="width:100%;background:#0b0e14;color:#e6edf7;border:1px solid var(--border);border-radius:5px;padding:5px 8px;font-size:12px"></div>
    <div class="file-list" id="file-list"></div>
  </div>
  <div class="center">
    <div class="editor-bar">
      <span id="active-file" style="font-family:ui-monospace,Consolas,monospace">No file selected</span>
      <button onclick="saveFile()">Save (Ctrl+S)</button>
    </div>
    <textarea id="editor" spellcheck="false" placeholder="Select a file from Explorer..."></textarea>
    <div class="terminal">
      <div class="pane-head"><span>Rust PTY Terminal</span><button onclick="spawnTerm()">New Shell</button></div>
      <div id="term-out"></div>
      <div class="term-in"><input id="term-cmd" placeholder="Type command and press Enter..." onkeydown="if(event.key==='Enter')sendTerm()"><button onclick="sendTerm()" style="border-radius:0">Run</button></div>
    </div>
  </div>
  <div class="chat">
    <div class="pane-head"><span>AI Agent (Rust Router)</span></div>
    <div class="chat-log" id="chat-log"></div>
    <div class="chat-form">
      <input id="chat-model" value="openai/gpt-4o" placeholder="provider/model or combo">
      <textarea id="chat-in" rows="3" placeholder="Ask Dardcor Code AI..."></textarea>
      <button onclick="sendChat()">Send</button>
    </div>
  </div>
</div>
<script>
let currentPath = null;
let termId = null;
let chatHistory = [];
async function init() {
  const ws = await fetch('/ide/api/workspace').then(r => r.json());
  document.getElementById('ws-path').textContent = ws.workspace_root;
  await loadFiles();
  await spawnTerm();
}
async function loadFiles() {
  const res = await fetch('/ide/api/files', { method:'POST', headers:{'Content-Type':'application/json'}, body: JSON.stringify({ path: '', max_depth: 2 }) }).then(r => r.json());
  const list = document.getElementById('file-list');
  list.innerHTML = (res.entries || []).slice(0, 200).map(e => `<div class="file-item" onclick="openFile('${e.path.replace(/\\/g,'/')}', ${e.is_dir})">${e.is_dir ? '[DIR] ' : ''}${e.path}</div>`).join('');
}
async function openFile(p, isDir) {
  if (isDir) return;
  const res = await fetch('/ide/api/file/read', { method:'POST', headers:{'Content-Type':'application/json'}, body: JSON.stringify({ path: p }) }).then(r => r.json());
  if (res.content !== undefined) {
    currentPath = p;
    document.getElementById('active-file').textContent = p;
    document.getElementById('editor').value = res.content;
  }
}
async function saveFile() {
  if (!currentPath) return;
  await fetch('/ide/api/file/write', { method:'POST', headers:{'Content-Type':'application/json'}, body: JSON.stringify({ path: currentPath, content: document.getElementById('editor').value }) });
}
async function runGrep() {
  const q = document.getElementById('grep-q').value.trim();
  if (!q) return loadFiles();
  const res = await fetch('/ide/api/search/grep', { method:'POST', headers:{'Content-Type':'application/json'}, body: JSON.stringify({ pattern: q, max_results: 80 }) }).then(r => r.json());
  const list = document.getElementById('file-list');
  list.innerHTML = (res.matches || []).map(m => `<div class="file-item" onclick="openFile('${m.file_path.replace(/\\/g,'/')}', false)">${m.file_path}:${m.line_number}</div>`).join('') || '<div class="file-item">No matches</div>';
}
async function spawnTerm() {
  const res = await fetch('/ide/api/terminal/spawn', { method:'POST', headers:{'Content-Type':'application/json'}, body: '{}' }).then(r => r.json());
  termId = res.id;
  pollTerm();
}
async function pollTerm() {
  if (!termId) return;
  const res = await fetch('/ide/api/terminal/' + termId + '/output').then(r => r.json());
  const el = document.getElementById('term-out');
  el.textContent = res.output || '';
  el.scrollTop = el.scrollHeight;
  if (res.running) setTimeout(pollTerm, 400);
}
async function sendTerm() {
  if (!termId) return;
  const input = document.getElementById('term-cmd');
  const cmd = input.value + '\r\n';
  input.value = '';
  await fetch('/ide/api/terminal/' + termId + '/input', { method:'POST', headers:{'Content-Type':'application/json'}, body: JSON.stringify({ data: cmd }) });
  setTimeout(pollTerm, 150);
}
async function sendChat() {
  const model = document.getElementById('chat-model').value.trim();
  const text = document.getElementById('chat-in').value.trim();
  if (!text) return;
  document.getElementById('chat-in').value = '';
  chatHistory.push({ role: 'user', content: text });
  renderChat();
  const res = await fetch('/v1/chat/completions', { method:'POST', headers:{'Content-Type':'application/json'}, body: JSON.stringify({ model, messages: chatHistory, stream: false }) });
  const data = await res.json();
  const reply = data?.choices?.[0]?.message?.content || data?.error?.message || JSON.stringify(data);
  chatHistory.push({ role: 'assistant', content: reply });
  renderChat();
}
function renderChat() {
  const el = document.getElementById('chat-log');
  el.innerHTML = chatHistory.map(m => `<div class="msg ${m.role}">${m.content.replace(/</g,'&lt;')}</div>`).join('');
  el.scrollTop = el.scrollHeight;
}
document.addEventListener('keydown', e => { if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 's') { e.preventDefault(); saveFile(); } });
init();
</script>
</body>
</html>"#;

#[derive(Clone)]
pub struct WorkbenchState {
    pub workspace_root: PathBuf,
    pub pty_manager: Arc<PtyManager>,
    pub storage: StorageDatabase,
    pub router_state: Arc<AppState>,
    pub extensions_root: PathBuf,
}

fn default_extensions_root() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".dardcor-code")
        .join("extensions")
}

impl WorkbenchState {
    pub fn open(workspace_root: PathBuf) -> Self {
        let storage = StorageDatabase::open_in_memory().expect("Failed to open storage DB");
        Self {
            extensions_root: default_extensions_root(),
            workspace_root,
            pty_manager: Arc::new(PtyManager::new(131072)),
            storage,
            router_state: AppState::open_default(),
        }
    }

    pub fn in_memory(workspace_root: PathBuf) -> Self {
        let storage = StorageDatabase::open_in_memory().expect("Failed to open storage DB");
        let extensions_root = workspace_root.join(".dardcor-code").join("extensions");
        Self {
            workspace_root,
            pty_manager: Arc::new(PtyManager::new(131072)),
            storage,
            router_state: AppState::in_memory(),
            extensions_root,
        }
    }
}

fn safe_resolve_path(root: &Path, rel: &str) -> Result<PathBuf, StatusCode> {
    let candidate = Path::new(rel);
    if candidate.is_absolute() {
        let canon_root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        if candidate.starts_with(&canon_root) || candidate.starts_with(root) {
            return Ok(candidate.to_path_buf());
        }
        return Err(StatusCode::FORBIDDEN);
    }

    for comp in candidate.components() {
        if matches!(
            comp,
            Component::ParentDir | Component::Prefix(_) | Component::RootDir
        ) {
            return Err(StatusCode::FORBIDDEN);
        }
    }

    let joined = if rel.trim().is_empty() {
        root.to_path_buf()
    } else {
        root.join(candidate)
    };

    if joined.exists() {
        if let (Ok(cr), Ok(cj)) = (std::fs::canonicalize(root), std::fs::canonicalize(&joined)) {
            if !cj.starts_with(&cr) {
                return Err(StatusCode::FORBIDDEN);
            }
        }
    }
    Ok(joined)
}

#[derive(Debug, Deserialize)]
struct ListFilesReq {
    #[serde(default)]
    path: String,
    #[serde(default = "default_depth")]
    max_depth: usize,
}

fn default_depth() -> usize {
    2
}

#[derive(Debug, Deserialize)]
struct ReadFileReq {
    path: String,
    start_line: Option<usize>,
    end_line: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct WriteFileReq {
    path: String,
    content: String,
}

#[derive(Debug, Deserialize)]
struct FileSmartEditReq {
    path: String,
    target: String,
    replacement: String,
    #[serde(default)]
    replace_all: bool,
}

#[derive(Debug, Deserialize)]
struct GrepReq {
    pattern: String,
    #[serde(default)]
    path: String,
    #[serde(default = "default_max_results")]
    max_results: usize,
}

fn default_max_results() -> usize {
    100
}

#[derive(Debug, Deserialize)]
struct DiffReq {
    old_text: String,
    new_text: String,
}

#[derive(Debug, Deserialize)]
struct TermInputReq {
    data: String,
}

#[derive(Debug, Deserialize)]
struct SwarmReq {
    problem: String,
    approach_a: Option<String>,
    approach_b: Option<String>,
}

#[derive(Debug, Deserialize)]
struct DiagnosticsReq {
    #[serde(default)]
    command: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CommitProposalReq {
    #[serde(default)]
    files: Vec<String>,
    #[serde(default)]
    diff: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ReviewDiffReq {
    diff: String,
}

#[derive(Debug, Deserialize)]
struct BranchCreateReq {
    name: String,
    #[serde(default)]
    checkout: bool,
}

#[derive(Debug, Deserialize)]
struct BranchCheckoutReq {
    name: String,
}

#[derive(Debug, Deserialize)]
struct BranchDeleteReq {
    name: String,
    #[serde(default)]
    force: bool,
}

#[derive(Debug, Deserialize)]
struct HunkApplyReq {
    path: String,
    indices: Vec<usize>,
    #[serde(default)]
    unstage: bool,
}

#[derive(Debug, Deserialize)]
struct InstallExtensionReq {
    vsix: String,
}

#[derive(Debug, Deserialize)]
struct UninstallExtensionReq {
    id: String,
}

async fn serve_ide() -> Html<&'static str> {
    Html(IDE_HTML)
}

async fn get_workspace_info(State(state): State<Arc<WorkbenchState>>) -> Json<Value> {
    Json(json!({
        "workspace_root": state.workspace_root.to_string_lossy(),
        "version": "1.0.1",
        "engine": "rust-native",
        "active_terminals": state.pty_manager.active_session_count(),
        "providers_registered": state.router_state.registry.len()
    }))
}

async fn handle_list_files(
    State(state): State<Arc<WorkbenchState>>,
    Json(req): Json<ListFilesReq>,
) -> impl IntoResponse {
    let dir = match safe_resolve_path(&state.workspace_root, &req.path) {
        Ok(p) => p,
        Err(code) => return (code, Json(json!({ "error": "Path outside workspace" }))),
    };
    match FsTools::list_directory(&dir, true, req.max_depth.min(5)) {
        Ok(entries) => {
            let root_prefix = state.workspace_root.clone();
            let normalized: Vec<Value> = entries
                .into_iter()
                .map(|e| {
                    let rel = Path::new(&e.path)
                        .strip_prefix(&root_prefix)
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or(e.path);
                    json!({
                        "name": e.name,
                        "path": rel,
                        "is_dir": e.is_dir,
                        "size_bytes": e.size_bytes
                    })
                })
                .collect();
            (StatusCode::OK, Json(json!({ "entries": normalized })))
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        ),
    }
}

async fn handle_read_file(
    State(state): State<Arc<WorkbenchState>>,
    Json(req): Json<ReadFileReq>,
) -> impl IntoResponse {
    let target = match safe_resolve_path(&state.workspace_root, &req.path) {
        Ok(p) => p,
        Err(code) => return (code, Json(json!({ "error": "Path outside workspace" }))),
    };
    match FsTools::read_file(&target, req.start_line, req.end_line, Some(512_000)) {
        Ok(res) => (
            StatusCode::OK,
            Json(serde_json::to_value(res).unwrap_or_else(|_| json!({}))),
        ),
        Err(e) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": e.to_string() })),
        ),
    }
}

async fn handle_write_file(
    State(state): State<Arc<WorkbenchState>>,
    Json(req): Json<WriteFileReq>,
) -> impl IntoResponse {
    let target = match safe_resolve_path(&state.workspace_root, &req.path) {
        Ok(p) => p,
        Err(code) => return (code, Json(json!({ "error": "Path outside workspace" }))),
    };
    match FsTools::write_file(&target, &req.content, true, false) {
        Ok(()) => (
            StatusCode::OK,
            Json(json!({ "saved": true, "path": req.path })),
        ),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        ),
    }
}

async fn handle_file_smart_edit(
    State(state): State<Arc<WorkbenchState>>,
    Json(req): Json<FileSmartEditReq>,
) -> impl IntoResponse {
    let target = match safe_resolve_path(&state.workspace_root, &req.path) {
        Ok(p) => p,
        Err(code) => return (code, Json(json!({ "error": "Path outside workspace" }))),
    };
    let read = match FsTools::read_file(&target, None, None, None) {
        Ok(r) => r,
        Err(e) => {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": e.to_string() })),
            )
        }
    };
    let opts = SmartEditOptions {
        allow_multiple: req.replace_all,
        ..Default::default()
    };
    match SmartEditor::replace(&read.content, &req.target, &req.replacement, &opts) {
        Ok(edited) => {
            if let Err(e) = FsTools::write_file(&target, &edited.new_content, true, false) {
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "error": e.to_string() })),
                );
            }
            (
                StatusCode::OK,
                Json(json!({
                    "success": true,
                    "layer_matched": edited.layer_matched,
                    "replacements_count": edited.replacements_count
                })),
            )
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "success": false, "error": e.to_string() })),
        ),
    }
}

async fn handle_grep(
    State(state): State<Arc<WorkbenchState>>,
    Json(req): Json<GrepReq>,
) -> impl IntoResponse {
    let dir = match safe_resolve_path(&state.workspace_root, &req.path) {
        Ok(p) => p,
        Err(code) => return (code, Json(json!({ "error": "Path outside workspace" }))),
    };
    match FsTools::grep_search(&dir, &req.pattern, req.max_results.min(500)) {
        Ok(matches) => {
            let root_prefix = state.workspace_root.clone();
            let normalized: Vec<Value> = matches
                .into_iter()
                .map(|m| {
                    let rel = Path::new(&m.file_path)
                        .strip_prefix(&root_prefix)
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or(m.file_path);
                    json!({
                        "file_path": rel,
                        "line_number": m.line_number,
                        "line_content": m.line_content
                    })
                })
                .collect();
            (StatusCode::OK, Json(json!({ "matches": normalized })))
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        ),
    }
}

async fn handle_diff(Json(req): Json<DiffReq>) -> Json<Value> {
    let ops = FastDiff::line_diff(&req.old_text, &req.new_text);
    Json(json!({ "ops": ops }))
}

async fn handle_terminal_spawn(State(state): State<Arc<WorkbenchState>>) -> impl IntoResponse {
    let cfg = SpawnConfig::default_shell(state.workspace_root.clone());
    match state.pty_manager.spawn_process(cfg).await {
        Ok(sess) => (
            StatusCode::OK,
            Json(json!({ "id": sess.id, "pid": sess.pid(), "running": sess.is_running() })),
        ),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        ),
    }
}

async fn handle_terminal_input(
    State(state): State<Arc<WorkbenchState>>,
    AxumPath(id): AxumPath<String>,
    Json(req): Json<TermInputReq>,
) -> impl IntoResponse {
    let Some(sess) = state.pty_manager.get_session(&id) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "Terminal session not found" })),
        );
    };
    match sess.write_input(req.data.as_bytes()).await {
        Ok(()) => (StatusCode::OK, Json(json!({ "ok": true }))),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        ),
    }
}

async fn handle_terminal_output(
    State(state): State<Arc<WorkbenchState>>,
    AxumPath(id): AxumPath<String>,
) -> impl IntoResponse {
    let Some(sess) = state.pty_manager.get_session(&id) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "Terminal session not found" })),
        );
    };
    let output = String::from_utf8_lossy(&sess.read_output()).to_string();
    (
        StatusCode::OK,
        Json(json!({
            "id": sess.id,
            "running": sess.is_running(),
            "exit_code": sess.exit_code(),
            "output": output
        })),
    )
}

async fn handle_terminal_close(
    State(state): State<Arc<WorkbenchState>>,
    AxumPath(id): AxumPath<String>,
) -> impl IntoResponse {
    let closed = state.pty_manager.close_session(&id);
    (StatusCode::OK, Json(json!({ "closed": closed, "id": id })))
}

async fn handle_swarm(Json(req): Json<SwarmReq>) -> Json<Value> {
    let params = SwarmConsensusParams {
        problem_statement: req.problem,
        candidate_approach_a: req.approach_a,
        candidate_approach_b: req.approach_b,
        participating_models: vec!["deepseek-r1".to_string(), "claude-sonnet-4".to_string()],
        strictness: StrictnessLevel::MathematicalInvariance,
    };
    let res = SwarmEngine::arbitrate(&params);
    Json(serde_json::to_value(res).unwrap_or_else(|_| json!({})))
}

async fn handle_diagnostics_run(
    State(state): State<Arc<WorkbenchState>>,
    Json(req): Json<DiagnosticsReq>,
) -> impl IntoResponse {
    let cmd = req.command.unwrap_or_else(|| "cargo check".to_string());
    let run_res = dardcor_tools::CommandRunner::execute(&cmd, &state.workspace_root, 15000).await;
    let out = match run_res {
        Ok(r) => format!("{}\n{}", r.stdout, r.stderr),
        Err(e) => format!("Execution failed: {}", e),
    };
    let diags = dardcor_agent_engine::DiagnosticEngine::parse_compiler_output(&out);
    (
        StatusCode::OK,
        Json(json!({ "command": cmd, "raw_output": out, "diagnostics": diags })),
    )
}

async fn handle_git_commit_proposal(
    State(state): State<Arc<WorkbenchState>>,
    Json(req): Json<CommitProposalReq>,
) -> impl IntoResponse {
    let diff = if let Some(d) = req.diff {
        d
    } else {
        let run_res =
            dardcor_tools::CommandRunner::execute("git diff --cached", &state.workspace_root, 5000)
                .await;
        run_res.map(|r| r.stdout).unwrap_or_default()
    };
    let files = if req.files.is_empty() {
        let status_res = dardcor_tools::CommandRunner::execute(
            "git status --porcelain",
            &state.workspace_root,
            5000,
        )
        .await;
        status_res
            .map(|r| {
                r.stdout
                    .lines()
                    .filter_map(|l| l.get(3..).map(|s| s.trim().to_string()))
                    .collect()
            })
            .unwrap_or_default()
    } else {
        req.files
    };
    let proposal = dardcor_agent_engine::CommitGenEngine::deduce_from_changed_files(&files, &diff);
    (StatusCode::OK, Json(json!(proposal)))
}

async fn handle_review_diff(Json(req): Json<ReviewDiffReq>) -> impl IntoResponse {
    let report = dardcor_agent_engine::CodeReviewEngine::analyze_diff(&req.diff);
    (StatusCode::OK, Json(json!(report)))
}

async fn handle_git_status(State(state): State<Arc<WorkbenchState>>) -> impl IntoResponse {
    let root = &state.workspace_root;
    let branch = GitInspector::get_current_branch(root).unwrap_or_else(|_| "unknown".into());
    let files = GitInspector::get_status(root);
    match files {
        Ok(files) => (
            StatusCode::OK,
            Json(json!({ "branch": branch, "files": files })),
        ),
        Err(error) => (StatusCode::BAD_REQUEST, Json(json!({ "error": error }))),
    }
}

async fn handle_git_branches(State(state): State<Arc<WorkbenchState>>) -> impl IntoResponse {
    match GitInspector::list_branches(&state.workspace_root) {
        Ok(branches) => (StatusCode::OK, Json(json!({ "branches": branches }))),
        Err(error) => (StatusCode::BAD_REQUEST, Json(json!({ "error": error }))),
    }
}

async fn handle_git_branch_create(
    State(state): State<Arc<WorkbenchState>>,
    Json(req): Json<BranchCreateReq>,
) -> impl IntoResponse {
    match GitInspector::create_branch(&state.workspace_root, &req.name, req.checkout) {
        Ok(()) => (
            StatusCode::OK,
            Json(json!({ "branch": req.name, "checked_out": req.checkout })),
        ),
        Err(error) => (StatusCode::BAD_REQUEST, Json(json!({ "error": error }))),
    }
}

async fn handle_git_checkout(
    State(state): State<Arc<WorkbenchState>>,
    Json(req): Json<BranchCheckoutReq>,
) -> impl IntoResponse {
    match GitInspector::checkout_branch(&state.workspace_root, &req.name) {
        Ok(()) => (StatusCode::OK, Json(json!({ "branch": req.name }))),
        Err(error) => (StatusCode::BAD_REQUEST, Json(json!({ "error": error }))),
    }
}

async fn handle_git_branch_delete(
    State(state): State<Arc<WorkbenchState>>,
    Json(req): Json<BranchDeleteReq>,
) -> impl IntoResponse {
    match GitInspector::delete_branch(&state.workspace_root, &req.name, req.force) {
        Ok(()) => (StatusCode::OK, Json(json!({ "deleted": req.name }))),
        Err(error) => (StatusCode::BAD_REQUEST, Json(json!({ "error": error }))),
    }
}

async fn handle_git_apply_hunks(
    State(state): State<Arc<WorkbenchState>>,
    Json(req): Json<HunkApplyReq>,
) -> impl IntoResponse {
    match GitInspector::apply_file_hunks(
        &state.workspace_root,
        &req.path,
        &req.indices,
        req.unstage,
    ) {
        Ok(count) => (
            StatusCode::OK,
            Json(json!({ "applied": count, "unstage": req.unstage })),
        ),
        Err(error) => (StatusCode::BAD_REQUEST, Json(json!({ "error": error }))),
    }
}

fn extension_summary(extension: &dardcor_extensions::InstalledExtension) -> Value {
    json!({
        "id": extension.id,
        "version": extension.version,
        "display_name": extension.display_name,
        "description": extension.manifest.description,
        "publisher": extension.manifest.publisher,
        "name": extension.manifest.name,
        "path": extension.path.to_string_lossy(),
        "has_runtime": extension.manifest.runs_code(),
        "activation_events": extension.manifest.activation_events,
        "commands": extension.manifest.commands(),
        "languages": extension.manifest.languages(),
        "themes": extension.manifest.themes(),
    })
}

async fn handle_list_extensions(State(state): State<Arc<WorkbenchState>>) -> Json<Value> {
    let extensions: Vec<Value> = dardcor_extensions::scan_extensions(&state.extensions_root)
        .iter()
        .map(extension_summary)
        .collect();
    Json(json!({
        "extensions_root": state.extensions_root.to_string_lossy(),
        "extensions": extensions,
    }))
}

async fn handle_install_extension(
    State(state): State<Arc<WorkbenchState>>,
    Json(req): Json<InstallExtensionReq>,
) -> impl IntoResponse {
    let vsix = PathBuf::from(req.vsix.trim());
    if !vsix.is_file() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "VSIX file does not exist" })),
        );
    }
    match dardcor_extensions::install_from_vsix(&vsix, &state.extensions_root) {
        Ok(installed) => (
            StatusCode::OK,
            Json(json!({ "installed": extension_summary(&installed) })),
        ),
        Err(error) => (StatusCode::BAD_REQUEST, Json(json!({ "error": error }))),
    }
}

async fn handle_uninstall_extension(
    State(state): State<Arc<WorkbenchState>>,
    Json(req): Json<UninstallExtensionReq>,
) -> impl IntoResponse {
    match dardcor_extensions::uninstall_extension(&state.extensions_root, req.id.trim()) {
        Ok(removed) => (
            StatusCode::OK,
            Json(json!({ "uninstalled": removed, "id": req.id })),
        ),
        Err(error) => (StatusCode::NOT_FOUND, Json(json!({ "error": error }))),
    }
}

pub fn create_unified_app(state: WorkbenchState) -> Router {
    let router_app = create_router_with_state(state.router_state.clone());
    let wb_state = Arc::new(state);
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let ide_routes = Router::new()
        .route("/ide", get(serve_ide))
        .route("/ide/api/workspace", get(get_workspace_info))
        .route("/ide/api/files", post(handle_list_files))
        .route("/ide/api/file/read", post(handle_read_file))
        .route("/ide/api/file/write", post(handle_write_file))
        .route("/ide/api/file/smart-edit", post(handle_file_smart_edit))
        .route("/ide/api/search/grep", post(handle_grep))
        .route("/ide/api/diff", post(handle_diff))
        .route("/ide/api/terminal/spawn", post(handle_terminal_spawn))
        .route("/ide/api/terminal/{id}/input", post(handle_terminal_input))
        .route("/ide/api/terminal/{id}/output", get(handle_terminal_output))
        .route("/ide/api/terminal/{id}/close", post(handle_terminal_close))
        .route("/ide/api/swarm/arbitrate", post(handle_swarm))
        .route("/ide/api/diagnostics/run", post(handle_diagnostics_run))
        .route(
            "/ide/api/git/commit-proposal",
            post(handle_git_commit_proposal),
        )
        .route("/ide/api/review/diff", post(handle_review_diff))
        .route("/ide/api/git/status", get(handle_git_status))
        .route("/ide/api/git/branches", get(handle_git_branches))
        .route(
            "/ide/api/git/branches/create",
            post(handle_git_branch_create),
        )
        .route(
            "/ide/api/git/branches/delete",
            post(handle_git_branch_delete),
        )
        .route("/ide/api/git/checkout", post(handle_git_checkout))
        .route("/ide/api/git/hunks", post(handle_git_apply_hunks))
        .route("/ide/api/extensions", get(handle_list_extensions))
        .route(
            "/ide/api/extensions/install",
            post(handle_install_extension),
        )
        .route(
            "/ide/api/extensions/uninstall",
            post(handle_uninstall_extension),
        )
        .layer(cors)
        .with_state(wb_state);

    router_app.merge(ide_routes)
}
