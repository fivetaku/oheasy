#!/bin/sh
# 예전 호출 호환용: 실제 동작은 start.mjs(맥·리눅스·Windows 공통)
command -v node >/dev/null 2>&1 || { echo "ERR node를 찾지 못했습니다 (Node 18 이상 필요)"; exit 1; }
exec node "$(dirname "$0")/start.mjs" "$@"
