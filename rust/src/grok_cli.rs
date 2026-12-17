//! 그록봇(Grok Bot) 어댑터. 맥 Grok Bot 앱에 로그인돼 있으면 앱이 저장한 접근 토큰을 풀어 그록봇 서비스에
//! 직접 보내고 대화 기록에서 답을 받는다. 토큰은 메모리에서만 쓰고 저장·출력하지 않는다.
//! 계정 안에 봇이 여럿이라 보낼 봇 하나를 골라 `bots/grok/account.json`에 적어 둔다.

use crate::core::{self, append, bot_home, read_json};
use crate::fsutil::{now, write_private};
use serde_json::{json, Value};
use std::time::Duration;

const SERVICE: &str = "https://api2.cursor.sh/aiserver.v1.GrokBotService/";
const SAFE_STORAGE: &str = "Grok Bot Safe Storage";

pub const NOTICE: &str = "그록봇 연결은 공개되지 않은 앱 내부 통신을 쓰는 비공식 기능이다. 앱 업데이트로 바뀌거나 막힐 수 있다. \
본인 계정·본인 용도로만 쓰고 대량·자동 반복 전송에 쓰지 않는다.";

fn err(code: &str, detail: impl Into<String>) -> Value {
    json!({"error": code, "detail": crate::secret::scrub(&detail.into()), "bot": "grok"})
}

fn app_data() -> std::path::PathBuf {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_else(|| ".".into());
    std::env::var_os("OHEASY_GROK_APP_DATA").map(std::path::PathBuf::from).unwrap_or_else(|| home.join("Library/Application Support/Grok Bot"))
}

fn account_path() -> std::path::PathBuf {
    bot_home().join("account.json")
}

pub fn logged_in() -> bool {
    account_path().exists() && app_data().join("sand-secrets.json").exists()
}

/// 앱 저장소의 접근 토큰. 앱이 갱신하므로 저장하지 않고 읽는다(한 실행 안에서는 캐시, 401 뒤에는 다시 읽음).
fn access_token() -> Result<String, Value> {
    static T: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
    if TOKEN_RESET.swap(false, std::sync::atomic::Ordering::SeqCst) {
        *T.lock().unwrap() = None;
    }
    if let Some(t) = T.lock().unwrap().clone() {
        return Ok(t);
    }
    let t = read_token()?;
    *T.lock().unwrap() = Some(t.clone());
    Ok(t)
}

fn forget_token() {
    // access_token 안의 캐시를 비운다
    TOKEN_RESET.store(true, std::sync::atomic::Ordering::SeqCst);
}

static TOKEN_RESET: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn read_token() -> Result<String, Value> {
    (|| {
        if let Ok(t) = std::env::var("OHEASY_GROK_TOKEN") {
            return Ok(t); // 시험용(가짜 서버)
        }
        if !cfg!(target_os = "macos") {
            return Err("unsupported_os: 그록봇 연결은 지금 맥에서만 된다".into());
        }
        let raw = std::fs::read_to_string(app_data().join("sand-secrets.json")).map_err(|_| "app_not_logged_in: Grok Bot 앱에 한 번 로그인해야 한다".to_string())?;
        let sec: Value = serde_json::from_str(&raw).map_err(|_| "app_format: 앱 저장소 형식을 읽지 못했다".to_string())?;
        let accts: Value = sec.get("cursor-accounts").and_then(Value::as_str).and_then(|s| serde_json::from_str(s).ok()).ok_or("app_format: 계정 정보가 없다")?;
        let active = accts.get("active").and_then(Value::as_str).unwrap_or("");
        let enc = accts.pointer(&format!("/accounts/{active}/cursor-access-token")).and_then(Value::as_str).ok_or("app_not_logged_in: 앱에 접근 토큰이 없다")?;
        use base64::Engine;
        let bytes = base64::engine::general_purpose::STANDARD.decode(enc).map_err(|_| "app_format: 토큰 형식이 다르다".to_string())?;
        let pw = safe_storage_password()?;
        crate::cookies::chromium_decrypt(pw.trim_end_matches('\n').as_bytes(), &bytes, 0).ok_or_else(|| "decrypt: 토큰을 풀지 못했다".to_string())
    })()
    .map_err(|e: String| {
        let (code, detail) = e.split_once(": ").unwrap_or(("error", e.as_str()));
        err(code, detail)
    })
}

