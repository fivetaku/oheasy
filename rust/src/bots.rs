//! 피클 밖의 봇 어댑터로 나누어 보내는 곳. 각 봇은 보내기(send)·받기(poll)·로그인 상태만 맞추면
//! 원장·기다리기·늦은 답 알림·패널은 core가 봇과 상관없이 처리한다.

use serde_json::{json, Value};

/// 이 봇에 로그인돼 있는가.
pub fn logged_in(bot: &str) -> bool {
    match bot {
        "muse" => crate::muse_cli::logged_in(),
        "grok" => crate::grok_cli::logged_in(),
        _ => false,
    }
}

/// 새 메시지를 받아 원장에 붙인다. 결과는 core::poll과 같은 모양({"new": n} 또는 {"error": ...}).
pub fn poll(bot: &str) -> Result<Value, String> {
    match bot {
        "muse" => crate::muse_cli::poll(),
        "grok" => crate::grok_cli::poll(),
        _ => Err(format!("unknown_bot {bot}")),
    }
}

pub fn send(bot: &str, text: &str, source: &str, ledger_text: Option<&str>) -> Value {
    match bot {
        "muse" => crate::muse_cli::send(text, source, ledger_text),
        "grok" => crate::grok_cli::send(text, source, ledger_text),
        _ => json!({"sent": false, "error": "unknown_bot"}),
    }
}
