//! 윈도우: WebView2 로그인 창. 사용자가 창에서 직접 로그인하면 창의 쿠키 저장소에서 로그인 쿠키를 꺼낸다.
//! 윈도우 크롬·엣지 쿠키는 앱 바운드 암호화라 밖에서 못 읽기 때문에 쓰는 길이다(오너 결정: 윈도우 기본).
//! WebView2 런타임이 없거나 Meta가 앱 안 로그인 창을 막으면 오류를 돌려주고, 호출자가 붙여넣기로 넘어간다.

/// 창 쿠키 목록(이름, 값, 도메인)에서 `domain` 로그인 쿠키만 골라 Cookie 헤더를 만든다. `required`가 없으면 None.
pub fn pick(cookies: &[(String, String, String)], domain: &str, required: &str) -> Option<String> {
    let mine: Vec<&(String, String, String)> = cookies
        .iter()
        .filter(|(_, v, d)| {
            let d = d.trim_start_matches('.');
            !v.is_empty() && (d == domain || d.ends_with(&format!(".{domain}")))
        })
        .collect();
    mine.iter().any(|(n, _, _)| n == required).then(|| mine.iter().map(|(n, v, _)| format!("{n}={v}")).collect::<Vec<_>>().join("; "))
}

/// 로그인 창을 띄우고 로그인 쿠키가 생길 때까지 기다린다(최대 `timeout_secs`).
#[cfg(windows)]
pub fn run(start_url: &str, domain: &str, required: &str, timeout_secs: u64) -> Result<String, String> {
    use std::time::{Duration, Instant};
    use tao::event::{Event, StartCause, WindowEvent};
    use tao::event_loop::{ControlFlow, EventLoopBuilder};
    use tao::platform::run_return::EventLoopExtRunReturn;
    use tao::window::WindowBuilder;
    use wry::WebViewBuilder;

    let mut el = EventLoopBuilder::new().build();
    let window = WindowBuilder::new()
        .with_title("오이지 — 뮤즈 로그인 (로그인을 마치면 창이 저절로 닫힙니다)")
        .with_inner_size(tao::dpi::LogicalSize::new(480.0, 760.0))
        .build(&el)
        .map_err(|e| format!("창을 만들지 못했습니다: {e}"))?;
    let data_dir = crate::fsutil::home().join("webview");
    let _ = std::fs::create_dir_all(&data_dir);
    let mut ctx = wry::WebContext::new(Some(data_dir));
    let webview = WebViewBuilder::new_with_web_context(&mut ctx)
        .with_url(start_url)
        .build(&window)
        .map_err(|e| format!("WebView2를 열지 못했습니다(런타임 설치 필요할 수 있음): {e}"))?;
    let start = Instant::now();
    let mut result: Result<String, String> = Err("로그인 창이 닫혔습니다".into());
    el.run_return(|event, _, flow| {
        *flow = ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(1000));
        match event {
            Event::NewEvents(StartCause::ResumeTimeReached { .. }) | Event::NewEvents(StartCause::Init) => {
                if let Ok(list) = webview.cookies_for_url(&format!("https://{domain}/")) {
                    let triples: Vec<(String, String, String)> = list
                        .iter()
                        .map(|c| (c.name().to_string(), c.value().to_string(), c.domain().unwrap_or(domain).to_string()))
                        .collect();
                    if let Some(h) = pick(&triples, domain, required) {
                        result = Ok(h);
                        *flow = ControlFlow::Exit;
                    }
                }
                if start.elapsed() > Duration::from_secs(timeout_secs) {
                    result = Err("로그인 대기 시간이 끝났습니다".into());
                    *flow = ControlFlow::Exit;
                }
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => *flow = ControlFlow::Exit,
            _ => {}
        }
    });
    result
}

#[cfg(not(windows))]
pub fn run(_start_url: &str, _domain: &str, _required: &str, _timeout_secs: u64) -> Result<String, String> {
    Err("WebView2 로그인 창은 윈도우 전용입니다".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn webview_cookie_pick() {
        let s = |a: &str, b: &str, c: &str| (a.to_string(), b.to_string(), c.to_string());
        let list = vec![s("hatch_sess", "S", ".muse.ai"), s("theme", "dark", "muse.ai"), s("hatch_sess", "X", "evil.com"), s("empty", "", "muse.ai")];
        assert_eq!(pick(&list, "muse.ai", "hatch_sess").unwrap(), "hatch_sess=S; theme=dark");
        assert!(pick(&[s("theme", "dark", "muse.ai")], "muse.ai", "hatch_sess").is_none());
    }
}
