use zalo_rust::chat::{merge_thread_into, ChatMessage, Thread};
use zalo_rust::store::{normalize_ts_ms, persist_threads, MessageStore, StoredMessage};

fn make_msg(id: &str, text: &str, ts: i64) -> ChatMessage {
    ChatMessage {
        id: id.to_string(),
        sender: "User".to_string(),
        text: text.to_string(),
        time: String::new(),
        is_outgoing: false,
        ts,
        ..Default::default()
    }
}

#[test]
fn normalize_ts_ms_converts_seconds_when_below_millisecond_threshold() {
    assert_eq!(normalize_ts_ms(1_796_982_000), 1_796_982_000_000);
    assert_eq!(normalize_ts_ms(1_796_982_000_123), 1_796_982_000_123);
    assert_eq!(normalize_ts_ms(0), 0);
}

#[test]
fn messages_for_returns_newest_when_db_has_mixed_seconds_and_milliseconds_ts() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("hist.db");
    let mut store = MessageStore::open(db_path.to_str().expect("utf8")).expect("open");

    // Older message stored in milliseconds (13 digits).
    let old_ms = StoredMessage {
        msg_id: "100".into(),
        thread_id: "t1".into(),
        sender_id: "u1".into(),
        sender_name: "U1".into(),
        text: "old ms".into(),
        msg_type: "chat.text".into(),
        ts: 1_700_000_000_000,
        is_outgoing: false,
        raw_json: String::new(),
    };
    // Newer message passed in seconds (10 digits).
    let new_sec = StoredMessage {
        msg_id: "200".into(),
        thread_id: "t1".into(),
        sender_id: "u1".into(),
        sender_name: "U1".into(),
        text: "new sec".into(),
        msg_type: "chat.text".into(),
        ts: 1_796_982_000,
        is_outgoing: false,
        raw_json: String::new(),
    };
    store.upsert_message(&old_ms).expect("upsert old");
    store.upsert_message(&new_sec).expect("upsert new");

    let latest = store.messages_for("t1", 1).expect("messages_for");
    assert_eq!(latest.len(), 1);
    assert_eq!(latest[0].msg_id, "200");
    assert_eq!(latest[0].ts, 1_796_982_000_000);
}

#[test]
fn upsert_message_updates_zero_ts_when_conflict_arrives_with_valid_ts() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("hist.db");
    let mut store = MessageStore::open(db_path.to_str().expect("utf8")).expect("open");

    let zero_ts = StoredMessage {
        msg_id: "300".into(),
        thread_id: "t1".into(),
        sender_id: "u1".into(),
        sender_name: "U1".into(),
        text: "hello".into(),
        msg_type: "chat.text".into(),
        ts: 0,
        is_outgoing: false,
        raw_json: String::new(),
    };
    store.upsert_message(&zero_ts).expect("insert zero ts");

    let valid_ts = StoredMessage {
        ts: 1_796_982_500,
        ..zero_ts
    };
    store.upsert_message(&valid_ts).expect("update valid ts");

    let rows = store.messages_for("t1", 5).expect("messages_for");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].ts, 1_796_982_500_000);
}

#[test]
fn merge_thread_into_sorts_mixed_ts_and_updates_preview_when_synced() {
    let mut target = Thread {
        id: "t1".into(),
        name: "Peer".into(),
        messages: vec![make_msg("1", "old", 1_700_000_000_000)],
        ..Default::default()
    };
    let incoming = Thread {
        id: "t1".into(),
        name: "Peer".into(),
        messages: vec![make_msg("2", "newest synced", 1_796_982_000)],
        ..Default::default()
    };
    merge_thread_into(&mut target, incoming, true);
    assert_eq!(target.messages.len(), 2);
    assert_eq!(target.messages[1].id, "2");
    assert_eq!(target.messages[1].ts, 1_796_982_000_000);
    assert_eq!(target.preview, "newest synced");
}

#[test]
fn persist_threads_and_reopen_preserves_newest_synced_messages_when_exiting() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("hist.db");
    let db_str = db_path.to_str().expect("utf8");

    {
        let mut store = MessageStore::open(db_str).expect("open");
        let mut msgs = Vec::new();
        for i in 0..25 {
            msgs.push(make_msg(
                &format!("{}", 1000 + i),
                &format!("msg {i}"),
                1_700_000_000_000 + i * 1000,
            ));
        }
        let thread = Thread {
            id: "t1".into(),
            name: "Peer".into(),
            messages: msgs,
            ..Default::default()
        };
        persist_threads(&mut store, &[thread]).expect("persist");
    }

    let mut reopened = vec![Thread {
        id: "t1".into(),
        name: "Peer".into(),
        ..Default::default()
    }];
    zalo_rust::store::load_history_into_threads(db_str, &mut reopened, MessageStore::PRELOAD_MSGS);
    assert_eq!(reopened[0].messages.len(), MessageStore::PRELOAD_MSGS);
    assert_eq!(reopened[0].messages.last().expect("last").id, "1024");
    assert_eq!(reopened[0].messages.first().expect("first").id, "1005");
}

#[test]
fn open_upgrades_legacy_v8_db_without_cli_msg_id_when_migrating_to_v9() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("legacy_v8.db");
    let db_str = db_path.to_str().expect("utf8");

    {
        let _store = MessageStore::open(db_str).expect("seed db");
    }
    {
        let conn = rusqlite::Connection::open(&db_path).expect("raw open");
        conn.execute_batch(
            "DROP INDEX IF EXISTS idx_messages_thread_cli;
             ALTER TABLE messages DROP COLUMN cli_msg_id;
             DROP TABLE IF EXISTS storage_meta;
             PRAGMA user_version = 8;",
        )
        .expect("simulate legacy v8");
    }

    let mut store = MessageStore::open(db_str).expect("upgrade to v9");
    let inserted = store
        .upsert_message(&StoredMessage {
            msg_id: "9001".into(),
            thread_id: "t1".into(),
            sender_id: "u1".into(),
            sender_name: "Peer".into(),
            text: "hello".into(),
            msg_type: "text".into(),
            ts: 1_700_000_000,
            is_outgoing: false,
            raw_json: r#"{"cliMsgId":"1700000000"}"#.into(),
        })
        .expect("upsert after v9 upgrade");
    assert!(inserted);
}

#[test]
fn open_repairs_v9_db_without_cli_msg_id_when_schema_version_matches() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("broken_v9.db");
    let db_str = db_path.to_str().expect("utf8");

    {
        let _store = MessageStore::open(db_str).expect("seed db");
    }
    {
        let conn = rusqlite::Connection::open(&db_path).expect("raw open");
        conn.execute_batch(
            "DROP INDEX IF EXISTS idx_messages_thread_cli;
             ALTER TABLE messages DROP COLUMN cli_msg_id;
             DROP TABLE IF EXISTS storage_meta;
             PRAGMA user_version = 9;",
        )
        .expect("simulate v9 without cli_msg_id");
    }

    let mut store = MessageStore::open(db_str).expect("repair v9");
    let inserted = store
        .upsert_message(&StoredMessage {
            msg_id: "9002".into(),
            thread_id: "t1".into(),
            sender_id: "u1".into(),
            sender_name: "Peer".into(),
            text: "hello".into(),
            msg_type: "text".into(),
            ts: 1_700_000_000,
            is_outgoing: false,
            raw_json: r#"{"cliMsgId":"1700000001"}"#.into(),
        })
        .expect("upsert after v9 repair");
    assert!(inserted);
    let rows = store.messages_for("t1", 5).expect("messages_for");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].msg_id, "9002");
}
