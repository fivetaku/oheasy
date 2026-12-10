//! AC-03.x 자격 증명 보관소 이관: 평문 session.json → 보관소(시험에서는 파일 보관소), 메타만 남김, 중단 복구.
mod common;
use common::*;
use serde_json::{json, Value};

fn session_meta(h: &Home) -> String {
    std::fs::read_to_string(h.dir.join("session.json")).unwrap_or_default()
}

#[test]
fn store_migrate_plaintext_session() {
    let m = Mock::start(pickle_route(json!([])));
    let h = Home::new("store1");
    h.plant_session(3600.0);
    assert!(session_meta(&h).contains(CANARY_LST)); // 0.5.3 평문
    let st = h.json(&m.base, &["status"]);
    assert_eq!(st["logged_in"], true, "{st}");
    let meta = session_meta(&h);
    assert!(leaks(&meta).is_empty(), "session.json에 토큰이 남음: {meta}");
    let mv: Value = serde_json::from_str(&meta).unwrap();
    assert_eq!(mv["key"], "pickle-session");
    // 다시 실행해도 그대로 로그인 상태
    assert_eq!(h.json(&m.base, &["status"])["logged_in"], true);
}

#[test]
fn store_fallback_reports_file_kind() {
    let m = Mock::start(pickle_route(json!([])));
    let h = Home::new("store2");
    h.plant_session(3600.0);
    let st = h.json(&m.base, &["status"]);
    assert_eq!(st["store"], "file", "{st}");
    // 파일 보관소는 소유자 전용
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let p = h.dir.join("secrets").join("pickle-session");
        assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::metadata(h.dir.join("secrets")).unwrap().permissions().mode() & 0o777, 0o700);
    }
}

#[test]
fn store_crash_during_migration_recovers() {
    let m = Mock::start(pickle_route(json!([])));
    let h = Home::new("store3");
    h.plant_session(3600.0);
    let (code, _, _) = h.run_env(&m.base, &["status"], &[("OHEASY_TEST_CRASH", "after_store_write")]);
    assert_eq!(code, 86, "강제 종료가 일어나야 함");
    // 다시 실행하면 이관을 마치고 로그인 상태
    let st = h.json(&m.base, &["status"]);
    assert_eq!(st["logged_in"], true, "{st}");
    assert!(leaks(&session_meta(&h)).is_empty());
    // 보관소 사본은 하나뿐(session.json에는 없음)
    let copies = h.all_files_except_store().iter().filter(|(_, b)| !leaks(b).is_empty()).count();
    assert_eq!(copies, 0);
}
