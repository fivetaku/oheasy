//! 통합 테스트 공용: 피클 백엔드를 흉내 내는 작은 HTTP 서버와 격리된 OHEASY_HOME.
#![allow(dead_code)]

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

pub const CANARY_JWT: &str = "eyJhbGciOiJIUzI1NiJ9.eyJjYW5hcnkiOiJvaGVhc3kifQ.Q0FOQVJZU0lHTkFUVVJFMTIz";
pub const CANARY_LST: &str = "lst_CANARYLOGINSESSIONTOKEN9876543210";
pub const CANARY_OTP: &str = "739182";

#[derive(Clone, Debug)]
pub struct Req {
    pub method: String,
    pub path: String,
    pub body: String,
}

/// 경로별 응답을 고르는 함수: (method, path, body) → (status, json 본문)
pub type Route = Arc<dyn Fn(&str, &str, &str) -> (u16, Value) + Send + Sync>;

pub struct Mock {
    pub base: String,
    pub reqs: Arc<Mutex<Vec<Req>>>,
}

impl Mock {
    pub fn start(route: Route) -> Mock {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let reqs: Arc<Mutex<Vec<Req>>> = Arc::new(Mutex::new(Vec::new()));
        let r2 = reqs.clone();
        std::thread::spawn(move || {
            for s in l.incoming() {
                let Ok(mut s) = s else { continue };
                let mut rd = BufReader::new(s.try_clone().unwrap());
                let mut line = String::new();
                if rd.read_line(&mut line).is_err() {
                    continue;
                }
                let mut parts = line.split_whitespace();
                let method = parts.next().unwrap_or("").to_string();
                let path = parts.next().unwrap_or("").to_string();
                let mut len = 0usize;
                loop {
                    let mut h = String::new();
                    if rd.read_line(&mut h).is_err() || h == "\r\n" || h.is_empty() {
                        break;
                    }
                    if let Some(v) = h.to_ascii_lowercase().strip_prefix("content-length:") {
                        len = v.trim().parse().unwrap_or(0);
                    }
                }
                let mut body = vec![0u8; len];
                let _ = rd.read_exact(&mut body);
                let body = String::from_utf8_lossy(&body).to_string();
                r2.lock().unwrap().push(Req { method: method.clone(), path: path.clone(), body: body.clone() });
                let (st, v) = route(&method, &path, &body);
                let b = v.to_string();
                let _ = write!(s, "HTTP/1.1 {st} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{b}", b.len());
            }
        });
        Mock { base, reqs }
    }

    pub fn count(&self, pred: impl Fn(&Req) -> bool) -> usize {
        self.reqs.lock().unwrap().iter().filter(|r| pred(r)).count()
    }
}

/// 평범한 피클 서버: 방 하나, 지정한 메시지 목록을 delta로 돌려준다.
pub fn pickle_route(items: Value) -> Route {
    Arc::new(move |m, p, _b| match (m, p.split('?').next().unwrap_or(p)) {
        ("POST", "/api/login-sessions/refresh") => (200, json!({"login_session_jwt": CANARY_JWT, "login_session_token": CANARY_LST})),
        ("GET", "/api/sync") => (200, json!({"rooms": [{"kind": "character", "room_id": "room1"}]})),
        ("GET", "/api/rooms/room1/history/delta") => {
            if p.contains("limit=1") {
                (200, json!({"head_seq": 0}))
            } else {
                (200, json!({"items": items.clone(), "next_after": 0}))
            }
        }
        ("POST", "/api/rooms/room1/messages") => (200, json!({"ok": true})),
        _ => (404, json!({"detail": "not_found"})),
    })
}

/// 보낸 뒤에야 답이 보이는 피클 서버(실제처럼 명령 이후 답만 delta에 나온다).
pub fn pickle_route_after_send(items: Value) -> Route {
    let posted = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let inner = pickle_route(items);
    Arc::new(move |m, p, b| {
        if m == "POST" && p == "/api/rooms/room1/messages" {
            posted.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        if m == "GET" && p.starts_with("/api/rooms/room1/history/delta") && !p.contains("limit=1") && !posted.load(std::sync::atomic::Ordering::SeqCst) {
            return (200, json!({"items": [], "next_after": 0}));
        }
        inner(m, p, b)
    })
}

pub struct Home {
    pub dir: PathBuf,
}

impl Home {
    pub fn new(tag: &str) -> Home {
        let dir = std::env::temp_dir().join(format!("oheasy-it-{tag}-{}-{}", std::process::id(), rand_suffix()));
        std::fs::create_dir_all(&dir).unwrap();
        Home { dir }
    }

    /// 0.5.3 형식의 평문 세션을 심는다.
    pub fn plant_session(&self, jwt_exp: f64) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs_f64();
        std::fs::write(
            self.dir.join("session.json"),
            json!({"token": CANARY_LST, "jwt": CANARY_JWT, "jwt_exp": now + jwt_exp, "user_id": "u1"}).to_string(),
        )
        .unwrap();
    }

    pub fn run(&self, base: &str, args: &[&str]) -> (i32, String, String) {
        self.run_env(base, args, &[])
    }

    pub fn run_env(&self, base: &str, args: &[&str], envs: &[(&str, &str)]) -> (i32, String, String) {
        let o = Command::new(env!("CARGO_BIN_EXE_oheasy"))
            .args(args)
            .envs(envs.iter().copied())
            .env("OHEASY_HOME", &self.dir)
            .env("OHEASY_BASE", base)
            .env("OHEASY_STORE", "file")
            .env("OHEASY_WAIT_CAP", "2")
            .env_remove("OHEASY_BIN")
            .output()
            .unwrap();
        (o.status.code().unwrap_or(-1), String::from_utf8_lossy(&o.stdout).to_string(), String::from_utf8_lossy(&o.stderr).to_string())
    }

    pub fn json(&self, base: &str, args: &[&str]) -> Value {
        let (_, out, _) = self.run(base, args);
        serde_json::from_str(out.trim()).unwrap_or(json!({"_raw": out}))
    }

    /// 비밀 보관 파일(세션 저장소)을 뺀 모든 파일의 내용을 모은다.
    pub fn all_files_except_store(&self) -> Vec<(PathBuf, String)> {
        let mut out = Vec::new();
        walk(&self.dir, &mut out);
        out.into_iter()
            .filter(|(p, _)| {
                let rel = p.strip_prefix(&self.dir).unwrap().to_string_lossy().to_string();
                !(rel.starts_with("secrets") || rel == "session.json")
            })
            .collect()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn walk(d: &Path, out: &mut Vec<(PathBuf, String)>) {
    if let Ok(rd) = std::fs::read_dir(d) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if let Ok(b) = std::fs::read(&p) {
                out.push((p, String::from_utf8_lossy(&b).to_string()));
            }
        }
    }
}

fn rand_suffix() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().subsec_nanos() as u64
}

pub fn leaks(hay: &str) -> Vec<&'static str> {
    [CANARY_JWT, CANARY_LST, CANARY_OTP, "CANARYLOGINSESSIONTOKEN", "Q0FOQVJZU0lHTkFUVVJF"]
        .into_iter()
        .filter(|c| hay.contains(c))
        .collect()
}
