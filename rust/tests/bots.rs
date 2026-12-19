//! AC-06.x 봇 고르기(--to)와 봇별 원장, AC-09.4 피클 회귀.
mod common;
use common::*;
use serde_json::{json, Value};

fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs_f64()
}

fn write_ledger(p: &std::path::Path, es: &[Value]) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, es.iter().map(|e| e.to_string() + "\n").collect::<String>()).unwrap();
}

#[test]
fn ledger_compat_053_reads_as_pickle() {
    let m = Mock::start(pickle_route(json!([])));
    let h = Home::new("bots1");
    h.plant_session(3600.0);
    let t = now();
    // 0.5.3이 남긴 원장(bot 칸 없음)
    let old = [
        json!({"kind": "sent", "role": "user", "text": "식당 찾아줘", "source": "claude", "at": t - 30.0, "seq": null, "ok": true}),
        json!({"kind": "reply", "role": "assistant", "text": "3곳 찾았어요", "at": t - 20.0, "seq": 11}),
    ];
    write_ledger(&h.dir.join("ledger.jsonl"), &old);
    let before = std::fs::read_to_string(h.dir.join("ledger.jsonl")).unwrap();
    for args in [vec!["view"], vec!["view", "--to", "pickle"], vec!["--to", "pickle", "view"]] {
        let v = h.json(&m.base, &args);
        let es = v["entries"].as_array().unwrap();
        assert_eq!(es.len(), 2, "{args:?} {v}");
        assert!(es.iter().all(|e| e["bot"] == "pickle"));
        assert_eq!(es[1]["text"], "3곳 찾았어요");
    }
    // --to 없이 보내도 예전처럼 피클로 간다
    let s = h.json(&m.base, &["send", "고마워"]);
    assert_eq!(s["sent"], true, "{s}");
    assert_eq!(m.count(|r| r.method == "POST" && r.path == "/api/rooms/room1/messages"), 1);
    // 예전 줄은 그대로, 새 줄에는 bot 칸
    let after = std::fs::read_to_string(h.dir.join("ledger.jsonl")).unwrap();
    assert!(after.starts_with(&before));
    assert!(after.lines().last().unwrap().contains("\"bot\":\"pickle\""));
}

#[test]
fn view_merge_shows_bots_in_time_order() {
    let m = Mock::start(pickle_route(json!([])));
    let h = Home::new("bots2");
    h.plant_session(3600.0);
    let t = now();
    write_ledger(&h.dir.join("ledger.jsonl"), &[
        json!({"kind": "reply", "role": "assistant", "text": "피클1", "at": t - 30.0, "seq": 1}),
        json!({"kind": "reply", "role": "assistant", "text": "피클2", "at": t - 10.0, "seq": 2}),
    ]);
    write_ledger(&h.dir.join("bots").join("muse").join("ledger.jsonl"), &[
        json!({"kind": "reply", "role": "assistant", "text": "뮤즈1", "at": t - 20.0, "id": "m1", "bot": "muse"}),
    ]);
    let v = h.json(&m.base, &["view"]);
    let es = v["entries"].as_array().unwrap();
    let seq: Vec<(String, String)> = es.iter().map(|e| (e["bot"].as_str().unwrap().into(), e["text"].as_str().unwrap().into())).collect();
    assert_eq!(seq, vec![("pickle".into(), "피클1".into()), ("muse".into(), "뮤즈1".into()), ("pickle".into(), "피클2".into())]);
    // --to muse는 뮤즈만
    let vm = h.json(&m.base, &["view", "--to", "muse"]);
    assert_eq!(vm["entries"].as_array().unwrap().len(), 1);
}

#[test]
fn unknown_bot_lists_supported() {
    let m = Mock::start(pickle_route(json!([])));
    let h = Home::new("bots3");
    let (code, out, _) = h.run(&m.base, &["send", "--to", "foo", "hi"]);
    let v: Value = serde_json::from_str(out.trim()).unwrap();
    assert_eq!(code, 2);
    assert_eq!(v["error"], "unknown_bot");
    assert_eq!(v["bots"], json!(["pickle", "muse", "grok"]));
    assert_eq!(m.count(|_| true), 0);
}

#[test]
fn pickle_ask_flow_unchanged() {
    // 보내기 → 답 받기(완결 답) 흐름이 0.5.3과 같은 모양으로 끝난다
    let t = now() + 60.0;
    let items = json!([{"seq": 5, "role": "assistant", "text": "식당 6곳을 찾았어요. 1) 고깃집 2) 국숫집 3) 분식집 4) 한식당 5) 중식당 6) 일식당 — 위치와 가격대까지 정리했어요.", "at": t}]);
    let m = Mock::start(pickle_route_after_send(items));
    let h = Home::new("bots4");
    h.plant_session(3600.0);
    let (_, out, _) = h.run_env(&m.base, &["ask", "식당 찾아줘", "--wait", "5"], &[]);
    let v: Value = serde_json::from_str(out.trim()).unwrap();
    assert_eq!(v["sent"], true, "{v}");
    assert_eq!(v["status"], "completed", "{v}");
    assert_eq!(v["replies"][0]["bot"], "pickle");
}

