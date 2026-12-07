#!/usr/bin/env python3
"""oheasy — Claude Code에서 피클에게 일을 시키고 답을 정리하는 CLI.

  oheasy status                         로그인·방·원장 상태 (JSON)
  oheasy login                          카카오 로그인(브라우저가 열림 → 로그인만 누르면 끝)
  oheasy login-phone <010번호>          문자 로그인 시작(카카오 가입 계정이면 안내)
  oheasy login-code <인증번호>          문자 로그인 마무리
  oheasy ask "<명령>" [--wait 초]       보내고 답을 기다려 JSON으로(기본 600초, 진행 중이면 최대 3600초까지 연장)
  oheasy send "<명령>" [--from 출처]    보내기만
  oheasy wait [초]                      마지막 명령 이후 답을 기다림(진행 중이면 10분씩 자동 연장, 최대 60분)
  oheasy ack-late                       늦은 답 알림을 처리했다고 표시(mod용)
  oheasy answer <번호|텍스트>           승인·선택 카드에 답(번호는 선택지 번호)
  oheasy view | poll                    원장 보기 / 새 메시지 받고 보기 (mod 패널용)
  oheasy logout                         세션 폐기

모든 출력은 한 줄 JSON. 상태 파일: ~/.oheasy/ (session.json·ledger.jsonl·cursor.json, 0600).
"""
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import oheasy_core as C  # noqa: E402
import pickle_api as P  # noqa: E402


def out(obj):
    print(json.dumps(obj, ensure_ascii=False))


def logged_in():
    if not os.path.exists(P.SESS):
        return False
    try:
        C.jwt()
        return True
    except SystemExit:
        return False


LOGIN_NEXT = ("로그인이 필요하다. 사용자에게 터미널 명령을 시키지 말고 Claude가 `oheasy login`을 백그라운드로 실행한다 "
              "(기본 브라우저에 카카오 로그인이 열림). 사용자에게는 '브라우저에서 카카오 로그인을 누르고 OheasyKakaoLogin 열기를 허용해 주세요'만 말한다. "
              "로그인되면 하려던 일을 이어서 한다.")
NEEDS_LOGIN = ("send", "ask", "wait", "answer", "poll")


def status():
    ok = logged_in()
    entries = C.ledger(400)
    cur = C.read_json(C.CURSOR, {})
    open_cards = [e for e in C.snapshot()["entries"] if e.get("kind") == "card" and e.get("state") in (None, "pending")]
    out({"logged_in": ok, "room": cur.get("room"), "cursor_seq": cur.get("seq"), "ledger_entries": len(entries),
         "open_cards": len(open_cards), "home": P.HOME,
         "waiting": os.path.exists(C.WAITING), "pending_reply": os.path.exists(C.PENDING_CMD),
         "next": None if ok else LOGIN_NEXT})


def login():
    if logged_in():
        return out({"logged_in": True, "already": True})
    P.cmd_kakao_start()
    try:
        P.cmd_kakao_finish(None, 240)
    except SystemExit as e:
        return out({"logged_in": False, "error": str(e)})
    out({"logged_in": logged_in()})


def flag(args, name, default=None):
    if name in args:
        i = args.index(name)
        v = args[i + 1] if i + 1 < len(args) else default
        return args[:i] + args[i + 2:], v
    return args, default


def main(a):
    cmd = a[0] if a else "help"
    rest = a[1:]
    if cmd == "status":
        return status()
    if cmd == "login":
        return login()
    if cmd == "login-phone":
        return out({"sent": bool(P.phone_start(rest[0]))}) if rest else out({"error": "번호가 필요합니다"})
    if cmd == "login-code":
        return out({"logged_in": bool(P.phone_finish(rest[0]))}) if rest else out({"error": "인증번호가 필요합니다"})
    if cmd == "logout":
        try:
            s = P.load()
            P.call("POST", "/api/login-sessions/revoke", {"login_session_token": s["token"]})
        except Exception:
            pass
        for f in (P.SESS, C.CURSOR):
            if os.path.exists(f):
                os.remove(f)
        return out({"logged_out": True})
    if cmd in NEEDS_LOGIN and not logged_in():
        return out({"logged_in": False, "error": "not_logged_in", "next": LOGIN_NEXT})
    if cmd in ("send", "ask"):
        rest, src = flag(rest, "--from", "claude")
        rest, wait_s = flag(rest, "--wait", "600")
        text = " ".join(rest).strip()
        if not text:
            return out({"error": "보낼 내용이 없습니다"})
        r = C.send(text, src)
        if cmd == "ask" and r.get("sent"):
            r.update(C.wait(int(wait_s)))
        return out(r)
    if cmd == "wait":
        return out(C.wait(int(rest[0]) if rest else 600))
    if cmd == "answer":
        if not rest:
            return out({"error": "번호나 답할 텍스트가 필요합니다"})
        return out(C.send(" ".join(rest), "claude"))
    if cmd == "poll":
        r = C.poll()
        return out(C.snapshot(r))
    if cmd == "view":
        return out(C.snapshot())
    if cmd == "ack-late":
        C.ack_late()
        return out({"acked": True})
    print(__doc__)


if __name__ == "__main__":
    main(sys.argv[1:])
