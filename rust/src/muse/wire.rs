//! Muse 게이트웨이 와이어 형식: protobuf 메시지(손으로 선언한 prost derive)와 조각 분할·재조립.
//!
//! 명세: PROTOCOL-SPEC.md §4(프레이밍)·§5.1(내부 RPC)·§6(필드 번호). build.rs/protoc 없이 필드 번호만 맞춘다.
//! WS 바이너리 프레임 1개 = Noise 암호문 1개 = NoiseTransportFrame 1개.

use std::collections::HashMap;

/// 송신 조각 크기(48 KiB). Noise 메시지 한계 65535바이트보다 넉넉히 작다(§4, 명세 확인: B 참조).
pub const CHUNK_SIZE: usize = 48 * 1024;
/// 재조립 중인 바이트 총량 상한. 넘으면 가장 오래된 묶음부터 버린다(서버가 메모리를 무한히 쓰게 못 한다).
pub const REASSEMBLY_MAX_BYTES: usize = 16 * 1024 * 1024;
/// 동시에 조립 중인 chunk_id 개수 상한(§4: B는 128).
pub const REASSEMBLY_MAX_GROUPS: usize = 128;
/// 한 묶음이 가질 수 있는 조각 수 상한(16 MiB / 1 바이트 조각 같은 공격 방지).
pub const MAX_TOTAL_CHUNKS: u32 = 4096;

// ── ingress_rev_proxy.NoiseTransportFrame (proto3 optional 4필드) ──
#[derive(Clone, PartialEq, prost::Message)]
pub struct NoiseTransportFrame {
    #[prost(int64, optional, tag = "1")]
    pub chunk_id: Option<i64>,
    #[prost(uint32, optional, tag = "2")]
    pub chunk_index: Option<u32>,
    #[prost(uint32, optional, tag = "3")]
    pub total_chunks: Option<u32>,
    #[prost(bytes = "vec", optional, tag = "4")]
    pub payload: Option<Vec<u8>>,
}

