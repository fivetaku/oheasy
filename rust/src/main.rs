//! oheasy — Claude Code에서 피클에게 일을 시키고 답을 정리하는 CLI (Rust판).
//! 모든 결과는 표준 출력 한 줄 JSON, 진행·안내는 표준 오류. 상태 파일: ~/.oheasy/ (0600).

mod api;
mod bots;
mod muse_cli;
mod grok_cli;
mod confirm;
mod cookies;
mod core;
mod fsutil;
mod handler;
mod muse;
mod secret;
mod store;
mod webview_login;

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
  oheasy fetch --to muse <sandbox://workspace/...> [--out 폴더]  뮤즈가 만든 파일 내려받기(기본 ~/Downloads/oheasy)
  oheasy answer <번호|텍스트>           승인·선택 카드에 답(번호는 선택지 번호)
  oheasy view | poll                    원장 보기 / 새 메시지 받고 보기 (--to 없으면 로그인된 모든 봇 합침, mod 패널용)
  --to <pickle|muse|grok>               어느 봇과 주고받을지(기본 pickle). 모든 명령에 붙일 수 있다
  oheasy config [default-to <봇>]       --to 없이 보낼 때 받는 기본 봇 보기·바꾸기(처음엔 pickle)
  oheasy logout                         세션 폐기
  oheasy login --to muse [--cookie-stdin] 뮤즈 로그인(맥: 브라우저 쿠키, 윈도우: 로그인 창, 안 되면 Cookie 줄 붙여넣기)
  oheasy login --to grok [--bot 이름]   그록봇 연결(맥 Grok Bot 앱 로그인 필요, 보낼 봇 고르기 — 기본은 기본 창구)
  oheasy status --to muse [--deep]      뮤즈 로그인 상태(--deep: 인증·연결·서버 키·healthz까지 확인)
  oheasy version                        버전

모든 출력은 한 줄 JSON. 상태 파일: ~/.oheasy/ (session.json·ledger.jsonl·cursor.json, 0600).";

const LOGIN_NEXT: &str = "로그인이 필요하다. 사용자에게 터미널 명령을 시키지 말고 Claude가 `oheasy login`을 백그라운드로 실행한다 (기본 브라우저에 카카오 로그인이 열림). 사용자에게는 '브라우저에서 카카오 로그인을 누르고, 앱 열기 확인 창이 뜨면 허용해 주세요'만 말한다. 로그인되면 하려던 일을 이어서 한다.";
const DEFAULT_TO_CMDS: &[&str] = &["send", "ask", "wait", "read", "answer", "answer-check", "confirm-issue", "fetch"];
const NEEDS_LOGIN: &[&str] = &["send", "ask", "wait", "answer", "poll", "fetch"];

/// 모든 출력은 한 줄 JSON. 나가기 전에 토큰·쿠키 모양의 값을 가린다.
fn out(v: Value) {
    let mut o = std::io::stdout().lock();
    let _ = writeln!(o, "{}", secret::scrub_tokens(&v.to_string()));
}

fn logged_in() -> bool {
    match core::bot().as_str() {
        "pickle" => api::sess_path().exists() && core::jwt().is_ok(),
        b => bots::logged_in(b),
    }
}

/// 뮤즈처럼 접속이 무거운 봇은 이 간격(초)보다 자주 받지 않는다. 피클은 매번 받는다.
fn poll_every(bot: &str) -> f64 {
    if bot == "pickle" {
        return 0.0;
    }
    std::env::var("OHEASY_POLL_SECS").ok().and_then(|v| v.parse().ok()).unwrap_or(20.0)
}

