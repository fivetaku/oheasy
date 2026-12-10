//! muse.ai 인증 체인: 쿠키 → access_token → vm_id → hatch 토큰, 그리고 VM 깨우기.
//!
//! 명세: PROTOCOL-SPEC.md §1. NET-PROBE 실측: Sec-Fetch-*·Origin이 없으면 403, 있으면 지문 없는 평범한 TLS로도 통과.
//! 그래서 모든 요청에 브라우저 헤더 묶음을 붙인다. TLS는 ureq 기본(rustls + webpki 루트, 검증 켜짐) 그대로 쓴다.
//! 토큰·쿠키는 어디에도 출력하지 않는다. 오류 문구는 MuseError::new가 scrub한다.

use super::{MuseError, Session};
use serde_json::{json, Value};
use std::time::Duration;

pub const BASE: &str = "https://muse.ai";
pub const ORIGIN: &str = "https://muse.ai";
pub const REFERER: &str = "https://muse.ai/";
/// 쿠키는 발급한 브라우저 UA에 묶인다(§1.1). 기본은 macOS Chrome, 다르면 OHEASY_MUSE_UA로 맞춘다.
pub const DEFAULT_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/153.0.0.0 Safari/537.36";
/// hatch 토큰을 믿는 시간. 실제 수명은 미확인(§9-5)이라 A처럼 15분만 믿는다.
pub const HATCH_TOKEN_TTL_SECS: u64 = 15 * 60;

pub fn user_agent() -> String {
    std::env::var("OHEASY_MUSE_UA").ok().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| DEFAULT_UA.to_string())
}

/// muse.ai HTTP 클라이언트. base는 시험용으로만 OHEASY_MUSE_BASE로 바꾼다.
pub struct Client {
    base: String,
    agent: ureq::Agent,
}

impl Client {
    pub fn new(base: &str) -> Self {
        // 리다이렉트는 따라가지 않는다(쿠키·토큰이 다른 호스트로 새지 않게)
        let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(30)).redirects(0).build();
        Self { base: base.trim_end_matches('/').to_string(), agent }
    }

    pub fn from_env() -> Self {
        Self::new(&std::env::var("OHEASY_MUSE_BASE").unwrap_or_else(|_| BASE.to_string()))
    }

    /// 공통 헤더를 붙여 호출하고 (status, JSON)을 돌려준다. 401 → login_required, 403 → forbidden.
    fn call(&self, method: &str, path: &str, cookie: &str, bearer: Option<&str>, body: Option<&Value>) -> Result<Value, MuseError> {
        let cookie = clean_cookie(cookie)?;
        let mut req = self
            .agent
            .request(method, &format!("{}{}", self.base, path))
            .set("User-Agent", &user_agent())
            .set("Referer", REFERER)
            .set("Origin", ORIGIN)
            .set("Sec-Fetch-Site", "same-origin")
            .set("Sec-Fetch-Mode", "cors")
            .set("Sec-Fetch-Dest", "empty")
            .set("Accept", "application/json")
            .set("Cookie", &cookie);
        if let Some(t) = bearer {
            req = req.set("Authorization", &format!("Bearer {t}"));
        }
        let res = match (method, body) {
            ("GET", _) => req.call(),
            (_, Some(b)) => req.set("Content-Type", "application/json").send_string(&b.to_string()),
            // auth/check는 빈 본문(§1.3)
            (_, None) => req.set("Content-Type", "application/json").send_bytes(&[]),
        };
        match res {
            Ok(r) => {
                let text = r.into_string().map_err(|e| MuseError::new("network", format!("{path} 응답 읽기 실패: {}", e.kind())))?;
                serde_json::from_str(&text).map_err(|_| MuseError::new("protocol", format!("{path} 응답이 JSON이 아니다")))
            }
            Err(ureq::Error::Status(code, _)) => Err(classify(code, path)),
            // 전송 오류 문구에는 URL이 들어갈 수 있어 종류만 남긴다
            Err(ureq::Error::Transport(t)) => Err(MuseError::new("network", format!("{path} 연결 실패({})", t.kind()))),
        }
    }

    /// `POST /api/auth/check` → access_token
    pub fn auth_check(&self, cookie: &str) -> Result<String, MuseError> {
        let v = self.call("POST", "/api/auth/check", cookie, None, None)?;
        str_field(&v, "access_token").ok_or_else(|| MuseError::new("login_required", "auth/check 응답에 access_token이 없다(쿠키 만료로 본다)"))
    }

    /// `GET /api/session` → (vm_id, vm_name). VM 재시작 중이면 vm_unavailable(재시도 대상).
    pub fn session(&self, cookie: &str, access_token: &str) -> Result<(String, String), MuseError> {
        let v = self.call("GET", "/api/session", cookie, Some(access_token), None)?;
        match str_field(&v, "vm_id") {
            Some(id) if valid_vm_id(&id) => {
                // vmName은 vm_id와 같다(§1.3 hatch/token 본문). 응답에 따로 있으면 그것을 쓴다.
                let name = str_field(&v, "vm_name").or_else(|| str_field(&v, "vmName")).filter(|n| valid_vm_id(n)).unwrap_or_else(|| id.clone());
                Ok((id, name))
            }
            Some(_) => Err(MuseError::new("protocol", "vm_id 형식이 이상하다")),
            None => Err(MuseError::new("vm_unavailable", "VM이 아직 준비되지 않았다(재시작 중일 수 있음)")),
        }
    }

    /// `POST /api/hatch/token {vmAddress, vmName}` → hatch 토큰
    pub fn hatch_token(&self, cookie: &str, access_token: &str, vm_id: &str, vm_name: &str) -> Result<String, MuseError> {
        let body = json!({"vmAddress": format!("wss://{vm_id}.metaaivm.com/"), "vmName": vm_name});
        let v = self.call("POST", "/api/hatch/token", cookie, Some(access_token), Some(&body))?;
        str_field(&v, "token").ok_or_else(|| MuseError::new("protocol", "hatch/token 응답에 token이 없다"))
    }

    /// `POST /api/hatch/vm/wake {vm_id, retry_count}`
    pub fn wake(&self, cookie: &str, access_token: &str, vm_id: &str, retry_count: u32) -> Result<(), MuseError> {
        let body = json!({"vm_id": vm_id, "retry_count": retry_count});
        let bearer = (!access_token.is_empty()).then_some(access_token);
        self.call("POST", "/api/hatch/vm/wake", cookie, bearer, Some(&body)).map(|_| ())
    }

    /// 체인 전체: auth/check → session → hatch/token. 결과 Session의 expiry는 지금+15분.
    pub fn login(&self, cookie: &str) -> Result<Session, MuseError> {
        let cookie = clean_cookie(cookie)?;
        let access_token = self.auth_check(&cookie)?;
        let (vm_id, vm_name) = self.session(&cookie, &access_token)?;
        let hatch_token = self.hatch_token(&cookie, &access_token, &vm_id, &vm_name)?;
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        Ok(Session { cookie, access_token, vm_id, vm_name, hatch_token, expiry: now + HATCH_TOKEN_TTL_SECS })
    }
}

