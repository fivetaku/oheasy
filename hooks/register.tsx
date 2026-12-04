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

const chatOn = atom({ plugin: 'oheasy', key: 'chatOn' } as const, false, { shape: 'chat-2' })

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
  const room = Math.max(1, inner)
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

function scrollbar(total: number, rows: number, offset: number): string[] {
  if (total <= rows || rows < 3) return []
  const thumb = Math.max(1, Math.round((rows * rows) / total))
  const maxOffset = Math.max(1, total - rows)
  const start = Math.min(rows - thumb, Math.round(((rows - thumb) * Math.min(offset, maxOffset)) / maxOffset))
  return Array.from({ length: rows }, (_, i) => (i >= start && i < start + thumb ? '┃' : '│'))
}

let polling = false

async function scrollEnd($: any) {
  try {
    await $.ui.scroll({ in: PANE, to: 'end' })
  } catch {
    // 패널이 닫혀 있으면 무시
  }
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
    if (entries.length !== prev.entries.length) await scrollEnd($)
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
  const was = await read($, active)
  if (!was) await update($, active, () => true)
  if (!was) void $.ui.open({ id: PANE, title: '🥒 oheasy · 피클' })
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
  on('session.start', async ($, e, next) => {
    await $.command.register({ name: 'oheasy-pane', description: '피클 대화 패널 열기 (oheasy)' })
    await $.command.register({ name: 'oheasy-chat', description: '프롬프트 위 피클 채팅줄 켜기/끄기 (oheasy)' })
    // 패널·폴링은 상시 켜지 않는다. 오이지 스킬이 움직일 때(activate) 켠다.
    return next(e)
  })

  // 오이지 스킬 호출이나 bin/oheasy 실행을 보면 패널을 연다
  on('tool.call', async ($, e, next) => {
    const isOheasy =
      (e.tool === 'Skill' && String((e as any).skill ?? '').includes('oheasy')) ||
      (e.tool === 'Bash' && String((e as any).command ?? '').includes('/bin/oheasy'))
    if (isOheasy) await activate($)
    return next(e)
  })

  on('command.run', { command: 'oheasy-pane' }, async $ => {
    await activate($)
    await $.ui.open({ id: PANE, title: '🥒 oheasy · 피클', focus: true })
    await refresh($)
    await scrollEnd($)
    return { text: 'oheasy 패널을 열었습니다.' }
  })

  on('command.run', { command: 'oheasy-chat' }, async $ => {
    const isOn = await update($, chatOn, v => !v)
    return { text: isOn ? '프롬프트 위에 피클 채팅줄을 켰습니다.' : '피클 채팅줄을 껐습니다.' }
  })

  // 프롬프트 바로 위 채팅줄: 최근 피클 한 줄 + 피클에게 바로 보내는 입력칸
  on('ui.render', { component: 'AbovePrompt' }, async ($, e, next) => {
    if (!(await read($, active)) || !(await read($, chatOn))) return next(e)
    const { Box, Text, Input } = $.ui.resolve(e)
    const f = await read($, feed)
    const last = [...f.entries].reverse().find(m => m.kind !== 'sent')
    const open = f.entries.filter(isOpenCard).length
    const peek = last ? (last.text.split('\n')[0] ?? '').slice(0, 70) : '아직 답변 없음'
    return (
      <Box flexDirection="column">
        <Text dimColor>🥒 피클{open ? ` · 확인 대기 ${open}` : ''}: {peek}</Text>
        <Input key="band-say" label="🥒 " placeholder={f.busy ? '보내는 중…' : '피클에게 바로 보내기 (Enter)'} submitLabel="send" onSubmit={v => send($, v)} />
      </Box>
    )
  })

  on('ui.render', { component: 'Pane', requestId: PANE }, async ($, e) => {
    const { Box, Text, Button, Input } = $.ui.resolve(e)
    const f = await read($, feed)
    const width = e.props.bodyColumns ?? e.viewport?.columns ?? 60
    const bubble = Math.max(20, Math.floor((width - 2) * 0.8))
    const shown = f.entries.slice(-80)
    const total = (shown.length ? shown.reduce((n, m) => n + entryRows(m, bubble), 0) : 1) + (f.error ? 1 : 0) + 5
    const rows = e.props.scroll?.bodyRows ?? 0
    const offset = e.props.scroll?.offset ?? 0
    const bar = scrollbar(total, rows, offset)
    const text = await read($, draft)

    return (
      <Box flexDirection="column" flexGrow={1} paddingRight={bar.length ? 2 : 0}>
        {bar.length > 0 && (
          <Box key="scrollbar" position="absolute" top={offset} right={0} width={1} flexDirection="column">
            {bar.map(c => (
              <Text dimColor={c === '│'} color={c === '┃' ? 'green' : undefined}>{c}</Text>
            ))}
          </Box>
        )}
        <Box flexDirection="column" flexGrow={1}>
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
        {f.error && <Text color="red">⚠ {f.error}</Text>}
        <Box key="composer" flexDirection="column" borderStyle="round" borderColor={f.busy ? 'gray' : 'cyan'} paddingX={1}>
          <Input key="say" rows={2} value={text} placeholder={f.busy ? '보내는 중…' : '피클에게 보내기'} submitLabel="send ⏎" onInput={v => update($, draft, () => v)} onSubmit={v => submit($, v)} />
          <Box justifyContent="flex-end">
            <Button key="send" variant="primary" onPress={() => submitDraft($)}>send ⏎</Button>
          </Box>
        </Box>
      </Box>
    )
  })
}