/// 패널 폴링: 로그인된 봇마다 새 메시지를 받고, 모든 봇을 합친 보기를 돌려준다.
fn poll_all() -> Value {
    let mut new = 0i64;
    let mut errors = serde_json::Map::new();
    for b in core::BOTS {
        let r = core::with_bot(b, || {
            if !logged_in() {
                return None;
            }
            let stamp = core::bot_home().join("last_poll");
            let last: f64 = std::fs::read_to_string(&stamp).ok().and_then(|t| t.trim().parse().ok()).unwrap_or(0.0);
            if crate::fsutil::now() - last < poll_every(b) {
                return None;
            }
            let _ = std::fs::create_dir_all(core::bot_home());
            let _ = std::fs::write(&stamp, crate::fsutil::now().to_string());
            Some(core::poll())
        });
        if let Some(v) = r {
            new += v.get("new").and_then(Value::as_i64).unwrap_or(0);
            if let Some(e) = v.get("error") {
                errors.insert(b.to_string(), e.clone());
            }
        }
    }
    let mut extra = json!({"new": new});
    if !errors.is_empty() {
        // 한 봇의 오류가 다른 봇 보기를 막지 않게 따로 싣는다
        extra["error"] = json!(errors.iter().map(|(b, e)| format!("{b}: {}", e.as_str().map(str::to_string).unwrap_or_else(|| e.to_string()))).collect::<Vec<_>>().join(" / "));
        extra["errors"] = Value::Object(errors);
    }
    core::snapshot_all(Some(extra))
}

fn flag(args: &mut Vec<String>, name: &str) -> Option<String> {
    let i = args.iter().position(|a| a == name)?;
    let v = args.get(i + 1).cloned();
    args.drain(i..(i + 2).min(args.len()));
    v
}

fn status() {
    if core::bot() == "grok" {
        return out(grok_cli::status());
    }
    if core::bot() == "muse" {
        return out(muse_cli::status(std::env::args().any(|a| a == "--deep")));
    }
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
        "refresh_blocked": crate::fsutil::read_json_file(&api::refresh_block_path()).and_then(|b| b.get("code").and_then(Value::as_str).map(String::from)), "default_to": core::default_bot(), "engine": "rust", "version": env!("CARGO_PKG_VERSION"),
    }));
}

