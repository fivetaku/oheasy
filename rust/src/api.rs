//! 피클 API 클라이언트: Pickle 백엔드 직접 호출.
//!
//! 프로토콜 출처: junhoyeo/openpickle(MIT) 클라이언트 프로필·경로, piratetalk/pickle-cli 문서의 사실.
//! 세션은 ~/.oheasy/session.json (0600). 전화번호·인증번호는 저장하지 않는다.

use crate::fsutil::{home, now, read_json_file, read_text, write_private};
use serde_json::{json, Map, Value};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

pub const BASE: &str = "https://character-api-prod.picklemem.com";

/// 시험용으로만 서버 주소를 바꾼다(OHEASY_BASE). 평소에는 BASE.
fn base() -> String {
    std::env::var("OHEASY_BASE").unwrap_or_else(|_| BASE.to_string())
}
// 카카오 공개 네이티브 앱 설정 (openpickle kakao.rs, MIT — 비밀값 아님)
pub const KAKAO_KEY: &str = "41aae57a320049f89503212f8452b399";
pub const KAKAO_KA: &str = "sdk/2.24.4 sdk_type/swift os/ios-18.1 lang/ko-KR res/1179x2556 device/iPhone origin/com.pickle.client appPkg/com.pickle.client";
const LOG_MAX: u64 = 1_000_000;

pub fn kakao_scheme() -> String {
    format!("kakao{KAKAO_KEY}")
}
pub fn kakao_redirect() -> String {
    format!("kakao{KAKAO_KEY}://oauth")
}
pub fn sess_path() -> PathBuf {
    home().join("session.json")
}
pub fn log_path() -> PathBuf {
    home().join("probe_a.log")
}
pub fn pending_path() -> PathBuf {
    home().join("pending.json")
}
pub fn redirect_path() -> PathBuf {
    home().join("kakao-redirect.txt")
}

fn profile() -> (String, String) {
    (
        std::env::var("OHEASY_APP_VERSION").unwrap_or_else(|_| "1.1.19".into()),
        std::env::var("OHEASY_APP_BUILD").unwrap_or_else(|_| "202611071128".into()),
    )
}

fn launch_id() -> &'static str {
    static L: OnceLock<String> = OnceLock::new();
    L.get_or_init(|| uuid::Uuid::new_v4().to_string())
}

fn agent() -> &'static ureq::Agent {
    static A: OnceLock<ureq::Agent> = OnceLock::new();
    A.get_or_init(|| ureq::AgentBuilder::new().timeout(Duration::from_secs(30)).redirects(0).build())
}

/// 진단 로그. 패널이 몇 초마다 폴링하므로 성공한 GET은 남기지 않고, 1MB를 넘으면 끝부분만 .1로 남긴다.
pub fn log(event: &str, kw: Map<String, Value>) {
    if event == "http"
        && kw.get("method").and_then(Value::as_str) == Some("GET")
        && kw.get("status").and_then(Value::as_u64).unwrap_or(0) < 400
    {
        return;
    }
    let p = log_path();
    let _ = std::fs::create_dir_all(home());
    if let Ok(md) = std::fs::metadata(&p) {
        if md.len() > LOG_MAX {
            if let Ok(mut f) = std::fs::File::open(&p) {
                let keep = (LOG_MAX / 4) as i64;
                let _ = f.seek(SeekFrom::End(-keep));
                let mut tail = Vec::new();
                let _ = f.read_to_end(&mut tail);
                let start = tail.iter().position(|b| *b == b'\n').map(|i| i + 1).unwrap_or(0);
                let _ = crate::fsutil::write_private_bytes(&p.with_extension("log.1"), &tail[start..]);
                let _ = std::fs::remove_file(&p);
            }
        }
    }
    let mut obj = Map::new();
    obj.insert("t".into(), json!(utc_stamp(crate::fsutil::now() as i64)));
    obj.insert("event".into(), json!(event));
    if let Value::Object(clean) = crate::secret::scrub_value(&Value::Object(kw)) {
        obj.extend(clean);
    }
    if let Ok(mut f) = crate::fsutil::open_append_private(&p) {
        let _ = writeln!(f, "{}", Value::Object(obj));
    }
}

