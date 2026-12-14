/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use crate::cert::{CaCertificate, CaManager};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::TlsAcceptor;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProxyConfig {
    pub bind_port: u16,
    pub router_target_port: u16,
    pub intercepted_hosts: HashSet<String>,
}

impl Default for ProxyConfig {
    fn default() -> Self {
        let mut hosts = HashSet::new();
        hosts.insert("api.openai.com".to_string());
        hosts.insert("api.anthropic.com".to_string());
        hosts.insert("generativelanguage.googleapis.com".to_string());
        hosts.insert("cloudcode-pa.googleapis.com".to_string());
        hosts.insert("openrouter.ai".to_string());
        hosts.insert("api.groq.com".to_string());
        hosts.insert("api.deepseek.com".to_string());

        Self {
            bind_port: 25000,
            router_target_port: 25128,
            intercepted_hosts: hosts,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct ProxyStats {
    pub total_requests: u64,
    pub intercepted_requests: u64,
    pub tunneled_requests: u64,
}

pub struct MitmProxyHandle {
    proxy: Arc<MitmProxy>,
    addr: SocketAddr,
    task: Option<tokio::task::JoinHandle<()>>,
}

impl MitmProxyHandle {
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    pub fn stats(&self) -> ProxyStats {
        self.proxy.stats()
    }

    pub fn is_active(&self) -> bool {
        self.proxy.is_active()
    }

    pub fn stop(&mut self) {
        self.proxy.stop();
        if let Some(handle) = self.task.take() {
            handle.abort();
        }
    }
}

impl Drop for MitmProxyHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

pub struct MitmProxy {
    config: Mutex<ProxyConfig>,
    ca: CaCertificate,
    tls_configs: Mutex<HashMap<String, Arc<rustls::ServerConfig>>>,
    is_running: Mutex<bool>,
    bound_addr: Mutex<Option<SocketAddr>>,
    total_requests: AtomicU64,
    intercepted_requests: AtomicU64,
    tunneled_requests: AtomicU64,
    shutdown_tx: Mutex<Option<tokio::sync::watch::Sender<bool>>>,
}

impl MitmProxy {
    pub fn new(config: ProxyConfig) -> Self {
        let ca = CaManager::generate_self_signed("Dardcor Code Local CA");
        Self::with_ca(config, ca)
    }

    pub fn with_ca(config: ProxyConfig, ca: CaCertificate) -> Self {
        Self {
            config: Mutex::new(config),
            ca,
            tls_configs: Mutex::new(HashMap::new()),
            is_running: Mutex::new(false),
            bound_addr: Mutex::new(None),
            total_requests: AtomicU64::new(0),
            intercepted_requests: AtomicU64::new(0),
            tunneled_requests: AtomicU64::new(0),
            shutdown_tx: Mutex::new(None),
        }
    }

    pub fn ca_certificate(&self) -> &CaCertificate {
        &self.ca
    }

    fn get_or_create_tls_config(&self, host: &str) -> Result<Arc<rustls::ServerConfig>, String> {
        let clean_host = host.split(':').next().unwrap_or(host).to_lowercase();
        if let Some(existing) = self.tls_configs.lock().get(&clean_host) {
            return Ok(Arc::clone(existing));
        }
        let cfg = CaManager::build_server_config(&self.ca, &clean_host)?;
        self.tls_configs.lock().insert(clean_host, Arc::clone(&cfg));
        Ok(cfg)
    }

    pub fn should_intercept(&self, host: &str) -> bool {
        let cfg = self.config.lock();
        let clean_host = host.split(':').next().unwrap_or(host).to_lowercase();
        cfg.intercepted_hosts.contains(&clean_host)
    }

    pub fn get_redirect_target(&self, host: &str) -> Option<String> {
        if self.should_intercept(host) {
            let cfg = self.config.lock();
            Some(format!("http://127.0.0.1:{}", cfg.router_target_port))
        } else {
            None
        }
    }

    pub fn router_target_port(&self) -> u16 {
        self.config.lock().router_target_port
    }

    pub fn bound_addr(&self) -> Option<SocketAddr> {
        *self.bound_addr.lock()
    }

    pub fn add_intercepted_host(&self, host: &str) {
        let mut cfg = self.config.lock();
        cfg.intercepted_hosts.insert(host.to_lowercase());
    }

    pub fn remove_intercepted_host(&self, host: &str) -> bool {
        let mut cfg = self.config.lock();
        cfg.intercepted_hosts.remove(&host.to_lowercase())
    }

    pub fn list_intercepted_hosts(&self) -> Vec<String> {
        let mut list: Vec<String> = self
            .config
            .lock()
            .intercepted_hosts
            .iter()
            .cloned()
            .collect();
        list.sort();
        list
    }

    pub fn stats(&self) -> ProxyStats {
        ProxyStats {
            total_requests: self.total_requests.load(Ordering::Relaxed),
            intercepted_requests: self.intercepted_requests.load(Ordering::Relaxed),
            tunneled_requests: self.tunneled_requests.load(Ordering::Relaxed),
        }
    }

    pub fn start(&self) {
        let mut running = self.is_running.lock();
        *running = true;
    }

    pub fn stop(&self) {
        let mut running = self.is_running.lock();
        *running = false;
        *self.bound_addr.lock() = None;
        if let Some(tx) = self.shutdown_tx.lock().take() {
            let _ = tx.send(true);
        }
    }

    pub fn is_active(&self) -> bool {
        *self.is_running.lock()
    }

    pub async fn serve_with_handle(self: &Arc<Self>) -> std::io::Result<MitmProxyHandle> {
        self.stop();
        let bind_port = self.config.lock().bind_port;
        let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], bind_port))).await?;
        let local_addr = listener.local_addr()?;
        let (tx, mut rx) = tokio::sync::watch::channel(false);
        *self.shutdown_tx.lock() = Some(tx);
        *self.bound_addr.lock() = Some(local_addr);
        self.start();