// 첫 실행 때 맥이 "security가 'Grok Bot Safe Storage'에 접근" 허용 창을 한 번 띄운다('항상 허용'이면 다시 묻지 않음)
#[cfg(target_os = "macos")]
fn safe_storage_password() -> Result<String, String> {
    match crate::store::security_run(None, &["find-generic-password", "-s", SAFE_STORAGE, "-w"], 120) {
        Some((0, pw)) => Ok(pw),
        _ => Err("keychain: Grok Bot Safe Storage 키를 읽지 못했다(허용 창에서 '항상 허용')".into()),
    }
}

#[cfg(not(target_os = "macos"))]
fn safe_storage_password() -> Result<String, String> {
    Err("unsupported_os: 그록봇 연결은 지금 맥에서만 된다".into())
}

fn app_version() -> String {
    std::process::Command::new("/usr/bin/defaults")
        .args(["read", "/Applications/Grok Bot.app/Contents/Info.plist", "CFBundleShortVersionString"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "1.0.0".into())
}

fn base() -> String {
    std::env::var("OHEASY_GROK_BASE").unwrap_or_else(|_| SERVICE.into())
}

/// 앱이 꺼져 있으면 토큰이 갱신되지 않아 401이 난다(2026-12-17 실측: 앱을 켜자 바로 통과).
/// 맥에서는 앱을 화면 앞으로 가져오지 않고(-g) 켠 뒤 토큰이 바뀌거나 통할 때까지 잠깐 기다린다.
fn wake_app() -> bool {
    if !cfg!(target_os = "macos") || std::env::var("OHEASY_GROK_NO_WAKE").is_ok() {
        return false;
    }
    std::process::Command::new("/usr/bin/open").args(["-g", "-a", "Grok Bot"]).status().map(|s| s.success()).unwrap_or(false)
}

/// 서비스 RPC. 401·403이면 앱을 깨우고 토큰을 다시 읽어 최대 40초 동안 다시 시도한다.
fn call(rpc: &str, body: &Value) -> Result<Value, Value> {
    match call_once(rpc, body) {
        Err(e) if e["auth"] == true => {
            if !wake_app() {
                return Err(e);
            }
            let deadline = now() + 40.0;
            loop {
                std::thread::sleep(Duration::from_secs(3));
                forget_token();
                match call_once(rpc, body) {
                    Err(e2) if e2["auth"] == true && now() < deadline => continue,
                    other => return other,
                }
            }
        }
        other => other,
    }
}

fn call_once(rpc: &str, body: &Value) -> Result<Value, Value> {
    let token = access_token()?;
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(45)).redirects(0).build();
    let r = agent
        .post(&format!("{}{rpc}", base()))
        .set("content-type", "application/json")
        .set("connect-protocol-version", "1")
        .set("authorization", &format!("Bearer {token}"))
        .set("x-cursor-client-type", "sand")
        .set("x-cursor-client-version", &app_version())
        .set("x-sand-box-namespace", "prod")
        .send_string(&body.to_string());
    match r {
        Ok(resp) => Ok(serde_json::from_str::<Value>(&resp.into_string().unwrap_or_default()).unwrap_or(Value::Null)),
        Err(ureq::Error::Status(code, resp)) => {
            let v: Value = serde_json::from_str(&resp.into_string().unwrap_or_default()).unwrap_or(Value::Null);
            let why = v.get("message").or(v.get("code")).and_then(Value::as_str).unwrap_or("").chars().take(160).collect::<String>();
            let auth = code == 401 || code == 403;
            let hint = if auth { " — Grok Bot 앱에 로그인돼 있는지 확인한다" } else { "" };
            let mut e = err("http", format!("{rpc} {code} {why}{hint}"));
            if auth {
                e["auth"] = json!(true);
            }
            Err(e)
        }
        Err(e) => Err(err("network", format!("{rpc} {e}"))),
    }
}

fn list_agents() -> Result<Vec<Value>, Value> {
    let d = call("ListGrokBotAgents", &json!({}))?;
    Ok(if let Some(a) = d.as_array() { a.clone() } else { d.get("agents").or(d.get("grokBotAgents")).and_then(Value::as_array).cloned().unwrap_or_default() })
}

fn agent_name(a: &Value) -> String {
    let n = a.get("name").and_then(Value::as_str).unwrap_or("");
    crate::secret::sanitize(n.split(" · ").next().unwrap_or(n).trim())
}

