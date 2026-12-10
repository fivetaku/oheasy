//! hatch 게이트웨이 연결: WSS 업그레이드 → Noise XX → 내부 RPC(Noise 위의 HTTP).
//!
//! 명세: PROTOCOL-SPEC.md §2(접속·502 재시도·wake), §3(Noise), §4(프레이밍), §5.1(RPC 인코딩).
//! 보안 원칙(SECURITY-REVIEW §2.3, P0-6):
//! - TLS 인증서 검증을 끄는 코드 경로가 없다. wss는 항상 webpki 루트로 검증하는 rustls 설정만 쓴다.
//! - 평문 ws는 시험용으로 루프백 주소(127.0.0.1·::1·localhost)에만 허용한다.
//! - 서버 Noise 정적키는 호출자가 준 핀과 비교한다. 다르면 msg3을 보내지 않고 끊는다(`pin_mismatch`).
//! - 접속 URL에 hatch 토큰이 들어가므로 URL을 오류·로그에 절대 넣지 않는다.

use super::noise::{Initiator, Msg1Payload, Transport};
use super::wire::{self, ApplicationRequest, FrameKind, Header, NoiseTransportFrame, Reassembler, ServiceType};
use super::MuseError;
use prost::Message as _;
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tungstenite::client::IntoClientRequest;
use tungstenite::protocol::WebSocketConfig;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

pub const DEFAULT_GW: &str = "wss://hatch.metaaivm.com";
pub const APP_ID: &str = "hatch-web";
/// 응답 본문 상한. approvals가 약 123KB이니 넉넉히 32 MiB.
pub const MAX_BODY: usize = 32 * 1024 * 1024;
/// WS 메시지 하나 = Noise 메시지 하나(최대 65535바이트). 더 큰 프레임은 받지 않는다.
const MAX_WS_MSG: usize = 65535 + 1024;

/// 게이트웨이 기본 주소. 시험용으로만 OHEASY_MUSE_GW로 바꾼다(예: ws://127.0.0.1:포트).
pub fn gw_base() -> String {
    std::env::var("OHEASY_MUSE_GW").ok().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| DEFAULT_GW.to_string())
}

#[derive(Clone, Copy, Debug)]
pub struct ConnectOptions {
    /// msg1 페이로드(기본 빈 값, §3 권장)
    pub msg1: Msg1Payload,
    /// msg3 직후 빈 암호 프레임(킥)을 바로 보낸다. 서버가 1초 안에 idle-close 하는 것을 막는다(§3, 명세 확인: B 참조).
    pub kick: bool,
    /// 502/503/504 재시도 전체 마감(§2.3: 20초)
    pub retry_window: Duration,
    /// TCP 연결·업그레이드·핸드셰이크 각 단계 시간 한도
    pub step_timeout: Duration,
}

impl Default for ConnectOptions {
    fn default() -> Self {
        Self { msg1: Msg1Payload::Empty, kick: true, retry_window: Duration::from_secs(20), step_timeout: Duration::from_secs(20) }
    }
}

type Ws = WebSocket<MaybeTlsStream<TcpStream>>;

/// 인증된 게이트웨이 연결 하나. 읽기는 한 소비자(이 구조체의 &mut self)만 한다(§4 단일 소비자).
pub struct Gateway {
    ws: Ws,
    noise: Transport,
    next_stream: i64,
    reasm: Reassembler,
    broken: bool,
}

/// 응답: (상태 코드, 헤더 목록(키 소문자), 본문)
pub type RpcResponse = (i32, Vec<(String, String)>, Vec<u8>);

