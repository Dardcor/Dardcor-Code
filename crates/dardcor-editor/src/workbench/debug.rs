use super::*;
use crate::debug_panel::{load_launch_configs, DebugVariable, StackFrame};
use dardcor_debug::{Breakpoints, Event, Session, State};

fn expand(v: &mut serde_json::Value, root: &str, file: Option<&str>) {
    match v {
        serde_json::Value::String(s) => {
            *s = s.replace("${workspaceFolder}", root);
            if let Some(f) = file {
                *s = s.replace("${file}", f);
            }
        }
        serde_json::Value::Array(a) => {
            for item in a {
                expand(item, root, file)
            }
        }
        serde_json::Value::Object(m) => {
            for val in m.values_mut() {
                expand(val, root, file)
            }
        }
        _ => {}
    }
}

impl Workbench {
    pub(super) fn debug_action(&mut self, action: DebugParityAction) {
        if let Err(error) = self.try_debug_action(action) {
            self.status = error.clone();
            self.debug_console_log.push(error.clone());
            self.push_notification(NotificationLevel::Warning, &error);
        }
    }
    fn try_debug_action(&mut self, action: DebugParityAction) -> Result<(), String> {
        use DebugParityAction::*;
        match action {
            Start | Run => {
                if self.debug_session.is_some() {
                    return Err("A debug session is already active".into());
                }
                let no_debug = matches!(action, Run);
                let configs = load_launch_configs(&self.root);
                if configs.is_empty() {
                    self.configure_debug();
                    return Ok(());
                }
                let idx = self
                    .debug_panel_state
                    .selected_launch_idx
                    .unwrap_or_default();
                let mut cfg = configs
                    .get(idx)
                    .ok_or("No selected launch configuration. Check launch.json.")?
                    .raw
                    .clone();
                let file = self
                    .active_doc_index()
                    .map(|i| self.docs[i].path.to_string_lossy().into_owned());
                expand(&mut cfg, &self.root.to_string_lossy(), file.as_deref());
                if cfg["cwd"].is_null() {
                    cfg["cwd"] = serde_json::json!(self.root);
                }
                self.debug_session = Some(Session::start(cfg, no_debug)?);
                self.debug_no_debug = no_debug;
                self.sidebar = true;
                self.panel = Panel::Debug;
                self.status = "Connecting to debug adapter…".into();
                Ok(())
            }
            _ => {
                let session = self
                    .debug_session
                    .as_mut()
                    .ok_or("No active debug session")?;
                let command = match action {
                    Continue => "continue",
                    Pause => "pause",
                    StepOver => "next",
                    StepInto => "stepIn",
                    StepOut => "stepOut",
                    Stop | Restart => {
                        self.debug_restart = matches!(action, Restart);
                        self.debug_stop_at = Some(std::time::Instant::now());
                        "disconnect"
                    }
                    _ => unreachable!(),
                };
                session.control(command)
            }
        }
    }
    fn clear_debug_data(&mut self) {
        let panel = &mut self.debug_panel_state;
        panel.call_stack.clear();
        panel.variables.clear();
        for w in &mut panel.watch_expressions {
            w.value = "<not available>".into()
        }
    }
    pub(super) fn poll_debug(&mut self, ctx: &egui::Context) {
        let Some(session) = self.debug_session.as_mut() else {
            return;
        };
        ctx.request_repaint_after(std::time::Duration::from_millis(35));
        let panel = &mut self.debug_panel_state;
        let mut points = Breakpoints::new();
        if self.breakpoints_enabled {
            for bp in &self.breakpoints {
                let key = (bp.file.clone(), bp.line);
                if !panel.breakpoint_disabled.contains(&key) {
                    points
                        .entry(bp.file.clone())
                        .or_default()
                        .push((bp.line, panel.breakpoint_conditions.get(&key).cloned()));
                }
            }
        }
        let watches = panel
            .watch_expressions
            .iter()
            .map(|w| w.expression.clone())
            .collect();
        let before = session.state();
        let events = session.poll(points, watches);
        let state = session.state();
        panel.debug_paused = state == State::Paused;
        panel.debug_active = true;
        if before != state {
            self.status = format!("Debug: {state:?}");
        }
        for event in events {
            match event {
                Event::Clear => self.clear_debug_data(),
                Event::Output(s) => self.debug_console_log.push(s),
                Event::Error(s) => {
                    self.status = s.clone();
                    self.debug_console_log.push(s);
                }
                Event::Watch(expr, value) => {
                    if let Some(w) = self
                        .debug_panel_state
                        .watch_expressions
                        .iter_mut()
                        .find(|w| w.expression == expr)
                    {
                        w.value = value
                    }
                }
                Event::Variables(vars) => {
                    for v in vars {
                        self.debug_panel_state.variables.push(DebugVariable {
                            name: v["name"].as_str().unwrap_or_default().into(),
                            value: v["value"].as_str().unwrap_or_default().into(),
                            kind: v["type"].as_str().unwrap_or_default().into(),
                        });
                    }
                }
                Event::Stack(frames) => {
                    self.debug_panel_state.call_stack = frames
                        .iter()
                        .map(|f| StackFrame {
                            name: f["name"].as_str().unwrap_or_default().into(),
                            file: PathBuf::from(f["source"]["path"].as_str().unwrap_or_default()),
                            line: f["line"].as_u64().unwrap_or(1) as usize,
                        })
                        .collect();
                    if let Some(top) = self
                        .debug_panel_state
                        .call_stack
                        .first()
                        .cloned()
                        .filter(|f| f.file.is_file())
                    {
                        self.jump_to_location(&top.file, top.line, 1);
                    }
                }
            }
        }
        if state == State::Ended
            || self
                .debug_stop_at
                .is_some_and(|t| t.elapsed().as_secs() >= 3)
        {
            self.debug_session = None;
            self.debug_stop_at = None;
            self.clear_debug_data();
            self.debug_panel_state.debug_active = false;
            self.debug_panel_state.debug_paused = false;
            if std::mem::take(&mut self.debug_restart) {
                self.debug_action(if self.debug_no_debug {
                    DebugParityAction::Run
                } else {
                    DebugParityAction::Start
                })
            }
        }
    }
}
