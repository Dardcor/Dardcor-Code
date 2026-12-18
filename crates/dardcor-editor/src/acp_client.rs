/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/
use serde_json::{json, Value};
use std::collections::{HashSet, VecDeque};
use std::io::{BufRead, BufReader, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcpModelOption {
    pub id: String,
    pub name: String,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcpConfigOption {
    pub id: String,
    pub name: String,
    pub current_value: String,
    pub options: Vec<(String, String)>,
}

/// All `configOptions` advertised in a session/new, session/load, or
/// config_option_update payload (OpenCode exposes model/effort/mode here;
/// agy exposes model/thought_level/mode).
pub fn config_options_from_result(result: &Value) -> Vec<AcpConfigOption> {
    let mut out = Vec::new();
    if let Some(options) = result.get("configOptions").and_then(Value::as_array) {
        for option in options {
            let Some(id) = option
                .get("id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let name = option
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or(id)
                .to_string();
            let current_value = option
                .get("currentValue")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let opts = option
                .get("options")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|e| {
                            let v = e.get("value").and_then(Value::as_str)?;
                            Some((
                                v.to_string(),
                                e.get("name")
                                    .and_then(Value::as_str)
                                    .unwrap_or(v)
                                    .to_string(),
                            ))
                        })
                        .collect()
                })
                .unwrap_or_default();
            out.push(AcpConfigOption {
                id: id.to_string(),
                name,
                current_value,
                options: opts,
            });
        }
    }
    out
}

