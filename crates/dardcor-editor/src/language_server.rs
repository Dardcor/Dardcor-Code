/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use serde_json::{json, Value};
use std::{
    collections::HashMap,
    ffi::OsStr,
    io::{self, BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver, SyncSender, TryRecvError},
};
use url::Url;

pub fn position(text: &str, char_index: usize) -> Value {
    let (mut line, mut column) = (0, 0);
    for c in text.chars().take(char_index) {
        if c == '\n' {
            line += 1;
            column = 0;
        } else {
            column += c.len_utf16();
        }
    }
    json!({"line":line,"character":column})
}

pub fn offset(text: &str, pos: &Value) -> Option<usize> {
    let row = usize::try_from(pos["line"].as_u64()?).ok()?;
    let column = usize::try_from(pos["character"].as_u64()?).ok()?;
    let start = if row == 0 {
        0
    } else {
        text.match_indices('\n').nth(row - 1)?.0 + 1
    };
    let line = text[start..].split(['\r', '\n']).next()?;
    let mut units = 0;
    for (i, c) in line.char_indices() {
        if units == column {
            return Some(start + i);
        }
        units += c.len_utf16();
        if units > column {
            return None;
        }
    }
    (units == column).then_some(start + line.len())
}

fn write_message(writer: &mut impl Write, msg: &Value) -> io::Result<()> {
    let body = serde_json::to_vec(msg)?;
    write!(writer, "Content-Length: {}\r\n\r\n", body.len())?;
    writer.write_all(&body)?;
    writer.flush()
}

fn read_message(reader: &mut impl BufRead) -> io::Result<Value> {
    use std::io::Read;
    let mut length = None;
    let mut budget = 8192;
    loop {
        let mut line = String::new();
        let n = reader.by_ref().take(budget).read_line(&mut line)?;
        if n == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        budget -= n as u64;
        if budget == 0 {
            return Err(io::Error::other("Language server header exceeds 8 KiB"));
        }
        if line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("content-length") {
                length = Some(value.trim().parse::<usize>().map_err(io::Error::other)?);
            }
        }
    }
    let len = length
        .filter(|&n| n <= 16 * 1024 * 1024)
        .ok_or_else(|| io::Error::other("Invalid language server message size"))?;
    let mut body = vec![0; len];
    reader.read_exact(&mut body)?;
    Ok(serde_json::from_slice(&body)?)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceTextEdit {
    pub path: PathBuf,
    pub start_line: u32,
    pub start_character: u32,
    pub end_line: u32,
    pub end_character: u32,
    pub new_text: String,
}

fn push_text_edits(out: &mut Vec<WorkspaceTextEdit>, path: &Path, edits: &[Value]) {
    for edit in edits {
        let Some(new_text) = edit["newText"].as_str() else {
            continue;
        };
        let Some(start_line) = edit.pointer("/range/start/line").and_then(Value::as_u64) else {
            continue;
        };
        let Some(start_character) = edit
            .pointer("/range/start/character")
            .and_then(Value::as_u64)
        else {
            continue;
        };
        let Some(end_line) = edit.pointer("/range/end/line").and_then(Value::as_u64) else {
            continue;
        };
        let Some(end_character) = edit.pointer("/range/end/character").and_then(Value::as_u64)
        else {
            continue;
        };
        out.push(WorkspaceTextEdit {
            path: path.to_path_buf(),
            start_line: start_line as u32,
            start_character: start_character as u32,
            end_line: end_line as u32,
            end_character: end_character as u32,
            new_text: new_text.to_string(),
        });
    }
}