        let proxy = Arc::clone(self);
        let task = tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = rx.changed() => {
                        if *rx.borrow() {
                            break;
                        }
                    }
                    accepted = listener.accept() => {
                        if let Ok((stream, _)) = accepted {
                            let p = Arc::clone(&proxy);
                            tokio::spawn(async move {
                                let _ = p.handle_connection(stream).await;
                            });
                        }
                    }
                }
            }
            *proxy.is_running.lock() = false;
            *proxy.bound_addr.lock() = None;
        });

        Ok(MitmProxyHandle {
            proxy: Arc::clone(self),
            addr: local_addr,
            task: Some(task),
        })
    }

    pub async fn serve_background(self: &Arc<Self>) -> std::io::Result<SocketAddr> {
        self.stop();
        let bind_port = self.config.lock().bind_port;
        let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], bind_port))).await?;
        let local_addr = listener.local_addr()?;
        let (tx, mut rx) = tokio::sync::watch::channel(false);
        *self.shutdown_tx.lock() = Some(tx);
        *self.bound_addr.lock() = Some(local_addr);
        self.start();

        let proxy = Arc::clone(self);
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = rx.changed() => {
                        if *rx.borrow() {
                            break;
                        }
                    }
                    accepted = listener.accept() => {
                        if let Ok((stream, _)) = accepted {
                            let p = Arc::clone(&proxy);
                            tokio::spawn(async move {
                                let _ = p.handle_connection(stream).await;
                            });
                        }
                    }
                }
            }
            *proxy.is_running.lock() = false;
            *proxy.bound_addr.lock() = None;
        });

        Ok(local_addr)
    }

    async fn handle_connection(&self, mut client: TcpStream) -> std::io::Result<()> {
        let mut buf = Vec::with_capacity(8192);
        let mut tmp = [0u8; 4096];
        loop {
            let n = client.read(&mut tmp).await?;
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&tmp[..n]);
            if buf.windows(4).any(|w| w == b"\r\n\r\n") || buf.len() >= 65_536 {
                break;
            }
        }
        if buf.is_empty() {
            return Ok(());
        }
        self.total_requests.fetch_add(1, Ordering::Relaxed);

        let header_text = String::from_utf8_lossy(&buf);
        let first_line = header_text.lines().next().unwrap_or_default();
        let parts: Vec<&str> = first_line.split_whitespace().collect();
        if parts.len() < 3 {
            let _ = client
                .write_all(b"HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n")
                .await;
            return Ok(());
        }

        let method = parts[0];
        let target = parts[1];
        let version = parts[2];

        if method.eq_ignore_ascii_case("CONNECT") {
            if self.should_intercept(target) {
                self.intercepted_requests.fetch_add(1, Ordering::Relaxed);
                let tls_cfg = match self.get_or_create_tls_config(target) {
                    Ok(cfg) => cfg,
                    Err(_) => {
                        let _ = client
                            .write_all(b"HTTP/1.1 502 Bad Gateway\r\nConnection: close\r\n\r\n")
                            .await;
                        return Ok(());
                    }
                };
                client
                    .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                    .await?;
                let acceptor = TlsAcceptor::from(tls_cfg);
                let mut tls_stream = match acceptor.accept(client).await {
                    Ok(s) => s,
                    Err(_) => return Ok(()),
                };

                let mut tls_buf = Vec::with_capacity(8192);
                let mut tls_tmp = [0u8; 4096];
                loop {
                    let n = tls_stream.read(&mut tls_tmp).await?;
                    if n == 0 {
                        break;
                    }
                    tls_buf.extend_from_slice(&tls_tmp[..n]);
                    if tls_buf.windows(4).any(|w| w == b"\r\n\r\n") || tls_buf.len() >= 65_536 {
                        break;
                    }
                }
                if tls_buf.is_empty() {
                    return Ok(());
                }

                let inner_header = String::from_utf8_lossy(&tls_buf);
                let inner_first = inner_header.lines().next().unwrap_or_default();
                let inner_parts: Vec<&str> = inner_first.split_whitespace().collect();
                if inner_parts.len() < 3 {
                    let _ = tls_stream
                        .write_all(b"HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n")
                        .await;
                    return Ok(());
                }

                let inner_method = inner_parts[0];
                let (_, inner_path) = parse_http_target(inner_parts[1], &inner_header);
                let inner_version = inner_parts[2];
                let port = self.router_target_port();
                let upstream_addr = format!("127.0.0.1:{}", port);
                let rewrite_host = format!("127.0.0.1:{}", port);

                let mut upstream = match TcpStream::connect(&upstream_addr).await {
                    Ok(s) => s,
                    Err(_) => {
                        let _ = tls_stream
                            .write_all(b"HTTP/1.1 502 Bad Gateway\r\nConnection: close\r\n\r\n")
                            .await;
                        return Ok(());
                    }
                };

                let rewritten = rewrite_http_request(
                    &tls_buf,
                    inner_method,
                    &inner_path,
                    inner_version,
                    &rewrite_host,
                );
                upstream.write_all(&rewritten).await?;
                let _ = tokio::io::copy_bidirectional(&mut tls_stream, &mut upstream).await;
                return Ok(());
            }

            self.tunneled_requests.fetch_add(1, Ordering::Relaxed);
            let upstream_addr = if target.contains(':') {
                target.to_string()
            } else {
                format!("{}:443", target)
            };

            match TcpStream::connect(&upstream_addr).await {
                Ok(mut upstream) => {
                    client
                        .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                        .await?;
                    let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
                }
                Err(_) => {
                    let _ = client
                        .write_all(b"HTTP/1.1 502 Bad Gateway\r\nConnection: close\r\n\r\n")
                        .await;
                }
            }
            return Ok(());
        }

        let (host_with_port, rel_path) = parse_http_target(target, &header_text);
        if host_with_port.is_empty() {
            let _ = client
                .write_all(b"HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n")
                .await;
            return Ok(());
        }

        let (upstream_addr, rewrite_host) = if self.should_intercept(&host_with_port) {
            self.intercepted_requests.fetch_add(1, Ordering::Relaxed);
            let port = self.router_target_port();
            (format!("127.0.0.1:{}", port), format!("127.0.0.1:{}", port))
        } else {
            self.tunneled_requests.fetch_add(1, Ordering::Relaxed);
            let addr = if host_with_port.contains(':') {
                host_with_port.clone()
            } else {
                format!("{}:80", host_with_port)
            };
            (addr, host_with_port)
        };

        let mut upstream = match TcpStream::connect(&upstream_addr).await {
            Ok(s) => s,
            Err(_) => {
                let _ = client
                    .write_all(b"HTTP/1.1 502 Bad Gateway\r\nConnection: close\r\n\r\n")
                    .await;
                return Ok(());
            }
        };

        let rewritten = rewrite_http_request(&buf, method, &rel_path, version, &rewrite_host);
        upstream.write_all(&rewritten).await?;
        let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
        Ok(())
    }
}