pub fn session_id_from_result(result: &Value) -> Option<String> {
    result
        .get("sessionId")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

#[allow(dead_code)]
pub fn models_from_new_result(result: &Value) -> Vec<AcpModelOption> {
    let mut out: Vec<AcpModelOption> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut push = |id: &str, name: &str| {
        if !id.is_empty() && seen.insert(id.to_string()) {
            out.push(AcpModelOption {
                id: id.to_string(),
                name: if name.is_empty() { id.to_string() } else { name.to_string() },
            });
        }
    };

    // OpenCode shape: configOptions[] with id == "model".
    if let Some(options) = result
        .get("configOptions")
        .and_then(Value::as_array)
    {
        for option in options {
            if option.get("id").and_then(Value::as_str) != Some("model") {
                continue;
            }
            if let Some(values) = option.get("options").and_then(Value::as_array) {
                for entry in values {
                    if let Some(value) = entry.get("value").and_then(Value::as_str) {
                        let name = entry.get("name").and_then(Value::as_str).unwrap_or(value);
                        push(value, name);
                    }
                }
            }
        }
    }

    // agy shape: models.availableModels[] with modelId/name.
    if let Some(available) = result
        .get("models")
        .and_then(|m| m.get("availableModels"))
        .and_then(Value::as_array)
    {
        for entry in available {
            let id = entry
                .get("modelId")
                .and_then(Value::as_str)
                .or_else(|| entry.get("id").and_then(Value::as_str));
            if let Some(id) = id {
                let name = entry.get("name").and_then(Value::as_str).unwrap_or(id);
                push(id, name);
            }
        }
    }

    out
}

/// Current model id from a session/new (or session/load) result, supporting
/// both the OpenCode `configOptions[id=="model"].currentValue` shape and the
/// agy `models.currentModelId` shape.
pub fn current_model_from_new_result(result: &Value) -> Option<String> {
    if let Some(current) = result
        .get("models")
        .and_then(|m| m.get("currentModelId"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        return Some(current.to_string());
    }
    if let Some(options) = result.get("configOptions").and_then(Value::as_array) {
        for option in options {
            if option.get("id").and_then(Value::as_str) == Some("model") {
                if let Some(current) = option
                    .get("currentValue")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    return Some(current.to_string());
                }
            }
        }
    }
    None
}

#[derive(Debug, Clone, PartialEq)]
#[allow(dead_code)]
pub enum AcpEvent {
    Response {
        id: u64,
        result: Option<Value>,
        error: Option<Value>,
    },
    Notification {
        method: String,
        params: Value,
    },
    Request {
        id: u64,
        method: String,
        params: Value,
    },
    Exited(String),
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut rooted = false;
    let mut parts: Vec<std::ffi::OsString> = Vec::new();
    for component in path.components() {
        match component {
            Component::RootDir => rooted = true,
            Component::CurDir => {}
            Component::ParentDir => match parts.last() {
                Some(last) if last != ".." => {
                    parts.pop();
                }
                _ if !rooted => parts.push(std::ffi::OsString::from("..")),
                _ => {}
            },
            Component::Normal(part) => parts.push(part.to_os_string()),
            Component::Prefix(prefix) => parts.push(prefix.as_os_str().to_os_string()),
        }
    }
    let mut out = PathBuf::new();
    if rooted {
        out.push("/");
    }
    for part in parts {
        out.push(part);
    }
    out
}

fn absolute_normalized(path: &Path) -> PathBuf {
    if path.is_absolute() {
        normalize_lexical(path)
    } else {
        let base = std::env::current_dir().unwrap_or_default();
        normalize_lexical(&base.join(path))
    }
}

fn absolutize(root_abs: &Path, target: &Path) -> PathBuf {
    if target.is_absolute() {
        normalize_lexical(target)
    } else {
        normalize_lexical(&root_abs.join(target))
    }
}

pub(crate) fn handle_fs_disk_request(
    fs_root: &Path,
    method: &str,
    params: &Value,
) -> Result<Value, String> {
    let raw_path = params
        .get("path")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "missing path".to_string())?;
    let target_path = PathBuf::from(raw_path);
    let root_lexical = absolute_normalized(fs_root);
    let root_canonical = fs_root
        .canonicalize()
        .map_err(|e| format!("fs root unavailable: {e}"))?;
    let target_lexical = absolutize(&root_lexical, &target_path);

    match method {
        "fs/read_text_file" => {
            let canonical = target_lexical
                .canonicalize()
                .map_err(|e| format!("cannot read {}: {e}", target_lexical.display()))?;
            if !canonical.starts_with(&root_canonical) {
                return Err(format!(
                    "path escapes fs root: {}",
                    target_lexical.display()
                ));
            }
            let content = std::fs::read_to_string(&canonical)
                .map_err(|e| format!("cannot read {}: {e}", canonical.display()))?;
            let line = params.get("line").and_then(Value::as_u64);
            let limit = params.get("limit").and_then(Value::as_u64);
            let sliced = if line.is_some() || limit.is_some() {
                let start = line.unwrap_or(1).saturating_sub(1) as usize;
                let lines: Vec<&str> = content.lines().collect();
                if start >= lines.len() {
                    String::new()
                } else {
                    let end = match limit {
                        Some(limit) => start
                            .saturating_add(limit as usize)
                            .min(lines.len()),
                        None => lines.len(),
                    };
                    lines[start..end].join("\n")
                }
            } else {
                content
            };
            Ok(json!({ "content": sliced }))
        }
        "fs/write_text_file" => {
            let content = params
                .get("content")
                .and_then(Value::as_str)
                .ok_or_else(|| "missing content".to_string())?;
            let inside_root = target_lexical.starts_with(&root_lexical)
                || target_lexical.starts_with(&root_canonical);
            if !inside_root {
                return Err(format!(
                    "path escapes fs root: {}",
                    target_lexical.display()
                ));
            }
            if target_lexical == root_lexical || target_lexical == root_canonical {
                return Err("path is the fs root directory".to_string());
            }
            if let Some(parent) = target_lexical.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
                if let Ok(parent_canonical) = parent.canonicalize() {
                    if !parent_canonical.starts_with(&root_canonical) {
                        return Err(format!(
                            "path escapes fs root: {}",
                            target_lexical.display()
                        ));
                    }
                }
            }
            if let Ok(existing) = target_lexical.canonicalize() {
                if !existing.starts_with(&root_canonical) {
                    return Err(format!(
                        "path escapes fs root: {}",
                        target_lexical.display()
                    ));
                }
            }
            std::fs::write(&target_lexical, content)
                .map_err(|e| format!("cannot write {}: {e}", target_lexical.display()))?;
            Ok(json!({}))
        }
        other => Err(format!("unsupported fs method: {other}")),
    }
}