impl Gateway {
    /// 접속 + 핸드셰이크 + 핀 확인. 성공하면 (연결, 서버 정적키).
    /// `wake`는 업그레이드가 502/503/504로 처음 거절될 때 한 번만 불린다.
    pub fn open(
        base: &str,
        vm_id: &str,
        hatch_token: &str,
        pin: Option<[u8; 32]>,
        opts: &ConnectOptions,
        wake: &mut dyn FnMut(),
    ) -> Result<(Gateway, [u8; 32]), MuseError> {
        let url = build_url(base, vm_id, hatch_token)?;
        let deadline = Instant::now() + opts.retry_window;
        let mut woke = false;
        let mut delays = [Duration::from_secs(2), Duration::from_secs(3)].into_iter();
        let mut ws = loop {
            match upgrade(&url, opts) {
                Ok(ws) => break ws,
                Err((e, Some(code))) if matches!(code, 502..=504) => {
                    // VM이 자는 중. wake는 한 번만, 토큰은 버리지 않는다(§2.3)
                    if !woke {
                        woke = true;
                        wake();
                    }
                    let left = deadline.saturating_duration_since(Instant::now());
                    match delays.next() {
                        Some(d) if left > d => std::thread::sleep(d),
                        // 마지막 시도까지 썼다
                        _ => return Err(MuseError::new("gateway_unavailable", format!("게이트웨이가 HTTP {code}로 계속 거절했다(VM이 깨어나는 중일 수 있음). {}", e.message))),
                    }
                }
                Err((e, _)) => return Err(e),
            }
        };
        set_timeout(&mut ws, Some(opts.step_timeout));
        let (noise, remote) = match handshake(&mut ws, pin, opts) {
            Ok(x) => x,
            Err(e) => {
                let _ = ws.close(None);
                let _ = ws.flush();
                return Err(e);
            }
        };
        let mut gw = Gateway { ws, noise, next_stream: 1, reasm: Reassembler::new(), broken: false };
        if opts.kick {
            // 빈 평문 하나를 암호화해 보낸다. 서버는 stream 0 Reset으로 답하는데 읽기 루프가 무시한다.
            let ct = gw.noise.encrypt(&[])?;
            gw.send_raw(ct)?;
        }
        Ok((gw, remote))
    }

    pub fn remote_static(&self) -> [u8; 32] {
        self.noise.remote_static()
    }

    /// 내부 RPC 한 번(§5.1). GET에는 본문을 실을 수 없다(쿼리스트링으로 보낸다).
    /// `headers`에 없으면 x-request-id를 붙이고, 본문이 있으면 content-type: application/json을 붙인다.
    pub fn request(
        &mut self,
        service: ServiceType,
        verb: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: &[u8],
        timeout: Duration,
    ) -> Result<RpcResponse, MuseError> {
        if self.broken {
            return Err(MuseError::new("closed", "이미 끊긴 연결이다. 다시 접속해야 한다"));
        }
        if verb.eq_ignore_ascii_case("GET") && !body.is_empty() {
            return Err(MuseError::new("bad_input", "GET에는 본문을 실을 수 없다"));
        }
        if !path.starts_with('/') || path.contains(['\r', '\n']) {
            return Err(MuseError::new("bad_input", "경로 형식이 이상하다"));
        }
        let sid = self.next_stream;
        self.next_stream += 1;
        let mut hs: Vec<Header> = headers.iter().map(|(k, v)| Header { key: k.to_ascii_lowercase(), value: v.to_string() }).collect();
        if !hs.iter().any(|h| h.key == "x-request-id") {
            hs.push(Header { key: "x-request-id".into(), value: uuid::Uuid::new_v4().to_string() });
        }
        if !body.is_empty() && !hs.iter().any(|h| h.key == "content-type") {
            hs.push(Header { key: "content-type".into(), value: "application/json".into() });
        }
        let req = ApplicationRequest { verb: verb.to_ascii_uppercase(), path: path.to_string(), headers: hs, body: body.to_vec(), end_body: true };
        let payload = wire::encode_request(service, sid, req);
        for f in wire::split(&payload, wire::random_chunk_id()) {
            let ct = self.noise.encrypt(&f.encode_to_vec())?;
            self.send_raw(ct)?;
        }

        let deadline = Instant::now() + timeout;
        let mut status: Option<i32> = None;
        let mut rheaders = Vec::new();
        let mut rbody = Vec::new();
        loop {
            let sf = self.read_frame(deadline)?;
            if sf.stream_id != sid {
                // 다른 스트림·킥 응답(stream 0 Reset) 등은 무시
                continue;
            }
            let done = match sf.kind {
                Some(FrameKind::Response(r)) => {
                    status = Some(r.status);
                    rheaders = r.headers.into_iter().map(|h| (h.key.to_ascii_lowercase(), h.value)).collect();
                    append(&mut rbody, &r.body)?;
                    r.end_body
                }
                // 상태가 오기 전의 body_chunk는 버린다(명세 확인: A 참조)
                Some(FrameKind::BodyChunk(c)) if status.is_some() => {
                    append(&mut rbody, &c.data)?;
                    c.end_body
                }
                Some(FrameKind::Reset(r)) => {
                    return Err(MuseError::new("reset", format!("스트림 리셋(code {}): {}", r.code, r.reason)));
                }
                _ => false,
            };
            if done {
                return Ok((status.unwrap_or(0), rheaders, rbody));
            }
        }
    }

