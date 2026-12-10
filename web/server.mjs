#!/usr/bin/env node
// Oh!Easy! 웹 보기 — 패널의 [브라우저로 보기]나 패널을 그릴 수 없는 호스트(Codex 등)에서 쓰는 로컬 대화 화면.
// 의존성 없음. 127.0.0.1에만 열고, 원장은 플러그인 CLI(`bin/oheasy view`)로 읽는다.
// 보내기·카드 답은 이 페이지가 받은 토큰이 있어야 하고, CLI의 send/answer를 그대로 부른다.
// 사용: node server.mjs [--port 4791] [--port-file <경로>] [--cli <실행기>] [--fixture <원장 JSON>] [--dry-run]
import { createServer } from 'node:http'
import { execFile, execFileSync } from 'node:child_process'
import { randomBytes } from 'node:crypto'
import { readFileSync, writeFileSync } from 'node:fs'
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
const TOKEN = randomBytes(16).toString('hex')
const IDLE_MS = 6 * 3600 * 1000 // 6시간 아무도 안 보면 스스로 끈다
let lastHit = Date.now()

function cli(argv, timeout = 25000) {
  return new Promise(res => execFile(CLI[0], [...CLI.slice(1), ...argv], { timeout, maxBuffer: 32 << 20, windowsHide: true }, (err, out, errOut) => {
    try { res(JSON.parse(out)) } catch { res({ error: (errOut || out || String(err)).trim().slice(-300) }) }
  }))
}
const view = () => (FIXTURE ? Promise.resolve(JSON.parse(readFileSync(FIXTURE, 'utf8'))) : cli(['view']))
const body = req => new Promise(res => { let s = ''; req.on('data', c => (s += c)); req.on('end', () => { try { res(JSON.parse(s || '{}')) } catch { res({}) } }) })
const send = (res, code, obj, type = 'application/json') => {
  res.writeHead(code, { 'content-type': type + '; charset=utf-8', 'cache-control': 'no-store' })
  res.end(type === 'application/json' ? JSON.stringify(obj) : obj)
}
const page = () => readFileSync(join(here, 'index.html'), 'utf8')
  .replace('__TOKEN__', TOKEN).replace('__ALLOW__', String(!DRY))
  .replace('__BANG__', readFileSync(join(here, 'logo/bang.svg.frag'), 'utf8').replace(/'/g, '"'))

const server = createServer(async (req, res) => {
  lastHit = Date.now()
  const url = new URL(req.url, 'http://x')
  if (req.method === 'GET' && url.pathname === '/') return send(res, 200, page(), 'text/html')
  if (req.method === 'GET' && url.pathname === '/api/health') return send(res, 200, { app: 'oheasy-web', dry: DRY })
  if (req.method === 'GET' && /^\/logo\/[\w.-]+\.svg$/.test(url.pathname)) {
    try { return send(res, 200, readFileSync(join(here, url.pathname), 'utf8'), 'image/svg+xml') } catch { return send(res, 404, { error: 'not found' }) }
  }
  if (req.method === 'GET' && url.pathname === '/api/view') return send(res, 200, await view())
  if (req.method === 'POST' && (url.pathname === '/api/send' || url.pathname === '/api/answer')) {
    if (req.headers['x-token'] !== TOKEN) return send(res, 403, { error: 'token' })
    const b = await body(req)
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
  const u = `http://127.0.0.1:${port}/`
  if (args['port-file']) writeFileSync(String(args['port-file']), u)
  console.log(`Oh!Easy! web: ${u}${DRY ? ' (dry-run)' : ''}`)
})
server.listen(port, '127.0.0.1')
setInterval(() => { if (Date.now() - lastHit > IDLE_MS) process.exit(0) }, 60000).unref()
