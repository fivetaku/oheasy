//! 브라우저에 이미 로그인된 사이트 쿠키를 읽어 온다(뮤즈 첫 로그인용).
//! - 크로미움 계열(맥 전용): 쿠키 DB 사본을 열고, 브라우저의 "… Safe Storage" 키체인 암호로 v10 값을 푼다.
//!   키체인 접근 때 macOS가 허용 창을 한 번 띄운다. 윈도우 크로미움은 앱 바운드 암호화라 브라우저 밖에서 풀 수 없다.
//! - 파이어폭스(맥·윈도우): cookies.sqlite가 평문이다.
//! 값은 어디에도 출력하지 않고, 돌려준 문자열은 호출자가 곧바로 보관소에 넣는다.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct Found {
    pub browser: String,
    pub profile: String,
    /// `이름=값; 이름=값` 형태(요청 Cookie 헤더용)
    pub header: String,
    /// 가장 늦게 만료되는 로그인 쿠키의 만료 시각(유닉스 초), 모르면 0
    pub expires: i64,
    pub names: Vec<String>,
}

/// (표시 이름, Application Support 아래 경로, 키체인 서비스, 키체인 계정)
#[cfg(target_os = "macos")]
const CHROMIUM: &[(&str, &str, &str, &str)] = &[
    ("Aside", "Aside", "Aside Safe Storage", "Aside"),
    ("Chrome", "Google/Chrome", "Chrome Safe Storage", "Chrome"),
    ("Arc", "Arc/User Data", "Arc Safe Storage", "Arc"),
    ("Comet", "Comet", "Comet Safe Storage", "Comet"),
    ("Brave", "BraveSoftware/Brave-Browser", "Brave Safe Storage", "Brave"),
    ("Edge", "Microsoft Edge", "Microsoft Edge Safe Storage", "Microsoft Edge"),
    ("Chromium", "Chromium", "Chromium Safe Storage", "Chromium"),
];

fn host_matches(host: &str, domain: &str) -> bool {
    let h = host.trim_start_matches('.');
    h == domain || h.ends_with(&format!(".{domain}"))
}

/// 크로미움 시간(1601년부터 마이크로초) → 유닉스 초.
fn chrome_time(us: i64) -> i64 {
    if us <= 0 {
        0
    } else {
        us / 1_000_000 - 11_644_473_600
    }
}

/// 잠긴 DB를 피하려고 사본(소유자 전용 임시 폴더)을 연다.
fn open_copy(db: &Path) -> Option<(rusqlite::Connection, PathBuf)> {
    let dir = std::env::temp_dir().join(format!("oheasy-ck-{}-{}", std::process::id(), crate::fsutil::now() as u64));
    std::fs::create_dir_all(&dir).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    }
    let dst = dir.join("db");
    std::fs::copy(db, &dst).ok()?;
    let c = rusqlite::Connection::open_with_flags(&dst, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    Some((c, dir))
}

fn cleanup(dir: &Path) {
    let _ = std::fs::remove_dir_all(dir);
}

/// 크로미움 v10 값 풀기: PBKDF2-SHA1(암호, "saltysalt", 1003회, 16바이트) 키, AES-128-CBC, IV는 공백 16개.
/// DB 버전 24 이상은 평문 앞에 호스트 SHA-256(32바이트)이 붙는다.
pub fn chromium_decrypt(password: &[u8], enc: &[u8], db_version: i64) -> Option<String> {
    use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, KeyIvInit};
    let body = enc.strip_prefix(b"v10")?;
    let mut key = [0u8; 16];
    pbkdf2::pbkdf2_hmac::<sha1::Sha1>(password, b"saltysalt", 1003, &mut key);
    let mut buf = body.to_vec();
    let plain = cbc::Decryptor::<aes::Aes128>::new(&key.into(), &[b' '; 16].into()).decrypt_padded_mut::<Pkcs7>(&mut buf).ok()?;
    let plain = if db_version >= 24 && plain.len() >= 32 { &plain[32..] } else { plain };
    String::from_utf8(plain.to_vec()).ok()
}

