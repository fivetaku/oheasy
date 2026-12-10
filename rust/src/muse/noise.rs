//! Noise_XX_25519_AESGCM_SHA256 개시자(initiator). snow 크레이트(기본 기능)로 구현한다.
//!
//! 명세: PROTOCOL-SPEC.md §3. 빈 prologue, 클라이언트 정적키는 접속마다 새로 만든다(저장하지 않는다).
//! 흐름: msg1 쓰기 → msg2 읽기(여기서 서버 정적키가 드러난다 → 핀 확인) → msg3 쓰기 → 전송 모드.

use super::MuseError;

pub const PATTERN: &str = "Noise_XX_25519_AESGCM_SHA256";
/// Noise 메시지 최대 길이(태그 16바이트 포함, §3).
pub const MAX_MSG: usize = 65535;
const TAG: usize = 16;

/// msg1 페이로드 방식(§3 상충 지점).
/// - Empty: A(2026-12) 방식, 빈 페이로드. 명세 권장 기본값.
/// - Nonce: B(2026-10) 방식, `0a 20 <무작위 32바이트>`(protobuf 필드1 bytes = client_nonce). 명세 확인: B 참조.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Msg1Payload {
    Empty,
    Nonce,
}

impl Msg1Payload {
    fn bytes(self) -> Vec<u8> {
        match self {
            Msg1Payload::Empty => Vec::new(),
            Msg1Payload::Nonce => {
                let mut v = vec![0x0a, 0x20];
                let n: [u8; 32] = rand::random();
                v.extend_from_slice(&n);
                v
            }
        }
    }
}

fn nerr(stage: &str, e: snow::Error) -> MuseError {
    MuseError::new("handshake", format!("Noise {stage} 실패: {e}"))
}

/// 핸드셰이크 중인 개시자.
pub struct Initiator {
    hs: snow::HandshakeState,
}

impl Initiator {
    pub fn new() -> Result<Self, MuseError> {
        let params: snow::params::NoiseParams = PATTERN.parse().map_err(|e| nerr("설정", e))?;
        let b = snow::Builder::new(params);
        let kp = b.generate_keypair().map_err(|e| nerr("키 생성", e))?;
        // prologue는 지정하지 않는다(빈 값) — A·B 모두 빈 prologue(§3)
        let hs = b.local_private_key(&kp.private).map_err(|e| nerr("키 설정", e))?.build_initiator().map_err(|e| nerr("시작", e))?;
        Ok(Self { hs })
    }

    /// `-> e` (msg1)
    pub fn write_msg1(&mut self, payload: Msg1Payload) -> Result<Vec<u8>, MuseError> {
        let p = payload.bytes();
        let mut buf = vec![0u8; MAX_MSG];
        let n = self.hs.write_message(&p, &mut buf).map_err(|e| nerr("msg1", e))?;
        buf.truncate(n);
        Ok(buf)
    }

    /// `<- e, ee, s, es` (msg2). 서버 페이로드(증명 묶음)를 돌려준다. 내용은 지금 검증하지 않는다(§6 범위 밖).
    pub fn read_msg2(&mut self, msg: &[u8]) -> Result<Vec<u8>, MuseError> {
        // 최소 길이: 32 e + 48 암호화된 s + 16 태그 (§3)
        if msg.len() < 96 || msg.len() > MAX_MSG {
            return Err(MuseError::new("handshake", format!("msg2 길이가 비정상이다({}바이트)", msg.len())));
        }
        let mut buf = vec![0u8; MAX_MSG];
        let n = self.hs.read_message(msg, &mut buf).map_err(|e| nerr("msg2", e))?;
        buf.truncate(n);
        Ok(buf)
    }

    /// msg2를 읽은 뒤 드러난 서버 정적키(32바이트).
    pub fn remote_static(&self) -> Option<[u8; 32]> {
        self.hs.get_remote_static().and_then(|k| k.try_into().ok())
    }

    /// `-> s, se` (msg3, 빈 페이로드 — 표준 VM 모드)
    pub fn write_msg3(&mut self) -> Result<Vec<u8>, MuseError> {
        let mut buf = vec![0u8; MAX_MSG];
        let n = self.hs.write_message(&[], &mut buf).map_err(|e| nerr("msg3", e))?;
        buf.truncate(n);
        Ok(buf)
    }

