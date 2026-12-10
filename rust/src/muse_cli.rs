//! 뮤즈 어댑터의 CLI 쪽 연결(로그인 상태·보내기·받기). 프로토콜 구현은 muse 모듈(마일스톤 2·3)에서 채운다.

use serde_json::{json, Value};

pub fn logged_in() -> bool {
    false
}

pub fn poll() -> Result<Value, String> {
    Err("login_required".into())
}

pub fn send(_text: &str, _source: &str, _ledger_text: Option<&str>) -> Value {
    json!({"sent": false, "error": "login_required", "bot": "muse"})
}