pub fn parse_workspace_edit_locations(edit: &Value) -> Vec<WorkspaceTextEdit> {
    let mut out = Vec::new();
    if let Some(changes) = edit["changes"].as_object() {
        for (uri_str, list) in changes {
            let Ok(url) = Url::parse(uri_str) else {
                continue;
            };
            let Ok(path) = url.to_file_path() else {
                continue;
            };
            if let Some(edits) = list.as_array() {
                push_text_edits(&mut out, &path, edits);
            }
        }
    }
    if let Some(doc_changes) = edit["documentChanges"].as_array() {
        for change in doc_changes {
            let Some(path) = path_of(&change["textDocument"]["uri"]) else {
                continue;
            };
            if let Some(edits) = change["edits"].as_array() {
                push_text_edits(&mut out, &path, edits);
            }
        }
    }
    out
}

pub enum Reply {
    Status(String),
    Information {
        path: PathBuf,
        text: String,
    },
    Location {
        source: PathBuf,
        target: PathBuf,
        pos: Value,
    },
}

pub struct LanguageServer {
    child: Option<Child>,
    requests: SyncSender<Value>,
    messages: Receiver<io::Result<Value>>,
    pub ready: bool,
    next_id: u64,
    pending: HashMap<u64, (String, PathBuf)>,
    document: Option<(String, Value)>,
    version: i32,
    incremental: bool,
    root: Value,
    last_workspace_edits: Vec<WorkspaceTextEdit>,
}

