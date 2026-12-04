#!/usr/bin/env python3
"""oheasy CLI — 피클 대화의 '보낸 명령 ↔ 받은 답변' 원장. mod 패널과 Claude Code가 같이 쓴다.

  oheasy_cli.py poll                 새 메시지를 받아 원장에 붙이고, 최근 원장을 JSON으로 출력
  oheasy_cli.py view                 받기 없이 최근 원장만 출력
  oheasy_cli.py send <텍스트> [--from claude|pane]   피클에 명령 보내기
  oheasy_cli.py wait [초]            마지막 명령 이후 피클 답이 멈출 때까지 기다려 그 답들을 출력

원장: ~/.oheasy/ledger.jsonl, 커서: ~/.oheasy/cursor.json. oheasy가 처음 받은 시점 이후 메시지만 담는다(전체 채팅 미러링 아님).
"""
import fcntl, html, json, os, re, sys, time, uuid
from contextlib import contextmanager

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import pickle_api as P  # noqa: E402

HOME = P.HOME
LEDGER = os.path.join(HOME, "ledger.jsonl")
CURSOR = os.path.join(HOME, "cursor.json")
LOCK = os.path.join(HOME, "session.lock")


@contextmanager
def locked():
    os.makedirs(HOME, exist_ok=True)
    with open(LOCK, "a") as f:
        fcntl.flock(f, fcntl.LOCK_EX)
        try:
            yield
        finally:
            fcntl.flock(f, fcntl.LOCK_UN)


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
        return json.load(open(path))
    except (OSError, ValueError):
        return default


def write_json(path, obj):
    tmp = path + ".tmp"
    with open(os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600), "w") as f:
        json.dump(obj, f, ensure_ascii=False)
    os.replace(tmp, path)


def ledger(n=200):
    try:
        lines = open(LEDGER).read().splitlines()[-n:]
    except OSError:
        return []
    return [json.loads(l) for l in lines if l.strip()]


def append(entries):
    with open(os.open(LEDGER, os.O_WRONLY | os.O_CREAT | os.O_APPEND, 0o600), "a") as f:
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
    os.makedirs(HOME, exist_ok=True)
    with open(POLL_LOCK, "a") as f:
        fcntl.flock(f, fcntl.LOCK_EX)
        try:
            return _poll()
        finally:
            fcntl.flock(f, fcntl.LOCK_UN)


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


def snapshot(extra=None):
    c = read_json(CURSOR, {})
    cards = c.get("cards", {})
    out = ledger(120)
    for e in out:
        if e.get("kind") == "card" and str(e.get("seq")) in cards:
            e["state"] = cards[str(e.get("seq"))]
    return {"entries": out, "at": time.time(), **(extra or {})}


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


def wait(timeout=180, quiet=20):
    start = time.time()
    entries = ledger(400)
    last_sent = max((i for i, e in enumerate(entries) if e.get("kind") == "sent"), default=-1)
    base = len(entries)
    last_change, seen = time.time(), base
    got = []
    while time.time() - start < timeout:
        poll()
        cur = ledger(400)
        if len(cur) != seen:
            seen, last_change = len(cur), time.time()
        got = [e for e in cur[last_sent + 1 if last_sent >= 0 else base:] if e.get("kind") != "sent"]
        if any(e.get("kind") == "card" and e.get("state") in (None, "pending") for e in got):
            return {"status": "input_required", "replies": got}
        if got and not still_working(got) and time.time() - last_change >= quiet:
            return {"status": "completed", "replies": got}
        time.sleep(3)
    if got and still_working(got):
        return {"status": "working", "replies": got,
                "hint": "피클이 아직 하위 작업 중이다. 같은 명령을 다시 보내지 말고 나중에 `oheasy wait`로 이어 받는다. 패널에도 결과가 올라온다."}
    return {"status": "timeout", "replies": got}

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
        print(json.dumps(wait(int(a[1]) if len(a) > 1 else 180), ensure_ascii=False))
    else:
        print(__doc__)