// ── hatch.noise ──
/// 서비스 종류(§5.1). daemon=0은 proto3 기본값이라 필드가 생략되는 것이 정상.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, prost::Enumeration)]
#[repr(i32)]
pub enum ServiceType {
    Daemon = 0,
    Sentinel = 1,
    Vault = 2,
    Authd = 3,
    SshAccess = 4,
    Yolk = 5,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct ServiceRequest {
    #[prost(enumeration = "ServiceType", tag = "1")]
    pub service: i32,
    /// ServiceFrame 직렬화
    #[prost(bytes = "vec", tag = "2")]
    pub payload: Vec<u8>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct ServiceResponse {
    /// ServiceFrame 직렬화
    #[prost(bytes = "vec", tag = "1")]
    pub payload: Vec<u8>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct ServiceFrame {
    #[prost(int64, tag = "1")]
    pub stream_id: i64,
    #[prost(oneof = "FrameKind", tags = "2, 3, 4, 5")]
    pub kind: Option<FrameKind>,
}

#[derive(Clone, PartialEq, prost::Oneof)]
pub enum FrameKind {
    #[prost(message, tag = "2")]
    Request(ApplicationRequest),
    #[prost(message, tag = "3")]
    Response(ApplicationResponse),
    #[prost(message, tag = "4")]
    BodyChunk(BodyChunk),
    #[prost(message, tag = "5")]
    Reset(Reset),
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct Header {
    #[prost(string, tag = "1")]
    pub key: String,
    #[prost(string, tag = "2")]
    pub value: String,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct ApplicationRequest {
    #[prost(string, tag = "1")]
    pub verb: String,
    #[prost(string, tag = "2")]
    pub path: String,
    #[prost(message, repeated, tag = "3")]
    pub headers: Vec<Header>,
    #[prost(bytes = "vec", tag = "4")]
    pub body: Vec<u8>,
    #[prost(bool, tag = "5")]
    pub end_body: bool,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct ApplicationResponse {
    #[prost(int32, tag = "1")]
    pub status: i32,
    #[prost(message, repeated, tag = "2")]
    pub headers: Vec<Header>,
    #[prost(bytes = "vec", tag = "3")]
    pub body: Vec<u8>,
    #[prost(bool, tag = "4")]
    pub end_body: bool,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct BodyChunk {
    #[prost(bytes = "vec", tag = "1")]
    pub data: Vec<u8>,
    #[prost(bool, tag = "2")]
    pub end_body: bool,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct Reset {
    /// Reset.Code: 0 미지정, 1 취소, 2 시간초과, 3 프로토콜 오류, 4 스트림 거부, 5 내부 오류, 6 서비스 불가
    #[prost(int32, tag = "1")]
    pub code: i32,
    #[prost(string, tag = "2")]
    pub reason: String,
}

/// 보낼 논리 메시지(직렬화된 ServiceRequest)를 48 KiB 조각으로 나눈다. 모든 조각은 같은 무작위 chunk_id.
/// 빈 페이로드도 조각 1개(total=1)로 보낸다.
pub fn split(payload: &[u8], chunk_id: i64) -> Vec<NoiseTransportFrame> {
    let parts: Vec<&[u8]> = if payload.is_empty() { vec![&[][..]] } else { payload.chunks(CHUNK_SIZE).collect() };
    let total = parts.len() as u32;
    parts
        .into_iter()
        .enumerate()
        .map(|(i, p)| NoiseTransportFrame {
            chunk_id: Some(chunk_id),
            chunk_index: Some(i as u32),
            total_chunks: Some(total),
            payload: Some(p.to_vec()),
        })
        .collect()
}

/// 무작위 chunk_id (i64).
pub fn random_chunk_id() -> i64 {
    rand::random::<i64>()
}

struct Group {
    total: u32,
    parts: HashMap<u32, Vec<u8>>,
    bytes: usize,
    order: u64,
}

/// chunk_id별 재조립 버퍼. 순서가 뒤바뀌거나 여러 묶음이 섞여 와도 모든 조각이 모이면 결합한 페이로드를 내준다.
/// 메모리는 REASSEMBLY_MAX_BYTES·REASSEMBLY_MAX_GROUPS로 묶는다.
#[derive(Default)]
pub struct Reassembler {
    groups: HashMap<i64, Group>,
    bytes: usize,
    seq: u64,
}

impl Reassembler {
    pub fn new() -> Self {
        Self::default()
    }

    /// 지금 버퍼에 쥐고 있는 바이트 수(시험·진단용).
    pub fn buffered_bytes(&self) -> usize {
        self.bytes
    }

    /// 조각 하나를 넣는다. 묶음이 완성되면 Some(결합 페이로드). 잘못된 조각은 조용히 버린다(§4 검증 규칙).
    pub fn push(&mut self, f: NoiseTransportFrame) -> Option<Vec<u8>> {
        // total_chunks가 없으면 1로 간주(§6, 명세 확인: A 참조)
        let total = f.total_chunks.unwrap_or(1);
        let index = f.chunk_index.unwrap_or(0);
        let payload = f.payload.unwrap_or_default();
        if total == 0 || total > MAX_TOTAL_CHUNKS || index >= total {
            return None;
        }
        if total == 1 {
            return Some(payload);
        }
        let id = f.chunk_id.unwrap_or(0);
        // 같은 chunk_id인데 total이 다르면 그 묶음은 망가진 것 → 폐기
        if let Some(g) = self.groups.get(&id) {
            if g.total != total {
                self.drop_group(id);
                return None;
            }
        }
        if payload.len() > REASSEMBLY_MAX_BYTES {
            self.drop_group(id);
            return None;
        }
        // 상한을 넘기 전에 오래된 묶음부터 비운다(지금 묶음은 마지막까지 남긴다)
        while self.bytes + payload.len() > REASSEMBLY_MAX_BYTES
            || (!self.groups.contains_key(&id) && self.groups.len() >= REASSEMBLY_MAX_GROUPS)
        {
            let oldest = self.groups.iter().filter(|(k, _)| **k != id).min_by_key(|(_, g)| g.order).map(|(k, _)| *k);
            match oldest {
                Some(k) => self.drop_group(k),
                None => {
                    // 지금 묶음 하나만으로 상한을 넘는다 → 폐기
                    self.drop_group(id);
                    return None;
                }
            }
        }
        self.seq += 1;
        let order = self.seq;
        let g = self.groups.entry(id).or_insert_with(|| Group { total, parts: HashMap::new(), bytes: 0, order });
        let len = payload.len();
        if let Some(old) = g.parts.insert(index, payload) {
            // 같은 조각이 다시 오면 새 것으로 바꾼다
            g.bytes -= old.len();
            self.bytes -= old.len();
        }
        g.bytes += len;
        self.bytes += len;
        if g.parts.len() as u32 == g.total {
            let g = self.groups.remove(&id).expect("group");
            self.bytes -= g.bytes;
            let mut out = Vec::with_capacity(g.bytes);
            for i in 0..g.total {
                out.extend_from_slice(&g.parts[&i]);
            }
            return Some(out);
        }
        None
    }

    fn drop_group(&mut self, id: i64) {
        if let Some(g) = self.groups.remove(&id) {
            self.bytes -= g.bytes;
        }
    }
}

/// ServiceRequest{service, ServiceFrame{stream_id, ApplicationRequest}}를 직렬화한다(§5.1).
pub fn encode_request(service: ServiceType, stream_id: i64, req: ApplicationRequest) -> Vec<u8> {
    use prost::Message;
    let frame = ServiceFrame { stream_id, kind: Some(FrameKind::Request(req)) };
    ServiceRequest { service: service as i32, payload: frame.encode_to_vec() }.encode_to_vec()
}

/// 재조립된 페이로드(ServiceResponse)에서 ServiceFrame을 꺼낸다.
pub fn decode_response(payload: &[u8]) -> Result<ServiceFrame, prost::DecodeError> {
    use prost::Message;
    let outer = ServiceResponse::decode(payload)?;
    ServiceFrame::decode(outer.payload.as_slice())
}

#[cfg(test)]
mod tests {
    use super::*;
    use prost::Message;

    fn pattern(n: usize) -> Vec<u8> {
        (0..n).map(|i| (i * 31 % 251) as u8).collect()
    }

    #[test]
    fn muse_frame_split_reassemble_200k() {
        let data = pattern(200 * 1024);
        let frames = split(&data, 42);
        assert_eq!(frames.len(), 5); // 200 KiB / 48 KiB = 4.17 → 5
        assert!(frames.iter().all(|f| f.payload.as_ref().unwrap().len() <= CHUNK_SIZE));
        let mut r = Reassembler::new();
        let mut out = None;
        for f in frames {
            // 와이어를 통과시킨다(인코딩→디코딩)
            let back = NoiseTransportFrame::decode(f.encode_to_vec().as_slice()).unwrap();
            if let Some(p) = r.push(back) {
                out = Some(p);
            }
        }
        assert_eq!(out.unwrap(), data);
        assert_eq!(r.buffered_bytes(), 0);
    }

    #[test]
    fn muse_frame_out_of_order_interleaved() {
        let a = pattern(150 * 1024);
        let b: Vec<u8> = pattern(120 * 1024).into_iter().rev().collect();
        let mut fa = split(&a, -7);
        let mut fb = split(&b, 9_000_000_000);
        fa.reverse();
        fb.swap(0, 2);
        let mut mixed = Vec::new();
        while !fa.is_empty() || !fb.is_empty() {
            if let Some(x) = fb.pop() {
                mixed.push(x);
            }
            if let Some(x) = fa.pop() {
                mixed.push(x);
            }
        }
        let mut r = Reassembler::new();
        let done: Vec<Vec<u8>> = mixed.into_iter().filter_map(|f| r.push(f)).collect();
        assert_eq!(done.len(), 2);
        assert!(done.contains(&a) && done.contains(&b));
    }

    #[test]
    fn muse_frame_bad_chunks_dropped_and_bounded() {
        let mut r = Reassembler::new();
        // index >= total, total 0 은 버린다
        assert!(r.push(NoiseTransportFrame { chunk_id: Some(1), chunk_index: Some(3), total_chunks: Some(2), payload: Some(vec![1]) }).is_none());
        assert!(r.push(NoiseTransportFrame { chunk_id: Some(1), chunk_index: Some(0), total_chunks: Some(0), payload: Some(vec![1]) }).is_none());
        // total 없음 = 1 → 바로 완성
        assert_eq!(r.push(NoiseTransportFrame { payload: Some(vec![5, 6]), ..Default::default() }), Some(vec![5, 6]));
        // total 불일치 → 묶음 폐기
        assert!(r.push(NoiseTransportFrame { chunk_id: Some(2), chunk_index: Some(0), total_chunks: Some(3), payload: Some(vec![0; 10]) }).is_none());
        assert!(r.push(NoiseTransportFrame { chunk_id: Some(2), chunk_index: Some(1), total_chunks: Some(4), payload: Some(vec![0; 10]) }).is_none());
        assert_eq!(r.buffered_bytes(), 0);
        // 끝나지 않는 묶음을 잔뜩 보내도 상한을 넘지 않는다
        for id in 0..300i64 {
            r.push(NoiseTransportFrame { chunk_id: Some(id + 100), chunk_index: Some(0), total_chunks: Some(2), payload: Some(vec![0; CHUNK_SIZE]) });
            assert!(r.buffered_bytes() <= REASSEMBLY_MAX_BYTES);
        }
        assert!(r.groups.len() <= REASSEMBLY_MAX_GROUPS);
    }

    #[test]
    fn muse_frame_proto_roundtrip_field_numbers() {
        // NoiseTransportFrame: 필드 1 int64, 2 uint32, 3 uint32, 4 bytes
        let f = NoiseTransportFrame { chunk_id: Some(1), chunk_index: Some(0), total_chunks: Some(1), payload: Some(vec![0xAA]) };
        assert_eq!(f.encode_to_vec(), vec![0x08, 0x01, 0x10, 0x00, 0x18, 0x01, 0x22, 0x01, 0xAA]);
        assert_eq!(NoiseTransportFrame::decode(&[0x08u8, 0x01, 0x10, 0x00, 0x18, 0x01, 0x22, 0x01, 0xAA][..]).unwrap(), f);

        // ApplicationRequest 필드 1~5 와 Header 1~2
        let req = ApplicationRequest {
            verb: "GET".into(),
            path: "/h".into(),
            headers: vec![Header { key: "a".into(), value: "b".into() }],
            body: vec![],
            end_body: true,
        };
        let bytes = req.encode_to_vec();
        assert_eq!(bytes, vec![0x0a, 3, b'G', b'E', b'T', 0x12, 2, b'/', b'h', 0x1a, 6, 0x0a, 1, b'a', 0x12, 1, b'b', 0x28, 1]);

        // daemon(0)은 service 필드가 생략되고 sentinel(1)은 0x08 0x01로 실린다
        let d = encode_request(ServiceType::Daemon, 1, req.clone());
        assert_eq!(d[0], 0x12);
        let s = encode_request(ServiceType::Sentinel, 1, req.clone());
        assert_eq!(&s[..2], &[0x08, 0x01]);
        let sr = ServiceRequest::decode(s.as_slice()).unwrap();
        assert_eq!(sr.service, ServiceType::Sentinel as i32);
        let sf = ServiceFrame::decode(sr.payload.as_slice()).unwrap();
        assert_eq!(sf.stream_id, 1);
        assert_eq!(sf.kind, Some(FrameKind::Request(req)));

        // 응답 쪽: ServiceResponse{1: ServiceFrame{1: stream, 3: ApplicationResponse{1 status,2 headers,3 body,4 end}}}
        let resp = ServiceFrame {
            stream_id: 7,
            kind: Some(FrameKind::Response(ApplicationResponse { status: 200, headers: vec![], body: b"{}".to_vec(), end_body: true })),
        };
        let wire = ServiceResponse { payload: resp.encode_to_vec() }.encode_to_vec();
        assert_eq!(wire[0], 0x0a);
        let inner = resp.encode_to_vec();
        assert_eq!(&inner[..3], &[0x08, 7, 0x1a]);
        assert_eq!(decode_response(&wire).unwrap(), resp);

        // body_chunk = 4, reset = 5
        let bc = ServiceFrame { stream_id: 1, kind: Some(FrameKind::BodyChunk(BodyChunk { data: vec![1], end_body: true })) };
        assert_eq!(bc.encode_to_vec()[2], 0x22);
        let rs = ServiceFrame { stream_id: 1, kind: Some(FrameKind::Reset(Reset { code: 2, reason: "t".into() })) };
        assert_eq!(rs.encode_to_vec()[2], 0x2a);
    }
}
