//! oheasy — Claude Code에서 피클에게 일을 시키고 답을 정리하는 CLI (Rust판).
//! 모든 결과는 표준 출력 한 줄 JSON, 진행·안내는 표준 오류. 상태 파일: ~/.oheasy/ (0600).

mod api;
mod core;
mod fsutil;
mod handler;
mod secret;
mod store;

use serde_json::{json, Value};
use std::io::Write;

const HELP: &str = "oheasy — Claude Code에서 피클에게 일을 시키고 답을 정리하는 CLI.

  oheasy status                         로그인·방·원장 상태 (JSON)
  oheasy login                          카카오 로그인(브라우저가 열림 → 로그인만 누르면 끝)
  oheasy login-phone <010번호>          문자 로그인 시작(카카오 가입 계정이면 안내)
  oheasy login-code <인증번호>          문자 로그인 마무리
  oheasy login-finish <리다이렉트주소>  카카오 리다이렉트를 손으로 넘겨 로그인 마무리
  oheasy ask \"<명령>\" [--wait 초]       보내고 답을 기다려 JSON으로(기본 600초, 진행 중이면 최대 3600초까지 연장)
  oheasy send \"<명령>\" [--from 출처]    보내기만
  oheasy wait [초]                      마지막 명령 이후 답을 기다림(진행 중이면 10분씩 자동 연장, 최대 60분)
  oheasy ack-late                       늦은 답 알림을 처리했다고 표시(mod용)
  oheasy read [--late | <id>...]        봇 답 본문을 데이터 펜스로 감싸 읽기(늦은 답 알림은 --late)
  oheasy answer <번호|텍스트>           승인·선택 카드에 답(번호는 선택지 번호)
  oheasy view | poll                    원장 보기 / 새 메시지 받고 보기 (mod 패널용)
  oheasy logout                         세션 폐기
  oheasy version                        버전

모든 출력은 한 줄 JSON. 상태 파일: ~/.oheasy/ (session.json·ledger.jsonl·cursor.json, 0600).";

const LOGIN_NEXT: &str = "로그인이 필요하다. 사용자에게 터미널 명령을 시키지 말고 Claude가 `oheasy login`을 백그라운드로 실행한다 (기본 브라우저에 카카오 로그인이 열림). 사용자에게는 '브라우저에서 카카오 로그인을 누르고, 앱 열기 확인 창이 뜨면 허용해 주세요'만 말한다. 로그인되면 하려던 일을 이어서 한다.";
const NEEDS_LOGIN: &[&str] = &["send", "ask", "wait", "answer", "poll"];

/// 모든 출력은 한 줄 JSON. 나가기 전에 토큰·쿠키 모양의 값을 가린다.
fn out(v: Value) {
    let mut o = std::io::stdout().lock();
    let _ = writeln!(o, "{}", secret::scrub_tokens(&v.to_string()));
}

fn logged_in() -> bool {
    api::sess_path().exists() && core::jwt().is_ok()
}

fn flag(args: &mut Vec<String>, name: &str) -> Option<String> {
    let i = args.iter().position(|a| a == name)?;
    let v = args.get(i + 1).cloned();
    args.drain(i..(i + 2).min(args.len()));
    v
}

fn status() {
    let ok = logged_in();
    let entries = core::ledger(400);
    let cur = core::read_json(&core::cursor_path());
    let snap = core::snapshot(None);
    let open_cards = snap["entries"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|e| core::is_open_card(e))
                .count()
        })
        .unwrap_or(0);
    out(json!({
        "logged_in": ok, "room": cur.get("room"), "cursor_seq": cur.get("seq"), "ledger_entries": entries.len(),
        "open_cards": open_cards, "home": fsutil::home(), "store": api::store_kind(),
        "waiting": core::waiting_path().exists(), "pending_reply": core::pending_cmd_path().exists(),
        "next": if ok { Value::Null } else { json!(LOGIN_NEXT) },
        "engine": "rust", "version": env!("CARGO_PKG_VERSION"),
    }));
}

