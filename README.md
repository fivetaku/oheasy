<p align="center">
  <img src="assets/hero.png" alt="oheasy — 오이지" width="640" />
</p>

<h1 align="center">oheasy 🥒</h1>

<p align="center"><b>Claude Code에서 내 피클에게 일을 시키고, 주고받은 걸 메신저처럼 옆에 띄워 둔다.</b></p>

oheasy(오이지)는 개인 AI 비서 앱 [피클(Pickle)](https://pickle.com)을 Claude Code에서 쓰게 해 주는 플러그인이다. Claude에게 "피클한테 내일 저녁 예약 알아보라고 해"라고 말하면 Claude가 피클에게 명령을 보내고, 피클의 답과 진행 상황, 확인 요청을 받아 정리한다. 그 과정은 Claude Code 옆 패널에 채팅처럼 쌓인다.

> ⚠️ 비공식 도구다. 피클은 공개 API가 없고, 이용약관은 제공 앱 외의 수단으로 서비스에 접근하는 것을 금지한다. 계정이 제한될 수 있다는 위험을 알고 본인 계정으로만 쓴다. 자세한 내용은 [DISCLAIMER.md](DISCLAIMER.md).

## 할 수 있는 일

- **피클에게 일 맡기기** — 웹 조사·예약·구매 견적, 대신 전화, 예약 작업·모니터링, 메일·캘린더·Slack·Notion 정리, 파일 분석 등 피클이 할 수 있는 일을 Claude가 알맞은 명령문으로 바꿔 보낸다. 기능 목록은 [capabilities.md](skills/oheasy/references/capabilities.md).
- **메신저형 패널** — 보낸 명령은 오른쪽, 피클 답변은 왼쪽 말풍선으로 시간순으로 쌓인다. 작업 위임은 `⋯ 진행` 줄, 확인 요청은 버튼 카드로 보인다. 새 메시지가 오면 맨 아래로 내려가고 토스트로 알린다.
- **어디서든 보내기** — Claude에게 시키거나, 패널 입력창에 쓰거나, 프롬프트 위 🥒 채팅줄에 바로 쓴다. 셋 다 같은 기록에 쌓인다.
- **사람이 할 일은 사람에게** — 결제·발송·전화 승인, 로그인, 인증번호는 Claude가 대신 하지 않고 사용자에게 넘긴다.
- **보낸 것과 받은 것만** — 피클 대화 전체를 복사하지 않는다. oheasy를 켠 뒤의 명령과 답만 `~/.oheasy/ledger.jsonl`에 남는다.

## 시작하기

1. 설치하고 Claude Code를 다시 연다.
   ```
   /plugin marketplace add fivetaku/oheasy
   /plugin install oheasy@oheasy
   ```
2. Claude에게 "피클 로그인해줘"라고 말한다. 브라우저에 카카오 로그인이 열리면 로그인하고 "OheasyKakaoLogin 열기"를 허용한다. 터미널에 입력할 것은 없다. (문자로 가입했다면 Claude가 번호와 인증번호를 물어본다.)
3. 패널이 안 보이면 `/oheasy-pane`. 채팅줄은 `/oheasy-chat`으로 켜고 끈다.
4. "피클한테 이번 주 안 읽은 메일 중 답장 필요한 거 정리하라고 해" 같은 식으로 시킨다.

## 명령

| 어디서 | 무엇 |
|---|---|
| `/oheasy` 또는 "피클한테 …" | 스킬 — Claude가 명령문을 쓰고 보내고 답을 정리 |
| `/oheasy-pane` | 메신저형 패널 열기 |
| `/oheasy-chat` | 프롬프트 위 피클 채팅줄 켜기·끄기 |
| `bin/oheasy status · ask · wait · answer · view` | Claude가 쓰는 CLI (출력 JSON) |

## 어떻게 동작하나

```
Claude Code ── 스킬(기능 카드·명령 규칙·카드 정책)
     │  bin/oheasy ask "[oheasy] …"
     ▼
 피클 백엔드 ── 메시지 보내기 / 새 메시지 받기(delta) / 카드 상태
     │
     ▼
 ~/.oheasy/ledger.jsonl ──► mod 패널 · 채팅줄 (4초마다 갱신)
```

통신 방식과 알려진 함정은 [protocol.md](skills/oheasy/references/protocol.md)에 있다.

## 요구 사항

- macOS, Claude Code(mod 지원 빌드), Python 3(카카오 로그인에는 pyobjc)
- 피클 계정(카카오 또는 문자 로그인)

## 만든 근거

- 프로토콜 사실: [junhoyeo/openpickle](https://github.com/junhoyeo/openpickle)(MIT), [puyokura/pickle-cli](https://github.com/puyokura/pickle-cli)(AGPL, 코드 미사용), [Indosaram/piratetalk-web](https://github.com/Indosaram/piratetalk-web)
- 패널 패턴: claude-telegram, claude-slack-pane, claude-decisions
- 피클 기능: 피클 공식 도움말·약관, 앱스토어 설명, 피클의 자기 설명(2026-12-04)

## 라이선스

MIT. 피클은 Pickle, Inc.의 서비스이며 oheasy는 피클과 관련이 없는 비공식 도구다.
