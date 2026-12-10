//! 위험한 카드 답변의 1회용 확인 토큰과 봇별 권한 정책.
//! 선택형 카드가 아닌 확인 요청(승인·결제·인증번호·외부 발송 등)은 정책이 `spend`가 아니면
//! 사용자가 확인해 발급된 토큰(봇·카드·답 해시·60초에 묶임) 없이 보낼 수 없다.
//! 토큰은 패널 훅이 사용자에게 묻고 나서 발급한다. Claude의 도구 호출로 발급하는 길은 훅이 막는다.

use crate::fsutil::{home, now, read_json_file, read_text, write_private};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::PathBuf;

pub const TTL: f64 = 60.0;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Level {
    Read,
    Draft,
    Send,
    Spend,
}

impl Level {
    fn parse(s: &str) -> Option<Level> {
        Some(match s.trim().trim_matches('"') {
            "read" => Level::Read,
            "draft" => Level::Draft,
            "send" => Level::Send,
            "spend" => Level::Spend,
            _ => return None,
        })
    }
    pub fn name(self) -> &'static str {
        match self {
            Level::Read => "read",
            Level::Draft => "draft",
            Level::Send => "send",
            Level::Spend => "spend",
        }
    }
}

fn default_level(bot: &str) -> Level {
    match bot {
        "muse" => Level::Spend, // 오너 결정 A-03: 서버 키가 고정돼 있으면 모두 허용
        _ => Level::Send,
    }
}

pub fn policy_path() -> PathBuf {
    home().join("policy.toml")
}

/// policy.toml의 `[bots.<이름>]` 아래 `level = "..."`만 읽는다.
pub fn level(bot: &str) -> Level {
    let mut cur = String::new();
    for line in read_text(&policy_path()).unwrap_or_default().lines() {
        let l = line.split('#').next().unwrap_or("").trim();
        if let Some(sec) = l.strip_prefix("[bots.").and_then(|x| x.strip_suffix(']')) {
            cur = sec.trim().to_string();
        } else if cur == bot {
            if let Some(v) = l.strip_prefix("level").map(str::trim).and_then(|x| x.strip_prefix('=')) {
                if let Some(lv) = Level::parse(v) {
                    return lv;
                }
            }
        }
    }
    default_level(bot)
}

/// 실제로 적용할 등급: 뮤즈 서버 키가 방금 바뀌었으면(10분) spend를 send로 낮춘다.
pub fn effective_level(bot: &str) -> Level {
    let l = level(bot);
    if bot == "muse" && l == Level::Spend && crate::muse_cli::recently_rotated() {
        Level::Send
    } else {
        l
    }
}

/// 이 카드에 답하려면 확인 토큰이 필요한가.
pub fn gated(bot: &str, card: &Value) -> bool {
    let kind = card.get("card_kind").and_then(Value::as_str).unwrap_or("");
    kind != "choice" && effective_level(bot) < Level::Spend
}

pub fn card_id(card: &Value) -> String {
    match crate::core::entry_id(card) {
        Value::String(s) => s,
        Value::Null => String::new(),
        v => v.to_string(),
    }
}

fn hash(s: &str) -> String {
    Sha256::digest(s.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

fn dir() -> PathBuf {
    home().join("confirm")
}

/// 토큰 발급(패널 훅 전용). 토큰 값은 해시로만 저장한다.
pub fn issue(bot: &str, card: &str, answer: &str) -> Value {
    use rand::RngCore;
    let mut raw = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut raw);
    let token: String = raw.iter().map(|b| format!("{b:02x}")).collect();
    let _ = std::fs::create_dir_all(dir());
    let rec = json!({"bot": bot, "card": card, "answer": hash(answer), "exp": now() + TTL, "used": false});
    match write_private(&dir().join(hash(&token)), &rec) {
        Ok(()) => json!({"confirm": token, "exp_in": TTL}), // 키 이름이 token이면 출력 가림에 걸린다
        Err(e) => json!({"error": e.to_string()}),
    }
}

/// 토큰 검사 후 사용 처리. 성공하면 Ok.
pub fn consume(token: &str, bot: &str, card: &str, answer: &str) -> Result<(), &'static str> {
    let p = dir().join(hash(token));
    let mut rec = read_json_file(&p).ok_or("confirm_invalid")?;
    if rec["used"] == true {
        return Err("confirm_used");
    }
    if rec["exp"].as_f64().unwrap_or(0.0) < now() {
        return Err("confirm_expired");
    }
    if rec["bot"] != bot || rec["card"] != card || rec["answer"] != hash(answer) {
        return Err("confirm_mismatch");
    }
    rec["used"] = json!(true);
    write_private(&p, &rec).map_err(|_| "confirm_write")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn levels_default_and_order() {
        assert_eq!(default_level("muse"), Level::Spend);
        assert_eq!(default_level("pickle"), Level::Send);
        assert!(Level::Send < Level::Spend);
        assert!(!gated("x", &json!({"card_kind": "choice"})));
    }
}
