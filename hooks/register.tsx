import { atom, read, update } from 'claude-code'
import type { Register } from 'claude-code'

import type { Entry, Feed } from '../types'

const PANE = 'oheasy'
let CLI = ''
const POLL_MS = 4000

const feed = atom({ plugin: 'oheasy', key: 'feed' } as const, { entries: [], error: null, updatedAt: 0, busy: false } as Feed, {
  shape: 'feed-1',
})

const draft = atom({ plugin: 'oheasy', key: 'draft' } as const, '', { shape: 'draft-1' })

const active = atom({ plugin: 'oheasy', key: 'active' } as const, false, { shape: 'active-1' })

// 메시지 창의 맨 윗줄. -1이면 맨 아래를 따라간다(새 메시지가 오면 같이 내려감)
const top = atom({ plugin: 'oheasy', key: 'top' } as const, -1, { shape: 'top-1' })

const COMPOSER_ROWS = 4 // 테두리 2 + 입력 1 + 버튼 1
const BAR_COLS = 2
let lastList = { total: 0, height: 1 }


const CARD_LABEL: Record<string, string> = {
  choice: '선택 요청',
  card: '확인 요청',
  otp: '인증번호 요청',
  login: '로그인 요청',
}

function clock(at?: number | null): string {
  if (!at) return ''
  const ms = at > 1e12 ? at : at * 1000
  const d = new Date(ms)
  return `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`
}

function isOpenCard(e: Entry): boolean {
  return e.kind === 'card' && (!e.state || e.state === 'pending')
}


// 화면 폭 계산: 한글·전각은 2칸
function dw(text: string): number {
  let n = 0
  for (const ch of text) n += (ch.codePointAt(0) ?? 0) >= 0x1100 ? 2 : 1
  return n
}

function textRows(text: string, inner: number): number {
  const room = Math.max(1, inner - 1) // 단어 단위 줄바꿈 여유
  return text.split('\n').reduce((sum, line) => sum + Math.max(1, Math.ceil(dw(line) / room)), 0)
}

function bubbleWidth(text: string, max: number): number {
  // 테두리 2 + 좌우 여백 2 + 줄바꿈 여유 2. 너무 좁으면 한글이 한 글자씩 세로로 떨어진다
  return Math.min(max, Math.max(10, Math.max(...text.split('\n').map(l => dw(l)), 1) + 6))
}

// 패널 트리의 대략적인 높이(줄). 스크롤바 손잡이 크기·위치 계산용
function entryRows(m: Entry, max: number): number {
  if (m.kind === 'progress') return 2
  const w = m.kind === 'card' ? max : bubbleWidth(m.text, max)
  let rows = 1 + 2 + textRows(m.text || ' ', w - 4) + 1
  if (m.kind === 'card') {
    const open = isOpenCard(m)
    if (open) rows += (m.options ?? []).length + (m.card_kind && m.card_kind !== 'choice' ? 1 : 0)
    else rows += 1
  }
  return rows
}

// 두 칸 폭 스크롤바: 맨 위 ▲, 맨 아래 ▼, 가운데는 손잡이(██)와 홈(░░)
type BarCell = { kind: 'up' | 'down' | 'thumb' | 'track'; row: number }
function scrollbar(total: number, height: number, t: number): BarCell[] {
  if (total <= height || height < 4) return []
  const track = height - 2
  const maxTop = Math.max(1, total - height)
  const thumb = Math.max(2, Math.min(track, Math.round((track * height) / total)))
  const start = Math.round(((track - thumb) * Math.min(t, maxTop)) / maxTop)
  const cells: BarCell[] = [{ kind: 'up', row: 0 }]
  for (let i = 0; i < track; i++) cells.push({ kind: i >= start && i < start + thumb ? 'thumb' : 'track', row: i })
  cells.push({ kind: 'down', row: track - 1 })
  return cells
}

function maxTopOf() {
  return Math.max(0, lastList.total - lastList.height)
}

async function scrollTo($: any, next: number) {
  const max = maxTopOf()
  const t = Math.min(max, Math.max(0, Math.round(next)))
  await update($, top, () => (t >= max ? -1 : t))
}

async function scrollBy($: any, by: number) {
  const cur = await read($, top)
  const max = maxTopOf()
  await scrollTo($, (cur < 0 ? max : Math.min(cur, max)) + by)
}

let polling = false

async function scrollEnd($: any) {
  await update($, top, () => -1)
}

async function cli($: any): Promise<string> {
  if (!CLI) {
    const env = await $.process.hookEnv()
    CLI = `${env.CLAUDE_PLUGIN_ROOT}/bin/oheasy`
  }
  return CLI
}