fn login() {
    if logged_in() {
        return out(json!({"logged_in": true, "already": true}));
    }
    if let Err(e) = api::kakao_start(true) {
        return out(json!({"logged_in": false, "error": e}));
    }
    if let Err(e) = api::kakao_finish(None, 240) {
        return out(json!({"logged_in": false, "error": e}));
    }
    out(json!({"logged_in": logged_in()}));
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = if args.is_empty() { "help".to_string() } else { args.remove(0) };
    if NEEDS_LOGIN.contains(&cmd.as_str()) && !logged_in() {
        return out(json!({"logged_in": false, "error": "not_logged_in", "next": LOGIN_NEXT}));
    }
    match cmd.as_str() {
        "status" => status(),
        "login" => login(),
        "login-phone" => match args.first() {
            Some(p) => out(json!({"sent": api::phone_start(p)})),
            None => out(json!({"error": "번호가 필요합니다"})),
        },
        "login-code" => match args.first() {
            Some(c) => out(json!({"logged_in": api::phone_finish(c)})),
            None => out(json!({"error": "인증번호가 필요합니다"})),
        },
        "login-finish" => match args.first() {
            Some(u) => match api::kakao_finish(Some(u), 0) {
                Ok(()) => out(json!({"logged_in": logged_in()})),
                Err(e) => out(json!({"logged_in": false, "error": e})),
            },
            None => out(json!({"error": "리다이렉트 주소가 필요합니다"})),
        },
        "kakao-callback" => {
            // Windows URL 프로토콜 처리기 진입점: 브라우저가 kakao<키>://oauth?... 를 넘겨준다
            let _ = handler::callback(args.first().map(String::as_str).unwrap_or(""));
        }
        "logout" => {
            api::revoke();
            api::forget();
            let _ = std::fs::remove_file(core::cursor_path());
            out(json!({"logged_out": true}));
        }
        "send" | "ask" => {
            let src = flag(&mut args, "--from").unwrap_or_else(|| "claude".into());
            let wait_s: u64 = flag(&mut args, "--wait").and_then(|w| w.parse().ok()).unwrap_or(core::SLICE);
            let text = args.join(" ").trim().to_string();
            if text.is_empty() {
                return out(json!({"error": "보낼 내용이 없습니다"}));
            }
            let mut r = core::send(&text, &src);
            if cmd == "ask" && r["sent"] == true {
                if let (Value::Object(m), Value::Object(w)) = (&mut r, core::wait(wait_s, 20.0)) {
                    m.extend(w);
                }
            }
            out(r)
        }
        "wait" => out(core::wait(args.first().and_then(|a| a.parse().ok()).unwrap_or(core::SLICE), 20.0)),
        "answer" => {
            if args.is_empty() {
                return out(json!({"error": "번호나 답할 텍스트가 필요합니다"}));
            }
            let text = args.join(" ");
            let card = core::open_card();
            let otp = card.as_ref().map_or(false, |c| matches!(c.get("card_kind").and_then(Value::as_str), Some("otp" | "login" | "code")));
            let masked = format!("otp_answer(len={})", text.chars().count());
            out(core::send_as(&text, "claude", otp.then_some(masked.as_str())))
        }
        "poll" => {
            let r = core::poll();
            out(core::snapshot(Some(r)))
        }
        "view" => out(core::snapshot(None)),
        "ack-late" => out(core::ack_late()),
        "read" => {
            let late = args.iter().any(|a| a == "--late");
            let ids: Vec<String> = args.iter().filter(|a| !a.starts_with("--")).cloned().collect();
            out(core::read(&ids, late))
        }
        "handler-status" => out(json!({"handler": handler::describe()})),
        "handler-selftest" => out(handler::selftest()),
        "version" | "--version" => out(json!({"version": env!("CARGO_PKG_VERSION"), "engine": "rust"})),
        _ => println!("{HELP}"),
    }
}
