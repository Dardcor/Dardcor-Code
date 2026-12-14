/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/
use crate::{
    icons::{icon_button, paint_ui_icon, UiIcon},
    scm::draw_indeterminate_progress_bar,
    theme::ThemePalette,
};
use eframe::egui::{
    self, Align2, Color32, Pos2, RichText, Rounding, ScrollArea, Sense, Stroke, TextEdit, Vec2,
};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LaunchTarget {
    Check,
    Test,
    Clippy,
    BuildRelease,
    Run,
    NpmBuild,
    NpmTest,
    NpmStart,
    Pytest,
    GoTest,
}

impl LaunchTarget {
    pub fn label(self) -> &'static str {
        match self {
            Self::Check => "Cargo Check Workspace",
            Self::Test => "Cargo Test Workspace",
            Self::Clippy => "Cargo Clippy (-D warnings)",
            Self::BuildRelease => "Cargo Build Release",
            Self::Run => "Cargo Run",
            Self::NpmBuild => "NPM Run Build",
            Self::NpmTest => "NPM Test",
            Self::NpmStart => "NPM Start",
            Self::Pytest => "Python Pytest",
            Self::GoTest => "Go Test (./...)",
        }
    }

    pub fn program(self) -> &'static str {
        match self {
            Self::Check | Self::Test | Self::Clippy | Self::BuildRelease | Self::Run => "cargo",
            Self::NpmBuild | Self::NpmTest | Self::NpmStart => {
                if cfg!(windows) {
                    "npm.cmd"
                } else {
                    "npm"
                }
            }
            Self::Pytest => "pytest",
            Self::GoTest => "go",
        }
    }

    pub fn args(self) -> &'static [&'static str] {
        match self {
            Self::Check => &["check", "--workspace"],
            Self::Test => &["test", "--workspace"],
            Self::Clippy => &[
                "clippy",
                "--workspace",
                "--all-targets",
                "--",
                "-D",
                "warnings",
            ],
            Self::BuildRelease => &["build", "--release"],
            Self::Run => &["run"],
            Self::NpmBuild => &["run", "build"],
            Self::NpmTest => &["test"],
            Self::NpmStart => &["start"],
            Self::Pytest => &["-q"],
            Self::GoTest => &["test", "./..."],
        }
    }

    pub fn detect_for_workspace(root: &Path) -> Vec<Self> {
        let mut list = Vec::new();
        if root.join("Cargo.toml").exists() {
            list.extend([
                Self::Check,
                Self::Test,
                Self::Clippy,
                Self::BuildRelease,
                Self::Run,
            ]);
        }
        if root.join("package.json").exists() {
            list.extend([Self::NpmBuild, Self::NpmTest, Self::NpmStart]);
        }
        if root.join("pyproject.toml").exists() || root.join("requirements.txt").exists() {
            list.push(Self::Pytest);
        }
        if root.join("go.mod").exists() {
            list.push(Self::GoTest);
        }
        if list.is_empty() {
            list.extend([
                Self::Check,
                Self::Test,
                Self::NpmBuild,
                Self::Pytest,
                Self::GoTest,
            ]);
        }
        list
    }
}

#[derive(Clone)]
pub struct RunTaskRecord {
    pub title: String,
    pub ok: bool,
    pub duration_ms: u64,
}

#[derive(Clone, PartialEq, Eq)]
pub struct BreakpointEntry {
    pub file: PathBuf,
    pub line: usize,
}