async function refresh($: any, cmd: 'poll' | 'view' = 'poll') {
  if (polling) return
  polling = true
  try {
    const ran = await $.process.run([await cli($), cmd], { timeoutMs: 25000 })
    if (ran.exitCode !== 0) {
      await update($, feed, f => ({ ...f, error: (ran.stderr || ran.stdout || 'poll failed').slice(-200) }))
      return
    }
    const data = JSON.parse(ran.stdout)
    const prev = await read($, feed)
    const openBefore = prev.entries.filter(isOpenCard).length
    const entries: Entry[] = data.entries ?? []
    await update($, feed, f => ({ ...f, entries, error: data.error ?? null, updatedAt: Math.round((data.at ?? 0) * 1000) }))
    if ((data.new ?? 0) > 0) {
      const last = entries[entries.length - 1]
      if (entries.filter(isOpenCard).length > openBefore) $.ui.toast('🥒 피클이 확인을 기다려요')
      else if (last && last.kind === 'reply') $.ui.toast(`🥒 ${last.text.slice(0, 60)}`)
    }
  } catch (err) {
    await update($, feed, f => ({ ...f, error: String(err).slice(0, 200) }))
  } finally {
    polling = false
  }
}

let ticking = false

async function activate($: any) {
  if (!(await read($, active))) await update($, active, () => true)
  // 오이지를 부를 때마다 패널을 보장한다(닫았으면 다시 연다)
  void $.ui.open({ id: PANE, title: '🥒 oheasy · 피클' })
  if (!ticking) {
    ticking = true
    $.clock.every(POLL_MS, () => refresh($))
    await refresh($, 'view')
  }
}

async function submit($: any, text: string) {
  await update($, draft, () => '')
  await send($, text)
}

async function submitDraft($: any) {
  await submit($, await read($, draft))
}

async function send($: any, text: string) {
  const t = text.trim()
  if (!t) return
  await update($, feed, f => ({ ...f, busy: true }))
  try {
    await $.process.run([await cli($), 'send', t, '--from', 'pane'], { timeoutMs: 25000 })
  } finally {
    await update($, feed, f => ({ ...f, busy: false }))
    await refresh($, 'view')
    await scrollEnd($)
  }
}