#[allow(dead_code)]
pub struct AcpClientHandle {
    writer_tx: mpsc::Sender<String>,
    event_rx: mpsc::Receiver<AcpEvent>,
    stderr_tail: Arc<Mutex<VecDeque<String>>>,
    alive: Arc<AtomicBool>,
    next_id: Arc<AtomicU64>,
    child: Option<Child>,
    /// When true, fs/* and terminal/* requests from the agent are forwarded
    /// to the UI as AcpEvent::Request instead of being handled internally,
    /// and the terminal capability is advertised in initialize.
    forward_client_requests: bool,
}

#[allow(dead_code)]
impl AcpClientHandle {
    pub fn spawn(
        def: &crate::acp_agents::AgentDef,
        binary_path: &Path,
        cwd: &Path,
    ) -> Result<Self, String> {
        let env: Vec<(String, String)> =
            def.env.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        Self::spawn_inner(Some(binary_path.to_path_buf()), &def.args, env, cwd, cwd, false)
    }

    /// Spawn with fs/terminal requests forwarded to the UI events channel
    /// (buffer-aware handling lives in the editor workbench).
    pub fn spawn_with_client_forwarding(
        def: &crate::acp_agents::AgentDef,
        binary_path: &Path,
        cwd: &Path,
    ) -> Result<Self, String> {
        let env: Vec<(String, String)> =
            def.env.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        Self::spawn_inner(Some(binary_path.to_path_buf()), &def.args, env, cwd, cwd, true)
    }

    pub fn spawn_raw(
        command: &str,
        args: &[String],
        cwd: &Path,
        fs_root: &Path,
    ) -> Result<Self, String> {
        Self::spawn_inner(Some(PathBuf::from(command)), args, Vec::new(), cwd, fs_root, false)
    }