    /// 다음 완성된 ServiceFrame 하나. 복호화·IO 오류는 연결을 못 쓰게 만든다.
    fn read_frame(&mut self, deadline: Instant) -> Result<wire::ServiceFrame, MuseError> {
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(MuseError::new("timeout", "게이트웨이 응답 시간 초과"));
            }
            set_timeout(&mut self.ws, Some(left));
            let msg = match self.ws.read() {
                Ok(m) => m,
                Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => continue,
                Err(e) => {
                    self.broken = true;
                    return Err(ws_err("closed", &e));
                }
            };
            let data = match msg {
                Message::Binary(b) => b,
                Message::Close(_) => {
                    self.broken = true;
                    return Err(MuseError::new("closed", "게이트웨이가 연결을 닫았다"));
                }
                // Ping에 대한 Pong은 tungstenite가 다음 쓰기 때 보낸다
                _ => continue,
            };
            let pt = match self.noise.decrypt(&data) {
                Ok(p) => p,
                Err(e) => {
                    // 논스 어긋남은 복구 불가(§4)
                    self.broken = true;
                    let _ = self.ws.close(None);
                    return Err(e);
                }
            };
            let ntf = NoiseTransportFrame::decode(pt.as_slice()).map_err(|_| MuseError::new("protocol", "NoiseTransportFrame 해석 실패"))?;
            if let Some(full) = self.reasm.push(ntf) {
                match wire::decode_response(&full) {
                    Ok(sf) => return Ok(sf),
                    Err(_) => continue, // 해석 못 하는 묶음은 버린다
                }
            }
        }
    }

    fn send_raw(&mut self, ct: Vec<u8>) -> Result<(), MuseError> {
        if let Err(e) = self.ws.send(Message::Binary(ct.into())) {
            self.broken = true;
            return Err(ws_err("closed", &e));
        }
        Ok(())
    }

    pub fn close(mut self) {
        let _ = self.ws.close(None);
        let _ = self.ws.flush();
    }
}

fn append(buf: &mut Vec<u8>, data: &[u8]) -> Result<(), MuseError> {
    if buf.len() + data.len() > MAX_BODY {
        return Err(MuseError::new("protocol", "응답 본문이 상한을 넘었다"));
    }
    buf.extend_from_slice(data);
    Ok(())
}

/// 쿼리 값 퍼센트 인코딩(토큰은 base64url·점 등을 담는다).
fn qenc(s: &str) -> String {
    super::encode_segment(s)
}

fn build_url(base: &str, vm_id: &str, hatch_token: &str) -> Result<String, MuseError> {
    if vm_id.is_empty() || !vm_id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
        return Err(MuseError::new("bad_input", "vm_id 형식이 이상하다"));
    }
    if hatch_token.is_empty() {
        return Err(MuseError::new("login_required", "hatch 토큰이 없다"));
    }
    let base = base.trim().trim_end_matches('/');
    let parsed = url::Url::parse(base).map_err(|_| MuseError::new("bad_input", "게이트웨이 주소 형식이 이상하다"))?;
    match parsed.scheme() {
        "wss" => {}
        "ws" => {
            // 평문은 루프백 시험 서버에만
            let loopback = match parsed.host() {
                Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
                Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
                Some(url::Host::Domain(d)) => d == "localhost",
                None => false,
            };
            if !loopback {
                return Err(MuseError::new("bad_input", "평문 ws는 루프백 주소에만 쓸 수 있다"));
            }
        }
        _ => return Err(MuseError::new("bad_input", "게이트웨이 주소는 wss:// 여야 한다")),
    }
    Ok(format!("{base}/v1/noise?vm_id={}&auth_token={}&app_id={APP_ID}", qenc(vm_id), qenc(hatch_token)))
}

/// 항상 인증서를 검증하는 rustls 설정(webpki 루트, ring 백엔드). 검증을 바꾸는 훅은 두지 않는다.
/// ring 공급자는 rustls 0.23.48부터 "양자내성 키 교환 없음"으로 deprecated 표시지만, aws-lc-rs는 윈도우 교차 빌드에
/// NASM·cmake가 필요해 ureq와 같은 ring을 그대로 쓴다(인증서 검증 강도와는 무관).
#[allow(deprecated)]
fn tls_config() -> Result<Arc<rustls::ClientConfig>, MuseError> {
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let cfg = rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .map_err(|e| MuseError::new("tls", format!("TLS 설정 실패: {e}")))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Arc::new(cfg))
}