/// 보낼 봇 고르기: 이름을 주면 그 이름(앞부분 일치), 없으면 기본 창구("Grok Bot"), 그것도 없으면 삭제 예정이 아닌 첫 봇.
pub fn pick<'a>(agents: &'a [Value], want: Option<&str>) -> Option<&'a Value> {
    let live = |a: &&Value| !agent_name(a).contains("삭제예정") && a.get("id").is_some();
    match want.map(str::trim).filter(|w| !w.is_empty()) {
        Some(w) => agents.iter().filter(live).find(|a| agent_name(a) == w).or_else(|| agents.iter().filter(live).find(|a| agent_name(a).starts_with(w))),
        None => agents.iter().filter(live).find(|a| agent_name(a) == "Grok Bot").or_else(|| agents.iter().find(|a| live(a))),
    }
}

fn agent_id() -> Result<String, Value> {
    let a = read_json(&account_path());
    a.get("agent_id").and_then(|v| v.as_str().map(String::from).or_else(|| v.as_i64().map(|n| n.to_string())))
        .ok_or_else(|| err("login_required", "`oheasy login --to grok`로 봇을 고른다"))
}

// 서비스는 봇 id를 문자열로만 받는다(숫자로 보내면 400 cannot decode field agent_id)
fn id_value(id: &str) -> Value {
    json!(id)
}

pub fn login(bot: Option<String>) -> Value {
    let agents = match list_agents() {
        Ok(a) => a,
        Err(e) => return e,
    };
    let names: Vec<String> = agents.iter().map(agent_name).filter(|n| !n.contains("삭제예정")).collect();
    let Some(a) = pick(&agents, bot.as_deref()) else {
        return json!({"logged_in": false, "error": "bot_not_found", "bots": names, "bot": "grok"});
    };
    let first = !account_path().exists();
    let id = a.get("id").map(|v| v.as_str().map(String::from).unwrap_or_else(|| v.to_string())).unwrap_or_default();
    let _ = std::fs::create_dir_all(bot_home());
    let _ = write_private(&account_path(), &json!({"agent_id": id, "name": agent_name(a), "at": now()}));
    let mut v = json!({"logged_in": true, "bot": "grok", "agent": agent_name(a), "bots": names});
    if first {
        v["notice"] = json!(NOTICE);
    }
    v
}

pub fn logout() {
    let _ = std::fs::remove_file(account_path());
    let _ = std::fs::remove_file(core::cursor_path());
}

pub fn status() -> Value {
    let acct = read_json(&account_path());
    let mut v = json!({"bot": "grok", "logged_in": logged_in(), "agent": acct.get("name"), "app": app_data().join("sand-secrets.json").exists()});
    match list_agents() {
        Ok(a) => {
            v["reachable"] = json!(true);
            v["bots"] = json!(a.iter().map(agent_name).filter(|n| !n.contains("삭제예정")).collect::<Vec<_>>());
        }
        Err(e) => {
            v["reachable"] = json!(false);
            v["error"] = e["error"].clone();
            v["detail"] = e["detail"].clone();
        }
    }
    v
}

/// 대화 기록 항목 하나를 평평하게: 새 앱은 body에 base64 JSON을 싣는다.
pub fn normalize(e: &Value) -> Value {
    if e.get("kind").is_some() {
        return e.clone();
    }
    if let Some(b) = e.get("body").and_then(Value::as_str) {
        use base64::Engine;
        if let Some(mut d) = base64::engine::general_purpose::STANDARD.decode(b).ok().and_then(|x| serde_json::from_slice::<Value>(&x).ok()) {
            if d.get("seq").is_none() {
                d["seq"] = e.get("seq").cloned().unwrap_or(Value::Null);
            }
            return d;
        }
    }
    e.clone()
}

fn seq_of(e: &Value) -> i64 {
    e.get("seq").and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse().ok()))).unwrap_or(0)
}

fn transcript(limit: u32) -> Result<Vec<Value>, Value> {
    let id = agent_id()?;
    let d = call("ListGrokBotTranscriptEntries", &json!({"agentId": id_value(&id), "limit": limit}))?;
    let raw = if let Some(a) = d.as_array() { a.clone() } else { d.get("entries").or(d.get("transcriptEntries")).and_then(Value::as_array).cloned().unwrap_or_default() };
    let mut es: Vec<Value> = raw.iter().map(normalize).collect();
    es.sort_by_key(seq_of);
    Ok(es)
}

