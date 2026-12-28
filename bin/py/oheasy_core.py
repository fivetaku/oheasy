#!/usr/bin/env python3
"""oheasy CLI — 피클 대화의 '보낸 명령 ↔ 받은 답변' 원장. mod 패널과 Claude Code가 같이 쓴다.

  oheasy_cli.py poll                 새 메시지를 받아 원장에 붙이고, 최근 원장을 JSON으로 출력
  oheasy_cli.py view                 받기 없이 최근 원장만 출력
  oheasy_cli.py send <텍스트> [--from claude|pane]   피클에 명령 보내기
  oheasy_cli.py wait [초]            마지막 명령 이후 피클 답이 멈출 때까지 기다려 그 답들을 출력

원장: ~/.oheasy/ledger.jsonl, 커서: ~/.oheasy/cursor.json. oheasy가 처음 받은 시점 이후 메시지만 담는다(전체 채팅 미러링 아님).
"""
import html, json, os, re, sys, time, uuid
try:
    import fcntl
except ImportError:  # Windows
    fcntl = None
    import msvcrt
from contextlib import contextmanager

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import pickle_api as P  # noqa: E402

HOME = P.HOME
LEDGER = os.path.join(HOME, "ledger.jsonl")
CURSOR = os.path.join(HOME, "cursor.json")
LOCK = os.path.join(HOME, "session.lock")


@contextmanager
def file_lock(path):
    """프로세스 간 배타 잠금. macOS·리눅스는 flock, Windows는 msvcrt.locking."""
    os.makedirs(HOME, exist_ok=True)
    with open(path, "a+", encoding="utf-8") as f:
        if fcntl:
            fcntl.flock(f, fcntl.LOCK_EX)
        else:
            f.seek(0)
            while True:
                try:
                    msvcrt.locking(f.fileno(), msvcrt.LK_LOCK, 1)
                    break
                except OSError:
                    time.sleep(0.2)
        try:
            yield
        finally:
            if fcntl:
                fcntl.flock(f, fcntl.LOCK_UN)
            else:
                f.seek(0)
                msvcrt.locking(f.fileno(), msvcrt.LK_UNLCK, 1)


@contextmanager
def locked():
    with file_lock(LOCK):
        yield


def jwt():
    # 토큰은 체인이라 갱신이 겹치면 세션이 끊긴다 — 프로세스 간 잠금 안에서만 갱신.
    with locked():
        return P.jwt()


def room():
    c = read_json(CURSOR, {})
    if c.get("room"):
        return c["room"]
    st, d = P.call("GET", "/api/sync", auth=jwt())
    rooms = d.get("rooms", []) if st == 200 else []
    char = [r for r in rooms if r.get("kind") == "character"] or rooms
    if not char:
        sys.exit(json.dumps({"error": f"sync {st}"}))
    rid = char[0].get("room_id") or char[0].get("id")
    c["room"] = rid
    write_json(CURSOR, c)
    return rid


def read_json(path, default):
    try:
        return P.read_json_file(path)
    except (OSError, ValueError):
        return default


def write_json(path, obj):
    tmp = path + ".tmp"
    with open(os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600), "w", encoding="utf-8") as f:
        json.dump(obj, f, ensure_ascii=False)
    os.replace(tmp, path)


def ledger(n=200):
    try:
        lines = P.read_lines(LEDGER)[-n:]
    except OSError:
        return []
    return [json.loads(l) for l in lines if l.strip()]


def append(entries):
    with open(os.open(LEDGER, os.O_WRONLY | os.O_CREAT | os.O_APPEND, 0o600), "a", encoding="utf-8") as f:
        for e in entries:
            f.write(json.dumps(e, ensure_ascii=False) + "\n")


def clean(text):
    t = html.unescape(text or "")
    t = re.sub(r"[\ue000-\uf8ff]", "", t)  # 사설 영역 문자(애플 로고 등)는 화면에 안 보인다
    t = re.sub(r"<br\s*/?>", "\n", t)
    t = re.sub(r"</?bubble>", "\n", t)
    return re.sub(r"\n{3,}", "\n\n", t).strip()


DEAD = {"expired", "cancelled", "canceled", "resolved", "answered", "dismissed", "superseded"}


def normalize(m):
    role = m.get("role") or ""
    e = {"seq": m.get("seq"), "role": role, "at": m.get("at"), "id": m.get("id")}
    if role == "agent_request":
        req = m.get("request") or {}
        e.update(kind="card", card_kind=req.get("kind"), state=m.get("state"),
                 text=clean(req.get("question") or ""),
                 options=[re.sub(r"^\s*\d+[.)]\s*", "", str(o.get("label", ""))) for o in req.get("options") or []],
                 multiple=bool(req.get("multiple")), service=req.get("service") or req.get("site"))
    elif role == "subagent":
        e.update(kind="progress", text="작업 위임: " + (m.get("title") or (m.get("path") or "").split("/")[-1] or ""))
    elif role == "user":
        e.update(kind="sent", text=clean(m.get("text")))
    else:
        txt = clean(m.get("text")) or (m.get("notice") and f"[공지] {m['notice']}") or ""
        e.update(kind="reply", text=txt)
    return e