pub enum DebugPanelAction {
    Configure,
    RunLaunch(LaunchTarget),
    RunCustom(String),
    ShowOutput,
    JumpToBreakpoint { file: PathBuf, line: usize },
    RemoveBreakpoint { file: PathBuf, line: usize },
    ClearBreakpoints,
    AddBreakpoint { file: PathBuf, line: usize },
    StartLsp,
    StopLsp,
    QueryLsp(&'static str),
}

pub enum DebugExtraAction {
    CancelRunningTask,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchConfig {
    pub raw: serde_json::Value,
    pub name: String,
    pub kind: String,
    pub request: String,
    pub program: String,
    pub args: Vec<String>,
    pub cwd: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DebugVariable {
    pub name: String,
    pub value: String,
    pub kind: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatchEntry {
    pub expression: String,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StackFrame {
    pub name: String,
    pub file: PathBuf,
    pub line: usize,
}

#[allow(dead_code)]
pub enum DebugParityAction {
    Continue,
    Pause,
    StepOver,
    StepInto,
    StepOut,
    Restart,
    Stop,
    Start,
    Run,
}

pub fn parse_launch_json(raw: &str) -> Vec<LaunchConfig> {
    let Ok(val) = crate::config::parse(raw) else {
        return Vec::new();
    };
    let Some(arr) = val.get("configurations").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in arr {
        let name = item
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("Unnamed")
            .to_string();
        let kind = item
            .get("type")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let request = item
            .get("request")
            .and_then(|v| v.as_str())
            .unwrap_or("launch")
            .to_string();
        let program = item
            .get("program")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let args = item
            .get("args")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let cwd = item.get("cwd").and_then(|v| v.as_str()).map(str::to_string);
        out.push(LaunchConfig {
            raw: item.clone(),
            name,
            kind,
            request,
            program,
            args,
            cwd,
        });
    }
    out
}

pub fn load_launch_configs(root: &Path) -> Vec<LaunchConfig> {
    let mut out = Vec::new();
    for rel in [".dardcor-code/launch.json", ".vscode/launch.json"] {
        let p = root.join(rel);
        if let Ok(raw) = std::fs::read_to_string(p) {
            out.extend(parse_launch_json(&raw));
        }
    }
    out
}

pub struct DebugPanelState {
    pub selected_target: LaunchTarget,
    pub custom_cmd: String,
    pub tasks_open: bool,
    config_check: f64,
    pub breakpoints_open: bool,
    pub lsp_open: bool,
    pub variables_open: bool,
    pub watch_open: bool,
    pub call_stack_open: bool,
    pub launch_configs: Vec<LaunchConfig>,
    pub selected_launch_idx: Option<usize>,
    pub launch_loaded_root: Option<PathBuf>,
    pub variables: Vec<DebugVariable>,
    pub watch_expressions: Vec<WatchEntry>,
    pub watch_input: String,
    pub call_stack: Vec<StackFrame>,
    pub breakpoint_disabled: HashSet<(PathBuf, usize)>,
    pub breakpoint_conditions: HashMap<(PathBuf, usize), String>,
    pub editing_breakpoint: Option<(PathBuf, usize)>,
    pub condition_draft: String,
    pub bp_spec_input: String,
    pub break_on_caught_exceptions: bool,
    pub break_on_uncaught_exceptions: bool,
    pub debug_active: bool,
    pub debug_paused: bool,
    extra_actions: Vec<DebugExtraAction>,
    parity_actions: Vec<DebugParityAction>,
}

impl DebugPanelState {
    pub fn new() -> Self {
        Self {
            selected_target: LaunchTarget::Check,
            custom_cmd: String::new(),
            tasks_open: false,
            config_check: -1.0,
            breakpoints_open: true,
            lsp_open: false,
            variables_open: true,
            watch_open: true,
            call_stack_open: true,
            launch_configs: Vec::new(),
            selected_launch_idx: None,
            launch_loaded_root: None,
            variables: Vec::new(),
            watch_expressions: Vec::new(),
            watch_input: String::new(),
            call_stack: Vec::new(),
            breakpoint_disabled: HashSet::new(),
            breakpoint_conditions: HashMap::new(),
            editing_breakpoint: None,
            condition_draft: String::new(),
            bp_spec_input: String::new(),
            break_on_caught_exceptions: false,
            break_on_uncaught_exceptions: true,
            debug_active: false,
            debug_paused: false,
            extra_actions: Vec::new(),
            parity_actions: Vec::new(),
        }
    }

    pub fn take_extra_actions(&mut self) -> Vec<DebugExtraAction> {
        std::mem::take(&mut self.extra_actions)
    }

    #[allow(dead_code)]
    pub fn take_parity_actions(&mut self) -> Vec<DebugParityAction> {
        std::mem::take(&mut self.parity_actions)
    }

    pub fn is_breakpoint_enabled(&self, file: &Path, line: usize) -> bool {
        !self
            .breakpoint_disabled
            .contains(&(file.to_path_buf(), line))
    }

    pub fn toggle_breakpoint_enabled(&mut self, file: &Path, line: usize) {
        let key = (file.to_path_buf(), line);
        if !self.breakpoint_disabled.remove(&key) {
            self.breakpoint_disabled.insert(key);
        }
    }

    pub fn set_breakpoint_condition(&mut self, file: PathBuf, line: usize, condition: String) {
        let trimmed = condition.trim().to_string();
        if trimmed.is_empty() {
            self.breakpoint_conditions.remove(&(file, line));
        } else {
            self.breakpoint_conditions.insert((file, line), trimmed);
        }
    }

    pub fn breakpoint_condition(&self, file: &Path, line: usize) -> Option<&str> {
        self.breakpoint_conditions
            .get(&(file.to_path_buf(), line))
            .map(String::as_str)
    }

    pub fn add_watch(&mut self, expr: &str) {
        let trimmed = expr.trim();
        if !trimmed.is_empty() {
            self.watch_expressions.push(WatchEntry {
                expression: trimmed.to_string(),
                value: "<not available>".to_string(),
            });
        }
    }

    pub fn remove_watch(&mut self, idx: usize) {
        if idx < self.watch_expressions.len() {
            self.watch_expressions.remove(idx);
        }
    }

    pub fn clear_watches(&mut self) {
        self.watch_expressions.clear();
    }

    pub fn format_call_stack(&self, root: &Path) -> String {
        self.call_stack
            .iter()
            .map(|frame| {
                let rel = frame
                    .file
                    .strip_prefix(root)
                    .unwrap_or(&frame.file)
                    .to_string_lossy()
                    .replace('\\', "/");
                format!("{} ({}:{})", frame.name, rel, frame.line)
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn disable_all_breakpoints(&mut self, breakpoints: &[BreakpointEntry]) {
        for bp in breakpoints {
            self.breakpoint_disabled.insert((bp.file.clone(), bp.line));
        }
    }

    pub fn enable_all_breakpoints(&mut self) {
        self.breakpoint_disabled.clear();
    }

    pub fn try_parse_add_breakpoint_action(
        &self,
        root: &Path,
        spec: &str,
    ) -> Option<DebugPanelAction> {
        let (file_raw, line) = crate::workbench::parse_breakpoint_spec(spec)?;
        if file_raw.is_empty() || line == 0 {
            return None;
        }
        let path = if Path::new(file_raw).is_absolute() {
            PathBuf::from(file_raw)
        } else {
            root.join(file_raw)
        };
        Some(DebugPanelAction::AddBreakpoint { file: path, line })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        ui: &mut egui::Ui,
        root: &Path,
        is_running: bool,
        run_history: &[RunTaskRecord],
        breakpoints: &[BreakpointEntry],
        lsp_running: bool,
        lsp_ready: bool,
        has_active_doc: bool,
        lsp_info: &str,
        palette: &ThemePalette,
    ) -> Vec<DebugPanelAction> {
        let mut actions = Vec::new();
        let time = ui.ctx().input(|i| i.time);
        if is_running {
            ui.ctx().request_repaint();
        }
        let targets = LaunchTarget::detect_for_workspace(root);
        if !targets.contains(&self.selected_target) {
            if let Some(&first) = targets.first() {
                self.selected_target = first;
            }
        }
        if self.launch_loaded_root.as_deref() != Some(root) || time >= self.config_check {
            let name = self
                .selected_launch_idx
                .and_then(|i| self.launch_configs.get(i))
                .map(|c| c.name.clone());
            self.launch_configs = load_launch_configs(root);
            self.selected_launch_idx = self
                .launch_configs
                .iter()
                .position(|c| Some(&c.name) == name.as_ref())
                .or_else(|| (!self.launch_configs.is_empty()).then_some(0));
            self.launch_loaded_root = Some(root.to_owned());
            self.config_check = time + 1.0;
        }

        let (hdr_rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::hover());
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(hdr_rect), |ui| {
            ui.horizontal_centered(|ui| {
                ui.add_space(14.0);
                ui.label(
                    RichText::new("RUN AND DEBUG")
                        .size(11.0)
                        .color(if palette.dark {
                            Color32::WHITE
                        } else {
                            palette.text
                        })
                        .strong(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(6.0);
                    if icon_button(
                        ui,
                        UiIcon::ClearAll,
                        palette.muted,
                        palette.list_hover,
                        "Remove All Breakpoints",
                    )
                    .clicked()
                    {
                        actions.push(DebugPanelAction::ClearBreakpoints);
                    }
                });
            });
        });

        let (bar_rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 2.0), Sense::hover());
        if is_running {
            draw_indeterminate_progress_bar(ui.painter_at(bar_rect), bar_rect, time, palette);
        } else {
            ui.painter().line_segment(
                [bar_rect.left_center(), bar_rect.right_center()],
                Stroke::new(1.0_f32, palette.border),
            );
        }

        egui::Frame::none()
            .inner_margin(egui::Margin::symmetric(12.0, 8.0))
            .show(ui, |ui| {
                if self.launch_configs.is_empty() && !self.debug_active {
                    if ui
                        .add_sized(
                            [ui.available_width(), 26.0],
                            egui::Button::new(RichText::new("Run and Debug").color(Color32::WHITE))
                                .fill(palette.button),
                        )
                        .clicked()
                    {
                        actions.push(DebugPanelAction::Configure);
                    }
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label("To customize Run and Debug,");
                        if ui.link("create a launch.json file").clicked() {
                            actions.push(DebugPanelAction::Configure);
                        }
                    });
                }
                if !self.launch_configs.is_empty() {
                    ui.add_space(5.0);
                    ui.horizontal(|ui| {
                        if !self.debug_active
                            && icon_button(
                                ui,
                                UiIcon::DebugStart,
                                Color32::from_rgb(74, 180, 97),
                                palette.list_hover,
                                "Start Debugging (F5)",
                            )
                            .clicked()
                        {
                            self.parity_actions.push(DebugParityAction::Start);
                        }
                        let cur_idx = self
                            .selected_launch_idx
                            .unwrap_or(0)
                            .min(self.launch_configs.len() - 1);
                        let cur_name = self.launch_configs[cur_idx].name.clone();
                        egui::ComboBox::from_id_salt("debug_launch_json_combo")
                            .selected_text(RichText::new(cur_name).size(11.0).color(palette.text))
                            .width((ui.available_width() - 56.0).max(100.0))
                            .show_ui(ui, |ui| {
                                for (i, cfg) in self.launch_configs.iter().enumerate() {
                                    ui.selectable_value(
                                        &mut self.selected_launch_idx,
                                        Some(i),
                                        &cfg.name,
                                    );
                                }
                            });
                        if icon_button(
                            ui,
                            UiIcon::Gear,
                            palette.muted,
                            palette.list_hover,
                            "Open launch.json",
                        )
                        .clicked()
                        {
                            actions.push(DebugPanelAction::Configure);
                        }
                    });
                }

                if self.debug_active {
                    ui.add_space(6.0);
                    egui::Frame::none()
                        .fill(palette.elevated)
                        .stroke(Stroke::new(1.0_f32, palette.border))
                        .rounding(Rounding::same(4.0))
                        .inner_margin(egui::Margin::symmetric(6.0, 4.0))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 3.0;
                                if self.debug_paused {
                                    if ui
                                        .small_button("Continue")
                                        .on_hover_text("Continue (F5)")
                                        .clicked()
                                    {
                                        self.parity_actions.push(DebugParityAction::Continue);
                                    }
                                } else if ui
                                    .add_enabled(
                                        self.debug_active,
                                        egui::Button::new(RichText::new("Pause").size(10.5)),
                                    )
                                    .on_hover_text("Pause (F6)")
                                    .clicked()
                                {
                                    self.parity_actions.push(DebugParityAction::Pause);
                                }
                                if ui
                                    .add_enabled(
                                        self.debug_paused,
                                        egui::Button::new(RichText::new("Over").size(10.5)),
                                    )
                                    .on_hover_text("Step Over (F10)")
                                    .clicked()
                                {
                                    self.parity_actions.push(DebugParityAction::StepOver);
                                }
                                if ui
                                    .add_enabled(
                                        self.debug_paused,
                                        egui::Button::new(RichText::new("Into").size(10.5)),
                                    )
                                    .on_hover_text("Step Into (F11)")
                                    .clicked()
                                {
                                    self.parity_actions.push(DebugParityAction::StepInto);
                                }
                                if ui
                                    .add_enabled(
                                        self.debug_paused,
                                        egui::Button::new(RichText::new("Out").size(10.5)),
                                    )
                                    .on_hover_text("Step Out (Shift+F11)")
                                    .clicked()
                                {
                                    self.parity_actions.push(DebugParityAction::StepOut);
                                }
                                if ui
                                    .add_enabled(
                                        self.debug_active,
                                        egui::Button::new(RichText::new("Restart").size(10.5)),
                                    )
                                    .on_hover_text("Restart (Ctrl+Shift+F5)")
                                    .clicked()
                                {
                                    self.parity_actions.push(DebugParityAction::Restart);
                                }
                                if ui
                                    .add_enabled(
                                        self.debug_active,
                                        egui::Button::new(RichText::new("Stop").size(10.5)),
                                    )
                                    .on_hover_text("Stop (Shift+F5)")
                                    .clicked()
                                {
                                    self.parity_actions.push(DebugParityAction::Stop);
                                }
                            });
                        });
                }
            });

