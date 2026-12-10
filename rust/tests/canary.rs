//! AC-04.1 카나리: 세션·응답 본문·OTP에 심은 비밀값이 로그·원장·표준 출력·패널 피드에 한 번도 나오지 않는다.
mod common;
use common::*;
use serde_json::json;
use std::sync::Arc;

fn check(home: &Home, outputs: &[String]) {
    let mut found = Vec::new();
    for (p, body) in home.all_files_except_store() {
        let l = leaks(&body);
        if !l.is_empty() {
            found.push(format!("{} {:?}", p.display(), l));
        }
    }
    for (i, o) in outputs.iter().enumerate() {
        let l = leaks(o);
        if !l.is_empty() {
            found.push(format!("output#{i} {:?}", l));
        }
    }
    assert!(found.is_empty(), "카나리 누출: {found:#?}");
}

#[test]
fn canary_normal_flow() {
    // 카드는 '보낸 메시지보다 나중'이어야 열린 카드다 — 시각을 미래로 둔다
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs_f64() + 60.0;
    let items = json!([
        {"seq": 1, "role": "assistant", "text": format!("답입니다 {CANARY_JWT}"), "at": t},
        {"seq": 2, "role": "agent_request", "state": "pending", "at": t + 1.0, "request": {"kind": "otp", "question": "인증번호를 알려 주세요"}},
    ]);
    let m = Mock::start(pickle_route(items));
    let h = Home::new("canary1");
    h.plant_session(3600.0);
    let mut outs = Vec::new();
    for args in [vec!["status"], vec!["send", "안녕"], vec!["poll"], vec!["view"]] {
        let (_, o, e) = h.run(&m.base, &args);
        outs.push(o);
        outs.push(e);
    }
    // 인증번호 카드는 확인 토큰을 받아야 답이 나간다(패널 훅이 사용자 확인 뒤 발급하는 흐름)
    let tok = h.json(&m.base, &["confirm-issue", "--to", "pickle", "--card", "2", "--answer", CANARY_OTP])["confirm"].as_str().unwrap().to_string();
    for args in [vec!["answer", "--confirm", tok.as_str(), CANARY_OTP], vec!["wait", "1"], vec!["read", "--late"]] {
        let (_, o, e) = h.run(&m.base, &args);
        outs.push(o);
        outs.push(e);
    }
    check(&h, &outs);
    // 실제로 OTP는 서버로 갔다(원장에만 안 남김)
    assert!(m.count(|r| r.method == "POST" && r.body.contains(CANARY_OTP)) == 1);
}

#[test]
fn canary_error_paths() {
    // 모든 호출이 비밀값을 담은 오류 본문으로 실패하고, 토큰 갱신도 실패한다
    let route: Route = Arc::new(|_m, _p, _b| {
        (500, json!({"detail": format!("boom login_session_token={CANARY_LST} jwt {CANARY_JWT}"), "echo": CANARY_LST}))
    });
    let m = Mock::start(route);
    let h = Home::new("canary2");
    h.plant_session(-10.0); // 만료 → refresh 경로
    let mut outs = Vec::new();
    for args in [vec!["status"], vec!["send", "x"], vec!["poll"], vec!["view"], vec!["wait", "1"]] {
        let (_, o, e) = h.run(&m.base, &args);
        outs.push(o);
        outs.push(e);
    }
    check(&h, &outs);
}
