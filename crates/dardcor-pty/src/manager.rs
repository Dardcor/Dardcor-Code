/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use crate::session::{PtySize, SpawnConfig, TerminalSession};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::Arc;
use uuid::Uuid;

pub struct PtyManager {
    sessions: Mutex<HashMap<String, Arc<TerminalSession>>>,
    default_buffer_capacity: usize,
}

impl PtyManager {
    pub fn new(default_buffer_capacity: usize) -> Self {
        Self {
            sessions: Mutex::new(HashMap::new()),
            default_buffer_capacity,
        }
    }

    pub fn spawn_session(&self, size: Option<PtySize>) -> Arc<TerminalSession> {
        let id = format!("term_{}", Uuid::new_v4().simple());
        let session = Arc::new(TerminalSession::new(
            &id,
            size.unwrap_or_default(),
            self.default_buffer_capacity,
        ));

        let mut lock = self.sessions.lock();
        lock.insert(id, session.clone());
        session
    }

    pub async fn spawn_process(
        &self,
        config: SpawnConfig,
    ) -> std::io::Result<Arc<TerminalSession>> {
        let id = format!("term_{}", Uuid::new_v4().simple());
        let session = TerminalSession::spawn(&id, config, self.default_buffer_capacity).await?;
        let mut lock = self.sessions.lock();
        lock.insert(id, session.clone());
        Ok(session)
    }

    pub fn list_session_ids(&self) -> Vec<String> {
        let lock = self.sessions.lock();
        lock.keys().cloned().collect()
    }

    pub fn get_session(&self, id: &str) -> Option<Arc<TerminalSession>> {
        let lock = self.sessions.lock();
        lock.get(id).cloned()
    }

    pub fn close_session(&self, id: &str) -> bool {
        let mut lock = self.sessions.lock();
        if let Some(session) = lock.remove(id) {
            session.terminate();
            true
        } else {
            false
        }
    }

    pub fn active_session_count(&self) -> usize {
        let lock = self.sessions.lock();
        lock.len()
    }
}