    fn spawn_inner(
        program: Option<PathBuf>,
        args: &[String],
        env: Vec<(String, String)>,
        cwd: &Path,
        fs_root: &Path,
        forward_client_requests: bool,
    ) -> Result<Self, String> {
        let program = program.ok_or_else(|| "missing program".to_string())?;
        let mut cmd = Command::new(&program);
        cmd.args(args)
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (key, value) in &env {
            cmd.env(key, value);
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("failed to spawn {}: {e}", program.display()))?;
        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| "child stdin unavailable".to_string())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "child stdout unavailable".to_string())?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| "child stderr unavailable".to_string())?;

        let (writer_tx, writer_rx) = mpsc::channel::<String>();
        thread::spawn(move || {
            for line in writer_rx {
                if writeln!(stdin, "{line}").is_err() {
                    break;
                }
                if stdin.flush().is_err() {
                    break;
                }
            }
        });

        let alive = Arc::new(AtomicBool::new(true));
        let reader_alive = Arc::clone(&alive);
        let (event_tx, event_rx) = mpsc::channel::<AcpEvent>();
        let reader_writer_tx = writer_tx.clone();
        let reader_fs_root = fs_root.to_path_buf();
        let reader_forward = forward_client_requests;
        thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines() {
                let Ok(line) = line else { break };
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let Ok(value) = serde_json::from_str::<Value>(trimmed) else {
                    continue;
                };
                let method = value.get("method").and_then(Value::as_str).map(str::to_string);
                let id = value.get("id").and_then(Value::as_u64);
                let params = value
                    .get("params")
                    .cloned()
                    .unwrap_or(Value::Null);

                if let (Some(method_name), Some(request_id)) = (&method, id) {
                    if !reader_forward && method_name.starts_with("terminal/") {
                        let response = json!({
                            "jsonrpc": "2.0",
                            "id": request_id,
                            "error": { "code": -32601, "message": "terminal capability not advertised" },
                        });
                        if let Ok(serialized) = serde_json::to_string(&response) {
                            let _ = reader_writer_tx.send(serialized);
                        }
                        continue;
                    }
                    if !reader_forward
                        && (method_name == "fs/read_text_file"
                            || method_name == "fs/write_text_file")
                    {
                        let response = match handle_fs_disk_request(
                            &reader_fs_root,
                            method_name,
                            &params,
                        ) {
                            Ok(result) => json!({
                                "jsonrpc": "2.0",
                                "id": request_id,
                                "result": result,
                            }),
                            Err(message) => json!({
                                "jsonrpc": "2.0",
                                "id": request_id,
                                "error": { "code": -32602, "message": message },
                            }),
                        };
                        if let Ok(serialized) = serde_json::to_string(&response) {
                            let _ = reader_writer_tx.send(serialized);
                        }
                        continue;
                    }
                    let event = AcpEvent::Request {
                        id: request_id,
                        method: method_name.clone(),
                        params,
                    };
                    if event_tx.send(event).is_err() {
                        break;
                    }
                } else if let Some(response_id) = id {
                    let event = AcpEvent::Response {
                        id: response_id,
                        result: value.get("result").cloned(),
                        error: value.get("error").cloned(),
                    };
                    if event_tx.send(event).is_err() {
                        break;
                    }
                } else if let Some(method_name) = method {
                    let event = AcpEvent::Notification {
                        method: method_name,
                        params,
                    };
                    if event_tx.send(event).is_err() {
                        break;
                    }
                }
            }
            reader_alive.store(false, Ordering::SeqCst);
            let _ = event_tx.send(AcpEvent::Exited("stdout EOF".to_string()));
        });

        let stderr_tail: Arc<Mutex<VecDeque<String>>> = Arc::new(Mutex::new(VecDeque::new()));
        let stderr_store = Arc::clone(&stderr_tail);
        thread::spawn(move || {
            let reader = BufReader::new(stderr);
            for line in reader.lines() {
                let Ok(line) = line else { break };
                if let Ok(mut tail) = stderr_store.lock() {
                    tail.push_back(line);
                    while tail.len() > 100 {
                        tail.pop_front();
                    }
                }
            }
        });

        Ok(Self {
            writer_tx,
            event_rx,
            stderr_tail,
            alive,
            next_id: Arc::new(AtomicU64::new(1)),
            child: Some(child),
            forward_client_requests,
        })
    }

    fn send_json(&self, value: &Value) {
        if let Ok(serialized) = serde_json::to_string(value) {
            let _ = self.writer_tx.send(serialized);
        }
    }

    pub fn request(&self, method: &str, params: Value) -> u64 {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        self.send_json(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        }));
        id
    }

    pub fn notify(&self, method: &str, params: Value) {
        self.send_json(&json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        }));
    }

    pub fn send_initialize(&self) -> u64 {
        self.request(
            "initialize",
            json!({
                "protocolVersion": 1,
                "clientCapabilities": {
                    "fs": { "readTextFile": true, "writeTextFile": true },
                    "terminal": self.forward_client_requests,
                },
                "clientInfo": {
                    "name": "Dardcor Code",
                    "title": "Dardcor Code",
                    "version": "1.0.1",
                },
            }),
        )
    }

    pub fn send_initialized(&self) {
        self.notify("initialized", json!({}));
    }

    pub fn new_session(&self, cwd: &Path) -> u64 {
        self.request(
            "session/new",
            json!({
                "cwd": cwd.to_string_lossy(),
                "mcpServers": [],
            }),
        )
    }

    pub fn load_session(&self, session_id: &str, cwd: &Path) -> u64 {
        self.request(
            "session/load",
            json!({
                "sessionId": session_id,
                "cwd": cwd.to_string_lossy(),
                "mcpServers": [],
            }),
        )
    }

    pub fn prompt(&self, session_id: &str, text: &str) -> u64 {
        self.request(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": text }],
            }),
        )
    }

    pub fn cancel(&self, session_id: &str) {
        self.notify("session/cancel", json!({ "sessionId": session_id }));
    }

    pub fn respond(&self, id: u64, result: Value) {
        self.send_json(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": result,
        }));
    }

    pub fn respond_error(&self, id: u64, code: i64, message: &str) {
        self.send_json(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": code, "message": message },
        }));
    }

    pub fn respond_permission(&self, id: u64, option_id: Option<&str>) {
        let outcome = match option_id {
            Some(option_id) => json!({
                "outcome": "selected",
                "optionId": option_id,
            }),
            None => json!({ "outcome": "cancelled" }),
        };
        self.respond(id, json!({ "outcome": outcome }));
    }

    pub fn poll_events(&mut self) -> Vec<AcpEvent> {
        let mut out = Vec::new();
        loop {
            match self.event_rx.try_recv() {
                Ok(event) => out.push(event),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => break,
            }
        }
        out
    }

    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    pub fn stderr_tail(&self) -> Vec<String> {
        self.stderr_tail
            .lock()
            .map(|tail| tail.iter().cloned().collect())
            .unwrap_or_default()
    }

    pub fn shutdown(&mut self) {
        self.alive.store(false, Ordering::SeqCst);
        let (closed_tx, _closed_rx) = mpsc::channel::<String>();
        drop(std::mem::replace(&mut self.writer_tx, closed_tx));
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn session_id_and_models_opencode_config_options() {
        let result = json!({
            "sessionId": "sess-opencode",
            "configOptions": [
                {
                    "id": "model",
                    "type": "select",
                    "currentValue": "gpt-x",
                    "options": [
                        { "value": "gpt-x", "name": "GPT X" },
                        { "value": "gpt-y", "name": "GPT Y" },
                        { "value": "gpt-x", "name": "GPT X duplicate" },
                    ],
                },
                {
                    "id": "mode",
                    "type": "select",
                    "options": [{ "value": "plan", "name": "Plan" }],
                },
            ],
        });

        assert_eq!(session_id_from_result(&result).as_deref(), Some("sess-opencode"));
        assert_eq!(
            models_from_new_result(&result),
            vec![
                AcpModelOption { id: "gpt-x".into(), name: "GPT X".into() },
                AcpModelOption { id: "gpt-y".into(), name: "GPT Y".into() },
            ]
        );
        assert_eq!(session_id_from_result(&json!({})), None);
        assert_eq!(session_id_from_result(&json!({ "sessionId": 42 })), None);
    }

    #[test]
    fn models_agy_available_models_dedup() {
        let result = json!({
            "sessionId": "sess-agy",
            "models": {
                "availableModels": [
                    { "modelId": "gemini-a", "name": "Gemini A" },
                    { "modelId": "gemini-b", "name": "Gemini B" },
                    { "modelId": "gemini-a", "name": "Gemini A duplicate" },
                ],
                "currentModelId": "gemini-a",
            },
        });

        assert_eq!(session_id_from_result(&result).as_deref(), Some("sess-agy"));
        assert_eq!(
            models_from_new_result(&result),
            vec![
                AcpModelOption { id: "gemini-a".into(), name: "Gemini A".into() },
                AcpModelOption { id: "gemini-b".into(), name: "Gemini B".into() },
            ]
        );
        assert!(models_from_new_result(&json!({ "sessionId": "x" })).is_empty());
    }

    #[test]
    fn fs_disk_write_then_read_and_traversal_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        std::fs::create_dir_all(&root).unwrap();
        let outside = dir.path().join("secret.txt");
        std::fs::write(&outside, "outside").unwrap();

        let written = handle_fs_disk_request(
            &root,
            "fs/write_text_file",
            &json!({ "path": "nested/hello.txt", "content": "hello acp\n" }),
        )
        .unwrap();
        assert_eq!(written, json!({}));
        assert_eq!(
            std::fs::read_to_string(root.join("nested/hello.txt")).unwrap(),
            "hello acp\n"
        );

        let read = handle_fs_disk_request(
            &root,
            "fs/read_text_file",
            &json!({ "path": "nested/hello.txt" }),
        )
        .unwrap();
        assert_eq!(read, json!({ "content": "hello acp\n" }));

        // Absolute path inside the root is accepted for reads.
        let abs_inside = root.join("nested/hello.txt");
        let read_abs = handle_fs_disk_request(
            &root,
            "fs/read_text_file",
            &json!({ "path": abs_inside }),
        )
        .unwrap();
        assert_eq!(read_abs, json!({ "content": "hello acp\n" }));

        // Relative traversal must be rejected.
        assert!(handle_fs_disk_request(
            &root,
            "fs/read_text_file",
            &json!({ "path": "../secret.txt" }),
        )
        .is_err());
        assert!(handle_fs_disk_request(
            &root,
            "fs/write_text_file",
            &json!({ "path": "../evil.txt", "content": "x" }),
        )
        .is_err());
        assert!(!dir.path().join("evil.txt").exists());

        // Absolute path outside the root must be rejected for both verbs.
        let abs_outside = outside.to_string_lossy().to_string();
        assert!(handle_fs_disk_request(
            &root,
            "fs/read_text_file",
            &json!({ "path": abs_outside }),
        )
        .is_err());
        let abs_outside_new = dir.path().join("evil2.txt");
        assert!(handle_fs_disk_request(
            &root,
            "fs/write_text_file",
            &json!({ "path": abs_outside_new, "content": "x" }),
        )
        .is_err());
        assert!(!abs_outside_new.exists());
    }

    #[cfg(unix)]
    fn wait_until<F>(client: &mut AcpClientHandle, mut done: F) -> Vec<AcpEvent>
    where
        F: FnMut(&AcpEvent) -> bool,
    {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut all = Vec::new();
        while Instant::now() < deadline {
            for event in client.poll_events() {
                let finished = done(&event);
                all.push(event);
                if finished {
                    return all;
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        all
    }

    #[cfg(unix)]
    #[test]
    fn fake_agent_initialize_new_session_and_prompt() {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("fake_agent.py");
        std::fs::write(
            &script,
            r#"
import sys, json

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    try:
        req = json.loads(line)
    except Exception:
        continue
    method = req.get("method")
    req_id = req.get("id")
    if req_id is None:
        continue
    if method == "initialize":
        send({"jsonrpc": "2.0", "id": req_id, "result": {"protocolVersion": 1, "agentCapabilities": {}, "serverInfo": {"name": "fake", "version": "0"}}})
    elif method == "session/new":
        send({"jsonrpc": "2.0", "id": req_id, "result": {"sessionId": "sess-1", "models": {"availableModels": [{"modelId": "m1", "name": "Model One"}, {"modelId": "m2", "name": "Model Two"}], "currentModelId": "m1"}}})
    elif method == "session/prompt":
        send({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "sess-1", "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Hello "}}}})
        send({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "sess-1", "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "world"}}}})
        send({"jsonrpc": "2.0", "id": req_id, "result": {"stopReason": "end_turn"}})
"#,
        )
        .unwrap();

        let args = vec![script.to_string_lossy().to_string()];
        let mut client =
            AcpClientHandle::spawn_raw("python3", &args, dir.path(), dir.path()).unwrap();
        assert!(client.is_alive());

        let init_id = client.send_initialize();
        assert_eq!(init_id, 1);
        let init_events = wait_until(&mut client, |event| {
            matches!(event, AcpEvent::Response { id, .. } if *id == init_id)
        });
        let init_result = init_events.iter().find_map(|event| match event {
            AcpEvent::Response { id, result, .. } if *id == init_id => result.clone(),
            _ => None,
        });
        assert!(init_result.is_some(), "initialize response: {init_events:?}");

        client.send_initialized();
        let new_id = client.new_session(dir.path());
        let new_events = wait_until(&mut client, |event| {
            matches!(event, AcpEvent::Response { id, .. } if *id == new_id)
        });
        let new_result = new_events.iter().find_map(|event| match event {
            AcpEvent::Response { id, result, .. } if *id == new_id => result.clone(),
            _ => None,
        });
        let new_result = new_result.expect("session/new response");
        assert_eq!(session_id_from_result(&new_result).as_deref(), Some("sess-1"));
        assert_eq!(
            models_from_new_result(&new_result),
            vec![
                AcpModelOption { id: "m1".into(), name: "Model One".into() },
                AcpModelOption { id: "m2".into(), name: "Model Two".into() },
            ]
        );

        let prompt_id = client.prompt("sess-1", "hello");
        let prompt_events = wait_until(&mut client, |event| {
            matches!(event, AcpEvent::Response { id, .. } if *id == prompt_id)
        });
        let mut text = String::new();
        let mut stop_reason: Option<String> = None;
        for event in &prompt_events {
            match event {
                AcpEvent::Notification { method, params } if method == "session/update" => {
                    if params
                        .pointer("/update/content/text")
                        .and_then(Value::as_str)
                        .is_some()
                    {
                        text.push_str(params.pointer("/update/content/text").unwrap().as_str().unwrap());
                    }
                }
                AcpEvent::Response { id, result, .. } if *id == prompt_id => {
                    stop_reason = result
                        .as_ref()
                        .and_then(|r| r.get("stopReason"))
                        .and_then(Value::as_str)
                        .map(str::to_string);
                }
                _ => {}
            }
        }
        assert_eq!(text, "Hello world", "prompt events: {prompt_events:?}");
        assert_eq!(stop_reason.as_deref(), Some("end_turn"));

        client.shutdown();
        assert!(!client.is_alive());
    }

    /// End-to-end smoke against a real ACP agent binary (opencode/agy/etc).
    /// Gated by env so normal test runs stay offline:
    ///   DARDCOR_TEST_ACP_SMOKE=1 DARDCOR_TEST_ACP_BINARY=opencode \
    ///   DARDCOR_TEST_ACP_ARGS=acp cargo test -p dardcor-editor real_agent_smoke -- --nocapture
    #[test]
    fn real_agent_smoke_when_supplied() {
        if std::env::var_os("DARDCOR_TEST_ACP_SMOKE").is_none() {
            return;
        }
        let binary =
            std::env::var("DARDCOR_TEST_ACP_BINARY").unwrap_or_else(|_| "opencode".to_string());
        let args_str = std::env::var("DARDCOR_TEST_ACP_ARGS").unwrap_or_else(|_| "acp".to_string());
        let args: Vec<String> = args_str.split_whitespace().map(str::to_string).collect();
        let dir = tempfile::tempdir().unwrap();
        let mut client =
            AcpClientHandle::spawn_raw(&binary, &args, dir.path(), dir.path())
                .expect("spawn real ACP agent");

        let overall = std::time::Instant::now() + std::time::Duration::from_secs(180);
        let init_id = client.send_initialize();
        let mut init_done = false;
        while std::time::Instant::now() < overall && !init_done {
            for event in client.poll_events() {
                match event {
                    AcpEvent::Response { id, error, .. } if id == init_id => {
                        assert!(error.is_none(), "initialize error: {error:?}");
                        init_done = true;
                    }
                    AcpEvent::Exited(msg) => {
                        panic!("agent exited during initialize: {msg}; stderr: {:?}", client.stderr_tail())
                    }
                    _ => {}
                }
            }
            if !init_done {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
        assert!(init_done, "timeout on initialize; stderr: {:?}", client.stderr_tail());

        client.send_initialized();
        let new_id = client.new_session(dir.path());
        let mut session_id: Option<String> = None;
        while std::time::Instant::now() < overall && session_id.is_none() {
            for event in client.poll_events() {
                match event {
                    AcpEvent::Response { id, result, error } if id == new_id => {
                        assert!(error.is_none(), "session/new error: {error:?}");
                        let result = result.unwrap_or(Value::Null);
                        session_id = session_id_from_result(&result);
                        eprintln!(
                            "smoke models={} current={:?} configs={:?}",
                            models_from_new_result(&result).len(),
                            current_model_from_new_result(&result),
                            config_options_from_result(&result)
                                .iter()
                                .map(|o| o.id.clone())
                                .collect::<Vec<_>>()
                        );
                    }
                    AcpEvent::Exited(msg) => {
                        panic!("agent exited during session/new: {msg}; stderr: {:?}", client.stderr_tail())
                    }
                    _ => {}
                }
            }
            if session_id.is_none() {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
        let session_id = session_id.expect("timeout waiting for session/new");

        let prompt_id = client.prompt(
            &session_id,
            "Create a file named hello.txt in the current workspace containing exactly: hello from smoke. Then reply with the single word: done",
        );
        let mut collected = String::new();
        let mut stop_reason: Option<String> = None;
        while std::time::Instant::now() < overall && stop_reason.is_none() {
            for event in client.poll_events() {
                match event {
                    AcpEvent::Notification { method, ref params } if method == "session/update" => {
                        if let Some(text) = params
                            .pointer("/update/content/text")
                            .and_then(Value::as_str)
                        {
                            collected.push_str(text);
                        }
                    }
                    AcpEvent::Request { id, ref method, ref params } => {
                        if method == "session/request_permission" {
                            let chosen = params
                                .get("options")
                                .and_then(Value::as_array)
                                .and_then(|opts| {
                                    opts.iter()
                                        .find(|o| o.get("kind").and_then(Value::as_str) == Some("allow_once"))
                                        .or_else(|| {
                                            opts.iter().find(|o| {
                                                o.get("kind")
                                                    .and_then(Value::as_str)
                                                    .is_some_and(|k| k.starts_with("allow"))
                                            })
                                        })
                                        .or_else(|| opts.first())
                                })
                                .and_then(|o| o.get("optionId").and_then(Value::as_str))
                                .map(str::to_string);
                            client.respond_permission(id, chosen.as_deref());
                        } else {
                            client.respond_error(id, -32601, "not supported in smoke test");
                        }
                    }
                    AcpEvent::Response { id, result, error } if id == prompt_id => {
                        assert!(error.is_none(), "prompt error: {error:?}");
                        stop_reason = result
                            .and_then(|r| r.get("stopReason").and_then(Value::as_str).map(str::to_string));
                    }
                    AcpEvent::Exited(msg) => {
                        panic!("agent exited during prompt: {msg}; stderr: {:?}", client.stderr_tail())
                    }
                    _ => {}
                }
            }
            if stop_reason.is_none() {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
        eprintln!("smoke collected text: {collected:?} stop={stop_reason:?}");
        assert!(stop_reason.is_some(), "timeout waiting for prompt response");
        let hello = dir.path().join("hello.txt");
        let content = std::fs::read_to_string(&hello)
            .unwrap_or_else(|e| panic!("expected {} to exist: {e}", hello.display()));
        assert!(content.contains("hello from smoke"), "hello.txt content: {content:?}");
        client.shutdown();
    }
impl Drop for AcpClientHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

}
