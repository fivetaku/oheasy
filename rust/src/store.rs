//! 비밀값 보관소. macOS 키체인 / Windows 자격 증명 관리자에 저장하고,
//! 둘 다 쓸 수 없거나 OHEASY_STORE=file이면 ~/.oheasy/secrets/ 아래 소유자 전용 파일에 둔다.
//! 값은 어디에도 출력하지 않는다.

use crate::fsutil::{ensure_home, home, read_text, write_private_bytes};
use std::path::PathBuf;

pub const SERVICE: &str = "oheasy";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Keychain,
    CredMan,
    File,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Keychain => "keychain",
            Kind::CredMan => "credman",
            Kind::File => "file",
        }
    }
    pub fn parse(s: &str) -> Kind {
        match s {
            "keychain" => Kind::Keychain,
            "credman" => Kind::CredMan,
            _ => Kind::File,
        }
    }
}

fn forced_file() -> bool {
    std::env::var("OHEASY_STORE").map(|v| v == "file").unwrap_or(false)
}

/// 이 기기에서 먼저 시도할 보관소.
pub fn preferred() -> Kind {
    if forced_file() {
        return Kind::File;
    }
    if cfg!(target_os = "macos") {
        Kind::Keychain
    } else if cfg!(windows) {
        Kind::CredMan
    } else {
        Kind::File
    }
}

/// 저장하고 실제로 쓴 보관소를 돌려준다. OS 보관소가 실패하면 파일로 대체한다.
pub fn set(key: &str, value: &str) -> Result<Kind, String> {
    let k = preferred();
    if k != Kind::File {
        match os_set(key, value) {
            Ok(()) if os_get(key).as_deref() == Some(value) => {
                let _ = file_del(key); // 예전 파일 사본은 남기지 않는다
                return Ok(k);
            }
            Ok(()) | Err(_) => {}
        }
    }
    file_set(key, value)?;
    Ok(Kind::File)
}

/// 정해진 보관소에서 읽는다. kind가 없으면 OS 보관소 → 파일 순.
pub fn get(key: &str, kind: Option<Kind>) -> Option<String> {
    match kind {
        Some(Kind::File) => file_get(key),
        Some(_) => os_get(key),
        None => (if preferred() != Kind::File { os_get(key) } else { None }).or_else(|| file_get(key)),
    }
}

pub fn del(key: &str) {
    if !forced_file() {
        os_del(key);
    }
    let _ = file_del(key);
}

// ── 파일 대체 보관 ──────────────────────────────────────────────

fn secrets_dir() -> PathBuf {
    home().join("secrets")
}

fn file_path(key: &str) -> PathBuf {
    let safe: String = key.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    secrets_dir().join(safe)
}

fn file_set(key: &str, value: &str) -> Result<(), String> {
    ensure_home().map_err(|e| e.to_string())?;
    let d = secrets_dir();
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o700));
    }
    let p = file_path(key);
    write_private_bytes(&p, value.as_bytes()).map_err(|e| e.to_string())?;
    restrict_windows_acl(&p);
    Ok(())
}

fn file_get(key: &str) -> Option<String> {
    read_text(&file_path(key))
}

fn file_del(key: &str) -> std::io::Result<()> {
    std::fs::remove_file(file_path(key))
}

/// Windows: 상속 권한을 끊고 현재 사용자만 전체 권한을 갖게 한다(유닉스 0600에 해당).
pub fn restrict_windows_acl(p: &std::path::Path) {
    #[cfg(windows)]
    {
        if let Ok(user) = std::env::var("USERNAME") {
            let _ = std::process::Command::new("icacls")
                .arg(p)
                .args(["/inheritance:r", "/grant:r", &format!("{user}:F")])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        }
    }
    #[cfg(not(windows))]
    let _ = p;
}

// ── macOS 키체인 ───────────────────────────────────────────────
// 애플이 서명한 /usr/bin/security를 거쳐 읽고 쓴다. 키체인 접근 권한은 항목을 만든 프로그램의 서명에 묶이는데,
// 정식 서명이 없는 oheasy는 업데이트마다 서명이 바뀌어 항목마다 허용 창이 뜨고, 창이 가려지면 CLI가 멈춘다(2026-12-11 실측).
// security 도구는 서명이 바뀌지 않으므로 처음 한 번 '항상 허용'이면 업데이트 뒤에도 다시 묻지 않는다.
// 값은 base64로 바꿔 표준 입력(security -i)으로 넘긴다 — 명령줄 인자(ps에 보임)에 싣지 않는다.

