//! Muse(muse.ai 개인 에이전트) 어댑터 — 프로토콜 층(M2).
//!
//! 공개 클라이언트의 코드를 가져다 쓰지 않고, 관찰한 통신 방식을 바탕으로 다시 구현했다(비공개 내부 명세).
//! 구성: auth(쿠키→access_token→vm_id→hatch 토큰), gateway(WSS + Noise XX + 내부 RPC), noise, wire(protobuf·조각).
//! 보안: TLS 인증서 검증을 끄는 경로는 없다. 서버 Noise 정적키는 vm_id별 TOFU 핀으로 묶는다(보안 점검 P0-6).
//! 토큰·쿠키는 출력·로그에 쓰지 않는다. 오류 문구는 crate::secret::scrub을 거친다.
#![allow(dead_code)]

pub mod auth;
pub mod gateway;
pub mod noise;
pub mod wire;

pub use gateway::Gateway;
pub use wire::ServiceType;

/// 분류된 오류. `kind`는 CLI가 분기에 쓰는 고정 문자열이다.
/// 주요 종류: login_required, forbidden, pin_mismatch, tls_cert, gateway_unavailable, unauthorized, refused,
/// handshake, handshake_closed, decrypt, timeout, closed, protocol, network, vm_unavailable, bad_input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MuseError {
    pub kind: &'static str,
    pub message: String,
}

impl MuseError {
    pub fn new(kind: &'static str, message: impl AsRef<str>) -> Self {
        Self { kind, message: crate::secret::scrub(message.as_ref()) }
    }
}

impl std::fmt::Display for MuseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.kind, self.message)
    }
}

impl std::error::Error for MuseError {}

/// 로그인 결과. 값은 비밀이므로 Debug에서도 가린다.
#[derive(Clone, Default)]
pub struct Session {
    /// muse.ai 쿠키 한 줄(`hatch_sess=...; ...`)
    pub cookie: String,
    pub access_token: String,
    pub vm_id: String,
    pub vm_name: String,
    pub hatch_token: String,
    /// hatch 토큰을 믿을 수 있는 마지막 시각(유닉스 초). A가 15분만 믿으므로 발급 시각+900(§1.3).
    pub expiry: u64,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("cookie", &crate::secret::MASK)
            .field("access_token", &crate::secret::MASK)
            .field("vm_id", &self.vm_id)
            .field("vm_name", &self.vm_name)
            .field("hatch_token", &crate::secret::MASK)
            .field("expiry", &self.expiry)
            .finish()
    }
}

impl Session {
    pub fn expired(&self) -> bool {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        self.hatch_token.is_empty() || now >= self.expiry
    }
}

/// 게이트웨이에 붙고 Noise 핸드셰이크·핀 확인까지 마친다.
/// `pin`이 Some이면 서버 정적키가 다를 때 `pin_mismatch`. None이면 처음 본 키를 돌려주니 호출자가 vm_id별로 저장한다(TOFU).
/// 업그레이드가 502/503/504면 20초 안에서 재시도하고 wake를 한 번 보낸다.
pub fn connect(s: &Session, pin: Option<[u8; 32]>) -> Result<(Gateway, [u8; 32]), MuseError> {
    let client = auth::Client::from_env();
    let mut wake = || {
        // wake 실패는 무시한다(재시도가 결과를 말해 준다). 오류 문구도 찍지 않는다.
        let _ = client.wake(&s.cookie, &s.access_token, &s.vm_id, 0);
    };
    let opts = gateway::ConnectOptions::default();
    let base = gateway::gw_base();
    match Gateway::open(&base, &s.vm_id, &s.hatch_token, pin, &opts, &mut wake) {
        // 빈 msg1을 서버가 바로 끊으면 B식 nonce 페이로드로 한 번 더(§3 이중화 권장)
        Err(e) if e.kind == "handshake_closed" && opts.msg1 == noise::Msg1Payload::Empty => {
            let o2 = gateway::ConnectOptions { msg1: noise::Msg1Payload::Nonce, ..opts };
            Gateway::open(&base, &s.vm_id, &s.hatch_token, pin, &o2, &mut wake)
        }
        r => r,
    }
}

/// oheasy가 쓰는 내부 RPC 라우트(§5.2). 전체 라우트 표(457개)는 넣지 않는다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Route {
    pub service: ServiceType,
    pub verb: &'static str,
    pub path: &'static str,
}

pub mod routes {
    use super::{Route, ServiceType};
    /// 메시지 전송(chat.stream). 본문 `{"items":[{"type":"text","text":..}],"node_id":..,"capabilities":{}}`
    pub const CHAT_STREAM: Route = Route { service: ServiceType::Daemon, verb: "POST", path: "/chat/stream" };
    /// 이력 폴링(chat.history). 쿼리 limit, session_id
    pub const CHAT_HISTORY: Route = Route { service: ServiceType::Daemon, verb: "GET", path: "/chat/history" };
    /// 승인 목록(egress.approvals, sentinel). 응답이 커서 다중 조각
    pub const APPROVALS: Route = Route { service: ServiceType::Sentinel, verb: "GET", path: "/approvals" };
    /// 승인 결정(egress.approval.decide, sentinel)
    pub const APPROVAL_DECIDE: Route = Route { service: ServiceType::Sentinel, verb: "POST", path: "/approvals/{approval_id}/decide" };
    /// 에이전트가 만든 파일(`sandbox://workspace/<p>`) 내려받기. 뒤에 퍼센트 인코딩한 경로가 붙는다
    pub const MEDIA_RAW: Route = Route { service: ServiceType::Daemon, verb: "GET", path: "/media/raw/workspace/" };
    /// 헬스
    pub const HEALTHZ: Route = Route { service: ServiceType::Daemon, verb: "GET", path: "/healthz" };
}

/// 경로 조각 하나를 퍼센트 인코딩한다(영숫자와 `-._~`만 그대로).
pub fn encode_segment(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

impl Route {
    /// `{이름}` 자리를 인코딩한 값으로 바꾼 경로.
    pub fn path_with(&self, params: &[(&str, &str)]) -> String {
        let mut p = self.path.to_string();
        for (k, v) in params {
            p = p.replace(&format!("{{{k}}}"), &encode_segment(v));
        }
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn muse_route_path_encoding() {
        assert_eq!(routes::APPROVAL_DECIDE.path_with(&[("approval_id", "a/b c")]), "/approvals/a%2Fb%20c/decide");
        assert_eq!(routes::APPROVALS.service, ServiceType::Sentinel);
    }

    #[test]
    fn muse_session_debug_hides_secrets() {
        let s = Session { cookie: "hatch_sess=SECRETCOOKIE".into(), access_token: "ACCESSSECRET".into(), hatch_token: "HATCHSECRET".into(), ..Default::default() };
        let d = format!("{s:?}");
        assert!(!d.contains("SECRET"), "{d}");
        assert!(s.expired());
    }
}
