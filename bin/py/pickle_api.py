#!/usr/bin/env python3
"""oheasy 피클 API 클라이언트: Pickle 백엔드 직접 호출 (stdlib only).

프로토콜 출처: junhoyeo/openpickle(MIT) 클라이언트 프로필·경로, piratetalk/pickle-cli 문서의 사실.
세션은 ~/.oheasy/session.json (0600). 전화번호·인증번호는 저장하지 않는다.

  pickle_api.py login            # 전화번호·SMS 코드 입력(대화형)
  pickle_api.py phone-start +8210…  # 비대화형: SMS 요청 (pending_id 저장)
  pickle_api.py phone-finish 123456  # 비대화형: SMS 코드로 로그인
  pickle_api.py kakao-start       # 카카오 가입 계정: 브라우저로 카카오 로그인 시작
  pickle_api.py kakao-finish [리다이렉트URL]  # 받은 코드로 Pickle 로그인
  pickle_api.py sync       # 방 목록
  pickle_api.py delta [N]  # 최근 메시지
  pickle_api.py send "텍스트"
"""
import base64, getpass, hashlib, json, os, secrets, ssl, subprocess, sys, time, uuid, urllib.parse, urllib.request, urllib.error
WINDOWS = sys.platform == 'win32'
# 한국어 Windows의 기본 인코딩(cp949)으로 내보내면 UTF-8로 읽는 mod 패널에서 한글이 깨진다.
# 표준 출력과 상태 파일을 모두 UTF-8로 고정한다.
for _stream in (sys.stdout, sys.stderr):
    try:
        _stream.reconfigure(encoding="utf-8")
    except (AttributeError, ValueError):
        pass


def read_text(path):
    """UTF-8로 읽되, 0.3.9 이전 Windows에서 로케일 인코딩(cp949 등)으로 쓴 파일도 읽는다."""
    raw = open(path, "rb").read()
    try:
        return raw.decode("utf-8")
    except UnicodeDecodeError:
        import locale
        return raw.decode(locale.getpreferredencoding(False), errors="replace")


def read_lines(path):
    """줄마다 따로 디코드한다. cp949로 쓴 옛 원장 뒤에 UTF-8 새 줄이 붙은 섞인 파일도 줄별로 맞게 읽는다."""
    import locale
    fallback = locale.getpreferredencoding(False)
    out = []
    for raw in open(path, "rb").read().splitlines():
        try:
            out.append(raw.decode("utf-8"))
        except UnicodeDecodeError:
            out.append(raw.decode(fallback, errors="replace"))
    return out


def read_json_file(path):
    return json.loads(read_text(path))
# python.org 맥 파이썬은 시스템 인증서를 못 읽어 cert.pem을 직접 지정한다. Windows·리눅스는 기본 저장소.
CTX = (ssl.create_default_context(cafile='/etc/ssl/cert.pem') if os.path.exists('/etc/ssl/cert.pem')
       else ssl.create_default_context())

BASE = "https://character-api-prod.picklemem.com"
HOME = os.path.expanduser("~/.oheasy")
SESS = os.path.join(HOME, "session.json")
LOG = os.path.join(HOME, "probe_a.log")
PENDING = os.path.join(HOME, "pending.json")
REDIRECT = os.path.join(HOME, "kakao-redirect.txt")
# 카카오 공개 네이티브 앱 설정 (openpickle kakao.rs, MIT — 비밀값 아님)
KAKAO_KEY = "41aae57a320049f89503212f8452b399"
KAKAO_REDIRECT = f"kakao{KAKAO_KEY}://oauth"
KAKAO_KA = ("sdk/2.24.4 sdk_type/swift os/ios-18.1 lang/ko-KR res/1179x2556 device/iPhone "
            "origin/com.pickle.client appPkg/com.pickle.client")
HANDLER_APP = os.path.expanduser("~/Applications/OheasyKakaoLogin.app")
PROFILE = {  # openpickle IOS_PROFILE (MIT). 빌드는 resolver 값으로 덮어쓸 수 있다.
    "version": os.environ.get("OHEASY_APP_VERSION", "1.1.19"),
    "build": os.environ.get("OHEASY_APP_BUILD", "202611071128"),
}
LAUNCH = str(uuid.uuid4())


LOG_MAX = 1_000_000  # 넘으면 끝부분 일부만 .1로 남기고 새로 시작한다


