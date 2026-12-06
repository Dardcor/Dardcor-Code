/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversationMessage {
    pub role: String,
    pub content: String,
    pub timestamp_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredConversation {
    pub session_id: String,
    pub response_id: String,
    pub messages: Vec<ConversationMessage>,
    pub created_at_ms: u64,
}

pub struct ConversationStore {
    capacity: usize,
    conversations: HashMap<String, StoredConversation>,
    access_order: Vec<String>,
}

impl ConversationStore {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            conversations: HashMap::new(),
            access_order: Vec::new(),
        }
    }

    pub fn add(&mut self, response_id: &str, conv: StoredConversation) {
        if self.conversations.len() >= self.capacity && !self.conversations.contains_key(response_id) {
            if let Some(oldest) = self.access_order.first().cloned() {
                self.conversations.remove(&oldest);
                self.access_order.retain(|k| k != &oldest);
            }
        }

        self.conversations.insert(response_id.to_string(), conv);
        self.access_order.retain(|k| k != response_id);
        self.access_order.push(response_id.to_string());
    }

    pub fn get(&mut self, response_id: &str) -> Option<&StoredConversation> {
        if self.conversations.contains_key(response_id) {
            self.access_order.retain(|k| k != response_id);
            self.access_order.push(response_id.to_string());
            self.conversations.get(response_id)
        } else {
            None
        }
    }

    pub fn cleanup_session(&mut self, session_id: &str) -> usize {
        let to_remove: Vec<String> = self
            .conversations
            .iter()
            .filter(|(_, conv)| conv.session_id == session_id)
            .map(|(k, _)| k.clone())
            .collect();

        let count = to_remove.len();
        for key in &to_remove {
            self.conversations.remove(key);
            self.access_order.retain(|k| k != key);
        }

        count
    }

    pub fn count(&self) -> usize {
        self.conversations.len()
    }
}
