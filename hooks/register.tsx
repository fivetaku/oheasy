import { atom, read, update } from 'claude-code'
import type { Register } from 'claude-code'

import type { Entry, Feed } from '../types'

const PANE = 'oheasy'
let CLI = ''
const POLL_MS = 4000

const feed = atom({ plugin: 'oheasy', key: 'feed' } as const, { entries: [], error: null, updatedAt: 0, busy: false } as Feed, {
  shape: 'feed-1',
})

const chatOn = atom({ plugin: 'oheasy', key: 'chatOn' } as const, true, { shape: 'chat-1' })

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
    void $.ui.open({ id: PANE, title: '🥒 oheasy · 피클' })
    await refresh($, 'view')
    $.clock.every(POLL_MS, () => refresh($))
    return next(e)
  })

  on('command.run', { command: 'oheasy-pane' }, async $ => {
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
    if (!(await read($, chatOn))) return next(e)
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
    const width = e.viewport?.columns ?? 60
    const bubble = Math.max(20, Math.floor(width * 0.8))
    const shown = f.entries.slice(-80)

    return (
      <Box flexDirection="column" flexGrow={1}>
        <Box flexDirection="column" flexGrow={1}>
          {shown.length === 0 && <Text dimColor>아직 주고받은 명령이 없어요. Claude에게 시키거나 아래에 입력하세요.</Text>}
          {shown.map((m, i) => {
            if (m.kind === 'sent') {
              const who = m.source === 'pane' ? '나' : m.source === 'app' ? '앱' : 'Claude'
              return (
                <Box key={`m${i}`} flexDirection="column" alignItems="flex-end" marginBottom={1}>
                  <Text dimColor>{who} {clock(m.at)}</Text>
                  <Box borderStyle="round" borderColor="cyan" paddingX={1} width={Math.min(bubble, m.text.length + 4)}>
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
                <Box borderStyle="round" borderColor="green" paddingX={1} width={Math.min(bubble, Math.max(...m.text.split('\n').map(l => l.length)) + 4)}>
                  <Text>{m.text}</Text>
                </Box>
              </Box>
            )
          })}
        </Box>
        {f.error && <Text color="red">⚠ {f.error}</Text>}
        <Input key="say" placeholder={f.busy ? '보내는 중…' : '피클에게 보내기'} submitLabel="send" onSubmit={v => send($, v)} />
      </Box>
    )
  })
}
