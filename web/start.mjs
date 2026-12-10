#!/usr/bin/env node
// Oh!Easy! 웹 보기 켜기(맥·리눅스·Windows 공통): 살아 있는 서버가 있으면 그 주소를, 없으면 새로 띄워 주소를 출력한다.
// 사용: node start.mjs <플러그인 루트> [open]   (open을 주면 기본 브라우저로 연다)
import { spawn } from 'node:child_process'
import { existsSync, openSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

const [root, mode] = process.argv.slice(2)
if (!root) { console.log('ERR 사용: node start.mjs <플러그인 루트> [open]'); process.exit(1) }
const F = join(process.env.OHEASY_WEB_DIR || tmpdir(), 'oheasy-web.url')
const win = process.platform === 'win32'

function openIt(u) {
  if (mode !== 'open') return
  const [cmd, args] = win ? ['rundll32', ['url.dll,FileProtocolHandler', u]] : process.platform === 'darwin' ? ['open', [u]] : ['xdg-open', [u]]
  try { spawn(cmd, args, { detached: true, stdio: 'ignore', windowsHide: true }).unref() } catch {}
}
async function alive(u) {
  try { const r = await fetch(`${u}api/health`, { signal: AbortSignal.timeout(1000) }); return (await r.json()).app === 'oheasy-web' } catch { return false }
}
// port-file: 1줄 주소, 2줄 시작 코드 열쇠, 3줄 처음 시작 코드
const readF = () => (existsSync(F) ? readFileSync(F, 'utf8').split('\n').map(x => x.trim()) : [])
async function freshCode(u, launch) {
  try { const r = await fetch(`${u}api/launch`, { method: 'POST', headers: { 'x-launch': launch }, signal: AbortSignal.timeout(1500) }); return (await r.json()).code || '' } catch { return '' }
}

const [old, launch] = readF()
if (old && (await alive(old))) {
  const c = await freshCode(old, launch)
  const u = c ? `${old}?c=${c}` : old
  console.log(`URL ${u} reused`); openIt(u); process.exit(0)
}
writeFileSync(F, '')
const log = openSync(`${F}.log`, 'w')
// Windows에서는 셸 스크립트 실행기를 직접 못 부르므로 server.mjs가 PowerShell 실행기로 명령을 찾게 둔다(--cli 생략)
const args = [join(root, 'web', 'server.mjs'), '--port-file', F]
if (!win) args.push('--cli', join(root, 'bin', 'oheasy'))
spawn(process.execPath, args, { detached: true, stdio: ['ignore', log, log], windowsHide: true }).unref()
for (let i = 0; i < 100; i++) {
  const [base, , code] = readF()
  if (base && code) { const u = `${base}?c=${code}`; console.log(`URL ${u} started`); openIt(u); process.exit(0) }
  await new Promise(r => setTimeout(r, 100))
}
console.log('ERR 서버가 10초 안에 뜨지 않았습니다')
try { console.log(readFileSync(`${F}.log`, 'utf8').split('\n').slice(-5).join('\n')) } catch {}
process.exit(1)