/// TCP 연결 + (wss면 TLS) + WS 업그레이드. 실패 시 (오류, 업그레이드 HTTP 상태).
fn upgrade(url: &str, opts: &ConnectOptions) -> Result<Ws, (MuseError, Option<u16>)> {
    let parsed = url::Url::parse(url).map_err(|_| (MuseError::new("bad_input", "게이트웨이 주소 해석 실패"), None))?;
    let tls = parsed.scheme() == "wss";
    let host = parsed.host_str().unwrap_or_default().to_string();
    let port = parsed.port_or_known_default().unwrap_or(443);
    let addrs: Vec<_> = (host.as_str(), port)
        .to_socket_addrs()
        .map_err(|e| (MuseError::new("network", format!("게이트웨이 주소를 찾지 못했다({})", e.kind())), None))?
        .collect();
    let mut last = None;
    let mut tcp = None;
    for a in addrs {
        match TcpStream::connect_timeout(&a, opts.step_timeout) {
            Ok(s) => {
                tcp = Some(s);
                break;
            }
            Err(e) => last = Some(e.kind()),
        }
    }
    let tcp = tcp.ok_or_else(|| (MuseError::new("network", format!("게이트웨이에 연결하지 못했다({:?})", last)), None))?;
    let _ = tcp.set_read_timeout(Some(opts.step_timeout));
    let _ = tcp.set_write_timeout(Some(opts.step_timeout));
    let _ = tcp.set_nodelay(true);

    let mut req = url.into_client_request().map_err(|_| (MuseError::new("bad_input", "업그레이드 요청 생성 실패"), None))?;
    let h = req.headers_mut();
    h.insert("Origin", tungstenite::http::HeaderValue::from_static(super::auth::ORIGIN));
    if let Ok(v) = tungstenite::http::HeaderValue::from_str(&super::auth::user_agent()) {
        h.insert("User-Agent", v);
    }
    let cfg = WebSocketConfig::default().max_message_size(Some(MAX_WS_MSG)).max_frame_size(Some(MAX_WS_MSG));
    let connector = if tls {
        tungstenite::Connector::Rustls(tls_config().map_err(|e| (e, None))?)
    } else {
        tungstenite::Connector::Plain
    };
    match tungstenite::client_tls_with_config(req, tcp, Some(cfg), Some(connector)) {
        Ok((ws, _resp)) => Ok(ws),
        Err(tungstenite::HandshakeError::Failure(e)) => Err(classify_upgrade(&e)),
        Err(tungstenite::HandshakeError::Interrupted(_)) => Err((MuseError::new("timeout", "게이트웨이 업그레이드 시간 초과"), None)),
    }
}

/// rustls 오류를 찾아 인증서 문제면 tls_cert로 분류한다.
fn find_rustls(e: &tungstenite::Error) -> Option<rustls::Error> {
    match e {
        tungstenite::Error::Tls(tungstenite::error::TlsError::Rustls(r)) => Some((**r).clone()),
        tungstenite::Error::Io(io) => io.get_ref().and_then(|i| i.downcast_ref::<rustls::Error>()).cloned(),
        _ => None,
    }
}

fn classify_upgrade(e: &tungstenite::Error) -> (MuseError, Option<u16>) {
    if let Some(r) = find_rustls(e) {
        let kind = match r {
            rustls::Error::InvalidCertificate(_) => "tls_cert",
            _ => "tls",
        };
        return (MuseError::new(kind, format!("TLS 실패: {r}")), None);
    }
    match e {
        tungstenite::Error::Http(resp) => {
            let code = resp.status().as_u16();
            let kind = match code {
                401 => "unauthorized",
                403 => "forbidden",
                502..=504 => "gateway_unavailable",
                _ => "refused",
            };
            (MuseError::new(kind, format!("게이트웨이가 업그레이드를 거절했다(HTTP {code})")), Some(code))
        }
        other => (ws_err("network", other), None),
    }
}

/// tungstenite 오류를 URL 없이 옮긴다.
fn ws_err(kind: &'static str, e: &tungstenite::Error) -> MuseError {
    let what = match e {
        tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed => "연결이 닫혔다".to_string(),
        tungstenite::Error::Io(io) => format!("입출력 오류({:?})", io.kind()),
        tungstenite::Error::Protocol(p) => format!("WS 프로토콜 오류({p})"),
        tungstenite::Error::Capacity(c) => format!("WS 크기 초과({c})"),
        tungstenite::Error::Url(_) => "주소 오류".to_string(),
        _ => "WS 오류".to_string(),
    };
    MuseError::new(kind, what)
}

fn set_timeout(ws: &mut Ws, t: Option<Duration>) {
    match ws.get_mut() {
        MaybeTlsStream::Plain(s) => {
            let _ = s.set_read_timeout(t);
        }
        MaybeTlsStream::Rustls(s) => {
            let _ = s.sock.set_read_timeout(t);
        }
        _ => {}
    }
}