fn classify(code: u16, path: &str) -> MuseError {
    match code {
        401 => MuseError::new("login_required", format!("{path}: 401 — 쿠키가 만료됐거나 없다. 다시 로그인해야 한다")),
        403 => MuseError::new("forbidden", format!("{path}: 403 — 거절됨(브라우저 UA·헤더 불일치 가능)")),
        c => MuseError::new("http", format!("{path}: HTTP {c}")),
    }
}

fn str_field(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

/// vm_id는 URL·호스트 이름에 들어가므로 안전한 문자만 허용한다.
fn valid_vm_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 128 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// 쿠키 줄 검사: 줄바꿈 금지(헤더 주입), `hatch_sess`가 비어 있으면 login_required(§1.1).
pub fn clean_cookie(cookie: &str) -> Result<String, MuseError> {
    let c = cookie.trim();
    if c.contains(['\r', '\n', '\0']) {
        return Err(MuseError::new("bad_input", "쿠키에 줄바꿈이 들어 있다"));
    }
    let has_sess = c.split(';').filter_map(|kv| kv.split_once('=')).any(|(k, v)| k.trim() == "hatch_sess" && !v.trim().is_empty());
    if !has_sess {
        return Err(MuseError::new("login_required", "muse.ai 쿠키(hatch_sess)가 없다. 다시 로그인해야 한다"));
    }
    Ok(c.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Debug)]
    struct Seen {
        line: String,
        headers: Vec<(String, String)>,
        body: String,
    }

    /// 경로별 (status, 본문)을 돌려주는 작은 HTTP 흉내 서버. 받은 요청을 기록한다.
    fn mock(route: fn(&str) -> (u16, &'static str)) -> (String, Arc<Mutex<Vec<Seen>>>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let s2 = seen.clone();
        std::thread::spawn(move || {
            for s in l.incoming() {
                let Ok(mut s) = s else { continue };
                let mut rd = BufReader::new(s.try_clone().unwrap());
                let mut line = String::new();
                rd.read_line(&mut line).unwrap();
                let mut headers = Vec::new();
                let mut len = 0;
                loop {
                    let mut h = String::new();
                    if rd.read_line(&mut h).unwrap_or(0) == 0 || h == "\r\n" {
                        break;
                    }
                    let (k, v) = h.trim_end().split_once(':').unwrap();
                    let (k, v) = (k.trim().to_ascii_lowercase(), v.trim().to_string());
                    if k == "content-length" {
                        len = v.parse().unwrap();
                    }
                    headers.push((k, v));
                }
                let mut body = vec![0; len];
                rd.read_exact(&mut body).unwrap();
                let path = line.split_whitespace().nth(1).unwrap_or("").to_string();
                s2.lock().unwrap().push(Seen { line: line.trim().into(), headers, body: String::from_utf8_lossy(&body).into() });
                let (code, b) = route(&path);
                let _ = write!(s, "HTTP/1.1 {code} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{b}", b.len());
            }
        });
        (base, seen)
    }

    fn header<'a>(s: &'a Seen, k: &str) -> Option<&'a str> {
        s.headers.iter().find(|(h, _)| h == k).map(|(_, v)| v.as_str())
    }

    const COOKIE: &str = "datr=x1; hatch_sess=COOKIESECRET123456";

    #[test]
    fn muse_login_required_on_401() {
        let (base, seen) = mock(|_| (401, r#"{"type":"hatchAdmissionInvalidated","reason":"session","status":401}"#));
        let e = Client::new(&base).login(COOKIE).unwrap_err();
        assert_eq!(e.kind, "login_required");
        assert!(!e.message.contains("COOKIESECRET"));
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[test]
    fn muse_login_required_without_cookie() {
        // 네트워크에 나가기 전에 거른다(주소가 닿지 않는 곳이어도 같은 결과)
        for c in ["", "datr=x", "hatch_sess=", "hatch_sess= ; a=b"] {
            assert_eq!(Client::new("http://127.0.0.1:9").login(c).unwrap_err().kind, "login_required", "{c}");
        }
        assert_eq!(clean_cookie("hatch_sess=a\r\nX: y").unwrap_err().kind, "bad_input");
    }

    #[test]
    fn muse_login_required_forbidden_and_headers() {
        let (base, seen) = mock(|_| (403, r#"{"error":"Forbidden"}"#));
        let e = Client::new(&base).auth_check(COOKIE).unwrap_err();
        assert_eq!(e.kind, "forbidden");
        let s = seen.lock().unwrap()[0].clone();
        assert!(s.line.starts_with("POST /api/auth/check "), "{}", s.line);
        assert_eq!(header(&s, "sec-fetch-site"), Some("same-origin"));
        assert_eq!(header(&s, "sec-fetch-mode"), Some("cors"));
        assert_eq!(header(&s, "sec-fetch-dest"), Some("empty"));
        assert_eq!(header(&s, "origin"), Some("https://muse.ai"));
        assert_eq!(header(&s, "referer"), Some("https://muse.ai/"));
        assert!(header(&s, "user-agent").unwrap().contains("Chrome/"));
        assert_eq!(header(&s, "cookie"), Some(COOKIE));
        // auth/check에는 Authorization이 없다(§1.3)
        assert!(header(&s, "authorization").is_none());
    }

    #[test]
    fn muse_login_chain_ok() {
        let (base, seen) = mock(|p| match p {
            "/api/auth/check" => (200, r#"{"access_token":"ACCESSSECRET999"}"#),
            "/api/session" => (200, r#"{"vm_id":"0f6c-vm-1","status":"ok"}"#),
            "/api/hatch/token" => (200, r#"{"token":"HATCHSECRET777"}"#),
            "/api/hatch/vm/wake" => (200, r#"{"status":"wake_requested"}"#),
            _ => (404, "{}"),
        });
        let c = Client::new(&base);
        let s = c.login(COOKIE).unwrap();
        assert_eq!((s.vm_id.as_str(), s.vm_name.as_str()), ("0f6c-vm-1", "0f6c-vm-1"));
        assert_eq!(s.hatch_token, "HATCHSECRET777");
        assert!(!s.expired());
        c.wake(&s.cookie, &s.access_token, &s.vm_id, 0).unwrap();
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 4);
        assert_eq!(header(&seen[1], "authorization"), Some("Bearer ACCESSSECRET999"));
        let tok: Value = serde_json::from_str(&seen[2].body).unwrap();
        assert_eq!(tok, json!({"vmAddress":"wss://0f6c-vm-1.metaaivm.com/","vmName":"0f6c-vm-1"}));
        let wake: Value = serde_json::from_str(&seen[3].body).unwrap();
        assert_eq!(wake, json!({"vm_id":"0f6c-vm-1","retry_count":0}));
    }

    #[test]
    fn muse_login_vm_unavailable() {
        let (base, _) = mock(|p| match p {
            "/api/auth/check" => (200, r#"{"access_token":"A1234567"}"#),
            _ => (200, r#"{"status":"unavailable","vm_resolution_issue":{"kind":"retryable"}}"#),
        });
        assert_eq!(Client::new(&base).login(COOKIE).unwrap_err().kind, "vm_unavailable");
    }
}