def log(event, **kw):
    # 패널이 2~4초마다 폴링한다 — 성공한 GET까지 남기면 하루에 수십 MB가 쌓인다(0.3.10까지 실측 20MB).
    if event == "http" and kw.get("method") == "GET" and (kw.get("status") or 0) < 400:
        return
    os.makedirs(HOME, exist_ok=True)
    try:
        if os.path.getsize(LOG) > LOG_MAX:
            with open(LOG, "rb") as src:
                src.seek(-LOG_MAX // 4, os.SEEK_END)
                tail = src.read()
            with open(LOG + ".1", "wb") as dst:
                dst.write(tail[tail.find(b"\n") + 1:])
            os.remove(LOG)
    except OSError:
        pass
    with open(LOG, "a", encoding="utf-8") as f:
        f.write(json.dumps({"t": time.strftime("%FT%T"), "event": event, **kw}, ensure_ascii=False) + "\n")


def headers(auth=None):
    h = {
        "User-Agent": f"Pickle/{PROFILE['build']} CFNetwork/3860.700.1 Darwin/25.6.0",
        "Accept-Language": "ko-KR,ko;q=0.9",
        "X-Client-Version": PROFILE["version"],
        "X-Client-Build": PROFILE["build"],
        "X-Client-Launch-Id": LAUNCH,
        "X-Client-Platform": "ios",
        "X-Client-Timezone": "Asia/Seoul",
        "X-Pickle-Language": "ko",
        "X-Pickle-Language-Source": "device_language",
        "X-Pickle-Device-Region": "KR",
        "X-Pickle-Store-Country-Resolved": "true",
        "X-Pickle-Storefront-Country": "KOR",
        "X-Pickle-Sign-In-Flow": "2",
        "X-Pickle-Onboarding-Flow": "4",
    }
    if auth:
        h["Authorization"] = "Bearer " + auth
    return h


def call(method, path, body=None, auth=None, extra=None):
    data = json.dumps(body).encode() if body is not None else None
    h = headers(auth)
    if data is not None:
        h["Content-Type"] = "application/json"
    if extra:
        h.update(extra)
    req = urllib.request.Request(BASE + path, data=data, method=method, headers=h)
    try:
        with urllib.request.urlopen(req, timeout=30, context=CTX) as r:
            raw = r.read().decode()
            status = r.status
    except urllib.error.HTTPError as e:
        raw, status = e.read().decode(errors="replace"), e.code
    log("http", method=method, path=path.split("?")[0], status=status, body=raw[:300] if status >= 400 else None)
    try:
        return status, json.loads(raw)
    except Exception:
        return status, {"_raw": raw[:300]}


def load():
    return read_json_file(SESS)


def save(s):
    os.makedirs(HOME, exist_ok=True)
    tmp = SESS + ".tmp"
    with open(os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600), "w", encoding="utf-8") as f:
        json.dump(s, f)
    os.replace(tmp, SESS)


def jwt():
    s = load()
    if s.get("jwt_exp", 0) - 60 > time.time():
        return s["jwt"]
    st, d = call("POST", "/api/login-sessions/refresh", {"login_session_token": s["token"]},
                 extra={"X-Pickle-Login-Session-Rotation": "1"})
    if st != 200:
        sys.exit(f"refresh 실패 {st} {d}")
    s["jwt"] = d["login_session_jwt"]
    s["jwt_exp"] = time.time() + 240  # access token 5분
    if d.get("login_session_token"):
        s["token"] = d["login_session_token"]  # 체인 회전: 즉시 저장
    save(s)
    return s["jwt"]


def write_private(path, obj):
    os.makedirs(HOME, exist_ok=True)
    tmp = path + ".tmp"
    with open(os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600), "w", encoding="utf-8") as f:
        json.dump(obj, f)
    os.replace(tmp, path)


def issued(d2):
    save({"token": d2["login_session_token"], "jwt": d2["login_session_jwt"], "jwt_exp": time.time() + 240,
          "user_id": d2.get("user_id")})
    print("로그인 성공. 세션 저장:", SESS)


def phone_start(phone):
    phone = phone.strip().replace("-", "").replace(" ", "")
    if phone.startswith("010"):
        phone = "+82" + phone[1:]
    st, d = call("POST", "/api/login-sessions/phone-code", {"phone": phone, "region": "KR"})
    if st == 409 and d.get("detail") == "phone_taken":
        print(f"이 번호는 '{d.get('method')}' 로그인으로 가입된 계정이라 SMS 로그인이 막혀 있습니다.")
        if d.get("method") == "kakao":
            print("→ pickle_api.py kakao-start 로 카카오 로그인을 하세요.")
        return False
    print("phone-code:", st, {k: v for k, v in d.items() if k != "phone"})
    if st != 200 or "pending_id" not in d:
        return False
    write_private(PENDING, {"kind": "phone", "pending_id": d["pending_id"], "t": time.time()})
    print("SMS를 보냈습니다. 받은 인증번호로: pickle_api.py phone-finish <코드>")
    return True