fn parse_http_target(target: &str, headers: &str) -> (String, String) {
    if let Some(rest) = target
        .strip_prefix("http://")
        .or_else(|| target.strip_prefix("https://"))
    {
        if let Some(idx) = rest.find('/') {
            return (rest[..idx].to_string(), rest[idx..].to_string());
        }
        return (rest.to_string(), "/".to_string());
    }
    for line in headers.lines().skip(1) {
        if line.is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("host") {
                return (v.trim().to_string(), target.to_string());
            }
        }
    }
    (String::new(), target.to_string())
}

fn rewrite_http_request(
    raw: &[u8],
    method: &str,
    path: &str,
    version: &str,
    new_host: &str,
) -> Vec<u8> {
    let sep = b"\r\n\r\n";
    let (head_bytes, body_bytes) = if let Some(pos) = raw.windows(4).position(|w| w == sep) {
        (&raw[..pos], &raw[pos + 4..])
    } else {
        (raw, &[][..])
    };
    let head_str = String::from_utf8_lossy(head_bytes);
    let mut out = format!("{} {} {}\r\n", method, path, version);
    let mut saw_host = false;
    for line in head_str.lines().skip(1) {
        if let Some((k, _)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("host") {
                out.push_str(&format!("Host: {}\r\n", new_host));
                saw_host = true;
                continue;
            }
            if k.trim().eq_ignore_ascii_case("proxy-connection") {
                continue;
            }
        }
        out.push_str(line);
        out.push_str("\r\n");
    }
    if !saw_host && !new_host.is_empty() {
        out.push_str(&format!("Host: {}\r\n", new_host));
    }
    out.push_str("\r\n");
    let mut bytes = out.into_bytes();
    bytes.extend_from_slice(body_bytes);
    bytes
}

