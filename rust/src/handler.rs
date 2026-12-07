//! 카카오 로그인 리다이렉트(kakao<키>://oauth) 처리기.
//! 피클 앱이 같은 스킴을 쓰므로 로그인하는 동안만 우리 처리기로 바꾸고 끝나면 되돌린다.
//! - macOS: 리다이렉트를 파일로 넘기는 작은 AppleScript 앱 + LaunchServices 기본 처리기 전환
//! - Windows: HKCU URL 프로토콜에 이 실행 파일(`oheasy kakao-callback "%1"`)을 등록(관리자 권한 불필요)

use serde_json::Value;

const NONE: &str = "__none__";

fn prev_from(pending: &Option<Value>) -> Option<String> {
    pending.as_ref().and_then(|p| p.get("prev_handler")).and_then(Value::as_str).map(str::to_string)
}

/// 리다이렉트 주소를 파일로 넘긴다(Windows 처리기 진입점).
pub fn callback(url: &str) -> std::io::Result<()> {
    crate::fsutil::write_private_bytes(&crate::api::redirect_path(), url.as_bytes())
}

pub fn open_url(url: &str) {
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).status();
    #[cfg(windows)]
    let _ = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).status();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(url).status();
}

#[cfg(target_os = "macos")]
mod imp {
    use super::*;
    use core_foundation::base::TCFType;
    use core_foundation::string::{CFString, CFStringRef};
    use std::path::PathBuf;
    use std::process::Command;

    pub const BUNDLE: &str = "com.oheasy.kakaologin";

    #[link(name = "CoreServices", kind = "framework")]
    extern "C" {
        fn LSCopyDefaultHandlerForURLScheme(scheme: CFStringRef) -> CFStringRef;
        fn LSSetDefaultHandlerForURLScheme(scheme: CFStringRef, handler: CFStringRef) -> i32;
    }

    fn app() -> PathBuf {
        let h = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        h.join("Applications/OheasyKakaoLogin.app")
    }

    pub fn current(scheme: &str) -> Option<String> {
        let s = CFString::new(scheme);
        unsafe {
            let r = LSCopyDefaultHandlerForURLScheme(s.as_concrete_TypeRef());
            if r.is_null() {
                None
            } else {
                Some(CFString::wrap_under_create_rule(r).to_string())
            }
        }
    }

    pub fn set(scheme: &str, bundle: &str) -> bool {
        let (s, b) = (CFString::new(scheme), CFString::new(bundle));
        unsafe { LSSetDefaultHandlerForURLScheme(s.as_concrete_TypeRef(), b.as_concrete_TypeRef()) == 0 }
    }

    pub fn ensure() -> Result<(), String> {
        let app = app();
        if !app.is_dir() {
            if let Some(parent) = app.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let redirect = crate::api::redirect_path();
            let script = format!(
                "on open location u\n  do shell script \"umask 077; printf %s \" & quoted form of u & \" > \" & quoted form of \"{}\"\nend open location\n",
                redirect.display()
            );
            let ok = Command::new("osacompile").arg("-o").arg(&app).arg("-e").arg(&script).status().map(|s| s.success()).unwrap_or(false);
            if !ok {
                return Err("로그인 처리 앱을 만들지 못했습니다(osacompile)".into());
            }
            let plist = app.join("Contents/Info.plist");
            let scheme = crate::api::kakao_scheme();
            for cmd in [
                format!("Add :CFBundleIdentifier string {BUNDLE}"),
                "Add :LSBackgroundOnly bool true".into(),
                "Add :CFBundleURLTypes array".into(),
                "Add :CFBundleURLTypes:0 dict".into(),
                "Add :CFBundleURLTypes:0:CFBundleURLName string oheasy-kakao".into(),
                "Add :CFBundleURLTypes:0:CFBundleURLSchemes array".into(),
                format!("Add :CFBundleURLTypes:0:CFBundleURLSchemes:0 string {scheme}"),
            ] {
                let _ = Command::new("/usr/libexec/PlistBuddy").arg("-c").arg(cmd).arg(&plist).output();
            }
        }
        let lsreg = "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister";
        let _ = Command::new(lsreg).arg("-f").arg(&app).output();
        Ok(())
    }

    pub fn switch_to_ours(pending: Option<Value>) -> Result<Option<String>, String> {
        let scheme = crate::api::kakao_scheme();
        let cur = current(&scheme);
        if cur.as_deref().map(str::to_lowercase) == Some(BUNDLE.to_string()) {
            return Ok(prev_from(&pending)); // 지난 로그인이 중간에 멈춘 경우 — 원래 처리기 기록을 이어 쓴다
        }
        set(&scheme, BUNDLE);
        Ok(Some(cur.unwrap_or_else(|| NONE.into())))
    }