def phone_finish(code):
    p = read_json_file(PENDING)
    st, d2 = call("POST", "/api/login-sessions", {"kind": "phone_code", "pending_id": p["pending_id"], "code": code.strip()})
    if st == 200 and d2.get("status") == "issued":
        issued(d2)
        os.remove(PENDING)
        return True
    print("실패:", st, d2.get("status") or d2.get("detail"))
    return False


def cmd_login():
    if not phone_start(getpass.getpass("전화번호 (예 01012345678, 화면에 안 보임): ")):
        return
    for _ in range(3):
        if phone_finish(getpass.getpass("SMS 인증번호: ")):
            return


WIN_KEY = rf"Software\Classes\kakao{KAKAO_KEY}"
WIN_SCRIPT = os.path.join(HOME, "kakao_handler.pyw")


def _win_pythonw():
    exe = sys.executable
    w = os.path.join(os.path.dirname(exe), "pythonw.exe")
    return w if os.path.exists(w) else exe


def _win_handler_cmd():
    import winreg
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, WIN_KEY + r"\shell\open\command") as k:
            return winreg.QueryValueEx(k, "")[0]
    except OSError:
        return None


def _win_set_handler(cmd):
    """kakao<키>:// 스킴을 HKCU에 등록한다(관리자 권한 불필요). cmd=None이면 키를 지운다."""
    import winreg
    if cmd is None:
        for sub in (r"\shell\open\command", r"\shell\open", r"\shell", ""):
            try:
                winreg.DeleteKey(winreg.HKEY_CURRENT_USER, WIN_KEY + sub)
            except OSError:
                pass
        return
    with winreg.CreateKey(winreg.HKEY_CURRENT_USER, WIN_KEY) as k:
        winreg.SetValueEx(k, "", 0, winreg.REG_SZ, "URL:oheasy kakao login")
        winreg.SetValueEx(k, "URL Protocol", 0, winreg.REG_SZ, "")
    with winreg.CreateKey(winreg.HKEY_CURRENT_USER, WIN_KEY + r"\shell\open\command") as k:
        winreg.SetValueEx(k, "", 0, winreg.REG_SZ, cmd)


def _win_ours():
    return f'"{_win_pythonw()}" "{WIN_SCRIPT}" "%1"'


def open_url(url):
    if WINDOWS:
        os.startfile(url)
    elif sys.platform == "darwin":
        subprocess.run(["open", url])
    else:
        import webbrowser
        webbrowser.open(url)


def ensure_handler():
    """kakao<키>://oauth 리다이렉트를 받아 파일로 넘기는 작은 처리기를 설치·등록한다.
    macOS는 AppleScript 앱, Windows는 HKCU URL 프로토콜 + pythonw 스크립트."""
    if WINDOWS:
        os.makedirs(HOME, exist_ok=True)
        with open(WIN_SCRIPT, "w", encoding="utf-8") as f:
            f.write("import sys\n"
                    f"open({REDIRECT!r}, 'w', encoding='utf-8').write(sys.argv[1] if len(sys.argv) > 1 else '')\n")
        return
    if not os.path.isdir(HANDLER_APP):
        os.makedirs(os.path.dirname(HANDLER_APP), exist_ok=True)
        script = ('on open location u\n'
                  f'  do shell script "umask 077; printf %s " & quoted form of u & " > " & quoted form of "{REDIRECT}"\n'
                  'end open location\n')
        subprocess.run(["osacompile", "-o", HANDLER_APP, "-e", script], check=True)
        plist = os.path.join(HANDLER_APP, "Contents", "Info.plist")
        for args in (["-c", "Add :CFBundleIdentifier string com.oheasy.kakaologin"],
                     ["-c", "Add :LSBackgroundOnly bool true"],
                     ["-c", "Add :CFBundleURLTypes array"],
                     ["-c", "Add :CFBundleURLTypes:0 dict"],
                     ["-c", "Add :CFBundleURLTypes:0:CFBundleURLName string oheasy-kakao"],
                     ["-c", "Add :CFBundleURLTypes:0:CFBundleURLSchemes array"],
                     ["-c", f"Add :CFBundleURLTypes:0:CFBundleURLSchemes:0 string kakao{KAKAO_KEY}"]):
            subprocess.run(["/usr/libexec/PlistBuddy", *args, plist], capture_output=True)
    lsreg = ("/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework"
             "/Support/lsregister")
    subprocess.run([lsreg, "-f", HANDLER_APP], capture_output=True)


