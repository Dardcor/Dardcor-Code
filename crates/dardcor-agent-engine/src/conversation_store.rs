/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};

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
    access_order: VecDeque<String>,
}

impl ConversationStore {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            conversations: HashMap::new(),
            access_order: VecDeque::new(),
        }
    }

    pub fn add(&mut self, response_id: &str, conv: StoredConversation) {
        if self.capacity == 0 {
            return;
        }

        if !self.conversations.contains_key(response_id)
            && self.conversations.len() >= self.capacity
        {
            if let Some(oldest) = self.access_order.pop_front() {
                self.conversations.remove(&oldest);
            }
        }

        self.conversations.insert(response_id.to_string(), conv);
        self.access_order.retain(|k| k != response_id);
        self.access_order.push_back(response_id.to_string());
    }

    pub fn get(&mut self, response_id: &str) -> Option<&StoredConversation> {
        if self.conversations.contains_key(response_id) {
            self.access_order.retain(|k| k != response_id);
            self.access_order.push_back(response_id.to_string());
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
        }
        self.access_order
            .retain(|key| self.conversations.contains_key(key));

        count
    }

    pub fn count(&self) -> usize {
        self.conversations.len()
    }
}

#[cfg(test)]
mod boundary_tests {
    use super::*;

    #[test]
    fn zero_capacity_does_not_retain_conversations() {
        let mut store = ConversationStore::new(0);
        store.add(
            "response",
            StoredConversation {
                session_id: "session".into(),
                response_id: "response".into(),
                messages: Vec::new(),
                created_at_ms: 0,
            },
        );

        assert_eq!(store.count(), 0);
        assert!(store.get("response").is_none());
    }

    #[test]
    fn get_refreshes_lru_order_before_capacity_eviction() {
        let conversation = |session: &str, response: &str| StoredConversation {
            session_id: session.into(),
            response_id: response.into(),
            messages: Vec::new(),
            created_at_ms: 0,
        };
        let mut store = ConversationStore::new(2);
        store.add("first", conversation("s", "first"));
        store.add("second", conversation("s", "second"));
        assert!(store.get("first").is_some());
        store.add("first", conversation("s", "first-updated"));
        assert_eq!(store.get("first").unwrap().response_id, "first-updated");

        store.add("third", conversation("s", "third"));

        assert!(store.get("first").is_some());
        assert!(store.get("second").is_none());
        assert!(store.get("third").is_some());
    }
}