    pub fn restore(pending: Option<Value>) {
        let Some(prev) = prev_from(&pending) else { return };
        if prev == NONE || prev.contains('/') {
            return; // 원래 처리기가 없었거나(우리 앱만 남아도 무해) 옛 파이썬판이 남긴 경로 기록
        }
        let scheme = crate::api::kakao_scheme();
        for _ in 0..5 {
            set(&scheme, &prev);
            std::thread::sleep(std::time::Duration::from_millis(500));
            if current(&scheme).map(|c| c.eq_ignore_ascii_case(&prev)).unwrap_or(false) {
                return;
            }
        }
        eprintln!("경고: 카카오 링크 처리 앱을 원래대로({prev}) 되돌리지 못했습니다.");
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    fn key() -> String {
        format!(r"Software\Classes\{}", crate::api::kakao_scheme())
    }

    fn ours() -> Result<String, String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        Ok(format!("\"{}\" kakao-callback \"%1\"", exe.display()))
    }

    pub fn current() -> Option<String> {
        RegKey::predef(HKEY_CURRENT_USER).open_subkey(format!(r"{}\shell\open\command", key())).ok()?.get_value("").ok()
    }

    pub fn set(cmd: Option<&str>) -> Result<(), String> {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        match cmd {
            None => {
                let _ = hkcu.delete_subkey_all(key());
                Ok(())
            }
            Some(c) => {
                let (k, _) = hkcu.create_subkey(key()).map_err(|e| e.to_string())?;
                k.set_value("", &"URL:oheasy kakao login").map_err(|e| e.to_string())?;
                k.set_value("URL Protocol", &"").map_err(|e| e.to_string())?;
                let (cmdk, _) = hkcu.create_subkey(format!(r"{}\shell\open\command", key())).map_err(|e| e.to_string())?;
                cmdk.set_value("", &c).map_err(|e| e.to_string())
            }
        }
    }

    pub fn ensure() -> Result<(), String> {
        Ok(())
    }

    pub fn switch_to_ours(pending: Option<Value>) -> Result<Option<String>, String> {
        let ours = ours()?;
        let cur = current();
        if cur.as_deref() == Some(ours.as_str()) {
            return Ok(prev_from(&pending));
        }
        set(Some(&ours))?;
        Ok(Some(cur.unwrap_or_else(|| NONE.into())))
    }

    pub fn restore(pending: Option<Value>) {
        match prev_from(&pending).as_deref() {
            None => {}
            Some(NONE) => {
                let _ = set(None);
            }
            Some(p) => {
                let _ = set(Some(p));
            }
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod imp {
    use super::*;
    pub fn ensure() -> Result<(), String> {
        Err("이 OS에서는 카카오 로그인 리다이렉트를 받을 수 없습니다. 브라우저 주소창의 주소를 `oheasy login-finish <주소>`로 넘기거나 문자 로그인을 쓰세요.".into())
    }
    pub fn switch_to_ours(pending: Option<Value>) -> Result<Option<String>, String> {
        Ok(prev_from(&pending))
    }
    pub fn restore(_: Option<Value>) {}
}

pub use imp::{ensure, restore, switch_to_ours};

/// 진단: 지금 카카오 스킴을 누가 처리하는지(맥은 번들 ID, Windows는 레지스트리 명령).
pub fn describe() -> Option<String> {
    #[cfg(target_os = "macos")]
    return imp::current(&crate::api::kakao_scheme());
    #[cfg(windows)]
    return imp::current();
    #[cfg(all(unix, not(target_os = "macos")))]
    return None;
}

/// 진단·시험용: 로그인 없이 처리기 전환과 복구만 해 본다.
pub fn selftest() -> serde_json::Value {
    let before = describe();
    if let Err(e) = ensure() {
        return serde_json::json!({"ok": false, "error": e, "before": before});
    }
    let prev = match switch_to_ours(None) {
        Ok(p) => p,
        Err(e) => return serde_json::json!({"ok": false, "error": e, "before": before}),
    };
    std::thread::sleep(std::time::Duration::from_millis(500));
    let during = describe();
    restore(prev.clone().map(|p| serde_json::json!({"prev_handler": p})));
    let after = describe();
    serde_json::json!({"ok": after == before, "before": before, "during": during, "after": after, "prev": prev})
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    // 읽기만 한다 — 기본 처리기는 바꾸지 않는다.
    #[test]
    fn ls_lookup_reads() {
        let _ = super::imp::current("https");
    }
}