/// 핸드셰이크 중 바이너리 메시지 하나를 기다린다. 서버가 끊으면 handshake_closed.
fn read_binary(ws: &mut Ws) -> Result<Vec<u8>, MuseError> {
    loop {
        match ws.read() {
            Ok(Message::Binary(b)) => return Ok(b.to_vec()),
            Ok(Message::Close(_)) | Err(tungstenite::Error::ConnectionClosed) | Err(tungstenite::Error::AlreadyClosed) => {
                return Err(MuseError::new("handshake_closed", "핸드셰이크 중 서버가 연결을 닫았다"))
            }
            Ok(_) => continue,
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {
                return Err(MuseError::new("timeout", "핸드셰이크 시간 초과"))
            }
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::UnexpectedEof) => {
                return Err(MuseError::new("handshake_closed", "핸드셰이크 중 연결이 끊겼다"))
            }
            Err(e) => return Err(ws_err("handshake", &e)),
        }
    }
}

fn handshake(ws: &mut Ws, pin: Option<[u8; 32]>, opts: &ConnectOptions) -> Result<(Transport, [u8; 32]), MuseError> {
    let mut ini = Initiator::new()?;
    let m1 = ini.write_msg1(opts.msg1)?;
    ws.send(Message::Binary(m1.into())).map_err(|e| ws_err("handshake_closed", &e))?;
    let m2 = read_binary(ws)?;
    // 페이로드(증명 묶음)는 지금 검증하지 않는다 — 신뢰 근거는 TLS + 정적키 핀(§2.3)
    let _attestation = ini.read_msg2(&m2)?;
    let remote = ini.remote_static().ok_or_else(|| MuseError::new("handshake", "서버 정적키가 없다"))?;
    if let Some(expected) = pin {
        if expected != remote {
            // msg3(우리 정적키)를 보내기 전에 끊는다
            return Err(MuseError::new("pin_mismatch", "게이트웨이 서버 키가 저장된 핀과 다르다(중간자 가능성). 연결을 끊었다"));
        }
    }
    let m3 = ini.write_msg3()?;
    ws.send(Message::Binary(m3.into())).map_err(|e| ws_err("handshake_closed", &e))?;
    let t = ini.finish()?;
    Ok((t, remote))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::muse::wire::{ApplicationResponse, BodyChunk, ServiceFrame, ServiceRequest, ServiceResponse};
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;

    /// 환경 변수(OHEASY_MUSE_GW·OHEASY_HOME·OHEASY_STORE)를 바꾸는 시험은 이 잠금 안에서만 돈다(프로세스 전역이라).
    pub static ENV_LOCK: Mutex<()> = Mutex::new(());

    /// 시험이 정하는 응답: (verb, path, body) → (status, body)
    pub type Handler = Arc<dyn Fn(&str, &str, &[u8]) -> (i32, Vec<u8>) + Send + Sync>;

    /// 가짜 게이트웨이(평문 ws, Noise XX 응답자, 정적키 고정). 받은 쿼리를 기록한다.
    /// `fail_first`만큼 업그레이드를 502로 거절한다.
    pub struct FakeGw {
        pub base: String,
        pub public: [u8; 32],
        pub queries: Arc<Mutex<Vec<String>>>,
    }

    pub fn fake_gateway(fail_first: usize) -> FakeGw {
        fake_gateway_with(fail_first, None)
    }

    /// 응답을 시험이 정하는 가짜 게이트웨이(handler가 None이면 요청을 되돌려 주는 기본 동작).
    pub fn fake_gateway_with(fail_first: usize, handler: Option<Handler>) -> FakeGw {
        let params: snow::params::NoiseParams = crate::muse::noise::PATTERN.parse().unwrap();
        let kp = snow::Builder::new(params).generate_keypair().unwrap();
        let public: [u8; 32] = kp.public.as_slice().try_into().unwrap();
        let private = kp.private.clone();
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("ws://{}", l.local_addr().unwrap());
        let queries = Arc::new(Mutex::new(Vec::new()));
        let q2 = queries.clone();
        let fails = Arc::new(AtomicUsize::new(fail_first));
        std::thread::spawn(move || {
            for s in l.incoming() {
                let Ok(s) = s else { continue };
                let private = private.clone();
                let q2 = q2.clone();
                let fails = fails.clone();
                let h = handler.clone();
                std::thread::spawn(move || serve(s, &private, &q2, &fails, h));
            }
        });
        FakeGw { base, public, queries }
    }

    fn serve(s: TcpStream, private: &[u8], queries: &Mutex<Vec<String>>, fails: &AtomicUsize, handler: Option<Handler>) {
        let cb = |req: &tungstenite::handshake::server::Request, resp| {
            queries.lock().unwrap().push(req.uri().to_string());
            if fails.load(Ordering::SeqCst) > 0 {
                fails.fetch_sub(1, Ordering::SeqCst);
                let mut e = tungstenite::handshake::server::ErrorResponse::new(Some("bad gateway".into()));
                *e.status_mut() = tungstenite::http::StatusCode::BAD_GATEWAY;
                return Err(e);
            }
            Ok(resp)
        };
        let Ok(mut ws) = tungstenite::accept_hdr(s, cb) else { return };
        let params: snow::params::NoiseParams = crate::muse::noise::PATTERN.parse().unwrap();
        let mut hs = snow::Builder::new(params).local_private_key(private).unwrap().build_responder().unwrap();
        let mut buf = vec![0u8; 65535];
        let recv = |ws: &mut WebSocket<TcpStream>| -> Option<Vec<u8>> {
            loop {
                match ws.read().ok()? {
                    Message::Binary(b) => return Some(b.to_vec()),
                    Message::Close(_) => return None,
                    _ => continue,
                }
            }
        };
        let Some(m1) = recv(&mut ws) else { return };
        if hs.read_message(&m1, &mut buf).is_err() {
            return;
        }
        let n = hs.write_message(b"\x08\x00", &mut buf).unwrap(); // 증명 묶음 흉내(platform=NON_TEE)
        if ws.send(Message::Binary(buf[..n].to_vec().into())).is_err() {
            return;
        }
        let Some(m3) = recv(&mut ws) else { return }; // 핀 불일치면 여기서 끊긴다
        if hs.read_message(&m3, &mut buf).is_err() {
            return;
        }
        let mut t = hs.into_transport_mode().unwrap();
        let mut reasm = Reassembler::new();
        while let Some(ct) = recv(&mut ws) {
            let Ok(n) = t.read_message(&ct, &mut buf) else { return };
            let ntf = NoiseTransportFrame::decode(&buf[..n]).unwrap();
            let Some(full) = reasm.push(ntf) else { continue };
            let sr = ServiceRequest::decode(full.as_slice()).unwrap();
            let sf = ServiceFrame::decode(sr.payload.as_slice()).unwrap();
            let Some(FrameKind::Request(req)) = sf.kind else {
                // 킥(빈 프레임): 실제 서버처럼 stream 0 Reset으로 답한다
                let r = ServiceFrame { stream_id: 0, kind: Some(FrameKind::Reset(wire::Reset { code: 3, reason: "empty frame kind".into() })) };
                send_frames(&mut ws, &mut t, &r, 1);
                continue;
            };
            let sid = sf.stream_id;
            if let Some(h) = &handler {
                let (st, body) = h(&req.verb, &req.path, &req.body);
                let resp = ServiceFrame {
                    stream_id: sid,
                    kind: Some(FrameKind::Response(ApplicationResponse { status: st, headers: vec![], body, end_body: true })),
                };
                send_frames(&mut ws, &mut t, &resp, 1);
                continue;
            }
            if req.path == "/big" {
                // 200 KiB 본문: response(일부) + body_chunk 여러 개, 각 ServiceResponse는 다시 조각으로 쪼개 보낸다
                let big: Vec<u8> = (0..200 * 1024).map(|i| (i % 253) as u8).collect();
                let first = ServiceFrame { stream_id: sid, kind: Some(FrameKind::Response(ApplicationResponse { status: 200, headers: vec![], body: big[..1000].to_vec(), end_body: false })) };
                send_frames(&mut ws, &mut t, &first, 3);
                let rest = &big[1000..];
                let parts: Vec<&[u8]> = rest.chunks(90 * 1024).collect();
                for (i, p) in parts.iter().enumerate() {
                    let bc = ServiceFrame { stream_id: sid, kind: Some(FrameKind::BodyChunk(BodyChunk { data: p.to_vec(), end_body: i + 1 == parts.len() })) };
                    send_frames(&mut ws, &mut t, &bc, 2);
                }
                continue;
            }
            // 기본: 요청을 JSON으로 되돌려 준다. 다른 스트림 프레임을 먼저 섞어 보낸다.
            let noise_frame = ServiceFrame { stream_id: sid + 100, kind: Some(FrameKind::BodyChunk(BodyChunk { data: b"x".to_vec(), end_body: true })) };
            send_frames(&mut ws, &mut t, &noise_frame, 1);
            let echo = serde_json::json!({
                "service": sr.service, "verb": req.verb, "path": req.path, "body_len": req.body.len(), "stream": sid,
                "headers": req.headers.iter().map(|h| h.key.clone()).collect::<Vec<_>>(),
            });
            let resp = ServiceFrame {
                stream_id: sid,
                kind: Some(FrameKind::Response(ApplicationResponse {
                    status: 200,
                    headers: vec![Header { key: "Content-Type".into(), value: "application/json".into() }],
                    body: echo.to_string().into_bytes(),
                    end_body: true,
                })),
            };
            send_frames(&mut ws, &mut t, &resp, 1);
        }
    }

    /// ServiceResponse를 `parts`개 이상 조각으로 나눠(역순으로) 보낸다.
    fn send_frames(ws: &mut WebSocket<TcpStream>, t: &mut snow::TransportState, sf: &ServiceFrame, parts: usize) {
        let payload = ServiceResponse { payload: sf.encode_to_vec() }.encode_to_vec();
        let size = payload.len().div_ceil(parts).clamp(1, wire::CHUNK_SIZE);
        let id: i64 = rand::random();
        let chunks: Vec<&[u8]> = payload.chunks(size).collect();
        let total = chunks.len() as u32;
        let mut buf = vec![0u8; 65535];
        for (i, c) in chunks.iter().enumerate().rev() {
            let f = NoiseTransportFrame { chunk_id: Some(id), chunk_index: Some(i as u32), total_chunks: Some(total), payload: Some(c.to_vec()) };
            let n = t.write_message(&f.encode_to_vec(), &mut buf).unwrap();
            ws.send(Message::Binary(buf[..n].to_vec().into())).unwrap();
        }
    }

    fn open(base: &str, pin: Option<[u8; 32]>) -> Result<(Gateway, [u8; 32]), MuseError> {
        Gateway::open(base, "vm-test-1", "HATCHTOKEN.secret+/=", pin, &ConnectOptions::default(), &mut || {})
    }

    #[test]
    fn muse_pin_mismatch_rejected() {
        let gw = fake_gateway(0);
        let mut other = gw.public;
        other[0] ^= 0xff;
        let e = open(&gw.base, Some(other)).err().unwrap();
        assert_eq!(e.kind, "pin_mismatch");
    }

    #[test]
    fn muse_pin_match_ok_and_rpc() {
        let gw = fake_gateway(0);
        let (mut g, key) = open(&gw.base, Some(gw.public)).unwrap();
        assert_eq!(key, gw.public);
        assert_eq!(g.remote_static(), gw.public);
        // 쿼리에 vm_id·토큰(인코딩)·app_id
        let q = gw.queries.lock().unwrap()[0].clone();
        assert!(q.starts_with("/v1/noise?vm_id=vm-test-1&auth_token=HATCHTOKEN.secret%2B%2F%3D&app_id=hatch-web"), "{q}");

        let (st, hs, body) = g.request(ServiceType::Daemon, "GET", "/healthz", &[], b"", Duration::from_secs(5)).unwrap();
        assert_eq!(st, 200);
        assert!(hs.contains(&("content-type".into(), "application/json".into())));
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!((v["verb"].as_str(), v["path"].as_str(), v["stream"].as_i64(), v["service"].as_i64()), (Some("GET"), Some("/healthz"), Some(1), Some(0)));
        assert_eq!(v["headers"], serde_json::json!(["x-request-id"]));

        // 48 KiB를 넘는 요청 본문은 여러 조각으로 나가고 서버가 재조립한다
        let big = vec![b'a'; 130 * 1024];
        let (st, _, body) = g.request(ServiceType::Sentinel, "POST", "/approvals/x/decide", &[], &big, Duration::from_secs(5)).unwrap();
        assert_eq!(st, 200);
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!((v["body_len"].as_u64(), v["service"].as_i64(), v["stream"].as_i64()), (Some(130 * 1024), Some(1), Some(2)));
        assert!(v["headers"].as_array().unwrap().iter().any(|h| h == "content-type"));

        // 여러 조각·여러 body_chunk로 오는 200 KiB 응답
        let (st, _, body) = g.request(ServiceType::Sentinel, "GET", "/big", &[], b"", Duration::from_secs(5)).unwrap();
        assert_eq!(st, 200);
        assert_eq!(body.len(), 200 * 1024);
        assert!(body.iter().enumerate().all(|(i, b)| *b == (i % 253) as u8));

        assert_eq!(g.request(ServiceType::Daemon, "GET", "/x", &[], b"{}", Duration::from_secs(1)).unwrap_err().kind, "bad_input");
        g.close();
    }

    #[test]
    fn muse_pin_none_returns_server_key() {
        let gw = fake_gateway(0);
        let (g, key) = open(&gw.base, None).unwrap();
        assert_eq!(key, gw.public);
        g.close();
    }

    #[test]
    fn muse_pin_tofu_via_env_connect() {
        // 공개 connect()가 OHEASY_MUSE_GW를 따르는지: K1 서버에 None→K1, K1→ok, K2→pin_mismatch
        let _env = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let gw = fake_gateway(0);
        std::env::set_var("OHEASY_MUSE_GW", &gw.base);
        let s = crate::muse::Session { vm_id: "vm-env".into(), hatch_token: "T0KEN".into(), ..Default::default() };
        let (g, k1) = crate::muse::connect(&s, None).unwrap();
        g.close();
        assert_eq!(k1, gw.public);
        crate::muse::connect(&s, Some(k1)).unwrap().0.close();
        let mut k2 = k1;
        k2[31] ^= 1;
        assert_eq!(crate::muse::connect(&s, Some(k2)).err().unwrap().kind, "pin_mismatch");
    }

    #[test]
    fn muse_gateway_502_retries_and_wakes_once() {
        let gw = fake_gateway(2);
        let mut wakes = 0;
        let (g, key) = Gateway::open(&gw.base, "vm1", "t", None, &ConnectOptions::default(), &mut || wakes += 1).unwrap();
        assert_eq!(key, gw.public);
        assert_eq!(wakes, 1);
        assert_eq!(gw.queries.lock().unwrap().len(), 3);
        g.close();
        // 재시도 창이 짧으면 gateway_unavailable
        let gw = fake_gateway(10);
        let opts = ConnectOptions { retry_window: Duration::from_millis(100), ..Default::default() };
        let mut w2 = 0;
        let e = Gateway::open(&gw.base, "vm1", "t", None, &opts, &mut || w2 += 1).err().unwrap();
        assert_eq!((e.kind, w2), ("gateway_unavailable", 1));
    }

    #[test]
    fn muse_gateway_rejects_plain_remote_and_bad_scheme() {
        for b in ["ws://example.com", "http://127.0.0.1:1", "wss//x"] {
            assert_eq!(build_url(b, "vm", "t").unwrap_err().kind, "bad_input", "{b}");
        }
        assert!(build_url("ws://127.0.0.1:1", "vm", "t").is_ok());
        assert!(build_url("ws://localhost:1/", "vm", "t").is_ok());
        assert_eq!(build_url("wss://h", "vm/../x", "t").unwrap_err().kind, "bad_input");
        // 오류 문구에 토큰·URL이 들어가지 않는다
        let e = Gateway::open("ws://127.0.0.1:1", "vm", "SECRETTOKEN123", None, &ConnectOptions::default(), &mut || {}).err().unwrap();
        assert!(!e.message.contains("SECRETTOKEN123") && !e.message.contains("auth_token"), "{}", e.message);
    }

    /// 자체 서명 인증서 TLS 서버. wss로 붙으면 인증서 오류여야 한다(검증을 끄는 경로가 없음을 못 박는다).
    #[test]
    #[allow(deprecated)]
    fn muse_tls_reject_self_signed() {
        let ck = rcgen::generate_simple_self_signed(vec!["localhost".to_string(), "127.0.0.1".to_string()]).unwrap();
        let cert = ck.cert.der().clone();
        let key = rustls::pki_types::PrivateKeyDer::Pkcs8(rustls::pki_types::PrivatePkcs8KeyDer::from(ck.signing_key.serialize_der()));
        let scfg = rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![cert], key)
            .unwrap();
        let scfg = Arc::new(scfg);
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let reached_ws = Arc::new(AtomicUsize::new(0));
        let r2 = reached_ws.clone();
        std::thread::spawn(move || {
            for s in l.incoming() {
                let Ok(s) = s else { continue };
                let conn = rustls::ServerConnection::new(scfg.clone()).unwrap();
                let tls = rustls::StreamOwned::new(conn, s);
                if tungstenite::accept(tls).is_ok() {
                    r2.fetch_add(1, Ordering::SeqCst);
                }
            }
        });
        for host in ["127.0.0.1", "localhost"] {
            let e = Gateway::open(&format!("wss://{host}:{port}"), "vm", "t", None, &ConnectOptions::default(), &mut || {}).err().unwrap();
            assert_eq!(e.kind, "tls_cert", "{host}: {e}");
        }
        assert_eq!(reached_ws.load(Ordering::SeqCst), 0);
    }
}
