//! 뮤즈 어댑터의 CLI 쪽: 로그인(브라우저 쿠키·WebView2·붙여넣기), 서버 키 고정(TOFU), 보내기·받기·승인 카드.
//! 프로토콜은 crate::muse. 비밀값(쿠키·토큰·핀)은 crate::store에만 두고 어디에도 출력하지 않는다.
//! 상태 폴더는 core::bot_home() = ~/.oheasy/bots/muse (account.json·ledger.jsonl·cursor.json).

use crate::core::{self, append, bot_home, read_json};
use crate::fsutil::{now, write_private};
use crate::muse::{self, auth, routes, MuseError, Session};
use crate::store;
use serde_json::{json, Map, Value};
use std::time::Duration;

const DOMAIN: &str = "muse.ai";
const LOGIN_COOKIE: &str = "hatch_sess";
const K_COOKIE: &str = "muse-cookie";
const K_SESSION: &str = "muse-session";
const APPROVAL_EVERY: f64 = 15.0;

pub const NOTICE: &str = "뮤즈 연결은 Meta가 공개하지 않은 내부 통신을 다시 구현한 비공식 기능이다. 사전 고지 없이 바뀌거나 막힐 수 있고, \
약관 위반으로 계정이 제한될 수 있다. 본인 계정·본인 용도로만 쓰고 대량·자동 반복 전송을 하지 않는다.";

fn account_path() -> std::path::PathBuf {
    bot_home().join("account.json")
}

fn ensure_dir() {
    let _ = std::fs::create_dir_all(bot_home());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(bot_home(), std::fs::Permissions::from_mode(0o700));
    }
}

fn err(e: &MuseError) -> Value {
    json!({"error": e.kind, "detail": crate::secret::scrub(&e.message), "bot": "muse"})
}

pub fn logged_in() -> bool {
    store::get(K_COOKIE, None).map_or(false, |c| c.contains(LOGIN_COOKIE))
}

fn node_id() -> String {
    let mut a = read_json(&account_path());
    if let Some(n) = a.get("node_id").and_then(Value::as_str) {
        return n.to_string();
    }
    use rand::RngCore;
    let mut b = [0u8; 8];
    rand::thread_rng().fill_bytes(&mut b);
    let n: String = b.iter().map(|x| format!("{x:02x}")).collect();
    a["node_id"] = json!(n);
    ensure_dir();
    let _ = write_private(&account_path(), &a);
    n
}

// ── 로그인 ──────────────────────────────────────────────────────

fn save_cookie(cookie: &str, s: &Session, source: &str) -> Value {
    let kind = match store::set(K_COOKIE, cookie) {
        Ok(k) => k,
        Err(e) => return json!({"logged_in": false, "error": "store", "detail": e}),
    };
    save_session(s);
    let mut a = read_json(&account_path());
    let first = a.get("notice_shown").is_none();
    a["vm_id"] = json!(s.vm_id);
    a["vm_name"] = json!(s.vm_name);
    a["source"] = json!(source);
    a["logged_in_at"] = json!(now());
    a["store"] = json!(kind.name());
    a["notice_shown"] = json!(true);
    ensure_dir();
    let _ = write_private(&account_path(), &a);
    let mut out = json!({"logged_in": true, "bot": "muse", "source": source, "store": kind.name()});
    if first {
        out["notice"] = json!(NOTICE);
    }
    out
}

fn save_session(s: &Session) {
    let v = json!({"access_token": s.access_token, "vm_id": s.vm_id, "vm_name": s.vm_name, "hatch_token": s.hatch_token, "expiry": s.expiry});
    let _ = store::set(K_SESSION, &v.to_string());
}

/// 로그인: 붙여넣기(--cookie-stdin) → 브라우저 쿠키(맥 크로미움·파이어폭스) → 윈도우 WebView2 창 순서.
pub fn login(paste: Option<String>) -> Value {
    let client = auth::Client::from_env();
    if let Some(raw) = paste {
        let Some(c) = crate::cookies::parse_pasted(&raw, LOGIN_COOKIE) else {
            return json!({"logged_in": false, "error": "bad_cookie", "hint": "muse.ai의 hatch_sess 쿠키가 든 Cookie 줄을 붙여 넣는다"});
        };
        return match client.login(&c) {
            Ok(s) => save_cookie(&c, &s, "paste"),
            Err(e) => {
                let mut v = err(&e);
                v["logged_in"] = json!(false);
                v
            }
        };
    }
    let mut tried = Vec::new();
    for f in crate::cookies::find(DOMAIN, LOGIN_COOKIE) {
        match client.login(&f.header) {
            Ok(s) => return save_cookie(&f.header, &s, &format!("{}:{}", f.browser, f.profile)),
            Err(e) => tried.push(json!({"browser": f.browser, "profile": f.profile, "error": e.kind})),
        }
    }
    if cfg!(windows) {
        match crate::webview_login::run("https://muse.ai/", DOMAIN, LOGIN_COOKIE, 300) {
            Ok(c) => match client.login(&c) {
                Ok(s) => return save_cookie(&c, &s, "webview2"),
                Err(e) => tried.push(json!({"browser": "webview2", "error": e.kind})),
            },
            Err(e) => tried.push(json!({"browser": "webview2", "error": crate::secret::scrub(&e)})),
        }
    }
    json!({"logged_in": false, "bot": "muse", "error": "login_required", "tried": tried,
           "next": "브라우저에서 muse.ai에 로그인한 뒤 다시 `oheasy login --to muse`를 실행한다. 그래도 안 되면 브라우저 개발자도구의 muse.ai Cookie 줄을 복사해 `oheasy login --to muse --cookie-stdin`에 붙여 넣는다."})
}

