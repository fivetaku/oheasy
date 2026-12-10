//! AC-02.x 위험 카드 확인 토큰.
mod common;
use common::*;
use serde_json::{json, Value};

fn setup(tag: &str, kind: &str) -> (Mock, Home) {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs_f64() + 60.0;
    let items = json!([{"seq": 7, "role": "agent_request", "state": "pending", "at": t,
                        "request": {"kind": kind, "question": "결제할까요?", "options": [{"label": "1. 네"}, {"label": "2. 아니요"}]}}]);
    let m = Mock::start(pickle_route(items));
    let h = Home::new(tag);
    h.plant_session(3600.0);
    h.json(&m.base, &["poll"]);
    (m, h)
}

fn posts(m: &Mock) -> usize {
    m.count(|r| r.method == "POST" && r.path.contains("/messages"))
}

#[test]
fn confirm_required_without_token() {
    let (m, h) = setup("cf1", "payment");
    let (code, out, _) = h.run(&m.base, &["answer", "1"]);
    let v: Value = serde_json::from_str(out.trim()).unwrap();
    assert_ne!(code, 0);
    assert_eq!(v["error"], "confirm_required", "{v}");
    assert_eq!(posts(&m), 0, "서버로 답이 나가면 안 됨");
}

#[test]
fn confirm_token_once_and_bound() {
    let (m, h) = setup("cf2", "approval");
    let issue = |ans: &str| h.json(&m.base, &["confirm-issue", "--to", "pickle", "--card", "7", "--answer", ans])["confirm"].as_str().unwrap().to_string();
    // 다른 답에 쓰면 거부
    let t1 = issue("1");
    let (c, o, _) = h.run(&m.base, &["answer", "--confirm", &t1, "2"]);
    assert_ne!(c, 0, "{o}");
    assert!(o.contains("confirm_mismatch"));
    // 맞는 답은 한 번 성공
    let t2 = issue("1");
    let ok = h.json(&m.base, &["answer", "--confirm", &t2, "1"]);
    assert_eq!(ok["sent"], true, "{ok}");
    assert_eq!(posts(&m), 1);
    // 같은 토큰 재사용은 거부(카드가 다시 열린 상황을 가정해 폴링 후)
    h.json(&m.base, &["poll"]);
    let (c, o, _) = h.run(&m.base, &["answer", "--confirm", &t2, "1"]);
    assert!(c != 0 || o.contains("\"sent\":true") == false || o.contains("confirm_used"), "{o}");
    // 만료: 기록의 exp를 과거로 돌려 확인
    let t3 = issue("1");
    for e in std::fs::read_dir(h.dir.join("confirm")).unwrap().flatten() {
        let mut v: Value = serde_json::from_str(&std::fs::read_to_string(e.path()).unwrap()).unwrap();
        if v["used"] == false {
            v["exp"] = json!(0.0);
            std::fs::write(e.path(), v.to_string()).unwrap();
        }
    }
    let (_, o, _) = h.run(&m.base, &["answer", "--confirm", &t3, "1"]);
    assert!(o.contains("confirm_expired") || o.contains("confirm_used"), "{o}");
}

#[test]
fn confirm_choice_needs_no_token() {
    let (m, h) = setup("cf3", "choice");
    let ok = h.json(&m.base, &["answer", "2"]);
    assert_eq!(ok["sent"], true, "{ok}");
    assert_eq!(posts(&m), 1);
    assert_eq!(h.json(&m.base, &["answer-check"])["gated"], false);
}
