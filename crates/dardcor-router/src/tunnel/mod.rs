/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TunnelType {
    Cloudflare,
    Tailscale,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TunnelStatus {
    pub active: bool,
    pub tunnel_type: Option<TunnelType>,
    pub public_url: Option<String>,
    pub local_port: u16,
    pub pid: Option<u32>,
}

pub struct TunnelManager {
    local_port: u16,
    active_child: Mutex<Option<Child>>,
    current_status: Arc<Mutex<TunnelStatus>>,
}

impl TunnelManager {
    pub fn new(local_port: u16) -> Self {
        Self {
            local_port,
            active_child: Mutex::new(None),
            current_status: Arc::new(Mutex::new(TunnelStatus {
                active: false,
                tunnel_type: None,
                public_url: None,
                local_port,
                pid: None,
            })),
        }
    }

    pub fn get_status(&self) -> TunnelStatus {
        let lock = self.current_status.lock().unwrap();
        lock.clone()
    }

    pub async fn start_cloudflare_tunnel(
        &self,
        tunnel_token: Option<&str>,
    ) -> Result<TunnelStatus, String> {
        self.stop_active();

        let mut cmd = Command::new("cloudflared");
        let is_named = tunnel_token.map(|t| !t.trim().is_empty()).unwrap_or(false);
        if let Some(token) = tunnel_token.filter(|t| !t.trim().is_empty()) {
            cmd.args(["tunnel", "run", "--token", token]);
        } else {
            cmd.args([
                "tunnel",
                "--no-autoupdate",
                "--url",
                &format!("http://127.0.0.1:{}", self.local_port),
            ]);
        }

        let mut child = cmd
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Failed to start cloudflared binary: {}", e))?;

        let pid = child.id();
        let stderr = child.stderr.take();

        {
            let mut c_lock = self.active_child.lock().unwrap();
            *c_lock = Some(child);
        }

        {
            let mut s_lock = self.current_status.lock().unwrap();
            *s_lock = TunnelStatus {
                active: true,
                tunnel_type: Some(TunnelType::Cloudflare),
                public_url: None,
                local_port: self.local_port,
                pid: Some(pid),
            };
        }

        if let Some(pipe) = stderr {
            let status_ref = Arc::clone(&self.current_status);
            std::thread::spawn(move || {
                let re = Regex::new(r"https://[a-zA-Z0-9-]+\.trycloudflare\.com").unwrap();
                let reader = BufReader::new(pipe);
                for line in reader.lines().map_while(Result::ok) {
                    if let Some(m) = re.find(&line) {
                        let url = m.as_str().to_string();
                        if let Ok(mut guard) = status_ref.lock() {
                            if guard.active && guard.pid == Some(pid) {
                                guard.public_url = Some(url);
                            }
                        }
                    }
                }
            });
        }

        if !is_named {
            let deadline = Instant::now() + Duration::from_secs(3);
            while Instant::now() < deadline {
                if self.get_status().public_url.is_some() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(150)).await;
            }
        }

        Ok(self.get_status())
    }

    pub async fn start_tailscale_serve(&self) -> Result<TunnelStatus, String> {
        self.stop_active();

        let ts_info = check_tailscale_status();
        let child = Command::new("tailscale")
            .args([
                "serve",
                "--bg",
                &format!("http://127.0.0.1:{}", self.local_port),
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Failed to spawn tailscale: {}", e))?;

        let pid = child.id();
        {
            let mut c_lock = self.active_child.lock().unwrap();
            *c_lock = Some(child);
        }

        let detected_url = ts_info
            .get("dnsName")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(|dns| format!("https://{}", dns.trim_end_matches('.')));

        let new_status = TunnelStatus {
            active: true,
            tunnel_type: Some(TunnelType::Tailscale),
            public_url: detected_url,
            local_port: self.local_port,
            pid: Some(pid),
        };

        {
            let mut s_lock = self.current_status.lock().unwrap();
            *s_lock = new_status.clone();
        }

        Ok(new_status)
    }

    pub fn stop_active(&self) {
        let mut c_lock = self.active_child.lock().unwrap();
        if let Some(mut child) = c_lock.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let mut s_lock = self.current_status.lock().unwrap();
        *s_lock = TunnelStatus {
            active: false,
            tunnel_type: None,
            public_url: None,
            local_port: self.local_port,
            pid: None,
        };
    }
}

pub fn check_tailscale_status() -> Value {
    let platform = if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    };

    let output = Command::new("tailscale")
        .args(["status", "--json"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output();

    match output {
        Ok(out) => {
            let stdout = String::from_utf8_lossy(&out.stdout);
            if let Ok(val) = serde_json::from_str::<Value>(&stdout) {
                let backend_state = val
                    .get("BackendState")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let daemon_running = !backend_state.is_empty() && backend_state != "Stopped";
                let logged_in = backend_state.eq_ignore_ascii_case("Running");
                let dns_name = val
                    .get("Self")
                    .and_then(|s| s.get("DNSName"))
                    .and_then(|v| v.as_str())
                    .map(|s| s.trim_end_matches('.').to_string())
                    .filter(|s| !s.is_empty());
                let hostname = val
                    .get("Self")
                    .and_then(|s| s.get("HostName"))
                    .and_then(|v| v.as_str())
                    .map(str::to_owned);
                return json!({
                    "installed": true,
                    "loggedIn": logged_in,
                    "backendState": backend_state,
                    "dnsName": dns_name,
                    "hostname": hostname,
                    "platform": platform,
                    "daemonRunning": daemon_running,
                    "customDaemonRunning": false,
                    "systemDaemonRunning": daemon_running,
                    "hasCachedPassword": false
                });
            }
            json!({
                "installed": true,
                "loggedIn": false,
                "backendState": "unknown",
                "dnsName": Value::Null,
                "hostname": Value::Null,
                "platform": platform,
                "daemonRunning": false,
                "customDaemonRunning": false,
                "systemDaemonRunning": false,
                "hasCachedPassword": false
            })
        }
        Err(_) => json!({
            "installed": false,
            "loggedIn": false,
            "backendState": "not_installed",
            "dnsName": Value::Null,
            "hostname": Value::Null,
            "platform": platform,
            "daemonRunning": false,
            "customDaemonRunning": false,
            "systemDaemonRunning": false,
            "hasCachedPassword": false
        }),
    }
}