pub fn logout() {
    store::del(K_COOKIE);
    store::del(K_SESSION);
    let _ = std::fs::remove_file(account_path());
}

/// 쓸 수 있는 세션. hatch 토큰이 만료됐으면 쿠키로 다시 발급한다.
fn session() -> Result<Session, MuseError> {
    let cookie = store::get(K_COOKIE, None).ok_or_else(|| MuseError::new("login_required", "뮤즈 로그인이 필요하다"))?;
    if let Some(v) = store::get(K_SESSION, None).and_then(|r| serde_json::from_str::<Value>(&r).ok()) {
        let s = Session {
            cookie: cookie.clone(),
            access_token: v["access_token"].as_str().unwrap_or("").into(),
            vm_id: v["vm_id"].as_str().unwrap_or("").into(),
            vm_name: v["vm_name"].as_str().unwrap_or("").into(),
            hatch_token: v["hatch_token"].as_str().unwrap_or("").into(),
            expiry: v["expiry"].as_u64().unwrap_or(0),
        };
        if !s.expired() && !s.vm_id.is_empty() {
            return Ok(s);
        }
    }
    let s = auth::Client::from_env().login(&cookie)?;
    save_session(&s);
    Ok(s)
}

fn pin_key(vm: &str) -> String {
    format!("muse-pin-{}", vm.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect::<String>())
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Option<[u8; 32]> {
    let s = s.trim();
    if s.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for i in 0..32 {
        out[i] = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

pub const ROTATION_GRACE: f64 = 600.0;

/// 게이트웨이에 붙는다. 처음이면 서버 정적키를 vm별로 저장한다(TOFU).
/// 실측(2026-12-11): 뮤즈 VM이 잠들었다 깨면 서버 Noise 키가 새로 생긴다 — 키가 바뀌는 것이 정상 동작이다.
/// 그래서 키가 바뀌면 새 키로 다시 고정하되, 바뀐 기록을 남기고 10분 동안은 승인 결정에 사용자 확인을 요구한다(confirm::level).
/// 바깥 연결은 인증서를 검증한 TLS(공식 주소)라 가로채기는 그쪽에서 막힌다. OHEASY_MUSE_STRICT_PIN=1이면 바뀐 키에서 멈춘다.
fn connect() -> Result<(muse::Gateway, &'static str), MuseError> {
    let mut s = session()?;
    let key = pin_key(&s.vm_id);
    let pin = store::get(&key, None).and_then(|h| unhex(&h));
    let first = muse::connect(&s, pin);
    let r = match first {
        Err(e) if e.kind == "unauthorized" || e.kind == "refused" => {
            // hatch 토큰이 낡았을 수 있다 — 한 번만 새로 받아 다시
            s = auth::Client::from_env().login(&s.cookie)?;
            save_session(&s);
            muse::connect(&s, pin)
        }
        r => r,
    };
    match r {
        Ok((gw, remote)) => {
            if pin.is_none() {
                let _ = store::set(&key, &hex(&remote));
                return Ok((gw, "new"));
            }
            Ok((gw, "match"))
        }
        Err(e) if e.kind == "pin_mismatch" => {
            if std::env::var("OHEASY_MUSE_STRICT_PIN").map(|v| v == "1").unwrap_or(false) {
                return Err(e);
            }
            let (gw, remote) = muse::connect(&s, None)?;
            let old = pin.map(|p| hex(&p)[..16].to_string()).unwrap_or_default();
            let _ = store::set(&key, &hex(&remote));
            let mut a = read_json(&account_path());
            let mut rot = a.get("pin_rotations").and_then(Value::as_array).cloned().unwrap_or_default();
            rot.push(json!({"at": now(), "old": old, "new": hex(&remote)[..16].to_string()}));
            let keep = rot.len().saturating_sub(20);
            a["pin_rotations"] = json!(rot[keep..].to_vec());
            a["pin_rotated_at"] = json!(now());
            ensure_dir();
            let _ = write_private(&account_path(), &a);
            Ok((gw, "rotated"))
        }
        Err(e) => Err(e),
    }
}

/// 최근(10분 안)에 서버 키가 바뀌었는가 — 그동안 승인 결정은 사용자 확인을 거친다.
pub fn recently_rotated() -> bool {
    let p = crate::fsutil::home().join("bots").join("muse").join("account.json");
    let a = crate::fsutil::read_json_file(&p).unwrap_or(Value::Null);
    a.get("pin_rotated_at").and_then(Value::as_f64).map_or(false, |t| now() - t < ROTATION_GRACE)
}

fn rpc_once(gw: &mut muse::Gateway, r: muse::Route, path: &str, body: Option<&Value>, secs: u64) -> Result<(u16, Value), MuseError> {
    let b = body.map(|v| v.to_string().into_bytes()).unwrap_or_default();
    let (status, _headers, body) = gw.request(r.service, r.verb, path, &[], &b, Duration::from_secs(secs))?;
    let v = serde_json::from_slice::<Value>(&body).unwrap_or(Value::Null);
    Ok((status.clamp(0, u16::MAX as i32) as u16, v))
}

/// 내부 요청. VM이 깨어나는 동안의 502·503은 깨우기를 한 번 보내고 최대 40초까지 다시 시도한다
/// (2026-12-11 실측: 한동안 쉬던 VM은 첫 요청에 502, 약 20초 뒤 정상). 502·503은 처리되지 않은 요청이라 다시 보내도 겹치지 않는다.
fn rpc(gw: &mut muse::Gateway, r: muse::Route, path: &str, body: Option<&Value>, secs: u64) -> Result<(u16, Value), MuseError> {
    let deadline = now() + 40.0;
    let mut woke = false;
    loop {
        let (st, v) = rpc_once(gw, r, path, body, secs)?;
        if !(st == 502 || st == 503) || now() >= deadline {
            return Ok((st, v));
        }
        if !woke {
            woke = true;
            if let Ok(s) = session() {
                let _ = auth::Client::from_env().wake(&s.cookie, &s.access_token, &s.vm_id, 0);
            }
        }
        std::thread::sleep(Duration::from_secs(3));
    }
}

/// 진단: 핀 없이 n번 접속해 서버 정적키 지문(앞 16자리)만 모은다. 값(키 전체)은 출력하지 않는다.
pub fn pin_probe(n: usize) -> Value {
    let s = match session() {
        Ok(s) => s,
        Err(e) => return err(&e),
    };
    let mut fps = Vec::new();
    for _ in 0..n {
        match muse::connect(&s, None) {
            Ok((gw, k)) => {
                fps.push(json!(hex(&k)[..16].to_string()));
                gw.close();
            }
            Err(e) => fps.push(json!(format!("error:{}", e.kind))),
        }
    }
    let stored = store::get(&pin_key(&s.vm_id), None).map(|h| h.chars().take(16).collect::<String>());
    json!({"vm_id": s.vm_id, "fingerprints": fps, "stored": stored})
}

/// status --to muse [--deep]
pub fn status(deep: bool) -> Value {
    let a = read_json(&account_path());
    let mut out = json!({"bot": "muse", "logged_in": logged_in(), "vm_id": a.get("vm_id"), "source": a.get("source"),
                         "pin_rotations": a.get("pin_rotations").and_then(Value::as_array).map(|x| x.len()).unwrap_or(0),
                         "pin_rotated_recently": recently_rotated(),
                         "store": a.get("store"), "ledger_entries": core::ledger(400).len(), "engine": "rust", "version": env!("CARGO_PKG_VERSION")});
    if !logged_in() {
        out["next"] = json!("`oheasy login --to muse`로 로그인한다.");
        return out;
    }
    if !deep {
        return out;
    }
    let t0 = now();
    let s = match session() {
        Ok(s) => s,
        Err(e) => {
            out["auth"] = json!(false);
            out["error"] = json!(e.kind);
            return out;
        }
    };
    out["auth"] = json!(true);
    out["vm_id"] = json!(s.vm_id);
    match connect() {
        Ok((mut gw, pin)) => {
            out["ws"] = json!(true);
            out["noise"] = json!(true);
            out["pin"] = json!(pin);
            match rpc(&mut gw, routes::HEALTHZ, routes::HEALTHZ.path, None, 20) {
                Ok((st, v)) => {
                    out["healthz"] = json!(st == 200);
                    out["healthz_status"] = json!(st);
                    out["all_healthy"] = v.get("all_healthy").cloned().unwrap_or(Value::Null);
                }
                Err(e) => {
                    out["healthz"] = json!(false);
                    out["error"] = json!(e.kind);
                }
            }
            gw.close();
        }
        Err(e) => {
            out["ws"] = json!(!matches!(e.kind, "gateway_unavailable" | "tls_cert" | "network" | "forbidden"));
            out["noise"] = json!(false);
            out["error"] = json!(e.kind);
            out["detail"] = json!(crate::secret::scrub(&e.message));
        }
    }
    out["ms"] = json!(((now() - t0) * 1000.0) as u64);
    out
}

// ── 보내기·받기 ────────────────────────────────────────────────

fn strip_iso(s: &str) -> String {
    s.chars().filter(|c| !matches!(*c, '\u{2066}'..='\u{2069}')).collect()
}

fn payload_text(ev: &Value) -> String {
    let p = ev.get("payload").unwrap_or(&Value::Null);
    let t = p
        .get("display_text")
        .and_then(Value::as_str)
        .or_else(|| ev.get("display_text").and_then(Value::as_str))
        .or_else(|| p.get("content").and_then(Value::as_str))
        .unwrap_or("");
    strip_iso(t)
}

/// 답에 딸린 파일(영상·이미지·문서). 에이전트 작업 폴더(`sandbox://workspace/`) 안의 것만 싣는다. 출처 링크(citation)는 뺀다.
pub fn resources(ev: &Value) -> Vec<Value> {
    let list = ev.get("resources").or_else(|| ev.get("payload").and_then(|p| p.get("resources"))).and_then(Value::as_array).cloned().unwrap_or_default();
    list.iter()
        .filter(|r| r.get("kind").and_then(Value::as_str) != Some("citation"))
        .filter_map(|r| {
            let uri = r.get("uri").and_then(Value::as_str)?;
            workspace_path(uri)?;
            Some(json!({"kind": r.get("kind").and_then(Value::as_str).unwrap_or("file"),
                        "label": crate::secret::sanitize(r.get("label").and_then(Value::as_str).unwrap_or("")),
                        "mime": r.get("mime_type").and_then(Value::as_str), "uri": uri}))
        })
        .collect()
}

/// `sandbox://workspace/a/b.mp4` → `a/b.mp4`. 상위 경로(..)·절대 경로·제어 문자는 거절한다.
pub fn workspace_path(uri: &str) -> Option<String> {
    let rel = uri.strip_prefix("sandbox://workspace/").or_else(|| uri.strip_prefix("workspace/"))?;
    let ok = !rel.is_empty()
        && !rel.starts_with('/')
        && !rel.contains('\\')
        && rel.split('/').all(|seg| !seg.is_empty() && seg != "." && seg != "..")
        && !rel.chars().any(|c| c.is_control());
    ok.then(|| rel.to_string())
}

/// 뮤즈 작업 폴더의 파일을 게이트웨이로 내려받아 `out`(기본 ~/Downloads/oheasy) 아래에 저장한다.
pub fn fetch(uri: &str, out: Option<std::path::PathBuf>) -> Value {
    let Some(rel) = workspace_path(uri) else {
        return json!({"error": "bad_uri", "detail": "sandbox://workspace/ 아래 파일만 받을 수 있다", "bot": "muse"});
    };
    let (mut gw, _) = match connect() {
        Ok(g) => g,
        Err(e) => return err(&e),
    };
    let path = format!("{}{}", routes::MEDIA_RAW.path, rel.split('/').map(muse::encode_segment).collect::<Vec<_>>().join("/"));
    let deadline = now() + 40.0;
    let mut woke = false;
    let got = loop {
        match gw.request(routes::MEDIA_RAW.service, routes::MEDIA_RAW.verb, &path, &[], &[], Duration::from_secs(120)) {
            Ok((st, h, body)) if (st == 502 || st == 503) && now() < deadline => {
                let _ = (h, body);
                if !woke {
                    woke = true;
                    if let Ok(s) = session() {
                        let _ = auth::Client::from_env().wake(&s.cookie, &s.access_token, &s.vm_id, 0);
                    }
                }
                std::thread::sleep(Duration::from_secs(3));
            }
            other => break other,
        }
    };
    gw.close();
    let (st, headers, body) = match got {
        Ok(r) => r,
        Err(e) => return err(&e),
    };
    if st != 200 {
        return json!({"error": "fetch_failed", "status": st, "bot": "muse"});
    }
    let dir = out.unwrap_or_else(|| {
        let base = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(std::path::PathBuf::from).unwrap_or_else(|| ".".into());
        base.join("Downloads").join("oheasy")
    });
    if let Err(e) = std::fs::create_dir_all(&dir) {
        return json!({"error": "save_failed", "detail": e.to_string()});
    }
    // 파일 이름은 마지막 조각만, 안전한 글자만 남긴다. 같은 이름이 있으면 번호를 붙인다
    let raw = rel.rsplit('/').next().unwrap_or("file");
    let name: String = raw.chars().map(|c| if c.is_alphanumeric() || "-_.".contains(c) { c } else { '_' }).collect();
    let name = if name.trim_matches('.').is_empty() { "file".to_string() } else { name };
    let mut dest = dir.join(&name);
    let mut n = 1;
    while dest.exists() {
        let (stem, ext) = match name.rsplit_once('.') {
            Some((a, b)) => (a.to_string(), format!(".{b}")),
            None => (name.clone(), String::new()),
        };
        dest = dir.join(format!("{stem}-{n}{ext}"));
        n += 1;
    }
    if let Err(e) = std::fs::write(&dest, &body) {
        return json!({"error": "save_failed", "detail": e.to_string()});
    }
    let mime = headers.iter().find(|(k, _)| k == "content-type").map(|(_, v)| v.clone());
    json!({"saved": dest.to_string_lossy(), "bytes": body.len(), "mime": mime, "bot": "muse"})
}

fn field<'a>(ev: &'a Value, k: &str) -> Option<&'a Value> {
    ev.get("payload").and_then(|p| p.get(k)).filter(|v| !v.is_null()).or_else(|| ev.get(k).filter(|v| !v.is_null()))
}

fn ev_at(ev: &Value) -> f64 {
    field(ev, "occurred_at_ms").and_then(Value::as_f64).map(|ms| ms / 1000.0).unwrap_or_else(now)
}

fn ev_seq(ev: &Value) -> i64 {
    ev.get("seq").and_then(Value::as_i64).unwrap_or(0)
}

/// 답 판정(명세 5.3): assistant 메시지 + 자기참조가 아님 + 텍스트 있음 + status가 있어야 완결.
pub fn classify(ev: &Value) -> Option<(&'static str, bool)> {
    let name = ev.get("event_name").and_then(Value::as_str).unwrap_or("");
    match name {
        "message.assistant" => {
            let mid = field(ev, "message_id");
            let rt = field(ev, "reply_to_message_id");
            if mid.is_some() && rt.is_some() && mid == rt {
                return Some(("push", true)); // 뮤즈가 먼저 보낸 알림(답이 아님) — 기록은 하되 답으로 세지 않음
            }
            let done = field(ev, "status").map_or(false, |v| v.as_str().map_or(!v.is_null(), |s| !s.is_empty()));
            Some(("reply", done))
        }
        "message.user" => Some(("sent", true)),
        _ => None,
    }
}

fn history(gw: &mut muse::Gateway, limit: u32) -> Result<Vec<Value>, MuseError> {
    let path = format!("{}?limit={limit}", routes::CHAT_HISTORY.path);
    let (st, v) = rpc(gw, routes::CHAT_HISTORY, &path, None, 30)?;
    if std::env::var("OHEASY_MUSE_DEBUG").is_ok() {
        // 진단: 값 없이 모양만(키·건수·이벤트 이름·seq)
        let keys: Vec<String> = v.as_object().map(|m| m.keys().cloned().collect()).unwrap_or_default();
        let r = &v["result"];
        let rkeys: Vec<String> = r.as_object().map(|m| m.keys().cloned().collect()).unwrap_or_default();
        let first = r.get("chat_events").or(r.get("events")).and_then(Value::as_array).and_then(|a| a.last()).map(|e| e.as_object().map(|m| m.keys().cloned().collect::<Vec<_>>()).unwrap_or_default());
        let pk = r.get("chat_events").or(r.get("events")).and_then(Value::as_array).and_then(|a| a.last()).and_then(|e| e.get("payload")).and_then(|p| p.as_object()).map(|m| m.keys().cloned().collect::<Vec<_>>());
        eprintln!("oheasy[muse-debug] ok={} result_type={} result_keys={rkeys:?} last_event_keys={first:?} payload_keys={pk:?}", v["ok"], if r.is_array() { "array" } else if r.is_object() { "object" } else { "other" });
        let evs = v.get("chat_events").and_then(Value::as_array).map(|a| a.iter().map(|e| format!("{}#{}", e.get("event_name").and_then(Value::as_str).unwrap_or("?"), e.get("seq").map(|x| x.to_string()).unwrap_or_default())).collect::<Vec<_>>()).unwrap_or_default();
        eprintln!("oheasy[muse-debug] history status={st} keys={keys:?} events={evs:?} type={}", if v.is_null() { "null" } else if v.is_array() { "array" } else { "object" });
    }
    if let Ok(dump) = std::env::var("OHEASY_MUSE_DUMP") {
        // 진단: 이력 원문을 비밀값을 가린 채 0600 파일로 남긴다
        let _ = write_private(std::path::Path::new(&dump), &json!({"v": crate::secret::scrub_value(&v)}));
    }
    if st != 200 {
        return Err(MuseError::new("protocol", format!("chat.history {st}")));
    }
    // 실측(2026-12-11): 응답은 {"ok":true,"result":{"chat_events":[...],"has_more",...}}로 감싸져 온다(명세의 최상위 chat_events는 옛 모양)
    let body = v.get("result").filter(|r| r.is_object()).unwrap_or(&v);
    let mut evs = body.get("chat_events").and_then(Value::as_array).cloned().unwrap_or_default();
    evs.sort_by_key(ev_seq);
    Ok(evs)
}

pub fn send(text: &str, source: &str, ledger_text: Option<&str>) -> Value {
    let (mut gw, _) = match connect() {
        Ok(x) => x,
        Err(e) => {
            let mut v = err(&e);
            v["sent"] = json!(false);
            return v;
        }
    };
    // 기준선: 이 seq보다 뒤의 답만 이 명령의 답으로 본다. 기준선을 못 읽으면 보내지 않는다(옛 답 오인 방지)
    let base = match history(&mut gw, 1) {
        Ok(evs) => evs.iter().map(ev_seq).max().unwrap_or(0),
        Err(e) => {
            let mut v = err(&e);
            v["sent"] = json!(false);
            return v;
        }
    };
    let mut c = read_json(&core::cursor_path());
    if c.get("seq").and_then(Value::as_i64).unwrap_or(0) < base {
        c["seq"] = json!(base);
    }
    ensure_dir();
    let _ = write_private(&core::cursor_path(), &c);
    let body = json!({"items": [{"type": "text", "text": text}], "node_id": node_id(), "capabilities": {}});
    let r = rpc(&mut gw, routes::CHAT_STREAM, routes::CHAT_STREAM.path, Some(&body), 60);
    gw.close();
    let (st, ack) = match r {
        Ok(x) => x,
        Err(e) => (0, json!({"error": e.kind})),
    };
    let mid = ack.get("message_id").cloned().unwrap_or(Value::Null);
    append(&[json!({"kind": "sent", "role": "user", "text": ledger_text.unwrap_or(text), "source": source, "at": now(),
                    "seq": null, "id": mid, "ok": st == 200})]);
    json!({"sent": st == 200, "status": st, "bot": "muse", "message_id": mid})
}

/// 이력을 읽어 새 답을 원장에 붙인다. 아직 쓰는 중인 답(status 없음)은 다음 폴링에서 다시 본다.
pub fn poll() -> Result<Value, String> {
    let (mut gw, _) = connect().map_err(|e| e.kind.to_string())?;
    let evs = history(&mut gw, 30).map_err(|e| e.kind.to_string())?;
    let mut c = read_json(&core::cursor_path());
    if c.get("seq").is_none() {
        // 처음 폴링: 지금까지의 이력은 옛 대화로 보고 최신 번호부터 받는다(피클의 head_seq와 같음)
        c["seq"] = json!(evs.iter().map(ev_seq).max().unwrap_or(0));
        c["approvals_at"] = json!(0.0);
        ensure_dir();
        let _ = write_private(&core::cursor_path(), &c);
    }
    let after = c.get("seq").and_then(Value::as_i64).unwrap_or(0);
    let sent_ids: Vec<Value> = core::ledger(200).iter().filter_map(|e| e.get("id").filter(|v| !v.is_null()).cloned()).collect();
    let mut new = Vec::new();
    let mut advance = after;
    for ev in evs.iter().filter(|e| ev_seq(e) > after) {
        let Some((kind, done)) = classify(ev) else {
            advance = advance.max(ev_seq(ev));
            continue;
        };
        if !done {
            break; // 이 답과 그 뒤는 다음에 다시
        }
        advance = advance.max(ev_seq(ev));
        let text = payload_text(ev);
        let mid = field(ev, "message_id").cloned().unwrap_or(Value::Null);
        if kind == "sent" {
            if sent_ids.contains(&mid) {
                continue; // 오이지가 보낸 명령의 에코
            }
            new.push(json!({"kind": "sent", "role": "user", "text": text, "source": "app", "at": ev_at(ev), "seq": ev_seq(ev), "id": mid}));
        } else {
            let files = resources(ev);
            if text.trim().is_empty() && files.is_empty() {
                continue;
            }
            let role = if kind == "push" { "notice" } else { "assistant" };
            let mut e = json!({"kind": "reply", "role": role, "text": text, "at": ev_at(ev), "seq": ev_seq(ev), "id": mid});
            if !files.is_empty() {
                e["files"] = json!(files);
            }
            new.push(e);
        }
    }
    // 승인 요청은 채팅이 아니라 sentinel에서 따로 본다(응답이 커서 몇 초마다만)
    if now() - c.get("approvals_at").and_then(Value::as_f64).unwrap_or(0.0) >= APPROVAL_EVERY {
        if let Ok((200, v)) = rpc(&mut gw, routes::APPROVALS, routes::APPROVALS.path, None, 30) {
            let seen: Vec<String> = c.get("approvals_seen").and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
            let mut seen2 = seen.clone();
            for ap in v.get("pending_approvals").or(v.get("pending")).and_then(Value::as_array).cloned().unwrap_or_default() {
                if let Some(card) = approval_card(&ap) {
                    let id = card["id"].as_str().unwrap_or("").to_string();
                    if !seen.contains(&id) {
                        seen2.push(id);
                        new.push(card);
                    }
                }
            }
            let keep = seen2.len().saturating_sub(200);
            c["approvals_seen"] = json!(seen2[keep..].to_vec());
        }
        c["approvals_at"] = json!(now());
    }
    gw.close();
    c["seq"] = json!(advance);
    let _ = write_private(&core::cursor_path(), &c);
    if !new.is_empty() {
        append(&new);
    }
    Ok(json!({"new": new.len()}))
}

/// sentinel 승인 요청 → 원장 카드. 결정 선택지는 서버가 준 것을 그대로 보여 준다.
pub fn approval_card(ap: &Value) -> Option<Value> {
    if ap.get("status").and_then(Value::as_str).map_or(false, |s| s != "pending") {
        return None;
    }
    let exp = ap.get("request_expires_at_ms").and_then(Value::as_f64).unwrap_or(0.0);
    if exp > 0.0 && exp / 1000.0 < now() {
        return None;
    }
    let id = ap.get("approval_id").and_then(Value::as_str)?.to_string();
    let d = ap.get("display").unwrap_or(&Value::Null);
    let pick = |ks: &[&str]| ks.iter().find_map(|k| d.get(*k).and_then(Value::as_str)).unwrap_or("").to_string();
    let action = pick(&["action_description", "action_label", "display_name"]);
    let why = pick(&["short_explanation", "purpose_summary", "scope_summary"]);
    let q = d.get("permission_question").and_then(|p| p.get("text")).and_then(Value::as_str).unwrap_or("").replace("{assistant}", "뮤즈");
    let text = [q.as_str(), action.as_str(), why.as_str()].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join("\n");
    let mut kinds = Vec::new();
    let mut labels = Vec::new();
    for o in ap.get("decision_options").and_then(Value::as_array).cloned().unwrap_or_default() {
        match &o {
            Value::String(s) => {
                kinds.push(json!({"kind": s}));
                labels.push(json!(s));
            }
            _ => {
                let kind = o.get("kind").and_then(Value::as_str).unwrap_or("").to_string();
                let label = o.get("label_text").and_then(Value::as_str).unwrap_or(&kind).to_string();
                let scope = o.get("label").and_then(|l| l.get("scope")).cloned().unwrap_or(Value::Null);
                kinds.push(json!({"kind": kind, "scope": scope}));
                labels.push(json!(label));
            }
        }
    }
    Some(json!({"kind": "card", "card_kind": "approval", "role": "approval", "state": "pending", "id": id, "seq": null,
                "at": ap.get("requested_at_ms").and_then(Value::as_f64).map(|x| x / 1000.0).unwrap_or_else(now),
                "text": strip_iso(&crate::secret::sanitize(&text)), "options": labels, "decisions": kinds,
                "message_revision": ap.get("message_revision")}))
}

/// 승인 카드에 결정 보내기. 답은 선택지 번호(1부터) 또는 선택지 이름.
pub fn decide(card: &Value, answer: &str) -> Value {
    let id = card.get("id").and_then(Value::as_str).unwrap_or("");
    let decisions = card.get("decisions").and_then(Value::as_array).cloned().unwrap_or_default();
    let labels: Vec<String> = card.get("options").and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
    let idx = answer.trim().parse::<usize>().ok().filter(|n| *n >= 1 && *n <= decisions.len()).map(|n| n - 1).or_else(|| {
        labels.iter().position(|l| l == answer.trim()).or_else(|| decisions.iter().position(|d| d["kind"] == answer.trim()))
    });
    let Some(i) = idx else {
        return json!({"sent": false, "error": "bad_choice", "options": labels});
    };
    let d = &decisions[i];
    let mut body = Map::new();
    body.insert("approval_id".into(), json!(id));
    body.insert("decision".into(), d["kind"].clone());
    body.insert("notification_channel".into(), json!("ui"));
    if let Some(r) = card.get("message_revision").filter(|v| !v.is_null()) {
        body.insert("expected_message_revision".into(), r.clone());
    }
    if let Some(sc) = d.get("scope").filter(|v| !v.is_null()) {
        body.insert("always_scope".into(), sc.clone());
        if d["kind"].as_str().map_or(false, |k| k.starts_with("allow_always")) {
            body.insert("allow_always_scope".into(), sc.clone());
        }
    }
    let path = routes::APPROVAL_DECIDE.path_with(&[("approval_id", id)]);
    let r = connect().and_then(|(mut gw, _)| {
        let r = rpc(&mut gw, routes::APPROVAL_DECIDE, &path, Some(&Value::Object(body)), 30);
        gw.close();
        r
    });
    let (st, _) = match r {
        Ok(x) => x,
        Err(e) => {
            let mut v = err(&e);
            v["sent"] = json!(false);
            return v;
        }
    };
    let label = labels.get(i).cloned().unwrap_or_default();
    append(&[json!({"kind": "sent", "role": "user", "text": format!("[승인 결정] {label}"), "source": "claude", "at": now(), "seq": null, "id": format!("decide-{id}"), "ok": st == 200})]);
    if st == 200 {
        // 카드를 닫힌 상태로 기록(같은 id로 덮어 본다)
        let mut closed = card.clone();
        closed["state"] = json!("answered");
        closed["at"] = json!(card.get("at").cloned().unwrap_or(json!(now())));
        let mut c = read_json(&core::cursor_path());
        let mut cards = c.get("cards").cloned().filter(Value::is_object).unwrap_or_else(|| json!({}));
        cards[id] = json!("answered");
        c["cards"] = cards;
        let _ = write_private(&core::cursor_path(), &c);
    }
    json!({"sent": st == 200, "status": st, "bot": "muse", "decision": d["kind"]})
}

#[cfg(test)]
mod flow_tests {
    //! 가짜 게이트웨이로 보내기·기다림 뒤 이어받기·승인 카드 흐름을 시험한다(AC-09.2, AC-09.3).
    use super::*;
    use crate::muse::gateway::tests::{fake_gateway_with, Handler, ENV_LOCK};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    struct Env {
        _g: std::sync::MutexGuard<'static, ()>,
        dir: std::path::PathBuf,
    }
    impl Drop for Env {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
            std::env::remove_var("OHEASY_HOME");
            std::env::remove_var("OHEASY_MUSE_GW");
            std::env::remove_var("OHEASY_STORE");
            std::env::remove_var("OHEASY_WAIT_CAP");
            core::set_bot("");
        }
    }

    /// 격리 홈 + 파일 보관소 + 만료 안 된 세션(인증 서버 호출 없이 바로 게이트웨이로)
    fn env(tag: &str, gw_base: &str) -> Env {
        let g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("oheasy-muse-{tag}-{}-{}", std::process::id(), now() as u64));
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var("OHEASY_HOME", &dir);
        std::env::set_var("OHEASY_MUSE_GW", gw_base);
        std::env::set_var("OHEASY_STORE", "file");
        std::env::set_var("OHEASY_WAIT_CAP", "1");
        core::set_bot("muse");
        store::set(K_COOKIE, "hatch_sess=TESTCOOKIE").unwrap();
        let exp = now() as u64 + 3600;
        store::set(K_SESSION, &json!({"access_token": "A", "vm_id": "vm-1", "vm_name": "vm-1", "hatch_token": "H", "expiry": exp}).to_string()).unwrap();
        Env { _g: g, dir }
    }

    fn ev(seq: i64, name: &str, text: &str, status: Option<&str>, mid: &str) -> Value {
        let mut p = json!({"display_text": text, "message_id": mid, "role": if name == "message.user" { "user" } else { "assistant" }});
        if let Some(s) = status {
            p["status"] = json!(s);
        }
        json!({"seq": seq, "event_name": name, "occurred_at_ms": (now() * 1000.0), "message_id": mid, "payload": p})
    }

    #[test]
    fn workspace_files_only() {
        assert_eq!(workspace_path("sandbox://workspace/imagine_media/a.mp4").as_deref(), Some("imagine_media/a.mp4"));
        for bad in ["sandbox://workspace/../etc/passwd", "sandbox://workspace//x", "https://x.com/a.mp4", "sandbox://workspace/a\\b", "sandbox://workspace/a/./b", "sandbox://workspace/"] {
            assert!(workspace_path(bad).is_none(), "{bad}");
        }
        let ev = json!({"resources": [
            {"kind": "citation", "label": "w", "uri": "https://weather.com"},
            {"kind": "video", "label": "x\u{202e}.mp4", "mime_type": "video/mp4", "uri": "sandbox://workspace/m/x.mp4"},
            {"kind": "file", "label": "bad", "uri": "sandbox://workspace/../y"}]});
        let f = resources(&ev);
        assert_eq!(f.len(), 1);
        assert_eq!(f[0]["uri"], "sandbox://workspace/m/x.mp4");
        assert!(!f[0]["label"].as_str().unwrap().contains('\u{202e}'));
    }

    #[test]
    fn muse_resume_after_wait_and_late_notice() {
        let released = Arc::new(AtomicUsize::new(0));
        let r2 = released.clone();
        let h: Handler = Arc::new(move |verb, path, _body| {
            let base = vec![ev(10, "message.assistant", "옛 답", Some("completed"), "m10")];
            let body = match (verb, path.split('?').next().unwrap_or(path)) {
                ("GET", "/chat/history") => {
                    let mut evs = base.clone();
                    if r2.load(Ordering::SeqCst) > 0 {
                        evs.push(ev(11, "message.user", "일정 정리해 줘", Some("completed"), "u11"));
                        evs.push(ev(12, "message.assistant", "정리 중", None, "m12")); // 아직 쓰는 중
                    }
                    if r2.load(Ordering::SeqCst) > 1 {
                        evs.pop();
                        evs.push(ev(12, "message.assistant", "이번 주 일정 3건입니다", Some("completed"), "m12"));
                    }
                    json!({"ok": true, "result": {"chat_events": evs, "has_more": false}})
                }
                ("POST", "/chat/stream") => json!({"message_id": "u11", "session_id": "s"}),
                ("GET", "/approvals") => json!({"pending_approvals": []}),
                _ => json!({}),
            };
            (200, body.to_string().into_bytes())
        });
        let gw = fake_gateway_with(0, Some(h));
        let _e = env("resume", &gw.base);
        // 처음 폴링은 지금까지의 이력을 옛 대화로 넘긴다
        assert_eq!(poll().unwrap()["new"], 0);
        let s = send("일정 정리해 줘", "claude", None);
        assert_eq!(s["sent"], true, "{s}");
        released.store(1, Ordering::SeqCst); // 서버에 에코와 쓰는 중인 답만 있음
        let w = core::wait(1, 0.5);
        assert!(w["status"] == "timeout" || w["status"] == "working", "{w}");
        assert!(core::ledger(50).iter().all(|e| e["text"] != "정리 중"), "쓰는 중인 답이 기록되면 안 됨");
        // 커서는 완결된 곳까지만 나아갔다
        assert_eq!(read_json(&core::cursor_path())["seq"], 11);
        released.store(2, Ordering::SeqCst); // 답 완결
        let p = core::poll();
        assert_eq!(p["new"], 1, "{p}");
        let late = core::late_replies();
        assert_eq!(late.len(), 1);
        assert_eq!(late[0]["bot"], "muse");
        let a = core::ack_late();
        assert_eq!(a["count"], 1);
        let r = core::read(&[], true);
        assert!(r["items"][0]["data"].as_str().unwrap().contains("이번 주 일정 3건입니다"));
    }

    #[test]
    fn muse_approval_card_and_decide() {
        let decided: Arc<Mutex<Vec<(String, Value)>>> = Arc::new(Mutex::new(Vec::new()));
        let d2 = decided.clone();
        let h: Handler = Arc::new(move |verb, path, body| {
            let out = match (verb, path.split('?').next().unwrap_or(path)) {
                ("GET", "/chat/history") => json!({"ok": true, "result": {"chat_events": []}}),
                ("GET", "/approvals") => json!({"pending_approvals": [{
                    "approval_id": "ap1", "status": "pending", "requested_at_ms": now() * 1000.0 + 60000.0,
                    "display": {"permission_question": {"text": "{assistant}가 메일을 보내도 될까요?"}},
                    "decision_options": [{"kind": "allow_once", "label_text": "이번만 허용"}, {"kind": "deny", "label_text": "거절"}],
                    "message_revision": 2}]}),
                ("POST", p) if p.starts_with("/approvals/") => {
                    d2.lock().unwrap().push((p.to_string(), serde_json::from_slice(body).unwrap_or(Value::Null)));
                    json!({"approval": {"status": "approved"}})
                }
                _ => json!({}),
            };
            (200, out.to_string().into_bytes())
        });
        let gw = fake_gateway_with(0, Some(h));
        let _e = env("approval", &gw.base);
        poll().unwrap();
        let card = core::open_card().expect("승인 카드가 열려야 함");
        assert_eq!(card["card_kind"], "approval");
        assert_eq!(card["bot"], "muse");
        assert_eq!(card["options"], json!(["이번만 허용", "거절"]));
        // 정책 spend(오너 결정 A-03): 확인 토큰 없이 결정 가능
        assert!(!crate::confirm::gated("muse", &card));
        let r = decide(&card, "1");
        assert_eq!(r["sent"], true, "{r}");
        let got = decided.lock().unwrap().clone();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].0, "/approvals/ap1/decide");
        assert_eq!(got[0].1["decision"], "allow_once");
        assert_eq!(got[0].1["expected_message_revision"], 2);
        // 결정 뒤 카드는 닫힘
        assert!(core::open_card().is_none());
        // 서버 키가 방금 바뀌었으면 10분 동안은 확인 토큰이 필요
        let mut a = read_json(&account_path());
        a["pin_rotated_at"] = json!(now());
        write_private(&account_path(), &a).unwrap();
        assert!(crate::confirm::gated("muse", &card));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn muse_approval_card_from_sentinel() {
        let ap = json!({"approval_id": "ap1", "status": "pending", "requested_at_ms": 1_800_000_000_000.0_f64,
            "display": {"permission_question": {"text": "{assistant}가 메일을 보내도 될까요?"}, "action_description": "gmail 발송"},
            "decision_options": [{"kind": "allow_once", "label_text": "이번만 허용"}, {"kind": "allow_always_x", "label_text": "항상 허용", "label": {"scope": "gmail"}}, {"kind": "deny", "label_text": "거절"}],
            "message_revision": 3});
        let c = approval_card(&ap).unwrap();
        assert_eq!(c["card_kind"], "approval");
        assert_eq!(c["options"], json!(["이번만 허용", "항상 허용", "거절"]));
        assert!(c["text"].as_str().unwrap().starts_with("뮤즈가 메일을 보내도 될까요?"));
        assert!(approval_card(&json!({"approval_id": "x", "status": "approved"})).is_none());
        assert!(approval_card(&json!({"approval_id": "x", "status": "pending", "request_expires_at_ms": 1000.0})).is_none());
    }
    #[test]
    fn muse_reply_classification() {
        let done = json!({"event_name": "message.assistant", "seq": 5, "payload": {"display_text": "\u{2068}56\u{2069}", "status": "completed", "message_id": "m5", "reply_to_message_id": "m4"}});
        assert_eq!(classify(&done), Some(("reply", true)));
        assert_eq!(payload_text(&done), "56");
        let partial = json!({"event_name": "message.assistant", "seq": 6, "payload": {"display_text": "5", "message_id": "m6"}});
        assert_eq!(classify(&partial), Some(("reply", false)));
        let push = json!({"event_name": "message.assistant", "seq": 7, "payload": {"display_text": "알림", "status": "completed", "message_id": "m7", "reply_to_message_id": "m7"}});
        assert_eq!(classify(&push), Some(("push", true)));
        assert_eq!(classify(&json!({"event_name": "delta.presentation"})), None);
        assert_eq!(unhex(&hex(&[7u8; 32])), Some([7u8; 32]));
    }
}