export const register: Register = on => {
  // 오이지 스킬 호출이나 bin/oheasy 실행을 보면 패널을 연다
  on('tool.call', async ($, e, next) => {
    const isOheasy =
      (e.tool === 'Skill' && String((e as any).skill ?? '').includes('oheasy')) ||
      (e.tool === 'Bash' && String((e as any).command ?? '').includes('/bin/oheasy'))
    if (isOheasy) await activate($)
    return next(e)
  })

  // 패널 전체는 움직이지 않게 엔진 창을 맨 위에 두고, 메시지 창만 스크롤한다(입력창은 바닥 고정)
  on('ui.scroll', async ($, e, next) => {
    if (e.component !== 'Pane' || e.requestId !== PANE || !Number.isFinite(e.by) || e.by === 0) return next(e)
    const big = Math.abs(e.by) >= Math.max(e.bodyRows, 2) // PgUp·PgDn·Home·End는 한 화면씩
    await scrollBy($, big ? Math.sign(e.by) * lastList.height : e.by * 2)
    return next({ ...e, offset: 0 })
  })

  on('ui.render', { component: 'Pane', requestId: PANE }, async ($, e) => {
    const { Box, Text, Button, Input } = $.ui.resolve(e)
    const f = await read($, feed)
    const width = e.props.bodyColumns ?? e.viewport?.columns ?? 60
    const listCols = Math.max(20, width - BAR_COLS - 1)
    const bubble = Math.max(20, Math.floor(listCols * 0.8))
    const shown = f.entries.slice(-80)
    const total = shown.length ? shown.reduce((n, m) => n + entryRows(m, bubble), 0) : 1
    const bodyRows = e.props.scroll?.bodyRows || 30
    const height = Math.max(4, bodyRows - COMPOSER_ROWS - 1 - (f.error ? 1 : 0))
    lastList = { total, height }
    const maxTop = Math.max(0, total - height)
    const want = await read($, top)
    const t = want < 0 ? maxTop : Math.min(want, maxTop)
    const following = t >= maxTop
    const bar = scrollbar(total, height, t)
    const text = await read($, draft)
    const page = Math.max(1, height - 2)

    const barNode = (c: BarCell, i: number) => {
      if (c.kind === 'up') return <Button key="sb-up" plain onPress={() => scrollBy($, -page)}>▲▲</Button>
      if (c.kind === 'down') return <Button key="sb-down" plain onPress={() => scrollTo($, maxTop)}>▼▼</Button>
      const track = height - 2
      const to = Math.round((c.row / Math.max(1, track - 1)) * maxTop - height / 2)
      return c.kind === 'thumb'
        ? <Button key={`sb${i}`} plain onPress={() => scrollTo($, to)}><Text color="green">██</Text></Button>
        : <Button key={`sb${i}`} plain dimColor onPress={() => scrollTo($, to)}>░░</Button>
    }

    return (
      <Box flexDirection="column" flexGrow={1}>
        <Box key="list" flexDirection="row" height={height}>
          <Box key="viewport" width={listCols} height={height} overflow="hidden" flexDirection="column">
            <Box key="msgs" position="absolute" top={-t} left={0} width={listCols} flexDirection="column">
              {shown.length === 0 && <Text dimColor>아직 주고받은 명령이 없어요. Claude에게 시키거나 아래에 입력하세요.</Text>}
              {shown.map((m, i) => {
                if (m.kind === 'sent') {
                  const who = m.source === 'pane' ? '나' : m.source === 'app' ? '앱' : 'Claude'
                  return (
                    <Box key={`m${i}`} flexDirection="column" alignItems="flex-end" marginBottom={1}>
                      <Text dimColor>{who} {clock(m.at)}</Text>
                      <Box borderStyle="round" borderColor="cyan" paddingX={1} width={bubbleWidth(m.text, bubble)}>
                        <Text>{m.text}</Text>
                      </Box>
                    </Box>
                  )
                }
                if (m.kind === 'progress') {
                  return (
                    <Box key={`m${i}`} marginBottom={1}>
                      <Text dimColor>⋯ {m.text}</Text>
                    </Box>
                  )
                }
                if (m.kind === 'card') {
                  const open = isOpenCard(m)
                  const label = CARD_LABEL[m.card_kind ?? ''] ?? '요청'
                  return (
                    <Box key={`m${i}`} flexDirection="column" alignItems="flex-start" marginBottom={1}>
                      <Text dimColor>피클 · {label} {clock(m.at)}</Text>
                      <Box flexDirection="column" borderStyle="round" borderColor={open ? 'yellow' : 'gray'} paddingX={1} width={bubble}>
                        <Text bold={open}>{m.text || label}</Text>
                        {open && (m.options ?? []).map((o, j) => (
                          <Button key={`o${i}-${j}`} onPress={() => send($, String(j + 1))}>{j + 1}. {o}</Button>
                        ))}
                        {open && m.card_kind && m.card_kind !== 'choice' && <Text dimColor>피클 앱에서 처리하거나 아래 입력창에 답하세요.</Text>}
                        {!open && <Text dimColor>({m.state})</Text>}
                      </Box>
                    </Box>
                  )
                }
                return (
                  <Box key={`m${i}`} flexDirection="column" alignItems="flex-start" marginBottom={1}>
                    <Text dimColor>피클 {clock(m.at)}</Text>
                    <Box borderStyle="round" borderColor="green" paddingX={1} width={bubbleWidth(m.text, bubble)}>
                      <Text>{m.text}</Text>
                    </Box>
                  </Box>
                )
              })}
            </Box>
          </Box>
          <Box key="gap" width={1} />
          <Box key="bar" flexDirection="column" width={BAR_COLS}>
            {bar.map(barNode)}
          </Box>
        </Box>
        <Box key="pos" flexDirection="row" justifyContent="space-between">
          <Text dimColor>{bar.length ? `↕ ${t + 1}–${Math.min(total, t + height)} / ${total}줄 · 휠·PgUp/PgDn·막대 클릭` : ' '}</Text>
          {!following && <Button key="to-end" plain onPress={() => scrollEnd($)}>↓ 맨 아래로</Button>}
        </Box>
        {f.error && <Text color="red">⚠ {f.error}</Text>}
        <Box key="composer" flexDirection="column" borderStyle="round" borderColor={f.busy ? 'gray' : 'cyan'} paddingX={1}>
          <Input key="say" value={text} placeholder={f.busy ? '보내는 중…' : '피클에게 보내기'} submitLabel="" onInput={v => update($, draft, () => v)} onSubmit={v => submit($, v)} />
          <Box justifyContent="flex-end">
            <Button key="send" variant="primary" onPress={() => submitDraft($)}>send ⏎</Button>
          </Box>
        </Box>
      </Box>
    )
  })
}
