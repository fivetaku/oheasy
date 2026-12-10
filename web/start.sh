#!/bin/sh
# Oh!Easy! 웹 보기 켜기: 살아 있는 서버가 있으면 그 주소를, 없으면 새로 띄워 주소를 출력한다.
# 사용: sh start.sh <플러그인 루트> [open]   (open을 주면 기본 브라우저로 연다)
R="$1"; F="${TMPDIR:-/tmp}/oheasy-web.url"
command -v node >/dev/null 2>&1 || { echo "ERR node를 찾지 못했습니다 (Node 18 이상 필요)"; exit 1; }
openit() { [ "$2" = open ] && { open "$1" 2>/dev/null || xdg-open "$1" 2>/dev/null; } ; }
if [ -s "$F" ]; then
  U=$(cat "$F")
  if curl -fsS --max-time 1 "${U}api/health" 2>/dev/null | grep -q '"app":"oheasy-web"'; then
    echo "URL $U reused"; openit "$U" "$2"; exit 0
  fi
fi
: > "$F"
nohup node "$R/web/server.mjs" --port-file "$F" --cli "$R/bin/oheasy" >"$F.log" 2>&1 </dev/null &
i=0
while [ $i -lt 50 ]; do
  [ -s "$F" ] && { U=$(cat "$F"); echo "URL $U started"; openit "$U" "$2"; exit 0; }
  sleep 0.1; i=$((i + 1))
done
echo "ERR 서버가 5초 안에 뜨지 않았습니다"; tail -5 "$F.log"; exit 1