/// UTC ISO-8601 시각(외부 시간 크레이트 없이). 날짜 계산은 Howard Hinnant의 civil_from_days.
fn utc_stamp(secs: i64) -> String {
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

/// HTTP 기록은 상태·길이·오류 코드만 남긴다. 본문과 쿼리 문자열은 남기지 않는다(비밀값이 섞일 수 있다).
fn http_log(method: &str, path: &str, status: u16, body: Option<&str>) {
    let mut m = Map::new();
    m.insert("method".into(), json!(method));
    m.insert("path".into(), json!(path.split('?').next().unwrap_or(path)));
    m.insert("status".into(), json!(status));
    if let Some(b) = body {
        m.insert("len".into(), json!(b.len()));
        if let Some(code) = error_code(b) {
            m.insert("code".into(), json!(code));
        }
    }
    log("http", m);
}

/// 오류 본문에서 짧은 코드만 꺼낸다(`detail`·`error`·`code`·`type` 값이 40자 이하 식별자일 때).
pub fn error_code(body: &str) -> Option<String> {
    let v: Value = serde_json::from_str(body).ok()?;
    ["detail", "error", "code", "type", "reason"].iter().find_map(|k| {
        let s = v.get(*k)?.as_str()?;
        (s.len() <= 40 && s.chars().all(|c| c.is_ascii_alphanumeric() || "_-.".contains(c))).then(|| s.to_string())
    })
}

fn with_headers(mut req: ureq::Request, auth: Option<&str>) -> ureq::Request {
    let (ver, build) = profile();
    for (k, v) in [
        ("User-Agent", format!("Pickle/{build} CFNetwork/3860.700.1 Darwin/25.6.0")),
        ("Accept-Language", "ko-KR,ko;q=0.9".into()),
        ("X-Client-Version", ver),
        ("X-Client-Build", build),
        ("X-Client-Launch-Id", launch_id().into()),
        ("X-Client-Platform", "ios".into()),
        ("X-Client-Timezone", "Asia/Seoul".into()),
        ("X-Pickle-Language", "ko".into()),
        ("X-Pickle-Language-Source", "device_language".into()),
        ("X-Pickle-Device-Region", "KR".into()),
        ("X-Pickle-Store-Country-Resolved", "true".into()),
        ("X-Pickle-Storefront-Country", "KOR".into()),
        ("X-Pickle-Sign-In-Flow", "2".into()),
        ("X-Pickle-Onboarding-Flow", "4".into()),
    ] {
        req = req.set(k, &v);
    }
    if let Some(a) = auth {
        req = req.set("Authorization", &format!("Bearer {a}"));
    }
    req
}

/// 백엔드 호출. (status, json) — 본문이 JSON이 아니면 {"_raw": 앞 300자}.
pub fn call(method: &str, path: &str, body: Option<&Value>, auth: Option<&str>, extra: &[(&str, &str)]) -> (u16, Value) {
    let mut req = with_headers(agent().request(method, &format!("{}{path}", base())), auth);
    for (k, v) in extra {
        req = req.set(k, v);
    }
    let res = match body {
        Some(b) => req.set("Content-Type", "application/json").send_string(&b.to_string()),
        None => req.call(),
    };
    let (status, raw) = match res {
        Ok(r) => (r.status(), r.into_string().unwrap_or_default()),
        Err(ureq::Error::Status(code, r)) => (code, r.into_string().unwrap_or_default()),
        Err(e) => (0, format!("{e}")),
    };
    http_log(method, path, status, if status >= 400 || status == 0 { Some(&raw) } else { None });
    match serde_json::from_str::<Value>(&raw) {
        Ok(v) => (status, v),
        Err(_) => (status, json!({"_raw": crate::secret::scrub(&raw.chars().take(300).collect::<String>())})),
    }
}

pub const SESSION_KEY: &str = "pickle-session";

/// 세션을 읽는다. 토큰은 OS 보관소에 있고 session.json에는 보관소 이름·만료 시각만 있다.
/// 0.5.3 이하의 평문 session.json이면 이 자리에서 보관소로 옮긴다.
pub fn load() -> Option<Value> {
    let meta = read_json_file(&sess_path())?;
    if meta.get("token").is_some() {
        // 옛 평문 세션: 보관소에 먼저 쓰고 확인한 뒤에만 파일을 메타로 바꾼다(중간에 끊기면 다음 실행이 다시 옮긴다)
        return match save(&meta) {
            Ok(()) => Some(meta),
            Err(e) => {
                eprintln!("oheasy: 세션을 보관소로 옮기지 못했습니다: {}", crate::secret::scrub(&e.to_string()));
                Some(meta)
            }
        };
    }
    let key = meta.get("key").and_then(Value::as_str)?;
    let kind = meta.get("store").and_then(Value::as_str).map(crate::store::Kind::parse);
    let raw = crate::store::get(key, kind)?;
    serde_json::from_str(&raw).ok()
}

/// 세션 저장: 토큰 묶음은 보관소, session.json은 메타만.
pub fn save(s: &Value) -> std::io::Result<()> {
    let kind = crate::store::set(SESSION_KEY, &s.to_string()).map_err(std::io::Error::other)?;
    if std::env::var("OHEASY_TEST_CRASH").as_deref() == Ok("after_store_write") {
        std::process::exit(86); // 시험용: 보관소에 쓴 직후 강제 종료
    }
    write_private(
        &sess_path(),
        &json!({"store": kind.name(), "key": SESSION_KEY, "jwt_exp": s.get("jwt_exp"), "user_id": s.get("user_id"), "v": 2}),
    )
}

/// 보관소 종류("keychain"|"credman"|"file"), 세션이 없으면 None.
pub fn store_kind() -> Option<String> {
    read_json_file(&sess_path()).and_then(|m| m.get("store").and_then(Value::as_str).map(String::from))
}

/// 로그아웃: 보관소 항목과 메타 파일을 지운다.
pub fn forget() {
    let _ = std::fs::remove_file(refresh_block_path());
    crate::store::del(SESSION_KEY);
    let _ = std::fs::remove_file(sess_path());
}

/// 유효한 액세스 토큰. 만료가 가까우면 회전형 리프레시로 갱신하고 새 세션 토큰을 즉시 저장한다.
/// 호출자는 프로세스 간 잠금(core::locked) 안에서 불러야 한다.
/// 갱신이 401로 거절되면 표식을 남겨 다시 로그인할 때까지 서버에 재시도하지 않는다
/// (2026-12-19 실측: 패널 4초 폴링이 거절된 갱신을 5천 번 넘게 반복했다).
pub fn refresh_block_path() -> std::path::PathBuf {
    crate::fsutil::home().join("refresh_blocked.json")
}

pub fn jwt() -> Result<String, String> {
    if let Some(b) = crate::fsutil::read_json_file(&refresh_block_path()) {
        let code = b.get("code").and_then(Value::as_str).unwrap_or("");
        return Err(format!("refresh 거절됨({code}) — 다시 로그인해야 한다"));
    }
    let mut s = load().ok_or("세션이 없습니다")?;
    let exp = s.get("jwt_exp").and_then(Value::as_f64).unwrap_or(0.0);
    if exp - 60.0 > now() {
        if let Some(j) = s.get("jwt").and_then(Value::as_str) {
            return Ok(j.to_string());
        }
    }
    let token = s.get("token").and_then(Value::as_str).ok_or("세션 토큰이 없습니다")?.to_string();
    let (st, d) = call(
        "POST",
        "/api/login-sessions/refresh",
        Some(&json!({"login_session_token": token})),
        None,
        &[("X-Pickle-Login-Session-Rotation", "1")],
    );
    if st != 200 {
        let code = d.get("detail").or(d.get("error")).and_then(Value::as_str).map(|c| crate::secret::scrub(c)).unwrap_or_default();
        if st == 401 || st == 403 {
            let _ = crate::fsutil::write_private(&refresh_block_path(), &json!({"status": st, "code": code, "at": now()}));
        }
        return Err(format!("refresh 실패 {st} {code}").trim().to_string());
    }
    let j = d.get("login_session_jwt").and_then(Value::as_str).ok_or("refresh 응답에 jwt 없음")?.to_string();
    s["jwt"] = json!(j);
    s["jwt_exp"] = json!(now() + 240.0); // access token 5분
    if let Some(t) = d.get("login_session_token").and_then(Value::as_str) {
        s["token"] = json!(t); // 체인 회전: 즉시 저장
    }
    save(&s).map_err(|e| e.to_string())?;
    Ok(j)
}

pub fn issued(d2: &Value) -> std::io::Result<()> {
    let _ = std::fs::remove_file(refresh_block_path());
    save(&json!({
        "token": d2.get("login_session_token"),
        "jwt": d2.get("login_session_jwt"),
        "jwt_exp": now() + 240.0,
        "user_id": d2.get("user_id"),
    }))?;
    eprintln!("로그인 성공. 세션은 {}에 저장했습니다.", store_kind().unwrap_or_default());
    Ok(())
}

pub fn phone_start(phone: &str) -> bool {
    let mut p: String = phone.trim().chars().filter(|c| *c != '-' && *c != ' ').collect();
    if p.starts_with("010") {
        p = format!("+82{}", &p[1..]);
    }
    let (st, d) = call("POST", "/api/login-sessions/phone-code", Some(&json!({"phone": p, "region": "KR"})), None, &[]);
    if st == 409 && d.get("detail").and_then(Value::as_str) == Some("phone_taken") {
        let method = d.get("method").and_then(Value::as_str).unwrap_or("");
        eprintln!("이 번호는 '{method}' 로그인으로 가입된 계정이라 SMS 로그인이 막혀 있습니다.");
        if method == "kakao" {
            eprintln!("→ oheasy login 으로 카카오 로그인을 하세요.");
        }
        return false;
    }
    let pid = match d.get("pending_id") {
        Some(v) if st == 200 => v.clone(),
        _ => {
            eprintln!("phone-code: {st}");
            return false;
        }
    };
    let _ = write_private(&pending_path(), &json!({"kind": "phone", "pending_id": pid, "t": now()}));
    eprintln!("SMS를 보냈습니다. 받은 인증번호로 login-code 를 실행하세요.");
    true
}

pub fn phone_finish(code: &str) -> bool {
    let Some(p) = read_json_file(&pending_path()) else {
        eprintln!("먼저 login-phone 을 실행하세요");
        return false;
    };
    let (st, d2) = call(
        "POST",
        "/api/login-sessions",
        Some(&json!({"kind": "phone_code", "pending_id": p.get("pending_id"), "code": code.trim()})),
        None,
        &[],
    );
    if st == 200 && d2.get("status").and_then(Value::as_str) == Some("issued") {
        let _ = issued(&d2);
        let _ = std::fs::remove_file(pending_path());
        return true;
    }
    eprintln!("실패: {st} {}", crate::secret::scrub(&d2.get("status").or(d2.get("detail")).unwrap_or(&Value::Null).to_string()));
    false
}

fn b64url(bytes: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// 카카오 로그인 시작: PKCE 생성 → 리다이렉트 처리기 설치·전환 → 브라우저 열기.
pub fn kakao_start(open_browser: bool) -> Result<(), String> {
    use rand::RngCore;
    use sha2::{Digest, Sha256};
    let mut raw = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut raw);
    let verifier = b64url(&raw);
    let challenge = b64url(&Sha256::digest(verifier.as_bytes()));
    let _ = std::fs::remove_file(redirect_path());
    crate::handler::ensure()?;
    let prev = crate::handler::switch_to_ours(read_json_file(&pending_path()))?;
    write_private(&pending_path(), &json!({"kind": "kakao", "verifier": verifier, "t": now(), "prev_handler": prev}))
        .map_err(|e| e.to_string())?;
    let mut u = url::Url::parse("https://kauth.kakao.com/oauth/authorize").unwrap();
    u.query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", KAKAO_KEY)
        .append_pair("redirect_uri", &kakao_redirect())
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("ka", KAKAO_KA);
    eprintln!("카카오 로그인 주소: {u}");
    if open_browser {
        crate::handler::open_url(u.as_str());
    }
    eprintln!("브라우저에서 로그인을 마치고 '열기'를 허용하면 이어서 진행됩니다.");
    Ok(())
}

/// 리다이렉트 주소에서 code를 꺼낸다. 스킴·호스트가 우리 것인지, code가 하나뿐인지 확인한다.
pub fn parse_redirect(arg: &str) -> Result<String, String> {
    let arg = arg.trim();
    if !arg.contains("://") {
        return if arg.is_empty() { Err("code가 비어 있습니다".into()) } else { Ok(arg.to_string()) };
    }
    let u = url::Url::parse(arg).map_err(|e| format!("리다이렉트 주소를 읽지 못했습니다: {e}"))?;
    if u.scheme() != kakao_scheme() || u.host_str() != Some("oauth") {
        return Err("카카오 로그인 리다이렉트 주소가 아닙니다".into());
    }
    let pairs: Vec<(String, String)> = u.query_pairs().map(|(k, v)| (k.into_owned(), v.into_owned())).collect();
    if let Some((_, e)) = pairs.iter().find(|(k, _)| k == "error") {
        return Err(format!("카카오 로그인 거부: {e}"));
    }
    let codes: Vec<&String> = pairs.iter().filter(|(k, _)| k == "code").map(|(_, v)| v).collect();
    match codes.as_slice() {
        [c] if !c.is_empty() => Ok((*c).clone()),
        _ => Err("리다이렉트에 code가 정확히 하나 있어야 합니다".into()),
    }
}

pub fn kakao_finish(arg: Option<&str>, wait_secs: u64) -> Result<(), String> {
    let r = kakao_finish_inner(arg, wait_secs);
    crate::handler::restore(read_json_file(&pending_path()));
    let _ = std::fs::remove_file(pending_path());
    r
}

fn kakao_finish_inner(arg: Option<&str>, wait_secs: u64) -> Result<(), String> {
    let arg = match arg {
        Some(a) => a.to_string(),
        None => {
            let deadline = now() + wait_secs as f64;
            while !redirect_path().exists() && now() < deadline {
                std::thread::sleep(Duration::from_secs(1));
            }
            if !redirect_path().exists() {
                return Err("리다이렉트를 받지 못했습니다(시간 초과).".into());
            }
            let a = read_text(&redirect_path()).unwrap_or_default();
            let _ = std::fs::remove_file(redirect_path());
            a
        }
    };
    let code = parse_redirect(&arg)?;
    let p = read_json_file(&pending_path()).ok_or("로그인 대기 정보가 없습니다. 다시 로그인하세요")?;
    let verifier = p.get("verifier").and_then(Value::as_str).ok_or("verifier 없음")?;
    let res = agent()
        .post("https://kauth.kakao.com/oauth/token")
        .set("KA", KAKAO_KA)
        .send_form(&[
            ("grant_type", "authorization_code"),
            ("client_id", KAKAO_KEY),
            ("redirect_uri", &kakao_redirect()),
            ("code", &code),
            ("code_verifier", verifier),
            ("ios_bundle_id", "com.pickle.client"),
        ]);
    let tok: Value = match res {
        Ok(r) => serde_json::from_str(&r.into_string().unwrap_or_default()).map_err(|e| e.to_string())?,
        Err(ureq::Error::Status(code, _)) => {
            http_log("POST", "kauth/token", code, None);
            return Err(format!("카카오 토큰 교환 실패 {code}"));
        }
        Err(e) => return Err(format!("카카오 토큰 교환 실패 {e}")),
    };
    let id_token = tok.get("id_token").and_then(Value::as_str).ok_or("카카오 응답에 id_token 없음")?;
    let (st, d2) = call(
        "POST",
        "/api/login-sessions",
        Some(&json!({"provider": "kakao", "kind": "id_token", "id_token": id_token})),
        None,
        &[],
    );
    if st == 200 && d2.get("status").and_then(Value::as_str) == Some("issued") {
        issued(&d2).map_err(|e| e.to_string())
    } else {
        Err(format!("Pickle 로그인 결과: {st} {}", crate::secret::scrub(&d2.get("status").or(d2.get("detail")).unwrap_or(&Value::Null).to_string())))
    }
}

pub fn revoke() {
    if let Some(s) = load() {
        if let Some(t) = s.get("token") {
            let _ = call("POST", "/api/login-sessions/revoke", Some(&json!({"login_session_token": t})), None, &[]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn utc_stamps() {
        assert_eq!(utc_stamp(0), "1970-01-01T00:00:00Z");
        assert_eq!(utc_stamp(1_796_627_373), "2026-12-07T07:09:33Z");
        assert_eq!(utc_stamp(951_782_400), "2000-02-29T00:00:00Z");
    }
    #[test]
    fn redirect_parsing() {
        let ok = format!("kakao{KAKAO_KEY}://oauth?code=ABC");
        assert_eq!(parse_redirect(&ok).unwrap(), "ABC");
        assert!(parse_redirect("https://evil.example/oauth?code=ABC").is_err());
        assert!(parse_redirect(&format!("kakao{KAKAO_KEY}://other?code=ABC")).is_err());
        assert!(parse_redirect(&format!("kakao{KAKAO_KEY}://oauth?code=A&code=B")).is_err());
        assert!(parse_redirect(&format!("kakao{KAKAO_KEY}://oauth?error=access_denied")).is_err());
        assert_eq!(parse_redirect("RAWCODE").unwrap(), "RAWCODE");
    }
}