const HOSTS_BLOCK_BEGIN: &str = "# BEGIN DARDCOR-MITM";
const HOSTS_BLOCK_END: &str = "# END DARDCOR-MITM";

pub fn build_hosts_redirect_entries(hosts: &[String], target_ip: &str) -> Vec<String> {
    hosts
        .iter()
        .map(|h| h.split(':').next().unwrap_or(h).trim().to_lowercase())
        .filter(|h| !h.is_empty())
        .map(|h| format!("{} {}", target_ip.trim(), h))
        .collect()
}

pub fn remove_hosts_redirect_block(existing: &str) -> String {
    let mut out = Vec::new();
    let mut inside = false;
    for line in existing.lines() {
        let trimmed = line.trim();
        if trimmed == HOSTS_BLOCK_BEGIN {
            inside = true;
            continue;
        }
        if trimmed == HOSTS_BLOCK_END {
            inside = false;
            continue;
        }
        if !inside {
            out.push(line);
        }
    }
    let mut joined = out.join("\n");
    if !joined.is_empty() && !joined.ends_with('\n') {
        joined.push('\n');
    }
    joined
}

pub fn apply_hosts_redirect_block(existing: &str, hosts: &[String], target_ip: &str) -> String {
    let mut base = remove_hosts_redirect_block(existing);
    let entries = build_hosts_redirect_entries(hosts, target_ip);
    if entries.is_empty() {
        return base;
    }
    if !base.is_empty() && !base.ends_with('\n') {
        base.push('\n');
    }
    base.push_str(HOSTS_BLOCK_BEGIN);
    base.push('\n');
    for entry in entries {
        base.push_str(&entry);
        base.push('\n');
    }
    base.push_str(HOSTS_BLOCK_END);
    base.push('\n');
    base
}
