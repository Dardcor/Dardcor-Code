/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use crate::window::WindowConfig;
use crate::workbench::{create_unified_app, WorkbenchState};
use std::net::SocketAddr;
use std::path::PathBuf;

pub struct DardcorApp {
    config: WindowConfig,
    port: u16,
    workspace_root: PathBuf,
}

impl DardcorApp {
    pub fn new(config: WindowConfig, port: u16) -> Self {
        let workspace_root = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        Self {
            config,
            port,
            workspace_root,
        }
    }

    pub fn with_workspace(mut self, root: PathBuf) -> Self {
        self.workspace_root = root;
        self
    }

    pub fn config(&self) -> &WindowConfig {
        &self.config
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn workspace_root(&self) -> &PathBuf {
        &self.workspace_root
    }

    pub async fn start_background_router(&self) -> Result<SocketAddr, Box<dyn std::error::Error>> {
        let addr = SocketAddr::from(([127, 0, 0, 1], self.port));
        let state = WorkbenchState::open(self.workspace_root.clone());
        let app = create_unified_app(state);
        let listener = tokio::net::TcpListener::bind(addr).await?;
        let local_addr = listener.local_addr()?;

        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        Ok(local_addr)
    }

    pub async fn run_blocking(&self) -> Result<(), Box<dyn std::error::Error>> {
        let addr = SocketAddr::from(([127, 0, 0, 1], self.port));
        let state = WorkbenchState::open(self.workspace_root.clone());
        let app = create_unified_app(state);
        let listener = tokio::net::TcpListener::bind(addr).await?;
        let local = listener.local_addr()?;
        println!(
            "[Dardcor Code] Unified Native Rust IDE:      http://{}/ide",
            local
        );
        println!(
            "[Dardcor Code] Router Dashboard & 148 providers:    http://{}/",
            local
        );
        println!(
            "[Dardcor Code] OpenAI/Anthropic API Base:    http://{}/v1",
            local
        );
        axum::serve(listener, app).await?;
        Ok(())
    }
}