POLL_LOCK = os.path.join(HOME, "poll.lock")


def poll():
    # 패널 폴링과 Claude의 wait가 동시에 받으면 같은 메시지가 두 번 쌓인다 — 받기·기록 구간 전체를 잠근다.
    # session.lock(jwt 갱신)과는 다른 파일이어야 같은 프로세스 안에서 교착되지 않는다.
    with file_lock(POLL_LOCK):
        return _poll()


def _poll():
    rid = room()
    c = read_json(CURSOR, {})
    if "seq" not in c:
        st, d = P.call("GET", f"/api/rooms/{rid}/history/delta?after_seq=0&limit=1", auth=jwt())
        c["seq"] = d.get("head_seq") or 0
        write_json(CURSOR, c)
    st, d = P.call("GET", f"/api/rooms/{rid}/history/delta?after_seq={c['seq']}", auth=jwt())
    if st != 200:
        return {"error": f"delta {st}", "detail": str(d)[:200]}
    items = d.get("items") or d.get("messages") or []
    recent = ledger(60)
    pending_sent = {e["text"]: e for e in recent if e.get("kind") == "sent" and e.get("seq") is None}
    new = []
    seen = {e.get("seq") for e in ledger(400) if e.get("seq") is not None}
    for m in items:
        if m.get("seq") is not None and m.get("seq") in seen:
            continue  # 이미 기록한 메시지
        e = normalize(m)
        if e["kind"] == "sent" and e["text"] in pending_sent:
            continue  # oheasy가 보낸 명령의 에코 — 원장에 이미 있음
        if e["kind"] == "sent":
            e["source"] = "app"
        if e["kind"] in ("reply", "progress", "card") and not e.get("text") and not e.get("options"):
            continue
        new.append(e)
    if new:
        append(new)
    cards = c.get("cards", {})
    for cs in d.get("card_states") or []:
        cards[str(cs.get("seq"))] = cs.get("state")
    c["cards"] = cards
    if items:
        c["seq"] = d.get("next_after") or items[-1].get("seq") or c["seq"]
    write_json(CURSOR, c)
    return {"new": len(new)}


CARD_TTL = 6 * 3600


def is_open_card(e):
    return e.get("kind") == "card" and e.get("state") in (None, "pending")


def expire_cards(entries, now=None):
    """지난 카드 만료: 카드보다 나중에 보낸 내 메시지(sent)가 있거나 카드가 생긴 지 6시간이 지났으면
    대기 중인 카드의 state를 "expired"로 본다. 원장 파일은 고치지 않고 읽을 때만 계산한다."""
    now = time.time() if now is None else now
    last_sent = max((e.get("at") or 0 for e in entries if e.get("kind") == "sent"), default=0)
    for e in entries:
        if is_open_card(e):
            at = e.get("at") or 0
            if last_sent > at or now - at > CARD_TTL:
                e["state"] = "expired"
    return entries


def snapshot(extra=None):
    c = read_json(CURSOR, {})
    cards = c.get("cards", {})
    out = ledger(120)
    for e in out:
        if e.get("kind") == "card" and str(e.get("seq")) in cards:
            e["state"] = cards[str(e.get("seq"))]
    expire_cards(out)
    return {"entries": out, "at": time.time(), "waiting": is_waiting(), "late": late_replies(), **(extra or {})}


def send(text, source):
    rid = room()
    cid = str(uuid.uuid4())
    if "seq" not in read_json(CURSOR, {}):
        poll()  # 커서를 먼저 잡아 이 명령 이후 답만 받는다
    st, d = P.call("POST", f"/api/rooms/{rid}/messages", {"text": text, "client_msg_id": cid}, auth=jwt())
    entry = {"kind": "sent", "role": "user", "text": text, "client_msg_id": cid, "source": source,
             "at": time.time(), "seq": None, "ok": st == 200}
    append([entry])
    return {"sent": st == 200, "status": st, "client_msg_id": cid}


ANNOUNCE = re.compile(r"(할게|줄게|올게|볼게|드릴게|할게요|줄게요|올게요|볼게요|드릴게요|하겠습니다|드리겠습니다)\s*[!.~]*\s*$")


def still_working(got):
    """피클이 아직 일하는 중인지: 작업 위임 뒤 답이 없거나, '정리해 올게'처럼 예고만 한 짧은 답만 있으면 진행 중."""
    if not got:
        return True
    last_prog = max((i for i, e in enumerate(got) if e.get("kind") == "progress"), default=-1)
    after = [e for e in got[last_prog + 1:] if e.get("kind") in ("reply", "card")]
    if last_prog >= 0 and not after:
        return True
    replies = [e for e in got if e.get("kind") == "reply"]
    return bool(replies) and all(len(e.get("text", "")) < 120 and ANNOUNCE.search(e.get("text", "")) for e in replies)


WAITING = os.path.join(HOME, "waiting.json")      # Claude 쪽 ask/wait가 기다리는 중이라는 표식
PENDING_CMD = os.path.join(HOME, "pending_cmd.json")  # 기다림이 답 없이 끝난 명령(늦은 답 알림 대상)
MAX_WAIT = 3600
SLICE = 600