impl LanguageServer {
    pub fn start(
        executable: &OsStr,
        root: &Path,
        ctx: eframe::egui::Context,
    ) -> Result<Self, String> {
        let uri = Url::from_directory_path(root).map_err(|_| "Invalid workspace directory")?;
        let root = json!({"uri":uri.as_str(),"name":root.file_name().unwrap_or_default().to_string_lossy()});
        let mut cmd = Command::new(executable);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        let mut child = cmd
            .current_dir(uri.to_file_path().map_err(|_| "Invalid root URI")?)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        let mut stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (requests, rx) = mpsc::sync_channel(8);
        std::thread::spawn(move || {
            while let Ok(msg) = rx.recv() {
                if write_message(&mut stdin, &msg).is_err() {
                    break;
                }
            }
        });
        let (tx, messages) = mpsc::sync_channel(32);
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let message = read_message(&mut reader);
                let failed = message.is_err();
                if tx.send(message).is_err() {
                    break;
                }
                ctx.request_repaint();
                if failed {
                    break;
                }
            }
        });
        let server = Self {
            child: Some(child),
            requests,
            messages,
            ready: false,
            next_id: 2,
            pending: HashMap::new(),
            document: None,
            version: 0,
            incremental: false,
            root,
            last_workspace_edits: Vec::new(),
        };
        server.send(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
            "processId":std::process::id(),"rootUri":uri.as_str(),"workspaceFolders":[server.root],
            "capabilities":{"general":{"positionEncodings":["utf-16"]},"textDocument":{"hover":{"contentFormat":["plaintext","markdown"]},"publishDiagnostics":{"versionSupport":true}}}}}))?;
        Ok(server)
    }
    #[cfg(test)]
    pub(crate) fn from_test_channels(
        requests: SyncSender<Value>,
        messages: Receiver<io::Result<Value>>,
    ) -> Self {
        Self {
            child: None,
            requests,
            messages,
            ready: true,
            next_id: 2,
            pending: HashMap::new(),
            document: None,
            version: 0,
            incremental: false,
            root: json!({}),
            last_workspace_edits: Vec::new(),
        }
    }

    #[allow(dead_code)]
    pub fn take_workspace_edits(&mut self) -> Vec<WorkspaceTextEdit> {
        std::mem::take(&mut self.last_workspace_edits)
    }

    #[allow(dead_code)]
    pub fn rename_symbol_request(
        &mut self,
        path: &Path,
        line: u32,
        col: u32,
        new_name: &str,
    ) -> Result<(), String> {
        if !self.ready {
            return Err("Language server is starting".into());
        }
        if !self.pending.is_empty() {
            return Err("A language server request is running".into());
        }
        let uri = Url::from_file_path(path)
            .map_err(|_| "Invalid file path")?
            .to_string();
        let id = self.next_id;
        self.next_id += 1;
        self.send(json!({
            "jsonrpc": "2.0",
            "method": "textDocument/rename",
            "id": id,
            "params": {
                "textDocument": { "uri": uri },
                "position": { "line": line, "character": col },
                "newName": new_name
            }
        }))?;
        self.pending
            .insert(id, ("textDocument/rename".into(), path.into()));
        Ok(())
    }

    fn send(&self, msg: Value) -> Result<(), String> {
        self.requests
            .try_send(msg)
            .map_err(|e| format!("Language server queue: {e}"))
    }

    pub fn sync_document(
        &mut self,
        path: &Path,
        language: &str,
        text: &str,
    ) -> Result<String, String> {
        if !self.ready {
            return Err("Language server is starting".into());
        }
        if !self.pending.is_empty() {
            return Err("A language server request is running".into());
        }
        let uri = Url::from_file_path(path)
            .map_err(|_| "Invalid file path")?
            .to_string();
        self.version = self.version.wrapping_add(1);
        if let Some((old_uri, _)) = &self.document {
            if old_uri != &uri {
                self.send(json!({"jsonrpc":"2.0","method":"textDocument/didClose","params":{"textDocument":{"uri":old_uri}}}))?;
                self.document = None;
            }
        }
        if let Some((_, end)) = &self.document {
            let change = if self.incremental {
                json!({"range":{"start":{"line":0,"character":0},"end":end},"text":text})
            } else {
                json!({"text":text})
            };
            self.send(json!({"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":uri,"version":self.version},"contentChanges":[change]}}))?;
        } else {
            self.send(json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":self.version,"languageId":language,"text":text}}}))?;
        }
        self.document = Some((uri.clone(), position(text, usize::MAX)));
        Ok(uri)
    }

    pub fn query(
        &mut self,
        path: &Path,
        language: &str,
        text: &str,
        cursor: usize,
        method: &str,
    ) -> Result<(), String> {
        let uri = self.sync_document(path, language, text)?;
        let id = self.next_id;
        self.next_id += 1;
        self.send(json!({"jsonrpc":"2.0","method":method,"id":id,"params":{"textDocument":{"uri":uri},"position":position(text,cursor)}}))?;
        self.pending.insert(id, (method.into(), path.into()));
        Ok(())
    }

    pub fn poll(&mut self) -> Result<Vec<Reply>, String> {
        let mut events = Vec::new();
        for _ in 0..32 {
            let msg = match self.messages.try_recv() {
                Ok(msg) => msg.map_err(|e| e.to_string())?,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Err("Language server exited".into()),
            };
            if let Some(method) = msg["method"].as_str() {
                if let Some(id) = msg.get("id") {
                    let answer = match method {
                        "workspace/configuration" => {
                            json!({"result":vec![Value::Null;msg["params"]["items"].as_array().map_or(0,Vec::len)]})
                        }
                        "workspace/workspaceFolders" => json!({"result":[self.root]}),
                        "window/workDoneProgress/create"
                        | "client/registerCapability"
                        | "client/unregisterCapability" => json!({"result":null}),
                        _ => {
                            json!({"error":{"code":-32601,"message":"Unsupported client request"}})
                        }
                    };
                    let mut response = answer;
                    response["id"] = id.clone();
                    response["jsonrpc"] = json!("2.0");
                    self.send(response)?;
                } else if method == "textDocument/publishDiagnostics" {
                    let p = &msg["params"];
                    if p.get("version")
                        .and_then(Value::as_i64)
                        .is_some_and(|v| v != i64::from(self.version))
                    {
                        continue;
                    }
                    if let (Some(path), Some(items)) =
                        (path_of(&p["uri"]), p["diagnostics"].as_array())
                    {
                        if !items.is_empty() {
                            let lines = items
                                .iter()
                                .take(100)
                                .map(|e| {
                                    format!(
                                        "Line {}: {}",
                                        e["range"]["start"]["line"].as_u64().unwrap_or(0) + 1,
                                        e["message"].as_str().unwrap_or("")
                                    )
                                })
                                .collect::<Vec<_>>()
                                .join("\n");
                            events.push(Reply::Information { path, text: lines });
                        }
                    }
                }
                continue;
            }
            let Some(id) = msg["id"].as_u64() else {
                continue;
            };
            if id == 1 {
                if let Some(error) = msg.get("error") {
                    return Err(error.to_string());
                }
                let caps = &msg["result"]["capabilities"];
                if caps["positionEncoding"]
                    .as_str()
                    .is_some_and(|s| s != "utf-16")
                {
                    return Err("Language server selected an unsupported position encoding".into());
                }
                let sync = &caps["textDocumentSync"];
                self.incremental = sync.as_i64().or(sync["change"].as_i64()) == Some(2);
                self.send(json!({"jsonrpc":"2.0","method":"initialized","params":{}}))?;
                self.ready = true;
                events.push(Reply::Status("Language server ready".into()));
                continue;
            }
            let Some((method, path)) = self.pending.remove(&id) else {
                continue;
            };
            let result = &msg["result"];
            let text = if let Some(error) = msg.get("error") {
                error["message"]
                    .as_str()
                    .unwrap_or("Language server error")
                    .to_owned()
            } else if matches!(
                method.as_str(),
                "textDocument/definition"
                    | "textDocument/declaration"
                    | "textDocument/typeDefinition"
                    | "textDocument/implementation"
            ) {
                let location = result.as_array().and_then(|a| a.first()).unwrap_or(result);
                if let Some(target) =
                    path_of(&location["uri"]).or_else(|| path_of(&location["targetUri"]))
                {
                    let pos = location
                        .pointer("/range/start")
                        .or_else(|| location.pointer("/targetSelectionRange/start"))
                        .cloned()
                        .unwrap_or(Value::Null);
                    events.push(Reply::Location {
                        source: path,
                        target,
                        pos,
                    });
                    continue;
                }
                match method.as_str() {
                    "textDocument/declaration" => "No declaration found".into(),
                    "textDocument/typeDefinition" => "No type definition found".into(),
                    "textDocument/implementation" => "No implementation found".into(),
                    _ => "No definition found".into(),
                }
            } else if method == "textDocument/references" {
                let lines = result
                    .as_array()
                    .map(|items| {
                        items
                            .iter()
                            .take(200)
                            .filter_map(|loc| {
                                let target =
                                    path_of(&loc["uri"]).or_else(|| path_of(&loc["targetUri"]))?;
                                let start = loc
                                    .pointer("/range/start")
                                    .or_else(|| loc.pointer("/targetSelectionRange/start"))?;
                                let line = start["line"].as_u64().unwrap_or(0) + 1;
                                let col = start["character"].as_u64().unwrap_or(0) + 1;
                                Some(format!("{}:{line}:{col}", target.display()))
                            })
                            .collect::<Vec<_>>()
                            .join("\n")
                    })
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "No references found".into());
                lines
            } else if method == "textDocument/rename" {
                let edits = parse_workspace_edit_locations(result);
                let mut expected = 0;
                let mut unsupported = false;
                if let Some(changes) = result["changes"].as_object() {
                    for list in changes.values() {
                        if let Some(items) = list.as_array() {
                            expected += items.len();
                        } else {
                            unsupported = true;
                        }
                    }
                }
                if let Some(changes) = result["documentChanges"].as_array() {
                    for change in changes {
                        if let Some(items) = change["edits"].as_array() {
                            expected += items.len();
                        } else {
                            unsupported = true;
                        }
                    }
                }
                if unsupported || expected != edits.len() {
                    "Rename requires unsupported workspace operations".into()
                } else if edits.is_empty() {
                    "No rename edits returned".into()
                } else {
                    let count = edits.len();
                    self.last_workspace_edits = edits;
                    format!("Received {count} rename edit(s)")
                }
            } else if method == "textDocument/completion" {
                let items = result.as_array().or_else(|| result["items"].as_array());
                items
                    .map(|items| {
                        items
                            .iter()
                            .take(100)
                            .filter_map(|i| i["label"].as_str())
                            .collect::<Vec<_>>()
                            .join("\n")
                    })
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "No completions".into())
            } else {
                fn render(v: &Value) -> String {
                    if let Some(a) = v.as_array() {
                        a.iter().map(render).collect::<Vec<_>>().join("\n")
                    } else {
                        v.as_str()
                            .or_else(|| v["value"].as_str())
                            .unwrap_or("")
                            .into()
                    }
                }
                let text = render(&result["contents"]);
                if text.is_empty() {
                    "No hover information".into()
                } else {
                    text
                }
            };
            events.push(Reply::Information { path, text });
        }
        Ok(events)
    }
}