pub fn send(text: &str, source: &str, ledger_text: Option<&str>) -> Value {
    let id = match agent_id() {
        Ok(i) => i,
        Err(mut e) => {
            e["sent"] = json!(false);
            return e;
        }
    };
    // 기준선: 처음 보내면 지금까지의 기록은 옛 대화로 두고 이후 답만 받는다
    let mut c = read_json(&core::cursor_path());
    if c.get("seq").is_none() {
        match transcript(5) {
            Ok(es) => c["seq"] = json!(es.iter().map(seq_of).max().unwrap_or(0)),
            Err(mut e) => {
                e["sent"] = json!(false);
                return e;
            }
        }
        let _ = std::fs::create_dir_all(bot_home());
        let _ = write_private(&core::cursor_path(), &c);
    }
    let mid = uuid::Uuid::new_v4().to_string();
    let body = json!({"agentId": id_value(&id), "messageId": mid, "text": text, "sentAtMs": format!("{}", (now() * 1000.0) as i64),
                      "source": "GROK_BOT_CLIENT_SURFACE_DESKTOP", "initiator": "GROK_BOT_USER_MESSAGE_INITIATOR_USER",
                      "sendSource": "GROK_BOT_SEND_SOURCE_CHAT"});
    let (ok, extra) = match call("SendGrokBotUserMessage", &body) {
        Ok(d) => {
            let delivery = d.get("delivery").and_then(Value::as_str).unwrap_or("").to_string();
            if delivery.contains("REFUSED") || d.get("refusal").is_some_and(|r| !r.is_null()) {
                (false, json!({"error": "refused", "delivery": delivery}))
            } else {
                (true, json!({"delivery": delivery}))
            }
        }
        Err(e) => (false, e),
    };
    append(&[json!({"kind": "sent", "role": "user", "text": ledger_text.unwrap_or(text), "source": source, "at": now(),
                    "seq": null, "id": mid, "ok": ok})]);
    let mut v = json!({"sent": ok, "bot": "grok", "message_id": mid});
    if let (Value::Object(m), Value::Object(x)) = (&mut v, extra) {
        m.extend(x);
    }
    v
}

/// 새 기록을 원장에 붙인다. 아직 쓰는 중인 항목(isStreaming)이 나오면 거기서 멈추고 다음에 다시 본다.
pub fn poll() -> Result<Value, String> {
    let es = transcript(40).map_err(|e| e["error"].as_str().unwrap_or("error").to_string())?;
    let mut c = read_json(&core::cursor_path());
    if c.get("seq").is_none() {
        c["seq"] = json!(es.iter().map(seq_of).max().unwrap_or(0));
        let _ = std::fs::create_dir_all(bot_home());
        let _ = write_private(&core::cursor_path(), &c);
        return Ok(json!({"new": 0}));
    }
    let after = c.get("seq").and_then(Value::as_i64).unwrap_or(0);
    let mine: Vec<String> = core::ledger(200).iter().filter(|e| e.get("kind").and_then(Value::as_str) == Some("sent")).filter_map(|e| e.get("id").and_then(Value::as_str).map(String::from)).collect();
    let (new, advance) = classify_new(&es, after, &mine);
    c["seq"] = json!(advance);
    let _ = write_private(&core::cursor_path(), &c);
    if !new.is_empty() {
        append(&new);
    }
    Ok(json!({"new": new.len()}))
}