#[cfg(target_os = "macos")]
pub(crate) fn security_run(args_stdin: Option<&str>, args: &[&str], secs: u64) -> Option<(i32, String)> {
    use std::io::{Read, Write};
    use std::process::{Command, Stdio};
    let mut cmd = Command::new("/usr/bin/security");
    cmd.args(args).stdout(Stdio::piped()).stderr(Stdio::null());
    cmd.stdin(if args_stdin.is_some() { Stdio::piped() } else { Stdio::null() });
    let mut child = cmd.spawn().ok()?;
    if let Some(input) = args_stdin {
        let mut si = child.stdin.take()?;
        let _ = si.write_all(input.as_bytes());
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(secs);
    loop {
        match child.try_wait() {
            Ok(Some(st)) => {
                let mut out = String::new();
                if let Some(mut o) = child.stdout.take() {
                    let _ = o.read_to_string(&mut out);
                }
                return Some((st.code().unwrap_or(-1), out));
            }
            Ok(None) if std::time::Instant::now() < deadline => std::thread::sleep(std::time::Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                eprintln!("oheasy: 키체인 응답이 없습니다. 화면에 키체인 허용 창이 떠 있으면 '항상 허용'을 눌러 주세요.");
                return None;
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn b64(s: &str) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(s.as_bytes())
}

#[cfg(target_os = "macos")]
const MAC_CHUNK: usize = 3000; // security -i 한 줄 한도(약 4,096바이트) 아래로 나눈다(2026-12-11 실측)

#[cfg(target_os = "macos")]
fn mac_put(acct: &str, data: &str) -> Result<(), String> {
    let line = format!("add-generic-password -U -s {SERVICE} -a {acct} -w {data}\n");
    match security_run(Some(&line), &["-i"], 60) {
        Some((0, _)) => Ok(()),
        Some((c, _)) => Err(format!("security add {c}")),
        None => Err("security 응답 없음".into()),
    }
}

#[cfg(target_os = "macos")]
fn mac_get(acct: &str) -> Option<String> {
    let (code, out) = security_run(None, &["find-generic-password", "-s", SERVICE, "-a", acct, "-w"], 60)?;
    (code == 0).then(|| out.trim().to_string())
}

#[cfg(target_os = "macos")]
fn mac_del(acct: &str) -> bool {
    matches!(security_run(None, &["delete-generic-password", "-s", SERVICE, "-a", acct], 30), Some((0, _)))
}

/// 값은 base64로 바꿔 조각(`키#1..n`)으로, 조각 수는 머리 항목(`키`)에 둔다.
#[cfg(target_os = "macos")]
fn os_set(key: &str, value: &str) -> Result<(), String> {
    if !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err("키 이름 형식".into());
    }
    let enc = b64(value);
    let parts: Vec<&str> = if enc.is_empty() { vec![""] } else { enc.as_bytes().chunks(MAC_CHUNK).map(|c| std::str::from_utf8(c).unwrap_or("")).collect() };
    for (i, p) in parts.iter().enumerate() {
        mac_put(&format!("{key}.{}", i + 1), p)?;
    }
    mac_put(key, &format!("n{}", parts.len()))?;
    let mut extra = parts.len() + 1;
    while extra < 64 && mac_del(&format!("{key}.{extra}")) {
        extra += 1;
    }
    Ok(())
}
#[cfg(target_os = "macos")]
fn os_get(key: &str) -> Option<String> {
    use base64::Engine;
    let head = mac_get(key)?;
    let n: usize = head.strip_prefix('n')?.parse().ok()?;
    let mut all = String::new();
    for i in 1..=n {
        all.push_str(&mac_get(&format!("{key}.{i}"))?);
    }
    base64::engine::general_purpose::STANDARD.decode(all).ok().and_then(|b| String::from_utf8(b).ok())
}
#[cfg(target_os = "macos")]
fn os_del(key: &str) {
    mac_del(key);
    let mut i = 1;
    while i < 64 && mac_del(&format!("{key}.{i}")) {
        i += 1;
    }
}

// ── Windows 자격 증명 관리자 (한 항목 2,560바이트 한도 → 조각으로 나눠 저장) ──

#[cfg(windows)]
mod credman {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::Security::Credentials::{
        CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
    };

    pub const CHUNK: usize = 2000;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn target(key: &str, part: usize) -> String {
        format!("{}:{key}#{part}", super::SERVICE)
    }

    pub fn write_one(name: &str, data: &[u8]) -> Result<(), String> {
        let mut tn = wide(name);
        let mut un = wide("oheasy");
        let cred = CREDENTIALW {
            Flags: 0,
            Type: CRED_TYPE_GENERIC,
            TargetName: tn.as_mut_ptr(),
            Comment: std::ptr::null_mut(),
            LastWritten: FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 },
            CredentialBlobSize: data.len() as u32,
            CredentialBlob: data.as_ptr() as *mut u8,
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            AttributeCount: 0,
            Attributes: std::ptr::null_mut(),
            TargetAlias: std::ptr::null_mut(),
            UserName: un.as_mut_ptr(),
        };
        if unsafe { CredWriteW(&cred, 0) } != 0 {
            Ok(())
        } else {
            Err("CredWriteW 실패".into())
        }
    }

    pub fn read_one(name: &str) -> Option<Vec<u8>> {
        let tn = wide(name);
        let mut p: *mut CREDENTIALW = std::ptr::null_mut();
        if unsafe { CredReadW(tn.as_ptr(), CRED_TYPE_GENERIC, 0, &mut p) } == 0 || p.is_null() {
            return None;
        }
        let out = unsafe {
            let c = &*p;
            std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize).to_vec()
        };
        unsafe { CredFree(p as *const _) };
        Some(out)
    }

    pub fn delete_one(name: &str) -> bool {
        let tn = wide(name);
        unsafe { CredDeleteW(tn.as_ptr(), CRED_TYPE_GENERIC, 0) != 0 }
    }

    pub fn set(key: &str, value: &str) -> Result<(), String> {
        let bytes = value.as_bytes();
        let parts: Vec<&[u8]> = if bytes.is_empty() { vec![&[][..]] } else { bytes.chunks(CHUNK).collect() };
        // 머리 항목(#0)에는 조각 수, 본문은 #1부터
        for (i, c) in parts.iter().enumerate() {
            write_one(&target(key, i + 1), c)?;
        }
        write_one(&target(key, 0), parts.len().to_string().as_bytes())?;
        let mut extra = parts.len() + 1;
        while delete_one(&target(key, extra)) {
            extra += 1; // 예전 값이 더 길었으면 남은 조각을 지운다
        }
        Ok(())
    }

    pub fn get(key: &str) -> Option<String> {
        let n: usize = String::from_utf8(read_one(&target(key, 0))?).ok()?.parse().ok()?;
        let mut all = Vec::new();
        for i in 1..=n {
            all.extend(read_one(&target(key, i))?);
        }
        String::from_utf8(all).ok()
    }

    pub fn del(key: &str) {
        let mut i = 0;
        while delete_one(&target(key, i)) || i == 0 {
            i += 1;
            if i > 64 {
                break;
            }
        }
    }
}

#[cfg(windows)]
fn os_set(key: &str, value: &str) -> Result<(), String> {
    credman::set(key, value)
}
#[cfg(windows)]
fn os_get(key: &str) -> Option<String> {
    credman::get(key)
}
#[cfg(windows)]
fn os_del(key: &str) {
    credman::del(key)
}

// ── 그 밖의 OS: OS 보관소 없음 ─────────────────────────────────

#[cfg(not(any(target_os = "macos", windows)))]
fn os_set(_key: &str, _value: &str) -> Result<(), String> {
    Err("OS 보관소 없음".into())
}
#[cfg(not(any(target_os = "macos", windows)))]
fn os_get(_key: &str) -> Option<String> {
    None
}
#[cfg(not(any(target_os = "macos", windows)))]
fn os_del(_key: &str) {}

#[cfg(all(test, target_os = "macos"))]
mod keychain_tests {
    // 실제 로그인 키체인을 쓰므로 기본 실행에서 뺀다: cargo test --release keychain_live -- --ignored
    #[test]
    #[ignore]
    fn keychain_live_roundtrip() {
        let k = format!("probe-{}", std::process::id());
        let v = format!("{{\"a\":\"한글 값\",\"big\":\"{}\"}}", "x".repeat(9000));
        let v = v.as_str();
        super::os_set(&k, v).expect("set");
        assert_eq!(super::os_get(&k).as_deref(), Some(v));
        super::os_del(&k);
        assert_eq!(super::os_get(&k), None);
    }
}