#[test]
fn pickle_answer_choice_and_ack_late() {
    let t = now() + 60.0;
    let items = json!([{"seq": 8, "role": "agent_request", "state": "pending", "at": t, "request": {"kind": "choice", "question": "어디?", "options": [{"label": "1. A"}, {"label": "2. B"}]}}]);
    let m = Mock::start(pickle_route(items));
    let h = Home::new("bots5");
    h.plant_session(3600.0);
    h.json(&m.base, &["poll"]);
    assert_eq!(h.json(&m.base, &["answer", "1"])["sent"], true);
    assert_eq!(h.json(&m.base, &["ack-late"])["acked"], true);
}

/// 0.6.1: 패널의 --to 없는 poll은 피클을 받고, 뮤즈 원장까지 합친 보기를 돌려준다(뮤즈 미로그인이면 뮤즈는 받지 않음).
#[test]
fn poll_without_to_merges_all_bots() {
    let m = Mock::start(pickle_route(json!([])));
    let h = Home::new("bots-pollall");
    h.plant_session(3600.0);
    let t = now();
    write_ledger(&h.dir.join("ledger.jsonl"), &[json!({"kind": "reply", "role": "assistant", "text": "피클 답", "at": t - 20.0, "seq": 11})]);
    write_ledger(&h.dir.join("bots/muse/ledger.jsonl"), &[json!({"bot": "muse", "kind": "reply", "role": "assistant", "text": "뮤즈 답", "at": t - 10.0, "seq": 5})]);
    let v = h.json(&m.base, &["poll"]);
    let texts: Vec<&str> = v["entries"].as_array().unwrap().iter().filter_map(|e| e["text"].as_str()).collect();
    assert_eq!(texts, ["피클 답", "뮤즈 답"], "{v}");
    assert!(v.get("error").is_none(), "{v}");
    assert!(m.count(|r| r.path.contains("/history/delta")) >= 1, "피클은 받아야 한다");
    // --to pickle poll은 예전처럼 피클만
    let p = h.json(&m.base, &["--to", "pickle", "poll"]);
    assert!(p["entries"].as_array().unwrap().iter().all(|e| e["bot"] == "pickle"), "{p}");
}

/// 0.7: --to 없이 보내는 명령은 기본 봇으로 간다. 기본은 pickle, config로 바꾼다. 로그인·상태는 영향 없음.
#[test]
fn default_to_routes_send_but_not_login() {
    let m = Mock::start(pickle_route(json!([])));
    let h = Home::new("bots-default");
    h.plant_session(3600.0);
    assert_eq!(h.json(&m.base, &["config"])["default_to"], "pickle");
    let bad = h.run(&m.base, &["config", "default-to", "nope"]);
    assert_eq!(bad.0, 2, "{bad:?}");
    assert_eq!(h.json(&m.base, &["config", "default-to", "muse"])["default_to"], "muse");
    // 뮤즈는 로그인 안 돼 있으므로 --to 없는 send가 뮤즈 로그인 요구로 막혀야 한다(피클로 새지 않음)
    let s = h.json(&m.base, &["send", "안녕"]);
    assert_eq!(s["error"], "login_required", "{s}");
    assert_eq!(s["bot"], "muse");
    assert_eq!(m.count(|r| r.method == "POST" && r.path == "/api/rooms/room1/messages"), 0);
    // 피클은 --to로 그대로 보낼 수 있다
    assert_eq!(h.json(&m.base, &["--to", "pickle", "send", "고마워"])["sent"], true);
    // status(--to 없음)는 피클 상태 + 기본 봇 표시
    let st = h.json(&m.base, &["status"]);
    assert_eq!(st["default_to"], "muse", "{st}");
}

/// 피클이 갱신을 401(app_proof_required)로 거절하면 한 번만 시도하고, 다시 로그인할 때까지 서버를 다시 두드리지 않는다.
#[test]
fn refresh_rejection_stops_retry_storm() {
    use std::sync::Arc;
    let route: Route = Arc::new(|m, p, _b| match (m, p.split('?').next().unwrap_or(p)) {
        ("POST", "/api/login-sessions/refresh") => (401, json!({"detail": "app_proof_required"})),
        _ => (404, json!({"detail": "not_found"})),
    });
    let m = Mock::start(route);
    let h = Home::new("refresh-block");
    h.plant_session(-10.0); // 만료된 토큰 → 갱신 시도
    for _ in 0..3 {
        let _ = h.run(&m.base, &["poll"]);
    }
    let _ = h.run(&m.base, &["status"]);
    assert_eq!(m.count(|r| r.path == "/api/login-sessions/refresh"), 1, "거절 뒤에는 다시 갱신하지 않아야 한다");
    let st = h.json(&m.base, &["status"]);
    assert_eq!(st["logged_in"], false, "{st}");
    assert!(st["refresh_blocked"].as_str().unwrap_or("").contains("app_proof_required"), "{st}");
}