fn path_of(value: &Value) -> Option<PathBuf> {
    Url::parse(value.as_str()?).ok()?.to_file_path().ok()
}

impl Drop for LanguageServer {
    fn drop(&mut self) {
        if let Some(child) = self.child.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn queries_real_language_server_when_supplied() {
        let Some(executable) = std::env::var_os("DARDCOR_TEST_LANGUAGE_SERVER") else {
            return;
        };
        let root = tempfile::tempdir().unwrap();
        let root_path = root.path().canonicalize().unwrap();
        std::fs::create_dir(root_path.join("src")).unwrap();
        std::fs::write(
            root_path.join("Cargo.toml"),
            "[package]\nname=\"editor_probe\"\nversion=\"0.1.0\"\nedition=\"2021\"\n",
        )
        .unwrap();
        let path = root_path.join("src/main.rs");
        let code = "fn answer() -> i32 { 42 }\nfn main() { let _ = answer(); }\n";
        std::fs::write(&path, code).unwrap();
        let mut server =
            LanguageServer::start(&executable, &root_path, Default::default()).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(45);
        let mut last = String::new();
        while std::time::Instant::now() < deadline {
            for event in server.poll().unwrap() {
                if let Reply::Location { target, pos, .. } = event {
                    assert_eq!(target.canonicalize().unwrap(), path);
                    assert_eq!(pos["line"], 0);
                    return;
                }
                if let Reply::Information { text, .. } = event {
                    last = text;
                }
            }
            if server.ready && server.pending.is_empty() {
                server
                    .query(
                        &path,
                        "rust",
                        code,
                        code.rfind("answer").unwrap() + 1,
                        "textDocument/definition",
                    )
                    .unwrap();
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        panic!("No definition received: {last}");
    }

    #[test]
    fn utf16_positions_account_for_non_bmp_and_crlf() {
        let text = "a😀b\r\n字z";
        assert_eq!(position(text, 2), json!({"line":0,"character":3}));
        assert_eq!(offset(text, &json!({"line":1,"character":1})), Some(11));
        assert_eq!(offset(text, &json!({"line":0,"character":2})), None);
    }

    #[test]
    fn framed_multibyte_messages_round_trip() {
        let msg = json!({"jsonrpc":"2.0","id":8,"result":"測試"});
        let mut bytes = Vec::new();
        write_message(&mut bytes, &msg).unwrap();
        assert_eq!(read_message(&mut bytes.as_slice()).unwrap(), msg);
    }

    #[test]
    fn parses_workspace_edit_changes_and_document_changes() {
        let root = std::env::temp_dir().join("dardcor_lsp_edit_test");
        let file_a = root.join("a.rs");
        let file_b = root.join("b.rs");
        let uri_a = Url::from_file_path(&file_a).unwrap().to_string();
        let uri_b = Url::from_file_path(&file_b).unwrap().to_string();
        let edit = json!({
            "changes": {
                uri_a.clone(): [
                    {"range":{"start":{"line":1,"character":4},"end":{"line":1,"character":7}},"newText":"bar"}
                ]
            },
            "documentChanges": [
                {"kind":"create","uri":uri_b.clone()},
                {
                    "textDocument": {"uri": uri_b.clone(), "version": 1},
                    "edits": [
                        {"range":{"start":{"line":3,"character":0},"end":{"line":3,"character":3}},"newText":"baz"}
                    ]
                }
            ]
        });
        let edits = parse_workspace_edit_locations(&edit);
        assert_eq!(edits.len(), 2);
        assert_eq!(edits[0].path, file_a);
        assert_eq!(edits[0].start_line, 1);
        assert_eq!(edits[0].start_character, 4);
        assert_eq!(edits[0].end_line, 1);
        assert_eq!(edits[0].end_character, 7);
        assert_eq!(edits[0].new_text, "bar");
        assert_eq!(edits[1].path, file_b);
        assert_eq!(edits[1].start_line, 3);
        assert_eq!(edits[1].new_text, "baz");
    }

    #[test]
    fn poll_handles_navigation_references_hover_completion_and_rename() {
        let (req_tx, req_rx) = mpsc::sync_channel(16);
        let (msg_tx, msg_rx) = mpsc::sync_channel(16);
        let mut server = LanguageServer::from_test_channels(req_tx, msg_rx);
        let root = std::env::temp_dir().join("dardcor_lsp_poll_test");
        let src = root.join("main.rs");
        let target = root.join("lib.rs");
        let target_uri = Url::from_file_path(&target).unwrap().to_string();

        for method in [
            "textDocument/definition",
            "textDocument/declaration",
            "textDocument/typeDefinition",
            "textDocument/implementation",
        ] {
            server.pending.insert(10, (method.into(), src.clone()));
            msg_tx
                .send(Ok(json!({
                    "jsonrpc": "2.0",
                    "id": 10,
                    "result": [{"uri": target_uri, "range": {"start": {"line": 5, "character": 2}, "end": {"line": 5, "character": 6}}}]
                })))
                .unwrap();
            let replies = server.poll().unwrap();
            assert_eq!(replies.len(), 1);
            match &replies[0] {
                Reply::Location {
                    source,
                    target: t,
                    pos,
                } => {
                    assert_eq!(source, &src);
                    assert_eq!(t, &target);
                    assert_eq!(pos["line"], 5);
                }
                _ => panic!("expected Location reply for {method}"),
            }
        }

        server
            .pending
            .insert(11, ("textDocument/references".into(), src.clone()));
        msg_tx
            .send(Ok(json!({
                "jsonrpc": "2.0",
                "id": 11,
                "result": [
                    {"uri": target_uri, "range": {"start": {"line": 2, "character": 4}, "end": {"line": 2, "character": 8}}},
                    {"uri": target_uri, "range": {"start": {"line": 9, "character": 1}, "end": {"line": 9, "character": 5}}}
                ]
            })))
            .unwrap();
        let ref_replies = server.poll().unwrap();
        assert_eq!(ref_replies.len(), 1);
        match &ref_replies[0] {
            Reply::Information { text, .. } => {
                assert!(text.contains(":3:5"));
                assert!(text.contains(":10:2"));
            }
            _ => panic!("expected Information reply for references"),
        }

        server
            .rename_symbol_request(&src, 4, 8, "renamed_sym")
            .unwrap();
        let sent = req_rx.recv().unwrap();
        assert_eq!(sent["method"], "textDocument/rename");
        assert_eq!(sent["params"]["newName"], "renamed_sym");
        assert_eq!(sent["params"]["position"]["line"], 4);
        assert_eq!(sent["params"]["position"]["character"], 8);
        let req_id = sent["id"].as_u64().unwrap();
        msg_tx
            .send(Ok(json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {
                    "changes": {
                        target_uri: [
                            {"range":{"start":{"line":4,"character":8},"end":{"line":4,"character":11}},"newText":"renamed_sym"}
                        ]
                    }
                }
            })))
            .unwrap();
        let rename_replies = server.poll().unwrap();
        assert_eq!(rename_replies.len(), 1);
        let edits = server.take_workspace_edits();
        assert_eq!(edits.len(), 1);
        assert_eq!(edits[0].new_text, "renamed_sym");
    }
}
