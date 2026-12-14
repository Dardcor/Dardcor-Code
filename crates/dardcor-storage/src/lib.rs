/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

pub mod db;

pub use db::{
    MessageRecord, SessionRecord, StorageDatabase, TokenUsageRecord, ToolExecutionRecord,
};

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

    #[test]
    fn test_storage_lists_renames_and_cascades_sessions() {
        let db = StorageDatabase::open_in_memory().unwrap();
        db.create_session("sess_a", "First").unwrap();
        db.create_session("sess_b", "Second").unwrap();
        db.add_message(&MessageRecord {
            id: "msg_a".into(),
            session_id: "sess_a".into(),
            role: "user".into(),
            content: "hi".into(),
            timestamp: 1,
        })
        .unwrap();

        let sessions = db.list_sessions().unwrap();
        assert_eq!(sessions.len(), 2);
        assert!(sessions.iter().any(|s| s.id == "sess_a"));
        assert!(sessions.iter().any(|s| s.id == "sess_b"));

        db.rename_session("sess_a", "Renamed").unwrap();
        assert!(db
            .list_sessions()
            .unwrap()
            .iter()
            .any(|s| s.id == "sess_a" && s.title == "Renamed"));
        assert!(db.rename_session("missing", "x").is_err());

        assert_eq!(db.delete_session("sess_a").unwrap(), 1);
        assert!(db.get_messages("sess_a").unwrap().is_empty());
        assert_eq!(db.list_sessions().unwrap().len(), 1);
    }

    #[test]
    fn test_storage_workspace_state_snapshots() {
        let db = StorageDatabase::open_in_memory().unwrap();
        assert_eq!(db.get_workspace_state("backup:editors").unwrap(), None);

        db.set_workspace_state("backup:editors", "[{\"path\":\"a.rs\"}]")
            .unwrap();
        db.set_workspace_state("backup:editors", "[{\"path\":\"b.rs\"}]")
            .unwrap();
        db.set_workspace_state("backup:view", "{\"zoom\":1}")
            .unwrap();

        assert_eq!(
            db.get_workspace_state("backup:editors").unwrap().unwrap(),
            "[{\"path\":\"b.rs\"}]"
        );
        let backups = db.list_workspace_state("backup:").unwrap();
        assert_eq!(backups.len(), 2);
        assert_eq!(backups[0].0, "backup:editors");
        assert!(db.list_workspace_state("other:").unwrap().is_empty());

        assert_eq!(db.delete_workspace_state("backup:view").unwrap(), 1);
        assert_eq!(db.delete_workspace_state("backup:view").unwrap(), 0);
        assert_eq!(db.list_workspace_state("backup:").unwrap().len(), 1);
    }
}
