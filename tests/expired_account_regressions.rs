//! Regression tests for expired saved-account detection and login blocking.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use zalo_rust::account_manager::{
    is_saved_account_expired_in, list_saved_accounts_in, switch_to_account_in,
};
use zalo_rust::session::Session;

static NEXT_DIR_ID: AtomicU64 = AtomicU64::new(1);

struct TempDataDir(PathBuf);

impl TempDataDir {
    fn new(label: &str) -> Self {
        let id = NEXT_DIR_ID.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "ctdozlite_expired_acc_{label}_{}_{id}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("accounts")).expect("create temp accounts dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDataDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write_snapshot(dir: &Path, uin: &str, name: &str, expired_at: Option<u64>) {
    let payload = serde_json::json!({
        "login": {
            "uin": uin,
            "display_name": name,
            "phone": "0900000001",
            "zpw_sek": "sek_token",
        },
        "zpw_sek": "sek_token",
        "expired_at": expired_at,
    });
    std::fs::write(
        dir.join("accounts").join(format!("{uin}.json")),
        serde_json::to_vec_pretty(&payload).expect("serialize snapshot"),
    )
    .expect("write snapshot");
}

#[test]
fn list_saved_accounts_marks_expired_when_snapshot_has_expired_at() {
    let dir = TempDataDir::new("list_expired");
    write_snapshot(dir.path(), "100001", "Expired User", Some(1_700_000_000));

    let accounts = list_saved_accounts_in(dir.path(), "");
    assert_eq!(accounts.len(), 1);
    assert_eq!(accounts[0].uin, "100001");
    assert!(accounts[0].is_expired);
}

#[test]
fn list_saved_accounts_keeps_active_when_snapshot_has_null_expired_at() {
    let dir = TempDataDir::new("list_active");
    write_snapshot(dir.path(), "100002", "Active User", None);

    let accounts = list_saved_accounts_in(dir.path(), "100002");
    assert_eq!(accounts.len(), 1);
    assert_eq!(accounts[0].uin, "100002");
    assert!(accounts[0].is_current);
    assert!(!accounts[0].is_expired);
}

#[test]
fn is_saved_account_expired_returns_true_when_snapshot_marked_expired() {
    let dir = TempDataDir::new("check_expired");
    write_snapshot(dir.path(), "100003", "Expired User", Some(1_700_000_123));

    assert!(is_saved_account_expired_in(dir.path(), "100003"));
}

#[test]
fn is_saved_account_expired_returns_false_when_snapshot_missing_or_invalid_uin() {
    let dir = TempDataDir::new("check_missing");

    assert!(!is_saved_account_expired_in(dir.path(), "999999"));
    assert!(!is_saved_account_expired_in(dir.path(), "../evil"));
}

#[test]
fn switch_to_account_rejects_and_preserves_session_when_target_is_expired() {
    let dir = TempDataDir::new("switch_expired");
    write_snapshot(dir.path(), "200001", "Current Active", None);
    write_snapshot(dir.path(), "200002", "Target Expired", Some(1_700_000_555));

    let active_session = std::fs::read_to_string(dir.path().join("accounts").join("200001.json"))
        .expect("read active snapshot");
    std::fs::write(dir.path().join("session.json"), &active_session).expect("write session.json");

    let err = switch_to_account_in(dir.path(), "200001", "200002")
        .expect_err("switching to an expired saved account must fail");
    assert!(
        err.to_string().contains("hết hạn"),
        "unexpected error: {err}"
    );

    let after = std::fs::read_to_string(dir.path().join("session.json")).expect("read session.json");
    assert_eq!(after, active_session);
}

#[test]
fn switch_to_account_succeeds_when_target_is_not_expired() {
    let dir = TempDataDir::new("switch_valid");
    write_snapshot(dir.path(), "300001", "Account One", None);
    write_snapshot(dir.path(), "300002", "Account Two", None);

    let err_or_ok = switch_to_account_in(dir.path(), "300001", "300002");
    assert!(err_or_ok.is_ok(), "expected valid switch, got: {err_or_ok:?}");

    let restored_raw =
        std::fs::read_to_string(dir.path().join("session.json")).expect("read restored session");
    let restored = zalo_rust::session_vault::open_session_json(&restored_raw)
        .expect("decrypt restored session");
    assert!(restored.plaintext.contains("\"300002\""));
}

#[test]
fn session_mark_expired_and_clear_expired_round_trip_through_snapshot() {
    let dir = TempDataDir::new("session_roundtrip");
    let snapshot_path = dir.path().join("accounts").join("400001.json");
    let snapshot_str = snapshot_path.to_str().expect("utf8 path");

    let mut session = Session::new(false, false, false).expect("create session");
    session.login = Some(zalo_rust::session::LoginInfo {
        uin: "400001".into(),
        display_name: "Roundtrip".into(),
        zpw_sek: "sek_abc".into(),
        ..Default::default()
    });
    session.set_zpw_sek("sek_abc".into());
    session.mark_expired();
    session.save_to_file(snapshot_str).expect("save expired");

    assert!(is_saved_account_expired_in(dir.path(), "400001"));
    let listed = list_saved_accounts_in(dir.path(), "");
    assert_eq!(listed.len(), 1);
    assert!(listed[0].is_expired);

    session.clear_expired();
    session.save_to_file(snapshot_str).expect("save refreshed");

    assert!(!is_saved_account_expired_in(dir.path(), "400001"));
    let listed = list_saved_accounts_in(dir.path(), "");
    assert!(!listed[0].is_expired);
}
