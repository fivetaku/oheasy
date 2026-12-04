# oheasy 통신 방식

피클에는 공개 API가 없다. oheasy는 피클 앱이 쓰는 백엔드(`https://character-api-prod.picklemem.com`)를 직접 부른다. 아래 사실은 2026-12-04 실계정 실측과 공개 레포(junhoyeo/openpickle MIT, puyokura/pickle-cli AGPL — 코드 미사용·사실만 참고, Indosaram/piratetalk-web)를 근거로 한다.

## 로그인

- 앱 헤더가 있어야 CDN을 통과한다: `X-Client-Version`, `X-Client-Build`, `X-Client-Platform` 등. 없으면 CloudFront가 HTML 403을 준다(pickle-cli 기록). oheasy는 iOS 프로필을 쓴다. 빌드 번호는 `https://pickle.com/api/backend-endpoints`의 `released_build`와 다를 수 있다 — 막히면 환경변수 `OHEASY_APP_BUILD`로 바꾼다.
- 문자 로그인: `POST /api/login-sessions/phone-code {phone, region}` → `pending_id` → `POST /api/login-sessions {kind:"phone_code", pending_id, code}`.
- 카카오로 가입한 번호는 문자 로그인이 `409 {"detail":"phone_taken","method":"kakao"}`로 막힌다(실측). 이때는 카카오 OAuth(PKCE) → `id_token` → `POST /api/login-sessions {provider:"kakao", kind:"id_token", id_token}`. 리다이렉트 `kakao<앱키>://oauth`는 피클 앱이 가진 스킴이라, oheasy가 로그인하는 동안만 작은 핸들러 앱(`~/Applications/OheasyKakaoLogin.app`)으로 바꿨다가 끝나면 `피클.app`으로 되돌린다.
- 새 로그인은 폰 앱과 별개의 세션이다(폰 앱은 그대로).

## 토큰

- `login_session_token`(장기) → `POST /api/login-sessions/refresh` → `login_session_jwt`(약 5분). 갱신하면 새 `login_session_token`이 나오고 이전 것은 죽는다(체인). 그래서 갱신 직후 원자적으로 저장하고, 여러 프로세스(mod 폴링·Claude 호출)가 동시에 갱신하지 않도록 `~/.oheasy/session.lock`으로 잠근다.

## 보내기·받기

- 방: `GET /api/sync` → `rooms[]` 중 `kind:"character"`가 내 피클 방.
- 보내기: `POST /api/rooms/{room}/messages {text, client_msg_id}` → `{status:"ok", seq:null}`. `seq`가 비어 오므로 보낸 명령과 답은 순서로 짝짓는다(보낸 뒤 들어온 메시지를 그 명령에 붙인다).
- 받기: `GET /api/rooms/{room}/history/delta?after_seq=N` → `items[]`, `next_after`, `card_states[]`. 첫 실행은 `after_seq=0&limit=1`로 `head_seq`만 받아 커서로 삼는다(과거 대화를 가져오지 않음).
- 역할: `user`(내가 보낸 글 — 피클이 되돌려 줌, `client_msg_id`는 돌려주지 않아 본문으로 에코를 거른다), `assistant`(본문이 `<bubble>`로 감싸 옴), `subagent`(작업 위임: 본문 없이 title/path), `agent_request`(카드: `request.kind` = choice/card/otp, `state`).
- 카드 상태: `card_states[{seq,state,option_id}]` — answered/expired/superseded 등이면 끝난 카드.
- 카드 답: oheasy는 답을 일반 메시지(선택지 번호나 텍스트)로 보낸다(piratetalk 방식, 실사용됨). 앱 전용 경로 `POST /api/chat/requests/{id}/answer {action, in_call, option_id|item}`도 있지만 아직 쓰지 않는다.
- 완료 판정: 마지막 명령 이후 답이 있고 15초간 새 메시지가 없으면 완료, 열린 카드가 있으면 `input_required`. 피클이 "정리해서 보내줄게"처럼 예고만 하고 멈추는 경우가 있어(실측) 한 번 더 기다리는 것이 안전하다.

## 실패 신호

- `401 session_not_found` — 토큰 체인이 끊겼다. `oheasy login` 다시.
- `403 account_suspended` — 계정 정지. 재시도하지 말고 사용자에게 알린다.
- CloudFront HTML 403 — 앱 빌드 헤더가 낡았다.

## 다른 경로 (보류)

- 피클은 원격 MCP 서버에 붙어 도구를 호출할 수 있다(실측: initialize → tools/list → tools/call, 2026-12-04). 결과를 구조화해 받을 수 있지만 Claude Code가 피클을 먼저 깨울 수 없어 보조 경로로만 남겨 둔다.
