//! Debug Adapter Protocol client. The UI owns the session and polls messages without blocking.
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashMap},
    io::{self, BufRead, BufReader, Read, Write},
    net::TcpStream,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::Duration,
};
pub type Breakpoints = BTreeMap<PathBuf, Vec<(usize, Option<String>)>>;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Starting,
    Running,
    Paused,
    Stopping,
    Ended,
}
#[derive(Debug)]
pub enum Event {
    Output(String),
    Error(String),
    Stack(Vec<Value>),
    Variables(Vec<Value>),
    Watch(String, String),
    Clear,
}
fn read_packet(input: &mut impl BufRead) -> io::Result<Value> {
    let mut size = None;
    loop {
        let mut line = String::new();
        if input.by_ref().take(8192).read_line(&mut line)? == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        if !line.ends_with('\n') {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if line.trim().is_empty() {
            break;
        }
        if let Some((name, n)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("Content-Length") {
                size = n.trim().parse::<usize>().ok()
            }
        }
    }
    let mut data = vec![
        0;
        size.filter(|&n| n <= 32 * 1024 * 1024)
            .ok_or(io::ErrorKind::InvalidData)?
    ];
    input.read_exact(&mut data)?;
    Ok(serde_json::from_slice(&data)?)
}
fn write_packet(out: &mut impl Write, msg: &Value) -> io::Result<()> {
    let data = serde_json::to_vec(msg)?;
    write!(out, "Content-Length: {}\r\n\r\n", data.len())?;
    out.write_all(&data)?;
    out.flush()
}
pub struct Session {
    child: Option<Child>,
    socket: Option<TcpStream>,
    tx: mpsc::Sender<Value>,
    rx: mpsc::Receiver<Result<Value, String>>,
    seq: u64,
    pending: HashMap<u64, (String, Value, u64)>,
    config: Value,
    points: Breakpoints,
    watches: Vec<String>,
    frame: Option<i64>,
    thread: Option<i64>,
    state: State,
    epoch: u64,
    initialized: bool,
    configuration_done: bool,
    configured: bool,
}
impl Session {
    pub fn start(mut config: Value, no_debug: bool) -> Result<Self, String> {
        let kind = config["type"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or("Missing launch type")?
            .to_owned();
        if !matches!(config["request"].as_str(), Some("launch" | "attach")) {
            return Err("Expected launch or attach".into());
        }
        config["noDebug"] = json!(no_debug);
        let (tx, out) = mpsc::channel::<Value>();
        let (incoming, rx) = mpsc::channel();
        let mut child = None;
        let mut socket = None;
        let (reader, writer): (Box<dyn Read + Send>, Box<dyn Write + Send>) =
            if let Some(port) = config.get("debugServer") {
                let port = port
                    .as_u64()
                    .and_then(|n| u16::try_from(n).ok())
                    .filter(|n| *n > 0)
                    .ok_or("Invalid debugServer port")?;
                let stream = TcpStream::connect_timeout(
                    &([127, 0, 0, 1], port).into(),
                    Duration::from_millis(250),
                )
                .map_err(|e| e.to_string())?;
                socket = Some(stream.try_clone().map_err(|e| e.to_string())?);
                (
                    Box::new(stream.try_clone().map_err(|e| e.to_string())?),
                    Box::new(stream),
                )
            } else {
                let var = format!(
                    "DARDCOR_DAP_{}",
                    kind.to_ascii_uppercase().replace('-', "_")
                );
                let adapter = std::env::var_os(&var).ok_or_else(|| {
                    format!("No debug adapter for {kind}. Set {var} or configure debugServer.")
                })?;
                let mut cmd = Command::new(adapter);
                if let Ok(args) = std::env::var(format!("{var}_ARGS")) {
                    let args: Vec<String> = serde_json::from_str(&args)
                        .map_err(|e| format!("Invalid {var}_ARGS: {e}"))?;
                    cmd.args(args);
                }
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    cmd.creation_flags(0x08000000);
                }
                let mut proc = cmd
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .spawn()
                    .map_err(|e| e.to_string())?;
                let pipes = (
                    Box::new(proc.stdout.take().unwrap()) as Box<dyn Read + Send>,
                    Box::new(proc.stdin.take().unwrap()) as Box<dyn Write + Send>,
                );
                child = Some(proc);
                pipes
            };
        let err = incoming.clone();
        thread::spawn(move || {
            let mut reader = BufReader::new(reader);
            loop {
                let packet = read_packet(&mut reader).map_err(|e| e.to_string());
                let end = packet.is_err();
                if incoming.send(packet).is_err() || end {
                    break;
                }
            }
        });
        thread::spawn(move || {
            let mut writer = writer;
            for msg in out {
                if let Err(e) = write_packet(&mut writer, &msg) {
                    let _ = err.send(Err(e.to_string()));
                    break;
                }
            }
        });
        let mut s = Self {
            child,
            socket,
            tx,
            rx,
            seq: 0,
            pending: HashMap::new(),
            config,
            points: Breakpoints::new(),
            watches: vec![],
            frame: None,
            thread: None,
            state: State::Starting,
            epoch: 0,
            initialized: false,
            configuration_done: false,
            configured: false,
        };
        s.request("initialize",json!({"adapterID":kind,"clientID":"dardcor-code","pathFormat":"path","linesStartAt1":true,"columnsStartAt1":true,"supportsVariableType":true,"supportsRunInTerminalRequest":false}));
        Ok(s)
    }
    pub fn state(&self) -> State {
        self.state
    }
    fn request(&mut self, cmd: &str, args: Value) {
        self.seq += 1;
        self.pending
            .insert(self.seq, (cmd.into(), args.clone(), self.epoch));
        let _ = self
            .tx
            .send(json!({"seq":self.seq,"type":"request","command":cmd,"arguments":args}));
    }
    pub fn control(&mut self, cmd: &str) -> Result<(), String> {
        match cmd {
            "disconnect" => {
                self.state = State::Stopping;
                self.request(
                    cmd,
                    json!({"terminateDebuggee":self.config["request"]=="launch"}),
                );
                return Ok(());
            }
            "pause" if self.state == State::Running => {}
            "continue" | "next" | "stepIn" | "stepOut" if self.state == State::Paused => {}
            _ => return Err(format!("Cannot {cmd} while {:?}", self.state)),
        }
        if let Some(id) = self.thread {
            self.request(cmd, json!({"threadId":id}));
        } else if cmd == "pause" {
            self.request("threads", json!({"dardcorPause":true}));
        } else {
            return Err("Debugger has no active thread".into());
        }
        Ok(())
    }
    pub fn sync(&mut self, points: Breakpoints, watches: Vec<String>) {
        if self.watches != watches {
            self.watches = watches;
            self.evaluate();
        }
        if !self.initialized || self.points == points {
            return;
        }
        let old = std::mem::replace(&mut self.points, points);
        for file in old
            .keys()
            .chain(self.points.keys().filter(|k| !old.contains_key(*k)))
            .cloned()
            .collect::<Vec<_>>()
        {
            if old.get(&file) == self.points.get(&file) {
                continue;
            }
            let bps: Vec<_> = self
                .points
                .get(&file)
                .into_iter()
                .flatten()
                .map(|(line, condition)| {
                    let mut bp = json!({"line":line});
                    if let Some(c) = condition {
                        bp["condition"] = json!(c)
                    }
                    bp
                })
                .collect();
            self.request(
                "setBreakpoints",
                json!({"source":{"path":file},"breakpoints":bps}),
            );
        }
    }
    fn evaluate(&mut self) {
        if let Some(id) = self.frame {
            for expr in self.watches.clone() {
                self.request(
                    "evaluate",
                    json!({"frameId":id,"expression":expr,"context":"watch"}),
                )
            }
        }
    }
    fn resume(&mut self, events: &mut Vec<Event>) {
        self.state = State::Running;
        self.epoch += 1;
        self.frame = None;
        events.push(Event::Clear)
    }
    pub fn poll(&mut self, points: Breakpoints, watches: Vec<String>) -> Vec<Event> {
        let mut events = vec![];
        for _ in 0..128 {
            let msg = match self.rx.try_recv() {
                Ok(Ok(v)) => v,
                Ok(Err(e)) => {
                    if !matches!(self.state, State::Stopping | State::Ended) {
                        events.push(Event::Error(e))
                    }
                    self.state = State::Ended;
                    break;
                }
                Err(_) => break,
            };
            let body = &msg["body"];
            match msg["type"].as_str() {
                Some("event") => match msg["event"].as_str() {
                    Some("initialized") => {
                        self.initialized = true;
                    }
                    Some("terminated" | "exited") => {
                        self.state = State::Ended;
                        break;
                    }
                    Some("continued") => self.resume(&mut events),
                    Some("output") => events.push(Event::Output(
                        body["output"].as_str().unwrap_or_default().into(),
                    )),
                    Some("stopped") => {
                        self.state = State::Paused;
                        self.epoch += 1;
                        self.frame = None;
                        events.push(Event::Clear);
                        self.thread = body["threadId"].as_i64();
                        if let Some(id) = self.thread {
                            self.request("stackTrace", json!({"threadId":id}))
                        } else {
                            self.request("threads", json!({}))
                        }
                    }
                    _ => {}
                },
                Some("response") => {
                    let Some((cmd, args, epoch)) = msg["request_seq"]
                        .as_u64()
                        .and_then(|id| self.pending.remove(&id))
                    else {
                        continue;
                    };
                    if msg["success"] != true {
                        events.push(Event::Error(format!(
                            "{}: {}",
                            cmd,
                            msg["message"].as_str().unwrap_or("request failed")
                        )));
                        if matches!(
                            cmd.as_str(),
                            "initialize" | "launch" | "attach" | "disconnect" | "configurationDone"
                        ) {
                            self.state = State::Ended;
                            break;
                        }
                        continue;
                    }
                    match cmd.as_str() {
                        "initialize" => {
                            self.configuration_done =
                                body["supportsConfigurationDoneRequest"] == true;
                            let cfg = self.config.clone();
                            self.request(cfg["request"].as_str().unwrap(), cfg.clone());
                        }
                        "launch" | "attach" if self.state == State::Starting => {
                            self.state = State::Running
                        }
                        "disconnect" => {
                            self.state = State::Ended;
                            break;
                        }
                        "setBreakpoints" => {
                            if let Some(list) = body["breakpoints"].as_array() {
                                for bp in list {
                                    if bp["verified"] == false {
                                        events.push(Event::Error(
                                            bp["message"]
                                                .as_str()
                                                .unwrap_or("Breakpoint not verified")
                                                .into(),
                                        ))
                                    }
                                }
                            }
                        }
                        _ if self.epoch != epoch => {}
                        "continue" | "next" | "stepIn" | "stepOut" => self.resume(&mut events),
                        "threads" => {
                            if let Some(id) = body["threads"][0]["id"].as_i64() {
                                self.thread = Some(id);
                                self.request(
                                    if args["dardcorPause"] == true {
                                        "pause"
                                    } else {
                                        "stackTrace"
                                    },
                                    json!({"threadId":id}),
                                );
                            }
                        }
                        "stackTrace" => {
                            if let Some(frames) = body["stackFrames"].as_array() {
                                events.push(Event::Stack(frames.clone()));
                                self.frame = frames.first().and_then(|f| f["id"].as_i64());
                                if let Some(id) = self.frame {
                                    self.request("scopes", json!({"frameId":id}));
                                    self.evaluate()
                                }
                            }
                        }
                        "scopes" => {
                            if let Some(scopes) = body["scopes"].as_array() {
                                for scope in scopes {
                                    if scope["expensive"] != true {
                                        self.request("variables",json!({"variablesReference":scope["variablesReference"]}))
                                    }
                                }
                            }
                        }
                        "variables" => {
                            if let Some(vars) = body["variables"].as_array() {
                                events.push(Event::Variables(vars.clone()))
                            }
                        }
                        "evaluate" => events.push(Event::Watch(
                            args["expression"].as_str().unwrap_or_default().into(),
                            body["result"].as_str().unwrap_or_default().into(),
                        )),
                        _ => {}
                    }
                }
                Some("request") => {
                    self.seq += 1;
                    let _=self.tx.send(json!({"type":"response","request_seq":msg["seq"],"command":msg["command"],"success":false,"seq":self.seq,"message":"Unsupported client request"}));
                }
                _ => {}
            }
        }
        if self.initialized && !matches!(self.state, State::Ended | State::Stopping) {
            self.sync(points, watches);
            if !self.configured && !self.pending.values().any(|(c, _, _)| c == "setBreakpoints") {
                self.configured = true;
                if self.configuration_done {
                    self.request("configurationDone", json!({}));
                }
            }
        }
        events
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        if let Some(sock) = &self.socket {
            let _ = sock.shutdown(std::net::Shutdown::Both);
        }
        if let Some(child) = &mut self.child {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{net::TcpListener, time::Instant};
    #[test]
    fn framing_counts_bytes_and_rejects_missing_or_huge_payloads() {
        let v = json!({"output":"🐞 café"});
        let mut buf = vec![];
        write_packet(&mut buf, &v).unwrap();
        assert_eq!(read_packet(&mut &buf[..]).unwrap(), v);
        for bad in [
            "\r\n",
            "Content-Length: 10000000000\r\n\r\n",
            "Content-Length: 4\r\n\r\n{}",
        ] {
            assert!(read_packet(&mut bad.as_bytes()).is_err());
        }
    }
    #[test]
    fn adapter_session() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let worker = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut stepping = false;
            for cmd in [
                "initialize",
                "launch",
                "setBreakpoints",
                "configurationDone",
                "stackTrace",
                "scopes",
                "evaluate",
                "variables",
                "next",
                "stackTrace",
                "disconnect",
            ] {
                let req = read_packet(&mut reader).unwrap();
                assert_eq!(req["command"], cmd);
                let body = match cmd {
                    "initialize" => json!({"supportsConfigurationDoneRequest":true}),
                    "launch" => {
                        assert_eq!(req["arguments"]["noDebug"], false);
                        json!({})
                    }
                    "setBreakpoints" => {
                        assert_eq!(
                            req["arguments"]["breakpoints"][0],
                            json!({"line":7,"condition":"i > 0"})
                        );
                        json!({})
                    }
                    "stackTrace" if stepping => continue,
                    "stackTrace" => {
                        assert_eq!(req["arguments"]["threadId"], 11);
                        json!({"stackFrames":[{"id":22,"line":7}]})
                    }
                    "scopes" => json!({"scopes":[{"variablesReference":33}]}),
                    "variables" => json!({"variables":[{"name":"i","value":"2"}]}),
                    "evaluate" => json!({"result":"4"}),
                    "next" => {
                        stepping = true;
                        assert_eq!(req["arguments"]["threadId"], 11);
                        json!({})
                    }
                    _ => json!({}),
                };
                write_packet(
                    &mut stream,
                    &json!({"type":"response","request_seq":req["seq"],"success":true,"body":body}),
                )
                .unwrap();
                if cmd == "launch" {
                    write_packet(&mut stream, &json!({"type":"event","event":"initialized"}))
                        .unwrap();
                }
                if cmd == "configurationDone" || cmd == "next" {
                    write_packet(
                        &mut stream,
                        &json!({"type":"event","event":"stopped","body":{"threadId":11}}),
                    )
                    .unwrap();
                }
            }
        });
        let mut session = Session::start(
            json!({"debugServer":port,"type":"probe","request":"launch"}),
            false,
        )
        .unwrap();
        assert!(session.control("next").is_err());
        let points =
            Breakpoints::from([(PathBuf::from("main.rs"), vec![(7, Some("i > 0".into()))])]);
        let start = Instant::now();
        let mut stepped = false;
        let mut watch = false;
        while session.state() != State::Ended {
            assert!(start.elapsed() < Duration::from_secs(6));
            for event in session.poll(points.clone(), vec!["i*2".into()]) {
                match event {
                    Event::Error(e) => panic!("{e}"),
                    Event::Watch(expr, v) => {
                        assert_eq!((expr.as_str(), v.as_str()), ("i*2", "4"));
                        watch = true;
                    }
                    Event::Variables(v) => {
                        assert_eq!(v[0]["value"], "2");
                        session.control("next").unwrap();
                        stepped = true;
                    }
                    _ => {}
                }
            }
            if stepped
                && session.state() == State::Paused
                && session
                    .pending
                    .values()
                    .any(|(cmd, _, _)| cmd == "stackTrace")
            {
                session.control("disconnect").unwrap();
            }
            thread::sleep(Duration::from_millis(2));
        }
        worker.join().unwrap();
        assert!(watch && stepped);
    }
}