        ScrollArea::vertical()
            .id_salt("debug_panel_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if self.debug_active || !self.launch_configs.is_empty() {
                if section_bar(
                    ui,
                    &format!("VARIABLES ({})", self.variables.len()),
                    self.variables_open,
                    palette,
                ) {
                    self.variables_open = !self.variables_open;
                }
                if self.variables_open {
                    egui::Frame::none()
                        .inner_margin(egui::Margin::symmetric(12.0, 6.0))
                        .show(ui, |ui| {
                            if self.variables.is_empty() {
                                ui.label(
                                    RichText::new("No active debug session variables.")
                                        .size(11.0)
                                        .color(palette.muted),
                                );
                            } else {
                                for var in &self.variables {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(&var.name)
                                                .monospace()
                                                .size(11.0)
                                                .color(palette.accent_bright),
                                        );
                                        ui.label(
                                            RichText::new(format!("= {}", var.value))
                                                .monospace()
                                                .size(11.0)
                                                .color(palette.text),
                                        );
                                        if !var.kind.is_empty() {
                                            ui.label(
                                                RichText::new(&var.kind)
                                                    .size(10.0)
                                                    .color(palette.muted),
                                            );
                                        }
                                    });
                                }
                            }
                        });
                }

                if section_bar(
                    ui,
                    &format!("WATCH ({})", self.watch_expressions.len()),
                    self.watch_open,
                    palette,
                ) {
                    self.watch_open = !self.watch_open;
                }
                if self.watch_open {
                    egui::Frame::none()
                        .inner_margin(egui::Margin::symmetric(12.0, 6.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let resp = ui.add(
                                    TextEdit::singleline(&mut self.watch_input)
                                        .hint_text("Add watch expression...")
                                        .desired_width((ui.available_width() - 42.0).max(60.0)),
                                );
                                let enter = resp.lost_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                if (enter || ui.small_button("+").clicked())
                                    && !self.watch_input.trim().is_empty()
                                {
                                    let expr = self.watch_input.clone();
                                    self.add_watch(&expr);
                                    self.watch_input.clear();
                                }
                            });
                            let mut remove_idx = None;
                            for (i, w) in self.watch_expressions.iter().enumerate() {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(format!("{}: {}", w.expression, w.value))
                                            .monospace()
                                            .size(11.0)
                                            .color(palette.text),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if icon_button(
                                                ui,
                                                UiIcon::Close,
                                                palette.muted,
                                                palette.list_hover,
                                                "Remove Watch",
                                            )
                                            .clicked()
                                            {
                                                remove_idx = Some(i);
                                            }
                                        },
                                    );
                                });
                            }
                            if let Some(idx) = remove_idx {
                                self.remove_watch(idx);
                            }
                            if !self.watch_expressions.is_empty() && ui.small_button("Clear All Watches").clicked() {
                                self.clear_watches();
                            }
                        });
                }

                if section_bar(
                    ui,
                    &format!("CALL STACK ({})", self.call_stack.len()),
                    self.call_stack_open,
                    palette,
                ) {
                    self.call_stack_open = !self.call_stack_open;
                }
                if self.call_stack_open {
                    egui::Frame::none()
                        .inner_margin(egui::Margin::symmetric(12.0, 6.0))
                        .show(ui, |ui| {
                            if self.call_stack.is_empty() {
                                ui.label(
                                    RichText::new("Not paused on a stack frame.")
                                        .size(11.0)
                                        .color(palette.muted),
                                );
                            } else {
                                for frame in &self.call_stack {
                                    let rel = frame
                                        .file
                                        .strip_prefix(root)
                                        .unwrap_or(&frame.file)
                                        .to_string_lossy();
                                    if ui
                                        .selectable_label(
                                            false,
                                            RichText::new(format!(
                                                "{} ({rel}:{})",
                                                frame.name, frame.line
                                            ))
                                            .size(11.0)
                                            .color(palette.text),
                                        )
                                        .clicked()
                                    {
                                        actions.push(DebugPanelAction::JumpToBreakpoint {
                                            file: frame.file.clone(),
                                            line: frame.line,
                                        });
                                    }
                                }
                                if ui.small_button("Copy Call Stack").clicked() {
                                    ui.ctx().copy_text(self.format_call_stack(root));
                                }
                            }
                        });
                }

                }
                if section_bar(ui, "TASKS", self.tasks_open, palette) {
                    self.tasks_open = !self.tasks_open;
                }
                if self.tasks_open {
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("debug_launch_combo")
                        .selected_text(
                            RichText::new(self.selected_target.label())
                                .size(11.5)
                                .color(palette.text),
                        )
                        .width((ui.available_width() - 6.0).max(120.0))
                        .show_ui(ui, |ui| {
                            for target in targets {
                                ui.selectable_value(
                                    &mut self.selected_target,
                                    target,
                                    target.label(),
                                );
                            }
                        });
                });

                ui.add_space(6.0);
                if is_running {
                    let stop_btn = egui::Button::new(
                        RichText::new("Stop Running Task")
                            .size(12.0)
                            .color(Color32::WHITE)
                            .strong(),
                    )
                    .fill(Color32::from_rgb(185, 28, 28))
                    .min_size(Vec2::new(ui.available_width(), 28.0));
                    if ui.add(stop_btn).clicked() {
                        self.extra_actions.push(DebugExtraAction::CancelRunningTask);
                    }
                } else {
                    let run_btn = egui::Button::new(
                        RichText::new("Run Selected Task")
                            .size(12.0)
                            .color(Color32::WHITE)
                            .strong(),
                    )
                    .fill(palette.button)
                    .min_size(Vec2::new(ui.available_width(), 28.0));
                    if ui.add(run_btn).clicked() {
                        actions.push(DebugPanelAction::RunLaunch(self.selected_target));
                    }
                }

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let input_bg = if palette.dark {
                        Color32::BLACK
                    } else {
                        palette.editor
                    };
                    egui::Frame::none()
                        .fill(input_bg)
                        .stroke(Stroke::new(1.0_f32, palette.border))
                        .rounding(Rounding::same(3.0))
                        .inner_margin(egui::Margin::symmetric(6.0, 3.0))
                        .show(ui, |ui| {
                            let resp = ui.add(
                                TextEdit::singleline(&mut self.custom_cmd)
                                    .hint_text("Custom command (e.g. cargo test -p ...)")
                                    .frame(false)
                                    .desired_width((ui.available_width() - 48.0).max(80.0)),
                            );
                            if resp.lost_focus()
                                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                                && !self.custom_cmd.trim().is_empty()
                            {
                                actions.push(DebugPanelAction::RunCustom(
                                    self.custom_cmd.trim().to_string(),
                                ));
                            }
                        });
                    if ui.small_button("Run").clicked() && !self.custom_cmd.trim().is_empty() {
                        actions.push(DebugPanelAction::RunCustom(
                            self.custom_cmd.trim().to_string(),
                        ));
                    }
                });
                    egui::Frame::none()
                        .inner_margin(egui::Margin::symmetric(12.0, 6.0))
                        .show(ui, |ui| {
                            if run_history.is_empty() {
                                ui.label(
                                    RichText::new("No tasks executed in this session yet.")
                                        .size(11.5)
                                        .color(palette.muted),
                                );
                            } else {
                                for rec in run_history.iter().rev().take(8) {
                                    ui.horizontal(|ui| {
                                        let badge_col = if rec.ok {
                                            Color32::from_rgb(74, 222, 128)
                                        } else {
                                            Color32::from_rgb(248, 113, 113)
                                        };
                                        ui.label(
                                            RichText::new(if rec.ok { "PASS" } else { "FAIL" })
                                                .monospace()
                                                .size(10.0)
                                                .color(badge_col)
                                                .strong(),
                                        );
                                        if ui
                                            .selectable_label(
                                                false,
                                                RichText::new(&rec.title)
                                                    .size(11.5)
                                                    .color(palette.text),
                                            )
                                            .clicked()
                                        {
                                            actions.push(DebugPanelAction::ShowOutput);
                                        }
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(format!("{}ms", rec.duration_ms))
                                                        .size(10.0)
                                                        .color(palette.muted),
                                                );
                                            },
                                        );
                                    });
                                }
                            }
                        });
                }

                if section_bar(
                    ui,
                    &format!("BREAKPOINTS ({})", breakpoints.len()),
                    self.breakpoints_open,
                    palette,
                ) {
                    self.breakpoints_open = !self.breakpoints_open;
                }
                if self.breakpoints_open {
                    egui::Frame::none()
                        .inner_margin(egui::Margin::symmetric(12.0, 6.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let te = ui.add(
                                    TextEdit::singleline(&mut self.bp_spec_input)
                                        .hint_text("file:line (e.g. src/main.rs:42)")
                                        .desired_width((ui.available_width() - 56.0).max(90.0)),
                                );
                                let enter =
                                    te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                if enter || ui.small_button("Add").clicked() {
                                    if let Some(act) =
                                        self.try_parse_add_breakpoint_action(root, &self.bp_spec_input)
                                    {
                                        actions.push(act);
                                        self.bp_spec_input.clear();
                                    }
                                }
                            });
                            ui.add_space(4.0);
                            ui.checkbox(
                                &mut self.break_on_caught_exceptions,
                                "Caught Exceptions",
                            );
                            ui.checkbox(
                                &mut self.break_on_uncaught_exceptions,
                                "Uncaught Exceptions",
                            );
                            ui.add_space(4.0);
                            if breakpoints.is_empty() {
                                ui.label(
                                    RichText::new(
                                        "Click any line number in the editor gutter to toggle a breakpoint.",
                                    )
                                    .size(11.5)
                                    .color(palette.muted),
                                );
                            } else {
                                ui.horizontal(|ui| {
                                    if ui.small_button("Disable All").clicked() {
                                        self.disable_all_breakpoints(breakpoints);
                                    }
                                    if ui.small_button("Enable All").clicked() {
                                        self.enable_all_breakpoints();
                                    }
                                });
                                for bp in breakpoints {
                                    let rel = bp
                                        .file
                                        .strip_prefix(root)
                                        .unwrap_or(&bp.file)
                                        .to_string_lossy();
                                    let mut enabled = self.is_breakpoint_enabled(&bp.file, bp.line);
                                    let cond = self
                                        .breakpoint_condition(&bp.file, bp.line)
                                        .map(str::to_string);
                                    ui.horizontal(|ui| {
                                        if ui.checkbox(&mut enabled, "").changed() {
                                            self.toggle_breakpoint_enabled(&bp.file, bp.line);
                                        }
                                        let (dr, _) =
                                            ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                                        let dot_col = if enabled {
                                            Color32::from_rgb(241, 76, 76)
                                        } else {
                                            palette.muted
                                        };
                                        ui.painter().circle_filled(dr.center(), 4.0, dot_col);
                                        let label = if let Some(ref c) = cond {
                                            format!("{rel}:{} [if {c}]", bp.line)
                                        } else {
                                            format!("{rel}:{}", bp.line)
                                        };
                                        if ui
                                            .selectable_label(
                                                false,
                                                RichText::new(label)
                                                    .size(11.5)
                                                    .color(if enabled {
                                                        palette.text
                                                    } else {
                                                        palette.muted
                                                    }),
                                            )
                                            .clicked()
                                        {
                                            actions.push(DebugPanelAction::JumpToBreakpoint {
                                                file: bp.file.clone(),
                                                line: bp.line,
                                            });
                                        }
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if icon_button(
                                                    ui,
                                                    UiIcon::Close,
                                                    palette.muted,
                                                    palette.list_hover,
                                                    "Remove Breakpoint",
                                                )
                                                .clicked()
                                                {
                                                    actions.push(
                                                        DebugPanelAction::RemoveBreakpoint {
                                                            file: bp.file.clone(),
                                                            line: bp.line,
                                                        },
                                                    );
                                                }
                                                if ui
                                                    .small_button("?")
                                                    .on_hover_text("Edit Condition")
                                                    .clicked()
                                                {
                                                    self.editing_breakpoint =
                                                        Some((bp.file.clone(), bp.line));
                                                    self.condition_draft =
                                                        cond.clone().unwrap_or_default();
                                                }
                                            },
                                        );
                                    });
                                    if self.editing_breakpoint.as_ref()
                                        == Some(&(bp.file.clone(), bp.line))
                                    {
                                        ui.horizontal(|ui| {
                                            ui.add_space(20.0);
                                            let er = ui.add(
                                                TextEdit::singleline(&mut self.condition_draft)
                                                    .hint_text("Condition (e.g. x > 5)")
                                                    .desired_width(
                                                        (ui.available_width() - 60.0).max(60.0),
                                                    ),
                                            );
                                            let enter = er.lost_focus()
                                                && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                            if enter || ui.small_button("Save").clicked() {
                                                let draft = self.condition_draft.clone();
                                                self.set_breakpoint_condition(
                                                    bp.file.clone(),
                                                    bp.line,
                                                    draft,
                                                );
                                                self.editing_breakpoint = None;
                                            }
                                        });
                                    }
                                }
                            }
                        });
                }

                if section_bar(ui, "LANGUAGE SERVER (LSP)", self.lsp_open, palette) {
                    self.lsp_open = !self.lsp_open;
                }
                if self.lsp_open {
                    egui::Frame::none()
                        .inner_margin(egui::Margin::symmetric(12.0, 6.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let dot_col = if lsp_running && lsp_ready {
                                    Color32::from_rgb(74, 222, 128)
                                } else if lsp_running {
                                    Color32::from_rgb(251, 191, 36)
                                } else {
                                    palette.muted
                                };
                                let (dr, _) =
                                    ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                                ui.painter().circle_filled(dr.center(), 3.5, dot_col);
                                ui.label(
                                    RichText::new(if lsp_running && lsp_ready {
                                        "rust-analyzer ready"
                                    } else if lsp_running {
                                        "rust-analyzer starting..."
                                    } else {
                                        "rust-analyzer idle"
                                    })
                                    .size(11.5)
                                    .color(palette.text),
                                );
                            });
                            ui.add_space(4.0);
                            if !lsp_running {
                                if ui.button("Start rust-analyzer").clicked() {
                                    actions.push(DebugPanelAction::StartLsp);
                                }
                            } else {
                                ui.horizontal_wrapped(|ui| {
                                    if ui.small_button("Stop LSP").clicked() {
                                        actions.push(DebugPanelAction::StopLsp);
                                    }
                                    if lsp_ready && has_active_doc {
                                        if ui.small_button("Hover").clicked() {
                                            actions.push(DebugPanelAction::QueryLsp(
                                                "textDocument/hover",
                                            ));
                                        }
                                        if ui.small_button("Definition (F12)").clicked() {
                                            actions.push(DebugPanelAction::QueryLsp(
                                                "textDocument/definition",
                                            ));
                                        }
                                        if ui.small_button("Completions").clicked() {
                                            actions.push(DebugPanelAction::QueryLsp(
                                                "textDocument/completion",
                                            ));
                                        }
                                    }
                                });
                                if !lsp_info.is_empty() {
                                    ui.add_space(6.0);
                                    egui::Frame::none()
                                        .fill(palette.elevated)
                                        .stroke(Stroke::new(1.0_f32, palette.border))
                                        .rounding(Rounding::same(4.0))
                                        .inner_margin(egui::Margin::same(6.0))
                                        .show(ui, |ui| {
                                            ui.label(
                                                RichText::new(lsp_info)
                                                    .monospace()
                                                    .size(10.8)
                                                    .color(palette.text),
                                            );
                                        });
                                }
                            }
                        });
                }
            });

        actions
    }
}