def scheme_handler(app_path=None):
    """kakao<키> 스킴을 여는 앱 경로를 돌려주고, app_path를 주면 그 앱으로 바꾼다(피클 앱이 이 스킴을 쓰므로 로그인 동안만)."""
    if WINDOWS:  # Windows는 앱 경로 대신 레지스트리 명령 문자열을 다룬다
        if app_path:
            _win_set_handler(None if app_path == "__none__" else app_path)
        return _win_handler_cmd()
    from AppKit import NSWorkspace
    from Foundation import NSURL, NSRunLoop, NSDate
    ws = NSWorkspace.sharedWorkspace()
    cur = ws.URLForApplicationToOpenURL_(NSURL.URLWithString_(KAKAO_REDIRECT))
    if app_path:
        done = []
        ws.setDefaultApplicationAtURL_toOpenURLsWithScheme_completionHandler_(
            NSURL.fileURLWithPath_(app_path), f"kakao{KAKAO_KEY}", lambda e: done.append(e))
        for _ in range(50):
            if done:
                break
            NSRunLoop.currentRunLoop().runUntilDate_(NSDate.dateWithTimeIntervalSinceNow_(0.1))
    return cur.path() if cur else None


def cmd_kakao_start():
    verifier = base64.urlsafe_b64encode(secrets.token_bytes(32)).rstrip(b"=").decode()
    challenge = base64.urlsafe_b64encode(hashlib.sha256(verifier.encode()).digest()).rstrip(b"=").decode()
    if os.path.exists(REDIRECT):
        os.remove(REDIRECT)
    ensure_handler()
    prev = scheme_handler()
    if WINDOWS:
        ours = _win_ours()
        if prev != ours:
            scheme_handler(ours)
            prev = prev or "__none__"
        else:
            prev = (read_json_file(PENDING).get("prev_handler") if os.path.exists(PENDING) else None)
    elif prev and os.path.realpath(prev) != os.path.realpath(HANDLER_APP):
        scheme_handler(HANDLER_APP)
    else:
        prev = (read_json_file(PENDING).get("prev_handler") if os.path.exists(PENDING) else None)
    write_private(PENDING, {"kind": "kakao", "verifier": verifier, "t": time.time(), "prev_handler": prev})
    url = "https://kauth.kakao.com/oauth/authorize?" + urllib.parse.urlencode({
        "response_type": "code", "client_id": KAKAO_KEY, "redirect_uri": KAKAO_REDIRECT,
        "code_challenge": challenge, "code_challenge_method": "S256", "ka": KAKAO_KA})
    print("카카오 로그인 주소:", url)
    if "--no-open" not in sys.argv:
        open_url(url)
    print("브라우저에서 로그인을 마치고 '열기'(macOS는 OheasyKakaoLogin, Windows는 pythonw)를 허용하면 kakao-finish가 이어받습니다.")


def restore_handler():
    try:
        prev = read_json_file(PENDING).get("prev_handler")
    except (OSError, ValueError):
        return
    if WINDOWS:
        if prev:
            scheme_handler(prev)
        return
    if prev and os.path.exists(prev):
        for _ in range(5):  # 완료 콜백이 늦게 오는 경우가 있어 실제로 바뀌었는지 확인하며 재시도
            scheme_handler(prev)
            time.sleep(0.5)
            if os.path.realpath(scheme_handler() or "") == os.path.realpath(prev):
                return
        print("경고: 카카오 링크 처리 앱을 피클 앱으로 되돌리지 못했습니다:", prev)


def cmd_kakao_finish(arg=None, wait=180):
    try:
        _kakao_finish(arg, wait)
    finally:
        restore_handler()
        if os.path.exists(PENDING):
            os.remove(PENDING)