#[cfg(target_os = "macos")]
fn chromium_profiles(base: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(base) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n == "Default" || n.starts_with("Profile ") {
                for c in [e.path().join("Cookies"), e.path().join("Network").join("Cookies")] {
                    if c.exists() {
                        out.push((n.clone(), c));
                    }
                }
            }
        }
    }
    out
}

#[cfg(target_os = "macos")]
fn from_chromium(domain: &str, required: &str) -> Vec<Found> {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let support = home.join("Library/Application Support");
    let mut found = Vec::new();
    for (name, rel, svc, acct) in CHROMIUM {
        for (profile, db) in chromium_profiles(&support.join(rel)) {
            let Some((c, dir)) = open_copy(&db) else { continue };
            // 쿠키가 있는지 먼저 보고, 있을 때만 키체인을 연다(허용 창을 쓸데없이 띄우지 않는다)
            let rows: Vec<(String, String, Vec<u8>, i64)> = c
                .prepare("select host_key, name, encrypted_value, expires_utc from cookies")
                .and_then(|mut st| {
                    st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).map(|it| it.flatten().collect())
                })
                .unwrap_or_default();
            let ver: i64 = c.query_row("select value from meta where key='version'", [], |r| r.get::<_, String>(0)).ok().and_then(|v| v.parse().ok()).unwrap_or(0);
            drop(c);
            cleanup(&dir);
            let mine: Vec<_> = rows.into_iter().filter(|r| host_matches(&r.0, domain)).collect();
            if !mine.iter().any(|r| r.1 == required) {
                continue;
            }
            // 브라우저 Safe Storage 암호도 security 도구로 읽는다(허용 창은 처음 한 번, '항상 허용'이면 업데이트 뒤에도 유지)
            let Some((0, pw)) = crate::store::security_run(None, &["find-generic-password", "-s", svc, "-a", acct, "-w"], 120) else { continue };
            let pw = pw.trim_end_matches('\n').as_bytes().to_vec();
            let mut pairs = Vec::new();
            let mut expires = 0;
            for (_, n, enc, exp) in mine {
                if let Some(v) = chromium_decrypt(&pw, &enc, ver) {
                    if n == required {
                        expires = chrome_time(exp);
                    }
                    pairs.push((n, v));
                }
            }
            if pairs.iter().any(|(n, _)| n == required) {
                found.push(Found {
                    browser: name.to_string(),
                    profile,
                    names: pairs.iter().map(|(n, _)| n.clone()).collect(),
                    header: pairs.iter().map(|(n, v)| format!("{n}={v}")).collect::<Vec<_>>().join("; "),
                    expires,
                });
            }
        }
    }
    found
}

#[cfg(not(target_os = "macos"))]
fn from_chromium(_domain: &str, _required: &str) -> Vec<Found> {
    Vec::new() // 윈도우 크로미움은 앱 바운드 암호화라 읽지 않는다 — WebView2 로그인 창을 쓴다
}

fn firefox_roots() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(h) = std::env::var_os("HOME").map(PathBuf::from) {
        v.push(h.join("Library/Application Support/Firefox/Profiles"));
        v.push(h.join(".mozilla/firefox"));
    }
    if let Some(a) = std::env::var_os("APPDATA").map(PathBuf::from) {
        v.push(a.join("Mozilla/Firefox/Profiles"));
    }
    v
}

pub fn from_firefox_dir(root: &Path, domain: &str, required: &str) -> Vec<Found> {
    let mut found = Vec::new();
    let Ok(rd) = std::fs::read_dir(root) else { return found };
    for e in rd.flatten() {
        let db = e.path().join("cookies.sqlite");
        if !db.exists() {
            continue;
        }
        let Some((c, dir)) = open_copy(&db) else { continue };
        let rows: Vec<(String, String, String, i64)> = c
            .prepare("select host, name, value, expiry from moz_cookies")
            .and_then(|mut st| st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).map(|it| it.flatten().collect()))
            .unwrap_or_default();
        drop(c);
        cleanup(&dir);
        let mine: Vec<_> = rows.into_iter().filter(|r| host_matches(&r.0, domain)).collect();
        if let Some(req) = mine.iter().find(|r| r.1 == required) {
            let exp = if req.3 > 10_000_000_000 { req.3 / 1000 } else { req.3 };
            found.push(Found {
                browser: "Firefox".into(),
                profile: e.file_name().to_string_lossy().to_string(),
                names: mine.iter().map(|r| r.1.clone()).collect(),
                header: mine.iter().map(|r| format!("{}={}", r.1, r.2)).collect::<Vec<_>>().join("; "),
                expires: exp,
            });
        }
    }
    found
}