fn section_bar(ui: &mut egui::Ui, title: &str, open: bool, palette: &ThemePalette) -> bool {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 23.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        ui.painter().rect_filled(rect, 0.0, palette.list_hover);
    }
    let painter = ui.painter_at(rect);
    painter.line_segment(
        [rect.left_top(), rect.right_top()],
        Stroke::new(1.0_f32, palette.border),
    );
    paint_ui_icon(
        &painter,
        Pos2::new(rect.left() + 12.0, rect.center().y),
        if open {
            UiIcon::ChevronDown
        } else {
            UiIcon::ChevronRight
        },
        palette.text,
        0.78,
    );
    painter.text(
        Pos2::new(rect.left() + 24.0, rect.center().y),
        Align2::LEFT_CENTER,
        title,
        egui::FontId::proportional(10.8),
        if palette.dark {
            Color32::WHITE
        } else {
            palette.text
        },
    );
    resp.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_launch_json_and_load_configs() {
        let raw = r#"{
            // comment in launch.json
            "version": "0.2.0",
            "configurations": [
                {
                    "name": "Debug App",
                    "type": "lldb",
                    "request": "launch",
                    "program": "${workspaceFolder}/target/debug/app",
                    "args": ["--port", "8080"],
                    "cwd": "${workspaceFolder}"
                }
            ]
        }"#;
        let configs = parse_launch_json(raw);
        assert_eq!(configs.len(), 1);
        assert_eq!(configs[0].name, "Debug App");
        assert_eq!(configs[0].kind, "lldb");
        assert_eq!(configs[0].request, "launch");
        assert_eq!(configs[0].args, vec!["--port", "8080"]);

        let base = std::env::temp_dir().join(format!("dardcor_dbg_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join(".dardcor-code")).unwrap();
        std::fs::write(base.join(".dardcor-code/launch.json"), raw).unwrap();
        let loaded = load_launch_configs(&base);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].name, "Debug App");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn test_breakpoint_enable_disable_and_condition_state() {
        let mut state = DebugPanelState::new();
        let file = PathBuf::from("src/main.rs");
        assert!(state.is_breakpoint_enabled(&file, 10));
        state.toggle_breakpoint_enabled(&file, 10);
        assert!(!state.is_breakpoint_enabled(&file, 10));
        state.toggle_breakpoint_enabled(&file, 10);
        assert!(state.is_breakpoint_enabled(&file, 10));

        state.set_breakpoint_condition(file.clone(), 10, "x > 5".to_string());
        assert_eq!(state.breakpoint_condition(&file, 10), Some("x > 5"));
        state.set_breakpoint_condition(file.clone(), 10, "   ".to_string());
        assert_eq!(state.breakpoint_condition(&file, 10), None);
    }

    #[test]
    fn test_watch_and_collapsible_sections_state() {
        let mut state = DebugPanelState::new();
        assert!(state.variables_open);
        assert!(state.watch_open);
        assert!(state.call_stack_open);
        state.add_watch("counter");
        assert_eq!(state.watch_expressions.len(), 1);
        assert_eq!(state.watch_expressions[0].expression, "counter");
        state.remove_watch(0);
        assert!(state.watch_expressions.is_empty());
    }

    #[test]
    fn test_debug_panel_clear_watches_call_stack_and_bulk_breakpoints() {
        let mut state = DebugPanelState::new();
        state.add_watch("alpha");
        state.add_watch("beta");
        assert_eq!(state.watch_expressions.len(), 2);
        state.clear_watches();
        assert!(state.watch_expressions.is_empty());

        state.call_stack.push(StackFrame {
            name: "main".to_string(),
            file: PathBuf::from("/ws/src/main.rs"),
            line: 12,
        });
        let stack_txt = state.format_call_stack(Path::new("/ws"));
        assert!(stack_txt.contains("main (src/main.rs:12)"));

        let bps = vec![
            BreakpointEntry {
                file: PathBuf::from("/ws/src/a.rs"),
                line: 5,
            },
            BreakpointEntry {
                file: PathBuf::from("/ws/src/b.rs"),
                line: 9,
            },
        ];
        state.disable_all_breakpoints(&bps);
        assert!(!state.is_breakpoint_enabled(&bps[0].file, 5));
        assert!(!state.is_breakpoint_enabled(&bps[1].file, 9));
        state.enable_all_breakpoints();
        assert!(state.is_breakpoint_enabled(&bps[0].file, 5));
        assert!(state.is_breakpoint_enabled(&bps[1].file, 9));
    }

    #[test]
    fn test_debug_panel_add_breakpoint_by_spec() {
        let state = DebugPanelState::new();
        let root = Path::new("/ws");
        assert!(state
            .try_parse_add_breakpoint_action(root, "invalid")
            .is_none());
        let act = state.try_parse_add_breakpoint_action(root, "src/main.rs:42");
        assert!(matches!(
            act,
            Some(DebugPanelAction::AddBreakpoint { file, line: 42 }) if file == root.join("src/main.rs")
        ));
        assert!(!state.break_on_caught_exceptions);
        assert!(state.break_on_uncaught_exceptions);
    }
}