def _kakao_finish(arg, wait):
    if not arg:
        deadline = time.time() + wait
        while not os.path.exists(REDIRECT) and time.time() < deadline:
            time.sleep(1)
        if not os.path.exists(REDIRECT):
            sys.exit("리다이렉트를 받지 못했습니다(시간 초과). 브라우저 주소를 인자로 넘겨도 됩니다.")
        arg = read_text(REDIRECT).strip()
        os.remove(REDIRECT)
    if "://" in arg:
        q = urllib.parse.parse_qs(urllib.parse.urlsplit(arg).query)
        if "error" in q:
            sys.exit("카카오 로그인 거부: " + q["error"][0])
        code = q.get("code", [""])[0]
    else:
        code = arg.strip()
    p = read_json_file(PENDING)
    body = urllib.parse.urlencode({"grant_type": "authorization_code", "client_id": KAKAO_KEY,
                                   "redirect_uri": KAKAO_REDIRECT, "code": code,
                                   "code_verifier": p["verifier"], "ios_bundle_id": "com.pickle.client"}).encode()
    req = urllib.request.Request("https://kauth.kakao.com/oauth/token", data=body, method="POST",
                                 headers={"KA": KAKAO_KA, "Content-Type": "application/x-www-form-urlencoded"})
    try:
        with urllib.request.urlopen(req, timeout=30, context=CTX) as r:
            tok = json.loads(r.read().decode())
    except urllib.error.HTTPError as e:
        log("http", method="POST", path="kauth/token", status=e.code)
        sys.exit(f"카카오 토큰 교환 실패 {e.code}")
    st, d2 = call("POST", "/api/login-sessions", {"provider": "kakao", "kind": "id_token", "id_token": tok["id_token"]})
    if st == 200 and d2.get("status") == "issued":
        issued(d2)
    else:
        print("Pickle 로그인 결과:", st, d2.get("status") or d2.get("detail"))


def main_room():
    st, d = call("GET", "/api/sync", auth=jwt())
    rooms = d.get("rooms", []) if st == 200 else []
    return st, d, rooms


def cmd_sync():
    st, d, rooms = main_room()
    print("sync:", st)
    for r in rooms:
        print(json.dumps({k: r.get(k) for k in ("id", "room_id", "kind", "type", "title", "name", "head_seq")}, ensure_ascii=False))


def room_id(rooms):
    rid = os.environ.get("OHEASY_ROOM")
    if rid:
        return rid
    r = rooms[0]
    return r.get("id") or r.get("room_id")


def cmd_delta(n=10):
    _, _, rooms = main_room()
    rid = room_id(rooms)
    st, d = call("GET", f"/api/rooms/{rid}/history/delta?after_seq=0&limit=1", auth=jwt())
    head = d.get("head_seq", 0)
    st, d = call("GET", f"/api/rooms/{rid}/history/delta?after_seq={max(0, head - int(n))}&limit={n}", auth=jwt())
    print("delta:", st, "head_seq", head, "keys", list(d)[:8])
    for m in d.get("items", []):
        print(m.get("seq"), m.get("role"), (m.get("text") or json.dumps(m.get("request"), ensure_ascii=False) or "")[:120].replace("\n", " "))
    for c in d.get("card_states", [])[:5]:
        print("card", c)


def cmd_send(text):
    _, _, rooms = main_room()
    rid = room_id(rooms)
    cid = str(uuid.uuid4())
    st, d = call("GET", f"/api/rooms/{rid}/history/delta?after_seq=0&limit=1", auth=jwt())
    head = d.get("head_seq", 0)
    st, d = call("POST", f"/api/rooms/{rid}/messages", {"text": text, "client_msg_id": cid}, auth=jwt())
    print("send:", st, d)
    deadline, cur, quiet = time.time() + 180, head, 0
    while time.time() < deadline:
        time.sleep(3)
        st, d = call("GET", f"/api/rooms/{rid}/history/delta?after_seq={cur}", auth=jwt())
        items = d.get("items", [])
        for m in items:
            print("←", m.get("seq"), m.get("role"), (m.get("text") or json.dumps(m.get("request"), ensure_ascii=False) or m.get("title") or "")[:200].replace("\n", " "))
        if items:
            cur = d.get("next_after") or items[-1].get("seq") or cur
            quiet = 0
        else:
            quiet += 1
            if quiet >= 5 and cur != head:
                print("15초간 새 메시지 없음 → 완료로 판정")
                return


if __name__ == "__main__":
    a = sys.argv[1:] or ["help"]
    cmds = {"login": cmd_login, "sync": cmd_sync, "kakao-start": cmd_kakao_start,
            "delta": lambda: cmd_delta(*(a[1:2] or [10])), "send": lambda: cmd_send(" ".join(a[1:])),
            "phone-start": lambda: phone_start(a[1]), "phone-finish": lambda: phone_finish(a[1]),
            "kakao-finish": lambda: cmd_kakao_finish(next((x for x in a[1:] if not x.startswith("--")), None))}
    cmds.get(a[0], lambda: print(__doc__))()
