//! 상태 파일 입출력. 모든 파일은 UTF-8, 새로 만드는 파일은 소유자만 읽기(0600, 유닉스).
//! 0.3.9 이전 Windows가 cp949로 쓴 파일도 읽는다(줄마다 UTF-8 실패 시 EUC-KR/cp949로).

use serde_json::Value;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

pub fn home() -> PathBuf {
    if let Ok(h) = std::env::var("OHEASY_HOME") {
        return PathBuf::from(h);
    }
    let base = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join(".oheasy")
}

pub fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

fn decode(raw: &[u8]) -> String {
    match std::str::from_utf8(raw) {
        Ok(s) => s.to_string(),
        Err(_) => encoding_rs::EUC_KR.decode(raw).0.into_owned(),
    }
}

pub fn read_text(p: &Path) -> Option<String> {
    std::fs::read(p).ok().map(|b| decode(&b))
}

/// 줄마다 따로 디코드한다 — 옛 cp949 줄 뒤에 UTF-8 새 줄이 붙은 섞인 원장도 둘 다 맞게 읽는다.
pub fn read_lines(p: &Path) -> Option<Vec<String>> {
    let raw = std::fs::read(p).ok()?;
    Some(raw.split(|b| *b == b'\n').map(|l| decode(l.strip_suffix(b"\r").unwrap_or(l))).filter(|l| !l.is_empty()).collect())
}

pub fn read_json_file(p: &Path) -> Option<Value> {
    serde_json::from_str(&read_text(p)?).ok()
}

fn private_opts() -> OpenOptions {
    let mut o = OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    o
}

pub fn ensure_home() -> std::io::Result<()> {
    let h = home();
    std::fs::create_dir_all(&h)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&h, std::fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

pub fn write_private_bytes(p: &Path, data: &[u8]) -> std::io::Result<()> {
    ensure_home()?;
    let tmp = p.with_extension(format!("{}.tmp", p.extension().and_then(|e| e.to_str()).unwrap_or("")));
    {
        let mut f = private_opts().write(true).create(true).truncate(true).open(&tmp)?;
        f.write_all(data)?;
    }
    std::fs::rename(&tmp, p)
}

pub fn write_private(p: &Path, v: &Value) -> std::io::Result<()> {
    write_private_bytes(p, v.to_string().as_bytes())
}

pub fn open_append_private(p: &Path) -> std::io::Result<File> {
    ensure_home()?;
    private_opts().append(true).create(true).open(p)
}

/// 프로세스 간 배타 잠금. 블록을 벗어나면 풀린다.
pub struct FileLock(File);

impl FileLock {
    pub fn acquire(p: &Path) -> std::io::Result<FileLock> {
        ensure_home()?;
        let f = private_opts().read(true).write(true).create(true).truncate(false).open(p)?;
        fs4::fs_std::FileExt::lock_exclusive(&f)?;
        Ok(FileLock(f))
    }
}

impl Drop for FileLock {
    fn drop(&mut self) {
        let _ = fs4::fs_std::FileExt::unlock(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mixed_encoding_lines() {
        let dir = std::env::temp_dir().join(format!("oheasy-t-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("l.jsonl");
        let mut b = encoding_rs::EUC_KR.encode("옛 줄\n").0.into_owned();
        b.extend_from_slice("새 줄\n".as_bytes());
        std::fs::write(&p, b).unwrap();
        assert_eq!(read_lines(&p).unwrap(), vec!["옛 줄", "새 줄"]);
    }
}
