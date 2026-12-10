// 로컬 웹 서버 보안 시험(AC-05.x): node --test web/server.test.mjs
import { test, before, after } from 'node:test'
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { mkdtempSync, readFileSync, writeFileSync, existsSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, dirname } from 'node:path'
import { fileURLToPath } from 'node:url'
import http from 'node:http'

const here = dirname(fileURLToPath(import.meta.url))
const dir = mkdtempSync(join(tmpdir(), 'oheasy-web-test-'))
const portFile = join(dir, 'url')
const fixture = join(dir, 'fixture.json')
writeFileSync(fixture, JSON.stringify({ entries: [{ kind: 'reply', text: 'hi', at: 1, seq: '<img src=x onerror=alert(1)>' }], at: 1, waiting: false }))
let srv, base, port, launch, code

function req(method, path, { host, origin, cookie, body, headers = {} } = {}) {
  return new Promise((res, rej) => {
    const h = { host: host ?? `127.0.0.1:${port}`, ...headers }
    if (origin) h.origin = origin
    if (cookie) h.cookie = cookie
    if (body !== undefined) h['content-type'] = 'application/json'
    const r = http.request({ host: '127.0.0.1', port, method, path, headers: h }, x => {
      let d = ''
      x.on('data', c => (d += c))
      x.on('end', () => res({ status: x.statusCode, headers: x.headers, body: d }))
    })
    r.on('error', rej)
    if (body !== undefined) r.write(typeof body === 'string' ? body : JSON.stringify(body))
    r.end()
  })
}

before(async () => {
  srv = spawn(process.execPath, [join(here, 'server.mjs'), '--port', '4891', '--port-file', portFile, '--fixture', fixture], { stdio: 'ignore' })
  for (let i = 0; i < 100 && !(existsSync(portFile) && readFileSync(portFile, 'utf8').trim()); i++) await new Promise(r => setTimeout(r, 50))
  ;[base, launch, code] = readFileSync(portFile, 'utf8').split('\n').map(s => s.trim())
  port = Number(new URL(base).port)
})
after(() => srv?.kill())

async function login() {
  const r = await req('GET', `/?c=${code}`)
  assert.equal(r.status, 303)
  const ck = String(r.headers['set-cookie'])
  assert.match(ck, /HttpOnly/)
  assert.match(ck, /SameSite=Strict/)
  return ck.split(';')[0]
}

test('잘못된 Host·Origin은 403', async () => {
  assert.equal((await req('GET', '/api/health', { host: `evil.test:${port}` })).status, 403)
  assert.equal((await req('GET', '/api/health', { origin: 'http://evil.test' })).status, 403)
  assert.equal((await req('GET', '/api/health')).status, 200)
})

test('인증 없이 /api/view와 페이지는 열리지 않고 HTML에 토큰이 없다', async () => {
  assert.equal((await req('GET', '/api/view')).status, 401)
  assert.equal((await req('GET', '/')).status, 401)
  const ck = await login()
  const page = await req('GET', '/', { cookie: ck })
  assert.equal(page.status, 200)
  assert.doesNotMatch(page.body, /__TOKEN__|x-token|[0-9a-f]{32}/)
  assert.equal((await req('GET', '/api/view', { cookie: ck })).status, 200)
  // 시작 코드는 한 번만
  assert.equal((await req('GET', `/?c=${code}`)).status, 401)
})

test('새 시작 코드는 열쇠가 있어야 받는다', async () => {
  assert.equal((await req('POST', '/api/launch', { headers: { 'x-launch': 'nope' } })).status, 403)
  const r = await req('POST', '/api/launch', { headers: { 'x-launch': launch } })
  assert.equal(r.status, 200)
  assert.match(JSON.parse(r.body).code, /^[0-9a-f]{24}$/)
})

test('보내기: 다른 출처 403, 64KB 초과 413, 같은 출처는 통과', async () => {
  const r0 = await req('POST', '/api/launch', { headers: { 'x-launch': launch } })
  code = JSON.parse(r0.body).code
  const ck = await login()
  assert.equal((await req('POST', '/api/send', { cookie: ck, origin: 'http://evil.test', body: { text: 'x' } })).status, 403)
  assert.equal((await req('POST', '/api/send', { body: { text: 'x' } })).status, 401)
  assert.equal((await req('POST', '/api/send', { cookie: ck, body: { text: 'x'.repeat(70000) } })).status, 413)
  const ok = await req('POST', '/api/send', { cookie: ck, origin: `http://127.0.0.1:${port}`, body: { text: 'hi' } })
  assert.equal(ok.status, 200)
  assert.equal(JSON.parse(ok.body).dry, true)
})

test('화면 코드는 seq를 숫자만 남겨 속성에 넣는다(XSS)', () => {
  const html = readFileSync(join(here, 'index.html'), 'utf8')
  assert.doesNotMatch(html, /\$\{e\.seq\}|\+pend\[0\]\.seq/)
  assert.match(html, /const sq=e=>String\(e\.seq\?\?''\)\.replace\(\/\[\^0-9\]\/g,''\)/)
})