def _alive(pid):
    try:
        pid = int(pid)
    except (ValueError, TypeError):
        return False
    if pid <= 0:
        return False
    if os.name == "nt":
        # Windows에서 os.kill(pid, 0)은 존재 확인이 아니다(0 = CTRL_C_EVENT, 대상을 끝낼 수 있다). Rust판 alive()와 같은 방식으로 본다.
        import ctypes
        k32 = ctypes.windll.kernel32
        h = k32.OpenProcess(0x1000, False, pid)  # PROCESS_QUERY_LIMITED_INFORMATION
        if not h:
            return False
        code = ctypes.c_ulong()
        ok = k32.GetExitCodeProcess(h, ctypes.byref(code)) and code.value == 259  # STILL_ACTIVE
        k32.CloseHandle(h)
        return bool(ok)
    try:
        os.kill(pid, 0)
        return True
    except OSError:
        return False


def is_waiting():
    w = read_json(WAITING, {})
    return bool(w) and _alive(w.get("pid"))


def wait(timeout=SLICE, quiet=20):
    """마지막 명령 뒤 피클 답을 기다린다. 피클이 아직 일하는 중이면 SLICE 단위로 스스로 연장해 MAX_WAIT까지 기다린다."""
    start = time.time()
    limit = max(1, int(timeout))
    entries = ledger(400)
    last_sent = max((i for i, e in enumerate(entries) if e.get("kind") == "sent"), default=-1)
    base = len(entries)
    last_change, seen = time.time(), base
    got = []
    last_tick = start
    write_json(WAITING, {"pid": os.getpid(), "started": start})
    try:
        while True:
            poll()
            cur = expire_cards(ledger(400))
            if len(cur) != seen:
                seen, last_change = len(cur), time.time()
            got = [e for e in cur[last_sent + 1 if last_sent >= 0 else base:] if e.get("kind") != "sent"]
            if any(is_open_card(e) for e in got):
                _clear(PENDING_CMD)
                return {"status": "input_required", "replies": got}
            working = not got or still_working(got)
            if got and not working and time.time() - last_change >= quiet:
                _clear(PENDING_CMD)
                return {"status": "completed", "replies": got}
            elapsed = time.time() - start
            if elapsed >= limit:
                if working and limit < MAX_WAIT:
                    limit = min(MAX_WAIT, limit + SLICE)  # 아직 일하는 중 — 자동 연장
                else:
                    break
            if time.time() - last_tick >= 60:
                last_tick = time.time()
                state = "작업 중" if working else "답 정리 대기"
                print(f"oheasy: {int(elapsed // 60)}분 경과, 피클 {state} (최대 {limit // 60}분)", file=sys.stderr, flush=True)
            time.sleep(3)
    finally:
        _clear(WAITING)
    if got and not still_working(got):
        _clear(PENDING_CMD)  # 완결된 답을 Claude에게 넘겼다 — 늦은 답 알림 대상 아님
        return {"status": "completed", "replies": got}
    # 답 없이 끝났다 — 이 명령을 늦은 답 알림 대상으로 남긴다(mod가 답이 오면 Claude 턴을 연다)
    write_json(PENDING_CMD, {"after": base if last_sent < 0 else last_sent, "at": time.time(), "count": len(cur)})
    hint = ("피클이 아직 작업 중이다. 같은 명령을 다시 보내지 말 것. 답이 오면 패널이 Claude 대화에 알려 이어서 정리하게 된다."
            if got and still_working(got) else "답이 없다. 패널에서 이어 보거나 나중에 `oheasy wait`로 받는다.")
    return {"status": "working" if got and still_working(got) else "timeout", "replies": got, "hint": hint}


def _clear(path):
    try:
        os.remove(path)
    except OSError:
        pass


def late_replies():
    """기다림이 끝난 명령 뒤에 들어온 피클 답. Claude가 기다리는 중이거나 피클이 아직 일하는 중이면 빈 목록."""
    pend = read_json(PENDING_CMD, {})
    if not pend or is_waiting():
        return []
    cur = ledger(400)
    after = pend.get("after", len(cur))
    got = [e for e in cur[after + 1:] if e.get("kind") in ("reply", "card", "progress")]
    if not got or still_working(got):
        return []
    return [e for e in got if e.get("kind") in ("reply", "card")]


def ack_late():
    _clear(PENDING_CMD)

if __name__ == "__main__":
    a = sys.argv[1:]
    cmd = a[0] if a else "view"
    if cmd == "poll":
        r = poll()
        print(json.dumps(snapshot(r), ensure_ascii=False))
    elif cmd == "view":
        print(json.dumps(snapshot(), ensure_ascii=False))
    elif cmd == "send":
        src = "claude"
        if "--from" in a:
            i = a.index("--from"); src = a[i + 1]; a = a[:i] + a[i + 2:]
        print(json.dumps(send(" ".join(a[1:]), src), ensure_ascii=False))
    elif cmd == "wait":
        print(json.dumps(wait(int(a[1]) if len(a) > 1 else SLICE), ensure_ascii=False))
    else:
        print(__doc__)
