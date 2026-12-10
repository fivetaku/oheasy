#!/usr/bin/env node
// Oh!Easy! 웹 보기 — 패널의 [브라우저로 보기]나 패널을 그릴 수 없는 호스트(Codex 등)에서 쓰는 로컬 대화 화면.
// 의존성 없음. 127.0.0.1에만 열고, 원장은 플러그인 CLI(`bin/oheasy view`)로 읽는다.
// 보안: Host·Origin이 이 서버(127.0.0.1/localhost:포트)가 아니면 거절한다(DNS 리바인딩 차단).
// 페이지는 시작 주소의 일회용 코드(?c=)로 HttpOnly·SameSite=Strict 쿠키를 받은 브라우저에만 열린다.
// 토큰을 HTML에 넣지 않고, /api/view도 쿠키를 요구한다. 보내기·카드 답은 CLI의 send/answer를 그대로 부른다.
// 사용: node server.mjs [--port 4791] [--port-file <경로>] [--cli <실행기>] [--fixture <원장 JSON>] [--dry-run]
import { createServer } from 'node:http'
import { execFile, execFileSync } from 'node:child_process'
import { randomBytes, timingSafeEqual } from 'node:crypto'
import { chmodSync, readFileSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const here = dirname(fileURLToPath(import.meta.url))
const args = Object.fromEntries(process.argv.slice(2).reduce((a, x, i, all) => (x.startsWith('--') ? [...a, [x.slice(2), all[i + 1]?.startsWith('--') ? true : all[i + 1] ?? true]] : a), []))
const FIRST = Number(args.port ?? 4791)
// 실행할 CLI 명령(배열). Windows는 셸 스크립트를 직접 못 부르므로 PowerShell 실행기에게 Rust exe(또는 파이썬) 명령을 받아 쓴다
const PS1 = ['powershell', '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', join(here, '..', 'bin', 'oheasy.ps1')]
const CLI = args.cli ? [String(args.cli)] : process.platform === 'win32' ? resolveWin() : [join(here, '..', 'bin', 'oheasy')]
function resolveWin() {
  try {
    const out = execFileSync(PS1[0], [...PS1.slice(1), 'resolve'], { timeout: 90000, encoding: 'utf8', windowsHide: true }).trim()
    const v = JSON.parse(out || '[]')
    const cmd = Array.isArray(v) ? v : [v]
    if (cmd.length) return cmd.map(String)
  } catch {}
  return PS1
}
const FIXTURE = args.fixture ? String(args.fixture) : ''
const DRY = !!args['dry-run'] || !!FIXTURE
const TOKEN = randomBytes(16).toString('hex') // 쿠키 값(브라우저만 가진다)
const LAUNCH = randomBytes(16).toString('hex') // 시작 코드를 새로 받을 때 쓰는 열쇠(port-file에만 있다)
const codes = new Map() // 일회용 시작 코드 → 만료 시각
const MAX_BODY = 64 * 1024
function newCode() {
  const c = randomBytes(12).toString('hex')
  codes.set(c, Date.now() + 120000)
  return c
}
function same(a, b) {
  const x = Buffer.from(String(a ?? '')), y = Buffer.from(String(b ?? ''))
  return x.length === y.length && timingSafeEqual(x, y)
}
function cookieOf(req) {
  const m = String(req.headers.cookie || '').match(/(?:^|;\s*)oh=([0-9a-f]{32})/)
  return m ? m[1] : ''
}
const IDLE_MS = 6 * 3600 * 1000 // 6시간 아무도 안 보면 스스로 끈다
let lastHit = Date.now()

function cli(argv, timeout = 25000) {
  return new Promise(res => execFile(CLI[0], [...CLI.slice(1), ...argv], { timeout, maxBuffer: 32 << 20, windowsHide: true }, (err, out, errOut) => {
    try { res(JSON.parse(out)) } catch { res({ error: (errOut || out || String(err)).trim().slice(-300) }) }
  }))
}
const view = () => (FIXTURE ? Promise.resolve(JSON.parse(readFileSync(FIXTURE, 'utf8'))) : cli(['view']))
const body = req => new Promise(res => {
  let s = '', over = false
  // 상한을 넘으면 더 모으지 않고 끝까지 읽어 버린 뒤 413으로 답한다
  req.on('data', c => { if (over) return; s += c; if (s.length > MAX_BODY) { over = true; s = '' } })
  req.on('end', () => { if (over) return res({ __tooBig: true }); try { res(JSON.parse(s || '{}')) } catch { res({}) } })
})
const send = (res, code, obj, type = 'application/json') => {
  res.writeHead(code, { 'content-type': type + '; charset=utf-8', 'cache-control': 'no-store' })
  res.end(type === 'application/json' ? JSON.stringify(obj) : obj)
}
const page = () => readFileSync(join(here, 'index.html'), 'utf8')
  .replace('__ALLOW__', String(!DRY))
  .replace('__BANG__', readFileSync(join(here, 'logo/bang.svg.frag'), 'utf8').replace(/'/g, '"'))

function hostOk(req) {
  const ok = [`127.0.0.1:${port}`, `localhost:${port}`]
  if (!ok.includes(String(req.headers.host || ''))) return false
  const o = req.headers.origin
  return !o || ok.some(h => o === `http://${h}`)
}

const server = createServer(async (req, res) => {
  lastHit = Date.now()
  if (!hostOk(req)) return send(res, 403, { error: 'host' })
  const url = new URL(req.url, 'http://x')
  const authed = same(cookieOf(req), TOKEN)
  if (req.method === 'GET' && url.pathname === '/api/health') return send(res, 200, { app: 'oheasy-web', dry: DRY })
  if (req.method === 'POST' && url.pathname === '/api/launch') {
    // start.mjs가 이미 떠 있는 서버를 다시 열 때 새 시작 코드를 받는다
    if (!same(req.headers['x-launch'], LAUNCH)) return send(res, 403, { error: 'launch' })
    return send(res, 200, { code: newCode() })
  }
  if (req.method === 'GET' && url.pathname === '/') {
    const c = url.searchParams.get('c')
    if (c && (codes.get(c) ?? 0) > Date.now()) {
      codes.delete(c)
      res.writeHead(303, { location: '/', 'set-cookie': `oh=${TOKEN}; HttpOnly; SameSite=Strict; Path=/`, 'cache-control': 'no-store' })
      return res.end()
    }
    if (!authed) return send(res, 401, '<!doctype html><meta charset="utf-8"><p>Claude Code 오이지 패널의 [브라우저로 보기]로 다시 열어 주세요.</p>', 'text/html')
    return send(res, 200, page(), 'text/html')
  }
  if (req.method === 'GET' && /^\/logo\/[\w.-]+\.svg$/.test(url.pathname)) {
    try { return send(res, 200, readFileSync(join(here, url.pathname), 'utf8'), 'image/svg+xml') } catch { return send(res, 404, { error: 'not found' }) }
  }
  if (!authed) return send(res, 401, { error: 'auth' })
  if (req.method === 'GET' && url.pathname === '/api/view') return send(res, 200, await view())
  if (req.method === 'POST' && (url.pathname === '/api/send' || url.pathname === '/api/answer')) {
    const b = await body(req)
    if (b.__tooBig) return send(res, 413, { error: 'too_large' })
    const argv = url.pathname === '/api/send' ? ['send', String(b.text ?? ''), '--from', 'web'] : ['answer', String(b.answer ?? '')]
    if (DRY) return send(res, 200, { dry: true, would: argv })
    return send(res, 200, await cli(argv))
  }
  send(res, 404, { error: 'not found' })
})

// 빈 포트를 찾아 열고, 주소를 --port-file에 적는다(start.sh가 다시 쓸 때 확인한다)
let port = FIRST
server.on('error', e => { if (e.code === 'EADDRINUSE' && port < FIRST + 20) { port += 1; server.listen(port, '127.0.0.1') } else { console.error(String(e)); process.exit(1) } })
server.on('listening', () => {
  port = server.address().port
  const u = `http://127.0.0.1:${port}/`
  if (args['port-file']) {
    // 첫 줄 주소, 둘째 줄 시작 코드 열쇠. 사용자 본인만 읽게 0600
    writeFileSync(String(args['port-file']), `${u}\n${LAUNCH}\n${newCode()}\n`, { mode: 0o600 })
    try { chmodSync(String(args['port-file']), 0o600) } catch {}
  }
  console.log(`Oh!Easy! web: ${u}${DRY ? ' (dry-run)' : ''}`)
})
server.listen(port, '127.0.0.1')
setInterval(() => { if (Date.now() - lastHit > IDLE_MS) process.exit(0) }, 60000).unref()