/// 설치된 브라우저들에서 `domain`의 로그인 쿠키(`required` 이름 포함)를 찾는다. 만료가 늦은 순.
pub fn find(domain: &str, required: &str) -> Vec<Found> {
    let mut all = from_chromium(domain, required);
    for r in firefox_roots() {
        all.extend(from_firefox_dir(&r, domain, required));
    }
    all.sort_by(|a, b| b.expires.cmp(&a.expires));
    all
}

/// 붙여넣은 쿠키 문자열에서 `domain` 로그인에 쓸 이름=값 쌍만 남긴다(개발자도구에서 복사한 줄 등).
pub fn parse_pasted(raw: &str, required: &str) -> Option<String> {
    let pairs: Vec<(String, String)> = raw
        .trim()
        .trim_start_matches("Cookie:")
        .trim_start_matches("cookie:")
        .split(';')
        .filter_map(|p| {
            let (k, v) = p.trim().split_once('=')?;
            let (k, v) = (k.trim(), v.trim());
            (!k.is_empty() && !v.is_empty() && k.chars().all(|c| c.is_ascii_graphic() && c != '=')).then(|| (k.to_string(), v.to_string()))
        })
        .collect();
    pairs.iter().any(|(k, _)| k == required).then(|| pairs.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn webview_cookie_parse_and_match() {
        assert!(host_matches(".muse.ai", "muse.ai"));
        assert!(host_matches("app.muse.ai", "muse.ai"));
        assert!(!host_matches("evilmuse.ai", "muse.ai"));
        assert!(!host_matches("muse.ai.evil.com", "muse.ai"));
        assert_eq!(parse_pasted("Cookie: hatch_sess=abc; theme=dark", "hatch_sess").unwrap(), "hatch_sess=abc; theme=dark");
        assert!(parse_pasted("theme=dark", "hatch_sess").is_none());
        assert_eq!(chrome_time(13_443_958_895_227_376), 1_799_485_295);
    }

    #[test]
    fn webview_cookie_chromium_v10_roundtrip() {
        use aes::cipher::{block_padding::Pkcs7, BlockEncryptMut, KeyIvInit};
        let pw = b"peanuts";
        let mut key = [0u8; 16];
        pbkdf2::pbkdf2_hmac::<sha1::Sha1>(pw, b"saltysalt", 1003, &mut key);
        // 버전 24: 앞에 호스트 해시 32바이트
        let mut plain = vec![7u8; 32];
        plain.extend_from_slice(b"SESSIONVALUE");
        let enc = cbc::Encryptor::<aes::Aes128>::new(&key.into(), &[b' '; 16].into()).encrypt_padded_vec_mut::<Pkcs7>(&plain);
        let mut v = b"v10".to_vec();
        v.extend(enc);
        assert_eq!(chromium_decrypt(pw, &v, 24).unwrap(), "SESSIONVALUE");
        assert!(chromium_decrypt(b"wrong", &v, 24).is_none());
    }

    #[test]
    fn webview_cookie_firefox_dir() {
        let root = std::env::temp_dir().join(format!("oheasy-ff-{}", std::process::id()));
        let prof = root.join("abc.default");
        std::fs::create_dir_all(&prof).unwrap();
        let c = rusqlite::Connection::open(prof.join("cookies.sqlite")).unwrap();
        c.execute_batch("create table moz_cookies (host text, name text, value text, expiry integer);
            insert into moz_cookies values ('.muse.ai','hatch_sess','S1',1900000000),('muse.ai','theme','dark',1900000000),('evil.com','hatch_sess','X',1);").unwrap();
        drop(c);
        let f = from_firefox_dir(&root, "muse.ai", "hatch_sess");
        assert_eq!(f.len(), 1);
        assert!(f[0].header.contains("hatch_sess=S1") && !f[0].header.contains("X"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