fn login() {
    if core::bot() == "grok" {
        let mut a: Vec<String> = std::env::args().collect();
        return out(grok_cli::login(flag(&mut a, "--bot")));
    }
    if core::bot() == "muse" {
        let paste = std::env::args().any(|a| a == "--cookie-stdin").then(|| {
            let mut b = String::new();
            let _ = std::io::Read::read_to_string(&mut std::io::stdin(), &mut b);
            b
        });
        return out(muse_cli::login(paste));
    }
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
    let to_given = args.iter().any(|a| a == "--to");
    // --to <봇>: 어느 봇과 주고받을지(기본 pickle). 명령 앞뒤 어디에 와도 된다
    if let Some(b) = flag(&mut args, "--to") {
        if !core::BOTS.contains(&b.as_str()) {
            out(json!({"error": "unknown_bot", "bot": b, "bots": core::BOTS}));
            std::process::exit(2);
        }
        core::set_bot(&b);
    }
    let cmd = if args.is_empty() { "help".to_string() } else { args.remove(0) };
    // --to가 없으면 주고받는 명령은 기본 봇으로 간다. 로그인·로그아웃·상태·합친 보기는 기본 봇과 상관없다(계정 명령은 --to를 명시)
    if !to_given && DEFAULT_TO_CMDS.contains(&cmd.as_str()) {
        core::set_bot(&core::default_bot());
    }
    // --to 없는 poll은 패널용: 로그인된 봇을 모두 받아 합친 보기를 돌려준다
    if cmd == "poll" && !to_given {
        return out(poll_all());
    }
    if NEEDS_LOGIN.contains(&cmd.as_str()) && !logged_in() {
        if core::bot() != "pickle" {
            return out(json!({"logged_in": false, "error": "login_required", "bot": core::bot(),
                              "next": format!("`oheasy login --to {}`로 로그인한다.", core::bot())}));
        }
        return out(json!({"logged_in": false, "error": "not_logged_in", "next": LOGIN_NEXT}));
    }
    match cmd.as_str() {
        "status" => status(),
        "config" => match (args.first().map(String::as_str), args.get(1)) {
            (Some("default-to"), Some(b)) if core::BOTS.contains(&b.as_str()) => match core::set_default_bot(b) {
                Ok(()) => out(json!({"default_to": b})),
                Err(e) => out(json!({"error": "save_failed", "detail": e.to_string()})),
            },
            (Some("default-to"), Some(b)) => {
                out(json!({"error": "unknown_bot", "bot": b, "bots": core::BOTS}));
                std::process::exit(2);
            }
            _ => out(json!({"default_to": core::default_bot(), "bots": core::BOTS})),
        },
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
        "logout" if core::bot() == "grok" => {
            grok_cli::logout();
            out(json!({"logged_out": true, "bot": "grok"}));
        }
        "logout" if core::bot() == "muse" => {
            muse_cli::logout();
            out(json!({"logged_out": true, "bot": "muse"}));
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
            let token = flag(&mut args, "--confirm");
            if args.is_empty() {
                return out(json!({"error": "번호나 답할 텍스트가 필요합니다"}));
            }
            let text = args.join(" ");
            let card = core::open_card();
            let bot = core::bot();
            if let Some(c) = card.as_ref().filter(|c| confirm::gated(&bot, c)) {
                let cid = confirm::card_id(c);
                let checked = match token.as_deref() {
                    Some(t) => confirm::consume(t, &bot, &cid, &text),
                    None => Err("confirm_required"),
                };
                if let Err(code) = checked {
                    out(json!({"sent": false, "error": code, "card": cid, "card_kind": c.get("card_kind"),
                               "hint": "승인·결제·인증번호 같은 확인 요청은 사용자 확인이 필요하다. 사용자에게 무엇에 어떻게 답할지 묻고, 같은 answer 명령을 다시 실행하면 패널이 사용자에게 확인을 받는다."}));
                    std::process::exit(3);
                }
            }
            if let Some(c) = card.as_ref().filter(|c| bot == "muse" && c.get("card_kind").and_then(Value::as_str) == Some("approval")) {
                return out(muse_cli::decide(c, &text));
            }
            let otp = card.as_ref().map_or(false, |c| matches!(c.get("card_kind").and_then(Value::as_str), Some("otp" | "login" | "code")));
            let masked = format!("otp_answer(len={})", text.chars().count());
            out(core::send_as(&text, "claude", otp.then_some(masked.as_str())))
        }
        "fetch" if core::bot() == "muse" => {
            let dir = flag(&mut args, "--out").map(std::path::PathBuf::from);
            match args.first() {
                Some(u) => out(muse_cli::fetch(u, dir)),
                None => out(json!({"error": "받을 파일 주소(sandbox://workspace/...)가 필요합니다"})),
            }
        }
        "fetch" => out(json!({"error": "fetch는 지금 --to muse만 지원한다"})),
        "muse-pin-probe" if core::bot() == "muse" => out(muse_cli::pin_probe(args.first().and_then(|a| a.parse().ok()).unwrap_or(5))),
        "answer-check" => {
            // 패널 훅용: 지금 열린 카드에 답하려면 확인이 필요한가
            let card = core::open_card();
            let bot = core::bot();
            let gated = card.as_ref().map_or(false, |c| confirm::gated(&bot, c));
            out(json!({"gated": gated, "bot": bot, "level": confirm::level(&bot).name(),
                       "card": card.map(|c| json!({"id": confirm::card_id(&c), "card_kind": c.get("card_kind"), "text": c.get("text"), "options": c.get("options")}))}))
        }
        "confirm-issue" => {
            // 패널 훅 전용(사용자 확인 뒤). Claude의 도구 호출로는 훅이 막는다.
            let bot = core::bot();
            let card = flag(&mut args, "--card").unwrap_or_default();
            let answer = flag(&mut args, "--answer").unwrap_or_default();
            if card.is_empty() {
                return out(json!({"error": "--card가 필요합니다"}));
            }
            out(confirm::issue(&bot, &card, &answer))
        }
        "poll" => {
            let r = core::poll();
            out(core::snapshot(Some(r)))
        }
        // --to가 없으면 모든 봇을 시간순으로 합쳐 보여 준다(패널·웹)
        "view" => out(if std::env::args().any(|a| a == "--to") { core::snapshot(None) } else { core::snapshot_all(None) }),
        "ack-late" => out(core::ack_late_all()),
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