/// 기록 항목을 원장 항목으로 바꾼다(순수 함수 — 시험 대상).
pub fn classify_new(es: &[Value], after: i64, mine: &[String]) -> (Vec<Value>, i64) {
    let mut new = Vec::new();
    let mut advance = after;
    for e in es.iter().filter(|e| seq_of(e) > after) {
        if e.get("isStreaming").and_then(Value::as_bool) == Some(true) {
            break;
        }
        advance = advance.max(seq_of(e));
        let at = e.get("timestampMs").and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok()))).map(|ms| ms / 1000.0).unwrap_or_else(now);
        let id = e.get("id").cloned().unwrap_or(Value::Null);
        match e.get("kind").and_then(Value::as_str).unwrap_or("") {
            "message" if e.get("role").and_then(Value::as_str) == Some("user") => {
                let nonce = e.get("clientNonce").and_then(Value::as_str).unwrap_or("");
                if mine.iter().any(|m| !m.is_empty() && nonce.contains(m.as_str())) {
                    continue; // 오이지가 보낸 명령의 에코
                }
                let text = e.get("content").and_then(Value::as_str).unwrap_or("");
                if !text.trim().is_empty() {
                    new.push(json!({"kind": "sent", "role": "user", "text": text, "source": "app", "at": at, "seq": seq_of(e), "id": id}));
                }
            }
            "send-message" => {
                let m = e.get("message").cloned().unwrap_or(Value::Null);
                match m.get("type").and_then(Value::as_str).unwrap_or("") {
                    "text" => {
                        let text = m.get("content").and_then(Value::as_str).unwrap_or("");
                        if !text.trim().is_empty() {
                            new.push(json!({"kind": "reply", "role": "assistant", "text": text, "at": at, "seq": seq_of(e), "id": id}));
                        }
                    }
                    t if t.contains("approval") => {
                        let ap = m.get("approval").cloned().unwrap_or(Value::Null);
                        let summary = ap.get("summary").and_then(Value::as_str).unwrap_or("");
                        let reason = ap.get("reason").and_then(Value::as_str).unwrap_or("");
                        let text = [summary, reason].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join("\n");
                        new.push(json!({"kind": "card", "role": "approval", "card_kind": "app_approval", "state": "pending",
                                        "text": crate::secret::sanitize(&text), "options": [], "at": at, "seq": seq_of(e), "id": id}));
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    (new, advance)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_default_named_and_skips_deleted() {
        let a = vec![
            json!({"id": 1, "name": "🗑 삭제예정 · iPhone"}),
            json!({"id": 2, "name": "비서 · 일정·메일"}),
            json!({"id": 3, "name": "Grok Bot · 기본 창구"}),
            json!({"id": 4, "name": "품앗이-리서치 · 웹 조사"}),
        ];
        assert_eq!(pick(&a, None).unwrap()["id"], 3);
        assert_eq!(pick(&a, Some("비서")).unwrap()["id"], 2);
        assert_eq!(pick(&a, Some("품앗이-리서치")).unwrap()["id"], 4);
        assert!(pick(&a, Some("iPhone")).is_none(), "삭제 예정 봇은 고르지 않는다");
        assert!(pick(&a, Some("없는봇")).is_none());
    }

    #[test]
    fn classifies_replies_echo_app_messages_and_approvals() {
        let es = vec![
            json!({"kind": "message", "role": "user", "content": "날씨", "clientNonce": "36:abc-mine:xyz", "seq": 11, "timestampMs": 1_000_000}),
            json!({"kind": "message", "role": "user", "content": "앱에서 직접", "clientNonce": "36:other:xyz", "seq": 12, "timestampMs": 1_000_100}),
            json!({"kind": "send-message", "message": {"type": "text", "content": "맑아요"}, "seq": 13, "id": "t1", "timestampMs": 1_000_200}),
            json!({"kind": "send-message", "message": {"type": "auto-review-approval", "approval": {"summary": "파일 수정", "reason": "승인 필요"}}, "seq": 14, "id": "ar-1"}),
            json!({"kind": "message", "role": "user", "content": "쓰는 중", "isStreaming": true, "seq": 15}),
            json!({"kind": "send-message", "message": {"type": "text", "content": "뒤"}, "seq": 16}),
        ];
        let (new, adv) = classify_new(&es, 10, &["abc-mine".into()]);
        assert_eq!(adv, 14, "쓰는 중인 항목에서 멈춘다");
        assert_eq!(new.len(), 3);
        assert_eq!(new[0]["source"], "app");
        assert_eq!(new[1]["text"], "맑아요");
        assert_eq!(new[2]["card_kind"], "app_approval");
        assert!(new[2]["text"].as_str().unwrap().contains("파일 수정"));
        let (none, _) = classify_new(&es, 16, &[]);
        assert!(none.is_empty());
    }

    #[test]
    fn normalizes_base64_body() {
        use base64::Engine;
        let inner = json!({"kind": "send-message", "message": {"type": "text", "content": "안녕"}});
        let e = json!({"entryId": "x", "seq": "7", "body": base64::engine::general_purpose::STANDARD.encode(inner.to_string())});
        let n = normalize(&e);
        assert_eq!(n["message"]["content"], "안녕");
        assert_eq!(seq_of(&n), 7);
    }
}
