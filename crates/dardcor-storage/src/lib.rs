/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

pub mod db;

pub use db::{MessageRecord, SessionRecord, StorageDatabase, TokenUsageRecord, ToolExecutionRecord};

pub fn version() -> &'static str {
    "1.0.1"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_version() {
        assert_eq!(version(), "1.0.1");
    }

    #[test]
    fn test_storage_session_and_messages() {
        let db = StorageDatabase::open_in_memory().unwrap();
        let session = db.create_session("sess_123", "Initial Session").unwrap();
        assert_eq!(session.id, "sess_123");

        let msg = MessageRecord {
            id: "msg_1".to_string(),
            session_id: "sess_123".to_string(),
            role: "user".to_string(),
            content: "Hello Dardcor".to_string(),
            timestamp: 1000,
        };
        db.add_message(&msg).unwrap();

        let msgs = db.get_messages("sess_123").unwrap();
        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0].content, "Hello Dardcor");
    }

    #[test]
    fn test_storage_api_keys() {
        let db = StorageDatabase::open_in_memory().unwrap();
        db.set_api_key("openai", "sk-test-key-123").unwrap();
        let key = db.get_api_key("openai").unwrap();
        assert_eq!(key, Some("sk-test-key-123".to_string()));

        let missing = db.get_api_key("nonexistent").unwrap();
        assert_eq!(missing, None);
    }

    #[test]
    fn test_storage_tool_execution() {
        let db = StorageDatabase::open_in_memory().unwrap();
        let record = ToolExecutionRecord {
            id: "exec_1".to_string(),
            session_id: "sess_123".to_string(),
            tool_name: "edit_file".to_string(),
            input_json: "{}".to_string(),
            output_json: "{\"success\":true}".to_string(),
            duration_ms: 45,
            status: "success".to_string(),
        };
        assert!(db.record_tool_execution(&record).is_ok());
    }
}