    /// 전송 모드로 바꾼다. split 이후 송신=c1, 수신=c2, 논스=BE 카운터는 snow가 표준대로 처리한다.
    pub fn finish(self) -> Result<Transport, MuseError> {
        let remote = self.remote_static().ok_or_else(|| MuseError::new("handshake", "서버 정적키가 없다"))?;
        let ts = self.hs.into_transport_mode().map_err(|e| nerr("전송 모드 전환", e))?;
        Ok(Transport { ts, remote })
    }
}

/// 핸드셰이크가 끝난 전송 상태. 암·복호화는 반드시 한 소비자만 순서대로 부른다(논스 동기화).
pub struct Transport {
    ts: snow::TransportState,
    remote: [u8; 32],
}

impl Transport {
    pub fn remote_static(&self) -> [u8; 32] {
        self.remote
    }

    /// 평문 하나를 Noise 메시지 하나로 암호화한다(AD 빈 값).
    pub fn encrypt(&mut self, pt: &[u8]) -> Result<Vec<u8>, MuseError> {
        if pt.len() + TAG > MAX_MSG {
            return Err(MuseError::new("protocol", "Noise 메시지 한도를 넘는 평문"));
        }
        let mut buf = vec![0u8; pt.len() + TAG];
        let n = self.ts.write_message(pt, &mut buf).map_err(|e| MuseError::new("protocol", format!("암호화 실패: {e}")))?;
        buf.truncate(n);
        Ok(buf)
    }

    /// 복호화. 실패는 논스 어긋남이라 치명적이다 — 호출자는 연결을 버려야 한다(§4).
    pub fn decrypt(&mut self, ct: &[u8]) -> Result<Vec<u8>, MuseError> {
        if ct.len() < TAG || ct.len() > MAX_MSG {
            return Err(MuseError::new("decrypt", "복호화할 수 없는 길이"));
        }
        let mut buf = vec![0u8; ct.len()];
        let n = self.ts.read_message(ct, &mut buf).map_err(|_| MuseError::new("decrypt", "복호화 실패(연결을 버린다)"))?;
        buf.truncate(n);
        Ok(buf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 시험용 응답자와 짝을 맞춰 핸드셰이크·전송이 표준대로 도는지 본다.
    #[test]
    fn muse_noise_xx_roundtrip_with_responder() {
        let params: snow::params::NoiseParams = PATTERN.parse().unwrap();
        let rb = snow::Builder::new(params.clone());
        let rkp = rb.generate_keypair().unwrap();
        let mut resp = snow::Builder::new(params).local_private_key(&rkp.private).unwrap().build_responder().unwrap();

        for mode in [Msg1Payload::Empty, Msg1Payload::Nonce] {
            let mut i = Initiator::new().unwrap();
            let m1 = i.write_msg1(mode).unwrap();
            let mut buf = vec![0u8; MAX_MSG];
            let n = resp.read_message(&m1, &mut buf).unwrap();
            match mode {
                Msg1Payload::Empty => assert_eq!(n, 0),
                Msg1Payload::Nonce => assert_eq!(&buf[..2], &[0x0a, 0x20]),
            }
            let n = resp.write_message(b"att", &mut buf).unwrap();
            assert_eq!(i.read_msg2(&buf[..n]).unwrap(), b"att");
            assert_eq!(i.remote_static().unwrap().as_slice(), rkp.public.as_slice());
            let m3 = i.write_msg3().unwrap();
            resp.read_message(&m3, &mut buf).unwrap();
            let mut rt = std::mem::replace(
                &mut resp,
                snow::Builder::new(PATTERN.parse().unwrap()).local_private_key(&rkp.private).unwrap().build_responder().unwrap(),
            )
            .into_transport_mode()
            .unwrap();
            let mut t = i.finish().unwrap();
            let ct = t.encrypt(b"hello").unwrap();
            let n = rt.read_message(&ct, &mut buf).unwrap();
            assert_eq!(&buf[..n], b"hello");
            let n = rt.write_message(b"back", &mut buf).unwrap();
            assert_eq!(t.decrypt(&buf[..n]).unwrap(), b"back");
            // 변조된 암호문은 복호화 실패
            let mut bad = rt.write_message(b"x", &mut buf).map(|n| buf[..n].to_vec()).unwrap();
            bad[0] ^= 1;
            assert_eq!(t.decrypt(&bad).unwrap_err().kind, "decrypt");
        }
    }
}
